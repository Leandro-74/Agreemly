//! Field extraction from recognized page text.
//!
//! Ported from the Python pipeline on `main`
//! (`core/extract/common.py` and `core/extract/__init__.py`): common
//! parsers for Brazilian currency, dates, CNPJ and NFe access keys, a
//! label search over normalized (accent-folded, lowercased) lines, and
//! one extractor per catalog document type. Extracted values are
//! proposals only; the operator confirms or edits them in the intake
//! flow, and unparseable currency/date proposals keep the raw text at
//! low confidence so they land in review instead of being guessed.
//!
//! No regular-expression engine is used: the small token scanners below
//! cover the patterns the Python extractors relied on. Label matching
//! folds only the Latin-1 accented letters that occur in Portuguese
//! administrative documents.

use crate::catalog::get_type;
use crate::ocr::{FieldInput, RecognizedPage};

// ---------------------------------------------------------------------------
// Normalization and cleaning
// ---------------------------------------------------------------------------

/// Lowercases text and folds Latin-1 accented letters to ASCII, so PT-BR
/// labels match regardless of accents (`"Liquidação"` -> `"liquidacao"`).
pub(crate) fn normalize(text: &str) -> String {
    normalize_with_map(text).0
}

/// Like [`normalize`], plus for every normalized character the index
/// (in chars) of the original character that produced it. Collapsed
/// blanks and dropped combining marks make normalized and original
/// indices diverge; label search uses this map to slice the original
/// line at the exact corresponding position.
pub(crate) fn normalize_with_map(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut map: Vec<usize> = Vec::new();
    let mut in_blank = false;
    for (orig_index, ch) in text.chars().enumerate() {
        // Combining diacritical marks (NFD text) are dropped, like
        // Python's NFKD + combining-char removal.
        if ('\u{0300}'..='\u{036f}').contains(&ch) {
            continue;
        }
        let folded: &[char] = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => {
                &['a']
            }
            'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => &['e'],
            'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => &['i'],
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => {
                &['o']
            }
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => &['u'],
            'ç' | 'Ç' => &['c'],
            'ñ' | 'Ñ' => &['n'],
            'ý' | 'ÿ' | 'Ý' => &['y'],
            'º' => &['o'],
            'ª' => &['a'],
            'æ' | 'Æ' => &['a'],
            'ß' => &['s'],
            _ => &[ch],
        };
        for folded_ch in folded {
            for lowered in folded_ch.to_lowercase() {
                if lowered == '\n' {
                    in_blank = false;
                    out.push('\n');
                    map.push(orig_index);
                    continue;
                }
                let blank = lowered == ' ' || lowered == '\t';
                if blank && in_blank {
                    continue;
                }
                in_blank = blank;
                out.push(lowered);
                map.push(orig_index);
            }
        }
    }
    (out, map)
}

/// Trims and collapses whitespace; drops leading separators like the
/// Python `_clean` helper.
fn clean(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, ':' | ';' | '.' | '-'))
        .trim()
        .to_owned()
}

// ---------------------------------------------------------------------------
// Currency and date parsing
// ---------------------------------------------------------------------------

/// Parses a Brazilian currency value into a normalized decimal string
/// (`"1.234,56"` -> `"1234.56"`), mirroring the Python `parse_brl`.
/// Divergence: only one leading sign is accepted; internal hyphens
/// are rejected instead of stripped (stricter than Python).
pub(crate) fn parse_brl(raw: &str) -> Option<String> {
    let filtered: String = raw
        .chars()
        .map(|ch| if ch == '\u{2212}' { '-' } else { ch })
        .filter(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '.' | '-'))
        .collect();
    let negative = filtered.starts_with('-');
    let body = filtered.strip_prefix('-').unwrap_or(&filtered);
    if body.contains('-') {
        return None;
    }
    if body.is_empty() || !body.chars().any(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let normalized = if body.contains(',') {
        body.replace('.', "").replace(',', ".")
    } else if body.matches('.').count() == 1
        && body.rsplit('.').next().is_some_and(|frac| frac.len() == 2)
    {
        body.to_owned()
    } else {
        body.replace('.', "")
    };
    let (int_part, frac_part) = match normalized.split_once('.') {
        Some((int, frac)) => (int, frac),
        None => (normalized.as_str(), ""),
    };
    if !int_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    if !frac_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let mut units: i128 = if int_part.is_empty() {
        0
    } else {
        int_part.parse().ok()?
    };
    let mut frac_digits: Vec<u32> = frac_part.chars().filter_map(|ch| ch.to_digit(10)).collect();
    while frac_digits.len() < 2 {
        frac_digits.push(0);
    }
    let mut frac = i128::from(frac_digits[0] * 10 + frac_digits[1]);
    // Round half to even, mirroring Python Decimal quantize.
    if frac_digits.len() > 2 {
        let third = frac_digits[2];
        let tail_nonzero = frac_digits[3..].iter().any(|digit| *digit > 0);
        if third > 5 || (third == 5 && (tail_nonzero || frac % 2 == 1)) {
            frac += 1;
        }
    }
    if frac == 100 {
        units = units.checked_add(1)?;
        frac = 0;
    }
    let sign = if negative && (units > 0 || frac > 0) {
        "-"
    } else {
        ""
    };
    Some(format!("{sign}{units}.{frac:02}"))
}

/// Parses the first BR or ISO date in `raw` into ISO format
/// (`"05/01/2026"` -> `"2026-01-05"`), like Python `parse_date_from_text`.
pub(crate) fn parse_date_iso(raw: &str) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut best: Option<(usize, String)> = None;
    for (start, _end, token) in scan_br_dates(&chars) {
        if let Some(iso) = br_date_to_iso(&token)
            && best.as_ref().is_none_or(|(pos, _)| start < *pos)
        {
            best = Some((start, iso));
        }
    }
    for (start, iso) in scan_iso_dates(&chars) {
        if best.as_ref().is_none_or(|(pos, _)| start < *pos) {
            best = Some((start, iso));
        }
    }
    best.map(|(_, iso)| iso)
}

fn br_date_to_iso(token: &str) -> Option<String> {
    let mut parts = token.split('/');
    let day: u32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let year_raw: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let year = if year_raw < 100 {
        year_raw + 2000
    } else {
        year_raw
    };
    valid_date(year, month, day).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

fn valid_date(year: u32, month: u32, day: u32) -> bool {
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= days
}

// ---------------------------------------------------------------------------
// Token scanners over character slices
// ---------------------------------------------------------------------------

fn is_digit(ch: char) -> bool {
    ch.is_ascii_digit()
}

fn take_digits(chars: &[char], start: usize, max: usize) -> usize {
    let mut count = 0;
    while start + count < chars.len() && count < max && is_digit(chars[start + count]) {
        count += 1;
    }
    count
}

fn collect(chars: &[char], start: usize, end: usize) -> String {
    chars[start..end].iter().collect()
}

/// Scans `1-2/1-2/2-4` date tokens; returns `(start, end, raw)`.
fn scan_br_dates(chars: &[char]) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_digit(chars[i]) || (i > 0 && (is_digit(chars[i - 1]) || chars[i - 1] == '/')) {
            i += 1;
            continue;
        }
        let d1 = take_digits(chars, i, 2);
        let mut ok = false;
        let mut end = i;
        if d1 > 0 && i + d1 < chars.len() && chars[i + d1] == '/' {
            let m_start = i + d1 + 1;
            let d2 = take_digits(chars, m_start, 2);
            if d2 > 0 && m_start + d2 < chars.len() && chars[m_start + d2] == '/' {
                let y_start = m_start + d2 + 1;
                let d3 = take_digits(chars, y_start, 4);
                // Year must be exactly 2 or 4 digits (not 3, not partial).
                if (d3 == 2 || d3 == 4)
                    && (y_start + d3 >= chars.len()
                        || (!is_digit(chars[y_start + d3]) && chars[y_start + d3] != '/'))
                {
                    end = y_start + d3;
                    ok = true;
                }
            }
        }
        if ok {
            found.push((i, end, collect(chars, i, end)));
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

/// Scans ISO `yyyy-mm-dd` date tokens; returns `(start, iso)`.
fn scan_iso_dates(chars: &[char]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i + 9 < chars.len() {
        if is_digit(chars[i])
            && (i == 0 || !is_digit(chars[i - 1]))
            && take_digits(chars, i, 4) == 4
            && chars[i + 4] == '-'
            && take_digits(chars, i + 5, 2) == 2
            && chars[i + 7] == '-'
            && take_digits(chars, i + 8, 2) == 2
        {
            let year: u32 = collect(chars, i, i + 4).parse().unwrap_or(0);
            let month: u32 = collect(chars, i + 5, i + 7).parse().unwrap_or(0);
            let day: u32 = collect(chars, i + 8, i + 10).parse().unwrap_or(0);
            if valid_date(year, month, day) {
                found.push((i, format!("{year:04}-{month:02}-{day:02}")));
            }
            i += 10;
        } else {
            i += 1;
        }
    }
    found
}

/// Scans BRL currency tokens (`1.234,56`, `990,00`); returns raw matches.
fn scan_currencies(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        // Optional leading minus is part of the token (Python parity):
        // `-1.234,56` is a negative amount, never `+1234.56`.
        let signed = chars[i] == '-'
            && i + 1 < chars.len()
            && is_digit(chars[i + 1])
            && (i == 0 || !(is_digit(chars[i - 1]) || matches!(chars[i - 1], '.' | ',' | '-')));
        if signed {
            if let Some(end) = currency_end(&chars, i + 1) {
                found.push(collect(&chars, i, end));
                i = end;
                continue;
            }
            i += 1;
            continue;
        }
        if !is_digit(chars[i])
            || (i > 0 && (is_digit(chars[i - 1]) || matches!(chars[i - 1], '.' | ',')))
        {
            i += 1;
            continue;
        }
        if let Some(end) = currency_end(&chars, i) {
            found.push(collect(&chars, i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

fn currency_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start + take_digits(chars, start, usize::MAX);
    // Optional thousands groups: `.` followed by exactly three digits.
    while i < chars.len()
        && chars[i] == '.'
        && i + 3 < chars.len()
        && chars[i + 1..=i + 3].iter().all(|ch| is_digit(*ch))
        && (i + 4 >= chars.len() || !is_digit(chars[i + 4]))
    {
        i += 4;
    }
    // Cap the integer part so absurd OCR/user digit runs can never
    // overflow amount arithmetic downstream.
    let int_digits = chars[start..i].iter().filter(|ch| is_digit(**ch)).count();
    if int_digits == 0 || int_digits > 12 {
        return None;
    }
    if i >= chars.len() || chars[i] != ',' {
        return None;
    }
    let frac_start = i + 1;
    let frac_len = take_digits(chars, frac_start, usize::MAX);
    if !(2..=3).contains(&frac_len) {
        return None;
    }
    let end = frac_start + frac_len;
    if end < chars.len() && (is_digit(chars[end]) || matches!(chars[end], '.' | ',')) {
        return None;
    }
    Some(end)
}

/// Scans `1234/2026`-style document numbers (1-6 digits, slash, 4-digit
/// year), allowing spaces around the slash.
fn scan_slash_years(text: &str) -> Vec<String> {
    scan_number_refs(text, false)
}

/// Scans commitment-style references (`100-1/2026`, `100/2026`).
fn scan_empenho_refs(text: &str) -> Vec<String> {
    scan_number_refs(text, true)
}

fn scan_number_refs(text: &str, allow_dash_segment: bool) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_digit(chars[i])
            || (i > 0 && (is_digit(chars[i - 1]) || matches!(chars[i - 1], '.' | '/')))
        {
            i += 1;
            continue;
        }
        let head = take_digits(&chars, i, 6);
        if head == 0 {
            i += 1;
            continue;
        }
        let mut j = i + head;
        if allow_dash_segment {
            let mut k = j;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && chars[k] == '-' {
                let mut m = k + 1;
                while m < chars.len() && chars[m].is_whitespace() {
                    m += 1;
                }
                if m < chars.len() && is_digit(chars[m]) && take_digits(&chars, m, 1) == 1 {
                    // Single optional segment digit (e.g. `1` in `100-1/2026`).
                    if !(m + 1 < chars.len() && is_digit(chars[m + 1])) {
                        j = m + 1;
                    }
                }
            }
        }
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        if j < chars.len() && chars[j] == '/' && head <= 6 && break_ok(&chars, i) {
            let mut y = j + 1;
            while y < chars.len() && chars[y].is_whitespace() {
                y += 1;
            }
            if take_digits(&chars, y, 4) == 4
                && (y + 4 >= chars.len()
                    || (!is_digit(chars[y + 4]) && !matches!(chars[y + 4], '/' | '-' | '.')))
            {
                found.push(clean(&collect(&chars, i, y + 4)));
                i = y + 4;
                continue;
            }
        }
        i += 1;
    }
    found
}

fn break_ok(chars: &[char], start: usize) -> bool {
    // Reject digit runs longer than six digits.
    take_digits(chars, start, usize::MAX) <= 6
}

/// Scans contract references with an optional short letter prefix
/// (`CT01/2026`, `123/2026`).
fn scan_contract_refs(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start_ok = i == 0 || !(chars[i - 1].is_alphanumeric());
        if !start_ok || !(chars[i].is_alphabetic() || is_digit(chars[i])) {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut letters = 0;
        while j < chars.len() && letters < 4 && chars[j].is_alphabetic() {
            j += 1;
            letters += 1;
        }
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let head = take_digits(&chars, j, 8);
        if head == 0 {
            i += 1;
            continue;
        }
        let mut k = j + head;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k < chars.len()
            && chars[k] == '/'
            && take_digits(&chars, k + 1, 4) == 4
            && (k + 5 >= chars.len() || !is_digit(chars[k + 5]))
        {
            found.push(clean(&collect(&chars, i, k + 5)));
            i = k + 5;
        } else {
            i += 1;
        }
    }
    found
}

/// First run of digits whose length is in `min..=max`.
fn scan_plain_digits(text: &str, min: usize, max: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if is_digit(chars[i]) && (i == 0 || !is_digit(chars[i - 1])) {
            let len = take_digits(&chars, i, usize::MAX);
            if (min..=max).contains(&len) {
                return Some(collect(&chars, i, i + len));
            }
            i += len;
        } else {
            i += 1;
        }
    }
    None
}

/// First token made of digits and `./-` separators (process numbers).
fn scan_digits_token(text: &str) -> Option<String> {
    take_digits_token(text, 30)
}

fn take_digits_token(text: &str, max: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if is_digit(chars[i]) {
            let mut j = i;
            while j < chars.len()
                && j - i < max
                && (is_digit(chars[j]) || matches!(chars[j], '.' | '/' | '-'))
            {
                j += 1;
            }
            let token = clean(&collect(&chars, i, j));
            if !token.is_empty() {
                return Some(token);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// Scans `MM/YYYY` month-year tokens.
fn scan_month_years(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i + 6 < chars.len() || i + 7 == chars.len() {
        if is_digit(chars[i])
            && (i == 0 || !is_digit(chars[i - 1]))
            && take_digits(&chars, i, 2) == 2
            && chars.get(i + 2) == Some(&'/')
            && take_digits(&chars, i + 3, 4) == 4
            && chars.get(i + 7).is_none_or(|ch| !is_digit(*ch))
        {
            found.push(collect(&chars, i, i + 7));
            i += 7;
        } else {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
    }
    found
}

// ---------------------------------------------------------------------------
// CNPJ and NFe access key
// ---------------------------------------------------------------------------

/// Validates a CNPJ check-digit pair (fictitious-safe deterministic check).
#[must_use]
pub fn cnpj_is_valid(value: &str) -> bool {
    let digits: Vec<u32> = value
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .map(|ch| ch.to_digit(10).expect("digit"))
        .collect();
    if digits.len() != 14 || digits.iter().all(|d| *d == digits[0]) {
        return false;
    }
    let check = |count: usize, start_weight: u32| -> u32 {
        let mut sum = 0_u32;
        let mut weight = start_weight;
        for digit in &digits[..count] {
            sum += digit * weight;
            weight = if weight == 2 { 9 } else { weight - 1 };
        }
        let remainder = sum % 11;
        if remainder < 2 { 0 } else { 11 - remainder }
    };
    check(12, 5) == digits[12] && check(13, 6) == digits[13]
}

pub(crate) fn format_cnpj(digits: &str) -> String {
    format!(
        "{}.{}.{}/{}-{}",
        &digits[0..2],
        &digits[2..5],
        &digits[5..8],
        &digits[8..12],
        &digits[12..14]
    )
}

/// Extracts validated CNPJs (formatted first, bare 14-digit fallback),
/// deduplicated in order of appearance.
fn extract_cnpjs(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let push_unique = |found: &mut Vec<String>, value: String| {
        if !found.contains(&value) {
            found.push(value);
        }
    };
    let mut i = 0;
    while i + 17 < chars.len() {
        let digit_at = |offset: usize| is_digit(chars[i + offset]);
        if digit_at(0)
            && digit_at(1)
            && chars[i + 2] == '.'
            && digit_at(3)
            && digit_at(4)
            && digit_at(5)
            && chars[i + 6] == '.'
            && digit_at(7)
            && digit_at(8)
            && digit_at(9)
            && chars[i + 10] == '/'
            && digit_at(11)
            && digit_at(12)
            && digit_at(13)
            && digit_at(14)
            && chars[i + 15] == '-'
            && digit_at(16)
            && digit_at(17)
        {
            let candidate = collect(&chars, i, i + 18);
            if cnpj_is_valid(&candidate) {
                push_unique(&mut found, candidate);
            }
            i += 18;
        } else {
            i += 1;
        }
    }
    if !found.is_empty() {
        return found;
    }
    let mut i = 0;
    while i < chars.len() {
        if is_digit(chars[i]) && (i == 0 || !is_digit(chars[i - 1])) {
            let len = take_digits(&chars, i, usize::MAX);
            if len == 14 {
                let candidate = collect(&chars, i, i + 14);
                if cnpj_is_valid(&candidate) {
                    push_unique(&mut found, format_cnpj(&candidate));
                }
            }
            i += len;
        } else {
            i += 1;
        }
    }
    found
}

/// Validates an NFe access key (44 digits, check digit).
#[must_use]
pub fn nfe_key_is_valid(value: &str) -> bool {
    let digits: Vec<u32> = value
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .filter_map(|ch| ch.to_digit(10))
        .collect();
    if digits.len() != 44 || digits.iter().all(|d| *d == digits[0]) {
        return false;
    }
    let mut total = 0_u32;
    let mut weight = 2_u32;
    for digit in digits[..43].iter().rev() {
        total += digit * weight;
        weight = if weight == 9 { 2 } else { weight + 1 };
    }
    let remainder = total % 11;
    let expected = if remainder < 2 { 0 } else { 11 - remainder };
    digits[43] == expected
}

/// Finds a validated 44-digit NFe access key in text; digits may be
/// separated by spaces or dots (DANFE layout), like the Python scan.
pub(crate) fn nfe_key_digits(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if is_digit(chars[i]) {
            let mut digits = String::new();
            let mut j = i;
            while j < chars.len() && digits.len() < 44 {
                if is_digit(chars[j]) {
                    digits.push(chars[j]);
                    j += 1;
                } else if matches!(chars[j], ' ' | '.' | '\t' | '\r' | '\n')
                    && j + 1 < chars.len()
                    && is_digit(chars[j + 1])
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if digits.len() == 44 && nfe_key_is_valid(&digits) {
                return Some(digits);
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Field builders
// ---------------------------------------------------------------------------

fn text_field(name: &str, raw: &str, source: &str, confidence: f64) -> Option<FieldInput> {
    let value = clean(raw);
    if value.is_empty() {
        return None;
    }
    Some(FieldInput {
        name: name.to_owned(),
        value,
        source: source.to_owned(),
        confidence,
    })
}

fn currency_field(name: &str, raw: &str, source: &str) -> Option<FieldInput> {
    currency_field_conf(name, raw, source, 0.9)
}

fn currency_field_conf(name: &str, raw: &str, source: &str, confidence: f64) -> Option<FieldInput> {
    let cleaned = clean(raw);
    if cleaned.is_empty() {
        return None;
    }
    match parse_brl(&cleaned) {
        Some(normalized) => Some(FieldInput {
            name: name.to_owned(),
            value: normalized,
            source: source.to_owned(),
            confidence,
        }),
        None => Some(FieldInput {
            name: name.to_owned(),
            value: cleaned,
            source: source.to_owned(),
            confidence: 0.4,
        }),
    }
}

fn date_field(name: &str, raw: &str, source: &str, confidence: f64) -> Option<FieldInput> {
    let cleaned = clean(raw);
    if cleaned.is_empty() {
        return None;
    }
    match parse_date_iso(&cleaned) {
        Some(iso) => Some(FieldInput {
            name: name.to_owned(),
            value: iso,
            source: source.to_owned(),
            confidence,
        }),
        None => Some(FieldInput {
            name: name.to_owned(),
            value: cleaned,
            source: source.to_owned(),
            confidence: 0.4,
        }),
    }
}

fn append(fields: &mut Vec<FieldInput>, field: Option<FieldInput>) {
    if let Some(field) = field
        && !fields.iter().any(|existing| existing.name == field.name)
    {
        fields.push(field);
    }
}

// ---------------------------------------------------------------------------
// Page views and label search
// ---------------------------------------------------------------------------

struct PageView {
    source: String,
    lines: Vec<String>,
    norm_lines: Vec<String>,
    /// Per line: normalized char index -> original char index.
    norm_maps: Vec<Vec<usize>>,
}

impl PageView {
    fn new(page: &RecognizedPage) -> Self {
        let lines: Vec<String> = page.text.lines().map(ToOwned::to_owned).collect();
        let mut norm_lines = Vec::with_capacity(lines.len());
        let mut norm_maps = Vec::with_capacity(lines.len());
        for line in &lines {
            let (normalized, map) = normalize_with_map(line);
            norm_lines.push(normalized);
            norm_maps.push(map);
        }
        Self {
            source: page.source.clone(),
            lines,
            norm_lines,
            norm_maps,
        }
    }

    fn norm_text(&self) -> String {
        self.norm_lines.join("\n")
    }
}

fn make_views(pages: &[RecognizedPage]) -> Vec<PageView> {
    pages.iter().map(PageView::new).collect()
}

#[derive(Clone, Copy)]
enum Kind {
    Date,
    Currency,
    SlashYear,
    EmpenhoRef,
    ContractRef,
    MonthYear,
    DigitsToken,
    PlainDigits(usize, usize),
    TextLine,
    FiscalNumber,
}

/// Whether the text at `start` begins a BR (`05/01/2026`, spaces
/// around separators allowed) or ISO (`2026-01-05`) date, or a
/// partial `MM/YYYY` shape, with a non-digit boundary after it.
/// Used to keep colon-introduced fiscal-number matching from
/// capturing the day/month of a date.
fn starts_with_date(chars: &[char], start: usize) -> bool {
    fn skip_ws(chars: &[char], mut i: usize) -> usize {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }
    fn boundary(chars: &[char], index: usize) -> bool {
        chars.get(index).is_none_or(|ch| !is_digit(*ch))
    }
    let i0 = skip_ws(chars, start);
    // ISO: 4 digits, '-', 2 digits, '-', 2 digits.
    if take_digits(chars, i0, 4) == 4 {
        let j = skip_ws(chars, i0 + 4);
        if chars.get(j) == Some(&'-') {
            let k = skip_ws(chars, j + 1);
            if take_digits(chars, k, 2) == 2 {
                let m = skip_ws(chars, k + 2);
                if chars.get(m) == Some(&'-') {
                    let n = skip_ws(chars, m + 1);
                    if take_digits(chars, n, 2) == 2 && boundary(chars, n + 2) {
                        return true;
                    }
                }
            }
        }
    }
    // BR full date: 1-2 digits '/' 1-2 digits '/' (2|4 digits).
    // BR partial: 1-2 digits '/' 4 digits (MM/YYYY).
    let d1 = take_digits(chars, i0, 2);
    if d1 > 0 {
        let j = skip_ws(chars, i0 + d1);
        if chars.get(j) == Some(&'/') {
            let k = skip_ws(chars, j + 1);
            let d2 = take_digits(chars, k, 2);
            if d2 > 0 {
                let m = skip_ws(chars, k + d2);
                if chars.get(m) == Some(&'/') {
                    let n = skip_ws(chars, m + 1);
                    let d3 = take_digits(chars, n, 4);
                    if (d3 == 2 || d3 == 4) && boundary(chars, n + d3) {
                        return true;
                    }
                }
            }
            let year = take_digits(chars, k, 4);
            if year == 4 && boundary(chars, k + year) {
                return true;
            }
        }
    }
    false
}

fn kind_find(kind: Kind, norm_candidate: &str, orig_candidate: &str) -> Option<String> {
    match kind {
        Kind::Date => {
            let chars: Vec<char> = norm_candidate.chars().collect();
            let br = scan_br_dates(&chars)
                .into_iter()
                .next()
                .map(|(_, _, raw)| raw);
            br.or_else(|| {
                scan_iso_dates(&chars)
                    .into_iter()
                    .next()
                    .map(|(_, iso)| iso)
            })
        }
        Kind::Currency => scan_currencies(norm_candidate).into_iter().next(),
        Kind::SlashYear => scan_slash_years(norm_candidate).into_iter().next(),
        Kind::EmpenhoRef => scan_empenho_refs(norm_candidate)
            .into_iter()
            .next()
            .or_else(|| scan_slash_years(norm_candidate).into_iter().next()),
        Kind::ContractRef => scan_contract_refs(orig_candidate)
            .into_iter()
            .next()
            .or_else(|| scan_slash_years(orig_candidate).into_iter().next()),
        Kind::MonthYear => scan_month_years(norm_candidate).into_iter().next(),
        Kind::DigitsToken => scan_digits_token(norm_candidate),
        Kind::PlainDigits(min, max) => scan_plain_digits(norm_candidate, min, max),
        Kind::TextLine => {
            let value = clean(orig_candidate);
            (value.len() >= 2).then_some(value)
        }
        Kind::FiscalNumber => {
            // Digit run of 1-9 digits introduced by `n`, `no` (the
            // folded ordinal sign) or `:`, mirroring the Python
            // `Nota Fiscal ... n[º°]?\s*(\d{1,9})` pattern.
            let chars: Vec<char> = norm_candidate.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                if is_digit(chars[i]) && (i == 0 || !is_digit(chars[i - 1])) {
                    let len = take_digits(&chars, i, usize::MAX);
                    if (1..=9).contains(&len) {
                        let mut j = i;
                        while j > 0 && chars[j - 1] == ' ' {
                            j -= 1;
                        }
                        let degree_ok = j > 0 && chars[j - 1] == '°' && {
                            let mut k = j - 1;
                            while k > 0 && chars[k - 1] == ' ' {
                                k -= 1;
                            }
                            k > 0 && chars[k - 1] == 'n'
                        };
                        let prev_ok = j > 0
                            && (chars[j - 1] == 'n'
                                || degree_ok
                                || (chars[j - 1] == 'o' && j > 1 && chars[j - 2] == 'n'));
                        let colon_ok = j > 0 && chars[j - 1] == ':';
                        let colon_is_date = colon_ok && starts_with_date(&chars, i);
                        if prev_ok || (colon_ok && !colon_is_date) {
                            return Some(collect(&chars, i, i + len));
                        }
                    }
                    i += len;
                } else {
                    i += 1;
                }
            }
            None
        }
    }
}

fn field_from_raw(
    name: &str,
    kind: Kind,
    raw: String,
    source: &str,
    confidence: f64,
) -> Option<FieldInput> {
    match kind {
        Kind::Currency => currency_field_conf(name, &raw, source, confidence),
        Kind::Date => date_field(name, &raw, source, confidence),
        _ => text_field(name, &raw, source, confidence),
    }
}

/// Finds a labeled value: the label (normalized) appears on a line, the
/// value is searched on the remainder of that line and on the following
/// `lookahead` lines, mirroring the Python `find_labeled`.
fn labeled_field(
    views: &[PageView],
    name: &str,
    labels: &[&str],
    kind: Kind,
    lookahead: usize,
    confidence: f64,
) -> Option<FieldInput> {
    for view in views {
        for (index, norm_line) in view.norm_lines.iter().enumerate() {
            // Python tries every label on the line before moving on.
            for label in labels {
                let Some(pos) = norm_line.find(label) else {
                    continue;
                };
                let label_end = pos + label.len();
                let remainder = &norm_line[label_end..];
                // Map the label end back to the original line through
                // the normalization index map (whitespace collapsing
                // and dropped combining marks make raw char counts
                // diverge), so text/contract values keep their
                // original casing and exact starting position.
                let label_end_chars = norm_line[..label_end].chars().count();
                let orig_start = view.norm_maps[index]
                    .get(label_end_chars)
                    .copied()
                    .unwrap_or_else(|| view.lines[index].chars().count());
                let orig_remainder: String = view.lines[index].chars().skip(orig_start).collect();
                let same_line_orig = match kind {
                    Kind::TextLine | Kind::ContractRef => orig_remainder.as_str(),
                    _ => remainder,
                };
                if let Some(raw) = kind_find(kind, remainder, same_line_orig)
                    && let Some(field) = field_from_raw(name, kind, raw, &view.source, confidence)
                {
                    return Some(field);
                }
                let last = (index + lookahead).min(view.lines.len().saturating_sub(1));
                for next in index + 1..=last {
                    if let Some(raw) = kind_find(kind, &view.norm_lines[next], &view.lines[next])
                        && let Some(field) =
                            field_from_raw(name, kind, raw, &view.source, confidence)
                    {
                        return Some(field);
                    }
                }
            }
        }
    }
    None
}

/// First currency anywhere in the pages (optionally after a normalized
/// label within the same page text).
fn first_currency_field(views: &[PageView], name: &str, label: Option<&str>) -> Option<FieldInput> {
    for view in views {
        let text = view.norm_text();
        let haystack = match label {
            Some(label) => match text.find(label) {
                Some(pos) => &text[pos + label.len()..],
                None => continue,
            },
            None => &text,
        };
        if let Some(raw) = scan_currencies(haystack).into_iter().next() {
            return currency_field(name, &raw, &view.source);
        }
    }
    None
}

/// Last positive currency within `lookahead` lines after a label.
fn labeled_last_currency(
    views: &[PageView],
    name: &str,
    labels: &[&str],
    lookahead: usize,
) -> Option<FieldInput> {
    for view in views {
        for (index, norm_line) in view.norm_lines.iter().enumerate() {
            if !labels.iter().any(|label| norm_line.contains(label)) {
                continue;
            }
            let last = (index + lookahead).min(view.lines.len().saturating_sub(1));
            let window = view.norm_lines[index..=last].join("\n");
            let positives: Vec<String> = scan_currencies(&window)
                .into_iter()
                .filter(|raw| parse_brl(raw).is_some_and(|v| v != "0.00"))
                .collect();
            if let Some(raw) = positives.into_iter().next_back() {
                return currency_field_conf(name, &raw, &view.source, 0.9);
            }
        }
    }
    None
}

/// First date anywhere in the pages, as a date field.
fn first_date_field(views: &[PageView], name: &str, confidence: f64) -> Option<FieldInput> {
    for view in views {
        if let Some(raw) = kind_find(Kind::Date, &view.norm_text(), "") {
            return date_field(name, &raw, &view.source, confidence);
        }
    }
    None
}

/// Earliest date on the first page that has any date, as a date field
/// (mirrors Python `_earliest_date`).
fn earliest_date_field(views: &[PageView], name: &str) -> Option<FieldInput> {
    for view in views {
        let mut best: Option<String> = None;
        for raw in scan_br_dates(&view.norm_text().chars().collect::<Vec<_>>())
            .into_iter()
            .map(|(_, _, raw)| raw)
        {
            if let Some(iso) = br_date_to_iso(&raw)
                && best.as_ref().is_none_or(|current| iso < *current)
            {
                best = Some(iso);
            }
        }
        if let Some(iso) = best {
            return Some(FieldInput {
                name: name.to_owned(),
                value: iso,
                source: view.source.clone(),
                confidence: 0.85,
            });
        }
    }
    None
}

fn all_cnpjs(views: &[PageView]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for view in views {
        for cnpj in extract_cnpjs(&view.lines.join("\n")) {
            if !found.contains(&cnpj) {
                found.push(cnpj);
            }
        }
    }
    found
}

fn last_cnpj_field(views: &[PageView], name: &str, confidence: f64) -> Option<FieldInput> {
    for view in views.iter().rev() {
        if let Some(cnpj) = extract_cnpjs(&view.lines.join("\n"))
            .into_iter()
            .next_back()
        {
            return text_field(name, &cnpj, &view.source, confidence);
        }
    }
    None
}

/// Normalized window of up to `max_lines` lines after a title label.
fn title_window(view: &PageView, title: &str, max_lines: usize) -> Option<String> {
    for (index, norm_line) in view.norm_lines.iter().enumerate() {
        if let Some(pos) = norm_line.find(title) {
            let mut window_lines = vec![norm_line[pos + title.len()..].to_owned()];
            let last =
                (index + max_lines.saturating_sub(1)).min(view.norm_lines.len().saturating_sub(1));
            window_lines.extend(view.norm_lines[index + 1..=last].iter().cloned());
            return Some(window_lines.join("\n"));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Per-type extractors
// ---------------------------------------------------------------------------

fn extract_nota_liquidacao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    for view in views {
        if let Some(window) = title_window(view, "nota de liquidacao", 40) {
            let source = &view.source;
            append(
                &mut fields,
                scan_slash_years(&window)
                    .into_iter()
                    .next()
                    .and_then(|raw| text_field("numero", &raw, source, 0.95)),
            );
            let chars: Vec<char> = window.chars().collect();
            let dates: Vec<String> = scan_br_dates(&chars)
                .into_iter()
                .map(|(_, _, raw)| raw)
                .collect();
            if let Some(raw) = dates.first() {
                append(&mut fields, date_field("data", raw, source, 0.95));
            }
            if let Some(raw) = dates.get(1) {
                append(
                    &mut fields,
                    date_field("data_vencimento", raw, source, 0.95),
                );
            }
            append(
                &mut fields,
                scan_empenho_refs(&window)
                    .into_iter()
                    .find(|raw| raw.contains('-'))
                    .and_then(|raw| text_field("empenho", &raw, source, 0.95)),
            );
            break;
        }
    }
    append(
        &mut fields,
        labeled_field(views, "numero", &["numero", "no"], Kind::SlashYear, 6, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_liquidado",
            &["valor liquidado"],
            Kind::Currency,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_retido",
            &["valor retido"],
            Kind::Currency,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_liquido",
            &["valor liquido"],
            Kind::Currency,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_empenho",
            &["valor do empenho"],
            Kind::Currency,
            2,
            0.9,
        ),
    );
    for (name, label) in [
        ("retencao_inss", "inss"),
        ("retencao_irrf", "irrf"),
        ("retencao_iss", "iss"),
    ] {
        append(
            &mut fields,
            labeled_field(views, name, &[label], Kind::Currency, 2, 0.9),
        );
    }
    append(
        &mut fields,
        labeled_field(views, "credor", &["credor"], Kind::TextLine, 2, 0.8),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "processo",
            &["numero do processo"],
            Kind::DigitsToken,
            3,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "processo_licitacao",
            &["processo licitacao"],
            Kind::DigitsToken,
            3,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "contrato",
            &["numero do contrato"],
            Kind::ContractRef,
            3,
            0.8,
        ),
    );
    for view in views {
        let text = view.norm_text();
        if text.contains("nota fiscal de prestacao de servico") {
            append(
                &mut fields,
                text_field("documento_fiscal_tipo", "NFSe", &view.source, 0.8),
            );
        } else if text.contains("nota fiscal eletronica") {
            append(
                &mut fields,
                text_field("documento_fiscal_tipo", "NFe", &view.source, 0.8),
            );
        }
        if fields
            .iter()
            .any(|field| field.name == "documento_fiscal_tipo")
        {
            break;
        }
    }
    // Document numbers listed under DOCUMENTOS FISCAIS: a bare digit
    // line followed by a line holding a date.
    for view in views {
        let mut found = false;
        for (index, norm_line) in view.norm_lines.iter().enumerate() {
            if !norm_line.contains("documentos fiscais") {
                continue;
            }
            // Blank lines inside the block are ignored before pairing
            // a bare number line with the following date line.
            let block_lines: Vec<(&String, &String)> = view.lines[index + 1..]
                .iter()
                .zip(view.norm_lines[index + 1..].iter())
                .take_while(|(_, norm)| !norm.contains("retencao"))
                .filter(|(orig, _)| !orig.trim().is_empty())
                .collect();
            for pair in block_lines.windows(2) {
                let candidate = pair[0].0.trim();
                if candidate.len() <= 9
                    && candidate.chars().all(|ch| ch.is_ascii_digit())
                    && kind_find(Kind::Date, pair[1].1, "").is_some()
                {
                    append(
                        &mut fields,
                        text_field("documento_fiscal_numero", candidate, &view.source, 0.95),
                    );
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        if found {
            break;
        }
    }
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_nota_empenho(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    for view in views {
        if let Some(raw) = scan_empenho_refs(&view.norm_text()).into_iter().next() {
            append(&mut fields, text_field("numero", &raw, &view.source, 0.9));
            break;
        }
    }
    append(
        &mut fields,
        labeled_field(views, "data", &["data de emissao"], Kind::Date, 4, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_vencimento",
            &["data vencimento"],
            Kind::Date,
            4,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor",
            &[
                "valor deste subempenho",
                "valor deste empenho",
                "valor do empenho",
            ],
            Kind::Currency,
            4,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "credor", &["credor"], Kind::TextLine, 3, 0.8),
    );
    append(
        &mut fields,
        labeled_field(views, "processo", &["processo"], Kind::DigitsToken, 5, 0.8),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_nota_anulacao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(views, "numero", &["numero"], Kind::SlashYear, 4, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data",
            &["data estorno", "data do empenho"],
            Kind::Date,
            4,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "empenho",
            &["numero do empenho"],
            Kind::EmpenhoRef,
            3,
            0.9,
        ),
    );
    append(&mut fields, first_currency_field(views, "valor", None));
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_nfe(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    let joined = views
        .iter()
        .map(|view| view.lines.join("\n"))
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(key) = nfe_key_digits(&joined)
        && let Some(first) = views.first()
    {
        let source = &first.source;
        append(&mut fields, text_field("chave_acesso", &key, source, 0.99));
        append(
            &mut fields,
            text_field("numero", &key[25..34], source, 0.99),
        );
        append(&mut fields, text_field("serie", &key[22..25], source, 0.99));
        let yy: u32 = key[2..4].parse().unwrap_or(0);
        let mm: u32 = key[4..6].parse().unwrap_or(0);
        if (1..=12).contains(&mm) {
            append(
                &mut fields,
                text_field("periodo", &format!("{:04}-{mm:02}", 2000 + yy), source, 0.9),
            );
        }
    }
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["numero nf-e", "numero"],
            Kind::PlainDigits(3, 9),
            2,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_emissao",
            &["data de emissao", "data da emissao"],
            Kind::Date,
            4,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_total",
            &["valor total da nota fiscal"],
            Kind::Currency,
            6,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_last_currency(views, "valor_total", &["valor total da nota"], 14),
    );
    let cnpjs = all_cnpjs(views);
    if let (Some(first_view), Some(emitente)) = (views.first(), cnpjs.first()) {
        append(
            &mut fields,
            text_field("cnpj_emitente", emitente, &first_view.source, 0.95),
        );
    }
    if let (Some(first_view), Some(destinatario)) = (views.first(), cnpjs.get(1)) {
        append(
            &mut fields,
            text_field("cnpj_destinatario", destinatario, &first_view.source, 0.95),
        );
    }
    fields
}

fn extract_nfse(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["numero da nfs-e", "numero da nfse"],
            Kind::PlainDigits(1, 9),
            8,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_emissao",
            &[
                "data e hora da emissao da nfs-e",
                "data e hora da emissao da nfse",
            ],
            Kind::Date,
            6,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor_total",
            &["valor total da nfs-e", "valor total da nfse"],
            Kind::Currency,
            10,
            0.9,
        ),
    );
    let cnpjs = all_cnpjs(views);
    if let (Some(first_view), Some(prestador)) = (views.first(), cnpjs.first()) {
        append(
            &mut fields,
            text_field("cnpj_prestador", prestador, &first_view.source, 0.95),
        );
    }
    if let (Some(first_view), Some(tomador)) = (views.first(), cnpjs.get(1)) {
        append(
            &mut fields,
            text_field("cnpj_tomador", tomador, &first_view.source, 0.95),
        );
    }
    fields
}

fn extract_cartao_cnpj(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    let cnpjs = all_cnpjs(views);
    if let (Some(first_view), Some(cnpj)) = (views.first(), cnpjs.first()) {
        append(
            &mut fields,
            text_field("cnpj", cnpj, &first_view.source, 0.95),
        );
    }
    append(
        &mut fields,
        labeled_field(
            views,
            "razao_social",
            &["nome empresarial"],
            Kind::TextLine,
            3,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_abertura",
            &["data de abertura"],
            Kind::Date,
            5,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "situacao_cadastral",
            &["situacao cadastral"],
            Kind::TextLine,
            3,
            0.8,
        ),
    );
    fields
}

fn extract_nde(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["n. / ano", "numero"],
            Kind::SlashYear,
            2,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "data", &["data emissao"], Kind::Date, 2, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_vencimento",
            &["data vencto"],
            Kind::Date,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "valor",
            &["valor nota", "total liquido"],
            Kind::Currency,
            3,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "empenho", &["empenho"], Kind::EmpenhoRef, 2, 0.8),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "liquidacao",
            &["liquidacao"],
            Kind::SlashYear,
            2,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "conta", &["conta"], Kind::PlainDigits(5, 25), 2, 0.8),
    );
    append(
        &mut fields,
        labeled_field(views, "credor", &["credor"], Kind::TextLine, 2, 0.8),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "documento_fiscal_numero",
            &["nota fiscal"],
            Kind::FiscalNumber,
            0,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "destinacao",
            &["destin. recursos"],
            Kind::TextLine,
            0,
            0.8,
        ),
    );
    if let Some(first) = views.first() {
        let text = first.norm_text();
        let retencao = if text.contains("irrf") {
            Some("IRRF")
        } else if text.contains("inss") {
            Some("INSS")
        } else if text.contains("iss") {
            Some("ISS")
        } else {
            None
        };
        if let Some(kind) = retencao {
            append(
                &mut fields,
                text_field("retencao", kind, &first.source, 0.8),
            );
        }
    }
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_ordem(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["ordem de compra", "ordem de servico"],
            Kind::SlashYear,
            1,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "data", &["data"], Kind::Date, 2, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "data_vencimento",
            &["data de vencimento"],
            Kind::Date,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "contrato", &["contrato"], Kind::ContractRef, 3, 0.8),
    );
    append(
        &mut fields,
        labeled_field(views, "valor", &["total geral"], Kind::Currency, 4, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "fornecedor",
            &["razao social"],
            Kind::TextLine,
            2,
            0.8,
        ),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_boletim_medicao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "contrato",
            &["contrato n", "contrato"],
            Kind::SlashYear,
            8,
            0.8,
        ),
    );
    for view in views {
        if let Some(window) = title_window(view, "boletim de medicao", 10) {
            append(
                &mut fields,
                scan_slash_years(&window)
                    .into_iter()
                    .next()
                    .and_then(|raw| text_field("medicao", &raw, &view.source, 0.8)),
            );
            break;
        }
    }
    append(
        &mut fields,
        labeled_field(views, "valor", &["medicao atual"], Kind::Currency, 6, 0.9),
    );
    append(
        &mut fields,
        labeled_field(views, "saldo", &["saldo"], Kind::Currency, 4, 0.9),
    );
    append(
        &mut fields,
        labeled_field(views, "obra", &["obra"], Kind::TextLine, 3, 0.8),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_relatorio_medicao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "contrato",
            &["contrato administrativo"],
            Kind::SlashYear,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "medicao",
            &["relatorio medicao", "relatorio de medicao"],
            Kind::PlainDigits(1, 9),
            1,
            0.9,
        ),
    );
    for view in views {
        let chars: Vec<char> = view.norm_text().chars().collect();
        let dates = scan_br_dates(&chars);
        for pair in dates.windows(2) {
            let between = collect(&chars, pair[0].1, pair[1].0);
            if normalize(between.trim()) == "a" {
                append(
                    &mut fields,
                    text_field(
                        "periodo",
                        &format!("de {} a {}", pair[0].2, pair[1].2),
                        &view.source,
                        0.8,
                    ),
                );
                append(
                    &mut fields,
                    date_field("data", &pair[1].2, &view.source, 0.8),
                );
                break;
            }
        }
        if fields.iter().any(|field| field.name == "periodo") {
            break;
        }
    }
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_contrato(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["contrato administrativo"],
            Kind::SlashYear,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["contrato no", "contrato n"],
            Kind::ContractRef,
            2,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["contrato numero", "numero do contrato"],
            Kind::ContractRef,
            3,
            0.9,
        ),
    );
    append(&mut fields, first_date_field(views, "data", 0.9));
    append(
        &mut fields,
        labeled_field(views, "valor", &["valor total"], Kind::Currency, 2, 0.9),
    );
    append(
        &mut fields,
        first_currency_field(views, "valor", Some("r$")),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "contratante",
            &["contratante"],
            Kind::TextLine,
            1,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "contratada", &["contratada"], Kind::TextLine, 1, 0.8),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_comprovante(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "data",
            &[
                "data do pagamento",
                "debito em",
                "data do processamento",
                "data do documento",
            ],
            Kind::Date,
            4,
            0.9,
        ),
    );
    append(&mut fields, earliest_date_field(views, "data"));
    append(
        &mut fields,
        labeled_field(
            views,
            "valor",
            &["valor do documento", "valor total", "valor"],
            Kind::Currency,
            5,
            0.9,
        ),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "beneficiario",
            &["beneficiario"],
            Kind::TextLine,
            8,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "pagador", &["pagador"], Kind::TextLine, 4, 0.8),
    );
    for view in views {
        let text = view.norm_text();
        for bank in [
            "Banco do Brasil",
            "CAIXA",
            "Bradesco",
            "Itau",
            "Santander",
            "Sicredi",
            "Sicoob",
        ] {
            if text.contains(&normalize(bank)) {
                append(&mut fields, text_field("banco", bank, &view.source, 0.8));
                break;
            }
        }
        if fields.iter().any(|field| field.name == "banco") {
            break;
        }
    }
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_guia(views: &[PageView], kind_label: &str) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    if let Some(first) = views.first() {
        append(
            &mut fields,
            text_field("tipo", kind_label, &first.source, 0.8),
        );
    }
    append(
        &mut fields,
        labeled_field(views, "valor", &["valor"], Kind::Currency, 1, 0.9),
    );
    append(
        &mut fields,
        first_currency_field(views, "valor", Some("r$")),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "competencia",
            &["competencia"],
            Kind::MonthYear,
            1,
            0.8,
        ),
    );
    append(
        &mut fields,
        labeled_field(views, "codigo", &["codigo"], Kind::DigitsToken, 2, 0.8),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "referencia",
            &["referencia"],
            Kind::DigitsToken,
            2,
            0.8,
        ),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_solicitacao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    append(
        &mut fields,
        labeled_field(
            views,
            "numero",
            &["solicitacao de fornecimento"],
            Kind::SlashYear,
            1,
            0.9,
        ),
    );
    append(&mut fields, first_date_field(views, "data", 0.9));
    append(
        &mut fields,
        labeled_field(views, "valor", &["valor"], Kind::Currency, 1, 0.9),
    );
    append(
        &mut fields,
        labeled_field(
            views,
            "fornecedor",
            &["fornecedor", "nome"],
            Kind::TextLine,
            2,
            0.8,
        ),
    );
    append(&mut fields, last_cnpj_field(views, "cnpj", 0.8));
    fields
}

fn extract_licitacao(views: &[PageView]) -> Vec<FieldInput> {
    let mut fields = Vec::new();
    for view in views {
        if let Some(raw) = scan_slash_years(&view.norm_text()).into_iter().next() {
            append(&mut fields, text_field("numero", &raw, &view.source, 0.8));
            break;
        }
    }
    // Earliest modality mention in the text wins (Python search
    // semantics), reported in its canonical accented form.
    for view in views {
        let text = view.norm_text();
        let mut best: Option<(usize, &'static str)> = None;
        for (needle, canonical) in [
            ("pregao", "Pregão"),
            ("concorrencia", "Concorrência"),
            ("dispensa", "Dispensa"),
            ("convite", "Convite"),
            ("tomada de precos", "Tomada de Preços"),
        ] {
            if let Some(pos) = text.find(needle)
                && best.is_none_or(|(best_pos, _)| pos < best_pos)
            {
                best = Some((pos, canonical));
            }
        }
        if let Some((_, canonical)) = best {
            append(
                &mut fields,
                text_field("modalidade", canonical, &view.source, 0.8),
            );
            break;
        }
    }
    append(&mut fields, first_date_field(views, "data", 0.8));
    fields
}

fn extract_generic(views: &[PageView]) -> Vec<FieldInput> {
    // Python parity: types without a dedicated extractor (fotos,
    // art_crt, plano_trabalho, outro) propose nothing; operator
    // values still merge on top in the intake flow.
    let _ = views;
    Vec::new()
}

/// Proposes fields for one document from its recognized page texts.
///
/// Unknown type ids (not in the catalog) and catalog types without a
/// dedicated extractor yield no proposals.
#[must_use]
pub fn extract_fields(doc_type_id: &str, pages: &[RecognizedPage]) -> Vec<FieldInput> {
    if pages.is_empty() || get_type(doc_type_id).is_none() {
        return Vec::new();
    }
    let views = make_views(pages);
    match doc_type_id {
        "nota_liquidacao" => extract_nota_liquidacao(&views),
        "nota_empenho" => extract_nota_empenho(&views),
        "nota_anulacao_empenho" => extract_nota_anulacao(&views),
        "nfe" => extract_nfe(&views),
        "nfse" => extract_nfse(&views),
        "cartao_cnpj" => extract_cartao_cnpj(&views),
        "ordem_compra_servico" => extract_ordem(&views),
        "nota_despesa_extra" => extract_nde(&views),
        "guia_iss" => extract_guia(&views, "ISS"),
        "guia_irrf" => extract_guia(&views, "IRRF"),
        "guia_inss" => extract_guia(&views, "INSS"),
        "relatorio_medicao" => extract_relatorio_medicao(&views),
        "boletim_medicao" => extract_boletim_medicao(&views),
        "contrato" | "aditivo" => extract_contrato(&views),
        "comprovante_pagamento" => extract_comprovante(&views),
        "solicitacao_compra_servico" => extract_solicitacao(&views),
        "licitacao" => extract_licitacao(&views),
        _ => extract_generic(&views),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fictitious synthetic values, generated for tests only (mirrors the
    // Python fixtures on `main` with the check digits computed here).
    fn cnpj_from_base(base12: &str) -> String {
        let mut digits: Vec<u32> = base12.chars().filter_map(|ch| ch.to_digit(10)).collect();
        for start_weight in [5_u32, 6] {
            let weights: Vec<u32> = if start_weight == 5 {
                vec![5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
            } else {
                vec![6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
            };
            let total: u32 = digits
                .iter()
                .zip(weights.iter())
                .map(|(digit, weight)| digit * weight)
                .sum();
            let remainder = total % 11;
            digits.push(if remainder < 2 { 0 } else { 11 - remainder });
        }
        let joined: String = digits.iter().map(|d| d.to_string()).collect();
        format_cnpj(&joined)
    }

    fn nfe_key(cnpj_digits: &str) -> String {
        let base = format!("422601{cnpj_digits}55{:03}{:09}1{:08}", 1, 55, 1);
        let mut total = 0_u32;
        let mut weight = 2_u32;
        for ch in base.chars().rev() {
            total += ch.to_digit(10).expect("digit") * weight;
            weight = if weight == 9 { 2 } else { weight + 1 };
        }
        let remainder = total % 11;
        let check = if remainder < 2 { 0 } else { 11 - remainder };
        format!("{base}{check}")
    }

    fn page(text: &str) -> RecognizedPage {
        RecognizedPage {
            page_number: 1,
            text: text.to_owned(),
            confidence: 1.0,
            source: "fake-text".to_owned(),
        }
    }

    fn value<'a>(fields: &'a [FieldInput], name: &str) -> Option<&'a str> {
        fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.value.as_str())
    }

    #[test]
    fn parsers_normalize_currency_and_dates() {
        assert_eq!(parse_brl("R$ 1.234,56").as_deref(), Some("1234.56"));
        assert_eq!(parse_brl("990,00").as_deref(), Some("990.00"));
        assert_eq!(parse_brl("10,00").as_deref(), Some("10.00"));
        assert_eq!(parse_brl("0,00").as_deref(), Some("0.00"));
        assert_eq!(
            parse_date_iso("emissao em 05/01/2026").as_deref(),
            Some("2026-01-05")
        );
        assert_eq!(parse_date_iso("2026-01-05").as_deref(), Some("2026-01-05"));
        assert_eq!(parse_date_iso("31/02/2026"), None);
        // Rounding is half-to-even (Python Decimal parity); the sign
        // is preserved; currency tokens may carry a leading minus.
        assert_eq!(parse_brl("1,225").as_deref(), Some("1.22"));
        assert_eq!(parse_brl("1,235").as_deref(), Some("1.24"));
        assert_eq!(parse_brl("-1.234,56").as_deref(), Some("-1234.56"));
        assert_eq!(parse_brl("\u{2212}10,00").as_deref(), Some("-10.00"));
        assert_eq!(parse_brl(".5").as_deref(), Some("5.00"));
        assert_eq!(
            scan_currencies("VALOR: -1.234,56"),
            vec!["-1.234,56".to_owned()]
        );
        assert!(scan_currencies("99999999999999999999,00").is_empty());
        assert_eq!(normalize("Liquidação É"), "liquidacao e");
        // Collapsed blanks and combining marks (NFD text) fold the same.
        assert_eq!(normalize("VALOR  LI\u{0301}QUIDO"), "valor liquido");
    }

    #[test]
    fn liquidacao_extraction() {
        let supplier = cnpj_from_base("112223330001");
        let text = format!(
            "Nota de Liquidacao\n1234/2026\n10/01/2026\n20/01/2026\n100-1/2026\n\
             Credor: 999 - FORNECEDOR TESTE LTDA\nCNPJ/CPF: {supplier}\n\
             VALOR LIQUIDADO:\n1.000,00\nVALOR RETIDO:\n10,00\nVALOR LIQUIDO:\n990,00\n\
             Valor do Empenho:\n1.000,00"
        );
        let fields = extract_fields("nota_liquidacao", &[page(&text)]);
        assert_eq!(value(&fields, "numero"), Some("1234/2026"));
        assert_eq!(value(&fields, "data"), Some("2026-01-10"));
        assert_eq!(value(&fields, "data_vencimento"), Some("2026-01-20"));
        assert_eq!(value(&fields, "empenho"), Some("100-1/2026"));
        assert_eq!(value(&fields, "valor_liquido"), Some("990.00"));
        assert_eq!(value(&fields, "valor_retido"), Some("10.00"));
        assert_eq!(value(&fields, "valor_liquidado"), Some("1000.00"));
    }

    #[test]
    fn empenho_nfse_nde_and_receipt_extraction() {
        let supplier = cnpj_from_base("112223330001");
        let municipality = cnpj_from_base("445556660001");
        let empenho = format!(
            "NOTA DE EMPENHO\n100-1/2026\nData de Emissao:\n05/01/2026\n\
             VALOR DESTE EMPENHO:\n1.000,00\nCNPJ: {supplier}"
        );
        let fields = extract_fields("nota_empenho", &[page(&empenho)]);
        assert_eq!(value(&fields, "numero"), Some("100-1/2026"));
        assert_eq!(value(&fields, "data"), Some("2026-01-05"));
        assert_eq!(value(&fields, "valor"), Some("1000.00"));
        assert_eq!(value(&fields, "cnpj"), Some(supplier.as_str()));

        let nfse = format!(
            "NUMERO DA NFS-e\n55\nDATA E HORA DA EMISSAO DA NFS-e\n15/01/2026 10:00:00\n\
             PRESTADOR\n{supplier}\nTOMADOR\n{municipality}\nVALOR TOTAL DA NFS-e\nR$ 1.000,00"
        );
        let fields = extract_fields("nfse", &[page(&nfse)]);
        assert_eq!(value(&fields, "numero"), Some("55"));
        assert_eq!(value(&fields, "data_emissao"), Some("2026-01-15"));
        assert_eq!(value(&fields, "valor_total"), Some("1000.00"));
        assert_eq!(value(&fields, "cnpj_prestador"), Some(supplier.as_str()));

        let nde = format!(
            "Data Emissao: 15/01/2026\nN. / ANO:\n10/2026\nValor Nota:\n10,00\n\
             Credor: MUNICIPIO DE TESTE\nCPF/CNPJ: {municipality}\n\
             Retencao referente a Nota Fiscal de Prestacao de Servico n 55\n\
             Destin. Recursos: FUNDO TESTE"
        );
        let fields = extract_fields("nota_despesa_extra", &[page(&nde)]);
        assert_eq!(value(&fields, "numero"), Some("10/2026"));
        assert_eq!(value(&fields, "data"), Some("2026-01-15"));
        assert_eq!(value(&fields, "valor"), Some("10.00"));
        assert_eq!(value(&fields, "documento_fiscal_numero"), Some("55"));
        assert_eq!(value(&fields, "destinacao"), Some("FUNDO TESTE"));

        let receipt = format!(
            "COMPROVANTE DE PAGAMENTO\nBanco do Brasil\nDATA DO PAGAMENTO\n20/01/2026\n\
             VALOR DO DOCUMENTO\n990,00\nCNPJ: {supplier}"
        );
        let fields = extract_fields("comprovante_pagamento", &[page(&receipt)]);
        assert_eq!(value(&fields, "data"), Some("2026-01-20"));
        assert_eq!(value(&fields, "valor"), Some("990.00"));
        assert_eq!(value(&fields, "banco"), Some("Banco do Brasil"));
    }

    #[test]
    fn nfe_key_and_cnpj_validators_and_extraction() {
        let supplier = cnpj_from_base("112223330001");
        assert!(cnpj_is_valid(&supplier));
        let digits: String = supplier.chars().filter(|ch| ch.is_ascii_digit()).collect();
        let key = nfe_key(&digits);
        assert_eq!(key.len(), 44);
        assert!(nfe_key_is_valid(&key));
        assert!(!nfe_key_is_valid(&"0".repeat(44)));

        let grouped = key
            .as_bytes()
            .chunks(4)
            .map(|chunk| std::str::from_utf8(chunk).expect("utf8"))
            .collect::<Vec<_>>()
            .join(" ");
        let text = format!(
            "DANFE\nCHAVE DE ACESSO\n{grouped}\nNumero NF-e\n55\nData de Emissao\n15/01/2026\n\
             Valor Total da Nota Fiscal\n1.000,00\nEmitente\n{supplier}"
        );
        let fields = extract_fields("nfe", &[page(&text)]);
        assert_eq!(value(&fields, "chave_acesso"), Some(key.as_str()));
        assert_eq!(value(&fields, "numero"), Some("000000055"));
        assert_eq!(value(&fields, "data_emissao"), Some("2026-01-15"));
        assert_eq!(value(&fields, "valor_total"), Some("1000.00"));
    }

    #[test]
    fn labeled_text_survives_leading_and_repeated_spaces() {
        let text = "  NOTA DE EMPENHO\n100-1/2026\nData de Emissao:\n05/01/2026\n\
            VALOR DESTE EMPENHO:\n1.000,00\n  Credor:   FORNECEDOR TESTE LTDA";
        let fields = extract_fields("nota_empenho", &[page(text)]);
        assert_eq!(value(&fields, "credor"), Some("FORNECEDOR TESTE LTDA"));
    }

    #[test]
    fn fiscal_number_matcher_rejects_dates() {
        let find = |text: &str| kind_find(Kind::FiscalNumber, text, text);
        assert_eq!(find("nota fiscal: 05/01/2026 55"), None);
        assert_eq!(find("nota fiscal: 05 / 01 / 2026"), None);
        assert_eq!(find("nota fiscal: 10/2026"), None);
        assert_eq!(find("nota fiscal: 2026-01-05"), None);
        assert_eq!(find("nota fiscal: 55"), Some("55".to_owned()));
        assert_eq!(find("nota fiscal n 55"), Some("55".to_owned()));
        assert_eq!(find("nota fiscal no 55"), Some("55".to_owned()));
        assert_eq!(find("nota fiscal n° 55"), Some("55".to_owned()));
        assert_eq!(find("nota fiscal n ° 55"), Some("55".to_owned()));
    }

    #[test]
    fn contrato_numero_com_no() {
        let text = "CONTRATO Nº 12/2026\nData: 01/01/2026\nValor Total: 5.000,00\n\
            Contratante: MUNICIPIO DE TESTE";
        let fields = extract_fields("contrato", &[page(text)]);
        assert_eq!(value(&fields, "numero"), Some("12/2026"));
        assert_eq!(value(&fields, "data"), Some("2026-01-01"));
        assert_eq!(value(&fields, "valor"), Some("5000.00"));
    }

    #[test]
    fn unknown_type_and_empty_pages_propose_nothing() {
        assert!(extract_fields("tipo_inexistente", &[page("numero 1/2026")]).is_empty());
        assert!(extract_fields("nota_empenho", &[]).is_empty());
    }
}
