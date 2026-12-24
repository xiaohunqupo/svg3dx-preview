//! Extrude / revolve / loft / sweep / pipe meshes.

use indexmap::IndexMap;
use std::f32::consts::{PI, TAU};
use svg3dx_core::{PrimitiveKind, Value};

use crate::math::{Mat4, Vec3};
use crate::mesh::section::{
    as_bool, path_points_3d_quality, revolve_default_xf, ring_centroid, section_frame,
    section_map, parse_section_profiles_2d, section_open_line_strips,
    section_profiles_3d_posed, SectionProfile3D, ParentPose,
};
use crate::mesh::types::{LineStrip, TriangleMesh};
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
        PrimitiveKind::Section => mesh_section_face(params, color, quality),
        PrimitiveKind::Text => mesh_text_face(params, color, quality),
        _ => None,
    }
}

/// Open section stroke wires alongside construct / standalone section meshes.
pub fn mesh_construct_open_wires(
    kind: PrimitiveKind,
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Vec<LineStrip> {
    match kind {
        PrimitiveKind::Section => {
            section_open_line_strips(params, color, quality, ParentPose::default())
        }
        PrimitiveKind::Extrude => {
            let Some(section) = section_map(params) else {
                return Vec::new();
            };
            // Same parent pose as `mesh_extrude`.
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
            section_open_line_strips(section, color, quality, parent)
        }
        PrimitiveKind::Loft => {
            let Some(Value::List(sections)) = params.get("sections") else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for sec in sections {
                let Value::Map(map) = sec else { continue };
                out.extend(section_open_line_strips(
                    map,
                    color,
                    quality,
                    ParentPose::default(),
                ));
            }
            out
        }
        // Sweep / revolve open wires need path/body frames; omit until aligned.
        _ => Vec::new(),
    }
}

fn push_triangulated_cap(
    mesh: &mut TriangleMesh,
    ring: &[Vec3],
    normal: Vec3,
    holes: &[Vec<Vec3>],
) {
    for [a, b, c] in triangulate_polygon_3d(ring, normal, holes) {
        mesh.push_tri(a, b, c, normal);
    }
}

fn triangulate_polygon_3d(
    ring: &[Vec3],
    normal: Vec3,
    holes: &[Vec<Vec3>],
) -> Vec<[Vec3; 3]> {
    if ring.len() < 3 {
        return Vec::new();
    }
    let mut n = normal;
    if n.length() < 1e-8 {
        n = Vec3::Z;
    } else {
        n = n.normalize();
    }
    let mut u = if n.z.abs() < 0.9 {
        Vec3::Z.cross(n)
    } else {
        Vec3::Y.cross(n)
    };
    if u.length() < 1e-8 {
        u = Vec3::X;
    } else {
        u = u.normalize();
    }
    let v = n.cross(u).normalize();
    let origin = ring[0];
    let to2 = |p: Vec3| -> (f64, f64) {
        let d = p.sub(origin);
        (d.dot(u) as f64, d.dot(v) as f64)
    };
    let mut flat: Vec<f64> = Vec::new();
    let mut all_pts: Vec<Vec3> = ring.to_vec();
    for p in ring {
        let (x, y) = to2(*p);
        flat.push(x);
        flat.push(y);
    }
    let mut hole_idx = Vec::new();
    let mut offset = ring.len();
    for h in holes {
        if h.len() < 3 {
            continue;
        }
        hole_idx.push(offset);
        for p in h {
            all_pts.push(*p);
            let (x, y) = to2(*p);
            flat.push(x);
            flat.push(y);
        }
        offset += h.len();
    }
    let Ok(indices) = earcutr::earcut(&flat, &hole_idx, 2) else {
        return Vec::new();
    };
    let mut tris = Vec::new();
    for chunk in indices.chunks(3) {
        if chunk.len() < 3 {
            continue;
        }
        let a = all_pts[chunk[0]];
        let b = all_pts[chunk[1]];
        let c = all_pts[chunk[2]];
        let fnrm = b.sub(a).cross(c.sub(a));
        if fnrm.dot(n) < 0.0 {
            tris.push([a, c, b]);
        } else {
            tris.push([a, b, c]);
        }
    }
    tris
}

fn extrude_one_profile(
    mesh: &mut TriangleMesh,
    prof: &SectionProfile3D,
    dir: Vec3,
    length: f32,
) {
    let ring = &prof.outer;
    if ring.len() < 3 {
        return;
    }
    let top: Vec<Vec3> = ring.iter().map(|p| p.add(dir.scale(length))).collect();
    let hole_tops: Vec<Vec<Vec3>> = prof
        .holes
        .iter()
        .map(|hr| hr.iter().map(|p| p.add(dir.scale(length))).collect())
        .collect();
    let n_bot = dir.scale(-1.0);
    let n_top = dir;
    push_triangulated_cap(mesh, ring, n_bot, &prof.holes);
    push_triangulated_cap(mesh, &top, n_top, &hole_tops);
    let m = ring.len();
    for i in 0..m {
        let j = (i + 1) % m;
        mesh.push_quad(ring[i], ring[j], top[j], top[i]);
    }
    for hole in &prof.holes {
        if hole.len() < 3 {
            continue;
        }
        let ht: Vec<Vec3> = hole.iter().map(|p| p.add(dir.scale(length))).collect();
        let hm = hole.len();
        for i in 0..hm {
            let j = (i + 1) % hm;
            mesh.push_quad(ht[j], ht[i], hole[i], hole[j]);
        }
    }
}

fn mesh_text_face(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let mut shape = IndexMap::new();
    shape.insert("tag".into(), Value::String("text".into()));
    for key in [
        "text",
        "x",
        "y",
        "font-size",
        "font-family",
        "text-anchor",
        "dominant-baseline",
    ] {
        if let Some(v) = params.get(key) {
            shape.insert(key.into(), v.clone());
        }
    }
    let mut section = IndexMap::new();
    section.insert("shapes".into(), Value::List(vec![Value::Map(shape)]));
    mesh_section_face(&section, color, quality)
}

fn mesh_section_face(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let profiles = section_profiles_3d_posed(params, quality, true, ParentPose::default());
    if profiles.is_empty() {
        return None;
    }
    let mut mesh = TriangleMesh::empty(color);
    let n = Vec3::Z;
    for prof in &profiles {
        if prof.outer.len() < 3 {
            continue;
        }
        push_triangulated_cap(&mut mesh, &prof.outer, n, &prof.holes);
        push_triangulated_cap(&mut mesh, &prof.outer, n.scale(-1.0), &prof.holes);
    }
    if mesh.indices.is_empty() {
        None
    } else {
        Some(mesh)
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
    let profiles = section_profiles_3d_posed(section, quality, true, parent);
    if profiles.is_empty() {
        return None;
    }
    let length = num(params, "length", 1.0);
    if !(length.is_finite() && length > 0.0) {
        return None;
    }
    let length = length as f32;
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
    let mut mesh = TriangleMesh::empty(color);
    for prof in &profiles {
        extrude_one_profile(&mut mesh, prof, dir, length);
    }
    if mesh.indices.is_empty() {
        None
    } else {
        Some(mesh)
    }
}

fn mesh_revolve(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<TriangleMesh> {
    let section = section_map(params)?;
    let solid = as_bool(params.get("solid"), true);
    let angle_deg = num(params, "angle", 360.0).clamp(0.0, 360.0);
    // angle=0 is degenerate (no revolved sweep).
    if !(angle_deg > 0.0) {
        return None;
    }
    let angle_deg = angle_deg as f32;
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
    let profiles_2d = parse_section_profiles_2d(section, quality);
    if profiles_2d.is_empty() {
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

    let at_angle = |profile: &[Vec3], pi: usize, col: u32| -> Vec3 {
        let a = (col as f32 / segs as f32) * theta;
        let (s, c) = (a.sin(), a.cos());
        let p = profile[pi];
        Vec3::new(p.x * c - p.y * s, p.x * s + p.y * c, p.z)
    };

    for prof in &profiles_2d {
        let polylines: Vec<&crate::mesh::section::Polyline2> = std::iter::once(&prof.outer)
            .chain(prof.holes.iter())
            .collect();
        let mut cap_start_outer: Option<Vec<Vec3>> = None;
        let mut cap_end_outer: Option<Vec<Vec3>> = None;
        let mut cap_start_holes: Vec<Vec<Vec3>> = Vec::new();
        let mut cap_end_holes: Vec<Vec<Vec3>> = Vec::new();

        for (hi, poly) in polylines.into_iter().enumerate() {
        let is_outer = hi == 0;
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
                let p00 = at_angle(&profile, row0, c0);
                let p10 = at_angle(&profile, row1, c0);
                let p01 = at_angle(&profile, row0, c1);
                let p11 = at_angle(&profile, row1, c1);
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

        if solid && closed && !full && is_outer {
            cap_start_outer = Some((0..m).map(|j| at_angle(&profile, j, 0)).collect());
            cap_end_outer = Some((0..m).map(|j| at_angle(&profile, j, segs)).collect());
        } else if solid && closed && !full {
            let r0: Vec<Vec3> = (0..m).map(|j| at_angle(&profile, j, 0)).collect();
            let r1: Vec<Vec3> = (0..m).map(|j| at_angle(&profile, j, segs)).collect();
            cap_start_holes.push(r0);
            cap_end_holes.push(r1);
        }
        }

        if solid && !full {
            if let (Some(start), Some(end)) = (cap_start_outer, cap_end_outer) {
                push_triangulated_cap(&mut mesh, &start, Vec3::new(0.0, -1.0, 0.0), &cap_start_holes);
                push_triangulated_cap(&mut mesh, &end, Vec3::new(0.0, 1.0, 0.0), &cap_end_holes);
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

fn section_origin_from_map(sec: &IndexMap<String, Value>) -> Vec3 {
    mat4_from_section_transform(sec)
        .map(|m| Vec3::new(m.m[9], m.m[10], m.m[11]))
        .unwrap_or(Vec3::ZERO)
}

fn mat4_from_section_transform(sec: &IndexMap<String, Value>) -> Option<Mat4> {
    let Value::Map(xf) = sec.get("transform")? else {
        return None;
    };
    let m = xf.get("m")?.as_vector()?;
    if m.len() < 12 {
        return None;
    }
    let mut out = [0.0f32; 12];
    for i in 0..12 {
        out[i] = m[i] as f32;
    }
    Some(Mat4 { m: out })
}

fn polyline_arc_table(pts: &[Vec3]) -> Vec<f32> {
    let mut cum = vec![0.0];
    for i in 1..pts.len() {
        cum.push(cum[i - 1] + pts[i - 1].sub(pts[i]).length());
    }
    cum
}

fn project_onto_polyline(pts: &[Vec3], cum: &[f32], p: Vec3) -> f32 {
    let mut best_dist = f32::INFINITY;
    let mut best_s = 0.0;
    for i in 0..pts.len().saturating_sub(1) {
        let a = pts[i];
        let b = pts[i + 1];
        let ab = b.sub(a);
        let len_sq = ab.dot(ab);
        let t = if len_sq > 1e-20 {
            (p.sub(a).dot(ab) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = a.add(ab.scale(t));
        let d = q.sub(p).dot(q.sub(p));
        if d < best_dist {
            best_dist = d;
            best_s = cum[i] + len_sq.sqrt() * t;
        }
    }
    best_s
}

fn sample_polyline_at_arc(pts: &[Vec3], cum: &[f32], s: f32) -> Vec3 {
    let total = *cum.last().unwrap_or(&0.0);
    if total < 1e-12 {
        return pts[0];
    }
    let target = s.clamp(0.0, total);
    for i in 0..pts.len().saturating_sub(1) {
        let a = cum[i];
        let b = cum[i + 1];
        if target <= b || i + 2 == pts.len() {
            let span = b - a;
            let t = if span > 1e-12 { (target - a) / span } else { 0.0 };
            return pts[i].lerp(pts[i + 1], t);
        }
    }
    *pts.last().unwrap()
}

fn guide_center_at(pts: &[Vec3], cum: &[f32], o0: Vec3, o1: Vec3, t: f32) -> Option<Vec3> {
    let s0 = project_onto_polyline(pts, cum, o0);
    let s1 = project_onto_polyline(pts, cum, o1);
    if !(s1 > s0 + 1e-9) {
        return None;
    }
    let s = s0 + (s1 - s0) * t;
    let q = sample_polyline_at_arc(pts, cum, s);
    let q0 = sample_polyline_at_arc(pts, cum, s0);
    let q1 = sample_polyline_at_arc(pts, cum, s1);
    Some(q.add(o0.sub(q0).scale(1.0 - t)).add(o1.sub(q1).scale(t)))
}

/// Tangent at a polyline vertex. Interior points use the in/out bisector
/// (sweep round frames) so an arc vertex matches the curve, not one chord.
fn polyline_vertex_tangent(pts: &[Vec3], i: usize) -> Vec3 {
    if pts.len() < 2 {
        return Vec3::X;
    }
    let last = pts.len() - 1;
    if i == 0 {
        let seg = pts[1].sub(pts[0]);
        return if seg.length() > 1e-8 {
            seg.normalize()
        } else {
            Vec3::X
        };
    }
    if i >= last {
        let seg = pts[last].sub(pts[last - 1]);
        return if seg.length() > 1e-8 {
            seg.normalize()
        } else {
            Vec3::X
        };
    }
    let mut tin = pts[i].sub(pts[i - 1]);
    let mut tout = pts[i + 1].sub(pts[i]);
    if tin.length() > 1e-8 {
        tin = tin.normalize();
    }
    if tout.length() > 1e-8 {
        tout = tout.normalize();
    }
    let sum = tin.add(tout);
    if sum.length() > 1e-8 {
        sum.normalize()
    } else if tout.length() > 1e-8 {
        tout
    } else {
        Vec3::X
    }
}

/// cos(35°). Bisector farther than this off the chord → sharp miter.
/// Keep in sync with viewer `FRAME_TANGENT_SHARP_DOT`.
const FRAME_TANGENT_SHARP_DOT: f32 = 0.81915204428;

/// Section-frame tangent: lerp endpoint bisectors on a gentle chord so the
/// ring (positions and normals) turns inside the chord. A chord-locked ring
/// with a separately rotated normal makes dN/ds pulse and the specular band.
/// Sharp miters keep the chord tangent so a long straight leg does not
/// pre-rotate into the corner; an exact interior vertex still uses the bisector.
fn polyline_frame_tangent_at(pts: &[Vec3], cum: &[f32], s: f32) -> Vec3 {
    let total = *cum.last().unwrap_or(&0.0);
    if pts.len() < 2 || total < 1e-12 {
        return Vec3::X;
    }
    let target = s.clamp(0.0, total);
    for i in 0..pts.len().saturating_sub(1) {
        let a = cum[i];
        let b = cum[i + 1];
        if target <= b + 1e-9 || i + 2 == pts.len() {
            let ta = polyline_vertex_tangent(pts, i);
            let tb = polyline_vertex_tangent(pts, i + 1);
            let seg = pts[i + 1].sub(pts[i]);
            let chord = if seg.length() > 1e-8 {
                seg.normalize()
            } else {
                Vec3::X
            };
            let gentle = chord.dot(ta) >= FRAME_TANGENT_SHARP_DOT
                && chord.dot(tb) >= FRAME_TANGENT_SHARP_DOT;
            if !gentle {
                if i > 0 && (target - a).abs() < 1e-7 {
                    return ta;
                }
                return chord;
            }
            let span = b - a;
            let t = if span > 1e-12 {
                ((target - a) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mixed = ta.lerp(tb, t);
            return if mixed.length() > 1e-8 {
                mixed.normalize()
            } else {
                tb
            };
        }
    }
    polyline_vertex_tangent(pts, pts.len() - 1)
}

struct GuideShade {
    x: Vec3,
    y: Vec3,
    t: Vec3,
    c: Vec3,
    uv: Vec<(f32, f32)>,
}

fn guide_shade_frame(x: Vec3, y: Vec3, t: Vec3, c: Vec3, uv: Vec<(f32, f32)>) -> GuideShade {
    let tt = {
        let n = t.normalize();
        if n.length() < 1e-8 { Vec3::X } else { n }
    };
    GuideShade {
        x,
        y,
        t: tt,
        c,
        uv,
    }
}

fn guide_edge_normal(shade: &[GuideShade], s: usize, e: usize, vi: usize) -> Vec3 {
    let count = shade[s].uv.len();
    if count == 0 {
        return Vec3::X;
    }
    let j = (e + 1) % count;
    let fr = &shade[s];
    let (u0, v0) = fr.uv[e];
    let (u1, v1) = fr.uv[j];
    let edge = fr.x.scale(u1 - u0).add(fr.y.scale(v1 - v0));
    let s0 = s.saturating_sub(1);
    let s1 = (s + 1).min(shade.len() - 1);
    let (pu0, pv0) = shade[s0].uv[vi.min(shade[s0].uv.len() - 1)];
    let (pu1, pv1) = shade[s1].uv[vi.min(shade[s1].uv.len() - 1)];
    let chord = shade[s1].c.sub(shade[s0].c).length().max(1e-8);
    let loft = fr
        .t
        .scale(chord)
        .add(fr.x.scale(pu1 - pu0))
        .add(fr.y.scale(pv1 - pv0));
    let n = edge.cross(loft);
    if n.length() < 1e-8 {
        let n2 = edge.cross(fr.t);
        if n2.length() < 1e-8 {
            Vec3::X
        } else {
            n2.normalize()
        }
    } else {
        n.normalize()
    }
}

/// Profile vertex normal in the path frame that also placed the ring.
/// Adjacent edges are averaged (preview rings have no crease groups).
fn guide_vertex_normal(shade: &[GuideShade], s: usize, vi: usize) -> Vec3 {
    let count = shade[s].uv.len().max(1);
    let e_prev = (vi + count - 1) % count;
    let n = guide_edge_normal(shade, s, e_prev, vi)
        .add(guide_edge_normal(shade, s, vi % count, vi));
    if n.length() < 1e-8 {
        guide_edge_normal(shade, s, vi % count, vi)
    } else {
        n.normalize()
    }
}

fn rotate_align_vec(v: Vec3, from: Vec3, to: Vec3) -> Vec3 {
    let f = from.normalize();
    let t = to.normalize();
    let dot = f.dot(t).clamp(-1.0, 1.0);
    if dot > 1.0 - 1e-8 {
        return v;
    }
    if dot < -1.0 + 1e-8 {
        let mut axis = Vec3::Y.cross(f);
        if axis.length() < 1e-8 {
            axis = Vec3::X.cross(f);
        }
        return rotate_around_axis(v, axis.normalize(), PI);
    }
    let axis = f.cross(t).normalize();
    rotate_around_axis(v, axis, dot.acos())
}

fn loft_fallback_normal(t: Vec3) -> Vec3 {
    let mut n = Vec3::Z.cross(t);
    if n.length() < 1e-8 {
        n = Vec3::Y.cross(t);
    }
    if n.length() > 1e-8 {
        n.normalize()
    } else {
        Vec3::Y
    }
}

fn transport_guide_axes(
    pts: &[Vec3],
    cum: &[f32],
    s: f32,
    prev_t: Option<Vec3>,
    prev_n: Option<Vec3>,
    prev_b: Option<Vec3>,
    seed_n: Option<Vec3>,
) -> (Vec3, Vec3, Vec3) {
    let t = polyline_frame_tangent_at(pts, cum, s);
    let mut n = if let (Some(pn), Some(pt)) = (prev_n, prev_t) {
        rotate_align_vec(pn, pt, t)
    } else if let Some(seed) = seed_n.and_then(|r| project_perp(r, t)) {
        seed
    } else {
        loft_fallback_normal(t)
    };
    let mut b = t.cross(n);
    if b.length() < 1e-8 {
        n = loft_fallback_normal(t);
        b = t.cross(n);
    }
    let mut b = b.normalize();
    n = b.cross(t).normalize();
    if let Some(pb) = prev_b {
        if b.dot(pb) < 0.0 {
            b = b.scale(-1.0);
            n = n.scale(-1.0);
        }
    }
    (t, n, b)
}

/// Flat end cap on `ring`. Normal is the outward axis (path tangent or section
/// normal), not averaged with the side. Winding follows that axis.
fn push_loft_cap(mesh: &mut TriangleMesh, ring: &[Vec3], outward: Vec3) {
    if ring.len() < 3 {
        return;
    }
    let c = ring_centroid(ring);
    let n = {
        let nn = outward.normalize();
        if nn.length() < 1e-8 {
            Vec3::Z
        } else {
            nn
        }
    };
    let mut geo = Vec3::ZERO;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        geo = geo.add(ring[i].sub(c).cross(ring[j].sub(c)));
    }
    let flip = geo.dot(n) < 0.0;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        let (a, b) = if flip {
            (ring[j], ring[i])
        } else {
            (ring[i], ring[j])
        };
        if a.sub(c).cross(b.sub(c)).length() < 1e-8 {
            continue;
        }
        mesh.push_tri(c, a, b, n);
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
    let circle_boost = match quality {
        PreviewQuality::Fast => PreviewQuality::Fast,
        PreviewQuality::Near => PreviewQuality::Near,
    };
    let mut per_section: Vec<Vec<SectionProfile3D>> = Vec::new();
    let mut section_origins: Vec<Vec3> = Vec::new();
    for s in sections {
        let Value::Map(sec) = s else { return None };
        let profiles = section_profiles_3d_posed(sec, circle_boost, true, ParentPose::default());
        if profiles.is_empty() {
            return None;
        }
        per_section.push(profiles);
        section_origins.push(section_origin_from_map(sec));
    }
    let shape_count = per_section.iter().map(|p| p.len()).max().unwrap_or(0);
    if shape_count == 0 {
        return None;
    }
    let mut merged = TriangleMesh::empty(color);
    for shape_idx in 0..shape_count {
        let rings_raw: Vec<Vec<Vec3>> = per_section
            .iter()
            .map(|ps| ps[shape_idx.min(ps.len() - 1)].outer.clone())
            .collect();
        if let Some(part) = loft_skin_mesh(params, color, quality, &rings_raw, &section_origins, false) {
            merged.append(&part);
        }
        let hole_count = per_section
            .iter()
            .map(|ps| ps[shape_idx.min(ps.len() - 1)].holes.len())
            .max()
            .unwrap_or(0);
        for hi in 0..hole_count {
            let hole_rings: Vec<Vec<Vec3>> = per_section
                .iter()
                .filter_map(|ps| {
                    let prof = &ps[shape_idx.min(ps.len() - 1)];
                    if prof.holes.is_empty() {
                        None
                    } else {
                        Some(prof.holes[hi.min(prof.holes.len() - 1)].clone())
                    }
                })
                .collect();
            if hole_rings.len() < 2 {
                continue;
            }
            if let Some(part) =
                loft_skin_mesh(params, color, quality, &hole_rings, &section_origins, false)
            {
                merged.append(&part);
            }
        }
        if solid {
            let first = &per_section[0][shape_idx.min(per_section[0].len() - 1)];
            let last_ps = per_section.last().unwrap();
            let last = &last_ps[shape_idx.min(last_ps.len() - 1)];
            let n0 = section_basis(&first.outer).normal.scale(-1.0);
            let n1 = section_basis(&last.outer).normal;
            push_triangulated_cap(&mut merged, &first.outer, n0, &first.holes);
            push_triangulated_cap(&mut merged, &last.outer, n1, &last.holes);
        }
    }
    if merged.indices.is_empty() {
        None
    } else {
        Some(merged)
    }
}

fn loft_skin_mesh(
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
    rings_raw: &[Vec<Vec3>],
    section_origins: &[Vec3],
    end_caps: bool,
) -> Option<TriangleMesh> {
    if rings_raw.len() < 2 {
        return None;
    }
    let solid = end_caps && as_bool(params.get("solid"), true);
    let blend = match params.get("blend") {
        Some(Value::String(s)) => s.to_ascii_lowercase(),
        _ => "linear".into(),
    };

    let guide_pts = match params.get("path") {
        Some(Value::Map(m)) => {
            let pts = path_points_3d_quality(m, quality);
            if pts.len() < 2 {
                Vec::new()
            } else {
                // Fillet polyline guides only; leave line+arc segment paths alone.
                let is_polyline = m.get("points").is_some()
                    && !matches!(m.get("segments"), Some(Value::List(s)) if !s.is_empty());
                if is_polyline {
                    let deg = match quality {
                        PreviewQuality::Fast => 12.0,
                        PreviewQuality::Near => 6.0,
                    };
                    let mut min_edge = f32::MAX;
                    for i in 0..pts.len().saturating_sub(1) {
                        min_edge = min_edge.min(pts[i].sub(pts[i + 1]).length());
                    }
                    let fillet = if min_edge.is_finite() {
                        Some(min_edge * 0.4)
                    } else {
                        None
                    };
                    apply_path_corners_round(&pts, fillet, deg)
                } else {
                    pts
                }
            }
        }
        _ => Vec::new(),
    };
    let guide_cum = if guide_pts.len() >= 2 {
        Some(polyline_arc_table(&guide_pts))
    } else {
        None
    };
    let use_guide = guide_cum
        .as_ref()
        .map(|c| *c.last().unwrap_or(&0.0) > 1e-9)
        .unwrap_or(false);

    // Path loft: denser along guide (viewer: max(48, ceil(len/6))).
    let loft_div_base = match quality {
        PreviewQuality::Fast => 24,
        PreviewQuality::Near => 48,
    };
    let per_edge_budget = match quality {
        PreviewQuality::Fast => 48u32,
        PreviewQuality::Near => 96u32,
    };

    // Per-ring plane for CCW / rotation — shared first-UV collapses tilted ends.
    let oriented: Vec<Vec<Vec3>> = rings_raw
        .iter()
        .map(|r| {
            let own = section_basis(r);
            ensure_ccw(r, own.u, own.v)
        })
        .collect();

    let mut driver_idx = 0usize;
    for i in 1..oriented.len() {
        if oriented[i].len() < oriented[driver_idx].len() {
            driver_idx = i;
        }
    }
    let driver = &oriented[driver_idx];
    let driver_basis = section_basis(driver);
    let n_edges = driver.len().max(1);
    // Already-sampled rings (glyph outlines, dense circles) keep their chords.
    let per_edge = if n_edges >= per_edge_budget as usize {
        1
    } else {
        (per_edge_budget / n_edges as u32).max(8)
    };
    let driver_dense = densify_ring(driver, per_edge);
    let count = driver_dense.len();
    let driver_center = ring_centroid(driver);

    let mut angles: Vec<f32> = driver_dense
        .iter()
        .map(|p| polar_angle(*p, driver_center, driver_basis.u, driver_basis.v))
        .collect();
    for i in 1..angles.len() {
        while angles[i] - angles[i - 1] > PI {
            angles[i] -= TAU;
        }
        while angles[i] - angles[i - 1] < -PI {
            angles[i] += TAU;
        }
    }

    let mut rings: Vec<Vec<Vec3>> = oriented
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            if idx == driver_idx {
                driver_dense.clone()
            } else if r.len() == driver.len() {
                densify_ring_matched_to_driver(driver, r, per_edge)
            } else {
                let c = ring_centroid(r);
                let tb = section_basis(r);
                angles
                    .iter()
                    .map(|&theta| hit_ring_at_angle(r, c, tb.u, tb.v, theta))
                    .collect()
            }
        })
        .collect();

    let s_count = rings.len();
    let centers: Vec<Vec3> = if use_guide {
        section_origins
            .iter()
            .enumerate()
            .map(|(i, o)| {
                if o.length() > 1e-10 {
                    *o
                } else {
                    ring_centroid(&rings[i])
                }
            })
            .collect()
    } else {
        rings.iter().map(|r| ring_centroid(r)).collect()
    };
    // No path: section UV + pose slerp.
    // With path: UV in Follow Path frames + Kabsch end align (no residual
    // frame roll — that spun generators into a visible twist).
    let bases: Vec<Basis> = rings.iter().map(|r| section_basis(r)).collect();
    let mut section_frames: Vec<(Vec3, Vec3)> = Vec::new();
    if use_guide {
        let cum = guide_cum.as_ref().unwrap();
        let mut prev_t = None;
        let mut prev_n = None;
        let mut prev_b = None;
        for i in 0..s_count {
            let si = project_onto_polyline(&guide_pts, cum, centers[i]);
            let (t, n, b) = transport_guide_axes(
                &guide_pts,
                cum,
                si,
                prev_t,
                prev_n,
                prev_b,
                if i == 0 { Some(bases[0].u) } else { None },
            );
            section_frames.push((n, b));
            prev_t = Some(t);
            prev_n = Some(n);
            prev_b = Some(b);
        }
    }
    let mut uvs: Vec<Vec<(f32, f32)>> = rings
        .iter()
        .enumerate()
        .map(|(ri, r)| {
            let c = centers[ri];
            if let Some((n, b)) = section_frames.get(ri) {
                r.iter()
                    .map(|p| {
                        let d = p.sub(c);
                        (d.dot(*n), d.dot(*b))
                    })
                    .collect()
            } else {
                let b = &bases[ri];
                r.iter()
                    .map(|p| {
                        let d = p.sub(c);
                        (d.dot(b.u), d.dot(b.v))
                    })
                    .collect()
            }
        })
        .collect();
    // Cyclic-shift (+ optional reverse) end onto start — no UV rotation shear.
    if use_guide {
        for s in 0..s_count.saturating_sub(1) {
            let mut best_off = 0usize;
            let mut best_rev = false;
            let mut best_score = f32::NEG_INFINITY;
            for rev in [false, true] {
                for off in 0..count {
                    let mut score = 0.0f32;
                    for i in 0..count {
                        let j = if rev {
                            (count - 1 - ((i + off) % count) + count) % count
                        } else {
                            (i + off) % count
                        };
                        let (u0, v0) = uvs[s][i];
                        let (u1, v1) = uvs[s + 1][j];
                        score += u0 * u1 + v0 * v1;
                    }
                    if score > best_score {
                        best_score = score;
                        best_off = off;
                        best_rev = rev;
                    }
                }
            }
            if best_off == 0 && !best_rev {
                continue;
            }
            let reorder_uv = |src: &[(f32, f32)]| -> Vec<(f32, f32)> {
                let mut out = vec![(0.0, 0.0); count];
                for i in 0..count {
                    let j = if best_rev {
                        (count - 1 - ((i + best_off) % count) + count) % count
                    } else {
                        (i + best_off) % count
                    };
                    out[i] = src[j];
                }
                out
            };
            let reorder_ring = |src: &[Vec3]| -> Vec<Vec3> {
                let mut out = vec![Vec3::ZERO; count];
                for i in 0..count {
                    let j = if best_rev {
                        (count - 1 - ((i + best_off) % count) + count) % count
                    } else {
                        (i + best_off) % count
                    };
                    out[i] = src[j];
                }
                out
            };
            uvs[s + 1] = reorder_uv(&uvs[s + 1]);
            rings[s + 1] = reorder_ring(&rings[s + 1]);
        }
    }
    let quats: Vec<Quat> = bases
        .iter()
        .map(|b| Quat::from_basis(b.u, b.v, b.normal))
        .collect();

    let guide_len = guide_cum
        .as_ref()
        .and_then(|c| c.last().copied())
        .unwrap_or(0.0);
    let loft_div = if use_guide {
        loft_div_base.max((guide_len / 6.0).ceil() as u32 as usize)
    } else {
        loft_div_base
    };

    let mut skin: Vec<Vec<Vec3>> = Vec::new();
    let mut guide_shade: Vec<Option<GuideShade>> = Vec::new();
    for s in 0..s_count - 1 {
        let q0 = quats[s];
        let mut q1 = quats[s + 1];
        if q0.dot(q1) < 0.0 {
            q1 = q1.negate();
        }
        let (s0, s1) = if use_guide {
            let cum = guide_cum.as_ref().unwrap();
            (
                project_onto_polyline(&guide_pts, cum, centers[s]),
                project_onto_polyline(&guide_pts, cum, centers[s + 1]),
            )
        } else {
            (0.0, 0.0)
        };
        let mut prev_t = if use_guide {
            Some(polyline_frame_tangent_at(
                &guide_pts,
                guide_cum.as_ref().unwrap(),
                s0,
            ))
        } else {
            None
        };
        let mut prev_n = section_frames.get(s).map(|(n, _)| *n);
        let mut prev_b = section_frames.get(s).map(|(_, b)| *b);
        // Last span includes t=1 so the closing ring is the path frame, same
        // as every interior ring. A raw section sits on a different plane and
        // the last strip tears.
        let steps = if s + 2 == s_count {
            loft_div + 1
        } else {
            loft_div
        };
        for ti in 0..steps {
            let t = ti as f32 / loft_div as f32;
            let shape_w = loft_blend(t, &blend);
            let c = if use_guide {
                guide_center_at(
                    &guide_pts,
                    guide_cum.as_ref().unwrap(),
                    centers[s],
                    centers[s + 1],
                    t,
                )
                .unwrap_or_else(|| centers[s].lerp(centers[s + 1], t))
            } else {
                centers[s].lerp(centers[s + 1], t)
            };
            let (x_axis, y_axis, pending) = if use_guide && s1 > s0 + 1e-9 {
                let s_arc = s0 + (s1 - s0) * t;
                let cum = guide_cum.as_ref().unwrap();
                let (tau, n, b) = transport_guide_axes(
                    &guide_pts,
                    cum,
                    s_arc,
                    prev_t,
                    prev_n,
                    prev_b,
                    None,
                );
                prev_t = Some(tau);
                prev_n = Some(n);
                prev_b = Some(b);
                (n, b, Some((n, b, tau)))
            } else {
                let (x, y) = q0.slerp(q1, t).xy_axes();
                (x, y, None)
            };
            let mut row = Vec::with_capacity(count);
            let mut row_uv = Vec::with_capacity(count);
            for i in 0..count {
                let (u0, v0) = uvs[s][i];
                let (u1, v1) = uvs[s + 1][i];
                let u = u0 + (u1 - u0) * shape_w;
                let v = v0 + (v1 - v0) * shape_w;
                row_uv.push((u, v));
                row.push(c.add(x_axis.scale(u)).add(y_axis.scale(v)));
            }
            if let Some((x, y, tau)) = pending {
                guide_shade.push(Some(guide_shade_frame(x, y, tau, c, row_uv)));
            } else {
                guide_shade.push(None);
            }
            skin.push(row);
        }
    }

    let rows = skin.len();
    let cap_n0 = guide_shade
        .first()
        .and_then(|s| s.as_ref().map(|g| g.t.scale(-1.0)));
    let cap_n1 = guide_shade
        .last()
        .and_then(|s| s.as_ref().map(|g| g.t));
    let mut mesh = TriangleMesh::empty(color);
    let mut positions = Vec::with_capacity(rows * count);
    for row in &skin {
        positions.extend_from_slice(row);
    }
    let shade_rows: Option<Vec<GuideShade>> =
        if guide_shade.len() == rows && guide_shade.iter().all(|s| s.is_some()) {
            Some(guide_shade.into_iter().map(|s| s.unwrap()).collect())
        } else {
            None
        };
    let normals: Vec<Vec3> = if let Some(shade) = shade_rows.as_ref() {
        let mut normals = Vec::with_capacity(positions.len());
        for s in 0..rows {
            for i in 0..count {
                normals.push(guide_vertex_normal(shade, s, i));
            }
        }
        normals
    } else {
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
        normals
    };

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
        if let (Some(first), Some(last)) = (skin.first(), skin.last()) {
            let n0 = cap_n0.unwrap_or_else(|| section_basis(first).normal.scale(-1.0));
            let n1 = cap_n1.unwrap_or_else(|| section_basis(last).normal);
            push_loft_cap(&mut mesh, first, n0);
            push_loft_cap(&mut mesh, last, n1);
        }
    }

    Some(mesh)
}

#[derive(Clone, Copy)]
struct Basis {
    u: Vec3,
    v: Vec3,
    normal: Vec3,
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
    Basis { u, v, normal }
}

#[derive(Clone, Copy)]
struct Quat {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

impl Quat {
    fn from_basis(x: Vec3, y: Vec3, z: Vec3) -> Self {
        // Rotation matrix columns = basis; convert to quaternion.
        let m00 = x.x;
        let m10 = x.y;
        let m20 = x.z;
        let m01 = y.x;
        let m11 = y.y;
        let m21 = y.z;
        let m02 = z.x;
        let m12 = z.y;
        let m22 = z.z;
        let trace = m00 + m11 + m22;
        if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Self {
                w: 0.25 * s,
                x: (m21 - m12) / s,
                y: (m02 - m20) / s,
                z: (m10 - m01) / s,
            }
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            Self {
                w: (m21 - m12) / s,
                x: 0.25 * s,
                y: (m01 + m10) / s,
                z: (m02 + m20) / s,
            }
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            Self {
                w: (m02 - m20) / s,
                x: (m01 + m10) / s,
                y: 0.25 * s,
                z: (m12 + m21) / s,
            }
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            Self {
                w: (m10 - m01) / s,
                x: (m02 + m20) / s,
                y: (m12 + m21) / s,
                z: 0.25 * s,
            }
        }
    }

    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    fn negate(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: -self.w,
        }
    }

    fn slerp(self, mut o: Self, t: f32) -> Self {
        let mut cos_half = self.dot(o);
        if cos_half < 0.0 {
            o = o.negate();
            cos_half = -cos_half;
        }
        if cos_half >= 0.9995 {
            return Self {
                x: self.x + (o.x - self.x) * t,
                y: self.y + (o.y - self.y) * t,
                z: self.z + (o.z - self.z) * t,
                w: self.w + (o.w - self.w) * t,
            }
            .normalized();
        }
        let half = cos_half.clamp(-1.0, 1.0).acos();
        let sin_half = half.sin();
        let a = ((1.0 - t) * half).sin() / sin_half;
        let b = (t * half).sin() / sin_half;
        Self {
            x: self.x * a + o.x * b,
            y: self.y * a + o.y * b,
            z: self.z * a + o.z * b,
            w: self.w * a + o.w * b,
        }
    }

    fn normalized(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if len < 1e-12 {
            return Self {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            };
        }
        Self {
            x: self.x / len,
            y: self.y / len,
            z: self.z / len,
            w: self.w / len,
        }
    }

    fn xy_axes(self) -> (Vec3, Vec3) {
        let q = self.normalized();
        let x = Vec3::new(
            1.0 - 2.0 * (q.y * q.y + q.z * q.z),
            2.0 * (q.x * q.y + q.w * q.z),
            2.0 * (q.x * q.z - q.w * q.y),
        );
        let y = Vec3::new(
            2.0 * (q.x * q.y - q.w * q.z),
            1.0 - 2.0 * (q.x * q.x + q.z * q.z),
            2.0 * (q.y * q.z + q.w * q.x),
        );
        (x, y)
    }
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

/// Align `target` to `driver` by each ring's own polar angles, then densify
/// edge-by-edge (viewer `densifyRingMatchedToDriver`).
fn densify_ring_matched_to_driver(driver: &[Vec3], target: &[Vec3], per_edge: u32) -> Vec<Vec3> {
    let n = driver.len();
    if target.len() != n || n == 0 {
        return densify_ring(target, per_edge);
    }
    let bd = section_basis(driver);
    let bt = section_basis(target);
    let cd = ring_centroid(driver);
    let ct = ring_centroid(target);
    let ang_d: Vec<f32> = driver
        .iter()
        .map(|p| polar_angle(*p, cd, bd.u, bd.v))
        .collect();
    let ang_t: Vec<f32> = target
        .iter()
        .map(|p| polar_angle(*p, ct, bt.u, bt.v))
        .collect();
    let mut best_rot = 0usize;
    let mut best_score = f32::INFINITY;
    for rot in 0..n {
        let mut score = 0.0f32;
        for i in 0..n {
            let mut d = ang_d[i] - ang_t[(i + rot) % n];
            while d > PI {
                d -= TAU;
            }
            while d < -PI {
                d += TAU;
            }
            score += d * d;
        }
        if score < best_score {
            best_score = score;
            best_rot = rot;
        }
    }
    let div = per_edge.max(1);
    let mut out = Vec::new();
    for i in 0..n {
        let b0 = target[(i + best_rot) % n];
        let b1 = target[(i + best_rot + 1) % n];
        for k in 0..div {
            out.push(b0.lerp(b1, k as f32 / div as f32));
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
    let path_pts = path_points_3d_quality(path, quality);
    if path_pts.len() < 2 {
        return None;
    }
    let solid = as_bool(params.get("solid"), true);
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
    // Section in local 2D; sweep every closed island (multi-circle / multi-glyph).
    let profiles2d = parse_section_profiles_2d(section, quality);
    if profiles2d.is_empty() {
        return None;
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
    // Same clearance rule as viewer: path fillet only if R > profile reach.
    let mut profile_ext = 0.0f32;
    for prof2d in &profiles2d {
        for &(u, v) in &prof2d.outer.points {
            profile_ext = profile_ext.max((u * u + v * v).sqrt());
        }
        for hole in &prof2d.holes {
            for &(u, v) in &hole.points {
                profile_ext = profile_ext.max((u * u + v * v).sqrt());
            }
        }
    }
    let mut min_edge = f32::MAX;
    for i in 0..path_pts.len().saturating_sub(1) {
        min_edge = min_edge.min(path_pts[i].sub(path_pts[i + 1]).length());
    }
    let planned_r = corner_radius.unwrap_or_else(|| (min_edge * 0.25).max(1e-6));
    let capped_r = planned_r.min(min_edge * 0.49);
    let path_dense = if capped_r > profile_ext + 1e-4 {
        apply_path_corners_round(&path_pts, corner_radius, deg_per_seg)
    } else {
        // Profile would cross the bend center → self-intersecting fan / z-fight.
        path_pts.clone()
    };
    let t0 = {
        let d = path_dense[1].sub(path_dense[0]);
        if d.length() < 1e-8 {
            Vec3::X
        } else {
            d.normalize()
        }
    };
    let attitude = resolve_section_attitude(section, t0);
    if attitude.align < SWEEP_COPLANAR_DOT {
        // Coplanar section/path — do not build (normative).
        return None;
    }
    let initial_n = if ref_dir.is_some() {
        None
    } else {
        attitude.initial_n
    };
    if ref_dir.is_none() && initial_n.is_none() {
        return None;
    }
    let frames = build_sweep_frames(&path_dense, ref_dir, initial_n);
    if frames.len() != path_dense.len() {
        return None;
    }

    let mut mesh = TriangleMesh::empty(color);
    let mut any = false;
    for prof2d in profiles2d {
        if let Some(part) =
            mesh_sweep_profile(&path_dense, &frames, prof2d, color, solid)
        {
            mesh.append(&part);
            any = true;
        }
    }
    if any {
        Some(mesh)
    } else {
        None
    }
}

fn mesh_sweep_profile(
    path_dense: &[Vec3],
    frames: &[(Vec3, Vec3, Vec3)],
    prof2d: crate::mesh::section::Profile2D,
    color: [f32; 4],
    solid: bool,
) -> Option<TriangleMesh> {
    let hole_profiles: Vec<Vec<(f32, f32)>> = prof2d
        .holes
        .iter()
        .filter(|h| h.points.len() >= 3)
        .map(|h| {
            let mut p = h.points.clone();
            if (p[0].0 - p.last().unwrap().0).abs() < 1e-5
                && (p[0].1 - p.last().unwrap().1).abs() < 1e-5
            {
                p.pop();
            }
            p
        })
        .collect();
    let mut profile = prof2d.outer.points;
    if profile.len() < 3 {
        return None;
    }
    if profile.first().unwrap().0 == profile.last().unwrap().0
        && profile.first().unwrap().1 == profile.last().unwrap().1
        || prof2d.outer.closed
    {
        if (profile[0].0 - profile.last().unwrap().0).abs() < 1e-5
            && (profile[0].1 - profile.last().unwrap().1).abs() < 1e-5
        {
            profile.pop();
        }
    }
    let mut area2 = 0.0f32;
    for i in 0..profile.len() {
        let (x0, y0) = profile[i];
        let (x1, y1) = profile[(i + 1) % profile.len()];
        area2 += x0 * y1 - x1 * y0;
    }
    if area2 < 0.0 {
        profile.reverse();
    }
    let mut mesh = skin_sweep_profile(path_dense, frames, &profile, color);
    for hole_prof in &hole_profiles {
        let part = skin_sweep_profile(path_dense, frames, hole_prof, color);
        mesh.append(&part);
    }
    if solid {
        let (t0, n0, b0) = frames[0];
        let (tn, nn, bn) = *frames.last().unwrap();
        let p0 = path_dense[0];
        let pn = *path_dense.last().unwrap();
        let n_start = t0.scale(-1.0);
        let n_end = tn;
        let map_ring = |prof: &[(f32, f32)], origin: Vec3, n: Vec3, b: Vec3| -> Vec<Vec3> {
            prof.iter()
                .map(|&(u, v)| origin.add(n.scale(u)).add(b.scale(v)))
                .collect()
        };
        let start_outer = map_ring(&profile, p0, n0, b0);
        let end_outer = map_ring(&profile, pn, nn, bn);
        let start_holes: Vec<Vec<Vec3>> = hole_profiles
            .iter()
            .map(|hp| map_ring(hp, p0, n0, b0))
            .collect();
        let end_holes: Vec<Vec<Vec3>> = hole_profiles
            .iter()
            .map(|hp| map_ring(hp, pn, nn, bn))
            .collect();
        push_triangulated_cap(&mut mesh, &start_outer, n_start, &start_holes);
        push_triangulated_cap(&mut mesh, &end_outer, n_end, &end_holes);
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
    let path_pts = path_points_3d_quality(path, quality);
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
    let frames = build_sweep_frames(&path_dense, None, None);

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

/// Degenerate-frame fallback only (n∥t mid-path). First frame uses section/refDir.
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

const SWEEP_COPLANAR_DOT: f32 = 1e-3;

struct SectionAttitude {
    align: f32,
    initial_n: Option<Vec3>,
}

fn resolve_section_attitude(section: &IndexMap<String, Value>, t: Vec3) -> SectionAttitude {
    let xf = mat4_from_section_transform(section).unwrap_or_else(Mat4::identity);
    let x_axis = Vec3::new(xf.m[0], xf.m[1], xf.m[2]);
    let y_axis = Vec3::new(xf.m[3], xf.m[4], xf.m[5]);
    let mut z_axis = Vec3::new(xf.m[6], xf.m[7], xf.m[8]);
    if z_axis.length() < 1e-8 {
        return SectionAttitude {
            align: 0.0,
            initial_n: None,
        };
    }
    z_axis = z_axis.normalize();
    let align = z_axis.dot(t).abs();
    if align < SWEEP_COPLANAR_DOT {
        return SectionAttitude {
            align,
            initial_n: None,
        };
    }
    let initial_n = project_perp(x_axis, t).or_else(|| project_perp(y_axis, t));
    SectionAttitude { align, initial_n }
}

/// Viewer-like section frames: `(t, n, b)` with `p = origin + n*u + b*v`.
/// Default parallel transport; optional `ref_dir` → FixedReference (+X).
/// `initial_n` seeds the first frame when `ref_dir` is absent (section pose).
fn build_sweep_frames(
    pts: &[Vec3],
    ref_dir: Option<Vec3>,
    initial_n: Option<Vec3>,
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
        let mut n_axis = if let Some(r) = ref_dir.and_then(|r| project_perp(r, t)) {
            r
        } else if let Some(pn) = prev_n {
            let n = pn.sub(t.scale(pn.dot(t)));
            if n.length() < 1e-8 {
                initial_normal(t)
            } else {
                n.normalize()
            }
        } else if let Some(seed) = initial_n.and_then(|r| project_perp(r, t)) {
            seed
        } else {
            initial_normal(t)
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

