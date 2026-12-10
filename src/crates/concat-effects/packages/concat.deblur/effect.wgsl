struct Params { amount: f32, radius: f32 }
// Deblur approximation: unsharp mask at a wider radius than Sharpen.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let blur = soften(uv, params.radius * 2.0);
    return vec4<f32>(src.rgb + (src.rgb - blur) * params.amount / 100.0, src.a);
}
