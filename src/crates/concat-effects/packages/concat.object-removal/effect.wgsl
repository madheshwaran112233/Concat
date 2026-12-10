struct Params { x: f32, y: f32, width: f32, height: f32, clone_x: f32, clone_y: f32, feather: f32 }
// Object removal by clone stamp: the ellipse is filled from a shifted copy
// of the picture, softened. Labelled approximation, not generative fill.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let d = vec2<f32>((uv.x - params.x / 100.0) / max(params.width / 200.0, 0.01),
                      (uv.y - params.y / 100.0) / max(params.height / 200.0, 0.01));
    let edge = mix(0.98, 0.55, params.feather / 100.0);
    let inside = 1.0 - smoothstep(edge, 1.0, length(d));
    if (inside <= 0.001) { return src; }
    let clone_at = clamp(uv + vec2<f32>(params.clone_x, params.clone_y) / 100.0, vec2<f32>(0.0), vec2<f32>(1.0));
    let fill = vec4<f32>(soften(clone_at, 3.0), src.a);
    return mix(src, fill, inside);
}
