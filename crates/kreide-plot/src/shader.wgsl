// SPDX-License-Identifier: MPL-2.0
struct Globals {
    matrix: mat4x4<f32>,
    half: vec4<f32>,
    light: vec4<f32>,      // w is 0 without a light
    toward: vec4<f32>,     // direction to the camera
    size: vec4<f32>,       // width, height, pixels for a point, pixels for a box unit
}
@group(0) @binding(0) var<uniform> g: Globals;

fn project(p: vec3<f32>) -> vec4<f32> { return g.matrix * vec4(p, 1.0); }
fn outside(p: vec3<f32>) -> bool { return any(abs(p) > vec3(1.0001)); }

struct Face {
    @builtin(position) position: vec4<f32>,
    @location(0) box: vec3<f32>,
    @location(1) smooth_color: vec4<f32>,
    @location(2) @interpolate(flat) flat_color: vec4<f32>,
}
@vertex fn face_vertex(@location(0) p: vec3<f32>, @location(1) color: vec4<f32>) -> Face {
    return Face(project(p), p, color, color);
}
fn lit(color: vec4<f32>, box: vec3<f32>) -> vec4<f32> {
    let across = cross(dpdx(box * g.half.xyz), dpdy(box * g.half.xyz));
    if (outside(box)) { discard; }
    var c = color.rgb;
    if (g.light.w > 0.0) {
        let n = across / max(length(across), 1e-20);
        let to_light = normalize(g.light.xyz);
        let shine = pow(abs(dot(n, normalize(to_light + g.toward.xyz))), 10.0);
        c = c * (0.45 + 0.6 * abs(dot(n, to_light))) + vec3(0.2 * shine);
    }
    return vec4(min(c, vec3(1.0)) * color.a, color.a);
}
@fragment fn face_flat(f: Face) -> @location(0) vec4<f32> { return lit(f.flat_color, f.box); }
@fragment fn face_smooth(f: Face) -> @location(0) vec4<f32> { return lit(f.smooth_color, f.box); }

struct Segment {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color_a: vec4<f32>,
    @location(3) color_b: vec4<f32>,
    @location(4) along: vec2<f32>,
    @location(5) width: f32,
    @location(6) dash: f32,
}
struct Stroke {
    @builtin(position) position: vec4<f32>,
    @location(0) box: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) along: f32,
    @location(3) @interpolate(flat) dash: f32,
}
@vertex fn line_vertex(@builtin(vertex_index) k: u32, s: Segment) -> Stroke {
    let end = f32(k & 1u);
    let side = f32(k >> 1u) * 2.0 - 1.0;
    let a = project(s.a);
    let b = project(s.b);
    var d = (b.xy - a.xy) * g.size.xy;
    let l = length(d);
    d = select(vec2(1.0, 0.0), d / l, l > 1e-6);
    let w = max(s.width * g.size.z, 1.0);
    var p = mix(a, b, end);
    let offset = vec2(-d.y, d.x) * side + d * (end * 2.0 - 1.0) * min(w - 1.0, 1.0);
    p = vec4(p.xy + offset * w / g.size.xy, p.z - 0.0008, 1.0);
    return Stroke(p, mix(s.a, s.b, end), mix(s.color_a, s.color_b, end), mix(s.along.x, s.along.y, end), s.dash);
}
@fragment fn line_fragment(s: Stroke) -> @location(0) vec4<f32> {
    if (outside(s.box) || s.color.a == 0.0) { discard; }
    let at = s.along * g.size.w / g.size.z;
    if (s.dash == 1.0 && at % 10.0 > 6.0) { discard; }
    if (s.dash == 2.0 && at % 4.0 > 1.5) { discard; }
    if (s.dash == 3.0) {
        let q = at % 13.0;
        if ((q > 6.0 && q < 8.75) || q > 10.25) { discard; }
    }
    return vec4(s.color.rgb * s.color.a, s.color.a);
}

struct Point {
    @location(0) at: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) size: f32,
    @location(3) shape: u32,
}
struct Dot {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) radius: f32,
    @location(3) @interpolate(flat) shape: u32,
}
@vertex fn point_vertex(@builtin(vertex_index) k: u32, p: Point) -> Dot {
    let corner = vec2(f32(k & 1u), f32(k >> 1u)) * 2.0 - 1.0;
    let radius = max(p.size * g.size.z * 0.5, 1.0);
    let edge = radius + 1.0;
    var at = project(p.at);
    if (outside(p.at)) { at = vec4(2.0, 2.0, 2.0, 1.0); }
    let position = vec4(at.xy + corner * edge * 2.0 / g.size.xy, at.z - 0.0012, 1.0);
    return Dot(position, corner * edge, p.color, radius, p.shape);
}
fn segment(p: vec2<f32>, a: vec2<f32>) -> f32 {
    let t = clamp(dot(p, a) / dot(a, a), -1.0, 1.0);
    return length(p - a * t);
}
@fragment fn point_fragment(d: Dot) -> @location(0) vec4<f32> {
    let r = d.radius;
    let p = d.uv;
    let line = max(0.35 * g.size.z, 0.5);
    var inside: f32;   // distance to the outline, negative inside
    switch (d.shape & 15u) {
        case 1u: { inside = max(abs(p.x), abs(p.y)) - r * 0.9; }
        case 2u: { inside = (abs(p.x) + abs(p.y) - r) * 0.707; }
        case 3u: { inside = max(-p.y - r * 0.6, abs(p.x) * 0.866 + p.y * 0.5 - r * 0.5); }
        case 4u: { inside = max(p.y - r * 0.6, abs(p.x) * 0.866 - p.y * 0.5 - r * 0.5); }
        case 5u: { inside = max(p.x - r * 0.6, abs(p.y) * 0.866 - p.x * 0.5 - r * 0.5); }
        case 6u: { inside = max(-p.x - r * 0.6, abs(p.y) * 0.866 + p.x * 0.5 - r * 0.5); }
        case 7u: { inside = min(segment(p, vec2(r, 0.0)), segment(p, vec2(0.0, r))) - line; }
        case 8u: { inside = min(segment(p, vec2(r, r) * 0.707), segment(p, vec2(r, -r) * 0.707)) - line; }
        case 9u: {
            let cross = min(segment(p, vec2(r, r) * 0.707), segment(p, vec2(r, -r) * 0.707));
            inside = min(cross, min(segment(p, vec2(r, 0.0)), segment(p, vec2(0.0, r)))) - line;
        }
        default: { inside = length(p) - r; }
    }
    if ((d.shape & 16u) == 0u && (d.shape & 15u) < 7u) { inside = abs(inside + line) - line; }
    let a = clamp(0.5 - inside, 0.0, 1.0) * d.color.a;
    if (a < 0.02) { discard; }
    return vec4(d.color.rgb * a, a);
}
