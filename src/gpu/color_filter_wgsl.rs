//! WGSL shader source for CSS Filter Effects 1 color transforms on GPU.

pub(super) const COLOR_FILTER_WGSL: &str = r"
struct FilterUniform { p0: vec4<f32>, p1: vec4<f32>, p2: vec4<f32> };
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: FilterUniform;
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
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(src_tex, vec2<i32>(i32(pos.x), i32(pos.y)), 0);
    let a = texel.a;
    if (a <= 1e-5) { return vec4<f32>(0.0); }
    var rgb = srgb_to_linear(clamp(texel.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0)));
    let luma_w = vec3<f32>(0.2126, 0.7152, 0.0722);
    if (u.p0.z > 1e-4) { rgb = mix(rgb, vec3<f32>(dot(rgb, luma_w)), u.p0.z); }
    if (u.p1.y > 1e-4) {
        let s = vec3<f32>(
            dot(rgb, vec3<f32>(0.393, 0.769, 0.189)),
            dot(rgb, vec3<f32>(0.349, 0.686, 0.168)),
            dot(rgb, vec3<f32>(0.272, 0.534, 0.131)),
        );
        rgb = mix(rgb, s, u.p1.y);
    }
    if (abs(u.p0.w - 1.0) > 1e-4) {
        let lum = dot(rgb, luma_w);
        rgb = vec3<f32>(lum) + (rgb - vec3<f32>(lum)) * u.p0.w;
    }
    if (u.p2.x > 0.5) {
        let c = u.p1.z;
        let s = u.p1.w;
        rgb = vec3<f32>(
            rgb.r * (0.213 + c * 0.787 - s * 0.213) + rgb.g * (0.715 - c * 0.715 - s * 0.715)
                + rgb.b * (0.072 - c * 0.072 + s * 0.928),
            rgb.r * (0.213 - c * 0.213 + s * 0.143) + rgb.g * (0.715 + c * 0.285 + s * 0.140)
                + rgb.b * (0.072 - c * 0.072 - s * 0.283),
            rgb.r * (0.213 - c * 0.213 - s * 0.787) + rgb.g * (0.715 - c * 0.715 + s * 0.715)
                + rgb.b * (0.072 + c * 0.928 + s * 0.072),
        );
    }
    if (abs(u.p0.x - 1.0) > 1e-4) { rgb = rgb * u.p0.x; }
    if (abs(u.p0.y - 1.0) > 1e-4) { rgb = (rgb - vec3<f32>(0.5)) * u.p0.y + vec3<f32>(0.5); }
    if (u.p1.x > 1e-4) { rgb = mix(rgb, vec3<f32>(1.0) - clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), u.p1.x); }
    let out_a = clamp(a * u.p2.y, 0.0, 1.0);
    return vec4<f32>(linear_to_srgb(rgb) * out_a, out_a);
}
";
