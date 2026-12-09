// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Stretch: The shot stretches sideways off the frame as the next stretches in.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let qf = vec2<f32>((uv.x - 0.5) / mix(1.0, 3.0, p) + 0.5, uv.y);
    let qt = vec2<f32>((uv.x - 0.5) * mix(3.0, 1.0, p) + 0.5, uv.y);
    return mix(from_at(clamp(qf, vec2<f32>(0.0), vec2<f32>(1.0))), to_at(clamp(qt, vec2<f32>(0.0), vec2<f32>(1.0))), p);
}
