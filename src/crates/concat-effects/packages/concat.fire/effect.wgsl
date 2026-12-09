// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Fire: Flames licking up from the bottom of the frame.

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
    let n = sin(uv.x * 34.0 + frame.time * 7.0) * sin(uv.x * 57.0 - frame.time * 11.0);
    let height = (0.22 + 0.12 * n) * (0.4 + a);
    let flame = smoothstep(height, 0.0, 1.0 - uv.y) * smoothstep(0.0, 0.4, frame.clip_time);
    let colour = mix(vec3<f32>(0.9, 0.25, 0.02), vec3<f32>(1.0, 0.75, 0.15), flame);
    return vec4<f32>(mix(c.rgb, colour, clamp(flame, 0.0, 1.0) * 0.9), c.a);
}
