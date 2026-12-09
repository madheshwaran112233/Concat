// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Paint Splash: A splash of paint spreads over the shot and dries into the next.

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
    let c = centred(uv);
    let wobble = sin(atan2(c.y, c.x) * 7.0) * 0.09 + sin(atan2(c.y, c.x) * 13.0) * 0.05;
    let d = length(c) + wobble * a;
    let w = 1.0 - smoothstep(p * 1.5 - 0.04, p * 1.5 + 0.04, d);
    let edge = smoothstep(p * 1.5 - 0.1, p * 1.5, d) * (1.0 - w);
    var out = mix(from_at(uv), to_at(uv), select(w, 1.0, p >= 1.0));
    out = vec4<f32>(mix(out.rgb, vec3<f32>(0.55, 0.12, 0.65), edge * 0.7 * bell(p)), out.a);
    return out;
}
