struct Params { strength: f32, detail: f32 }
// Bilateral-style denoise: neighbours weigh less the more their colour
// differs, so edges survive while flat-area noise averages out.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let radius = mix(1.0, 3.0, params.strength / 100.0);
    let sigma = mix(0.25, 0.04, params.detail / 100.0);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var j = -2; j <= 2; j++) {
        for (var i = -2; i <= 2; i++) {
            let at = uv + vec2<f32>(f32(i), f32(j)) * texel() * radius;
            let c = sample(at).rgb;
            let d = distance(c, src.rgb);
            let w = exp(-d * d / (2.0 * sigma * sigma)) * exp(-f32(i * i + j * j) / 4.0);
            sum += c * w;
            total += w;
        }
    }
    return vec4<f32>(mix(src.rgb, sum / max(total, 1e-4), params.strength / 100.0), src.a);
}
