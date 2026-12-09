// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Smoke: Smoke drifting and curling across the picture.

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
    let n = sin(uv.x * 6.0 + frame.time * 0.7 + sin(uv.y * 8.0 - frame.time * 0.5) * 2.0)
        * sin(uv.y * 5.0 - frame.time * 0.6);
    let smoke = clamp(0.5 + n, 0.0, 1.0) * a * 0.55 * smoothstep(0.0, 0.6, frame.clip_time);
    return vec4<f32>(mix(c.rgb, vec3<f32>(0.55, 0.57, 0.6), smoke), c.a);
}
