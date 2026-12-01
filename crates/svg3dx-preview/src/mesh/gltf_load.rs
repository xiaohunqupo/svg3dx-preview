//! Near-mode glTF mesh extraction from package asset bytes.
//!
//! Applies normative Y-up → Z-up: `(x,y,z)_glTF ↦ (x,-z,y)` (RotX +90°).

use std::path::Path;

use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::math::{Mat4, Vec3};
use crate::mesh::types::TriangleMesh;

/// Column Mat4x3 for `(x,y,z) → (x,-z,y)`.
fn y_up_to_z_up() -> Mat4 {
    Mat4 {
        m: [
            1.0, 0.0, 0.0, // col0
            0.0, 0.0, 1.0, // col1
            0.0, -1.0, 0.0, // col2
            0.0, 0.0, 0.0,
        ],
    }
}

pub fn load_gltf_mesh(
    assets: &IndexMap<String, Vec<u8>>,
    href: &str,
    color: [f32; 4],
) -> Result<TriangleMesh> {
    let href = href.trim().trim_start_matches("./");
    if svg3dx_core::relative_asset_href_escapes_document_dir(href) {
        return Err(Error::Gltf(format!(
            "href '{href}' escapes the document directory (unsupported)"
        )));
    }
    // Prefer normalized in-tree form (assets/../x → x) for package lookup.
    let href = match svg3dx_core::classify_asset_href(href) {
        svg3dx_core::AssetHrefKind::Relative(norm) if !norm.is_empty() => norm,
        _ => href.to_string(),
    };
    let bytes = resolve_asset(assets, &href)
        .ok_or_else(|| Error::Gltf(format!("asset not found in package: {href}")))?;

    let (document, buffers, _images) =
        gltf::import_slice(bytes.as_slice()).map_err(|e| Error::Gltf(e.to_string()))?;

    let mut mesh = TriangleMesh::empty(color);

    let mut visited_any = false;
    if let Some(scene) = document.default_scene() {
        for node in scene.nodes() {
            visit_node(&node, Mat4::identity(), &buffers, color, &mut mesh);
            visited_any = true;
        }
    } else if let Some(scene) = document.scenes().next() {
        for node in scene.nodes() {
            visit_node(&node, Mat4::identity(), &buffers, color, &mut mesh);
            visited_any = true;
        }
    }

    if !visited_any {
        // No scenes: fall back to raw mesh list (identity).
        for gmesh in document.meshes() {
            append_mesh_primitives(&gmesh, Mat4::identity(), &buffers, color, &mut mesh);
        }
    }

    if mesh.positions.is_empty() {
        return Err(Error::Gltf(format!("no mesh primitives in {href}")));
    }

    mesh.transform(y_up_to_z_up());
    Ok(mesh)
}

fn visit_node(
    node: &gltf::Node<'_>,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    color: [f32; 4],
    out: &mut TriangleMesh,
) {
    let local = node_to_mat4(node);
    let world = parent.mul(local);
    if let Some(gmesh) = node.mesh() {
        append_mesh_primitives(&gmesh, world, buffers, color, out);
    }
    for child in node.children() {
        visit_node(&child, world, buffers, color, out);
    }
}

fn node_to_mat4(node: &gltf::Node<'_>) -> Mat4 {
    match node.transform() {
        gltf::scene::Transform::Matrix { matrix } => mat4_from_gltf_col_major(&matrix),
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => {
            let t = Vec3::new(translation[0], translation[1], translation[2]);
            let (qx, qy, qz, qw) = (rotation[0], rotation[1], rotation[2], rotation[3]);
            let mut m = Mat4::from_quat_trans(qx, qy, qz, qw, t);
            // bake non-uniform scale into linear part
            m.m[0] *= scale[0];
            m.m[1] *= scale[0];
            m.m[2] *= scale[0];
            m.m[3] *= scale[1];
            m.m[4] *= scale[1];
            m.m[5] *= scale[1];
            m.m[6] *= scale[2];
            m.m[7] *= scale[2];
            m.m[8] *= scale[2];
            m
        }
    }
}

/// glTF 4×4 column-major → our 3×4 Mat4 (drop last row).
fn mat4_from_gltf_col_major(m: &[[f32; 4]; 4]) -> Mat4 {
    // m[col][row] in gltf crate Matrix
    Mat4 {
        m: [
            m[0][0], m[0][1], m[0][2],
            m[1][0], m[1][1], m[1][2],
            m[2][0], m[2][1], m[2][2],
            m[3][0], m[3][1], m[3][2],
        ],
    }
}

fn append_mesh_primitives(
    gmesh: &gltf::Mesh<'_>,
    world: Mat4,
    buffers: &[gltf::buffer::Data],
    color: [f32; 4],
    out: &mut TriangleMesh,
) {
    for primitive in gmesh.primitives() {
        let reader = primitive.reader(|buf| buffers.get(buf.index()).map(|b| &*b.0));
        let Some(positions) = reader.read_positions() else {
            continue;
        };
        let positions: Vec<[f32; 3]> = positions.collect();
        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|n| n.collect())
            .unwrap_or_default();

        let mut local = TriangleMesh::empty(color);
        let base = 0u32;
        for (i, p) in positions.iter().enumerate() {
            local.positions.push(Vec3::new(p[0], p[1], p[2]));
            let n = normals
                .get(i)
                .map(|n| Vec3::new(n[0], n[1], n[2]).normalize())
                .unwrap_or(Vec3::Y);
            local.normals.push(n);
        }
        if let Some(indices) = reader.read_indices() {
            for i in indices.into_u32() {
                local.indices.push(base + i);
            }
        } else {
            for i in 0..positions.len() as u32 {
                local.indices.push(base + i);
            }
        }
        local.transform(world);
        out.append(&local);
    }
}

/// Resolve package asset by exact / normalized path only (no basename fuzzy match).
fn resolve_asset(assets: &IndexMap<String, Vec<u8>>, href: &str) -> Option<Vec<u8>> {
    if let Some(b) = assets.get(href) {
        return Some(b.clone());
    }
    let norm = normalize_href(href);
    if let Some(b) = assets.get(&norm) {
        return Some(b.clone());
    }
    for (k, v) in assets {
        let kn = normalize_href(k);
        if kn == norm {
            return Some(v.clone());
        }
        // Allow package path that ends with `/href` when href is relative.
        if kn.ends_with(&format!("/{norm}")) {
            return Some(v.clone());
        }
    }
    None
}

fn normalize_href(s: &str) -> String {
    Path::new(s.trim().trim_start_matches("./"))
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
        .replace('\\', "/")
}
