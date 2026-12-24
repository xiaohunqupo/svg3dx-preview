//! Glyph outline extraction for section `<text>` and `<s3dx:text>`.
//! Unhinted OTF/TTF outlines; document `font-family` matches `<s3dx:font family>`.

use std::cell::RefCell;
use std::path::Path;

use indexmap::IndexMap;
use svg3dx_core::{FontDesc, Value};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::mesh::section::{classify_profiles_2d, FillRule, Polyline2, Profile2D};
use crate::options::PreviewQuality;

pub const DEFAULT_FONT_FAMILY: &str = "Noto Sans SC";

const DEFAULT_FONT_BYTES: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/NotoSansSC-Regular.otf"));

struct LoadedFace {
    data: Vec<u8>,
}

struct FontRuntime {
    default: Option<LoadedFace>,
    by_family: IndexMap<String, LoadedFace>,
    warnings: Vec<String>,
}

impl Default for FontRuntime {
    fn default() -> Self {
        Self {
            default: None,
            by_family: IndexMap::new(),
            warnings: Vec::new(),
        }
    }
}

thread_local! {
    static FONTS: RefCell<FontRuntime> = RefCell::new(FontRuntime::default());
}

fn family_key(name: &str) -> String {
    name.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string()
}

fn parse_ok(data: &[u8]) -> bool {
    Face::parse(data, 0).is_ok()
}

fn load_href(
    href: &str,
    assets: &IndexMap<String, Vec<u8>>,
    document_dir: Option<&Path>,
) -> Option<Vec<u8>> {
    let trimmed = href.trim().trim_start_matches("./");
    if trimmed.is_empty() || trimmed.to_ascii_lowercase().starts_with("data:") {
        return None;
    }
    if let Some(bytes) = assets.get(trimmed) {
        return Some(bytes.clone());
    }
    if let Some(bytes) = assets.get(href.trim()) {
        return Some(bytes.clone());
    }
    let dir = document_dir?;
    let path = dir.join(trimmed.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::read(path).ok()
}

/// Load the default face and any valid document fonts. Call before meshing.
pub fn prepare_fonts(
    fonts: &[FontDesc],
    assets: &IndexMap<String, Vec<u8>>,
    document_dir: Option<&Path>,
) -> Vec<String> {
    FONTS.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.by_family.clear();
        rt.warnings.clear();
        if rt.default.is_none() {
            if parse_ok(DEFAULT_FONT_BYTES) {
                rt.default = Some(LoadedFace {
                    data: DEFAULT_FONT_BYTES.to_vec(),
                });
            } else {
                rt.warnings
                    .push("default font Noto Sans SC failed to parse".into());
            }
        }
        for desc in fonts {
            if !desc.valid {
                continue;
            }
            let Some(href) = desc.href.as_deref() else {
                continue;
            };
            if desc.family.trim().is_empty() {
                continue;
            }
            match load_href(href, assets, document_dir) {
                Some(bytes) if parse_ok(&bytes) => {
                    rt.by_family.insert(
                        family_key(&desc.family),
                        LoadedFace { data: bytes },
                    );
                }
                Some(_) => rt.warnings.push(format!(
                    "s3dx:font '{}' failed to parse ({href})",
                    desc.family
                )),
                None => rt.warnings.push(format!(
                    "s3dx:font '{}' failed to load ({href}); using default font",
                    desc.family
                )),
            }
        }
        rt.warnings.clone()
    })
}

fn with_face<R>(family: &str, f: impl FnOnce(&Face<'_>) -> R) -> Option<R> {
    FONTS.with(|slot| {
        let rt = slot.borrow();
        let key = family_key(family);
        let loaded = if key == DEFAULT_FONT_FAMILY {
            rt.default.as_ref()
        } else {
            rt.by_family.get(&key).or(rt.default.as_ref())
        }?;
        let face = Face::parse(&loaded.data, 0).ok()?;
        Some(f(&face))
    })
}

fn face_has_char(family: &str, ch: char) -> bool {
    with_face(family, |face| face.glyph_index(ch).map(|g| g.0 > 0).unwrap_or(false))
        .unwrap_or(false)
}

fn default_ready() -> bool {
    FONTS.with(|slot| slot.borrow().default.is_some())
}

fn pick_family(families: &[String], ch: char) -> Option<String> {
    for raw in families {
        let key = family_key(raw);
        if key.is_empty() {
            continue;
        }
        if key == DEFAULT_FONT_FAMILY {
            if default_ready() && face_has_char(DEFAULT_FONT_FAMILY, ch) {
                return Some(DEFAULT_FONT_FAMILY.to_string());
            }
            continue;
        }
        let loaded = FONTS.with(|slot| slot.borrow().by_family.contains_key(&key));
        if loaded && face_has_char(&key, ch) {
            return Some(key);
        }
    }
    if default_ready() {
        Some(DEFAULT_FONT_FAMILY.to_string())
    } else {
        None
    }
}

fn parse_families(raw: Option<&Value>) -> Vec<String> {
    let text = match raw {
        Some(Value::String(s)) if !s.trim().is_empty() => s.as_str(),
        _ => DEFAULT_FONT_FAMILY,
    };
    text.split(',')
        .map(family_key)
        .filter(|s| !s.is_empty())
        .collect()
}

fn num(map: &IndexMap<String, Value>, key: &str, fallback: f64) -> f64 {
    map.get(key).and_then(|v| v.as_number()).unwrap_or(fallback)
}

fn str_val<'a>(map: &'a IndexMap<String, Value>, key: &str) -> &'a str {
    match map.get(key) {
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    }
}

struct RingBuilder {
    rings: Vec<Polyline2>,
    cur: Vec<(f32, f32)>,
    scale: f32,
    cursor_x: f32,
    baseline_y: f32,
    segs: u32,
}

impl RingBuilder {
    fn map_pt(&self, x: f32, y: f32) -> (f32, f32) {
        // ttf-parser outlines are Y-up in font units.
        (self.cursor_x + x * self.scale, self.baseline_y + y * self.scale)
    }

    fn push_ring(&mut self, closed: bool) {
        if self.cur.len() >= 2 {
            self.rings.push(Polyline2 {
                points: std::mem::take(&mut self.cur),
                closed,
            });
        } else {
            self.cur.clear();
        }
    }
}

impl OutlineBuilder for RingBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push_ring(false);
        self.cur.push(self.map_pt(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push(self.map_pt(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = *self.cur.last().unwrap_or(&(self.cursor_x, self.baseline_y));
        let c = self.map_pt(x1, y1);
        let p = self.map_pt(x, y);
        let segs = self.segs.max(4);
        for i in 1..=segs {
            let t = i as f32 / segs as f32;
            let u = 1.0 - t;
            self.cur.push((
                u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p.0,
                u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p.1,
            ));
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = *self.cur.last().unwrap_or(&(self.cursor_x, self.baseline_y));
        let c1 = self.map_pt(x1, y1);
        let c2 = self.map_pt(x2, y2);
        let p = self.map_pt(x, y);
        let segs = self.segs.max(4);
        for i in 1..=segs {
            let t = i as f32 / segs as f32;
            let u = 1.0 - t;
            self.cur.push((
                u * u * u * p0.0
                    + 3.0 * u * u * t * c1.0
                    + 3.0 * u * t * t * c2.0
                    + t * t * t * p.0,
                u * u * u * p0.1
                    + 3.0 * u * u * t * c1.1
                    + 3.0 * u * t * t * c2.1
                    + t * t * t * p.1,
            ));
        }
    }

    fn close(&mut self) {
        self.push_ring(true);
    }
}

fn glyph_advance(family: &str, ch: char, font_size: f32) -> f32 {
    with_face(family, |face| {
        let upem = face.units_per_em() as f32;
        let gid = face.glyph_index(ch).unwrap_or(GlyphId(0));
        let adv = face.glyph_hor_advance(gid).unwrap_or(face.units_per_em()) as f32;
        adv * font_size / upem.max(1.0)
    })
    .unwrap_or(font_size * 0.5)
}

fn measure_width(text: &str, families: &[String], font_size: f32) -> f32 {
    let mut w = 0.0;
    for ch in text.chars() {
        let Some(family) = pick_family(families, ch) else {
            continue;
        };
        w += glyph_advance(&family, ch, font_size);
    }
    w
}

fn anchor_shift(anchor: &str, width: f32) -> f32 {
    match anchor {
        "middle" => -width / 2.0,
        "end" => -width,
        _ => 0.0,
    }
}

struct FontMetrics {
    upem: f32,
    ascent: f32,
    descent: f32,
    x_height: f32,
    math_center: Option<f32>,
}

fn face_metrics(face: &Face<'_>) -> FontMetrics {
    let upem = face.units_per_em() as f32;
    let ascent = face
        .typographic_ascender()
        .map(|v| v as f32)
        .unwrap_or_else(|| face.ascender() as f32);
    let mut descent = face
        .typographic_descender()
        .map(|v| v as f32)
        .unwrap_or_else(|| face.descender() as f32);
    if descent > 0.0 {
        descent = -descent;
    }
    let x_height = face
        .x_height()
        .filter(|v| *v > 0)
        .map(|v| v as f32)
        .unwrap_or(upem * 0.5);
    let math_center = face.glyph_index('\u{2212}').and_then(|gid| {
        if gid.0 == 0 {
            return None;
        }
        face.glyph_bounding_box(gid)
            .map(|bb| (bb.y_min as f32 + bb.y_max as f32) / 2.0)
    });
    FontMetrics {
        upem: upem.max(1.0),
        ascent,
        descent,
        x_height,
        math_center,
    }
}

fn baseline_offset_units(baseline: &str, metrics: &FontMetrics) -> f32 {
    match baseline {
        "text-before-edge" => metrics.ascent,
        "hanging" => metrics.upem * 0.6,
        "central" => (metrics.ascent + metrics.descent) / 2.0,
        "mathematical" => metrics.math_center.unwrap_or(metrics.x_height / 2.0),
        "middle" => metrics.x_height / 2.0,
        "ideographic" | "text-after-edge" => metrics.descent,
        _ => 0.0,
    }
}

fn resolved_baseline(raw: &str) -> &str {
    match raw.trim() {
        "" | "auto" | "alphabetic" => "alphabetic",
        "text-before-edge" | "hanging" | "central" | "mathematical" | "middle"
        | "ideographic" | "text-after-edge" => raw.trim(),
        other => {
            FONTS.with(|slot| {
                slot.borrow_mut().warnings.push(format!(
                    "dominant-baseline '{other}' is not an alignment point; using alphabetic"
                ));
            });
            "alphabetic"
        }
    }
}

/// Font and baseline warnings collected since the last `prepare_fonts`.
pub fn font_warnings() -> Vec<String> {
    FONTS.with(|slot| slot.borrow().warnings.clone())
}

fn layout_family(text: &str, families: &[String]) -> Option<String> {
    for ch in text.chars() {
        if ch == ' ' || ch == '\u{00a0}' {
            continue;
        }
        if let Some(family) = pick_family(families, ch) {
            return Some(family);
        }
    }
    if default_ready() {
        Some(DEFAULT_FONT_FAMILY.to_string())
    } else {
        None
    }
}

/// Alphabetic-baseline Y that places the chosen baseline on `y`.
fn draw_baseline_y(text: &str, families: &[String], font_size: f32, y: f32, baseline: &str) -> f32 {
    let Some(family) = layout_family(text, families) else {
        return y;
    };
    with_face(&family, |face| {
        let metrics = face_metrics(face);
        let offset = baseline_offset_units(baseline, &metrics) * font_size / metrics.upem;
        y - offset
    })
    .unwrap_or(y)
}

/// Closed glyph profiles in section-local XY (Y-up). One island per character.
pub fn layout_text_profiles(
    shape: &IndexMap<String, Value>,
    quality: PreviewQuality,
) -> Vec<Profile2D> {
    if !default_ready() {
        // Tests / callers that skip prepare_fonts still get the bundled face.
        let _ = prepare_fonts(&[], &IndexMap::new(), None);
    }
    let text = str_val(shape, "text");
    if text.is_empty() {
        return Vec::new();
    }
    let x = num(shape, "x", 0.0) as f32;
    let y = num(shape, "y", 0.0) as f32;
    let font_size = num(shape, "font-size", 16.0).max(1e-6) as f32;
    let families = parse_families(shape.get("font-family"));
    let anchor_raw = str_val(shape, "text-anchor");
    let anchor = {
        let a = anchor_raw.trim();
        if a.is_empty() {
            "start"
        } else {
            a
        }
    };
    let circle_segs = match quality {
        PreviewQuality::Fast => 32,
        PreviewQuality::Near => 64,
    };
    let curve_segs = (circle_segs / 4).max(4);
    let width = measure_width(text, &families, font_size);
    let mut cursor = x + anchor_shift(anchor, width);
    let baseline = resolved_baseline(str_val(shape, "dominant-baseline"));
    let baseline_y = draw_baseline_y(text, &families, font_size, y, baseline);
    let mut out = Vec::new();
    for ch in text.chars() {
        let Some(family) = pick_family(&families, ch) else {
            continue;
        };
        if ch == ' ' || ch == '\u{00a0}' {
            cursor += glyph_advance(&family, ch, font_size);
            continue;
        }
        let rings = with_face(&family, |face| {
            let gid = face.glyph_index(ch).unwrap_or(GlyphId(0));
            let upem = face.units_per_em() as f32;
            let mut builder = RingBuilder {
                rings: Vec::new(),
                cur: Vec::new(),
                scale: font_size / upem.max(1.0),
                cursor_x: cursor,
                baseline_y,
                segs: curve_segs,
            };
            face.outline_glyph(gid, &mut builder);
            builder.push_ring(false);
            builder.rings
        })
        .unwrap_or_default();
        let closed: Vec<Polyline2> = rings
            .into_iter()
            .map(|mut r| {
                r.closed = r.closed || r.points.len() >= 3;
                r
            })
            .collect();
        out.extend(classify_profiles_2d(&closed, FillRule::Nonzero));
        cursor += glyph_advance(&family, ch, font_size);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(text: &str) -> IndexMap<String, Value> {
        let mut m = IndexMap::new();
        m.insert("tag".into(), Value::String("text".into()));
        m.insert("text".into(), Value::String(text.into()));
        m.insert("font-size".into(), Value::Number(48.0));
        m
    }

    fn summarize(text: &str) -> (usize, usize, f32, f32) {
        let _ = prepare_fonts(&[], &IndexMap::new(), None);
        let profiles = layout_text_profiles(&shape(text), PreviewQuality::Fast);
        let holes: usize = profiles.iter().map(|p| p.holes.len()).sum();
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for p in &profiles {
            for &(x, y) in &p.outer.points {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        (profiles.len(), holes, max_x - min_x, max_y - min_y)
    }

    #[test]
    fn outlines_a_8_zhong() {
        let (islands_a, holes_a, w_a, h_a) = summarize("A");
        let (islands_8, holes_8, w_8, h_8) = summarize("8");
        let (islands_z, holes_z, w_z, h_z) = summarize("中");
        assert_eq!(islands_a, 1, "A islands");
        assert!(holes_a >= 1, "A holes {holes_a}");
        assert_eq!(islands_8, 1, "8 islands");
        assert!(holes_8 >= 2, "8 holes {holes_8}");
        assert_eq!(islands_z, 1, "中 islands");
        assert!(holes_z >= 1, "中 holes {holes_z}");
        let (islands_hui, holes_hui, w_hui, h_hui) = summarize("回");
        assert_eq!(islands_hui, 2, "回 islands");
        assert!(holes_hui >= 2, "回 holes {holes_hui}");
        assert!(w_hui > 1.0 && h_hui > 1.0);
        assert!(w_a > 1.0 && h_a > 1.0);
        assert!(w_8 > 1.0 && h_8 > 1.0);
        assert!(w_z > 1.0 && h_z > 1.0);
    }

    #[test]
    fn dominant_baseline_moves_the_glyph() {
        let _ = prepare_fonts(&[], &IndexMap::new(), None);
        let max_y = |baseline: &str| {
            let mut shape = shape("A");
            shape.insert(
                "dominant-baseline".into(),
                Value::String(baseline.into()),
            );
            let profiles = layout_text_profiles(&shape, PreviewQuality::Fast);
            profiles
                .iter()
                .flat_map(|p| p.outer.points.iter().map(|pt| pt.1))
                .fold(f32::NEG_INFINITY, f32::max)
        };
        let alphabetic = max_y("alphabetic");
        let before = max_y("text-before-edge");
        let hanging = max_y("hanging");
        let central = max_y("central");
        let mathematical = max_y("mathematical");
        let middle = max_y("middle");
        let after = max_y("text-after-edge");
        assert!(alphabetic > 1.0, "alphabetic max {alphabetic}");
        assert!(
            before < alphabetic - 1.0,
            "before {before} alphabetic {alphabetic}"
        );
        assert!(hanging < alphabetic - 1.0, "hanging {hanging}");
        assert!(central > hanging, "central {central} hanging {hanging}");
        assert!(central < alphabetic, "central {central}");
        assert!(
            mathematical > central && middle > mathematical && middle < alphabetic,
            "math {mathematical} middle {middle}"
        );
        assert!(after > alphabetic, "after {after} alphabetic {alphabetic}");
        let auto = max_y("auto");
        let ideographic = max_y("ideographic");
        assert!(
            (auto - alphabetic).abs() < 1e-3,
            "auto {auto} alphabetic {alphabetic}"
        );
        assert!(
            (ideographic - after).abs() < 1e-3,
            "ideographic {ideographic} after {after}"
        );
    }

    #[test]
    fn unknown_baseline_warns_and_text_anchor_shifts() {
        let _ = prepare_fonts(&[], &IndexMap::new(), None);
        let mut bad = shape("A");
        bad.insert(
            "dominant-baseline".into(),
            Value::String("use-script".into()),
        );
        let _ = layout_text_profiles(&bad, PreviewQuality::Fast);
        assert!(
            font_warnings()
                .iter()
                .any(|w| w.contains("use-script") && w.contains("alphabetic")),
            "{:?}",
            font_warnings()
        );

        let min_x = |anchor: &str| {
            let mut shape = shape("AB");
            shape.insert("text-anchor".into(), Value::String(anchor.into()));
            layout_text_profiles(&shape, PreviewQuality::Fast)
                .iter()
                .flat_map(|p| p.outer.points.iter().map(|pt| pt.0))
                .fold(f32::INFINITY, f32::min)
        };
        let start = min_x("start");
        let middle = min_x(" middle ");
        let end = min_x("end");
        assert!(start > -1.0, "start {start}");
        assert!(middle < -1.0, "middle {middle}");
        assert!(end < middle, "end {end} middle {middle}");
    }
}
