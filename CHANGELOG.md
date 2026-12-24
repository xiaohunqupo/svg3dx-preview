# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

`0.2.x` tracks svg3dx draft 0.2. The last number is the patch.

## [Unreleased]

## [0.2.16] - 2026-12-24

### Added

- Section SVG `<text>` and `<s3dx:text>` mesh from OTF/TTF glyph outlines, with default Noto Sans SC and document font sidecars
- Sweep skins every closed section island, so multi-character and multi-circle profiles keep all loops

### Changed

- `<s3dx:text>` ignores `opacity`; glyph alpha is `fill` A times material color A
- Section SVG `<text>` and `<s3dx:text>` honor `dominant-baseline` together with `text-anchor` when placing `(x, y)`
- An unrecognized `dominant-baseline` warns and uses `alphabetic`
- Depends on `svg3dx-core` 0.2.16
- CI / release pin `svg3dx-core` checkout to `v0.2.16`

### Fixed

- Loft keeps already-sampled rings (including glyph outlines) instead of subdividing every chord
- Nonzero glyph fill keeps solid islands inside holes, so characters such as 回, 日, and 国 retain their inner strokes

## [0.2.15] - 2026-12-22

### Changed

- Depends on `svg3dx-core` 0.2.15
- CI / release pin `svg3dx-core` checkout to `v0.2.15`

## [0.2.14] - 2026-12-19

### Added

- Section primitive meshing via `earcutr`, including holed extrude / revolve end caps (`fill-rule`)
- Open section-curve stroke wires for Section / Extrude / Loft (non-closed section contours visible in preview)

### Changed

- Depends on `svg3dx-core` 0.2.14
- CI / release pin `svg3dx-core` checkout to `v0.2.14`

## [0.2.13] - 2026-12-16

### Added

- Nested `<s3dx:svg3dx>` recipes: load sibling / package recipe XML, pass through `DocumentSession::set_nested_documents`, and expand `GeometryInstruction::Svg3dxRef` from `EvaluationResult.nested` (aligns with core 0.2.12 / viewer 0.2.17)

### Changed

- Depends on `svg3dx-core` 0.2.12
- Box meshes bake `lengthVec` / `widthVec` with the corner at the origin (viewer-aligned); pyramid base is centered in XY
- Non-positive length / diameter / radius / height (and `angle="0"` on sector-cylinder / torus / revolve) skip meshing instead of clamping (spec §3.2.2; cone `topDiameter="0"` stays valid)
- CI / release pin `svg3dx-core` checkout to `v0.2.12`

## [0.2.12] - 2026-12-12

### Changed

- Loft/sweep mesh quality: interpolate section-frame tangents on gentle chords with sharp-corner miter fallback
- Guided shading vertex normals; flat end caps on loft/sweep

## [0.2.11] - 2026-12-12

### Changed

- Depends on `svg3dx-core` 0.2.11 (`roxmltree` 0.21 and transitive crate refresh)

## [0.2.10] - 2026-12-11

### Added

- Sweep/loft path meshing with arc-aware polyline sampling and section-frame helpers
- Sweep/pipe corner filleting from profile reach and minimum edge length (avoids self-intersection)

### Fixed

- Do not mesh unknown/`Other` primitives as AABB boxes (aligns with viewer: positioning points are not drawn)
- SVG path sections: support Q/S/T/A and split subpaths on `M`/`m`; extrude all closed rings (islands)
- Fast quality docs no longer claim constructs become AABB placeholders
- glTF load failures in Near mode emit a preview warning before falling back to AABB
- `docs/REPOS.md` core version; drop unused `SVG3DX_CORE_ROOT` note

### Changed

- Depends on `svg3dx-core` 0.2.10
- Material map warnings come from the mesh pass (no second `MaterialLibrary` build)
- FFI rejects unknown `quality` strings instead of silently using Fast

## [0.2.9] - 2026-12-10

### Changed

- Depends on `svg3dx-core` 0.2.9
- Prism mesh uses `sides` / `radius` / `height` (regular n-gon)

## [0.2.8] - 2026-12-10

### Changed

- Depends on `svg3dx-core` 0.2.8

## [0.2.7] - 2026-12-08

### Changed

- Depends on `svg3dx-core` 0.2.7

## [0.2.6] - 2026-12-07

### Changed

- Depends on `svg3dx-core` 0.2.6

## [0.2.5] - 2026-12-05

### Changed

- Depends on `svg3dx-core` 0.2.5

## [0.2.4] - 2026-12-03

### Added

- Soft-raster approximations for draft 0.2 emissive / transmission on custom materials; unsupported texture-map refs surface as preview warnings

### Changed

- Depends on `svg3dx-core` 0.2.4
- Cylinder / cone / sector-cylinder mesh use `diameter` + `height` (Z-up, bottom at origin), matching draft 0.2 / viewer; legacy `bottomCenterPt` / `topCenterPt` still accepted

## [0.2.3] - 2026-12-02

### Changed

- Depends on `svg3dx-core` 0.2.3

## [0.2.2] - 2026-12-01

### Changed

- Depends on `svg3dx-core` 0.2.2
- Docs, tests, and CLI examples aligned with draft 0.2 sample paths and namespaces

## [0.2.1] - 2026-11-30

### Changed

- Depends on `svg3dx-core` 0.2.1
- Inherits CSS Values Level 4 math functions from `svg3dx-core` expression evaluation (no local evaluator)

## [0.2.0] - 2026-11-27

Aligned with svg3dx draft 0.2 via `svg3dx-core` 0.2.0. Positioning points are not meshed. A leftover `<s3dx:exp>` node is ignored by the engine.

### Added

- Supersampling via `ssaa_factor` on quality settings

### Changed

- Camera, depth, and mesh winding aligned with the viewer
- Depends on `svg3dx-core` 0.2.0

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

[0.2.16]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.15...v0.2.16
[0.2.15]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.14...v0.2.15
[0.2.14]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.13...v0.2.14
[0.2.13]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.12...v0.2.13
[0.2.12]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.11...v0.2.12
[0.2.11]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.10...v0.2.11
[0.2.10]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.9...v0.2.10
[0.2.9]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.8...v0.2.9
[0.2.8]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.7...v0.2.8
[0.2.7]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/xiaohunqupo/svg3dx-preview/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/xiaohunqupo/svg3dx-preview/releases/tag/v0.1.0
