struct Params { horizon: f32, strength: f32, top: vec4<f32>, bottom: vec4<f32> }
// Sky replace approximation: above the horizon line, pixels that read as
// sky (blue-dominant or bright and desaturated) blend to a gradient.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let c = src.rgb;
    let horizon = params.horizon / 100.0;
    let above = 1.0 - smoothstep(horizon - 0.08, horizon, uv.y);
    let blue = clamp((c.b - max(c.r, c.g)) * 4.0, 0.0, 1.0);
    let bright = smoothstep(0.55, 0.9, luma(c)) * (1.0 - clamp((max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b)) * 3.0, 0.0, 1.0));
    let sky = max(blue, bright) * above * params.strength / 100.0;
    let grad = mix(params.top.rgb, params.bottom.rgb, smoothstep(0.0, max(horizon, 0.01), uv.y));
    return vec4<f32>(mix(c, grad, sky), src.a);
}
