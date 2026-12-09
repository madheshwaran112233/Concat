// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Datamosh: Blocks smear and melt as if the codec lost the plot.

struct Params { amount: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn effect(uv: vec2<f32>) -> vec4<f32> {
    let a = clamp(params.amount, 0.0, 100.0) / 100.0;
    let cell = floor(uv * vec2<f32>(28.0, 16.0));
    let shift = (vec2<f32>(phash(cell + floor(frame.time * 6.0)), phash(cell + 31.0)) - 0.5) * 0.12 * a;
    return sample(clamp(uv + shift * smoothstep(0.0, 0.4, frame.clip_time), vec2<f32>(0.0), vec2<f32>(1.0)));
}
