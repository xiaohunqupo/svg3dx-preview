use std::collections::HashMap;
use std::path::Path;

use svg3dx_core::{open_document_bytes, DocumentSession, Value};

use crate::error::Result;
use crate::mesh::mesh_evaluation;
use crate::options::PreviewOptions;
use crate::render::{encode_png, rasterize_scene, Camera};

/// PNG bytes plus evaluation warnings from svg3dx-core.
#[derive(Debug, Clone)]
pub struct PreviewOutput {
    pub png: Vec<u8>,
    pub warnings: Vec<String>,
}

/// Render a document from bytes (`.svg3dx` XML or `.svg3dxz` ZIP).
pub fn preview_document_bytes(
    bytes: &[u8],
    hint_path: Option<&str>,
    opts: &PreviewOptions,
) -> Result<PreviewOutput> {
    let package = open_document_bytes(bytes, hint_path)?;
    let params: HashMap<String, Value> = opts
        .params
        .iter()
        .map(|(k, v)| (k.clone(), Value::parse_literal(v)))
        .collect();
    let (_session, update) =
        DocumentSession::open_with(&package.main_xml, params, opts.model.clone())?;
    let scene = mesh_evaluation(&update.result, opts.quality, &package.assets);
    let aspect = opts.width as f32 / opts.height.max(1) as f32;
    let camera = Camera::fit_isometric(scene.aabb(), aspect);
    let fb = rasterize_scene(&scene, &camera, opts.width, opts.height, opts.background);
    let png = encode_png(&fb)?;
    Ok(PreviewOutput {
        png,
        warnings: update.result.warnings,
    })
}

/// Render a file on disk to PNG (+ warnings).
pub fn preview_file(path: impl AsRef<Path>, opts: &PreviewOptions) -> Result<PreviewOutput> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)?;
    let hint = path.to_string_lossy();
    preview_document_bytes(&bytes, Some(hint.as_ref()), opts)
}

/// Write PNG to an output path (prints nothing; warnings returned to caller via `preview_file`).
pub fn preview_file_to(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    opts: &PreviewOptions,
) -> Result<PreviewOutput> {
    let out = preview_file(input, opts)?;
    std::fs::write(output, &out.png)?;
    Ok(out)
}
