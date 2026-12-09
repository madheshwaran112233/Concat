// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Rain: Rain streaks falling through the picture.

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
    var rain = 0.0;
    for (var i = 0; i < 40; i++) {
        let fi = f32(i);
        let x = phash(vec2<f32>(fi, 1.0));
        let y = fract(phash(vec2<f32>(fi, 2.0)) + frame.time * (0.7 + phash(vec2<f32>(fi, 3.0)) * 0.6));
        let d = uv - vec2<f32>(x + y * 0.06, y);
        rain = max(rain, smoothstep(0.002, 0.0, abs(d.x)) * smoothstep(0.06, 0.0, abs(d.y)));
    }
    return vec4<f32>(mix(c.rgb, vec3<f32>(0.75, 0.85, 1.0), rain * a * 0.7 * smoothstep(0.0, 0.4, frame.clip_time)), c.a);
}
