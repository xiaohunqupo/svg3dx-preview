# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Supersampling via `ssaa_factor` on quality settings

### Changed

- Camera, depth, and mesh winding aligned with the viewer
- `svg3dx-core` dependency is `0.1.2` (this package is not yet on draft 0.2)

## [0.1.0] - 2026-11-24

### Added

- Headless PNG preview pipeline: `svg3dx-core` eval → mesh → CPU raster → PNG
- Quality modes `fast` / `near` (`PreviewQuality`)
- Rust API: `preview_file` / `preview_document_bytes` → `PreviewOutput { png, warnings }`
- CLI `svg3dx-preview-cli` (`--quality`, `--size`, `--param`, `--model`)
- C ABI (`svg3dx_preview_*`) + `svg3dx_preview_last_error`; cbindgen header; `dump_preview` example
- WASM `preview_bytes` via wasm-bindgen / wasm-pack
- Viewer-aligned camera iso (`DEFAULT_EYE_OFFSET`), key/fill/hemi lighting, 4× SSAA
- Active-model `<s3dx:use>` transforms; glTF Y-up → Z-up + default scene walk
- Curve tubes for `line` / `arc` / `path`; solid primitives; construct AABB placeholders

[0.1.0]: https://github.com/xiaohunqupo/svg3dx-preview/releases/tag/v0.1.0
