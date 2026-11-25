//! Extrude / revolve / loft / sweep / pipe meshes.

use indexmap::IndexMap;
use std::f32::consts::{PI, TAU};
use svg3dx_core::{PrimitiveKind, Value};

use crate::math::Vec3;
use crate::mesh::section::{
    as_bool, path_points_3d, revolve_default_xf, ring_centroid, section_frame, section_map,
    section_polylines_2d, section_ring_3d_posed, section_rings_3d, ParentPose,
};
use crate::mesh::types::TriangleMesh;
use crate::options::PreviewQuality;

pub fn mesh_construct(
    kind: PrimitiveKind,
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    match kind {
        PrimitiveKind::Extrude => mesh_extrude(params, color, quality),
        PrimitiveKind::Revolve => mesh_revolve(params, color, quality),
        PrimitiveKind::Loft => mesh_loft(params, color, quality),
        PrimitiveKind::Sweep => mesh_sweep(params, color, quality),
        PrimitiveKind::Pipe => mesh_pipe(params, color, quality),
        _ => None,
    }
}

fn num(params: &IndexMap<String, Value>, key: &str, fallback: f64) -> f64 {
    params
        .get(key)
        .and_then(|v| v.as_number())
        .unwrap_or(fallback)
}

fn vec3_param(params: &IndexMap<String, Value>, key: &str, fallback: [f64; 3]) -> Vec3 {
    if let Some(v) = params.get(key).and_then(|v| v.as_vector()) {
        if v.len() >= 3 {
            return Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32);
        }
    }
    Vec3::new(fallback[0] as f32, fallback[1] as f32, fallback[2] as f32)
}

fn mesh_extrude(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let section = section_map(params)?;
    let parent = ParentPose {
        origin: vec3_param(params, "origin", [0.0, 0.0, 0.0]),
        normal: {
            let n = vec3_param(params, "normal", [0.0, 0.0, 1.0]);
            if n.length() < 1e-8 {
                Vec3::Z
            } else {
                n.normalize()
            }
        },
        x_dir: vec3_param(params, "xDir", [1.0, 0.0, 0.0]),
    };
    let ring = section_ring_3d_posed(section, quality, parent)?;
    if ring.len() < 3 {
        return None;
    }
    let length = num(params, "length", 1.0).max(1e-6) as f32;
    let mut dir = if params.get("dir").and_then(|v| v.as_vector()).is_some() {
        vec3_param(params, "dir", [0.0, 0.0, 1.0])
    } else {
        parent.normal
    };
    if dir.length() < 1e-8 {
        dir = Vec3::Z;
    } else {
        dir = dir.normalize();
    }
    let top: Vec<Vec3> = ring.iter().map(|p| p.add(dir.scale(length))).collect();
    let mut mesh = TriangleMesh::empty(color);
    let o = ring_centroid(&ring);
    let ot = o.add(dir.scale(length));
    let n_bot = dir.scale(-1.0);
    let n_top = dir;
    let m = ring.len();
    for i in 0..m {
        let j = (i + 1) % m;
        mesh.push_tri(o, ring[j], ring[i], n_bot);
        mesh.push_tri(ot, top[i], top[j], n_top);
        mesh.push_quad(ring[i], ring[j], top[j], top[i]);
    }
    Some(mesh)
}

fn mesh_revolve(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let section = section_map(params)?;
    let solid = as_bool(params.get("solid"), true);
    let angle_deg = num(params, "angle", 360.0).clamp(0.0, 360.0) as f32;
    // Match viewer: max(32, ceil(96 * angle/360)); Fast uses a lighter budget.
    let segs = match quality {
        PreviewQuality::Fast => ((48.0 * (angle_deg / 360.0)).ceil() as u32).max(24),
        PreviewQuality::Near => ((96.0 * (angle_deg / 360.0)).ceil() as u32).max(32),
    };

    // Profile in body space: apply section frame + transform (default XOZ if missing).
    let mut frame = section_frame(section);
    if section.get("transform").is_none()
        && section.get("origin").is_none()
        && section.get("normal").is_none()
    {
        frame.transform = revolve_default_xf();
    }
    let polys = section_polylines_2d(section, quality);
    if polys.is_empty() {
        return None;
    }

    let mut mesh = TriangleMesh::empty(color);
    let axis = Vec3::Z;
    let full = angle_deg >= 359.9;
    let theta = if full {
        TAU
    } else {
        angle_deg.to_radians()
    };
    let cols = if full { segs } else { segs + 1 };

    for poly in &polys {
        let pts: Vec<Vec3> = poly
            .points
            .iter()
            .map(|(u, v)| frame.map2(*u, *v))
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let closed = poly.closed
            || (pts.len() >= 3 && pts[0].sub(*pts.last().unwrap()).length() < 1e-4);
        let mut profile = pts;
        if closed && profile.first().unwrap().sub(*profile.last().unwrap()).length() < 1e-4 {
            profile.pop();
        }
        let m = profile.len();
        if m < 2 {
            continue;
        }
        let profile_edges = if closed { m } else { m - 1 };

        let at = |pi: usize, col: u32| -> Vec3 {
            let a = (col as f32 / segs as f32) * theta;
            let (s, c) = (a.sin(), a.cos());
            // Rotate about +Z through origin
            let p = profile[pi];
            Vec3::new(p.x * c - p.y * s, p.x * s + p.y * c, p.z)
        };

        let rz: Vec<(f32, f32)> = profile
            .iter()
            .map(|p| ((p.x * p.x + p.y * p.y).sqrt(), p.z))
            .collect();
        let mut area_rz = 0.0f32;
        for i in 0..m {
            let a = rz[i];
            let b = rz[(i + 1) % m];
            area_rz += a.0 * b.1 - a.1 * b.0;
        }
        let ccw = area_rz >= 0.0;

        for e in 0..profile_edges {
            let j0 = e;
            let j1 = if closed { (e + 1) % m } else { e + 1 };
            let (r0, z0, r1, z1, row0, row1) = if ccw {
                (rz[j0].0, rz[j0].1, rz[j1].0, rz[j1].1, j0, j1)
            } else {
                (rz[j1].0, rz[j1].1, rz[j0].0, rz[j0].1, j1, j0)
            };
            let dr = r1 - r0;
            let dz = z1 - z0;

            for col in 0..segs {
                let c0 = col;
                let c1 = if full {
                    (col + 1) % segs
                } else {
                    col + 1
                };
                let p00 = at(row0, c0);
                let p10 = at(row1, c0);
                let p01 = at(row0, c1);
                let p11 = at(row1, c1);
                let n = |p: Vec3| {
                    let axial = axis.dot(p);
                    let mut radial = p.sub(axis.scale(axial));
                    let rlen = radial.length();
                    let radial_hat = if rlen > 1e-8 {
                        radial = radial.scale(1.0 / rlen);
                        radial
                    } else {
                        Vec3::X
                    };
                    let mut n = radial_hat.scale(dz).add(axis.scale(-dr));
                    if n.length() < 1e-8 {
                        n = radial_hat;
                    } else {
                        n = n.normalize();
                    }
                    n
                };
                let n00 = n(p00);
                let n10 = n(p10);
                let n01 = n(p01);
                let n11 = n(p11);
                // Same winding as viewer / cylinder_y (CCW front in NDC).
                mesh.push_tri_vn(p00, p01, p11, n00, n01, n11);
                mesh.push_tri_vn(p00, p11, p10, n00, n11, n10);
            }
            let _ = cols;
        }

        if solid && closed && !full {
            let ring0: Vec<Vec3> = (0..m).map(|j| at(j, 0)).collect();
            let ring_n: Vec<Vec3> = (0..m).map(|j| at(j, segs)).collect();
            let c0 = ring_centroid(&ring0);
            let c_n = ring_centroid(&ring_n);
            for j in 0..m {
                let j1 = (j + 1) % m;
                // Outward (into the open sector) under our CCW front-face cull.
                let n0 = ring0[j]
                    .sub(c0)
                    .cross(ring0[j1].sub(c0))
                    .normalize();
                let n1 = ring_n[j1]
                    .sub(c_n)
                    .cross(ring_n[j].sub(c_n))
                    .normalize();
                mesh.push_tri(c0, ring0[j], ring0[j1], n0);
                mesh.push_tri(c_n, ring_n[j1], ring_n[j], n1);
            }
        }
    }

    if mesh.positions.is_empty() {
        None
    } else {
        Some(mesh)
    }
}

fn loft_blend(t: f32, blend: &str) -> f32 {
    let x = t.clamp(0.0, 1.0);
    match blend {
        "sine" => (PI * x * 0.5).sin(),
        "cosine" => 0.5 - 0.5 * (PI * x).cos(),
        "tan" => (PI * x * 0.25).tan(),
        "cotan" => 1.0 - (PI * (1.0 - x) * 0.25).tan(),
        _ => x,
    }
}

fn mesh_loft(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let Value::List(sections) = params.get("sections")? else {
        return None;
    };
    if sections.len() < 2 {
        return None;
    }
    let solid = as_bool(params.get("solid"), true);
    let blend = match params.get("blend") {
        Some(Value::String(s)) => s.to_ascii_lowercase(),
        _ => "linear".into(),
    };

    let circle_boost = match quality {
        PreviewQuality::Fast => PreviewQuality::Fast,
        PreviewQuality::Near => PreviewQuality::Near,
    };
    let loft_div = match quality {
        PreviewQuality::Fast => 12,
        // Viewer: max(16, ceil(64 / (S-1)))
        PreviewQuality::Near => 24,
    };
    let per_edge_budget = match quality {
        PreviewQuality::Fast => 48u32,
        PreviewQuality::Near => 96u32,
    };

    let mut rings_raw: Vec<Vec<Vec3>> = Vec::new();
    for s in sections {
        let Value::Map(sec) = s else { return None };
        let ring = section_ring_3d_posed(sec, circle_boost, ParentPose::default())?;
        rings_raw.push(ring);
    }

    let basis = section_basis(&rings_raw[0]);
    let oriented: Vec<Vec<Vec3>> = rings_raw
        .iter()
        .map(|r| ensure_ccw(r, basis.u, basis.v))
        .collect();

    let mut driver_idx = 0usize;
    for i in 1..oriented.len() {
        if oriented[i].len() < oriented[driver_idx].len() {
            driver_idx = i;
        }
    }
    let driver = &oriented[driver_idx];
    let n_edges = driver.len().max(1);
    let per_edge = (per_edge_budget / n_edges as u32).max(8);
    let driver_dense = densify_ring(driver, per_edge);
    let count = driver_dense.len();
    let driver_center = ring_centroid(driver);

    let mut angles: Vec<f32> = driver_dense
        .iter()
        .map(|p| polar_angle(*p, driver_center, basis.u, basis.v))
        .collect();
    for i in 1..angles.len() {
        while angles[i] - angles[i - 1] > PI {
            angles[i] -= TAU;
        }
        while angles[i] - angles[i - 1] < -PI {
            angles[i] += TAU;
        }
    }

    let rings: Vec<Vec<Vec3>> = oriented
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            if idx == driver_idx {
                driver_dense.clone()
            } else {
                let c = ring_centroid(r);
                angles
                    .iter()
                    .map(|&theta| hit_ring_at_angle(r, c, basis.u, basis.v, theta))
                    .collect()
            }
        })
        .collect();

    let s_count = rings.len();
    let centers: Vec<Vec3> = rings.iter().map(|r| ring_centroid(r)).collect();
    let locals: Vec<Vec<Vec3>> = rings
        .iter()
        .zip(centers.iter())
        .map(|(r, c)| r.iter().map(|p| p.sub(*c)).collect())
        .collect();

    let mut skin: Vec<Vec<Vec3>> = Vec::new();
    for s in 0..s_count - 1 {
        for ti in 0..loft_div {
            let t = ti as f32 / loft_div as f32;
            let shape_w = loft_blend(t, &blend);
            let c = centers[s].lerp(centers[s + 1], t);
            let mut row = Vec::with_capacity(count);
            for i in 0..count {
                let local = locals[s][i].lerp(locals[s + 1][i], shape_w);
                row.push(c.add(local));
            }
            skin.push(row);
        }
    }
    skin.push(rings[s_count - 1].clone());

    let rows = skin.len();
    let mut mesh = TriangleMesh::empty(color);
    let mut positions = Vec::with_capacity(rows * count);
    for row in &skin {
        positions.extend_from_slice(row);
    }
    let mut normals = vec![Vec3::ZERO; positions.len()];
    let mut ncounts = vec![0u32; positions.len()];
    for s in 0..rows - 1 {
        for i in 0..count {
            let j = (i + 1) % count;
            let a = s * count + i;
            let b = s * count + j;
            let c = (s + 1) * count + j;
            let d = (s + 1) * count + i;
            let n = positions[b]
                .sub(positions[a])
                .cross(positions[d].sub(positions[a]));
            if n.length() < 1e-12 {
                continue;
            }
            let n = n.normalize();
            for idx in [a, b, c, d] {
                normals[idx] = normals[idx].add(n);
                ncounts[idx] += 1;
            }
        }
    }
    for i in 0..normals.len() {
        normals[i] = if ncounts[i] > 0 {
            normals[i].normalize()
        } else {
            Vec3::Z
        };
    }

    let base = mesh.positions.len() as u32;
    mesh.positions.extend_from_slice(&positions);
    mesh.normals.extend_from_slice(&normals);
    for s in 0..rows - 1 {
        for i in 0..count {
            let j = (i + 1) % count;
            let a = base + (s * count + i) as u32;
            let b = base + (s * count + j) as u32;
            let c = base + ((s + 1) * count + j) as u32;
            let d = base + ((s + 1) * count + i) as u32;
            mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }

    if solid {
        let first = &oriented[0];
        let last = oriented.last().unwrap();
        let c0 = ring_centroid(first);
        let c_n = ring_centroid(last);
        for i in 0..first.len() {
            let j = (i + 1) % first.len();
            mesh.push_tri(
                c0,
                first[j],
                first[i],
                first[j].sub(c0).cross(first[i].sub(c0)).normalize(),
            );
        }
        for i in 0..last.len() {
            let j = (i + 1) % last.len();
            mesh.push_tri(
                c_n,
                last[i],
                last[j],
                last[i].sub(c_n).cross(last[j].sub(c_n)).normalize(),
            );
        }
    }

    Some(mesh)
}

struct Basis {
    u: Vec3,
    v: Vec3,
}

fn section_basis(ring: &[Vec3]) -> Basis {
    let center = ring_centroid(ring);
    let mut normal = Vec3::ZERO;
    for i in 0..ring.len() {
        let a = ring[i].sub(center);
        let b = ring[(i + 1) % ring.len()].sub(center);
        normal = normal.add(a.cross(b));
    }
    let normal = if normal.length() < 1e-8 {
        Vec3::Z
    } else {
        normal.normalize()
    };
    let mut u = Vec3::X;
    if u.dot(normal).abs() > 0.9 {
        u = Vec3::Y;
    }
    u = u.sub(normal.scale(u.dot(normal))).normalize();
    let v = normal.cross(u).normalize();
    Basis { u, v }
}

fn ensure_ccw(ring: &[Vec3], u: Vec3, v: Vec3) -> Vec<Vec3> {
    let c = ring_centroid(ring);
    let mut area = 0.0f32;
    for i in 0..ring.len() {
        let a = ring[i].sub(c);
        let b = ring[(i + 1) % ring.len()].sub(c);
        area += a.dot(u) * b.dot(v) - a.dot(v) * b.dot(u);
    }
    if area >= 0.0 {
        ring.to_vec()
    } else {
        ring.iter().rev().copied().collect()
    }
}

fn densify_ring(ring: &[Vec3], per_edge: u32) -> Vec<Vec3> {
    let div = per_edge.max(1);
    let mut out = Vec::new();
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        for k in 0..div {
            let t = k as f32 / div as f32;
            out.push(a.lerp(b, t));
        }
    }
    out
}

fn polar_angle(p: Vec3, origin: Vec3, u: Vec3, v: Vec3) -> f32 {
    let d = p.sub(origin);
    d.dot(v).atan2(d.dot(u))
}

fn hit_ring_at_angle(ring: &[Vec3], origin: Vec3, u: Vec3, v: Vec3, theta: f32) -> Vec3 {
    let dx = theta.cos();
    let dy = theta.sin();
    let mut best_s = f32::INFINITY;
    let mut hit: Option<Vec3> = None;
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let ax = a.sub(origin).dot(u);
        let ay = a.sub(origin).dot(v);
        let bx = b.sub(origin).dot(u);
        let by = b.sub(origin).dot(v);
        let ex = bx - ax;
        let ey = by - ay;
        let det = ex * dy - ey * dx;
        if det.abs() < 1e-14 {
            continue;
        }
        let s = (ex * ay - ey * ax) / det;
        let t = (dx * ay - dy * ax) / det;
        if t < -1e-8 || t > 1.0 + 1e-8 || s <= 1e-8 {
            continue;
        }
        if s < best_s {
            best_s = s;
            hit = Some(a.lerp(b, t.clamp(0.0, 1.0)));
        }
    }
    if let Some(h) = hit {
        return h;
    }
    let dir = u.scale(dx).add(v.scale(dy));
    let mut best = ring[0];
    let mut best_dot = f32::NEG_INFINITY;
    for &p in ring {
        let d = p.sub(origin).dot(dir);
        if d > best_dot {
            best_dot = d;
            best = p;
        }
    }
    best
}

fn mesh_sweep(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let section = section_map(params)?;
    let path = match params.get("path")? {
        Value::Map(m) => m,
        _ => return None,
    };
    let path_pts = path_points_3d(path);
    if path_pts.len() < 2 {
        return None;
    }
    let solid = as_bool(params.get("solid"), true);
    let orient = match params.get("orient") {
        Some(Value::String(s)) => s.to_ascii_lowercase(),
        _ => "frenet".to_string(),
    };
    let ref_dir = params.get("refDir").and_then(|v| match v {
        Value::Vector(a) if a.len() >= 3 => {
            Some(Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32))
        }
        Value::String(s) => {
            let nums: Vec<f32> = s
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            if nums.len() >= 3 {
                Some(Vec3::new(nums[0], nums[1], nums[2]))
            } else {
                None
            }
        }
        _ => None,
    });
    // Section in local 2D; sweep along path with viewer-like frames + edge normals.
    let poly = section_polylines_2d(section, quality).into_iter().next()?;
    let mut profile = poly.points;
    if profile.len() < 3 {
        return None;
    }
    if profile.first().unwrap().0 == profile.last().unwrap().0
        && profile.first().unwrap().1 == profile.last().unwrap().1
        || poly.closed
    {
        if (profile[0].0 - profile.last().unwrap().0).abs() < 1e-5
            && (profile[0].1 - profile.last().unwrap().1).abs() < 1e-5
        {
            profile.pop();
        }
    }
    // Ensure CCW section so edge outward normals and end-cap winding agree.
    let mut area2 = 0.0f32;
    for i in 0..profile.len() {
        let (x0, y0) = profile[i];
        let (x1, y1) = profile[(i + 1) % profile.len()];
        area2 += x0 * y1 - x1 * y0;
    }
    if area2 < 0.0 {
        profile.reverse();
    }
    let corner_radius = params
        .get("outerCornerRadius")
        .and_then(|v| v.as_number())
        .map(|n| n as f32)
        .filter(|r| *r > 0.0);
    let deg_per_seg = match quality {
        PreviewQuality::Fast => 8.0,
        PreviewQuality::Near => 4.0,
    };
    let path_dense = apply_path_corners_round(&path_pts, corner_radius, deg_per_seg);
    let frames = build_sweep_frames(&path_dense, &orient, ref_dir);
    if frames.len() != path_dense.len() {
        return None;
    }

    let mut mesh = skin_sweep_profile(&path_dense, &frames, &profile, color);
    if solid {
        // Ear-clip the (possibly concave) 2D profile — centroid fans flip on flag sections.
        let tris = ear_clip_2d(&profile);
        let (t0, n0, b0) = frames[0];
        let (tn, nn, bn) = *frames.last().unwrap();
        let p0 = path_dense[0];
        let pn = *path_dense.last().unwrap();
        let n_start = t0.scale(-1.0);
        let n_end = tn;
        for [ia, ib, ic] in tris {
            let a = profile[ia];
            let b = profile[ib];
            let c = profile[ic];
            let sa = p0.add(n0.scale(a.0)).add(b0.scale(a.1));
            let sb = p0.add(n0.scale(b.0)).add(b0.scale(b.1));
            let sc = p0.add(n0.scale(c.0)).add(b0.scale(c.1));
            // Start cap: outward −t (reverse winding vs CCW profile).
            mesh.push_tri(sa, sc, sb, n_start);
            let ea = pn.add(nn.scale(a.0)).add(bn.scale(a.1));
            let eb = pn.add(nn.scale(b.0)).add(bn.scale(b.1));
            let ec = pn.add(nn.scale(c.0)).add(bn.scale(c.1));
            mesh.push_tri(ea, eb, ec, n_end);
        }
    }
    Some(mesh)
}

/// Ear-clip a simple CCW polygon in 2D. Returns index triples into `poly`.
fn ear_clip_2d(poly: &[(f32, f32)]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[0, 1, 2]];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let i0 = idx[(i + m - 1) % m];
            let i1 = idx[i];
            let i2 = idx[(i + 1) % m];
            let a = poly[i0];
            let b = poly[i1];
            let c = poly[i2];
            // Convex ear for CCW: cross >= 0
            let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if cross <= 1e-12 {
                continue;
            }
            let mut empty = true;
            for &j in &idx {
                if j == i0 || j == i1 || j == i2 {
                    continue;
                }
                if point_in_tri_2d(poly[j], a, b, c) {
                    empty = false;
                    break;
                }
            }
            if !empty {
                continue;
            }
            out.push([i0, i1, i2]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

fn point_in_tri_2d(
    p: (f32, f32),
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
) -> bool {
    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let b1 = sign(p, a, b);
    let b2 = sign(p, b, c);
    let b3 = sign(p, c, a);
    let has_neg = (b1 < 0.0) || (b2 < 0.0) || (b3 < 0.0);
    let has_pos = (b1 > 0.0) || (b2 > 0.0) || (b3 > 0.0);
    !(has_neg && has_pos)
}

fn mesh_pipe(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let path = match params.get("path")? {
        Value::Map(m) => m,
        _ => return None,
    };
    let path_pts = path_points_3d(path);
    if path_pts.len() < 2 {
        return None;
    }
    let radius = num(params, "radius", 1.0).max(1e-6) as f32;
    let inner = params
        .get("innerRadius")
        .and_then(|v| v.as_number())
        .map(|n| n as f32)
        .filter(|&r| r > 1e-6 && r < radius);

    let ring_n = match quality {
        PreviewQuality::Fast => 20,
        PreviewQuality::Near => 40,
    };
    let deg_per_seg = match quality {
        PreviewQuality::Fast => 6.0,
        PreviewQuality::Near => 4.0,
    };
    let path_dense = apply_path_corners_round(&path_pts, None, deg_per_seg);
    let frames = build_sweep_frames(&path_dense, "frenet", None);

    let circle = |r: f32| -> Vec<(f32, f32)> {
        (0..ring_n)
            .map(|i| {
                let a = TAU * i as f32 / ring_n as f32;
                (a.cos() * r, a.sin() * r)
            })
            .collect()
    };

    let mut mesh = TriangleMesh::empty(color);
    let outer_prof = circle(radius);
    let rows_outer: Vec<Vec<Vec3>> = path_dense
        .iter()
        .zip(frames.iter())
        .map(|(p, (_t, n, b))| {
            outer_prof
                .iter()
                .map(|(u, v)| p.add(n.scale(*u)).add(b.scale(*v)))
                .collect()
        })
        .collect();
    mesh.append(&skin_rows(&rows_outer, color, true));

    if let Some(ri) = inner {
        let inner_prof = circle(ri);
        let rows_inner: Vec<Vec<Vec3>> = path_dense
            .iter()
            .zip(frames.iter())
            .map(|(p, (_t, n, b))| {
                inner_prof
                    .iter()
                    .map(|(u, v)| p.add(n.scale(*u)).add(b.scale(*v)))
                    .collect()
            })
            .collect();
        // Flip winding for inward-facing normals.
        let inner_mesh = skin_rows(&rows_inner, color, false);
        mesh.append(&inner_mesh);
        // End annuli — match viewer `buildPipeGeometry` (CCW from outside).
        let a0 = &rows_outer[0];
        let b0 = &rows_inner[0];
        let a1 = rows_outer.last().unwrap();
        let b1 = rows_inner.last().unwrap();
        for i in 0..ring_n as usize {
            let j = (i + 1) % ring_n as usize;
            // Start / end annuli (viewer winding). Emit both sides so ends never cull away.
            mesh.push_quad(a0[i], b0[i], b0[j], a0[j]);
            mesh.push_quad(a0[i], a0[j], b0[j], b0[i]);
            mesh.push_quad(a1[i], a1[j], b1[j], b1[i]);
            mesh.push_quad(a1[i], b1[i], b1[j], a1[j]);
        }
    } else {
        // Solid disc caps — match viewer fan winding.
        let first = &rows_outer[0];
        let last = rows_outer.last().unwrap();
        let c0 = ring_centroid(first);
        let c_n = ring_centroid(last);
        for i in 0..first.len() {
            let j = (i + 1) % first.len();
            mesh.push_tri(
                c0,
                first[j],
                first[i],
                first[j].sub(c0).cross(first[i].sub(c0)).normalize(),
            );
            mesh.push_tri(
                c_n,
                last[i],
                last[j],
                last[i].sub(c_n).cross(last[j].sub(c_n)).normalize(),
            );
        }
    }
    Some(mesh)
}

fn rotate_around_axis(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let a = axis.normalize();
    let c = angle.cos();
    let s = angle.sin();
    // Rodrigues: v c + (a × v) s + a (a · v) (1 − c)
    v.scale(c)
        .add(a.cross(v).scale(s))
        .add(a.scale(a.dot(v) * (1.0 - c)))
}

/// Viewer `applyPathCorners` (round): circular fillet so fixed-orient normals stay radial.
fn apply_path_corners_round(
    pts: &[Vec3],
    corner_radius: Option<f32>,
    deg_per_seg: f32,
) -> Vec<Vec3> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let corner_dot = (25.0_f32 * PI / 180.0).cos();
    let mut min_edge = f32::INFINITY;
    for w in pts.windows(2) {
        min_edge = min_edge.min(w[1].sub(w[0]).length());
    }
    let default_r = (min_edge * 0.25).max(1e-6);
    let r_req = corner_radius.filter(|r| *r > 0.0).unwrap_or(default_r);

    let mut out = Vec::new();
    out.push(pts[0]);
    for i in 1..pts.len() - 1 {
        let a = pts[i - 1];
        let b = pts[i];
        let c = pts[i + 1];
        let len_in = b.sub(a).length();
        let len_out = c.sub(b).length();
        if len_in < 1e-9 || len_out < 1e-9 {
            continue;
        }
        let u = a.sub(b).normalize(); // B → A
        let v = c.sub(b).normalize(); // B → C
        let tin = b.sub(a).normalize();
        let tout = c.sub(b).normalize();
        if tin.dot(tout) >= corner_dot {
            out.push(b);
            continue;
        }
        let dot = u.dot(v).clamp(-1.0, 1.0);
        let alpha = dot.acos();
        if !(alpha > 1e-6) || alpha >= PI - 1e-6 {
            out.push(b);
            continue;
        }
        let half = alpha * 0.5;
        let tan_half = half.tan();
        if !(tan_half > 1e-9) {
            out.push(b);
            continue;
        }
        let max_trim = len_in.min(len_out) * 0.49;
        let mut trim = r_req / tan_half;
        let mut r = r_req;
        if trim > max_trim {
            trim = max_trim;
            r = trim * tan_half;
        }
        let p1 = b.add(u.scale(trim));
        let p2 = b.add(v.scale(trim));
        let sin_half = half.sin();
        if !(sin_half > 1e-9) {
            out.push(b);
            continue;
        }
        let bis = u.add(v);
        if bis.length() < 1e-12 {
            out.push(b);
            continue;
        }
        let center = b.add(bis.normalize().scale(r / sin_half));
        let a0 = p1.sub(center);
        let a1 = p2.sub(center);
        let mut plane_n = u.cross(v);
        if plane_n.length() < 1e-12 {
            out.push(p1);
            out.push(p2);
            continue;
        }
        plane_n = plane_n.normalize();
        let ang = a0
            .normalize()
            .dot(a1.normalize())
            .clamp(-1.0, 1.0)
            .acos();
        let sign = if a0.cross(a1).dot(plane_n) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let sweep = sign * ang;
        let segs = ((sweep.abs() * 180.0 / PI) / deg_per_seg.max(1.0))
            .ceil()
            .max(12.0) as u32;
        out.push(p1);
        for s in 1..segs {
            let fr = s as f32 / segs as f32;
            out.push(center.add(rotate_around_axis(a0, plane_n, sweep * fr)));
        }
        out.push(p2);
    }
    out.push(*pts.last().unwrap());
    // Dedupe near-coincident samples from join points.
    let mut deduped = Vec::with_capacity(out.len());
    for p in out {
        if let Some(last) = deduped.last() {
            if p.sub(*last).length() < 1e-5 {
                continue;
            }
        }
        deduped.push(p);
    }
    deduped
}

fn project_perp(v: Vec3, t: Vec3) -> Option<Vec3> {
    let p = v.sub(t.scale(v.dot(t)));
    if p.length() < 1e-8 {
        None
    } else {
        Some(p.normalize())
    }
}

fn initial_normal(t: Vec3) -> Vec3 {
    let n = if t.z.abs() < 0.9 {
        Vec3::Z.cross(t)
    } else {
        Vec3::X.cross(t)
    };
    if n.length() < 1e-8 {
        Vec3::Y
    } else {
        n.normalize()
    }
}

/// Viewer-like section frames: `(t, n, b)` with `p = origin + n*u + b*v`.
fn build_sweep_frames(
    pts: &[Vec3],
    orient: &str,
    ref_dir: Option<Vec3>,
) -> Vec<(Vec3, Vec3, Vec3)> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let t = if i == 0 {
            pts[1].sub(pts[0])
        } else if i + 1 == n {
            pts[i].sub(pts[i - 1])
        } else {
            // Viewer: average in/out tangents on smooth (round) runs.
            let tin = pts[i].sub(pts[i - 1]);
            let tout = pts[i + 1].sub(pts[i]);
            let tin_n = if tin.length() < 1e-8 {
                Vec3::X
            } else {
                tin.normalize()
            };
            let tout_n = if tout.length() < 1e-8 {
                tin_n
            } else {
                tout.normalize()
            };
            let sum = tin_n.add(tout_n);
            if sum.length() < 1e-8 {
                tout_n
            } else {
                sum
            }
        };
        tangents.push(if t.length() < 1e-8 {
            Vec3::X
        } else {
            t.normalize()
        });
    }

    let mut frames = Vec::with_capacity(n);
    let mut prev_n: Option<Vec3> = None;
    let mut prev_b: Option<Vec3> = None;
    for i in 0..n {
        let t = tangents[i];
        let mut n_axis = match orient {
            "fixed" => {
                if let Some(r) = ref_dir.and_then(|r| project_perp(r, t)) {
                    r
                } else if let Some(pn) = prev_n {
                    let n = pn.sub(t.scale(pn.dot(t)));
                    if n.length() < 1e-8 {
                        initial_normal(t)
                    } else {
                        n.normalize()
                    }
                } else {
                    initial_normal(t)
                }
            }
            "parallel" => {
                // b ≈ refDir; n = up × t so t×n ≈ up after ortho.
                if let Some(up) = ref_dir.and_then(|r| project_perp(r, t)) {
                    let n = up.cross(t);
                    if n.length() < 1e-8 {
                        initial_normal(t)
                    } else {
                        n.normalize()
                    }
                } else if let Some(pn) = prev_n {
                    let n = pn.sub(t.scale(pn.dot(t)));
                    if n.length() < 1e-8 {
                        initial_normal(t)
                    } else {
                        n.normalize()
                    }
                } else {
                    initial_normal(t)
                }
            }
            _ => {
                // frenet: parallel-transport previous n
                if let Some(pn) = prev_n {
                    let n = pn.sub(t.scale(pn.dot(t)));
                    if n.length() < 1e-8 {
                        initial_normal(t)
                    } else {
                        n.normalize()
                    }
                } else {
                    initial_normal(t)
                }
            }
        };
        let mut b = t.cross(n_axis);
        if b.length() < 1e-8 {
            n_axis = initial_normal(t);
            b = t.cross(n_axis);
        }
        let mut b = b.normalize();
        n_axis = b.cross(t).normalize();
        if let Some(bp) = prev_b {
            if b.dot(bp) < 0.0 {
                b = b.scale(-1.0);
                n_axis = n_axis.scale(-1.0);
            }
        }
        prev_n = Some(n_axis);
        prev_b = Some(b);
        frames.push((t, n_axis, b));
    }
    frames
}

/// Skin a 2D profile along path frames (viewer `appendSmoothSlotRun`).
/// Each profile edge is its own strip so sharp corners keep hard normals.
fn skin_sweep_profile(
    path: &[Vec3],
    frames: &[(Vec3, Vec3, Vec3)],
    profile: &[(f32, f32)],
    color: [f32; 4],
) -> TriangleMesh {
    let mut mesh = TriangleMesh::empty(color);
    let m = profile.len();
    let s_count = path.len();
    if m < 2 || s_count < 2 || frames.len() != s_count {
        return mesh;
    }

    let mut ring = profile.to_vec();
    let mut area = 0.0f32;
    for i in 0..m {
        let (x0, y0) = ring[i];
        let (x1, y1) = ring[(i + 1) % m];
        area += x0 * y1 - x1 * y0;
    }
    if area < 0.0 {
        ring.reverse();
    }

    for j in 0..m {
        let j1 = (j + 1) % m;
        let (u0, v0) = ring[j];
        let (u1, v1) = ring[j1];
        // Outward 2D normal of CCW edge (viewed along +t): (dy, -dx).
        let du = u1 - u0;
        let dv = v1 - v0;
        let mut n2x = dv;
        let mut n2y = -du;
        let len2 = (n2x * n2x + n2y * n2y).sqrt();
        if len2 > 1e-12 {
            n2x /= len2;
            n2y /= len2;
        } else {
            n2x = 1.0;
            n2y = 0.0;
        }

        let base = mesh.positions.len() as u32;
        let mut positions = Vec::with_capacity(s_count * 2);
        let mut normals = Vec::with_capacity(s_count * 2);
        for i in 0..s_count {
            let (_t, n, b) = frames[i];
            let p0 = path[i].add(n.scale(u0)).add(b.scale(v0));
            let p1 = path[i].add(n.scale(u1)).add(b.scale(v1));
            let mut n3 = n.scale(n2x).add(b.scale(n2y));
            if n3.length() < 1e-12 {
                n3 = n;
            } else {
                n3 = n3.normalize();
            }
            positions.push(p0);
            positions.push(p1);
            normals.push(n3);
            normals.push(n3);
        }
        // Pick winding so geometric normal agrees with frame-mapped outward.
        // (Needed for DoubleSide geo-flip: top rims otherwise shade as backs.)
        let mut reverse = false;
        if s_count >= 2 {
            let a = positions[0];
            let bpt = positions[1];
            let d = positions[2];
            let raw = bpt.sub(a).cross(d.sub(a));
            if raw.length() > 1e-12 && raw.dot(normals[0]) < 0.0 {
                reverse = true;
            }
        }
        mesh.positions.extend_from_slice(&positions);
        mesh.normals.extend_from_slice(&normals);
        for i in 0..s_count - 1 {
            let a = base + (i * 2) as u32;
            let bidx = a + 1;
            let c = a + 3;
            let d = a + 2;
            if reverse {
                mesh.indices.extend_from_slice(&[a, d, c, a, c, bidx]);
            } else {
                mesh.indices.extend_from_slice(&[a, bidx, c, a, c, d]);
            }
        }
    }
    mesh
}

fn skin_rows(rows: &[Vec<Vec3>], color: [f32; 4], outward: bool) -> TriangleMesh {
    let mut mesh = TriangleMesh::empty(color);
    if rows.len() < 2 || rows[0].is_empty() {
        return mesh;
    }
    let count = rows[0].len();
    let rcount = rows.len();
    let mut positions = Vec::with_capacity(rcount * count);
    for row in rows {
        for i in 0..count {
            positions.push(row[i]);
        }
    }
    let mut normals = vec![Vec3::ZERO; positions.len()];
    let mut counts = vec![0u32; positions.len()];
    for s in 0..rcount - 1 {
        for i in 0..count {
            let j = (i + 1) % count;
            let a = s * count + i;
            let b = s * count + j;
            let c = (s + 1) * count + j;
            let d = (s + 1) * count + i;
            let n = if outward {
                positions[b]
                    .sub(positions[a])
                    .cross(positions[d].sub(positions[a]))
            } else {
                positions[d]
                    .sub(positions[a])
                    .cross(positions[b].sub(positions[a]))
            };
            if n.length() < 1e-12 {
                continue;
            }
            let n = n.normalize();
            for idx in [a, b, c, d] {
                normals[idx] = normals[idx].add(n);
                counts[idx] += 1;
            }
        }
    }
    for i in 0..normals.len() {
        normals[i] = if counts[i] > 0 {
            normals[i].normalize()
        } else {
            Vec3::Y
        };
    }
    let base = mesh.positions.len() as u32;
    mesh.positions.extend_from_slice(&positions);
    mesh.normals.extend_from_slice(&normals);
    for s in 0..rcount - 1 {
        for i in 0..count {
            let j = (i + 1) % count;
            let a = base + (s * count + i) as u32;
            let b = base + (s * count + j) as u32;
            let c = base + ((s + 1) * count + j) as u32;
            let d = base + ((s + 1) * count + i) as u32;
            if outward {
                mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
            } else {
                mesh.indices.extend_from_slice(&[a, d, c, a, c, b]);
            }
        }
    }
    mesh
}

/// Section AABB extent helper for placeholders (unused externally for now).
#[allow(dead_code)]
pub fn section_extent(section: &IndexMap<String, Value>, quality: PreviewQuality) -> f32 {
    let rings = section_rings_3d(section, quality, false);
    let mut max_r = 1.0f32;
    for r in rings {
        for p in r {
            max_r = max_r.max(p.length());
        }
    }
    max_r
}
