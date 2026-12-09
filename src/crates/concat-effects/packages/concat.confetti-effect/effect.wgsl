// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Confetti: Confetti falling and fluttering over the picture.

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
    for (var i = 0; i < 44; i++) {
        let fi = f32(i);
        let pos = vec2<f32>(phash(vec2<f32>(fi, 1.0)) + sin(frame.time * 2.0 + fi) * 0.02,
            fract(phash(vec2<f32>(fi, 2.0)) + frame.time * (0.12 + phash(vec2<f32>(fi, 3.0)) * 0.15)));
        let d = uv - pos;
        if (abs(d.x) < 0.011 && abs(d.y) < 0.018) {
            let hue = phash(vec2<f32>(fi, 4.0));
            c = vec4<f32>(mix(c.rgb, vec3<f32>(fract(hue * 3.0), fract(hue * 5.0), fract(hue * 7.0)),
                a * smoothstep(0.0, 0.4, frame.clip_time)), c.a);
        }
    }
    return c;
}
