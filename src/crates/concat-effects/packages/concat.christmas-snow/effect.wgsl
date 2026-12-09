// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Christmas Snow: Snow falls over a soft dissolve into the next shot.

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
    var snow = 0.0;
    for (var i = 0; i < 36; i++) {
        let fi = f32(i);
        let pos = vec2<f32>(fract(phash(vec2<f32>(fi, 1.0)) + p * 0.05), fract(phash(vec2<f32>(fi, 2.0)) + p * (0.5 + phash(vec2<f32>(fi, 3.0)))));
        let d = length((uv - pos) * vec2<f32>(frame.size.x / frame.size.y, 1.0));
        snow = max(snow, smoothstep(0.012, 0.004, d));
    }
    return vec4<f32>(mix(c.rgb, vec3<f32>(1.0), snow * bell(p) * (0.5 + 0.5 * a)), c.a);
}
