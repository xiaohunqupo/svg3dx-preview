//! Walk EvaluationResult → MeshScene (viewer-aligned model uses).

use indexmap::IndexMap;
use svg3dx_core::{
    EvaluationResult, GeometryInstruction, ModelDesc, PrimitiveKind, Value,
};

use crate::math::Mat4;
use crate::mesh::constructs::{mesh_construct, mesh_construct_open_wires};
use crate::mesh::curves;
use crate::mesh::gltf_load;
use crate::mesh::solids::{mesh_aabb_placeholder, mesh_solid};
use crate::mesh::types::{MeshScene, TriangleMesh};
use crate::options::PreviewQuality;
use crate::style::{Appearance, MaterialLibrary};

pub struct MeshContext<'a> {
    pub quality: PreviewQuality,
    pub assets: &'a IndexMap<String, Vec<u8>>,
    pub materials: MaterialLibrary,
    pub groups: IndexMap<String, &'a GeometryInstruction>,
    /// Nested recipe results keyed by fingerprint (`href|model|params…`).
    pub nested: &'a IndexMap<String, EvaluationResult>,
    pub warnings: &'a mut Vec<String>,
}

pub fn mesh_evaluation(
    result: &EvaluationResult,
    quality: PreviewQuality,
    assets: &IndexMap<String, Vec<u8>>,
) -> MeshScene {
    let mut groups = IndexMap::new();
    for inst in &result.instructions {
        if let GeometryInstruction::Group {
            id: Some(id), ..
        } = inst
        {
            groups.insert(id.clone(), inst);
        }
    }

    let mut materials = MaterialLibrary::from_descs(&result.materials);
    let mut warnings = std::mem::take(&mut materials.map_warnings);
    let mut scene = MeshScene::default();

    {
        let mut ctx = MeshContext {
            quality,
            assets,
            materials,
            groups,
            nested: &result.nested,
            warnings: &mut warnings,
        };

        let used_model = resolve_active_model(result)
            .filter(|m| !m.uses.is_empty())
            .map(|m| m.uses.as_slice());
        if let Some(uses) = used_model {
            for u in uses {
                let Some(src) = ctx.groups.get(&u.group_id).copied() else {
                    continue;
                };
                let xf = Mat4::from_core(&u.transform);
                collect_instruction(src, xf, &mut ctx, &mut scene);
            }
        } else {
            for inst in &result.instructions {
                collect_instruction(inst, Mat4::identity(), &mut ctx, &mut scene);
            }
        }
    }

    scene.warnings = warnings;
    scene
}

fn resolve_active_model(result: &EvaluationResult) -> Option<&ModelDesc> {
    if let Some(id) = result.active_model.as_deref() {
        if let Some(m) = result.models.iter().find(|m| m.id == id) {
            return Some(m);
        }
    }
    result.models.iter().find(|m| m.active)
}

fn resolve_preferred_model<'a>(
    result: &'a EvaluationResult,
    preferred_model_id: &str,
) -> Option<&'a ModelDesc> {
    if !preferred_model_id.is_empty() {
        if let Some(m) = result.models.iter().find(|m| m.id == preferred_model_id) {
            return Some(m);
        }
    }
    resolve_active_model(result)
}

fn collect_instruction(
    inst: &GeometryInstruction,
    parent: Mat4,
    ctx: &mut MeshContext<'_>,
    scene: &mut MeshScene,
) {
    if inst.is_inactive() {
        return;
    }
    match inst {
        GeometryInstruction::Primitive {
            kind,
            params,
            styles,
            transform,
            ..
        } => {
            let xf = parent.mul(Mat4::from_core(transform));
            let appearance = if *kind == PrimitiveKind::Text {
                // Text transparency is fill alpha × material color alpha; opacity is ignored.
                let mut text_styles = styles.clone();
                text_styles.shift_remove("opacity");
                ctx.materials.resolve(&text_styles)
            } else {
                ctx.materials.resolve(styles)
            };
            if let Some(mut line) =
                curves::mesh_curve(*kind, params, appearance.color, ctx.quality)
            {
                line.transform(xf);
                scene.lines.push(line);
            } else {
                if let Some(mut mesh) = build_primitive(*kind, params, appearance, ctx) {
                    mesh.transform(xf);
                    scene.meshes.push(mesh);
                }
                // Standalone section / construct profile open curves → stroke wires.
                for mut line in mesh_construct_open_wires(
                    *kind,
                    params,
                    appearance.color,
                    ctx.quality,
                ) {
                    line.transform(xf);
                    scene.lines.push(line);
                }
            }
        }
        GeometryInstruction::Group {
            children,
            transform,
            ..
        } => {
            let xf = parent.mul(Mat4::from_core(transform));
            for child in children {
                collect_instruction(child, xf, ctx, scene);
            }
        }
        GeometryInstruction::BoolOp {
            operands,
            transform,
            styles,
            ..
        } => {
            let xf = parent.mul(Mat4::from_core(transform));
            let base = ctx.materials.resolve(styles);
            for (i, child) in operands.iter().enumerate() {
                let mut child_scene = MeshScene::default();
                collect_instruction(child, Mat4::identity(), ctx, &mut child_scene);
                for mut mesh in child_scene.meshes {
                    if i > 0 {
                        mesh.color[3] = (mesh.color[3] * 0.55).clamp(0.2, 1.0);
                    } else {
                        mesh.color = [
                            base.color[0] * 0.85 + mesh.color[0] * 0.15,
                            base.color[1] * 0.85 + mesh.color[1] * 0.15,
                            base.color[2] * 0.85 + mesh.color[2] * 0.15,
                            mesh.color[3],
                        ];
                        mesh.metalness = base.metalness;
                        mesh.roughness = base.roughness;
                    }
                    mesh.transform(xf);
                    scene.meshes.push(mesh);
                }
                for mut line in child_scene.lines {
                    if i > 0 {
                        line.color[3] = (line.color[3] * 0.55).clamp(0.2, 1.0);
                    }
                    line.transform(xf);
                    scene.lines.push(line);
                }
            }
        }
        GeometryInstruction::Instance {
            group_id,
            transform,
            ..
        } => {
            if let Some(src) = ctx.groups.get(group_id).copied() {
                let xf = parent.mul(Mat4::from_core(transform));
                collect_instruction(src, xf, ctx, scene);
            }
        }
        GeometryInstruction::Svg3dxRef {
            nested_key,
            model,
            transform,
            href,
            ..
        } => {
            let xf = parent.mul(Mat4::from_core(transform));
            let Some(nested) = ctx.nested.get(nested_key) else {
                ctx.warnings.push(format!(
                    "svg3dx_ref missing nested result for '{nested_key}' (href={href})"
                ));
                return;
            };
            append_nested_geometry(nested, model, xf, ctx, scene);
        }
    }
}

/// Expand a nested EvaluationResult under an opaque Svg3dxRef (viewer appendNestedGeometry).
fn append_nested_geometry(
    nested: &EvaluationResult,
    preferred_model_id: &str,
    parent: Mat4,
    parent_ctx: &mut MeshContext<'_>,
    scene: &mut MeshScene,
) {
    let mut groups = IndexMap::new();
    for inst in &nested.instructions {
        if let GeometryInstruction::Group {
            id: Some(id), ..
        } = inst
        {
            groups.insert(id.clone(), inst);
        }
    }

    let mut materials = parent_ctx.materials.clone();
    let nested_lib = MaterialLibrary::from_descs(&nested.materials);
    materials.merge_from(&nested_lib);
    parent_ctx
        .warnings
        .extend(std::mem::take(&mut materials.map_warnings));

    let mut nested_ctx = MeshContext {
        quality: parent_ctx.quality,
        assets: parent_ctx.assets,
        materials,
        groups,
        nested: &nested.nested,
        warnings: parent_ctx.warnings,
    };

    if let Some(model) = resolve_preferred_model(nested, preferred_model_id)
        .filter(|m| !m.uses.is_empty())
    {
        for u in &model.uses {
            let Some(src) = nested_ctx.groups.get(&u.group_id).copied() else {
                continue;
            };
            let xf = parent.mul(Mat4::from_core(&u.transform));
            collect_instruction(src, xf, &mut nested_ctx, scene);
        }
        return;
    }

    for inst in &nested.instructions {
        collect_instruction(inst, parent, &mut nested_ctx, scene);
    }
}

fn build_primitive(
    kind: PrimitiveKind,
    params: &IndexMap<String, Value>,
    appearance: Appearance,
    ctx: &mut MeshContext<'_>,
) -> Option<TriangleMesh> {
    let color = appearance.color;
    if let Some(mesh) = mesh_solid(kind, params, color, ctx.quality) {
        return Some(mesh.with_material(appearance.metalness, appearance.roughness));
    }
    if let Some(mesh) = mesh_construct(kind, params, color, ctx.quality) {
        return Some(mesh.with_material(appearance.metalness, appearance.roughness));
    }

    match kind {
        PrimitiveKind::Gltf => {
            let href = params
                .get("href")
                .map(value_to_string)
                .unwrap_or_default();
            if href.is_empty() {
                ctx.warnings
                    .push("gltf: empty href — using AABB placeholder".into());
                return Some(
                    mesh_aabb_placeholder(params, color)
                        .with_material(appearance.metalness, appearance.roughness),
                );
            }
            match ctx.quality {
                PreviewQuality::Fast => Some(
                    mesh_aabb_placeholder(params, color)
                        .with_material(appearance.metalness, appearance.roughness),
                ),
                PreviewQuality::Near => match gltf_load::load_gltf_mesh(ctx.assets, &href, color)
                {
                    Ok(m) => Some(m.with_material(appearance.metalness, appearance.roughness)),
                    Err(e) => {
                        ctx.warnings.push(format!(
                            "gltf load failed ({href}): {e} — using AABB placeholder"
                        ));
                        Some(
                            mesh_aabb_placeholder(params, color)
                                .with_material(appearance.metalness, appearance.roughness),
                        )
                    }
                },
            }
        }
        // Core skips `point` / unknown tags before they reach here. Do not invent a box
        // for leftover Other (matches viewer: positioning points are not drawn).
        PrimitiveKind::Other => None,
        _ => None,
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => format!("{other:?}").trim_matches('"').to_string(),
    }
}
