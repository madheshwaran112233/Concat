// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Letterbox Bars: Cinema bars above and below the picture.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let c = sample(uv);
    let bar = smoothstep(0.04 + a * 0.11, 0.035 + a * 0.11, min(uv.y, 1.0 - uv.y));
    return vec4<f32>(mix(c.rgb, vec3<f32>(0.0), bar), c.a);
}
