$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path

if (-not (Get-Command cbindgen -ErrorAction SilentlyContinue)) {
  cargo install cbindgen --locked
}

$out = Join-Path $Root "cpp\include\svg3dx_preview.h"
$config = Join-Path $Root "crates\svg3dx-preview-ffi-c\cbindgen.toml"
$crate = Join-Path $Root "crates\svg3dx-preview-ffi-c"

Write-Host "==> cbindgen -> $out"
cbindgen --config $config --crate svg3dx-preview-ffi-c --output $out -- $crate
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "wrote $out"
