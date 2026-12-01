# Build svg3dx-preview release artifacts:
#   tests → CLI → C ABI DLL → cbindgen header → dump_preview → WASM pkg
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path
$env:CARGO_TARGET_DIR = Join-Path $Root "target"

Write-Host "==> cargo test svg3dx-preview"
cargo test -p svg3dx-preview
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> cargo build svg3dx-preview-cli --release"
cargo build -p svg3dx-preview-cli --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> cargo build svg3dx-preview-ffi-c --release"
cargo build -p svg3dx-preview-ffi-c --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dll = Join-Path $Root "target\release\svg3dx_preview.dll"
if (-not (Test-Path $dll)) {
  Write-Error "DLL not found: $dll"
}

Write-Host "==> generate C header (cbindgen)"
& (Join-Path $PSScriptRoot "generate-c-header.ps1")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> build dump_preview (CMake)"
$buildDir = Join-Path $Root "cpp\build"
New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
cmake -S (Join-Path $Root "cpp") -B $buildDir
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cmake --build $buildDir --config Release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> wasm-pack -> pkg/"
if (-not (Get-Command wasm-pack -ErrorAction SilentlyContinue)) {
  cargo install wasm-pack --locked
}
rustup target add wasm32-unknown-unknown | Out-Null
$pkgOut = Join-Path $Root "pkg"
wasm-pack build (Join-Path $Root "crates\svg3dx-preview-ffi-wasm") --target bundler --out-dir $pkgOut --out-name svg3dx_preview_ffi_wasm
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ""
Write-Host "Done."
Write-Host "  CLI:  target\release\svg3dx-preview-cli.exe"
Write-Host "  DLL:  $dll"
Write-Host "  HDR:  cpp\include\svg3dx_preview.h"
Write-Host "  C++:  cpp\build\Release\dump_preview.exe"
Write-Host "  WASM: pkg\"
Write-Host ""
Write-Host "Try:"
Write-Host "  .\target\release\svg3dx-preview-cli.exe ..\svg3dx\samples\draft-0.2\draft-0.2-box.svg3dx -o box.png --quality fast"
