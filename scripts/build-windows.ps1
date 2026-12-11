# Builds the app and the installer on Windows.
# Output: dist\BermudaPOS-Setup.exe
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
cargo build --release -p kasir
$env:POS_PAYLOAD = "$PWD\target\release\kasir.exe"
cargo build --release -p pos-setup
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\pos-setup.exe "dist\BermudaPOS-Setup.exe" -Force
Write-Host "Built dist\BermudaPOS-Setup.exe"
