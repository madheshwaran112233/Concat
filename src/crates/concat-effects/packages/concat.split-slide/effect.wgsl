// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Split Slide: The frame splits and the halves part, or meet, onto the next shot.

struct Params { direction: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let d = i32(round(clamp(params.direction, 0.0, 2.0)));
    var q = uv;
    var inside = true;
    if (d == 0) { q.x = uv.x + select(-p * 0.5, p * 0.5, uv.x < 0.5); inside = q.x >= 0.0 && q.x <= 1.0; }
    if (d == 1) { q.y = uv.y + select(-p * 0.5, p * 0.5, uv.y < 0.5); inside = q.y >= 0.0 && q.y <= 1.0; }
    if (d == 2) {
        let c = (uv - vec2<f32>(0.5)) / max(1.0 - p, 0.001) + vec2<f32>(0.5);
        q = c; inside = all(c >= vec2<f32>(0.0)) && all(c <= vec2<f32>(1.0));
    }
    if (inside) { return from_at(q); }
    return to_at(uv);
}
