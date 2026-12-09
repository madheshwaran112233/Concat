// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Tilt-Shift: A sharp band through the middle, blurred above and below, like a miniature.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let blur = smoothstep(0.12, 0.5, abs(uv.y - 0.5)) * a;
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 9; i++) {
        let off = (f32(i) / 8.0 - 0.5) * 0.06 * blur;
        sum += sample(clamp(uv + vec2<f32>(off, off * 0.6), vec2<f32>(0.0), vec2<f32>(1.0)));
    }
    return sum / 9.0;
}
