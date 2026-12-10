struct Params { exposure: f32, peak: f32, curve: f32, saturation: f32 }
// HDR -> SDR: linear light scaled by exposure and the assumed peak, then
// a filmic shoulder. Working space is display here, so values past white
// arrive past 1 and are rolled off instead of clipped.
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let c = max(src.rgb, vec3<f32>(0.0)) * exp2(params.exposure) / max(params.peak, 1.0) * 2.2;
    var out = select(aces(c), c / (c + vec3<f32>(0.65)), params.curve > 0.5);
    out = saturation(out, params.saturation / 100.0);
    return vec4<f32>(out, src.a);
}
