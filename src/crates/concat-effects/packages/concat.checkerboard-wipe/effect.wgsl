// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Checkerboard: Squares of a checkerboard flip over to the next shot in turn.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let n = mix(4.0, 20.0, a);
    let cell = floor(uv * vec2<f32>(n * frame.size.x / frame.size.y, n));
    let order = (f32(i32(cell.x + cell.y) % 2) * 0.5) + phash(cell) * 0.4;
    let w = smoothstep(order - 0.1, order + 0.1, clamp(progress,0.0,1.0) * 1.2 - 0.1);
    return mix(from_at(uv), to_at(uv), w);
}
