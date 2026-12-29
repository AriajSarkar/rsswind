//! Shared WGSL shader source and pipeline-creation helper for `LinearBlurPass`.

pub(super) const BLUR_WGSL: &str = r"
struct BlurParams {
    dir_sigma: vec4<f32>,   // dir_x, dir_y, sigma, radius_f
    tint_dxdy: vec4<f32>,   // tint_r, tint_g, tint_b, tint_a
    flags_off: vec4<f32>,   // use_linear_in, use_linear_out, offset_x, offset_y
    clamp_rect: vec4<f32>,  // min_x, min_y, max_x, max_y (inclusive texels)
};
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: BlurParams;

@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cl = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(cl, vec3<f32>(1.0 / 2.4)) - 0.055, cl * 12.92, cl <= vec3<f32>(0.0031308));
}
fn load_premul_lin(coord: vec2<i32>) -> vec4<f32> {
    let lo = vec2<i32>(i32(u.clamp_rect.x), i32(u.clamp_rect.y));
    let hi = vec2<i32>(i32(u.clamp_rect.z), i32(u.clamp_rect.w));
    let c = clamp(coord, lo, hi);
    let t = textureLoad(src_tex, c, 0);
    if (u.flags_off.x > 0.5) { return t; }
    let a = t.a;
    if (a <= 1e-5) { return vec4<f32>(0.0); }
    return vec4<f32>(srgb_to_linear(clamp(t.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0))) * a, a);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let base = vec2<i32>(i32(pos.x - u.flags_off.z), i32(pos.y - u.flags_off.w));
    let sigma = max(u.dir_sigma.z, 0.001);
    let rad = i32(u.dir_sigma.w);
    let dir = vec2<i32>(i32(u.dir_sigma.x), i32(u.dir_sigma.y));
    let inv2s2 = -0.5 / (sigma * sigma);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var k = -rad; k <= rad; k = k + 1) {
        let w = exp(f32(k * k) * inv2s2);
        acc = acc + load_premul_lin(base + dir * k) * w;
        wsum = wsum + w;
    }
    let avg = acc / max(wsum, 1e-6);
    if (u.flags_off.y < 0.5) {
        return avg;
    }
    let out_a = clamp(avg.a, 0.0, 1.0);
    if (out_a <= 1e-5) { return vec4<f32>(0.0); }
    if (u.tint_dxdy.a > 0.0) {
        let sa = clamp(out_a * u.tint_dxdy.a, 0.0, 1.0);
        return vec4<f32>(linear_to_srgb(u.tint_dxdy.rgb) * sa, sa);
    }
    return vec4<f32>(linear_to_srgb(avg.rgb / out_a) * out_a, out_a);
}
";
