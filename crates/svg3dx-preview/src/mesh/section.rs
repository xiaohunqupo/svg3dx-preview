//! Section → 2D polylines → 3D rings (viewer-aligned).

use indexmap::IndexMap;
use std::f32::consts::TAU;
use svg3dx_core::Value;

use crate::math::{Mat4, Vec3};
use crate::options::PreviewQuality;

#[derive(Debug, Clone)]
pub struct Polyline2 {
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
}

#[derive(Debug, Clone)]
pub struct SectionFrame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    #[allow(dead_code)]
    pub z: Vec3,
    pub transform: Mat4,
}

impl SectionFrame {
    pub fn map2(&self, u: f32, v: f32) -> Vec3 {
        let local = self
            .origin
            .add(self.x.scale(u))
            .add(self.y.scale(v));
        self.transform.transform_point(local)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ParentPose {
    pub origin: Vec3,
    pub normal: Vec3,
    pub x_dir: Vec3,
}

impl Default for ParentPose {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            normal: Vec3::Z,
            x_dir: Vec3::X,
        }
    }
}

pub fn section_frame(section: &IndexMap<String, Value>) -> SectionFrame {
    section_frame_posed(section, ParentPose::default())
}

pub fn section_frame_posed(section: &IndexMap<String, Value>, parent: ParentPose) -> SectionFrame {
    let origin = vec3_key(section, "origin").unwrap_or(parent.origin);
    let mut normal = vec3_key(section, "normal").unwrap_or(parent.normal);
    if normal.length() < 1e-8 {
        normal = Vec3::Z;
    } else {
        normal = normal.normalize();
    }
    let mut x_dir = vec3_key(section, "xDir").unwrap_or(parent.x_dir);
    x_dir = x_dir.sub(normal.scale(x_dir.dot(normal)));
    if x_dir.length() < 1e-8 {
        x_dir = if normal.z.abs() < 0.9 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        x_dir = x_dir.sub(normal.scale(x_dir.dot(normal)));
    }
    let x = x_dir.normalize();
    let y = normal.cross(x).normalize();
    let transform = mat4_from_section(section).unwrap_or_else(Mat4::identity);
    SectionFrame {
        origin,
        x,
        y,
        z: normal,
        transform,
    }
}

/// Revolve default: XY → XOZ when section has no pose attrs / uses default xf.
pub fn revolve_default_xf() -> Mat4 {
    Mat4 {
        m: [
            1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, //
            0.0, -1.0, 0.0, //
            0.0, 0.0, 0.0,
        ],
    }
}

fn mat4_from_section(section: &IndexMap<String, Value>) -> Option<Mat4> {
    let Value::Map(xf) = section.get("transform")? else {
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

pub fn section_polylines_2d(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
) -> Vec<Polyline2> {
    let segs = match quality {
        PreviewQuality::Fast => 32,
        PreviewQuality::Near => 64,
    };
    let Some(Value::List(shapes)) = section.get("shapes") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in shapes {
        let Value::Map(map) = s else { continue };
        if let Some(poly) = shape_to_polyline2(map, segs) {
            out.push(poly);
        }
    }
    out
}

pub fn section_rings_3d(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
    force_closed: bool,
) -> Vec<Vec<Vec3>> {
    section_rings_3d_posed(section, quality, force_closed, ParentPose::default())
}

pub fn section_rings_3d_posed(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
    force_closed: bool,
    parent: ParentPose,
) -> Vec<Vec<Vec3>> {
    let frame = section_frame_posed(section, parent);
    let mut rings = Vec::new();
    for poly in section_polylines_2d(section, quality) {
        let mut closed = poly.closed || force_closed;
        let mut pts: Vec<Vec3> = poly
            .points
            .iter()
            .map(|(u, v)| frame.map2(*u, *v))
            .collect();
        if pts.len() < 2 {
            continue;
        }
        if closed && pts.len() >= 3 {
            if pts.first().unwrap().sub(*pts.last().unwrap()).length() < 1e-5 {
                pts.pop();
            }
        } else {
            closed = false;
        }
        if force_closed && pts.len() >= 3 {
            closed = true;
        }
        if closed && pts.len() >= 3 {
            rings.push(pts);
        } else if !force_closed && pts.len() >= 2 {
            rings.push(pts);
        }
    }
    rings
}

/// First closed ring, or None.
#[allow(dead_code)]
pub fn section_ring_3d(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
) -> Option<Vec<Vec3>> {
    section_rings_3d(section, quality, true).into_iter().next()
}

pub fn section_ring_3d_posed(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
    parent: ParentPose,
) -> Option<Vec<Vec3>> {
    section_rings_3d_posed(section, quality, true, parent)
        .into_iter()
        .next()
}

fn shape_to_polyline2(map: &IndexMap<String, Value>, circle_segs: u32) -> Option<Polyline2> {
    let tag = map
        .get("tag")
        .and_then(|v| match v {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        })
        .unwrap_or("");
    match tag {
        "path" => {
            let d = map.get("d").and_then(|v| match v {
                Value::String(s) => Some(s.as_str()),
                _ => None,
            })?;
            Some(parse_svg_path2d(d, circle_segs))
        }
        "circle" => {
            let cx = num(map, "cx", 0.0) as f32;
            let cy = num(map, "cy", 0.0) as f32;
            let r = num(map, "r", 1.0).max(1e-6) as f32;
            let mut pts = Vec::with_capacity(circle_segs as usize);
            for i in 0..circle_segs {
                let a = TAU * i as f32 / circle_segs as f32;
                pts.push((cx + a.cos() * r, cy + a.sin() * r));
            }
            Some(Polyline2 {
                points: pts,
                closed: true,
            })
        }
        "ellipse" => {
            let cx = num(map, "cx", 0.0) as f32;
            let cy = num(map, "cy", 0.0) as f32;
            let rx = num(map, "rx", 1.0).max(1e-6) as f32;
            let ry = num(map, "ry", rx as f64).max(1e-6) as f32;
            let mut pts = Vec::with_capacity(circle_segs as usize);
            for i in 0..circle_segs {
                let a = TAU * i as f32 / circle_segs as f32;
                pts.push((cx + a.cos() * rx, cy + a.sin() * ry));
            }
            Some(Polyline2 {
                points: pts,
                closed: true,
            })
        }
        "rect" => {
            let x = num(map, "x", 0.0) as f32;
            let y = num(map, "y", 0.0) as f32;
            let w = num(map, "width", 1.0) as f32;
            let h = num(map, "height", 1.0) as f32;
            Some(Polyline2 {
                points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
                closed: true,
            })
        }
        "polygon" | "polyline" => {
            let pts = parse_points_attr(map.get("points"));
            if pts.len() < 2 {
                return None;
            }
            Some(Polyline2 {
                points: pts,
                closed: tag == "polygon",
            })
        }
        _ => None,
    }
}

fn parse_points_attr(v: Option<&Value>) -> Vec<(f32, f32)> {
    let Some(v) = v else {
        return Vec::new();
    };
    match v {
        Value::String(s) => {
            let nums: Vec<f32> = s
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|p| !p.is_empty())
                .filter_map(|p| p.parse().ok())
                .collect();
            nums.chunks(2)
                .filter(|c| c.len() == 2)
                .map(|c| (c[0], c[1]))
                .collect()
        }
        Value::Vector(a) => a
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0] as f32, c[1] as f32))
            .collect(),
        _ => Vec::new(),
    }
}

/// Minimal SVG path: M/L/H/V/Z + C/c (cubic) sampled.
pub fn parse_svg_path2d(d: &str, curve_segs: u32) -> Polyline2 {
    let tokens = tokenize_path(d);
    let mut points: Vec<(f32, f32)> = Vec::new();
    let mut closed = false;
    let mut i = 0usize;
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut start_x = 0.0f32;
    let mut start_y = 0.0f32;
    let mut cmd = 'M';
    let segs = curve_segs.max(4);

    let push = |x: f32, y: f32, pts: &mut Vec<(f32, f32)>| {
        if let Some(&(lx, ly)) = pts.last() {
            if (lx - x).abs() < 1e-8 && (ly - y).abs() < 1e-8 {
                return;
            }
        }
        pts.push((x, y));
    };

    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
        }
        match cmd {
            'M' | 'm' => {
                let rel = cmd == 'm';
                let (x, y) = read_xy(&tokens, &mut i);
                let nx = if rel { cx + x } else { x };
                let ny = if rel { cy + y } else { y };
                push(nx, ny, &mut points);
                cx = nx;
                cy = ny;
                start_x = nx;
                start_y = ny;
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let rel = cmd == 'l';
                let (x, y) = read_xy(&tokens, &mut i);
                let nx = if rel { cx + x } else { x };
                let ny = if rel { cy + y } else { y };
                push(nx, ny, &mut points);
                cx = nx;
                cy = ny;
            }
            'H' | 'h' => {
                let rel = cmd == 'h';
                let x = read_num(&tokens, &mut i);
                let nx = if rel { cx + x } else { x };
                push(nx, cy, &mut points);
                cx = nx;
            }
            'V' | 'v' => {
                let rel = cmd == 'v';
                let y = read_num(&tokens, &mut i);
                let ny = if rel { cy + y } else { y };
                push(cx, ny, &mut points);
                cy = ny;
            }
            'C' | 'c' => {
                let rel = cmd == 'c';
                let (x1, y1) = read_xy(&tokens, &mut i);
                let (x2, y2) = read_xy(&tokens, &mut i);
                let (x, y) = read_xy(&tokens, &mut i);
                let ax1 = if rel { cx + x1 } else { x1 };
                let ay1 = if rel { cy + y1 } else { y1 };
                let ax2 = if rel { cx + x2 } else { x2 };
                let ay2 = if rel { cy + y2 } else { y2 };
                let ax = if rel { cx + x } else { x };
                let ay = if rel { cy + y } else { y };
                for k in 1..=segs {
                    let t = k as f32 / segs as f32;
                    let (px, py) = cubic(cx, cy, ax1, ay1, ax2, ay2, ax, ay, t);
                    push(px, py, &mut points);
                }
                cx = ax;
                cy = ay;
            }
            'Z' | 'z' => {
                closed = true;
                push(start_x, start_y, &mut points);
                cx = start_x;
                cy = start_y;
            }
            _ => {
                // Skip unknown command args
                while i < tokens.len() {
                    if matches!(tokens[i], Token::Cmd(_)) {
                        break;
                    }
                    i += 1;
                }
            }
        }
    }
    Polyline2 { points, closed }
}

fn cubic(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let x = uu * u * x0 + 3.0 * uu * t * x1 + 3.0 * u * tt * x2 + tt * t * x3;
    let y = uu * u * y0 + 3.0 * uu * t * y1 + 3.0 * u * tt * y2 + tt * t * y3;
    (x, y)
}

#[derive(Clone, Copy)]
enum Token {
    Cmd(char),
    Num(f32),
}

fn tokenize_path(d: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let bytes = d.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_whitespace() || c == ',' {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            out.push(Token::Cmd(c));
            i += 1;
            continue;
        }
        // number
        let start = i;
        if c == '+' || c == '-' {
            i += 1;
        }
        while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                i += 1;
            }
        }
        if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
            i += 1;
            if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                i += 1;
            }
            while i < bytes.len() && (bytes[i] as char).is_ascii_digit() {
                i += 1;
            }
        }
        if let Ok(n) = std::str::from_utf8(&bytes[start..i])
            .unwrap_or("")
            .parse::<f32>()
        {
            out.push(Token::Num(n));
        } else {
            i = start + 1;
        }
    }
    out
}

fn read_num(tokens: &[Token], i: &mut usize) -> f32 {
    if *i < tokens.len() {
        if let Token::Num(n) = tokens[*i] {
            *i += 1;
            return n;
        }
    }
    0.0
}

fn read_xy(tokens: &[Token], i: &mut usize) -> (f32, f32) {
    (read_num(tokens, i), read_num(tokens, i))
}

fn num(map: &IndexMap<String, Value>, key: &str, fallback: f64) -> f64 {
    map.get(key)
        .and_then(|v| v.as_number())
        .unwrap_or(fallback)
}

fn vec3_key(map: &IndexMap<String, Value>, key: &str) -> Option<Vec3> {
    map.get(key).and_then(|v| match v {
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
    })
}

pub fn ring_centroid(ring: &[Vec3]) -> Vec3 {
    let mut c = Vec3::ZERO;
    for p in ring {
        c = c.add(*p);
    }
    c.scale(1.0 / ring.len().max(1) as f32)
}

/// Resolve path `points` / `segments` to a 3D polyline (`arc` fully sampled).
pub fn path_points_3d_quality(path: &IndexMap<String, Value>, quality: PreviewQuality) -> Vec<Vec3> {
    if let Some(Value::List(segs)) = path.get("segments") {
        let mut pts = Vec::new();
        for s in segs {
            let Value::Map(seg) = s else { continue };
            let tag = seg
                .get("tag")
                .and_then(|v| match v {
                    Value::String(s) => Some(s.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            if tag == "line" {
                if let Some(from) = vec3_key(seg, "from") {
                    push_dedup(&mut pts, from);
                }
                if let Some(to) = vec3_key(seg, "to") {
                    push_dedup(&mut pts, to);
                }
            } else if tag == "arc" {
                if let Some(arc_pts) = crate::mesh::curves::sample_arc(seg, quality) {
                    for p in arc_pts {
                        push_dedup(&mut pts, p);
                    }
                } else {
                    // Degenerate arc — keep chord so callers still see endpoints.
                    if let Some(from) = vec3_key(seg, "from") {
                        push_dedup(&mut pts, from);
                    }
                    if let Some(to) = vec3_key(seg, "to") {
                        push_dedup(&mut pts, to);
                    }
                }
            }
        }
        if pts.len() >= 2 {
            return pts;
        }
    }
    if let Some(v) = path.get("points") {
        return points_flat(v);
    }
    Vec::new()
}

fn points_flat(v: &Value) -> Vec<Vec3> {
    match v {
        Value::Vector(a) => a
            .chunks(3)
            .filter(|c| c.len() == 3)
            .map(|c| Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32))
            .collect(),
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
        Value::List(list) => list
            .iter()
            .filter_map(|v| match v {
                Value::Vector(a) if a.len() >= 3 => {
                    Some(Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32))
                }
                _ => None,
            })
            .collect(),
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

pub fn section_map<'a>(params: &'a IndexMap<String, Value>) -> Option<&'a IndexMap<String, Value>> {
    match params.get("section")? {
        Value::Map(m) => Some(m),
        _ => None,
    }
}

pub fn as_bool(v: Option<&Value>, default: bool) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
            "false" | "0" | "no" => false,
            "true" | "1" | "yes" => true,
            _ => default,
        },
        Some(other) => other.as_bool().unwrap_or(default),
        None => default,
    }
}
