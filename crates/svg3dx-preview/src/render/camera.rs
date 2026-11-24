use crate::math::{Aabb, Mat4, Vec3};

/// Matches svg3dx-viewer `DEFAULT_VIEW_DIR` (−1,+1,−1) / `DEFAULT_EYE_OFFSET` (+1,−1,+1).
pub const DEFAULT_EYE_OFFSET: Vec3 = Vec3 {
    x: 1.0,
    y: -1.0,
    z: 1.0,
};

/// Matches svg3dx-viewer `PerspectiveCamera` FOV (degrees, vertical).
pub const DEFAULT_FOV_DEG: f32 = 50.0;

#[derive(Debug, Clone)]
pub struct Camera {
    pub view: Mat4,
    pub eye: Vec3,
    pub target: Vec3,
    /// World-space direction from target toward the camera (normalized).
    pub eye_dir: Vec3,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    /// Vertical FOV in radians (perspective).
    pub fov_y: f32,
}

impl Camera {
    /// Perspective camera fitted to scene AABB (viewer iso + FOV 50°).
    pub fn fit_isometric(aabb: Aabb, aspect: f32) -> Self {
        let center = aabb.center();
        let size = aabb.size();
        // Sphere covering the AABB — same approach as viewer `fitCamera`.
        let radius = (size.x * size.x + size.y * size.y + size.z * size.z)
            .sqrt()
            .max(1e-3)
            * 0.5;
        let eye_dir = DEFAULT_EYE_OFFSET.normalize();
        let fov_y = DEFAULT_FOV_DEG.to_radians();
        let aspect = aspect.max(1e-4);
        let fit_h = radius / (fov_y * 0.5).tan();
        let fit_w = radius / ((fov_y * 0.5).tan() * aspect);
        // Farther than viewer (1.35) so the whole AABB stays clear of the near plane.
        let mut dist = fit_h.max(fit_w) * 2.0;
        let mut eye = center.add(eye_dir.scale(dist));
        let mut view = look_at(eye, center, Vec3::Z);

        // Pull back until every AABB corner is comfortably in front of the eye.
        for _ in 0..8 {
            let (z_min, _) = corner_depths(aabb, view);
            if z_min.is_finite() && z_min >= dist * 0.2 {
                break;
            }
            dist *= 1.35;
            eye = center.add(eye_dir.scale(dist));
            view = look_at(eye, center, Vec3::Z);
        }
        let (z_min, z_max) = corner_depths(aabb, view);
        let z_min = if z_min.is_finite() {
            z_min
        } else {
            dist * 0.5
        };
        let z_max = if z_max.is_finite() {
            z_max
        } else {
            dist * 1.5
        };

        // Viewer: near = max(0.1, dist/100), far = dist*100 — keep near ≪ closest corner.
        let near = (dist / 200.0)
            .max(0.01)
            .min((z_min * 0.25).max(1e-3));
        let far = (dist * 200.0).max(z_max * 8.0).max(near * 1000.0);

        Self {
            view,
            eye,
            target: center,
            eye_dir,
            aspect,
            near,
            far,
            fov_y,
        }
    }

    /// World → NDC: x,y in ≈[-1,1], z in [0,1] (perspective depth).
    pub fn project(&self, p: Vec3) -> Vec3 {
        let v = self.view.transform_point(p);
        // look_at: +Z points eye←target, so points in front of the camera have v.z < 0.
        let depth = -v.z;
        // Only discard geometry behind the eye (not merely closer than `near`).
        if depth <= 0.0 {
            return Vec3::new(0.0, 0.0, 2.0);
        }
        let half_h = (self.fov_y * 0.5).tan() * depth;
        let half_w = half_h * self.aspect;
        Vec3 {
            x: v.x / half_w.max(1e-12),
            y: v.y / half_h.max(1e-12),
            z: ((depth - self.near) / (self.far - self.near).max(1e-6)).clamp(0.0, 1.0),
        }
    }
}

fn corner_depths(aabb: Aabb, view: Mat4) -> (f32, f32) {
    let mut z_min = f32::INFINITY;
    let mut z_max = f32::NEG_INFINITY;
    for c in aabb.corners() {
        let d = -view.transform_point(c).z;
        z_min = z_min.min(d);
        z_max = z_max.max(d);
    }
    (z_min, z_max)
}

fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let mut z = eye.sub(target);
    if z.length() < 1e-12 {
        z = Vec3::Z;
    } else {
        z = z.normalize();
    }
    let mut x = up.cross(z);
    if x.length() < 1e-12 {
        x = Vec3::X.cross(z);
    }
    x = x.normalize();
    let y = z.cross(x).normalize();
    // Stored so transform_point computes (x·(p−eye), y·(p−eye), z·(p−eye)).
    Mat4 {
        m: [
            x.x, y.x, z.x, //
            x.y, y.y, z.y, //
            x.z, y.z, z.z, //
            -x.dot(eye),
            -y.dot(eye),
            -z.dot(eye),
        ],
    }
}
