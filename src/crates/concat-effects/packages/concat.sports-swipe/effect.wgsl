// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Sports Swipe: A bold diagonal swipe with speed lines, built for highlights.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let p = ease(progress);
    let along = uv.x * 0.8 + uv.y * 0.35;
    let edge = p * 1.5 - 0.18;
    var c = select(from_at(uv), to_at(uv), along < edge);
    let lines = smoothstep(0.02, 0.0, abs(along - edge)) + smoothstep(0.015, 0.0, abs(along - edge - 0.06)) * 0.6;
    c = vec4<f32>(mix(c.rgb, vec3<f32>(0.1, 0.7, 1.0), clamp(lines, 0.0, 1.0) * (0.4 + 0.6 * a) * bell(p)), c.a);
    return c;
}
