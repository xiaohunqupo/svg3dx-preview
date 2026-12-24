//! Procedural solid meshes (Fast / Near tessellation).

use indexmap::IndexMap;
use svg3dx_core::{PrimitiveKind, Value};

use crate::math::{Mat4, Vec3};
use crate::mesh::types::TriangleMesh;
use crate::options::PreviewQuality;

fn is_positive(n: f64) -> bool {
    n.is_finite() && n > 0.0
}

pub fn mesh_solid(
    kind: PrimitiveKind,
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    match kind {
        PrimitiveKind::Box => mesh_box(params, color),
        PrimitiveKind::Sphere => mesh_sphere(params, color, quality),
        PrimitiveKind::Cylinder => mesh_cylinder(params, color, quality),
        PrimitiveKind::Cone => mesh_cone(params, color, quality),
        PrimitiveKind::Torus => mesh_torus(params, color, quality),
        PrimitiveKind::SectorCylinder => mesh_sector_cylinder(params, color, quality),
        PrimitiveKind::Wedge => mesh_wedge(params, color),
        PrimitiveKind::Pyramid => mesh_pyramid(params, color),
        PrimitiveKind::Prism => mesh_prism(params, color),
        PrimitiveKind::Extrude
        | PrimitiveKind::Revolve
        | PrimitiveKind::Loft
        | PrimitiveKind::Sweep
        | PrimitiveKind::Pipe
        | PrimitiveKind::Section
        | PrimitiveKind::Line
        | PrimitiveKind::Arc
        | PrimitiveKind::Path
        | PrimitiveKind::Gltf
        | PrimitiveKind::Text
        | PrimitiveKind::Other => None,
    }
}

/// Axis-aligned placeholder box from size-like params (constructs / unsupported).
pub fn mesh_aabb_placeholder(params: &IndexMap<String, Value>, color: [f32; 4]) -> TriangleMesh {
    let l = num(params, "length", num(params, "radius", 1.0) * 2.0).max(1e-3);
    let w = num(params, "width", l).max(1e-3);
    let h = num(
        params,
        "height",
        num(params, "diameter", l).max(num(params, "radius", l * 0.5) * 2.0),
    )
    .max(1e-3);
    let mut mesh = mesh_box_size(l, w, h, color);
    // Soften placeholder appearance
    mesh.color = [
        color[0] * 0.85,
        color[1] * 0.85,
        color[2] * 0.85,
        (color[3] * 0.55).clamp(0.15, 1.0),
    ];
    mesh
}

fn has_param(params: &IndexMap<String, Value>, key: &str) -> bool {
    params.contains_key(key)
}

fn num(params: &IndexMap<String, Value>, key: &str, fallback: f64) -> f64 {
    params
        .get(key)
        .and_then(|v| v.as_number())
        .unwrap_or(fallback)
}

/// Match viewer: rotate Y-up cylinder/cone to +Z, then put the bottom face at z=0.
fn orient_y_cylinder_to_z_bottom(mesh: &mut TriangleMesh, height: f32) {
    let half = std::f32::consts::FRAC_PI_4;
    let (s, c) = (half.sin(), half.cos());
    mesh.transform(Mat4::from_quat_trans(s, 0.0, 0.0, c, Vec3::ZERO));
    mesh.transform(Mat4::from_translation(Vec3::new(0.0, 0.0, height * 0.5)));
}

fn settle_z_bottom_at_origin(mesh: &mut TriangleMesh, height: f32) {
    mesh.transform(Mat4::from_translation(Vec3::new(0.0, 0.0, height * 0.5)));
}

fn vec3(params: &IndexMap<String, Value>, key: &str, fallback: [f64; 3]) -> Vec3 {
    if let Some(v) = params.get(key).and_then(|v| v.as_vector()) {
        return Vec3::from_f64(v);
    }
    if let Some(Value::String(s)) = params.get(key) {
        let parts: Vec<f64> = s
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect();
        if parts.len() >= 3 {
            return Vec3::new(parts[0] as f32, parts[1] as f32, parts[2] as f32);
        }
    }
    Vec3::new(fallback[0] as f32, fallback[1] as f32, fallback[2] as f32)
}

fn mesh_box(params: &IndexMap<String, Value>, color: [f32; 4]) -> Option<TriangleMesh> {
    // Viewer: BoxGeometry → translate(l/2,w/2,h/2) → bake lengthVec/widthVec.
    // Corner at origin in length×width×height, then orthonormal frame.
    let l = num(params, "length", 1.0);
    let w = num(params, "width", 1.0);
    let h = num(params, "height", 1.0);
    if !is_positive(l) || !is_positive(w) || !is_positive(h) {
        return None;
    }
    let (x, y, z) = orthonormal_frame(
        vec3(params, "lengthVec", [1.0, 0.0, 0.0]),
        vec3(params, "widthVec", [0.0, 1.0, 0.0]),
    );
    let l = l as f32;
    let w = w as f32;
    let h = h as f32;
    let map = |lx: f32, ly: f32, lz: f32| x.scale(lx).add(y.scale(ly)).add(z.scale(lz));
    let mut mesh = TriangleMesh::empty(color);
    // Faces in [0,l]×[0,w]×[0,h] (same winding family as centered AABB).
    mesh.push_quad(
        map(l, 0.0, 0.0),
        map(l, w, 0.0),
        map(l, w, h),
        map(l, 0.0, h),
    ); // +length
    mesh.push_quad(
        map(0.0, 0.0, h),
        map(0.0, w, h),
        map(0.0, w, 0.0),
        map(0.0, 0.0, 0.0),
    ); // −length
    mesh.push_quad(
        map(0.0, w, 0.0),
        map(0.0, w, h),
        map(l, w, h),
        map(l, w, 0.0),
    ); // +width
    mesh.push_quad(
        map(0.0, 0.0, h),
        map(0.0, 0.0, 0.0),
        map(l, 0.0, 0.0),
        map(l, 0.0, h),
    ); // −width
    mesh.push_quad(
        map(0.0, 0.0, h),
        map(l, 0.0, h),
        map(l, w, h),
        map(0.0, w, h),
    ); // +height
    mesh.push_quad(
        map(l, 0.0, 0.0),
        map(0.0, 0.0, 0.0),
        map(0.0, w, 0.0),
        map(l, w, 0.0),
    ); // −height
    Some(mesh)
}

fn mesh_box_size(l: f64, w: f64, h: f64, color: [f32; 4]) -> TriangleMesh {
    let hx = (l as f32) * 0.5;
    let hy = (w as f32) * 0.5;
    let hz = (h as f32) * 0.5;
    let mut mesh = TriangleMesh::empty(color);
    // Faces: +X -X +Y -Y +Z -Z (centered, match THREE.BoxGeometry) — AABB placeholders only.
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    mesh.push_quad(p(hx, -hy, -hz), p(hx, hy, -hz), p(hx, hy, hz), p(hx, -hy, hz));
    mesh.push_quad(p(-hx, -hy, hz), p(-hx, hy, hz), p(-hx, hy, -hz), p(-hx, -hy, -hz));
    mesh.push_quad(p(-hx, hy, -hz), p(-hx, hy, hz), p(hx, hy, hz), p(hx, hy, -hz));
    mesh.push_quad(p(-hx, -hy, hz), p(-hx, -hy, -hz), p(hx, -hy, -hz), p(hx, -hy, hz));
    mesh.push_quad(p(-hx, -hy, hz), p(hx, -hy, hz), p(hx, hy, hz), p(-hx, hy, hz));
    mesh.push_quad(p(hx, -hy, -hz), p(-hx, -hy, -hz), p(-hx, hy, -hz), p(hx, hy, -hz));
    mesh
}

fn mesh_sphere(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let r = num(params, "radius", 1.0);
    if !is_positive(r) {
        return None;
    }
    let r = r as f32;
    let center = vec3(params, "center", [0.0, 0.0, 0.0]);
    let (w_seg, h_seg) = quality.sphere_segments();
    let mut mesh = TriangleMesh::empty(color);
    let mut grid: Vec<Vec<Vec3>> = Vec::new();
    for iy in 0..=h_seg {
        let v = iy as f32 / h_seg as f32;
        let phi = v * std::f32::consts::PI;
        let mut row = Vec::new();
        for ix in 0..=w_seg {
            let u = ix as f32 / w_seg as f32;
            let theta = u * std::f32::consts::TAU;
            let x = -r * theta.cos() * phi.sin();
            let y = r * phi.cos();
            let z = r * theta.sin() * phi.sin();
            row.push(Vec3::new(x, y, z).add(center));
        }
        grid.push(row);
    }
    for iy in 0..h_seg as usize {
        for ix in 0..w_seg as usize {
            let a = grid[iy][ix];
            let b = grid[iy + 1][ix];
            let c = grid[iy + 1][ix + 1];
            let d = grid[iy][ix + 1];
            let na = a.sub(center).normalize();
            let nb = b.sub(center).normalize();
            let nc = c.sub(center).normalize();
            let nd = d.sub(center).normalize();
            let i0 = mesh.positions.len() as u32;
            if iy != 0 {
                mesh.positions.extend_from_slice(&[a, b, d]);
                mesh.normals.extend_from_slice(&[na, nb, nd]);
                mesh.indices.extend_from_slice(&[i0, i0 + 1, i0 + 2]);
            }
            let i1 = mesh.positions.len() as u32;
            if iy != h_seg as usize - 1 {
                mesh.positions.extend_from_slice(&[b, c, d]);
                mesh.normals.extend_from_slice(&[nb, nc, nd]);
                mesh.indices.extend_from_slice(&[i1, i1 + 1, i1 + 2]);
            }
        }
    }
    Some(mesh)
}

fn mesh_cylinder(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let d = num(params, "diameter", 1.0);
    if !is_positive(d) {
        return None;
    }
    let d = d as f32;
    let segs = quality.cylinder_segments();
    if has_param(params, "bottomCenterPt") || has_param(params, "topCenterPt") {
        let bottom = vec3(params, "bottomCenterPt", [0.0, 0.0, 0.0]);
        let top = vec3(params, "topCenterPt", [0.0, 0.0, 1.0]);
        let height = bottom.sub(top).length();
        if !is_positive(height as f64) {
            return None;
        }
        let mut mesh = cylinder_y(d * 0.5, d * 0.5, height, segs, true, color);
        align_axis_y(&mut mesh, bottom, top);
        Some(mesh)
    } else {
        let height = num(params, "height", 1.0);
        if !is_positive(height) {
            return None;
        }
        let height = height as f32;
        let mut mesh = cylinder_y(d * 0.5, d * 0.5, height, segs, true, color);
        orient_y_cylinder_to_z_bottom(&mut mesh, height);
        Some(mesh)
    }
}

fn mesh_cone(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    // Spec §3.2.2: bottomDiameter / height > 0; topDiameter may be 0 (tip).
    let bottom_d = num(params, "bottomDiameter", 1.0);
    let top_d = num(params, "topDiameter", 0.0);
    if !is_positive(bottom_d) || !(top_d.is_finite() && top_d >= 0.0) {
        return None;
    }
    let bottom_d = bottom_d as f32;
    let top_d = top_d as f32;
    let segs = quality.cylinder_segments();
    // THREE CylinderGeometry(radiusTop, radiusBottom, height)
    if has_param(params, "bottomCenterPt") || has_param(params, "topCenterPt") {
        let bottom = vec3(params, "bottomCenterPt", [0.0, 0.0, 0.0]);
        let top = vec3(params, "topCenterPt", [0.0, 0.0, 1.0]);
        let height = bottom.sub(top).length();
        if !is_positive(height as f64) {
            return None;
        }
        let mut mesh = cylinder_y(top_d * 0.5, bottom_d * 0.5, height, segs, true, color);
        align_axis_y(&mut mesh, bottom, top);
        Some(mesh)
    } else {
        let height = num(params, "height", 1.0);
        if !is_positive(height) {
            return None;
        }
        let height = height as f32;
        let mut mesh = cylinder_y(top_d * 0.5, bottom_d * 0.5, height, segs, true, color);
        orient_y_cylinder_to_z_bottom(&mut mesh, height);
        Some(mesh)
    }
}

fn cylinder_y(
    radius_top: f32,
    radius_bottom: f32,
    height: f32,
    segments: u32,
    capped: bool,
    color: [f32; 4],
) -> TriangleMesh {
    let mut mesh = TriangleMesh::empty(color);
    let half = height * 0.5;
    // Match THREE.CylinderGeometry: smooth radial side normals (incl. cone slope).
    let slope = (radius_bottom - radius_top).atan2(height.max(1e-8));
    let cos_slope = slope.cos();
    let sin_slope = slope.sin();
    let mut top_ring = Vec::new();
    let mut bot_ring = Vec::new();
    let mut side_n = Vec::new();
    for i in 0..=segments {
        let t = i as f32 / segments as f32 * std::f32::consts::TAU;
        let (s, c) = (t.sin(), t.cos());
        // THREE: x = cos, z = -sin around +Y
        top_ring.push(Vec3::new(c * radius_top, half, -s * radius_top));
        bot_ring.push(Vec3::new(c * radius_bottom, -half, -s * radius_bottom));
        side_n.push(Vec3::new(c * cos_slope, sin_slope, -s * cos_slope).normalize());
    }
    for i in 0..segments as usize {
        let a = bot_ring[i];
        let b = bot_ring[i + 1];
        let c = top_ring[i + 1];
        let d = top_ring[i];
        let na = side_n[i];
        let nb = side_n[i + 1];
        // Separate verts for hard rim vs smooth body (already duplicated per tri).
        mesh.push_tri_vn(a, b, c, na, nb, nb);
        mesh.push_tri_vn(a, c, d, na, nb, na);
    }
    if capped && radius_top > 1e-8 {
        let center = Vec3::new(0.0, half, 0.0);
        let n = Vec3::Y;
        for i in 0..segments as usize {
            mesh.push_tri(center, top_ring[i], top_ring[i + 1], n);
        }
    }
    if capped && radius_bottom > 1e-8 {
        let center = Vec3::new(0.0, -half, 0.0);
        let n = Vec3::Y.scale(-1.0);
        for i in 0..segments as usize {
            mesh.push_tri(center, bot_ring[i + 1], bot_ring[i], n);
        }
    }
    mesh
}

fn align_axis_y(mesh: &mut TriangleMesh, from: Vec3, to: Vec3) {
    let mut dir = to.sub(from);
    if dir.length() < 1e-12 {
        dir = Vec3::Z;
    } else {
        dir = dir.normalize();
    }
    let mid = from.lerp(to, 0.5);
    let quat = quat_from_unit_vectors(Vec3::Y, dir);
    let xf = Mat4::from_quat_trans(quat.0, quat.1, quat.2, quat.3, mid);
    mesh.transform(xf);
}

fn align_axis_z(mesh: &mut TriangleMesh, from: Vec3, to: Vec3) {
    let mut z_axis = to.sub(from);
    if z_axis.length() < 1e-12 {
        z_axis = Vec3::Z;
    } else {
        z_axis = z_axis.normalize();
    }
    let mut x_axis = Vec3::X;
    x_axis = x_axis.sub(z_axis.scale(x_axis.dot(z_axis)));
    if x_axis.length() < 1e-12 {
        x_axis = Vec3::Y;
        x_axis = x_axis.sub(z_axis.scale(x_axis.dot(z_axis)));
    }
    x_axis = x_axis.normalize();
    let y_axis = z_axis.cross(x_axis).normalize();
    let mid = from.lerp(to, 0.5);
    let xf = Mat4::from_basis(x_axis, y_axis, z_axis, mid);
    mesh.transform(xf);
}

fn quat_from_unit_vectors(from: Vec3, to: Vec3) -> (f32, f32, f32, f32) {
    let v0 = from.normalize();
    let v1 = to.normalize();
    let d = v0.dot(v1);
    if d >= 1.0 - 1e-6 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    if d <= -1.0 + 1e-6 {
        let mut axis = Vec3::X.cross(v0);
        if axis.length() < 1e-6 {
            axis = Vec3::Y.cross(v0);
        }
        axis = axis.normalize();
        return (axis.x, axis.y, axis.z, 0.0);
    }
    let axis = v0.cross(v1);
    let s = ((1.0 + d) * 2.0).sqrt();
    let invs = 1.0 / s;
    (axis.x * invs, axis.y * invs, axis.z * invs, s * 0.5)
}

fn mesh_sector_cylinder(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let d = num(params, "diameter", 1.0);
    let angle_deg = num(params, "angle", 360.0).clamp(0.0, 360.0);
    // angle=0 is degenerate (no azimuth sweep).
    if !is_positive(d) || !(angle_deg > 0.0) {
        return None;
    }
    let d = d as f32;
    let angle_deg = angle_deg as f32;
    let legacy_axis =
        has_param(params, "bottomCenterPt") || has_param(params, "topCenterPt");
    let (bottom, top, height) = if legacy_axis {
        let bottom = vec3(params, "bottomCenterPt", [0.0, 0.0, 0.0]);
        let top = vec3(params, "topCenterPt", [0.0, 0.0, 1.0]);
        let height = bottom.sub(top).length();
        if !is_positive(height as f64) {
            return None;
        }
        (bottom, top, height)
    } else {
        let height = num(params, "height", 1.0);
        if !is_positive(height) {
            return None;
        }
        (Vec3::ZERO, Vec3::Z, height as f32)
    };
    let segs = ((quality.cylinder_segments() as f32) * (angle_deg / 360.0).max(0.05))
        .ceil()
        .max(3.0) as u32;
    let r = d * 0.5;
    let half = height * 0.5;
    let mut mesh = TriangleMesh::empty(color);
    // Viewer sectorCurvedWall: θ=0 at +X, normals (cosθ, sinθ, 0).
    let mut outer = Vec::new();
    let mut wall_n = Vec::new();
    for i in 0..=segs {
        let t = (i as f32 / segs as f32) * angle_deg.to_radians();
        let (c, s) = (t.cos(), t.sin());
        outer.push((c * r, s * r));
        wall_n.push(Vec3::new(c, s, 0.0));
    }
    for i in 0..segs as usize {
        let (x0, y0) = outer[i];
        let (x1, y1) = outer[i + 1];
        let a = Vec3::new(x0, y0, -half);
        let b = Vec3::new(x1, y1, -half);
        let cpt = Vec3::new(x1, y1, half);
        let dpt = Vec3::new(x0, y0, half);
        let na = wall_n[i];
        let nb = wall_n[i + 1];
        // Same winding as `cylinder_y` side quads (works with NDC CW front-face cull).
        mesh.push_tri_vn(a, b, cpt, na, nb, nb);
        mesh.push_tri_vn(a, cpt, dpt, na, nb, na);
    }
    // caps
    let c_bot = Vec3::new(0.0, 0.0, -half);
    let c_top = Vec3::new(0.0, 0.0, half);
    for i in 0..segs as usize {
        let (x0, y0) = outer[i];
        let (x1, y1) = outer[i + 1];
        mesh.push_tri(
            c_bot,
            Vec3::new(x1, y1, -half),
            Vec3::new(x0, y0, -half),
            Vec3::Z.scale(-1.0),
        );
        mesh.push_tri(
            c_top,
            Vec3::new(x0, y0, half),
            Vec3::new(x1, y1, half),
            Vec3::Z,
        );
    }
    // Radial cut faces (viewer `radialCutFace`): outward −tangent at start, +tangent at end.
    if angle_deg < 359.9 {
        let push_radial = |mesh: &mut TriangleMesh, theta: f32, at_start: bool| {
            let (c, s) = (theta.cos(), theta.sin());
            let z0 = -half;
            let z1 = half;
            let nx = if at_start { s } else { -s };
            let ny = if at_start { -c } else { c };
            let n = Vec3::new(nx, ny, 0.0);
            let p0 = Vec3::new(0.0, 0.0, z0);
            let p1 = Vec3::new(r * c, r * s, z0);
            let p2 = Vec3::new(r * c, r * s, z1);
            let p3 = Vec3::new(0.0, 0.0, z1);
            if at_start {
                mesh.push_tri(p0, p1, p2, n);
                mesh.push_tri(p0, p2, p3, n);
            } else {
                mesh.push_tri(p0, p2, p1, n);
                mesh.push_tri(p0, p3, p2, n);
            }
        };
        push_radial(&mut mesh, 0.0, true);
        push_radial(&mut mesh, angle_deg.to_radians(), false);
    }
    if legacy_axis {
        align_axis_z(&mut mesh, bottom, top);
    } else {
        settle_z_bottom_at_origin(&mut mesh, height);
    }
    Some(mesh)
}

fn mesh_torus(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let d1 = num(params, "diameter1", 1.0);
    let d2 = num(params, "diameter2", 0.2);
    let angle_deg = num(params, "angle", 360.0).clamp(0.0, 360.0);
    if !is_positive(d1) || !is_positive(d2) || !(angle_deg > 0.0) {
        return None;
    }
    let d1 = d1 as f32;
    let d2 = d2 as f32;
    let angle_deg = angle_deg as f32;
    let center = vec3(params, "torusCenterPt", [0.0, 0.0, 0.0]);
    let mut normal = vec3(params, "normal", [0.0, 0.0, 1.0]).normalize();
    if normal.length() < 1e-6 {
        normal = Vec3::Z;
    }
    let (tubular, radial) = quality.torus_segments();
    let major_r = d1 * 0.5;
    let r = d2 * 0.5;
    let arc = angle_deg.to_radians();
    let mut mesh = TriangleMesh::empty(color);
    let mut grid: Vec<Vec<(Vec3, Vec3)>> = Vec::new();
    for j in 0..=tubular {
        let v = j as f32 / tubular as f32;
        let phi = v * std::f32::consts::TAU;
        let mut row = Vec::new();
        for i in 0..=radial {
            let u = i as f32 / radial as f32;
            let theta = u * arc;
            let cos_theta = theta.cos();
            let sin_theta = theta.sin();
            let cos_phi = phi.cos();
            let sin_phi = phi.sin();
            let px = (major_r + r * cos_phi) * cos_theta;
            let py = (major_r + r * cos_phi) * sin_theta;
            let pz = r * sin_phi;
            let nx = cos_theta * cos_phi;
            let ny = sin_theta * cos_phi;
            let nz = sin_phi;
            row.push((Vec3::new(px, py, pz), Vec3::new(nx, ny, nz).normalize()));
        }
        grid.push(row);
    }
    // Match THREE.TorusGeometry winding (CCW outward) — previous order drew the tube inside-out.
    for j in 0..tubular as usize {
        for i in 0..radial as usize {
            let (p00, n00) = grid[j][i];
            let (p10, n10) = grid[j + 1][i];
            let (p11, n11) = grid[j + 1][i + 1];
            let (p01, n01) = grid[j][i + 1];
            let i0 = mesh.positions.len() as u32;
            mesh.positions.extend_from_slice(&[p10, p00, p11]);
            mesh.normals.extend_from_slice(&[n10, n00, n11]);
            mesh.indices.extend_from_slice(&[i0, i0 + 1, i0 + 2]);
            let i1 = mesh.positions.len() as u32;
            mesh.positions.extend_from_slice(&[p00, p01, p11]);
            mesh.normals.extend_from_slice(&[n00, n01, n11]);
            mesh.indices.extend_from_slice(&[i1, i1 + 1, i1 + 2]);
        }
    }
    let quat = quat_from_unit_vectors(Vec3::Z, normal);
    let xf = Mat4::from_quat_trans(quat.0, quat.1, quat.2, quat.3, center);
    mesh.transform(xf);
    Some(mesh)
}

fn orthonormal_frame(length_dir: Vec3, width_dir: Vec3) -> (Vec3, Vec3, Vec3) {
    let mut x = length_dir.normalize();
    if x.length() < 1e-12 {
        x = Vec3::X;
    }
    let mut y = width_dir.sub(x.scale(width_dir.dot(x)));
    if y.length() < 1e-12 {
        y = Vec3::Y.sub(x.scale(Vec3::Y.dot(x)));
        if y.length() < 1e-12 {
            y = Vec3::Z.sub(x.scale(Vec3::Z.dot(x)));
        }
    }
    y = y.normalize();
    let z = x.cross(y).normalize();
    (x, y, z)
}

fn mesh_wedge(params: &IndexMap<String, Value>, color: [f32; 4]) -> Option<TriangleMesh> {
    // Match viewer `buildWedgeGeometry` (AutoCAD-style; CCW from outside).
    let l = num(params, "length", 1.0);
    let w = num(params, "width", 1.0);
    let h = num(params, "height", 1.0);
    if !is_positive(l) || !is_positive(w) || !is_positive(h) {
        return None;
    }
    let l = l as f32;
    let w = w as f32;
    let h = h as f32;
    let top_l = num(params, "topLength", 0.0).clamp(0.0, l as f64) as f32;
    let (x, y, z) = orthonormal_frame(
        vec3(params, "lengthVec", [1.0, 0.0, 0.0]),
        vec3(params, "widthVec", [0.0, 1.0, 0.0]),
    );
    let map = |lx: f32, ly: f32, lz: f32| x.scale(lx).add(y.scale(ly)).add(z.scale(lz));
    let a000 = map(0.0, 0.0, 0.0);
    let a_l00 = map(l, 0.0, 0.0);
    let a_lw0 = map(l, w, 0.0);
    let a0w0 = map(0.0, w, 0.0);
    let a00h = map(0.0, 0.0, h);
    let a0wh = map(0.0, w, h);
    let mut mesh = TriangleMesh::empty(color);
    // Bottom (−Z): a000 → a0W0 → aLW0 → aL00
    mesh.push_quad(a000, a0w0, a_lw0, a_l00);
    // Thick end (−X): a000 → a00H → a0WH → a0W0
    mesh.push_quad(a000, a00h, a0wh, a0w0);
    if top_l > 1e-6 {
        let a_tl0h = map(top_l, 0.0, h);
        let a_tlwh = map(top_l, w, h);
        mesh.push_quad(a00h, a_tl0h, a_tlwh, a0wh); // top
        mesh.push_quad(a_tl0h, a_l00, a_lw0, a_tlwh); // slope
        mesh.push_quad(a000, a_l00, a_tl0h, a00h); // −Y
        mesh.push_quad(a0w0, a0wh, a_tlwh, a_lw0); // +Y
    } else {
        // Slope: a00H → aL00 → aLW0 → a0WH
        mesh.push_quad(a00h, a_l00, a_lw0, a0wh);
        // −Y / +Y triangular sides
        mesh.push_tri(
            a000,
            a_l00,
            a00h,
            a_l00.sub(a000).cross(a00h.sub(a000)).normalize(),
        );
        mesh.push_tri(
            a0w0,
            a0wh,
            a_lw0,
            a0wh.sub(a0w0).cross(a_lw0.sub(a0w0)).normalize(),
        );
    }
    Some(mesh)
}

fn mesh_pyramid(params: &IndexMap<String, Value>, color: [f32; 4]) -> Option<TriangleMesh> {
    // Match viewer `buildPyramidGeometry`: base centered in XY, apex/top along +Z.
    let l = num(params, "length", 1.0);
    let w = num(params, "width", 1.0);
    let h = num(params, "height", 1.0);
    if !is_positive(l) || !is_positive(w) || !is_positive(h) {
        return None;
    }
    let l = l as f32;
    let w = w as f32;
    let h = h as f32;
    let top_l = num(params, "topLength", 0.0).max(0.0) as f32;
    let top_w = params
        .get("topWidth")
        .and_then(|v| v.as_number())
        .map(|n| n as f32)
        .unwrap_or(top_l)
        .max(0.0);
    let (x, y, z) = orthonormal_frame(
        vec3(params, "lengthVec", [1.0, 0.0, 0.0]),
        vec3(params, "widthVec", [0.0, 1.0, 0.0]),
    );
    let map = |lx: f32, ly: f32, lz: f32| x.scale(lx).add(y.scale(ly)).add(z.scale(lz));
    let b0 = map(-l * 0.5, -w * 0.5, 0.0);
    let b1 = map(l * 0.5, -w * 0.5, 0.0);
    let b2 = map(l * 0.5, w * 0.5, 0.0);
    let b3 = map(-l * 0.5, w * 0.5, 0.0);
    let mut mesh = TriangleMesh::empty(color);
    // Base (−Z): match viewer winding b0→b3→b2→b1
    mesh.push_quad(b0, b3, b2, b1);
    if top_l < 1e-6 && top_w < 1e-6 {
        let apex = map(0.0, 0.0, h);
        mesh.push_tri(b0, b1, apex, b1.sub(b0).cross(apex.sub(b0)).normalize());
        mesh.push_tri(b1, b2, apex, b2.sub(b1).cross(apex.sub(b1)).normalize());
        mesh.push_tri(b2, b3, apex, b3.sub(b2).cross(apex.sub(b2)).normalize());
        mesh.push_tri(b3, b0, apex, b0.sub(b3).cross(apex.sub(b3)).normalize());
    } else {
        let t0 = map(-top_l * 0.5, -top_w * 0.5, h);
        let t1 = map(top_l * 0.5, -top_w * 0.5, h);
        let t2 = map(top_l * 0.5, top_w * 0.5, h);
        let t3 = map(-top_l * 0.5, top_w * 0.5, h);
        mesh.push_quad(t0, t1, t2, t3);
        mesh.push_quad(b0, b1, t1, t0);
        mesh.push_quad(b1, b2, t2, t1);
        mesh.push_quad(b2, b3, t3, t2);
        mesh.push_quad(b3, b0, t0, t3);
    }
    Some(mesh)
}

fn mesh_prism(params: &IndexMap<String, Value>, color: [f32; 4]) -> Option<TriangleMesh> {
    // Match viewer `buildPrismGeometry`: regular n-gon, base center at origin, +Z height.
    let sides = num(params, "sides", 6.0).trunc() as i32;
    let radius = num(params, "radius", 50.0);
    let height = num(params, "height", 100.0);
    if sides < 3 || !is_positive(radius) || !is_positive(height) {
        return None;
    }
    let n = sides as usize;
    let radius = radius as f32;
    let height = height as f32;
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let th = (i as f32) * std::f32::consts::TAU / n as f32;
        pts.push(Vec3::new(radius * th.cos(), radius * th.sin(), 0.0));
    }
    let top: Vec<Vec3> = pts.iter().map(|p| Vec3::new(p.x, p.y, height)).collect();
    let o = Vec3::ZERO;
    let ot = Vec3::new(0.0, 0.0, height);
    let up = Vec3::Z;
    let down = Vec3::new(0.0, 0.0, -1.0);

    let mut mesh = TriangleMesh::empty(color);
    for i in 0..n {
        let j = (i + 1) % n;
        // Bottom: outward = −Z
        mesh.push_tri(o, pts[j], pts[i], down);
        // Top
        mesh.push_tri(ot, top[i], top[j], up);
        // Side
        mesh.push_quad(pts[i], pts[j], top[j], top[i]);
    }
    Some(mesh)
}
