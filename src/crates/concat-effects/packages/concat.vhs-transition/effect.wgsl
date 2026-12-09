// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// VHS: Tracking lines and colour bleed roll the shot into the next.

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
    let roll = fract(uv.y + p * 1.5);
    let band = exp(-pow((roll - 0.5) * 6.0, 2.0));
    let shift = vec2<f32>(band * 0.05 * a, 0.0);
    let q = clamp(uv + shift, vec2<f32>(0.0), vec2<f32>(1.0));
    var c = mix(from_at(q), to_at(q), ease(p));
    c = vec4<f32>(c.r, mix(from_at(q - shift).g, to_at(q - shift).g, ease(p)), c.b, c.a);
    return vec4<f32>(c.rgb * (1.0 - band * 0.35 * bell(p)), c.a);
}
