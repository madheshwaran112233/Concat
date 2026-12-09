// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Sparkle: Twinkling sparkles scattered over the picture.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    var c = sample(uv);
    var spark = 0.0;
    for (var i = 0; i < 28; i++) {
        let fi = f32(i);
        let pos = vec2<f32>(phash(vec2<f32>(fi, 1.0)), phash(vec2<f32>(fi, 2.0)));
        let d = abs((uv - pos) * vec2<f32>(frame.size.x / frame.size.y, 1.0));
        let twinkle = pow(0.5 + 0.5 * sin(frame.time * 4.0 + fi * 2.7), 6.0);
        spark = max(spark, (smoothstep(0.03, 0.0, d.x) * smoothstep(0.004, 0.0, d.y)
            + smoothstep(0.004, 0.0, d.x) * smoothstep(0.03, 0.0, d.y)) * twinkle);
    }
    return vec4<f32>(c.rgb + vec3<f32>(1.0, 0.95, 0.8) * spark * a * smoothstep(0.0, 0.4, frame.clip_time), c.a);
}
