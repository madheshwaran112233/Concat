// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Barn Door: The next shot opens from the middle like barn doors, or closes in from the sides.

struct Params { direction: f32, softness: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let d = i32(round(clamp(params.direction, 0.0, 3.0)));
    var dist = abs(uv.x - 0.5) * 2.0;
    if (d == 1 || d == 3) { dist = abs(uv.y - 0.5) * 2.0; }
    var along = dist;
    if (d >= 2) { along = 1.0 - dist; }
    let soft = clamp(params.softness, 0.0, 100.0) / 100.0 * 0.25 + 0.002;
    let w = 1.0 - smoothstep(clamp(progress,0.0,1.0) * (1.0+2.0*soft) - 2.0*soft, clamp(progress,0.0,1.0) * (1.0+2.0*soft), along);
    return mix(from_at(uv), to_at(uv), w);
}
