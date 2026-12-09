// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Sun Rays: Warm rays streaming from a corner of the frame.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let c = sample(uv);
    let d = uv - vec2<f32>(0.85, 0.08);
    let ang = atan2(d.y, d.x);
    let rays = pow(0.5 + 0.5 * sin(ang * 18.0), 3.0) * exp(-length(d) * 1.6);
    let luma = dot(c.rgb, vec3<f32>(0.333));
    return vec4<f32>(c.rgb + vec3<f32>(1.0, 0.8, 0.45) * rays * a * (0.15 + luma), c.a);
}
