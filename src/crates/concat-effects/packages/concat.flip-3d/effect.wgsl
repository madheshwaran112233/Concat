// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Flip: The frame flips over like a card, the next shot on its back.

struct Params { direction: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let d = i32(round(clamp(params.direction, 0.0, 1.0)));
    let turn = cos(p * 3.14159265);
    var q = uv;
    if (d == 0) { q.x = (uv.x - 0.5) / max(abs(turn), 0.02) + 0.5; }
    else { q.y = (uv.y - 0.5) / max(abs(turn), 0.02) + 0.5; }
    if (any(q < vec2<f32>(0.0)) || any(q > vec2<f32>(1.0))) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let shade = 0.55 + 0.45 * abs(turn);
    if (p < 0.5) { let f = from_at(q); return vec4<f32>(f.rgb * shade, f.a); }
    var r = q;
    if (d == 0) { r.x = 1.0 - q.x; } else { r.y = 1.0 - q.y; }
    let t = to_at(r); return vec4<f32>(t.rgb * shade, t.a);
}
