//! Separable 2-pass Gaussian blur kernels for alpha masks and linear-light RGBA8 layers.

use super::color_math::{linear_to_srgb_u8, srgb_u8_to_linear};

fn build_gaussian_kernel(sigma: f32) -> Vec<f32> {
    if sigma <= 0.05 {
        return vec![1.0];
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let radius = (sigma * 3.0).ceil().clamp(1.0, 64.0) as usize;
    let mut weights = Vec::with_capacity(radius * 2 + 1);
    let denom = 2.0 * sigma * sigma;
    let mut sum = 0.0_f32;
    #[allow(clippy::cast_possible_wrap)]
    let r_i = radius as isize;
    for k in -r_i..=r_i {
        #[allow(clippy::cast_precision_loss)]
        let kf = k as f32;
        let w = (-(kf * kf) / denom).exp();
        weights.push(w);
        sum += w;
    }
    if sum > 0.0 {
        for w in &mut weights {
            *w /= sum;
        }
    }
    weights
}

fn clamp_coord(pos: usize, kernel_idx: usize, radius: usize, len: usize) -> usize {
    (pos + kernel_idx).saturating_sub(radius).min(len.saturating_sub(1))
}

/// Applies a separable 2-pass Gaussian blur to a single-channel alpha plane.
#[must_use]
pub fn gaussian_blur_alpha(src: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let total = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || src.len() < total || sigma <= 0.05 {
        return src.get(..total).unwrap_or_default().to_vec();
    }
    let kernel = build_gaussian_kernel(sigma);
    let radius = kernel.len() / 2;
    let w = width as usize;
    let h = height as usize;
    let mut temp = vec![0.0_f32; total];

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0_f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                acc += f32::from(src[row + clamp_coord(x, ki, radius, w)]) * kw;
            }
            temp[row + x] = acc;
        }
    }

    let mut out = vec![0_u8; total];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0_f32;
            for (ki, &kw) in kernel.iter().enumerate() {
                acc += temp[clamp_coord(y, ki, radius, h) * w + x] * kw;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                out[y * w + x] = acc.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Applies a linear-light separable 2-pass Gaussian blur to a straight RGBA8 image.
#[must_use]
pub fn gaussian_blur_rgba(src: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let total = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || src.len() < total || sigma <= 0.05 {
        return src.get(..total).unwrap_or_default().to_vec();
    }
    let kernel = build_gaussian_kernel(sigma);
    let radius = kernel.len() / 2;
    let w = width as usize;
    let h = height as usize;

    let mut lin = vec![[0.0_f32; 4]; w * h];
    for i in 0..w * h {
        let a = f32::from(src[i * 4 + 3]) / 255.0;
        lin[i] = [
            srgb_u8_to_linear(src[i * 4]) * a,
            srgb_u8_to_linear(src[i * 4 + 1]) * a,
            srgb_u8_to_linear(src[i * 4 + 2]) * a,
            a,
        ];
    }

    let mut temp = vec![[0.0_f32; 4]; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0_f32; 4];
            for (ki, &kw) in kernel.iter().enumerate() {
                let p = lin[row + clamp_coord(x, ki, radius, w)];
                for c in 0..4 {
                    acc[c] += p[c] * kw;
                }
            }
            temp[row + x] = acc;
        }
    }

    let mut out = vec![0_u8; total];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0_f32; 4];
            for (ki, &kw) in kernel.iter().enumerate() {
                let p = temp[clamp_coord(y, ki, radius, h) * w + x];
                for c in 0..4 {
                    acc[c] += p[c] * kw;
                }
            }
            let idx = (y * w + x) * 4;
            let a = acc[3].clamp(0.0, 1.0);
            if a > 1e-6 {
                out[idx] = linear_to_srgb_u8(acc[0] / a);
                out[idx + 1] = linear_to_srgb_u8(acc[1] / a);
                out[idx + 2] = linear_to_srgb_u8(acc[2] / a);
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                out[idx + 3] = (a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}
