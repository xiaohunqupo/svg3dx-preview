//! Section → 2D polylines → 3D rings (viewer-aligned).

use indexmap::IndexMap;
use std::f32::consts::TAU;
use svg3dx_core::Value;

use crate::math::{Mat4, Vec3};
use crate::mesh::types::LineStrip;
use crate::options::PreviewQuality;

#[derive(Debug, Clone)]
pub struct Polyline2 {
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    Nonzero,
    Evenodd,
}

#[derive(Debug, Clone)]
pub struct Profile2D {
    pub outer: Polyline2,
    pub holes: Vec<Polyline2>,
    pub fill_rule: FillRule,
}

/// Closed outer ring + hole rings in the section plane (3D).
#[derive(Debug, Clone)]
pub struct SectionProfile3D {
    pub outer: Vec<Vec3>,
    pub holes: Vec<Vec<Vec3>>,
}

#[derive(Debug, Clone)]
pub struct SectionFrame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    /// Section normal (same as frame Z before transform).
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

pub fn parse_fill_rule(raw: Option<&Value>) -> FillRule {
    match raw {
        Some(Value::String(s)) if s.eq_ignore_ascii_case("evenodd") => FillRule::Evenodd,
        _ => FillRule::Nonzero,
    }
}

fn ring_area_2d(pts: &[(f32, f32)]) -> f32 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0f32;
    for i in 0..n {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % n];
        a += x0 * y1 - x1 * y0;
    }
    a * 0.5
}

fn point_in_ring_2d(pt: (f32, f32), ring: &[(f32, f32)]) -> bool {
    let (px, py) = pt;
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let j = if i == 0 { n - 1 } else { i - 1 };
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[j];
        let intersect = (yi > py) != (yj > py)
            && px < (xj - xi) * (py - yi) / (yj - yi + 1e-30) + xi;
        if intersect {
            inside = !inside;
        }
    }
    inside
}

fn ring_contains_ring_2d(outer: &[(f32, f32)], inner: &[(f32, f32)]) -> bool {
    if inner.is_empty() {
        return false;
    }
    let step = (inner.len() / 4).max(1);
    let mut hits = 0;
    let mut tested = 0;
    for i in (0..inner.len()).step_by(step) {
        tested += 1;
        if point_in_ring_2d(inner[i], outer) {
            hits += 1;
        }
    }
    hits * 2 >= tested
}

/// Classify closed path subpaths into outer + holes (SVG fill-rule).
pub fn classify_profiles_2d(subpaths: &[Polyline2], fill_rule: FillRule) -> Vec<Profile2D> {
    let closed: Vec<&Polyline2> = subpaths
        .iter()
        .filter(|sp| sp.closed && sp.points.len() >= 3)
        .collect();
    if closed.is_empty() {
        return Vec::new();
    }

    let areas: Vec<f32> = closed.iter().map(|sp| ring_area_2d(&sp.points).abs()).collect();
    let mut parent_of = vec![-1isize; closed.len()];
    for i in 0..closed.len() {
        let mut best = -1isize;
        let mut best_area = f32::INFINITY;
        for j in 0..closed.len() {
            if i == j {
                continue;
            }
            if !ring_contains_ring_2d(&closed[j].points, &closed[i].points) {
                continue;
            }
            if areas[j] < best_area {
                best_area = areas[j];
                best = j as isize;
            }
        }
        parent_of[i] = best;
    }

    let mut depth_of = vec![0usize; closed.len()];
    for i in 0..closed.len() {
        let mut d = 0usize;
        let mut p = parent_of[i];
        let guard = closed.len() + 1;
        while p >= 0 && d < guard {
            d += 1;
            p = parent_of[p as usize];
        }
        depth_of[i] = d;
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); closed.len()];
    for i in 0..closed.len() {
        let p = parent_of[i];
        if p >= 0 {
            children[p as usize].push(i);
        }
    }

    let mut profiles = Vec::new();
    let winding_sign = |pts: &[(f32, f32)]| -> i32 {
        let a = ring_area_2d(pts);
        if a > 0.0 {
            1
        } else if a < 0.0 {
            -1
        } else {
            0
        }
    };
    // Nonzero fill: solid when winding just inside the ring is non-zero.
    // Islands inside a hole (回 / 日 / 国) wind opposite that hole.
    let mut winding = vec![0i32; closed.len()];
    let mut order: Vec<usize> = (0..closed.len()).collect();
    order.sort_by_key(|&i| depth_of[i]);
    for i in order {
        let parent = parent_of[i];
        let parent_w = if parent >= 0 {
            winding[parent as usize]
        } else {
            0
        };
        winding[i] = winding_sign(&closed[i].points) + parent_w;
    }
    let filled: Vec<bool> = winding.iter().map(|&w| w != 0).collect();

    if fill_rule == FillRule::Evenodd {
        for i in 0..closed.len() {
            if depth_of[i] % 2 != 0 {
                continue;
            }
            let holes: Vec<Polyline2> = children[i]
                .iter()
                .filter(|&&c| depth_of[c] == depth_of[i] + 1)
                .map(|&c| closed[c].clone())
                .collect();
            profiles.push(Profile2D {
                outer: closed[i].clone(),
                holes,
                fill_rule,
            });
        }
        return profiles;
    }

    for i in 0..closed.len() {
        if !filled[i] {
            continue;
        }
        let p = parent_of[i];
        if p >= 0 && filled[p as usize] {
            continue;
        }
        let holes: Vec<Polyline2> = children[i]
            .iter()
            .filter(|&&c| !filled[c])
            .map(|&c| closed[c].clone())
            .collect();
        profiles.push(Profile2D {
            outer: closed[i].clone(),
            holes,
            fill_rule,
        });
    }
    profiles
}

fn shape_fill_rule(map: &IndexMap<String, Value>) -> FillRule {
    parse_fill_rule(map.get("fill-rule"))
}

/// SVG shapes → profiles with holes (path subpaths + fill-rule). Siblings stay islands.
pub fn parse_section_profiles_2d(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
) -> Vec<Profile2D> {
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
        let tag = map
            .get("tag")
            .and_then(|v| match v {
                Value::String(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let fill_rule = shape_fill_rule(map);
        if tag == "text" {
            out.extend(crate::mesh::font_outlines::layout_text_profiles(
                map, quality,
            ));
            continue;
        }
        let polys: Vec<Polyline2> = shape_to_polylines2(map, segs)
            .into_iter()
            .filter(|p| p.points.len() >= 2)
            .collect();
        if polys.is_empty() {
            continue;
        }
        if tag == "path" {
            let classified = classify_profiles_2d(&polys, fill_rule);
            if !classified.is_empty() {
                out.extend(classified);
                continue;
            }
        }
        for poly in polys {
            if poly.closed && poly.points.len() >= 3 {
                out.push(Profile2D {
                    outer: poly,
                    holes: Vec::new(),
                    fill_rule,
                });
            }
        }
    }
    out
}

fn polyline2_to_ring_3d(
    poly: &Polyline2,
    frame: &SectionFrame,
    force_closed: bool,
) -> Option<Vec<Vec3>> {
    let mut closed = poly.closed || force_closed;
    let mut pts: Vec<Vec3> = poly
        .points
        .iter()
        .map(|(u, v)| frame.map2(*u, *v))
        .collect();
    if pts.len() < 2 {
        return None;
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
        Some(pts)
    } else if !force_closed && pts.len() >= 2 {
        Some(pts)
    } else {
        None
    }
}

pub fn section_profiles_3d_posed(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
    force_closed: bool,
    parent: ParentPose,
) -> Vec<SectionProfile3D> {
    let frame = section_frame_posed(section, parent);
    let mut out = Vec::new();
    for prof in parse_section_profiles_2d(section, quality) {
        let Some(outer) = polyline2_to_ring_3d(&prof.outer, &frame, force_closed) else {
            continue;
        };
        let mut holes = Vec::new();
        for h in &prof.holes {
            if let Some(ring) = polyline2_to_ring_3d(h, &frame, force_closed) {
                if ring.len() >= 3 {
                    holes.push(ring);
                }
            }
        }
        out.push(SectionProfile3D { outer, holes });
    }
    out
}

/// Open (non-closed) section polylines → stroke wires (viewer `buildSectionOpenCurveGeometries`).
pub fn section_open_line_strips(
    section: &IndexMap<String, Value>,
    color: [f32; 4],
    quality: PreviewQuality,
    parent: ParentPose,
) -> Vec<LineStrip> {
    let frame = section_frame_posed(section, parent);
    let width_px = match quality {
        PreviewQuality::Fast => 1.75,
        PreviewQuality::Near => 2.0,
    };
    let mut out = Vec::new();
    for poly in section_polylines_2d(section, quality) {
        if poly.closed || poly.points.len() < 2 {
            continue;
        }
        let points: Vec<Vec3> = poly
            .points
            .iter()
            .map(|(u, v)| frame.map2(*u, *v))
            .collect();
        if points.len() < 2 {
            continue;
        }
        out.push(LineStrip {
            points,
            color,
            width_px,
        });
    }
    out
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
        out.extend(shape_to_polylines2(map, segs));
    }
    out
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

pub fn section_ring_3d_posed(
    section: &IndexMap<String, Value>,
    quality: PreviewQuality,
    parent: ParentPose,
) -> Option<Vec<Vec3>> {
    section_rings_3d_posed(section, quality, true, parent)
        .into_iter()
        .next()
}

fn shape_to_polylines2(map: &IndexMap<String, Value>, circle_segs: u32) -> Vec<Polyline2> {
    let tag = map
        .get("tag")
        .and_then(|v| match v {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        })
        .unwrap_or("");
    match tag {
        "path" => {
            let Some(d) = map.get("d").and_then(|v| match v {
                Value::String(s) => Some(s.as_str()),
                _ => None,
            }) else {
                return Vec::new();
            };
            parse_svg_path_subpaths2d(d, circle_segs)
                .into_iter()
                .filter(|p| p.points.len() >= 2)
                .collect()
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
            vec![Polyline2 {
                points: pts,
                closed: true,
            }]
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
            vec![Polyline2 {
                points: pts,
                closed: true,
            }]
        }
        "rect" => {
            let x = num(map, "x", 0.0) as f32;
            let y = num(map, "y", 0.0) as f32;
            let w = num(map, "width", 1.0) as f32;
            let h = num(map, "height", 1.0) as f32;
            vec![Polyline2 {
                points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
                closed: true,
            }]
        }
        "polygon" | "polyline" => {
            let pts = parse_points_attr(map.get("points"));
            if pts.len() < 2 {
                return Vec::new();
            }
            vec![Polyline2 {
                points: pts,
                closed: tag == "polygon",
            }]
        }
        _ => Vec::new(),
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

/// SVG path → one polyline per subpath (split on `M`/`m`).
/// Supports M/L/H/V/Z plus C/S/Q/T/A (and relative forms), aligned with viewer.
pub fn parse_svg_path_subpaths2d(d: &str, curve_segs: u32) -> Vec<Polyline2> {
    let tokens = tokenize_path(d);
    let segs = curve_segs.max(4).min(24);
    let mut subpaths: Vec<Polyline2> = Vec::new();
    let mut points: Vec<(f32, f32)> = Vec::new();
    let mut closed = false;
    let mut invalid = false;
    let mut i = 0usize;
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut start_x = 0.0f32;
    let mut start_y = 0.0f32;
    let mut last_cx = 0.0f32;
    let mut last_cy = 0.0f32;
    let mut last_was_cubic = false;
    let mut last_was_quad = false;
    let mut cmd = 'M';

    let push = |x: f32, y: f32, pts: &mut Vec<(f32, f32)>, invalid: &mut bool| {
        if !x.is_finite() || !y.is_finite() {
            *invalid = true;
            return;
        }
        if let Some(&(lx, ly)) = pts.last() {
            if (lx - x).abs() < 1e-8 && (ly - y).abs() < 1e-8 {
                return;
            }
        }
        pts.push((x, y));
    };

    let finish = |pts: &mut Vec<(f32, f32)>,
                  closed: &mut bool,
                  invalid: &mut bool,
                  out: &mut Vec<Polyline2>| {
        if *invalid {
            pts.clear();
            *closed = false;
            *invalid = false;
            return;
        }
        if pts.len() >= 2 {
            let (fx, fy) = pts[0];
            let (lx, ly) = *pts.last().unwrap();
            if (fx - lx).abs() < 1e-6 && (fy - ly).abs() < 1e-6 {
                pts.pop();
                *closed = true;
            }
        }
        if pts.len() >= 2 {
            out.push(Polyline2 {
                points: std::mem::take(pts),
                closed: *closed,
            });
        } else {
            pts.clear();
        }
        *closed = false;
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
                if !points.is_empty() {
                    finish(&mut points, &mut closed, &mut invalid, &mut subpaths);
                }
                push(nx, ny, &mut points, &mut invalid);
                cx = nx;
                cy = ny;
                start_x = nx;
                start_y = ny;
                last_was_cubic = false;
                last_was_quad = false;
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let rel = cmd == 'l';
                let (x, y) = read_xy(&tokens, &mut i);
                let nx = if rel { cx + x } else { x };
                let ny = if rel { cy + y } else { y };
                push(nx, ny, &mut points, &mut invalid);
                cx = nx;
                cy = ny;
                last_was_cubic = false;
                last_was_quad = false;
            }
            'H' | 'h' => {
                let rel = cmd == 'h';
                let x = read_num(&tokens, &mut i);
                let nx = if rel { cx + x } else { x };
                push(nx, cy, &mut points, &mut invalid);
                cx = nx;
                last_was_cubic = false;
                last_was_quad = false;
            }
            'V' | 'v' => {
                let rel = cmd == 'v';
                let y = read_num(&tokens, &mut i);
                let ny = if rel { cy + y } else { y };
                push(cx, ny, &mut points, &mut invalid);
                cy = ny;
                last_was_cubic = false;
                last_was_quad = false;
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
                    push(px, py, &mut points, &mut invalid);
                }
                last_cx = ax2;
                last_cy = ay2;
                cx = ax;
                cy = ay;
                last_was_cubic = true;
                last_was_quad = false;
            }
            'S' | 's' => {
                let rel = cmd == 's';
                let (x2, y2) = read_xy(&tokens, &mut i);
                let (x, y) = read_xy(&tokens, &mut i);
                let ax1 = if last_was_cubic {
                    2.0 * cx - last_cx
                } else {
                    cx
                };
                let ay1 = if last_was_cubic {
                    2.0 * cy - last_cy
                } else {
                    cy
                };
                let ax2 = if rel { cx + x2 } else { x2 };
                let ay2 = if rel { cy + y2 } else { y2 };
                let ax = if rel { cx + x } else { x };
                let ay = if rel { cy + y } else { y };
                for k in 1..=segs {
                    let t = k as f32 / segs as f32;
                    let (px, py) = cubic(cx, cy, ax1, ay1, ax2, ay2, ax, ay, t);
                    push(px, py, &mut points, &mut invalid);
                }
                last_cx = ax2;
                last_cy = ay2;
                cx = ax;
                cy = ay;
                last_was_cubic = true;
                last_was_quad = false;
            }
            'Q' | 'q' => {
                let rel = cmd == 'q';
                let (x1, y1) = read_xy(&tokens, &mut i);
                let (x, y) = read_xy(&tokens, &mut i);
                let ax1 = if rel { cx + x1 } else { x1 };
                let ay1 = if rel { cy + y1 } else { y1 };
                let ax = if rel { cx + x } else { x };
                let ay = if rel { cy + y } else { y };
                for k in 1..=segs {
                    let t = k as f32 / segs as f32;
                    let (px, py) = quadratic(cx, cy, ax1, ay1, ax, ay, t);
                    push(px, py, &mut points, &mut invalid);
                }
                last_cx = ax1;
                last_cy = ay1;
                cx = ax;
                cy = ay;
                last_was_cubic = false;
                last_was_quad = true;
            }
            'T' | 't' => {
                let rel = cmd == 't';
                let (x, y) = read_xy(&tokens, &mut i);
                let ax1 = if last_was_quad {
                    2.0 * cx - last_cx
                } else {
                    cx
                };
                let ay1 = if last_was_quad {
                    2.0 * cy - last_cy
                } else {
                    cy
                };
                let ax = if rel { cx + x } else { x };
                let ay = if rel { cy + y } else { y };
                for k in 1..=segs {
                    let t = k as f32 / segs as f32;
                    let (px, py) = quadratic(cx, cy, ax1, ay1, ax, ay, t);
                    push(px, py, &mut points, &mut invalid);
                }
                last_cx = ax1;
                last_cy = ay1;
                cx = ax;
                cy = ay;
                last_was_cubic = false;
                last_was_quad = true;
            }
            'A' | 'a' => {
                let rel = cmd == 'a';
                let rx = read_num(&tokens, &mut i);
                let ry = read_num(&tokens, &mut i);
                let rot = read_num(&tokens, &mut i);
                let large = read_num(&tokens, &mut i) != 0.0;
                let sweep = read_num(&tokens, &mut i) != 0.0;
                let (x, y) = read_xy(&tokens, &mut i);
                let ax = if rel { cx + x } else { x };
                let ay = if rel { cy + y } else { y };
                sample_arc(
                    cx,
                    cy,
                    rx,
                    ry,
                    rot,
                    large,
                    sweep,
                    ax,
                    ay,
                    segs,
                    |px, py| push(px, py, &mut points, &mut invalid),
                );
                cx = ax;
                cy = ay;
                last_was_cubic = false;
                last_was_quad = false;
            }
            'Z' | 'z' => {
                closed = true;
                cx = start_x;
                cy = start_y;
                last_was_cubic = false;
                last_was_quad = false;
                finish(&mut points, &mut closed, &mut invalid, &mut subpaths);
            }
            _ => {
                while i < tokens.len() {
                    if matches!(tokens[i], Token::Cmd(_)) {
                        break;
                    }
                    i += 1;
                }
            }
        }
    }
    finish(&mut points, &mut closed, &mut invalid, &mut subpaths);
    subpaths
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

fn quadratic(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * x0 + 2.0 * u * t * x1 + t * t * x2,
        u * u * y0 + 2.0 * u * t * y1 + t * t * y2,
    )
}

/// Flatten an SVG elliptical arc (endpoint param) into line samples.
fn sample_arc(
    x0: f32,
    y0: f32,
    rx: f32,
    ry: f32,
    x_axis_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
    x: f32,
    y: f32,
    segs: u32,
    mut out: impl FnMut(f32, f32),
) {
    if ![x0, y0, rx, ry, x_axis_rot_deg, x, y].iter().all(|v| v.is_finite()) {
        out(f32::NAN, f32::NAN);
        return;
    }
    if rx == 0.0 || ry == 0.0 {
        out(x, y);
        return;
    }
    let phi = x_axis_rot_deg.to_radians();
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    let mut rx_abs = rx.abs();
    let mut ry_abs = ry.abs();

    let dx2 = (x0 - x) / 2.0;
    let dy2 = (y0 - y) / 2.0;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let lambda = (x1p * x1p) / (rx_abs * rx_abs) + (y1p * y1p) / (ry_abs * ry_abs);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx_abs *= s;
        ry_abs *= s;
    }

    let rx_sq = rx_abs * rx_abs;
    let ry_sq = ry_abs * ry_abs;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;
    let mut sq =
        (rx_sq * ry_sq - rx_sq * y1p_sq - ry_sq * x1p_sq) / (rx_sq * y1p_sq + ry_sq * x1p_sq);
    if sq < 0.0 {
        sq = 0.0;
    }
    let coef = if large_arc == sweep { -1.0 } else { 1.0 } * sq.sqrt();
    let cxp = (coef * rx_abs * y1p) / ry_abs;
    let cyp = (coef * -(ry_abs * x1p)) / rx_abs;

    let cx = cos_phi * cxp - sin_phi * cyp + (x0 + x) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y0 + y) / 2.0;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let n = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        if n < 1e-12 {
            return 0.0;
        }
        let mut a = ((ux * vx + uy * vy) / n).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };

    let start = angle(1.0, 0.0, (x1p - cxp) / rx_abs, (y1p - cyp) / ry_abs);
    let mut delta = angle(
        (x1p - cxp) / rx_abs,
        (y1p - cyp) / ry_abs,
        (-x1p - cxp) / rx_abs,
        (-y1p - cyp) / ry_abs,
    );
    if !sweep && delta > 0.0 {
        delta -= TAU;
    }
    if sweep && delta < 0.0 {
        delta += TAU;
    }

    let n = segs
        .max(((delta.abs() / TAU) * 32.0).ceil() as u32)
        .max(1);
    for s in 1..=n {
        let t = start + (delta * s as f32) / n as f32;
        let cos_t = t.cos();
        let sin_t = t.sin();
        out(
            cos_phi * rx_abs * cos_t - sin_phi * ry_abs * sin_t + cx,
            sin_phi * rx_abs * cos_t + cos_phi * ry_abs * sin_t + cy,
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_evenodd_hole() {
        let parts = parse_svg_path_subpaths2d(
            "M0 0 H100 V100 H0 Z M25 25 H75 V75 H25 Z",
            8,
        );
        let profiles = classify_profiles_2d(&parts, FillRule::Evenodd);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].holes.len(), 1);
    }

    #[test]
    fn section_text_makes_holed_islands() {
        crate::mesh::font_outlines::prepare_fonts(&[], &indexmap::IndexMap::new(), None);
        let mut shape = IndexMap::new();
        shape.insert("tag".into(), Value::String("text".into()));
        shape.insert("text".into(), Value::String("A8中".into()));
        shape.insert("font-size".into(), Value::Number(40.0));
        let mut section = IndexMap::new();
        section.insert("shapes".into(), Value::List(vec![Value::Map(shape)]));
        let profiles = parse_section_profiles_2d(&section, PreviewQuality::Fast);
        assert_eq!(profiles.len(), 3, "one island per character");
        assert!(profiles.iter().all(|p| !p.holes.is_empty() || p.outer.points.len() > 8));
        assert!(profiles[0].holes.len() >= 1, "A should have a hole");
        assert!(profiles[1].holes.len() >= 2, "8 should have two holes");
    }

    #[test]
    fn path_splits_subpaths_and_samples_quad() {
        let polys = parse_svg_path_subpaths2d("M0 0 Q10 10 20 0 M30 0 L40 10 Z", 12);
        assert_eq!(polys.len(), 2);
        assert!(polys[0].points.len() > 2, "quadratic should sample");
        assert!(polys[1].closed);
        assert_eq!(polys[1].points.len(), 2);
        // First island only (compat mental model for sweep profiles).
        assert_eq!(
            parse_svg_path_subpaths2d("M0 0 L10 0 M20 0 L30 0", 8)[0].points.len(),
            2
        );
    }

    #[test]
    fn path_smooth_cubic_and_arc() {
        let polys = parse_svg_path_subpaths2d(
            "M0 0 C10 0 10 10 20 10 S30 0 40 0 A10 10 0 0 1 50 10",
            12,
        );
        assert_eq!(polys.len(), 1);
        assert!(polys[0].points.len() > 10);
    }
}
