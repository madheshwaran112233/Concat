// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Wormhole: The frame spirals down a tunnel and out into the next shot.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let p = ease(progress);
    let c = centred(uv);
    let ang = bell(p) * a * 4.0 * (1.2 - length(c));
    let ca = cos(ang); let sa = sin(ang);
    let r = vec2<f32>(c.x * ca - c.y * sa, c.x * sa + c.y * ca);
    let qf = r / mix(1.0, 2.6, p) / vec2<f32>(frame.size.x / frame.size.y, 1.0) + vec2<f32>(0.5);
    let qt = r * mix(2.6, 1.0, p) / vec2<f32>(frame.size.x / frame.size.y, 1.0) + vec2<f32>(0.5);
    return mix(from_at(clamp(qf, vec2<f32>(0.0), vec2<f32>(1.0))), to_at(clamp(qt, vec2<f32>(0.0), vec2<f32>(1.0))), p);
}
