$ErrorActionPreference = "Stop"

uv sync --all-extras
uv run python scripts/prepare_models.py
uv run pyinstaller --noconfirm --clean agreemly.spec

if (Test-Path "dist/agreemly-windows.zip") {
    Remove-Item "dist/agreemly-windows.zip"
}
Copy-Item "packaging/LEIA-ME.txt" "dist/agreemly/LEIA-ME.txt"
Compress-Archive -Path "dist/agreemly/*" -DestinationPath "dist/agreemly-windows.zip"
Write-Host "portable build: dist/agreemly-windows.zip"
