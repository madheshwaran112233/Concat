// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Squeeze: The shot squeezes to a line and the next opens out of it.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    if (p < 0.5) {
        let q = vec2<f32>(uv.x, (uv.y - 0.5) / max(1.0 - p * 2.0, 0.02) + 0.5);
        if (q.y < 0.0 || q.y > 1.0) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
        return from_at(q);
    }
    let q = vec2<f32>(uv.x, (uv.y - 0.5) / max(p * 2.0 - 1.0, 0.02) + 0.5);
    if (q.y < 0.0 || q.y > 1.0) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    return to_at(q);
}
