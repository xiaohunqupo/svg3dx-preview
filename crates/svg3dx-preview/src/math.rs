//! Small vec/mat helpers for meshing and rasterization.

#![allow(clippy::should_implement_trait)]

use svg3dx_core::geometry::Mat4x3;

#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const X: Self = Self {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    pub const Y: Self = Self {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    pub const Z: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn from_f64(v: &[f64]) -> Self {
        Self {
            x: *v.first().unwrap_or(&0.0) as f32,
            y: *v.get(1).unwrap_or(&0.0) as f32,
            z: *v.get(2).unwrap_or(&0.0) as f32,
        }
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    pub fn normalize(self) -> Self {
        let len = self.length();
        if len < 1e-12 {
            Self::ZERO
        } else {
            Self {
                x: self.x / len,
                y: self.y / len,
                z: self.z / len,
            }
        }
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self {
            x: self.y * o.z - self.z * o.y,
            y: self.z * o.x - self.x * o.z,
            z: self.x * o.y - self.y * o.x,
        }
    }

    pub fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
            z: self.z + o.z,
        }
    }

    pub fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
            z: self.z - o.z,
        }
    }

    pub fn scale(self, s: f32) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn lerp(self, o: Self, t: f32) -> Self {
        self.scale(1.0 - t).add(o.scale(t))
    }
}

/// Column-major Mat4x3 layout matching svg3dx-core / viewer:
/// columns (a,b,c), (d,e,f), (g,h,i), (tx,ty,tz).
#[derive(Debug, Clone, Copy)]
pub struct Mat4 {
    pub m: [f32; 12],
}

impl Mat4 {
    pub fn identity() -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        }
    }

    pub fn from_core(m: &Mat4x3) -> Self {
        let mut out = [0.0f32; 12];
        for i in 0..12 {
            out[i] = m.m[i] as f32;
        }
        Self { m: out }
    }

    pub fn mul(self, other: Self) -> Self {
        let a = &self.m;
        let b = &other.m;
        Self {
            m: [
                a[0] * b[0] + a[3] * b[1] + a[6] * b[2],
                a[1] * b[0] + a[4] * b[1] + a[7] * b[2],
                a[2] * b[0] + a[5] * b[1] + a[8] * b[2],
                a[0] * b[3] + a[3] * b[4] + a[6] * b[5],
                a[1] * b[3] + a[4] * b[4] + a[7] * b[5],
                a[2] * b[3] + a[5] * b[4] + a[8] * b[5],
                a[0] * b[6] + a[3] * b[7] + a[6] * b[8],
                a[1] * b[6] + a[4] * b[7] + a[7] * b[8],
                a[2] * b[6] + a[5] * b[7] + a[8] * b[8],
                a[0] * b[9] + a[3] * b[10] + a[6] * b[11] + a[9],
                a[1] * b[9] + a[4] * b[10] + a[7] * b[11] + a[10],
                a[2] * b[9] + a[5] * b[10] + a[8] * b[11] + a[11],
            ],
        }
    }

    pub fn transform_point(self, p: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3 {
            x: m[0] * p.x + m[3] * p.y + m[6] * p.z + m[9],
            y: m[1] * p.x + m[4] * p.y + m[7] * p.z + m[10],
            z: m[2] * p.x + m[5] * p.y + m[8] * p.z + m[11],
        }
    }

    pub fn transform_normal(self, n: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3 {
            x: m[0] * n.x + m[3] * n.y + m[6] * n.z,
            y: m[1] * n.x + m[4] * n.y + m[7] * n.z,
            z: m[2] * n.x + m[5] * n.y + m[8] * n.z,
        }
        .normalize()
    }

    pub fn from_translation(t: Vec3) -> Self {
        let mut m = Self::identity();
        m.m[9] = t.x;
        m.m[10] = t.y;
        m.m[11] = t.z;
        m
    }

    /// Basis matrix with columns = x,y,z axes and translation `t`.
    pub fn from_basis(x: Vec3, y: Vec3, z: Vec3, t: Vec3) -> Self {
        Self {
            m: [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, t.x, t.y, t.z],
        }
    }

    /// Quaternion (x,y,z,w) + translation compose (scale = 1).
    pub fn from_quat_trans(qx: f32, qy: f32, qz: f32, qw: f32, t: Vec3) -> Self {
        let x2 = qx + qx;
        let y2 = qy + qy;
        let z2 = qz + qz;
        let xx = qx * x2;
        let xy = qx * y2;
        let xz = qx * z2;
        let yy = qy * y2;
        let yz = qy * z2;
        let zz = qz * z2;
        let wx = qw * x2;
        let wy = qw * y2;
        let wz = qw * z2;
        Self {
            m: [
                1.0 - (yy + zz),
                xy + wz,
                xz - wy,
                xy - wz,
                1.0 - (xx + zz),
                yz + wx,
                xz + wy,
                yz - wx,
                1.0 - (xx + yy),
                t.x,
                t.y,
                t.z,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn empty() -> Self {
        Self {
            min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
            max: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
        }
    }

    pub fn is_empty(self) -> bool {
        !self.min.x.is_finite()
            || !self.min.y.is_finite()
            || !self.min.z.is_finite()
            || self.max.x < self.min.x
    }

    pub fn expand_point(&mut self, p: Vec3) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.min.z = self.min.z.min(p.z);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
        self.max.z = self.max.z.max(p.z);
    }

    pub fn expand_aabb(&mut self, other: Self) {
        if other.is_empty() {
            return;
        }
        self.expand_point(other.min);
        self.expand_point(other.max);
    }

    pub fn center(self) -> Vec3 {
        self.min.lerp(self.max, 0.5)
    }

    pub fn size(self) -> Vec3 {
        self.max.sub(self.min)
    }

    pub fn max_extent(self) -> f32 {
        let s = self.size();
        s.x.max(s.y).max(s.z).max(1e-3)
    }

    /// Eight corners of the AABB (empty → none).
    pub fn corners(self) -> [Vec3; 8] {
        let (mn, mx) = (self.min, self.max);
        [
            Vec3::new(mn.x, mn.y, mn.z),
            Vec3::new(mx.x, mn.y, mn.z),
            Vec3::new(mn.x, mx.y, mn.z),
            Vec3::new(mx.x, mx.y, mn.z),
            Vec3::new(mn.x, mn.y, mx.z),
            Vec3::new(mx.x, mn.y, mx.z),
            Vec3::new(mn.x, mx.y, mx.z),
            Vec3::new(mx.x, mx.y, mx.z),
        ]
    }
}
