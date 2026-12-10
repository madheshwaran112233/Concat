struct Params { sharpness: f32, detail: f32 }
// Lanczos-2 kernel weights over the 4x4 neighbourhood, then a detail
// unsharp. A resampling filter, labelled not-AI.
fn lanczos(x: f32) -> f32 {
    if (abs(x) < 1e-4) { return 1.0; }
    if (abs(x) >= 2.0) { return 0.0; }
    let px = 3.14159265 * x;
    return 2.0 * sin(px) * sin(px / 2.0) / (px * px);
}
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let px = uv * frame.size - 0.5;
    let base = floor(px);
    let frac = px - base;
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var j = -1; j <= 2; j++) {
        for (var i = -1; i <= 2; i++) {
            let w = lanczos(frac.x - f32(i)) * lanczos(frac.y - f32(j));
            let at = (base + vec2<f32>(f32(i), f32(j)) + 0.5) / frame.size;
            sum += sample(clamp(at, vec2<f32>(0.0), vec2<f32>(1.0))).rgb * w;
            total += w;
        }
    }
    var out = sum / max(total, 1e-4);
    let blur = soften(uv, 2.0);
    out += (out - blur) * (params.sharpness / 100.0) * (0.4 + params.detail / 100.0);
    return vec4<f32>(mix(src.rgb, out, 0.85), src.a);
}
