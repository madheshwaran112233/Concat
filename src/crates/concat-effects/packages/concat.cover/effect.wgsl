// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Cover: The next shot slides in over the last and covers it whole.

struct Params { direction: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let d = i32(round(clamp(params.direction, 0.0, 3.0)));
    var off = vec2<f32>(1.0 - p, 0.0);
    if (d == 1) { off = vec2<f32>(p - 1.0, 0.0); }
    if (d == 2) { off = vec2<f32>(0.0, 1.0 - p); }
    if (d == 3) { off = vec2<f32>(0.0, p - 1.0); }
    let q = uv - off;
    if (q.x >= 0.0 && q.x <= 1.0 && q.y >= 0.0 && q.y <= 1.0) { return to_at(q); }
    return from_at(uv);
}
