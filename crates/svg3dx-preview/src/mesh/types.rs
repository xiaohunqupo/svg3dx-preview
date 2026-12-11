use crate::math::{Aabb, Mat4, Vec3};

#[derive(Debug, Clone)]
pub struct TriangleMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// Per-vertex RGB 0–1 (length = positions.len() or empty → use `color`).
    pub colors: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub color: [f32; 4],
    pub metalness: f32,
    pub roughness: f32,
}

impl TriangleMesh {
    pub fn empty(color: [f32; 4]) -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
            color,
            metalness: 0.0,
            roughness: 0.6,
        }
    }

    pub fn with_material(mut self, metalness: f32, roughness: f32) -> Self {
        self.metalness = metalness.clamp(0.0, 1.0);
        self.roughness = roughness.clamp(0.04, 1.0);
        self
    }

    pub fn aabb(&self) -> Aabb {
        let mut bb = Aabb::empty();
        for p in &self.positions {
            bb.expand_point(*p);
        }
        bb
    }

    pub fn transform(&mut self, xf: Mat4) {
        for p in &mut self.positions {
            *p = xf.transform_point(*p);
        }
        for n in &mut self.normals {
            *n = xf.transform_normal(*n);
        }
    }

    pub fn append(&mut self, other: &TriangleMesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        if !other.colors.is_empty() {
            if self.colors.is_empty() && !self.positions.is_empty() {
                let rgb = [self.color[0], self.color[1], self.color[2]];
                self.colors = vec![rgb; self.positions.len() - other.positions.len()];
            }
            self.colors.extend_from_slice(&other.colors);
        } else if !self.colors.is_empty() {
            let rgb = [other.color[0], other.color[1], other.color[2]];
            self.colors
                .extend(std::iter::repeat_n(rgb, other.positions.len()));
        }
        self.indices
            .extend(other.indices.iter().map(|i| i + base));
    }

    pub fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, n: Vec3) {
        self.push_tri_vn(a, b, c, n, n, n);
    }

    pub fn push_tri_vn(&mut self, a: Vec3, b: Vec3, c: Vec3, na: Vec3, nb: Vec3, nc: Vec3) {
        let i = self.positions.len() as u32;
        self.positions.extend_from_slice(&[a, b, c]);
        self.normals.extend_from_slice(&[na, nb, nc]);
        self.indices.extend_from_slice(&[i, i + 1, i + 2]);
    }

    pub fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
        let n = b.sub(a).cross(c.sub(a)).normalize();
        if n.length() < 1e-12 {
            return;
        }
        self.push_tri(a, b, c, n);
        self.push_tri(a, c, d, n);
    }
}

/// Polyline drawn as a screen-space stroke (viewer `THREE.Line`, not a tube).
#[derive(Debug, Clone)]
pub struct LineStrip {
    pub points: Vec<Vec3>,
    pub color: [f32; 4],
    /// Stroke width in output pixels (scaled by SSAA in the rasterizer).
    pub width_px: f32,
}

impl LineStrip {
    pub fn transform(&mut self, xf: Mat4) {
        for p in &mut self.points {
            *p = xf.transform_point(*p);
        }
    }

    pub fn aabb(&self) -> Aabb {
        let mut bb = Aabb::empty();
        for p in &self.points {
            bb.expand_point(*p);
        }
        bb
    }
}

#[derive(Debug, Clone, Default)]
pub struct MeshScene {
    pub meshes: Vec<TriangleMesh>,
    pub lines: Vec<LineStrip>,
    /// Meshing-time notes (ignored maps, glTF load failures, …).
    pub warnings: Vec<String>,
}

impl MeshScene {
    pub fn aabb(&self) -> Aabb {
        let mut bb = Aabb::empty();
        for m in &self.meshes {
            bb.expand_aabb(m.aabb());
        }
        for l in &self.lines {
            bb.expand_aabb(l.aabb());
        }
        if bb.is_empty() {
            bb.expand_point(Vec3::new(-0.5, -0.5, -0.5));
            bb.expand_point(Vec3::new(0.5, 0.5, 0.5));
        }
        bb
    }
}
