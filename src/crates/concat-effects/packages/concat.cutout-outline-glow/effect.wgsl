struct Params { width: f32, glow: f32, colour: vec4<f32> }
// Outline/glow from the alpha edge: neighbours' alpha tells where the
// subject ends; the band just outside it takes the colour.
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    let t = texel() * max(params.width, 0.5);
    var near = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            near = max(near, sample(uv + vec2<f32>(f32(i), f32(j)) * t).a);
        }
    }
    let band = clamp(near - src.a, 0.0, 1.0);
    let halo = band * params.glow / 100.0;
    let out = mix(src.rgb, params.colour.rgb, clamp(band + halo, 0.0, 1.0));
    return vec4<f32>(out, clamp(src.a + band, 0.0, 1.0));
}
