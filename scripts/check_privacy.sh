#!/usr/bin/env bash
# Fail when tracked files contain documents, real personal data or network clients.
# Shell port of the former Python privacy check; patterns kept in sync by hand.

set -u
cd "$(dirname "$0")/.." || exit 1

errors=0
fail() {
    echo "privacy: $*" >&2
    errors=1
}

is_listed() {
    [ -n "$2" ] || return 1
    case " $1 " in
        *" $2 "*) return 0 ;;
        *) return 1 ;;
    esac
}

doc_exts=" pdf png jpg jpeg tif tiff bmp webp db sqlite sqlite3 onnx exe msi dll zip 7z tar gz dmg pkg deb rpm "
sensitive_dirs=" samples workspace data originals exports cache logs models "

if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    mapfile -t files < <(git ls-files)
else
    mapfile -t files < <(find . -type f \
        -not -path './.git/*' -not -path './target/*' -not -path './.venv/*' \
        -not -path './build/*' -not -path './dist/*' | sed 's|^\./||')
fi

cnpj_re='\b[0-9]{2}\.[0-9]{3}\.[0-9]{3}/[0-9]{4}-[0-9]{2}\b'
cpf_re='\b[0-9]{3}\.[0-9]{3}\.[0-9]{3}-[0-9]{2}\b'
network_re='reqwest|ureq|TcpStream|TcpListener|UdpSocket|hyper|isahc'

for rel in "${files[@]}"; do
    [ -n "$rel" ] || continue
    [ -f "$rel" ] || continue

    first="${rel%%/*}"
    if is_listed "$sensitive_dirs" "$first"; then
        fail "tracked sensitive directory: $rel"
        continue
    fi

    # The project logo (and its icon derivative) are the single
    # deliberately tracked images.
    if [ "$rel" = "assets/logo.png" ] || [ "$rel" = "assets/agreemly.ico" ]; then
        continue
    fi

    # Secrets files must never be tracked (only .env.example may, and
    # it is content-scanned below like any other text file). Matched
    # on the basename so nested env files are caught too.
    base="${rel##*/}"
    case "$base" in
        .env|.env.*)
            if [ "$base" != ".env.example" ]; then
                fail "tracked env file: $rel"
                continue
            fi
            ;;
    esac

    case "$rel" in
        *.*) ext="$(printf '%s' "${rel##*.}" | tr '[:upper:]' '[:lower:]')" ;;
        *) ext="" ;;
    esac

    if is_listed "$doc_exts" "$ext"; then
        fail "tracked binary file: $rel"
        continue
    fi
    # Every remaining tracked file is content-scanned (no extension
    # whitelist), so extensionless or unusual text files cannot hide
    # personal-data patterns.

    if command -v iconv >/dev/null 2>&1; then
        iconv -f UTF-8 -t UTF-8 "$rel" >/dev/null 2>&1 \
            || fail "non UTF-8 text file: $rel"
    fi

    grep -Eq "$cnpj_re" "$rel" && fail "CNPJ-like value in $rel"
    grep -Eq "$cpf_re" "$rel" && fail "CPF-like value in $rel"

    case "$rel" in
        crates/*/src/*)
            grep -Eq "$network_re" "$rel" && fail "network client reference in $rel"
            ;;
    esac
done

if [ "$errors" -ne 0 ]; then
    exit 1
fi
echo "privacy: ok"
