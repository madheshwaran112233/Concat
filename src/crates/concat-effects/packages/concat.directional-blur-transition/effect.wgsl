// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Directional Blur: A smear of motion carries one shot into the next.

struct Params { amount: f32, direction: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let p = clamp(progress, 0.0, 1.0);
    let d = i32(round(clamp(params.direction, 0.0, 3.0)));
    var dir = vec2<f32>(1.0, 0.0);
    if (d == 1) { dir = vec2<f32>(-1.0, 0.0); }
    if (d == 2) { dir = vec2<f32>(0.0, 1.0); }
    if (d == 3) { dir = vec2<f32>(0.0, -1.0); }
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 9; i++) {
        let off = dir * (f32(i) / 8.0 - 0.5) * 0.35 * a * bell(p);
        let q = clamp(uv + off - dir * (p - 0.5) * 0.2, vec2<f32>(0.0), vec2<f32>(1.0));
        sum += mix(from_at(q), to_at(q), ease(p));
    }
    return sum / 9.0;
}
