//! Curve primitives → screen-space line strips (viewer `THREE.Line`).

use indexmap::IndexMap;
use std::f32::consts::{PI, TAU};
use svg3dx_core::{PrimitiveKind, Value};

use crate::math::Vec3;
use crate::mesh::types::LineStrip;
use crate::options::PreviewQuality;

pub fn mesh_curve(
    kind: PrimitiveKind,
    params: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
) -> Option<LineStrip> {
    let pts = match kind {
        PrimitiveKind::Line => sample_line(params),
        PrimitiveKind::Arc => sample_arc(params, quality),
        PrimitiveKind::Path => sample_path(params, quality),
        _ => None,
    }?;
    if pts.len() < 2 {
        return None;
    }
    let pts = densify_curve(&pts, quality);
    let width_px = match quality {
        PreviewQuality::Fast => 1.75,
        PreviewQuality::Near => 2.0,
    };
    Some(LineStrip {
        points: pts,
        color,
        width_px,
    })
}

fn densify_curve(pts: &[Vec3], quality: PreviewQuality) -> Vec<Vec3> {
    let per_seg = match quality {
        PreviewQuality::Fast => 4,
        PreviewQuality::Near => 8,
    };
    if pts.len() < 2 || per_seg <= 1 {
        return pts.to_vec();
    }
    if pts.len() >= 24 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    for w in pts.windows(2) {
        out.push(w[0]);
        for k in 1..per_seg {
            let t = k as f32 / per_seg as f32;
            out.push(w[0].lerp(w[1], t));
        }
    }
    out.push(*pts.last().unwrap());
    out
}

fn sample_line(params: &IndexMap<String, Value>) -> Option<Vec<Vec3>> {
    let from = vec3_param(params, "from")?;
    let to = vec3_param(params, "to")?;
    if from.sub(to).length() < 1e-8 {
        return None;
    }
    Some(vec![from, to])
}

/// Sample an `s3dx:arc` to a polyline (viewer `sampleArc` parity for ends/angles).
pub fn sample_arc(params: &IndexMap<String, Value>, quality: PreviewQuality) -> Option<Vec<Vec3>> {
    let center = vec3_param(params, "center").unwrap_or(Vec3::ZERO);
    let from = vec3_param(params, "from");
    let to = vec3_param(params, "to");
    let has_legacy_plane = params.contains_key("normal") || params.contains_key("xDir");

    // ends form: plane from (center→from)×(center→to); ignore default +Z.
    if let (Some(from), Some(to)) = (from, to) {
        if !has_legacy_plane {
            let v0 = from.sub(center);
            let v1 = to.sub(center);
            let r0 = v0.length();
            let r1 = v1.length();
            if r0 < 1e-8 || r1 < 1e-8 {
                return None;
            }
            let radius = (r0 + r1) * 0.5;
            let tol = radius.max(1.0) * 1e-4;
            if (r0 - r1).abs() > tol {
                return None;
            }
            let mut normal = v0.cross(v1);
            if normal.length() < 1e-8 {
                return None;
            }
            normal = normal.normalize();
            let (x, y) = arc_frame(normal, Some(v0));
            let start = angle_on_arc(from, center, x, y);
            let end = angle_on_arc(to, center, x, y);
            let mut sweep = end - start;
            if sweep > PI {
                sweep -= TAU;
            }
            if sweep < -PI {
                sweep += TAU;
            }
            let major = matches!(
                params.get("major").and_then(|v| match v {
                    Value::Bool(b) => Some(*b),
                    Value::String(s) => Some(matches!(
                        s.to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes"
                    )),
                    Value::Number(n) => Some(*n != 0.0),
                    _ => None,
                }),
                Some(true)
            );
            if major && sweep.abs() > 1e-6 {
                sweep -= sweep.signum() * TAU;
            }
            return sample_circle_arc(center, x, y, radius, start, sweep, quality);
        }
    }

    let mut normal = vec3_param(params, "normal").unwrap_or(Vec3::Z);
    if normal.length() < 1e-8 {
        normal = Vec3::Z;
    } else {
        normal = normal.normalize();
    }
    let x_dir = vec3_param(params, "xDir");
    let (x, y) = arc_frame(normal, x_dir);

    let mut radius = num(params, "radius", f64::NAN) as f32;
    let mut start = (num(params, "startAngle", 0.0) as f32).to_radians();
    let mut sweep = (num(params, "angle", f64::NAN) as f32).to_radians();

    if let (Some(from), Some(to)) = (from, to) {
        let r0 = from.sub(center).length();
        let r1 = to.sub(center).length();
        if !radius.is_finite() || radius <= 0.0 {
            radius = (r0 + r1) * 0.5;
        }
        start = angle_on_arc(from, center, x, y);
        let end = angle_on_arc(to, center, x, y);
        sweep = end - start;
        if sweep > PI {
            sweep -= TAU;
        }
        if sweep < -PI {
            sweep += TAU;
        }
        if params.get("angle").and_then(|v| v.as_number()).is_some() {
            sweep = (num(params, "angle", 0.0) as f32).to_radians();
        }
    }

    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    if !sweep.is_finite() || sweep.abs() < 1e-6 {
        return None;
    }
    sample_circle_arc(center, x, y, radius, start, sweep, quality)
}

fn sample_circle_arc(
    center: Vec3,
    x: Vec3,
    y: Vec3,
    radius: f32,
    start: f32,
    sweep: f32,
    quality: PreviewQuality,
) -> Option<Vec<Vec3>> {
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    if !sweep.is_finite() || sweep.abs() < 1e-6 {
        return None;
    }
    let segs_base = match quality {
        PreviewQuality::Fast => 48,
        PreviewQuality::Near => 96,
    };
    let n = ((segs_base as f32) * (sweep.abs() / TAU)).ceil().max(12.0) as usize;
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = start + sweep * (i as f32) / n as f32;
        out.push(
            center
                .add(x.scale(a.cos() * radius))
                .add(y.scale(a.sin() * radius)),
        );
    }
    Some(out)
}

fn sample_path(params: &IndexMap<String, Value>, quality: PreviewQuality) -> Option<Vec<Vec3>> {
    let path_val = params.get("path").or_else(|| params.get("points"));
    let mut pts = Vec::new();
    if let Some(Value::Map(map)) = params.get("path") {
        if let Some(segs) = map.get("segments").and_then(|v| match v {
            Value::List(l) => Some(l),
            _ => None,
        }) {
            for s in segs {
                if let Value::Map(seg) = s {
                    let tag = seg
                        .get("tag")
                        .map(|v| match v {
                            Value::String(s) => s.as_str(),
                            _ => "",
                        })
                        .unwrap_or("");
                    if tag == "line" {
                        if let Some(to) = map_vec3(seg, "to") {
                            if let Some(from) = map_vec3(seg, "from") {
                                push_dedup(&mut pts, from);
                            }
                            push_dedup(&mut pts, to);
                        }
                    } else if tag == "arc" {
                        if let Some(arc_pts) = sample_arc(seg, quality) {
                            for p in arc_pts {
                                push_dedup(&mut pts, p);
                            }
                        }
                    }
                }
            }
        } else if let Some(p) = map.get("points") {
            pts.extend(points_from_value(p));
        }
    } else if let Some(v) = path_val {
        pts.extend(points_from_value(v));
    }
    if pts.len() < 2 {
        if let Some(v) = params.get("points") {
            pts = points_from_value(v);
        }
    }
    if pts.len() < 2 {
        None
    } else {
        Some(pts)
    }
}

fn arc_frame(normal: Vec3, x_dir: Option<Vec3>) -> (Vec3, Vec3) {
    let n = normal.normalize();
    let mut x = x_dir.unwrap_or(Vec3::X);
    x = x.sub(n.scale(x.dot(n)));
    if x.length() < 1e-8 {
        x = if n.z.abs() < 0.9 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        x = x.sub(n.scale(x.dot(n)));
    }
    x = x.normalize();
    let y = n.cross(x).normalize();
    (x, y)
}

fn angle_on_arc(p: Vec3, center: Vec3, x: Vec3, y: Vec3) -> f32 {
    let d = p.sub(center);
    d.dot(y).atan2(d.dot(x))
}

fn num(params: &IndexMap<String, Value>, key: &str, fallback: f64) -> f64 {
    params
        .get(key)
        .and_then(|v| v.as_number())
        .unwrap_or(fallback)
}

fn vec3_param(params: &IndexMap<String, Value>, key: &str) -> Option<Vec3> {
    params.get(key).and_then(value_to_vec3)
}

fn map_vec3(map: &IndexMap<String, Value>, key: &str) -> Option<Vec3> {
    map.get(key).and_then(value_to_vec3)
}

fn value_to_vec3(v: &Value) -> Option<Vec3> {
    match v {
        Value::Vector(a) if a.len() >= 3 => {
            Some(Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32))
        }
        Value::String(s) => {
            let parts: Vec<f32> = s
                .split_whitespace()
                .filter_map(|p| p.parse().ok())
                .collect();
            if parts.len() >= 3 {
                Some(Vec3::new(parts[0], parts[1], parts[2]))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn points_from_value(v: &Value) -> Vec<Vec3> {
    match v {
        Value::Vector(a) => a
            .chunks(3)
            .filter(|c| c.len() == 3)
            .map(|c| Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32))
            .collect(),
        Value::List(list) => list.iter().filter_map(value_to_vec3).collect(),
        Value::String(s) => {
            let nums: Vec<f32> = s
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|p| !p.is_empty())
                .filter_map(|p| p.parse().ok())
                .collect();
            nums.chunks(3)
                .filter(|c| c.len() == 3)
                .map(|c| Vec3::new(c[0], c[1], c[2]))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn push_dedup(pts: &mut Vec<Vec3>, p: Vec3) {
    if pts
        .last()
        .map(|q| q.sub(p).length() > 1e-6)
        .unwrap_or(true)
    {
        pts.push(p);
    }
}
