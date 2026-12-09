// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Halloween Fog: Cold fog rolls in, swallows the shot, and clears on the next.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let p = clamp(progress, 0.0, 1.0);
    let n = sin(uv.x * 7.0 + p * 6.0) * sin(uv.y * 5.0 - p * 4.0) * 0.5 + 0.5;
    let fog = bell(p) * (0.45 + 0.55 * a) * (0.55 + 0.45 * n);
    let base = mix(from_at(uv), to_at(uv), ease(p));
    return vec4<f32>(mix(base.rgb, vec3<f32>(0.62, 0.68, 0.72), clamp(fog, 0.0, 1.0)), base.a);
}
