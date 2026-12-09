// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Diagonal Wipe: A diagonal line sweeps in from a corner, the next shot behind it.

struct Params { direction: f32, softness: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let d = i32(round(clamp(params.direction, 0.0, 3.0)));
    var q = uv;
    if (d == 1 || d == 3) { q.x = 1.0 - q.x; }
    if (d >= 2) { q.y = 1.0 - q.y; }
    let along = (q.x + q.y) * 0.5;
    let soft = clamp(params.softness, 0.0, 100.0) / 100.0 * 0.25 + 0.002;
    let w = 1.0 - smoothstep(clamp(progress,0.0,1.0) * (1.0 + 2.0*soft) - soft - soft, clamp(progress,0.0,1.0) * (1.0 + 2.0*soft) - soft + soft, along);
    return mix(from_at(uv), to_at(uv), w);
}
