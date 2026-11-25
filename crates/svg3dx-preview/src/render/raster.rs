use crate::math::Vec3;
use crate::mesh::MeshScene;
use crate::render::camera::{Camera, DEFAULT_EYE_OFFSET};

pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    depth: Vec<f32>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32, background: [u8; 4]) -> Self {
        let n = (width * height) as usize;
        let mut rgba = vec![0u8; n * 4];
        for px in rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&background);
        }
        Self {
            width,
            height,
            rgba,
            depth: vec![1.0; n],
        }
    }
}

/// Rasterize with box-filter supersampling (`ssaa` = 1 disables AA).
pub fn rasterize_scene(
    scene: &MeshScene,
    camera: &Camera,
    width: u32,
    height: u32,
    background: [u8; 4],
    ssaa: u32,
) -> Framebuffer {
    let aa = ssaa.max(1);
    let hi = rasterize_raw(scene, camera, width * aa, height * aa, background, aa as f32);
    if aa == 1 {
        hi
    } else {
        downsample_box(&hi, width, height)
    }
}

fn rasterize_raw(
    scene: &MeshScene,
    camera: &Camera,
    width: u32,
    height: u32,
    background: [u8; 4],
    aa_scale: f32,
) -> Framebuffer {
    let mut fb = Framebuffer::new(width, height, background);

    // Viewer-like lights (world space): key from eye, fill opposite X/Y, soft hemi.
    let key_dir = DEFAULT_EYE_OFFSET.normalize();
    let fill_dir = Vec3::new(-key_dir.x, -key_dir.y, key_dir.z).normalize();
    let view_dir = key_dir; // ortho: toward camera ≈ eye_dir

    for mesh in &scene.meshes {
        let base_rgb = [mesh.color[0], mesh.color[1], mesh.color[2]];
        let alpha = mesh.color[3].clamp(0.0, 1.0);
        let metal = mesh.metalness;
        let rough = mesh.roughness;
        for tri in mesh.indices.as_chunks::<3>().0 {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            if i0 >= mesh.positions.len()
                || i1 >= mesh.positions.len()
                || i2 >= mesh.positions.len()
            {
                continue;
            }
            let p0 = mesh.positions[i0];
            let p1 = mesh.positions[i1];
            let p2 = mesh.positions[i2];
            let n0 = mesh.normals.get(i0).copied().unwrap_or(Vec3::Y);
            let n1 = mesh.normals.get(i1).copied().unwrap_or(n0);
            let n2 = mesh.normals.get(i2).copied().unwrap_or(n0);
            let c0 = mesh.colors.get(i0).copied().unwrap_or(base_rgb);
            let c1 = mesh.colors.get(i1).copied().unwrap_or(base_rgb);
            let c2 = mesh.colors.get(i2).copied().unwrap_or(base_rgb);

            let v0 = camera.project(p0);
            let v1 = camera.project(p1);
            let v2 = camera.project(p2);
            // Behind-camera sentinel is z=2 — drop whole tri (partial verts cause fake clips).
            if v0.z > 1.5 || v1.z > 1.5 || v2.z > 1.5 {
                continue;
            }
            // Cheap NDC frustum reject (all verts outside the same plane).
            if (v0.x < -1.0 && v1.x < -1.0 && v2.x < -1.0)
                || (v0.x > 1.0 && v1.x > 1.0 && v2.x > 1.0)
                || (v0.y < -1.0 && v1.y < -1.0 && v2.y < -1.0)
                || (v0.y > 1.0 && v1.y > 1.0 && v2.y > 1.0)
            {
                continue;
            }

            // Viewer MeshStandardMaterial DoubleSide: flip when the *triangle*
            // is back-facing (geometric), not when the interpolated shading
            // normal points away — the latter puts a dark seam on bends.
            let geo = p1.sub(p0).cross(p2.sub(p0));
            let back_facing = geo.dot(view_dir) < 0.0;
            draw_triangle(
                &mut fb,
                [v0, v1, v2],
                [n0, n1, n2],
                [c0, c1, c2],
                alpha,
                metal,
                rough,
                key_dir,
                fill_dir,
                view_dir,
                true,
                back_facing,
            );
        }
    }

    // Curves: screen-space strokes (viewer THREE.Line), not tubes.
    // width_px is in final output pixels; this buffer is SSAA-scaled.
    for line in &scene.lines {
        if line.points.len() < 2 {
            continue;
        }
        let rgb = [line.color[0], line.color[1], line.color[2]];
        let alpha = line.color[3].clamp(0.0, 1.0);
        let half_w = (line.width_px.max(0.75) * 0.5 * aa_scale).max(0.75);
        for w in line.points.windows(2) {
            let a = camera.project(w[0]);
            let b = camera.project(w[1]);
            if a.z > 1.0 && b.z > 1.0 {
                continue;
            }
            if a.z < 0.0 && b.z < 0.0 {
                continue;
            }
            draw_thick_line(&mut fb, a, b, rgb, alpha, half_w);
        }
    }
    fb
}

fn ndc_to_screen(v: Vec3, w: f32, h: f32) -> (f32, f32, f32) {
    (
        (v.x * 0.5 + 0.5) * w,
        (1.0 - (v.y * 0.5 + 0.5)) * h,
        v.z,
    )
}

fn draw_thick_line(
    fb: &mut Framebuffer,
    a: Vec3,
    b: Vec3,
    rgb: [f32; 3],
    alpha: f32,
    half_w: f32,
) {
    let w = fb.width as f32;
    let h = fb.height as f32;
    let (x0, y0, z0) = ndc_to_screen(a, w, h);
    let (x1, y1, z1) = ndc_to_screen(b, w, h);
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-4 {
        return;
    }
    let nx = -dy / len;
    let ny = dx / len;
    // Quad around the segment (AA soft edge via coverage).
    let pad = half_w + 1.0;
    let qx0 = x0 + nx * pad;
    let qy0 = y0 + ny * pad;
    let qx1 = x0 - nx * pad;
    let qy1 = y0 - ny * pad;
    let qx2 = x1 - nx * pad;
    let qy2 = y1 - ny * pad;
    let qx3 = x1 + nx * pad;
    let qy3 = y1 + ny * pad;

    let min_x = qx0.min(qx1).min(qx2).min(qx3).floor().max(0.0) as i32;
    let max_x = qx0
        .max(qx1)
        .max(qx2)
        .max(qx3)
        .ceil()
        .min(w - 1.0) as i32;
    let min_y = qy0.min(qy1).min(qy2).min(qy3).floor().max(0.0) as i32;
    let max_y = qy0
        .max(qy1)
        .max(qy2)
        .max(qy3)
        .ceil()
        .min(h - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let inv_len = 1.0 / len;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let vx = px - x0;
            let vy = py - y0;
            let t = (vx * dx + vy * dy) * inv_len * inv_len;
            if !(0.0..=1.0).contains(&t) {
                // Caps: round ends
                let d0 = (vx * vx + vy * vy).sqrt();
                let d1 = (px - x1).hypot(py - y1);
                let d = d0.min(d1);
                if d > half_w + 0.75 {
                    continue;
                }
                let cover = (1.0 - ((d - half_w).max(0.0))).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let z = if d0 <= d1 { z0 } else { z1 };
                plot_line_pixel(fb, x, y, z, rgb, alpha * cover);
                continue;
            }
            let cx = x0 + dx * t;
            let cy = y0 + dy * t;
            let dist = (px - cx).hypot(py - cy);
            if dist > half_w + 0.75 {
                continue;
            }
            let cover = (1.0 - ((dist - half_w).max(0.0))).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let z = z0 + (z1 - z0) * t;
            plot_line_pixel(fb, x, y, z, rgb, alpha * cover);
        }
    }
}

fn plot_line_pixel(
    fb: &mut Framebuffer,
    x: i32,
    y: i32,
    z: f32,
    rgb: [f32; 3],
    alpha: f32,
) {
    if !(0.0..=1.0).contains(&z) {
        return;
    }
    let idx = (y as u32 * fb.width + x as u32) as usize;
    // Bias toward camera so coplanar curve-on-face stays visible.
    let z_bias = (z - 2e-4).clamp(0.0, 1.0);
    if z_bias > fb.depth[idx] {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let dst = &mut fb.rgba[idx * 4..idx * 4 + 4];
    let r = (rgb[0] * 255.0).clamp(0.0, 255.0);
    let g = (rgb[1] * 255.0).clamp(0.0, 255.0);
    let b = (rgb[2] * 255.0).clamp(0.0, 255.0);
    dst[0] = (r * a + dst[0] as f32 * (1.0 - a)).round() as u8;
    dst[1] = (g * a + dst[1] as f32 * (1.0 - a)).round() as u8;
    dst[2] = (b * a + dst[2] as f32 * (1.0 - a)).round() as u8;
    dst[3] = 255;
    if a > 0.7 {
        fb.depth[idx] = z_bias;
    }
}

fn downsample_box(src: &Framebuffer, width: u32, height: u32) -> Framebuffer {
    let sx = src.width / width;
    let sy = src.height / height;
    let samples = (sx * sy) as f32;
    let mut out = Framebuffer::new(width, height, [0, 0, 0, 255]);
    for y in 0..height {
        for x in 0..width {
            let mut r = 0.0f32;
            let mut g = 0.0f32;
            let mut b = 0.0f32;
            let mut a = 0.0f32;
            for j in 0..sy {
                for i in 0..sx {
                    let ix = (x * sx + i) as usize;
                    let iy = (y * sy + j) as usize;
                    let idx = (iy * src.width as usize + ix) * 4;
                    r += src.rgba[idx] as f32;
                    g += src.rgba[idx + 1] as f32;
                    b += src.rgba[idx + 2] as f32;
                    a += src.rgba[idx + 3] as f32;
                }
            }
            let o = ((y * width + x) * 4) as usize;
            out.rgba[o] = (r / samples).round().clamp(0.0, 255.0) as u8;
            out.rgba[o + 1] = (g / samples).round().clamp(0.0, 255.0) as u8;
            out.rgba[o + 2] = (b / samples).round().clamp(0.0, 255.0) as u8;
            out.rgba[o + 3] = (a / samples).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn draw_triangle(
    fb: &mut Framebuffer,
    ndc: [Vec3; 3],
    normals: [Vec3; 3],
    colors: [[f32; 3]; 3],
    alpha: f32,
    metalness: f32,
    roughness: f32,
    key_dir: Vec3,
    fill_dir: Vec3,
    view_dir: Vec3,
    two_sided: bool,
    back_facing: bool,
) {
    let w = fb.width as f32;
    let h = fb.height as f32;
    let to_screen = |v: Vec3| -> (f32, f32, f32) {
        (
            (v.x * 0.5 + 0.5) * w,
            (1.0 - (v.y * 0.5 + 0.5)) * h,
            v.z,
        )
    };
    let (x0, y0, z0) = to_screen(ndc[0]);
    let (x1, y1, z1) = to_screen(ndc[1]);
    let (x2, y2, z2) = to_screen(ndc[2]);

    let min_x = x0.min(x1).min(x2).floor().max(0.0) as i32;
    let max_x = x0.max(x1).max(x2).ceil().min(w - 1.0) as i32;
    let min_y = y0.min(y1).min(y2).floor().max(0.0) as i32;
    let max_y = y0.max(y1).max(y2).ceil().min(h - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
    if area.abs() < 1e-8 {
        return;
    }
    let inv_area = 1.0 / area;
    let shininess = (2.0 + (1.0 - roughness) * (1.0 - roughness) * 120.0).max(4.0);

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let w0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) * inv_area;
            let w1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            // Clamp instead of discarding — near/far must not slice solids.
            let z = (w0 * z0 + w1 * z1 + w2 * z2).clamp(0.0, 0.999_999);
            let idx = (y as u32 * fb.width + x as u32) as usize;
            if z >= fb.depth[idx] {
                continue;
            }

            let mut n = normals[0]
                .scale(w0)
                .add(normals[1].scale(w1))
                .add(normals[2].scale(w2))
                .normalize();
            // Three.js DOUBLE_SIDED: flip shading normal on geometrically back faces.
            if two_sided && back_facing {
                n = n.scale(-1.0);
            }

            let ndl_key = n.dot(key_dir).max(0.0);
            let ndl_fill = n.dot(fill_dir).max(0.0);
            let hemi = 0.5 + 0.5 * n.z;
            // Slightly stronger contrast so faces read clearly (viewer-ish key/fill/hemi).
            let ambient = 0.22 + 0.20 * hemi;
            let diffuse = ambient + ndl_key * 1.05 + ndl_fill * 0.38;

            let half = key_dir.add(view_dir).normalize();
            let spec = n.dot(half).max(0.0).powf(shininess)
                * (0.08 + 0.55 * metalness)
                * (1.05 - roughness * 0.7);

            let base_r = colors[0][0] * w0 + colors[1][0] * w1 + colors[2][0] * w2;
            let base_g = colors[0][1] * w0 + colors[1][1] * w1 + colors[2][1] * w2;
            let base_b = colors[0][2] * w0 + colors[1][2] * w1 + colors[2][2] * w2;

            // Metals tint specular toward base color
            let spec_r = spec * (metalness * base_r + (1.0 - metalness));
            let spec_g = spec * (metalness * base_g + (1.0 - metalness));
            let spec_b = spec * (metalness * base_b + (1.0 - metalness));

            let r = (base_r * diffuse + spec_r).clamp(0.0, 1.0);
            let g = (base_g * diffuse + spec_g).clamp(0.0, 1.0);
            let b = (base_b * diffuse + spec_b).clamp(0.0, 1.0);

            let dst = &mut fb.rgba[idx * 4..idx * 4 + 4];
            if alpha >= 0.999 {
                dst[0] = (r * 255.0).round() as u8;
                dst[1] = (g * 255.0).round() as u8;
                dst[2] = (b * 255.0).round() as u8;
                dst[3] = 255;
                fb.depth[idx] = z;
            } else {
                let a = alpha;
                dst[0] = ((r * a * 255.0) + dst[0] as f32 * (1.0 - a)).round() as u8;
                dst[1] = ((g * a * 255.0) + dst[1] as f32 * (1.0 - a)).round() as u8;
                dst[2] = ((b * a * 255.0) + dst[2] as f32 * (1.0 - a)).round() as u8;
                dst[3] = 255;
                if a > 0.85 {
                    fb.depth[idx] = z;
                }
            }
        }
    }
}
