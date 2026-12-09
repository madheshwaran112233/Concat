// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Lens Flare: A flare sweeps across the frame and leaves the next shot behind it.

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
    let x = mix(-0.3, 1.3, p);
    let d = length((uv - vec2<f32>(x, 0.42)) * vec2<f32>(frame.size.x / frame.size.y, 1.0));
    let flare = exp(-d * d * 14.0) * (0.6 + a) + exp(-pow((uv.x - x) * 6.0, 2.0)) * 0.35 * a;
    let base = mix(from_at(uv), to_at(uv), smoothstep(x - 0.25, x + 0.05, uv.x));
    return vec4<f32>(base.rgb + vec3<f32>(1.0, 0.82, 0.55) * flare * bell(p), base.a);
}
