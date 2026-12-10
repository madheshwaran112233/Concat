struct Params { red_hue: f32, red_sat: f32, red_lum: f32, orange_hue: f32, orange_sat: f32, orange_lum: f32, yellow_hue: f32, yellow_sat: f32, yellow_lum: f32, green_hue: f32, green_sat: f32, green_lum: f32, aqua_hue: f32, aqua_sat: f32, aqua_lum: f32, blue_hue: f32, blue_sat: f32, blue_lum: f32, purple_hue: f32, purple_sat: f32, purple_lum: f32, magenta_hue: f32, magenta_sat: f32, magenta_lum: f32 }

// HSL qualifier: each band weighs pixels by how near their hue is to the
// band centre (a raised cosine over +/-60 degrees, scaled by saturation so
// greys are left alone), then shifts hue, saturation and luminance inside
// that weight. Bands overlap, so neighbouring adjustments blend.
fn rgb_hsl(c: vec3<f32>) -> vec3<f32> {
    let mx = max(max(c.r, c.g), c.b);
    let mn = min(min(c.r, c.g), c.b);
    let d = mx - mn;
    var h = 0.0;
    if (d > 1e-5) {
        if (mx == c.r) { h = 60.0 * (((c.g - c.b) / d) % 6.0); }
        else if (mx == c.g) { h = 60.0 * ((c.b - c.r) / d + 2.0); }
        else { h = 60.0 * ((c.r - c.g) / d + 4.0); }
    }
    if (h < 0.0) { h += 360.0; }
    let l = (mx + mn) * 0.5;
    let s = select(0.0, d / max(1.0 - abs(2.0 * l - 1.0), 1e-5), d > 1e-5);
    return vec3<f32>(h, clamp(s, 0.0, 1.0), l);
}
fn hsl_rgb(hsl: vec3<f32>) -> vec3<f32> {
    let h = ((hsl.x % 360.0) + 360.0) % 360.0;
    let c = (1.0 - abs(2.0 * hsl.z - 1.0)) * hsl.y;
    let x = c * (1.0 - abs(((h / 60.0) % 2.0) - 1.0));
    let m = hsl.z - c * 0.5;
    var rgb = vec3<f32>(0.0);
    if (h < 60.0) { rgb = vec3<f32>(c, x, 0.0); }
    else if (h < 120.0) { rgb = vec3<f32>(x, c, 0.0); }
    else if (h < 180.0) { rgb = vec3<f32>(0.0, c, x); }
    else if (h < 240.0) { rgb = vec3<f32>(0.0, x, c); }
    else if (h < 300.0) { rgb = vec3<f32>(x, 0.0, c); }
    else { rgb = vec3<f32>(c, 0.0, x); }
    return rgb + vec3<f32>(m);
}
fn band(c: vec3<f32>, centre: f32, hue: f32, sat: f32, lum: f32) -> vec3<f32> {
    if (hue == 0.0 && sat == 0.0 && lum == 0.0) { return c; }
    let hsl = rgb_hsl(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)));
    var dist = abs(hsl.x - centre);
    dist = min(dist, 360.0 - dist);
    let w = pow(max(1.0 - dist / 60.0, 0.0), 1.5) * clamp(hsl.y * 1.6, 0.0, 1.0);
    if (w <= 0.001) { return c; }
    var out = hsl;
    out.x += hue * w;
    out.y = clamp(out.y * (1.0 + sat / 100.0 * w), 0.0, 1.0);
    out.z = clamp(out.z + lum / 100.0 * 0.25 * w, 0.0, 1.0);
    return mix(c, hsl_rgb(out) + (c - clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))), w);
}
fn effect(uv: vec2<f32>) -> vec4<f32> {
    let src = sample(uv);
    var c = src.rgb;
    c = band(c, 0.0, params.red_hue, params.red_sat, params.red_lum);
    c = band(c, 30.0, params.orange_hue, params.orange_sat, params.orange_lum);
    c = band(c, 60.0, params.yellow_hue, params.yellow_sat, params.yellow_lum);
    c = band(c, 120.0, params.green_hue, params.green_sat, params.green_lum);
    c = band(c, 180.0, params.aqua_hue, params.aqua_sat, params.aqua_lum);
    c = band(c, 240.0, params.blue_hue, params.blue_sat, params.blue_lum);
    c = band(c, 280.0, params.purple_hue, params.purple_sat, params.purple_lum);
    c = band(c, 320.0, params.magenta_hue, params.magenta_sat, params.magenta_lum);
    return vec4<f32>(c, src.a);
}
