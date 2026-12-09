// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Travel Postcard: The shot turns over like a postcard from the trip.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let turn = cos(p * 3.14159265);
    let q = vec2<f32>((uv.x - 0.5) / max(abs(turn), 0.03) + 0.5, uv.y);
    if (q.x < 0.0 || q.x > 1.0) { return vec4<f32>(0.92, 0.88, 0.78, 1.0); }
    if (p < 0.5) { return from_at(q); }
    return to_at(vec2<f32>(1.0 - q.x, q.y));
}
