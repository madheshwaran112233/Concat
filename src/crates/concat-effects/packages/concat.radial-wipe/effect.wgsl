// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Radial Wipe: A wedge sweeps round the centre like a clock hand, uncovering the next shot.

struct Params { softness: f32 }

fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let c = centred(uv);
    var ang = atan2(c.x, -c.y) / 6.2831853;
    if (ang < 0.0) { ang += 1.0; }
    let soft = clamp(params.softness, 0.0, 100.0) / 100.0 * 0.2 + 0.002;
    let w = 1.0 - smoothstep(clamp(progress,0.0,1.0) - soft, clamp(progress,0.0,1.0) + soft, ang);
    return mix(from_at(uv), to_at(uv), select(w, 1.0, progress >= 1.0));
}
