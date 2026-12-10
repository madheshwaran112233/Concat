struct Params { amount: f32, warmth: f32 }
// Skin-tone protection: pixels in the skin hue wedge (skin_mask) have
// their saturation eased towards a natural ceiling and their red excess
// trimmed, by `amount`. It cannot undo a grade already baked in before
// it; it stops a strong look pushing faces orange.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let c = src.rgb;
    let m = skin_mask(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))) * params.amount / 100.0;
    if (m <= 0.001) { return src; }
    let l = luma(c);
    let ceiling = 0.42 + params.warmth / 100.0 * 0.2;
    let sat = max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b);
    let pull = clamp((sat - ceiling) / max(sat, 1e-4), 0.0, 1.0);
    var out = mix(c, vec3<f32>(l) + (c - vec3<f32>(l)) * (1.0 - pull * 0.8), m);
    out.r = mix(out.r, min(out.r, out.g * 1.35 + 0.08), m * 0.6);
    return vec4<f32>(out, src.a);
}
