# Assemble a native release zip for Windows.
# Usage: .\scripts\package-native-release.ps1 -Version 0.2.6 -OutDir .\dist
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [Parameter(Mandatory = $true)][string]$OutDir
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }

$Stage = Join-Path $OutDir "stage"
$ZipName = "svg3dx-preview-v$Version-windows-x64.zip"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "include"), (Join-Path $Stage "lib"), (Join-Path $Stage "bin") | Out-Null

Copy-Item (Join-Path $Root "cpp\include\svg3dx_preview.h") (Join-Path $Stage "include\")
$Dll = Join-Path $TargetDir "release\svg3dx_preview.dll"
$Implib = Join-Path $TargetDir "release\svg3dx_preview.dll.lib"
$Cli = Join-Path $TargetDir "release\svg3dx-preview-cli.exe"
if (-not (Test-Path $Dll)) { throw "Missing $Dll" }
if (-not (Test-Path $Cli)) { throw "Missing $Cli" }
Copy-Item $Dll (Join-Path $Stage "bin\")
Copy-Item $Cli (Join-Path $Stage "bin\")
if (Test-Path $Implib) {
  Copy-Item $Implib (Join-Path $Stage "lib\svg3dx_preview.dll.lib")
} else {
  Write-Warning "Import lib not found: $Implib (DLL-only package)"
}

$DumpCandidates = @(
  (Join-Path $Root "cpp\build\Release\dump_preview.exe"),
  (Join-Path $Root "cpp\build\dump_preview.exe")
)
$Dump = $DumpCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Dump) { throw "dump_preview.exe not found under cpp/build" }
Copy-Item $Dump (Join-Path $Stage "bin\dump_preview.exe")

@"
svg3dx-preview v$Version — Windows x64 native C ABI + CLI

Contents:
  include/svg3dx_preview.h
  bin/svg3dx_preview.dll
  lib/svg3dx_preview.dll.lib
  bin/svg3dx-preview-cli.exe
  bin/dump_preview.exe

Smoke:
  .\bin\svg3dx-preview-cli.exe path\to\file.svg3dx -o out.png --quality fast --size 256
  .\bin\dump_preview.exe path\to\file.svg3dx -o out.png --dll .\bin\svg3dx_preview.dll

Toolchain: $(if ($env:TOOLCHAIN_NOTE) { $env:TOOLCHAIN_NOTE } else { "unspecified" })

Docs: https://github.com/xiaohunqupo/svg3dx-preview
crates.io: https://crates.io/crates/svg3dx-preview
"@ | Set-Content -Encoding utf8 (Join-Path $Stage "README.txt")

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$ZipPath = Join-Path $OutDir $ZipName
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $ZipPath
Write-Host "Wrote $ZipPath"
