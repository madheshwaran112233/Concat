// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Bubbles: Bubbles rise across the frame and carry the next shot in.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let p = clamp(progress, 0.0, 1.0);
    var cover = 0.0;
    for (var i = 0; i < 24; i++) {
        let fi = f32(i);
        let seed = phash(vec2<f32>(fi, 1.0));
        let centre = vec2<f32>(seed, 1.15 - p * (1.3 + seed * 0.5));
        let r = 0.05 + phash(vec2<f32>(fi, 2.0)) * 0.13 * (0.5 + a);
        let d = length((uv - centre) * vec2<f32>(frame.size.x / frame.size.y, 1.0));
        cover = max(cover, smoothstep(r, r * 0.75, d));
    }
    return mix(from_at(uv), to_at(uv), max(cover, smoothstep(0.92, 1.0, p)));
}
