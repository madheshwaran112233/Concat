// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Festival Sparkle: Sparks and glitter burst across the cut.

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
    var c = mix(from_at(uv), to_at(uv), ease(p));
    let cell = floor(uv * vec2<f32>(60.0, 34.0));
    let spark = step(0.97 - a * 0.05, phash(cell + floor(p * 18.0)));
    c = vec4<f32>(c.rgb + vec3<f32>(1.0, 0.85, 0.4) * spark * bell(p), c.a);
    return c;
}
