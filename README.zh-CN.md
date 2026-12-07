<p align="center">
  <img src="assets/title.png" alt="svg 3dx preview" width="360"/>
</p>

# svg3dx-preview

[English](README.md) | 中文

[![crates.io](https://img.shields.io/crates/v/svg3dx-preview.svg)](https://crates.io/crates/svg3dx-preview)
[![docs.rs](https://docs.rs/svg3dx-preview/badge.svg)](https://docs.rs/svg3dx-preview)
[![CI](https://github.com/xiaohunqupo/svg3dx-preview/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaohunqupo/svg3dx-preview/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20MulanPSL--2.0-blue.svg)](LICENSE-MIT)

svg3dx **无头 PNG 预览**库：打开 `.svg3dx` / `.svg3dxz`，经 [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core) 求值，网格化 + CPU 光栅输出 PNG。提供 CLI，以及 **WASM** / **C ABI** — **不依赖 Node.js**。

交互式查看仍用 [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer)；可嵌入的浏览/编辑页见已发布的 [svg3dx-studio](https://www.npmjs.com/package/svg3dx-studio) 页面库。

## 关联库

| 仓库 | 职责 |
|------|------|
| [svg3dx](https://github.com/xiaohunqupo/svg3dx) | 格式规范与 samples（`SVG3DX_ROOT`） |
| [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core) | 解析求值 + WASM + C ABI |
| [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer) | 可嵌入的**查看器组件** |
| [svg3dx-studio](https://github.com/xiaohunqupo/svg3dx-studio) | **svg3dx 编辑器**（Vue 页面库） |
| **svg3dx-preview**（本仓） | 无头 PNG 预览 + CLI + WASM / C ABI |

## 架构

```
.svg3dx / .svg3dxz
        │
        ▼
 svg3dx-core（求值）  →  EvaluationResult
        │
        ▼
 svg3dx-preview       →  网格（Fast|Near）→ CPU 光栅（+ SSAA）→ PNG
        │
   ┌────┴────┐
 WASM FFI   C ABI / CLI
```

解析求值只复用 core；网格、相机（与 viewer 同 iso）、光照与光栅均在本仓。

## 质量档

| 档位 | 用途 | 行为 |
|------|------|------|
| **fast** | 缩略图 | 低细分；构造体 / 无包内资源的 glTF → AABB 占位 |
| **near** | 较高保真静帧 | 更密实体；从 `.svg3dxz` 加载 glTF（Y-up → Z-up） |

布尔以半透明叠画表示（**无真实 CSG**）。完整实体/布尔留给 CAD 宿主（OCCT 等）。曲线（line / arc / path）画成屏幕空间细线（对齐 viewer 的 `THREE.Line`），不再做成管子。

## 仓库结构

```
svg3dx-preview/
├── assets/                     # Logo 与标题图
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

示例：`../svg3dx/samples`。

## 构建

```powershell
.\scripts\build-release.ps1
```

流程：测试 → CLI → C DLL → **cbindgen 生成 `cpp/include/svg3dx_preview.h`** → CMake `dump_preview` → wasm-pack → `pkg/`。

或手动：

```bash
cargo test -p svg3dx-preview
cargo build -p svg3dx-preview-cli --release
cargo build -p svg3dx-preview-ffi-c --release
# 头文件: .\scripts\generate-c-header.ps1  或  ./scripts/generate-c-header.sh
wasm-pack build crates/svg3dx-preview-ffi-wasm --target bundler --out-dir pkg --out-name svg3dx_preview_ffi_wasm
cmake -S cpp -B cpp/build && cmake --build cpp/build --config Release
```

## CI

GitHub Actions（`.github/workflows/ci.yml`）在 `main` / PR 上：

1. 检出并列仓 `svg3dx-core`（path 依赖）+ `svg3dx`（samples）
2. `cargo test` + release CLI / C ABI
3. `./scripts/generate-c-header.sh --check`（头文件漂移检查）
4. CMake `dump_preview` + CLI 对官方 box 示例冒烟
5. `wasm-pack` → `pkg/`
6. 上传 `pkg/`、`svg3dx_preview.h`、`.so`、CLI、`dump_preview`

## Releases（原生二进制）

推送 `v*` 标签会跑 [`.github/workflows/release.yml`](.github/workflows/release.yml)，在 **GitHub Actions** 上编译（不是本机），并把 zip 挂到 [GitHub Release](https://github.com/xiaohunqupo/svg3dx-preview/releases)。

为兼容性固定较老镜像（不用 `*-latest`）：**`windows-2022`**（Visual Studio **2022** / MSVC）与 **`ubuntu-22.04`**。

| 附件 | 内容 |
|------|------|
| `svg3dx-preview-v*-windows-x64.zip` | `svg3dx_preview.dll` + import lib + CLI + `dump_preview.exe` + header |
| `svg3dx-preview-v*-linux-x64.zip` | `libsvg3dx_preview.so` + CLI + `dump_preview` + header |

发版顺序：打 tag → 等 Release 附件 → `cargo publish -p svg3dx-preview`。补发可用 Actions **workflow_dispatch** 填 tag。

## CLI

```powershell
.\target\release\svg3dx-preview-cli.exe ..\svg3dx\samples\draft-0.2\draft-0.2-box.svg3dx `
  -o box.png --quality fast --size 512

.\target\release\svg3dx-preview-cli.exe ..\svg3dx\samples\draft-0.2\draft-0.2-gltf.svg3dxz `
  -o gltf.png --quality near
```

## 库用法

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

激活模型上的 `<s3dx:use>` 变换与 svg3dx-viewer 同一契约。

## FFI

- **C**：`svg3dx_preview_file` / `svg3dx_preview_bytes` → PNG；失败返回 `NULL` 时见 `svg3dx_preview_last_error`（`cpp/include/svg3dx_preview.h`）
- **WASM**：`preview_bytes(...)` → `Uint8Array`；失败抛出字符串

## 非目标

- 不替代交互式 viewer / studio 页面库
- 不做 OCCT / 真实布尔内核
- 不走 Node / Puppeteer / Three.js 截图路径

## 多仓关系

详见 [docs/REPOS.md](docs/REPOS.md)。

## 许可证

[MIT](LICENSE-MIT) OR [木兰宽松许可证第2版](LICENSE-MulanPSL-2.0)（与规范仓一致）。
