struct Params { amount: f32, x: f32, y: f32, width: f32 }
// Eye-contact approximation: a small vertical warp inside an ellipse over
// the eyes. Honest limit: this is not gaze correction.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>((uv.x - params.x / 100.0) / max(params.width / 200.0, 0.01),
                      (uv.y - params.y / 100.0) / 0.14);
    let inside = 1.0 - smoothstep(0.6, 1.0, length(d));
    let shift = inside * params.amount / 100.0 * 0.012;
    return sample(clamp(uv + vec2<f32>(0.0, shift), vec2<f32>(0.0), vec2<f32>(1.0)));
}
