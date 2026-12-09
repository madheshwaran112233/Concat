// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Spin Blur: The frame spins into a blur and settles on the next shot.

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
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let t = p + (f32(i) / 7.0 - 0.5) * 0.25 * a * bell(p);
        let ang = ease(clamp(t, 0.0, 1.0)) * 3.14159265;
        let c = centred(uv);
        let ca = cos(ang); let sa = sin(ang);
        let r = vec2<f32>(c.x * ca - c.y * sa, c.x * sa + c.y * ca);
        let q = clamp(r / vec2<f32>(frame.size.x / frame.size.y, 1.0) + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
        sum += mix(from_at(q), to_at(q), ease(clamp(t, 0.0, 1.0)));
    }
    return sum / 8.0;
}
