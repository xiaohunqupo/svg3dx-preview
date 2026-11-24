# Multi-repo layout

| Directory | Role | Repository |
|-----------|------|------------|
| `f:\svg3dx` | Format spec + samples | [svg3dx](https://github.com/xiaohunqupo/svg3dx) |
| `f:\svg3dx-core` | Engine: parse / WASM / C ABI | [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core) |
| `f:\svg3dx-viewer` | Embeddable **viewer component** | [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer) |
| `f:\svg3dx-studio` | **svg3dx editor** (Vue page library) | [svg3dx-studio](https://github.com/xiaohunqupo/svg3dx-studio) |
| `f:\svg3dx-preview` | Headless PNG preview (this repo) | [svg3dx-preview](https://github.com/xiaohunqupo/svg3dx-preview) |

Build order for interactive stack: `svg3dx-core` → `svg3dx-viewer` → `svg3dx-studio`.

Preview depends on a sibling `svg3dx-core` path (`../svg3dx-core/crates/svg3dx-core`) and optional `../svg3dx/samples` for smoke tests.

Environment variables (shared with other repos):

- `SVG3DX_ROOT` — format repo root (default `../svg3dx`)
- `SVG3DX_CORE_ROOT` — engine root (default `../svg3dx-core`)

---

# 多仓一览

| 目录 | 产品定位 | 仓库 |
|------|----------|------|
| `f:\svg3dx` | 格式规范 + samples | [svg3dx](https://github.com/xiaohunqupo/svg3dx) |
| `f:\svg3dx-core` | 引擎：解析 / WASM / C ABI | [svg3dx-core](https://github.com/xiaohunqupo/svg3dx-core) |
| `f:\svg3dx-viewer` | **查看器组件**（可嵌入） | [svg3dx-viewer](https://github.com/xiaohunqupo/svg3dx-viewer) |
| `f:\svg3dx-studio` | **svg3dx 编辑器**（Vue 页面库） | [svg3dx-studio](https://github.com/xiaohunqupo/svg3dx-studio) |
| `f:\svg3dx-preview` | 无头 PNG 预览（本仓） | [svg3dx-preview](https://github.com/xiaohunqupo/svg3dx-preview) |

交互栈构建顺序：`svg3dx-core` → `svg3dx-viewer` → `svg3dx-studio`。

本仓 path 依赖并列的 `svg3dx-core`；冒烟可用 `../svg3dx/samples`。
