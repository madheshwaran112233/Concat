struct Params { amount: f32, grain: f32, fade: f32 }
// Film Print Warm: an original print-stock look written for Concat (no third-party
// LUT). Amount blends it in; grain is seeded by pixel and time.
fn print_look(c: vec3<f32>) -> vec3<f32> {
    var o = split_tone(c, vec3<f32>(-0.05, 0.02, 0.07), vec3<f32>(0.09, 0.03, -0.07), 0.8);
    o = film_curve(o, 0.35, 0.3);
    return saturation(o, 1.08);
}
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    var out = mix(src.rgb, print_look(clamp(src.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), params.amount / 100.0);
    out = fade(out, params.fade / 100.0 * 0.18);
    let n = hash(floor(uv * frame.size), fract(frame.time * 7.31)) - 0.5;
    out += vec3<f32>(n * params.grain / 100.0 * 0.12 * (1.0 - abs(luma(out) - 0.5)));
    return vec4<f32>(out, src.a);
}
