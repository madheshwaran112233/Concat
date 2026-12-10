struct Params { amount: f32, grain: f32, fade: f32 }
// Film Faded Print: an original print-stock look written for Concat (no third-party
// LUT). Amount blends it in; grain is seeded by pixel and time.
fn print_look(c: vec3<f32>) -> vec3<f32> {
    var o = fade(c, 0.16);
    o = contrast(o, 0.82);
    o = split_tone(o, vec3<f32>(0.05, 0.02, -0.03), vec3<f32>(0.04, 0.02, -0.02), 0.7);
    return saturation(o, 0.78);
}
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    var out = mix(src.rgb, print_look(clamp(src.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), params.amount / 100.0);
    out = fade(out, params.fade / 100.0 * 0.18);
    let n = hash(floor(uv * frame.size), fract(frame.time * 7.31)) - 0.5;
    out += vec3<f32>(n * params.grain / 100.0 * 0.12 * (1.0 - abs(luma(out) - 0.5)));
    return vec4<f32>(out, src.a);
}
