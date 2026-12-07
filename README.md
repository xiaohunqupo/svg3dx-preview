<p align="center">
  <img src="assets/title.png" alt="svg 3dx preview" width="360"/>
</p>

# svg3dx-preview

[中文](README.zh-CN.md) | English

[![crates.io](https://img.shields.io/crates/v/svg3dx-preview.svg)](https://crates.io/crates/svg3dx-preview)
[![docs.rs](https://docs.rs/svg3dx-preview/badge.svg)](https://docs.rs/svg3dx-preview)
[![CI](https://github.com/xiaohunqupo/svg3dx-preview/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaohunqupo/svg3dx-preview/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20MulanPSL--2.0-blue.svg)](LICENSE-MIT)

Headless **PNG preview** library for svg3dx: open `.svg3dx` / `.svg3dxz`, evaluate via [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core), mesh + CPU-rasterize to PNG. Ships a CLI plus **WASM** and **C ABI** — **no Node.js**.

Interactive viewing stays in [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer); embeddable browse/edit pages are the [svg3dx-studio](https://www.npmjs.com/package/svg3dx-studio) page library.

## Related libraries

| Repository | Role |
|------------|------|
| [svg3dx](https://github.com/xiaohunqupo/svg3dx) | Format specification and samples (`SVG3DX_ROOT`) |
| [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core) | Parse / evaluate + WASM + C ABI |
| [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer) | Embeddable **viewer component** |
| [svg3dx-studio](https://github.com/xiaohunqupo/svg3dx-studio) | **svg3dx editor** (Vue page library) |
| **svg3dx-preview** (this repo) | Headless PNG preview + CLI + WASM / C ABI |

## Architecture

```
.svg3dx / .svg3dxz
        │
        ▼
 svg3dx-core (eval)  →  EvaluationResult
        │
        ▼
 svg3dx-preview      →  mesh (Fast|Near) → CPU raster (+ SSAA) → PNG
        │
   ┌────┴────┐
 WASM FFI   C ABI / CLI
```

Parse/evaluate is reused from core only. Meshing, camera (viewer iso), lighting, and rasterization live here.

## Quality modes

| Mode | Use | Behavior |
|------|-----|----------|
| **fast** | thumbnails | Lower tessellation; constructs / package-less glTF → AABB placeholders |
| **near** | higher-fidelity stills | Denser solids; loads glTF from `.svg3dxz` assets (Y-up → Z-up) |

Boolean ops are drawn as stacked operands (**no real CSG**). Full solids/booleans belong to CAD hosts (OCCT, etc.). Curves (line / arc / path) are drawn as screen-space strokes (like the viewer’s `THREE.Line`), not tubes.

## Repository layout

```
svg3dx-preview/
├── assets/                     # Logo and title artwork
├── crates/
│   ├── svg3dx-preview/         # open → mesh → raster → PNG
│   ├── svg3dx-preview-cli/     # svg3dx-preview-cli
│   ├── svg3dx-preview-ffi-c/   # C ABI → svg3dx_preview.dll
│   └── svg3dx-preview-ffi-wasm/
├── cpp/                        # svg3dx_preview.h + dump_preview
├── scripts/
│   ├── build-release.ps1
│   └── generate-c-header.ps1 / .sh
└── docs/
```

Samples: `../svg3dx/samples`.

## Build

```powershell
.\scripts\build-release.ps1
```

This runs tests → CLI → C DLL → **cbindgen → `cpp/include/svg3dx_preview.h`** → CMake `dump_preview` → wasm-pack → `pkg/`.

Or manually:

```bash
cargo test -p svg3dx-preview
cargo build -p svg3dx-preview-cli --release
cargo build -p svg3dx-preview-ffi-c --release
# Header: .\scripts\generate-c-header.ps1  or  ./scripts/generate-c-header.sh
wasm-pack build crates/svg3dx-preview-ffi-wasm --target bundler --out-dir pkg --out-name svg3dx_preview_ffi_wasm
cmake -S cpp -B cpp/build && cmake --build cpp/build --config Release
```

## CI

GitHub Actions (`.github/workflows/ci.yml`) on `main` / PR:

1. Checkout sibling `svg3dx-core` (path dep) + `svg3dx` (samples)
2. `cargo test` + release CLI / C ABI builds
3. `./scripts/generate-c-header.sh --check` (header drift)
4. CMake `dump_preview` + CLI smoke against the official box sample
5. `wasm-pack` → `pkg/`
6. Upload `pkg/`, `svg3dx_preview.h`, `.so`, CLI, `dump_preview`

## Releases (native binaries)

Pushing a `v*` tag runs [`.github/workflows/release.yml`](.github/workflows/release.yml) on **GitHub Actions** (not your laptop) and attaches zips to the [GitHub Release](https://github.com/xiaohunqupo/svg3dx-preview/releases).

Runners are pinned for broader compatibility (not `*-latest`): **`windows-2022`** (Visual Studio **2022** / MSVC) and **`ubuntu-22.04`**.

| Asset | Contents |
|-------|----------|
| `svg3dx-preview-v*-windows-x64.zip` | `svg3dx_preview.dll` + import lib + CLI + `dump_preview.exe` + header |
| `svg3dx-preview-v*-linux-x64.zip` | `libsvg3dx_preview.so` + CLI + `dump_preview` + header |

Publish order: tag → wait for Release assets → `cargo publish -p svg3dx-preview`. Re-run / backfill via Actions **workflow_dispatch** with the tag name.

## CLI

```powershell
.\target\release\svg3dx-preview-cli.exe ..\svg3dx\samples\draft-0.2\draft-0.2-box.svg3dx `
  -o box.png --quality fast --size 512

.\target\release\svg3dx-preview-cli.exe ..\svg3dx\samples\draft-0.2\draft-0.2-gltf.svg3dxz `
  -o gltf.png --quality near
```

## Library

```rust
use svg3dx_preview::{preview_file, PreviewOptions, PreviewQuality};

let opts = PreviewOptions {
    quality: PreviewQuality::Near,
    width: 512,
    height: 512,
    ..PreviewOptions::default()
};
let out = preview_file("model.svg3dxz", &opts)?;
// out.png, out.warnings
```

Active-model `<s3dx:use>` transforms follow the same contract as svg3dx-viewer.

## FFI

- **C**: `svg3dx_preview_file` / `svg3dx_preview_bytes` → PNG buffer; on `NULL` see `svg3dx_preview_last_error` (`cpp/include/svg3dx_preview.h`)
- **WASM**: `preview_bytes(...)` → `Uint8Array`; throws a string on failure

## Non-goals

- Not a replacement for the interactive viewer / studio page library
- No OCCT / real boolean kernels
- No Node / Puppeteer / Three.js capture path

## Multi-repo layout

See [docs/REPOS.md](docs/REPOS.md).

## License

[MIT](LICENSE-MIT) OR [MulanPSL-2.0](LICENSE-MulanPSL-2.0) (same as the format repo).
