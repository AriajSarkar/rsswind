//! Projective 3D CSS transform homography helpers (`perspective`, `rotateX/Y`, `translateZ`,
//! `scaleZ`, `matrix3d`) shared by CPU and GPU layer compositors.

use crate::ir::{Rect, Transform2D};

/// Returns `true` when `t` carries any non-trivial 3D transform component.
#[must_use]
pub fn has_3d_transform(t: Transform2D) -> bool {
    t.matrix3d.is_some()
        || t.perspective_px.abs() > 1e-4
        || t.rotate_x_deg.abs() > 1e-4
        || t.rotate_y_deg.abs() > 1e-4
        || t.translate_z.abs() > 1e-4
        || (t.scale_z - 1.0).abs() > 1e-4
}

/// Computes the column-major 4×4 CSS transform matrix around `(origin_x, origin_y)` of
/// `origin_rect`.
#[must_use]
pub fn resolve_transform_4x4(t: Transform2D, origin_rect: Rect) -> [f32; 16] {
    let ox = finite_or(t.origin_x, 0.5);
    let oy = finite_or(t.origin_y, 0.5);
    let cx = origin_rect.x + origin_rect.width * ox;
    let cy = origin_rect.y + origin_rect.height * oy;

    let inner = if let Some(m) = t.matrix3d {
        m
    } else {
        let tx = t.translate_x + t.translate_x_pct * origin_rect.width;
        let ty = t.translate_y + t.translate_y_pct * origin_rect.height;
        let tz = finite_or(t.translate_z, 0.0);
        let mut m = mat4_translate(tx, ty, tz);
        if t.perspective_px.is_finite() && t.perspective_px > 1.0 {
            let mut p = mat4_identity();
            p[11] = -1.0 / t.perspective_px;
            m = mat4_mul(m, p);
        }
        m = mat4_mul(m, mat4_rot_z(finite_or(t.rotate_deg, 0.0).to_radians()));
        m = mat4_mul(m, mat4_rot_y(finite_or(t.rotate_y_deg, 0.0).to_radians()));
        m = mat4_mul(m, mat4_rot_x(finite_or(t.rotate_x_deg, 0.0).to_radians()));
        let kx = finite_or(t.skew_x_deg, 0.0).clamp(-85.0, 85.0).to_radians().tan();
        let ky = finite_or(t.skew_y_deg, 0.0).clamp(-85.0, 85.0).to_radians().tan();
        if kx.abs() > 1e-6 || ky.abs() > 1e-6 {
            let mut sk = mat4_identity();
            sk[4] = kx;
            sk[1] = ky;
            m = mat4_mul(m, sk);
        }
        let sx = finite_or(t.scale_x, 1.0);
        let sy = finite_or(t.scale_y, 1.0);
        let sz = finite_or(t.scale_z, 1.0);
        m = mat4_mul(m, mat4_scale(sx, sy, sz));
        m
    };

    let to_origin = mat4_translate(-cx, -cy, 0.0);
    let from_origin = mat4_translate(cx, cy, 0.0);
    mat4_mul(mat4_mul(from_origin, inner), to_origin)
}

/// Extracts the row-major 3×3 planar homography mapping local `(x, y, 0, 1)` to screen `(x', y', w')`.
#[must_use]
pub fn resolve_homography_3x3(t: Transform2D, origin_rect: Rect) -> [f32; 9] {
    let m = resolve_transform_4x4(t, origin_rect);
    // Columns 0, 1, 3 and rows 0, 1, 3 from column-major 4x4 matrix.
    [m[0], m[4], m[12], m[1], m[5], m[13], m[3], m[7], m[15]]
}

/// Applies a row-major 3×3 homography `h` to `(x, y)`, returning `None` behind the camera (`w <= 1e-4`).
#[must_use]
pub fn project_point_3x3(h: [f32; 9], x: f32, y: f32) -> Option<[f32; 2]> {
    let w = h[6] * x + h[7] * y + h[8];
    if !w.is_finite() || w <= 1e-4 {
        return None;
    }
    Some([(h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w])
}

/// Inverts a row-major 3×3 matrix, returning `None` when singular.
#[must_use]
pub fn invert_3x3(m: [f32; 9]) -> Option<[f32; 9]> {
    let c00 = m[4] * m[8] - m[5] * m[7];
    let c01 = m[5] * m[6] - m[3] * m[8];
    let c02 = m[3] * m[7] - m[4] * m[6];
    let det = m[0] * c00 + m[1] * c01 + m[2] * c02;
    if !det.is_finite() || det.abs() <= 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    Some([
        c00 * inv,
        (m[2] * m[7] - m[1] * m[8]) * inv,
        (m[1] * m[5] - m[2] * m[4]) * inv,
        c01 * inv,
        (m[0] * m[8] - m[2] * m[6]) * inv,
        (m[2] * m[3] - m[0] * m[5]) * inv,
        c02 * inv,
        (m[1] * m[6] - m[0] * m[7]) * inv,
        (m[0] * m[4] - m[1] * m[3]) * inv,
    ])
}

fn finite_or(val: f32, fallback: f32) -> f32 {
    if val.is_finite() {
        val
    } else {
        fallback
    }
}

const fn mat4_identity() -> [f32; 16] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn mat4_translate(tx: f32, ty: f32, tz: f32) -> [f32; 16] {
    let mut m = mat4_identity();
    m[12] = tx;
    m[13] = ty;
    m[14] = tz;
    m
}

fn mat4_scale(sx: f32, sy: f32, sz: f32) -> [f32; 16] {
    let mut m = mat4_identity();
    m[0] = sx;
    m[5] = sy;
    m[10] = sz;
    m
}

fn mat4_rot_x(rad: f32) -> [f32; 16] {
    let (s, c) = rad.sin_cos();
    let mut m = mat4_identity();
    m[5] = c;
    m[6] = s;
    m[9] = -s;
    m[10] = c;
    m
}

fn mat4_rot_y(rad: f32) -> [f32; 16] {
    let (s, c) = rad.sin_cos();
    let mut m = mat4_identity();
    m[0] = c;
    m[2] = -s;
    m[8] = s;
    m[10] = c;
    m
}

fn mat4_rot_z(rad: f32) -> [f32; 16] {
    let (s, c) = rad.sin_cos();
    let mut m = mat4_identity();
    m[0] = c;
    m[1] = s;
    m[4] = -s;
    m[5] = c;
    m
}

fn mat4_mul(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0_f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}
