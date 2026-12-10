struct Params { top: vec4<f32>, bottom: vec4<f32>, softness: f32 }
// Background replace: composite the (cut-out) subject over a vertical
// gradient. Alpha does the work, so this needs a cutout/key before it.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let bg = mix(params.top.rgb, params.bottom.rgb, smoothstep(0.0, 1.0, uv.y));
    let a = clamp(src.a * (1.0 + params.softness / 200.0), 0.0, 1.0);
    return vec4<f32>(mix(bg, src.rgb, a), 1.0);
}
