// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Confetti: Confetti bursts across the cut and settles on the next shot.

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
    for (var i = 0; i < 40; i++) {
        let fi = f32(i);
        let seed = vec2<f32>(phash(vec2<f32>(fi, 1.0)), phash(vec2<f32>(fi, 2.0)));
        let pos = vec2<f32>(seed.x, fract(seed.y + p * (0.7 + seed.x)));
        let d = uv - pos;
        if (abs(d.x) < 0.012 && abs(d.y) < 0.02) {
            let hue = phash(vec2<f32>(fi, 3.0));
            c = vec4<f32>(vec3<f32>(fract(hue * 3.0), fract(hue * 5.0), fract(hue * 7.0)) * (0.5 + a), 1.0);
        }
    }
    return c;
}
