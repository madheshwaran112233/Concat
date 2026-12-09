// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Page Curl: The shot curls away from the corner with a soft rolled edge.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress) * 2.4;
    let along = (1.0 - uv.x) * 0.8 + uv.y * 0.6;
    let curl = smoothstep(p - 0.35, p, along);
    let q = uv + vec2<f32>(curl * 0.08, -curl * 0.06) * bell(progress);
    if (along > p) { return from_at(q); }
    let shade = 1.0 - 0.5 * smoothstep(p - 0.35, p - 0.05, along) * step(along, p);
    let t = to_at(uv);
    return vec4<f32>(t.rgb * shade, t.a);
}
