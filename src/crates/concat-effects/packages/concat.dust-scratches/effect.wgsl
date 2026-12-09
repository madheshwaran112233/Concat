// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Dust and Scratches: Old-film dust specks and vertical scratches over the picture.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    var c = sample(uv);
    let speck = step(0.998 - a * 0.004, phash(floor(uv * frame.size / 2.0) + floor(frame.time * 12.0)));
    let scratch = step(0.995 - a * 0.01, phash(vec2<f32>(floor(uv.x * frame.size.x), floor(frame.time * 8.0))));
    let mark = max(speck, scratch * 0.7) * smoothstep(0.0, 0.4, frame.clip_time);
    c = vec4<f32>(mix(c.rgb, vec3<f32>(0.85), mark * 0.8), c.a);
    return c;
}
