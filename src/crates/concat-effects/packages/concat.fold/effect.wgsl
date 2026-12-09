// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Fold: The shot folds away along its middle like a closing book.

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
    var q = uv;
    if (d == 0) { q.x = select(uv.x / max(1.0 - p, 0.02), 1.0 - (1.0 - uv.x) / max(1.0 - p, 0.02), uv.x > 0.5); }
    else { q.y = select(uv.y / max(1.0 - p, 0.02), 1.0 - (1.0 - uv.y) / max(1.0 - p, 0.02), uv.y > 0.5); }
    let half = select(uv.x, uv.y, d == 1);
    if (abs(half - 0.5) < 0.5 * (1.0 - p) && all(q >= vec2<f32>(0.0)) && all(q <= vec2<f32>(1.0))) {
        let f = from_at(q);
        return vec4<f32>(f.rgb * (1.0 - 0.4 * p), f.a);
    }
    return to_at(uv);
}
