use indexmap::IndexMap;
use svg3dx_core::{MaterialDesc, Value};

const DEFAULT_FILL: [f32; 4] = [0.53, 0.67, 0.8, 1.0];

#[derive(Debug, Clone, Copy)]
pub struct Appearance {
    pub color: [f32; 4],
    pub metalness: f32,
    pub roughness: f32,
}

pub struct MaterialLibrary {
    custom: IndexMap<String, MaterialDesc>,
}

impl MaterialLibrary {
    pub fn from_descs(materials: &[MaterialDesc]) -> Self {
        let mut custom = IndexMap::new();
        for m in materials {
            custom.insert(m.id.clone(), m.clone());
        }
        Self { custom }
    }

    pub fn resolve(&self, styles: &IndexMap<String, Value>) -> Appearance {
        let fill = parse_rgba(styles.get("fill"), DEFAULT_FILL);
        let opacity = styles
            .get("opacity")
            .and_then(|v| v.as_number())
            .unwrap_or(1.0) as f32;
        let mat_ref = styles
            .get("--material")
            .map(value_as_string)
            .unwrap_or_else(|| "default".into());
        let (mat_color, metalness, roughness) = self.material_props(&mat_ref);
        Appearance {
            color: [
                (fill[0] * mat_color[0]).clamp(0.0, 1.0),
                (fill[1] * mat_color[1]).clamp(0.0, 1.0),
                (fill[2] * mat_color[2]).clamp(0.0, 1.0),
                (fill[3] * mat_color[3] * opacity).clamp(0.0, 1.0),
            ],
            metalness,
            roughness,
        }
    }

    fn material_props(&self, refer: &str) -> ([f32; 4], f32, f32) {
        let id = parse_material_ref(refer);
        if let Some(m) = self.custom.get(&id) {
            return (
                [
                    m.color[0] as f32,
                    m.color[1] as f32,
                    m.color[2] as f32,
                    m.color[3] as f32,
                ],
                m.metalness as f32,
                m.roughness as f32,
            );
        }
        match id.as_str() {
            "steel" => ([0.56, 0.57, 0.58, 1.0], 1.0, 0.35),
            "stainless" => ([0.7, 0.7, 0.72, 1.0], 1.0, 0.25),
            "aluminum" => ([0.91, 0.92, 0.92, 1.0], 1.0, 0.3),
            "copper" => ([0.95, 0.64, 0.54, 1.0], 1.0, 0.35),
            "brass" => ([0.88, 0.78, 0.45, 1.0], 1.0, 0.3),
            "plastic" => ([0.85, 0.85, 0.85, 1.0], 0.0, 0.45),
            "rubber" => ([0.15, 0.15, 0.15, 1.0], 0.0, 0.85),
            "concrete" => ([0.55, 0.55, 0.52, 1.0], 0.0, 0.9),
            "glass" => ([0.9, 0.95, 1.0, 0.25], 0.0, 0.05),
            "wood" => ([0.55, 0.35, 0.18, 1.0], 0.0, 0.75),
            _ => ([1.0, 1.0, 1.0, 1.0], 0.0, 0.6),
        }
    }
}

fn parse_material_ref(refer: &str) -> String {
    let s = refer.trim();
    if let Some(rest) = s.strip_prefix("url(") {
        let inner = rest.trim_end_matches(')').trim();
        return inner.trim_start_matches('#').to_string();
    }
    s.to_string()
}

fn value_as_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => format!("{other:?}"),
    }
}

pub fn parse_rgba(value: Option<&Value>, fallback: [f32; 4]) -> [f32; 4] {
    let Some(value) = value else {
        return fallback;
    };
    match value {
        Value::Number(n) => {
            let n = *n as f32;
            [n, n, n, 1.0]
        }
        Value::Vector(v) if v.len() >= 4 => {
            [v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32]
        }
        Value::Vector(v) if v.len() == 3 => [v[0] as f32, v[1] as f32, v[2] as f32, 1.0],
        Value::String(s) => {
            let parts: Vec<f32> = s
                .split_whitespace()
                .filter_map(|p| p.parse().ok())
                .collect();
            if parts.len() >= 4 {
                [parts[0], parts[1], parts[2], parts[3]]
            } else if parts.len() == 3 {
                [parts[0], parts[1], parts[2], 1.0]
            } else {
                fallback
            }
        }
        _ => fallback,
    }
}
