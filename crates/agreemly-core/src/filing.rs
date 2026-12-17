//! Physical filing: convenio folder trees and document file names.
//!
//! The layout follows the operator's manual pattern: a convenio folder
//! holding the standard subfolders from [`crate::catalog::CONVENIO_FOLDERS`],
//! documents that have no standard subfolder at the convenio root, and
//! files named `{identifier} - {document label}.pdf`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::{CONVENIO_FOLDERS, DocumentType};
use crate::{FieldInput, Result};

const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitizes one path component, mirroring the Python `safe_component`:
/// invalid filename characters become `-`, whitespace collapses, Windows
/// reserved names are prefixed, and the result is truncated.
pub fn safe_component(value: &str, max_length: usize) -> String {
    let replaced: String = value
        .chars()
        .map(|ch| {
            if INVALID_FILENAME.contains(&ch) || ch.is_control() {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|ch| ch == ' ' || ch == '.');
    let mut text = if trimmed.is_empty() {
        "_".to_owned()
    } else {
        trimmed.to_owned()
    };
    let stem = text.split('.').next().unwrap_or(&text);
    if RESERVED_NAMES.contains(&stem.to_uppercase().as_str()) {
        text = format!("_{text}");
    }
    // Truncate by encoded byte budget (not char count) so multi-byte
    // values stay within filesystem NAME_MAX limits.
    let mut truncated = String::new();
    let mut budget = 0_usize;
    for ch in text.chars() {
        budget += ch.len_utf8();
        if budget > max_length {
            break;
        }
        truncated.push(ch);
    }
    let result = truncated.trim_end_matches([' ', '.']);
    if result.is_empty() {
        "_".to_owned()
    } else {
        result.to_owned()
    }
}

const INVALID_FILENAME: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Creates the convenio folder and its standard subfolders. Idempotent.
pub fn ensure_convenio_tree(convenio_folder: &Path) -> Result<Vec<PathBuf>> {
    let mut created = Vec::with_capacity(CONVENIO_FOLDERS.len() + 1);
    fs::create_dir_all(convenio_folder)?;
    created.push(convenio_folder.to_path_buf());
    for folder in CONVENIO_FOLDERS {
        let path = convenio_folder.join(folder);
        fs::create_dir_all(&path)?;
        created.push(path);
    }
    Ok(created)
}

/// Directory where a document of this type is filed inside a convenio.
pub fn document_dir(convenio_folder: &Path, doc_type: &DocumentType) -> PathBuf {
    doc_type.folder_modelo.map_or_else(
        || convenio_folder.to_path_buf(),
        |folder| convenio_folder.join(folder),
    )
}

fn field_value<'a>(fields: &'a [FieldInput], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|field| field.name == name && !field.value.trim().is_empty())
        .map(|field| field.value.as_str())
}

/// Builds the file name for a document from its confirmed fields.
///
/// The identifier comes from the type's identifier field, falling back to
/// the usual identification fields. Payment receipts additionally include
/// the optional `descricao` field, mirroring the manual pattern.
pub fn document_file_name(doc_type: &DocumentType, fields: &[FieldInput]) -> String {
    let mut chain: Vec<&str> = Vec::new();
    if let Some(identifier) = doc_type.identifier_field {
        chain.push(identifier);
    }
    chain.extend(["numero", "chave_acesso", "codigo", "referencia", "cnpj"]);
    let identifier = chain.iter().find_map(|name| field_value(fields, name));
    let label = safe_component(doc_type.file_label_pt, 80);
    let stem = match (doc_type.id, identifier) {
        ("comprovante_pagamento", Some(code)) => match field_value(fields, "descricao") {
            Some(description) => format!(
                "{} - {} - {label}",
                safe_component(code, 60),
                safe_component(description, 80)
            ),
            None => format!("{} - {label}", safe_component(code, 60)),
        },
        (_, Some(id)) => format!("{} - {label}", safe_component(id, 80)),
        (_, None) => label,
    };
    format!("{}.pdf", safe_component(&stem, 180))
}

/// Returns `dir/file_name`, appending `-2`, `-3`, … while the path
/// exists. The chosen name is reserved atomically with `create_new`
/// (an empty placeholder the caller's rename replaces), so concurrent
/// confirmations cannot pick the same target.
pub fn unique_path(dir: &Path, file_name: &str) -> Result<PathBuf> {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("documento");
    let extension = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("pdf");
    let mut candidate = dir.join(file_name);
    let mut counter = 1_u32;
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_reserved) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                counter += 1;
                candidate = dir.join(format!("{stem}-{counter}.{extension}"));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::get_type;

    fn field(name: &str, value: &str) -> FieldInput {
        FieldInput {
            name: name.to_owned(),
            value: value.to_owned(),
            source: "user".to_owned(),
            confidence: 1.0,
        }
    }

    #[test]
    fn creates_the_standard_tree_idempotently() {
        let dir = tempfile::tempdir().expect("tempdir");
        let convenio = dir.path().join("convenio");
        let created = ensure_convenio_tree(&convenio).expect("tree");
        assert_eq!(created.len(), CONVENIO_FOLDERS.len() + 1);
        for folder in CONVENIO_FOLDERS {
            assert!(convenio.join(folder).is_dir(), "{folder}");
        }
        ensure_convenio_tree(&convenio).expect("tree again");
    }

    #[test]
    fn names_empenho_from_its_number() {
        // Fictitious synthetic value.
        let doc_type = get_type("nota_empenho").expect("type");
        let fields = vec![field("numero", "0001-1-2099"), field("valor", "1.000,00")];
        assert_eq!(
            document_file_name(doc_type, &fields),
            "0001-1-2099 - Nota de Empenho.pdf"
        );
    }

    #[test]
    fn names_comprovante_with_optional_description() {
        let doc_type = get_type("comprovante_pagamento").expect("type");
        let bare = vec![field("codigo", "000001")];
        assert_eq!(
            document_file_name(doc_type, &bare),
            "000001 - Comprovante de Transferência.pdf"
        );
        let described = vec![
            field("codigo", "000001"),
            field("descricao", "Nota Fiscal 42"),
        ];
        assert_eq!(
            document_file_name(doc_type, &described),
            "000001 - Nota Fiscal 42 - Comprovante de Transferência.pdf"
        );
    }

    #[test]
    fn sanitizes_hostile_identifiers() {
        let doc_type = get_type("nota_empenho").expect("type");
        let fields = vec![field("numero", " 12/34:56  ")];
        let name = document_file_name(doc_type, &fields);
        assert!(!name.contains('/'), "{name}");
        assert!(!name.contains(':'), "{name}");
        assert!(name.ends_with(".pdf"), "{name}");
    }

    #[test]
    fn sanitizes_control_characters_and_truncates_by_bytes() {
        let cleaned = safe_component("a\u{1b}b\u{01}c", 80);
        assert_eq!(cleaned, "a-b-c");
        let long = safe_component(&"é".repeat(200), 60);
        assert!(long.len() <= 60, "{}", long.len());
        assert!(long.chars().count() >= 29);
    }

    #[test]
    fn unique_path_avoids_collisions() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("a.pdf"), b"x").expect("write");
        assert_eq!(
            unique_path(dir.path(), "a.pdf")
                .expect("unique path")
                .file_name()
                .expect("name"),
            "a-2.pdf"
        );
    }
}
