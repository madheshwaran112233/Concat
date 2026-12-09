// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Page Peel: The corner of the shot peels back like a page, uncovering the next.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress) * 2.2;
    let along = (1.0 - uv.x) + uv.y;
    if (along > p) { return from_at(uv); }
    let back = vec2<f32>(uv.x + (p - along) * 0.5, uv.y - (p - along) * 0.5);
    if (along > p - 0.25 && all(back >= vec2<f32>(0.0)) && all(back <= vec2<f32>(1.0))) {
        let f = from_at(back);
        return vec4<f32>(f.rgb * 0.75 + vec3<f32>(0.12), f.a);
    }
    return to_at(uv);
}
