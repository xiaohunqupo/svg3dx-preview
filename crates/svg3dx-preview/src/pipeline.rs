use std::collections::HashMap;
use std::path::Path;

use svg3dx_core::{open_document_bytes, DocumentSession, Value};

use crate::error::Result;
use crate::mesh::{
    font_warnings as collect_font_warnings, mesh_evaluation, prepare_fonts,
};
use crate::nested_docs::{collect_nested_documents, document_dir_from_hint};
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

    let document_dir = document_dir_from_hint(hint_path);
    let (nested_docs, mut nest_warnings) = collect_nested_documents(
        &package.main_xml,
        &package.assets,
        document_dir.as_deref(),
    );

    let (mut session, mut update) =
        DocumentSession::open_with(&package.main_xml, params, opts.model.clone())?;
    if !nested_docs.is_empty() {
        session.set_nested_documents(nested_docs);
        update = session.evaluate()?;
    }

    let mut font_warnings = prepare_fonts(
        &update.result.fonts,
        &package.assets,
        document_dir.as_deref(),
    );
    for nested in update.result.nested.values() {
        font_warnings.extend(prepare_fonts(
            &nested.fonts,
            &package.assets,
            document_dir.as_deref(),
        ));
    }
    let warnings_before_mesh = collect_font_warnings();
    let mut scene = mesh_evaluation(&update.result, opts.quality, &package.assets);
    for warning in collect_font_warnings() {
        if !warnings_before_mesh.contains(&warning) && !font_warnings.contains(&warning) {
            font_warnings.push(warning);
        }
    }
    let aspect = opts.width as f32 / opts.height.max(1) as f32;
    let aabb = scene.aabb();
    let camera = Camera::fit_isometric(aabb, aspect);
    if std::env::var_os("SVG3DX_PREVIEW_DEBUG_CAMERA").is_some() {
        let mut dmin = f32::INFINITY;
        let mut dmax = f32::NEG_INFINITY;
        let mut behind = 0usize;
        let mut total = 0usize;
        for m in &scene.meshes {
            for p in &m.positions {
                total += 1;
                let v = camera.view.transform_point(*p);
                let d = -v.z;
                if d <= 1e-6 {
                    behind += 1;
                }
                if d.is_finite() {
                    dmin = dmin.min(d);
                    dmax = dmax.max(d);
                }
            }
        }
        eprintln!(
            "cam debug aabb=({:?})..({:?}) eye={:?} near={} far={} vert_depth=[{}, {}] behind={}/{}",
            aabb.min, aabb.max, camera.eye, camera.near, camera.far, dmin, dmax, behind, total
        );
    }
    let fb = rasterize_scene(
        &scene,
        &camera,
        opts.width,
        opts.height,
        opts.background,
        opts.quality.ssaa_factor(),
    );
    let png = encode_png(&fb)?;
    let mut warnings = update.result.warnings;
    warnings.append(&mut nest_warnings);
    warnings.append(&mut font_warnings);
    warnings.append(&mut scene.warnings);
    Ok(PreviewOutput { png, warnings })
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
