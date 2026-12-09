// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Smoke Bomb: A burst of coloured smoke blooming from the centre.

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
    let t = clamp(frame.clip_time / 2.5, 0.0, 1.0);
    let r = length(centred(uv));
    let n = sin(atan2(uv.y - 0.5, uv.x - 0.5) * 9.0 + frame.time * 2.0) * 0.08;
    let cloud = smoothstep(t * 0.85 + n, t * 0.4, r) * (1.0 - t * 0.55) * a;
    return vec4<f32>(mix(c.rgb, vec3<f32>(0.45, 0.2, 0.75), clamp(cloud, 0.0, 1.0) * 0.85), c.a);
}
