// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Dust: Dust motes floating in the light.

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
    var dust = 0.0;
    for (var i = 0; i < 36; i++) {
        let fi = f32(i);
        let pos = vec2<f32>(fract(phash(vec2<f32>(fi, 1.0)) + frame.time * 0.012),
            fract(phash(vec2<f32>(fi, 2.0)) + sin(frame.time * 0.6 + fi) * 0.02));
        let d = length((uv - pos) * vec2<f32>(frame.size.x / frame.size.y, 1.0));
        dust = max(dust, smoothstep(0.008, 0.002, d));
    }
    return vec4<f32>(c.rgb + vec3<f32>(1.0, 0.92, 0.75) * dust * a * 0.7 * smoothstep(0.0, 0.4, frame.clip_time), c.a);
}
