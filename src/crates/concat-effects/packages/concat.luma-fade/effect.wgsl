// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Luma Fade: The bright parts of the shot give way first, the shadows last.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let f = from_at(uv);
    let luma = dot(f.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let soft = mix(0.05, 0.6, a);
    let w = smoothstep(luma - soft, luma + soft, clamp(progress, 0.0, 1.0) * (1.0 + 2.0 * soft) - soft);
    return mix(f, to_at(uv), w);
}
