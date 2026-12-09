// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// Film Strip: The shot rolls on like a strip of film, sprocket holes and all.


fn phash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ease(p: f32) -> f32 { let q = clamp(p, 0.0, 1.0); return q * q * (3.0 - 2.0 * q); }
fn bell(p: f32) -> f32 { return sin(3.14159265 * clamp(p, 0.0, 1.0)); }
fn centred(uv: vec2<f32>) -> vec2<f32> { return (uv - vec2<f32>(0.5)) * vec2<f32>(frame.size.x / frame.size.y, 1.0); }

fn transition(uv: vec2<f32>, progress: f32) -> vec4<f32> {
    let p = ease(progress);
    let q = vec2<f32>(uv.x, uv.y + p);
    var c: vec4<f32>;
    if (q.y <= 1.0) { c = from_at(q); } else { c = to_at(vec2<f32>(uv.x, q.y - 1.0)); }
    let hole = step(0.92, max(step(uv.x, 0.045), step(0.955, uv.x))) * step(0.4, fract(uv.y * 9.0 + p * 9.0));
    let bar = step(uv.x, 0.07) + step(0.93, uv.x);
    c = vec4<f32>(mix(c.rgb, vec3<f32>(0.0), clamp(bar, 0.0, 1.0) * bell(p)), c.a);
    c = vec4<f32>(mix(c.rgb, vec3<f32>(0.9), hole * bell(p) * 0.8), c.a);
    return c;
}
