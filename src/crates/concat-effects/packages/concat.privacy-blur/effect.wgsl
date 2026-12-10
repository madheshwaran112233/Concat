struct Params { x: f32, y: f32, width: f32, height: f32, strength: f32, mode: f32 }
// Privacy blur over a placed ellipse. Honest approximation: Concat has no
// face detector model, so the region is manual (keyframable).
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let d = vec2<f32>((uv.x - params.x / 100.0) / max(params.width / 200.0, 0.01),
                      (uv.y - params.y / 100.0) / max(params.height / 200.0, 0.01));
    let inside = 1.0 - smoothstep(0.85, 1.0, length(d));
    if (inside <= 0.001 || params.strength <= 0.0) { return src; }
    let cell = mix(4.0, 48.0, params.strength / 100.0);
    var hidden: vec4<f32>;
    if (params.mode > 0.5) {
        hidden = vec4<f32>(soften(uv, cell * 0.6), src.a);
    } else {
        let px = uv * frame.size;
        let centre = (floor(px / cell) + 0.5) * cell / frame.size;
        hidden = sample(clamp(centre, vec2<f32>(0.0), vec2<f32>(1.0)));
    }
    return mix(src, hidden, inside);
}
