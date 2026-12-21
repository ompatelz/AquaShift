//! Rendering layer on macroquad: low-poly mesh builder, lit+fog shader, GPU ocean, sky.
//! CONTRACT FILE: keep every `pub` signature exactly as written; fill in the bodies.
use macroquad::prelude::*;

/// Per-frame environment shared by every material (lighting, fog, underwater tint).
#[derive(Clone)]
pub struct Env {
    pub cam_pos: Vec3,
    pub time: f32,
    pub fog_color: Vec3,   // linear 0..1
    pub fog_density: f32,  // FogExp2 density
    pub sun_dir: Vec3,     // direction TOWARD the sun, normalized
    pub sun_color: Vec3,
    pub sun_intensity: f32,
    pub hemi_sky: Vec3,
    pub hemi_ground: Vec3,
    pub hemi_intensity: f32,
    pub under: f32,        // 0 = camera above water, 1 = fully submerged
    pub daylight: f32,     // 1 = noon, 0 = night (sky colours + ambient)
    pub cam_fwd: Vec3,     // camera look direction (for culling things behind it)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pass {
    Opaque,   // lit + fogged, depth write
    Alpha,    // vertex-colour alpha blend, unlit, no depth write (beams, shield, rings)
    Additive, // additive blend, unlit, no depth write (particles, sun shafts, glow)
}

use miniquad::{BlendFactor, BlendState, BlendValue, Comparison, Equation, PipelineParams, UniformDesc, UniformType};
use miniquad::{BufferId, BufferLayout, BufferSource, BufferType, BufferUsage, Bindings, Pipeline, PassAction, ShaderMeta, UniformBlockLayout, UniformsSource, VertexAttribute, VertexFormat};
use std::f32::consts::{PI, TAU};

// macroquad's default draw-call capacity is 10000 verts / 5000 indices; geometry() clamps (corrupts) beyond that.
// Keep chunks under both. If main raises Conf.platform.draw_call_*_capacity these can grow.
const MAX_V: usize = 8000;
const MAX_I: usize = 4998;

/// Accumulates flat-shaded triangles in WORLD space (transform applied on the CPU).
/// Internally split into chunks of <= 8000 vertices (macroquad batch limit; u16 indices).
pub struct MeshBuilder { chunks: Vec<Mesh>, n: usize }

fn hash3(p: Vec3) -> f32 {
    let h = (p.dot(vec3(12.9898, 78.233, 37.719))).sin() * 43758.547;
    h - h.floor()
}

/// Per-primitive transform context.
struct Ctx { m: Mat4, nm: Mat3, col: [u8; 4] }

impl MeshBuilder {
    pub fn new() -> Self { MeshBuilder { chunks: Vec::new(), n: 0 } }
    /// Drop all geometry but keep allocations (call once per frame for dynamic builders).
    pub fn clear(&mut self) {
        for c in &mut self.chunks { c.vertices.clear(); c.indices.clear(); }
        self.n = 0;
    }
    pub fn vertex_count(&self) -> usize { self.chunks[..self.n].iter().map(|c| c.vertices.len()).sum() }

    fn ctx(m: &Mat4, col: Color) -> Ctx {
        let m3 = Mat3::from_mat4(*m);
        let nm = if m3.determinant().abs() > 1e-12 { m3.inverse().transpose() } else { Mat3::IDENTITY };
        Ctx { m: *m, nm, col: col.into() }
    }

    /// One flat triangle from world positions + world normal.
    fn push(&mut self, p: [Vec3; 3], n: Vec3, col: [u8; 4]) { self.push3(p, n, [col; 3]); }
    fn push3(&mut self, p: [Vec3; 3], n: Vec3, col: [[u8; 4]; 3]) {
        let full = self.n == 0 || {
            let c = &self.chunks[self.n - 1];
            c.vertices.len() + 3 > MAX_V || c.indices.len() + 3 > MAX_I
        };
        if full {
            self.n += 1;
            if self.chunks.len() < self.n {
                self.chunks.push(Mesh { vertices: Vec::with_capacity(MAX_I), indices: Vec::with_capacity(MAX_I), texture: None });
            }
        }
        let c = &mut self.chunks[self.n - 1];
        let b = c.vertices.len() as u16;
        let nv = n.extend(0.0);
        for (q, cl) in p.into_iter().zip(col) { c.vertices.push(Vertex { position: q, uv: Vec2::ZERO, color: cl, normal: nv }); }
        c.indices.extend_from_slice(&[b, b + 1, b + 2]);
    }

    /// Local-space triangle, winding fixed so its normal points away from `out_of` (a point inside the solid).
    fn tri(&mut self, x: &Ctx, a: Vec3, b: Vec3, c: Vec3, out_of: Vec3) {
        let mut n = (b - a).cross(c - a);
        if n.length_squared() < 1e-14 { return; }
        let (mut b, mut c) = (b, c);
        if n.dot((a + b + c) / 3.0 - out_of) < 0.0 { std::mem::swap(&mut b, &mut c); n = -n; }
        let wn = (x.nm * n).normalize_or_zero();
        self.push([x.m.transform_point3(a), x.m.transform_point3(b), x.m.transform_point3(c)], wn, x.col);
    }
    fn quad_l(&mut self, x: &Ctx, a: Vec3, b: Vec3, c: Vec3, d: Vec3, out_of: Vec3) {
        self.tri(x, a, b, c, out_of);
        self.tri(x, a, c, d, out_of);
    }

    /// Box of full extents `size`.
    pub fn cuboid(&mut self, m: &Mat4, size: Vec3, col: Color) {
        let x = Self::ctx(m, col);
        let h = size * 0.5;
        let v = |sx: f32, sy: f32, sz: f32| vec3(sx * h.x, sy * h.y, sz * h.z);
        let f = [
            [v(1., -1., -1.), v(1., 1., -1.), v(1., 1., 1.), v(1., -1., 1.)],
            [v(-1., -1., -1.), v(-1., 1., -1.), v(-1., 1., 1.), v(-1., -1., 1.)],
            [v(-1., 1., -1.), v(1., 1., -1.), v(1., 1., 1.), v(-1., 1., 1.)],
            [v(-1., -1., -1.), v(1., -1., -1.), v(1., -1., 1.), v(-1., -1., 1.)],
            [v(-1., -1., 1.), v(1., -1., 1.), v(1., 1., 1.), v(-1., 1., 1.)],
            [v(-1., -1., -1.), v(1., -1., -1.), v(1., 1., -1.), v(-1., 1., -1.)],
        ];
        for q in f { self.quad_l(&x, q[0], q[1], q[2], q[3], Vec3::ZERO); }
    }

    fn lathe(&mut self, x: &Ctx, rt: f32, rb: f32, h: f32, sides: usize, caps: bool) {
        let sides = sides.max(3);
        let (yt, yb) = (h * 0.5, -h * 0.5);
        let p = |r: f32, y: f32, k: usize| { let a = k as f32 / sides as f32 * TAU; vec3(r * a.cos(), y, r * a.sin()) };
        for k in 0..sides {
            let (t0, t1, b0, b1) = (p(rt, yt, k), p(rt, yt, k + 1), p(rb, yb, k), p(rb, yb, k + 1));
            // side faces: outward = radial direction at the face's mid-angle
            let am = (k as f32 + 0.5) / sides as f32 * TAU;
            let out = vec3(am.cos(), 0.0, am.sin());
            let c = (t0 + t1 + b0 + b1) * 0.25;
            self.quad_l(x, t0, t1, b1, b0, c - out);
            if caps {
                if rt > 0.0 { self.tri(x, vec3(0., yt, 0.), t0, t1, vec3(0., 0., 0.)); }
                if rb > 0.0 { self.tri(x, vec3(0., yb, 0.), b0, b1, vec3(0., 0., 0.)); }
            }
        }
    }
    /// Y-axis cylinder, y in [-h/2, h/2], radius r_top at +y, r_bot at -y, capped. (three.js CylinderGeometry)
    pub fn cylinder(&mut self, m: &Mat4, r_top: f32, r_bot: f32, h: f32, sides: usize, col: Color) {
        let x = Self::ctx(m, col);
        self.lathe(&x, r_top, r_bot, h, sides, true);
    }
    /// Open-ended, double-sided cylinder for light beams (use with Pass::Alpha / Additive).
    pub fn beam(&mut self, m: &Mat4, r_top: f32, r_bot: f32, h: f32, sides: usize, col: Color) {
        let x = Self::ctx(m, col);
        self.lathe(&x, r_top, r_bot, h, sides, false); // pipelines don't cull, so one side is double-sided
    }
    /// Cone with apex at +h/2, base radius r at -h/2, base capped.
    pub fn cone(&mut self, m: &Mat4, r: f32, h: f32, sides: usize, col: Color) {
        let x = Self::ctx(m, col);
        self.lathe(&x, 0.0, r, h, sides, true);
    }
    pub fn sphere(&mut self, m: &Mat4, r: f32, segs: usize, rings: usize, col: Color) {
        let x = Self::ctx(m, col);
        let (segs, rings) = (segs.max(3), rings.max(2));
        let p = |i: usize, j: usize| {
            let (th, ph) = (i as f32 / segs as f32 * TAU, j as f32 / rings as f32 * PI);
            vec3(r * ph.sin() * th.cos(), r * ph.cos(), r * ph.sin() * th.sin())
        };
        for j in 0..rings { for i in 0..segs {
            self.quad_l(&x, p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1), Vec3::ZERO);
        } }
    }
    /// Low-poly rock / coral blob: icosahedron subdivided `detail` times (0 or 1), radius r.
    /// Vertices should be jittered deterministically per call so rocks are not identical.
    pub fn rock(&mut self, m: &Mat4, r: f32, detail: u32, col: Color) {
        let x = Self::ctx(m, col);
        let t = (1.0 + 5f32.sqrt()) / 2.0;
        let v: Vec<Vec3> = [(-1., t, 0.), (1., t, 0.), (-1., -t, 0.), (1., -t, 0.), (0., -1., t), (0., 1., t), (0., -1., -t), (0., 1., -t), (t, 0., -1.), (t, 0., 1.), (-t, 0., -1.), (-t, 0., 1.)]
            .iter().map(|&(a, b, c)| vec3(a, b, c).normalize()).collect();
        let f: [[usize; 3]; 20] = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
            [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
        let seed = hash3(m.w_axis.truncate() + vec3(r, r * 3.1, 0.7));
        // jitter depends only on the unit direction so shared vertices stay welded
        let jit = |d: Vec3| d * r * (0.8 + 0.4 * hash3(d * 91.7 + Vec3::splat(seed * 57.0)));
        for tri in f {
            let (a, b, c) = (v[tri[0]], v[tri[1]], v[tri[2]]);
            if detail == 0 { self.tri(&x, jit(a), jit(b), jit(c), Vec3::ZERO); continue; }
            let (ab, bc, ca) = ((a + b).normalize(), (b + c).normalize(), (c + a).normalize());
            for [p, q, s] in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] { self.tri(&x, jit(p), jit(q), jit(s), Vec3::ZERO); }
        }
    }
    pub fn octahedron(&mut self, m: &Mat4, r: f32, col: Color) {
        let x = Self::ctx(m, col);
        let (px, nx, py, ny, pz, nz) = (vec3(r, 0., 0.), vec3(-r, 0., 0.), vec3(0., r, 0.), vec3(0., -r, 0.), vec3(0., 0., r), vec3(0., 0., -r));
        for (a, b) in [(px, pz), (pz, nx), (nx, nz), (nz, px)] {
            self.tri(&x, py, a, b, Vec3::ZERO);
            self.tri(&x, ny, a, b, Vec3::ZERO);
        }
    }
    /// Torus around local Z axis (ring faces +z, like three.js TorusGeometry). `arc` in radians (TAU = full).
    pub fn torus(&mut self, m: &Mat4, big_r: f32, tube_r: f32, radial: usize, tubular: usize, arc: f32, col: Color) {
        let x = Self::ctx(m, col);
        let (radial, tubular) = (radial.max(3), tubular.max(1));
        let p = |j: usize, i: usize| {
            let (u, v) = (j as f32 / tubular as f32 * arc, i as f32 / radial as f32 * TAU);
            let rr = big_r + tube_r * v.cos();
            vec3(rr * u.cos(), rr * u.sin(), tube_r * v.sin())
        };
        for j in 0..tubular { for i in 0..radial {
            let um = (j as f32 + 0.5) / tubular as f32 * arc;
            let centre = vec3(big_r * um.cos(), big_r * um.sin(), 0.0);
            self.quad_l(&x, p(j, i), p(j + 1, i), p(j + 1, i + 1), p(j, i + 1), centre);
        } }
    }
    /// Camera-facing quad of half-size `size` (for particles); `right`/`up` are the camera basis vectors.
    pub fn billboard(&mut self, pos: Vec3, size: f32, right: Vec3, up: Vec3, col: Color) {
        // soft round sprite: opaque centre fading to transparent rim (octagon fan)
        let (c, rim): ([u8; 4], [u8; 4]) = (col.into(), Color::new(col.r, col.g, col.b, 0.0).into());
        let n = right.cross(up);
        let pt = |i: usize| { let a = i as f32 * std::f32::consts::TAU / 8.0; pos + right * (a.cos() * size) + up * (a.sin() * size) };
        for i in 0..8 { self.push3([pos, pt(i), pt(i + 1)], n, [c, rim, rim]); }
    }
    /// Flat quad from 4 world-space corners (counter-clockwise seen from the normal side), flat-shaded.
    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: Color) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let col: [u8; 4] = col.into();
        self.push([a, b, c], n, col);
        self.push([a, c, d], n, col);
    }
}

// ---------------------------------------------------------------- shaders

const SKY_FN: &str = r#"
vec3 skyCol(vec3 dir, float dl, vec3 sun) {
    float h = clamp(dir.y, -1.0, 1.0);
    float day = smoothstep(0.1, 0.6, dl);
    vec3 hz = mix(vec3(0.02, 0.04, 0.10), vec3(0.72, 0.85, 0.95), day);
    vec3 zn = mix(vec3(0.004, 0.01, 0.035), vec3(0.16, 0.40, 0.80), day);
    float t = pow(clamp(h, 0.0, 1.0), 0.55);
    vec3 c = mix(hz, zn, t);
    float dusk = clamp(1.0 - abs(dl - 0.35) / 0.15, 0.0, 1.0);
    float sd = max(dot(normalize(vec3(dir.x, 0.0, dir.z) + 1e-4), normalize(vec3(sun.x, 0.0, sun.z) + 1e-4)), 0.0);
    c = mix(c, vec3(1.0, 0.5, 0.22), clamp(dusk * (pow(sd, 2.0) * 0.85 + 0.15) * (1.0 - t), 0.0, 1.0));
    return mix(c, hz * 0.6, clamp(-h * 3.0, 0.0, 1.0));
}
"#;

const COMMON_U: &str = "uniform vec3 CamPos; uniform vec3 FogColor; uniform float FogDensity; uniform vec3 SunDir; uniform vec3 SunColor; uniform vec3 HemiSky; uniform vec3 HemiGround; uniform float Under; uniform float Daylight; uniform float Time; uniform vec2 Off;";

// Static meshes bypass macroquad's batcher (which re-uploads every frame) and live in GPU buffers.
const STATIC_VS: &str = r#"#version 100
attribute vec3 position; attribute vec4 color0; attribute vec4 normal;
varying vec4 vCol; varying vec3 vN; varying float vD;
uniform mat4 Projection; uniform vec3 CamPos;
void main() {
    vCol = color0 / 255.0; vN = normal.xyz; vD = distance(position, CamPos);
    gl_Position = Projection * vec4(position, 1.0);
}"#;

#[repr(C)]
struct OceanUniforms { proj: [f32; 16], model: [f32; 16], off: [f32; 2], cam: [f32; 3], fog: [f32; 3], fog_d: f32, sun_dir: [f32; 3], sun: [f32; 3], hemi_sky: [f32; 3], hemi_gnd: [f32; 3], under: f32, day: f32, time: f32 }

#[repr(C)]
struct StaticUniforms { proj: [f32; 16], cam: [f32; 3], fog: [f32; 3], fog_d: f32, sun_dir: [f32; 3], sun: [f32; 3], hemi_sky: [f32; 3], hemi_gnd: [f32; 3] }

struct StaticGpu { chunks: Vec<(BufferId, BufferId, i32)>, cpu: MeshBuilder }

const MESH_VS: &str = r#"#version 100
attribute vec3 position; attribute vec4 color0; attribute vec4 normal;
varying vec4 vCol; varying vec3 vN; varying float vD;
uniform mat4 Model; uniform mat4 Projection; uniform vec3 CamPos;
void main() {
    vec4 w = Model * vec4(position, 1.0);
    vCol = color0 / 255.0; vN = normal.xyz; vD = distance(w.xyz, CamPos);
    gl_Position = Projection * w;
}"#;

fn opaque_fs() -> String {
    format!(r#"#version 100
precision highp float;
varying vec4 vCol; varying vec3 vN; varying float vD;
{COMMON_U}
void main() {{
    vec3 n = normalize(vN);
    vec3 hemi = mix(HemiGround, HemiSky, n.y * 0.5 + 0.5);
    vec3 lit = hemi + SunColor * max(dot(n, SunDir), 0.0);
    vec3 c = vCol.rgb * lit;
    c = c / (1.0 + 0.12 * c);
    float f = vD * FogDensity;
    c = mix(c, FogColor, 1.0 - exp(-f * f));
    gl_FragColor = vec4(c, vCol.a);
}}"#)
}

const FLAT_FS: &str = r#"#version 100
precision mediump float;
varying vec4 vCol; varying vec3 vN; varying float vD;
void main() { gl_FragColor = vCol; }"#;

const OCEAN_VS: &str = r#"#version 100
precision highp float;
attribute vec3 position;
varying vec3 vW; varying vec3 vN; varying float vS;
uniform mat4 Model; uniform mat4 Projection; uniform vec2 Off; uniform float Time;
void main() {
    float x = position.x + Off.x, z = position.z + Off.y, t = Time;
    float d = sqrt(x * x + z * z);
    float amp = mix(0.55, 1.35, clamp((d - 120.0) / 360.0, 0.0, 1.0)) + 1.5 * clamp((d - 600.0) / 500.0, 0.0, 1.0);
    float a1 = x * 0.045 + t * 1.35, a2 = z * 0.052 + t * 1.15, a3 = (x + z) * 0.085 - t * 1.85;
    float s = sin(a1) * 0.55 + cos(a2) * 0.45 + sin(a3) * 0.24;
    float dsx = cos(a1) * 0.045 * 0.55 + cos(a3) * 0.085 * 0.24;
    float dsz = -sin(a2) * 0.052 * 0.45 + cos(a3) * 0.085 * 0.24;
    float dk = (d > 120.0 && d < 480.0) ? 0.8 / 360.0 / d : ((d > 600.0 && d < 1100.0) ? 1.5 / 500.0 / d : 0.0); // d(amp)/dx = dk * x
    vec3 nn = vec3(-(dsx * amp + s * dk * x), 1.0, -(dsz * amp + s * dk * z));
    vN = normalize(nn); vS = s; vW = vec3(x, s * amp, z);
    gl_Position = Projection * Model * vec4(vW, 1.0);
}"#;

fn ocean_fs() -> String {
    format!(r#"#version 100
precision highp float;
varying vec3 vW; varying vec3 vN; varying float vS;
{COMMON_U}
{SKY_FN}
void main() {{
    vec3 V = CamPos - vW; float dist = length(V); V /= dist;
    float fg = dist * FogDensity; float fogF = 1.0 - exp(-fg * fg);
    float dl = 0.35 + 0.65 * Daylight;
    if (Under > 0.5 && CamPos.y < vW.y) {{
        vec3 c = mix(vec3(0.40, 0.80, 0.90), FogColor * 1.5 + 0.15, 0.3) * dl;
        gl_FragColor = vec4(mix(c, FogColor, fogF * 0.7), 0.78);
        return;
    }}
    vec3 N = normalize(vN);
    {{ // fine ripples the coarse mesh cannot carry; fade with distance to avoid shimmer
        vec2 p = vW.xz; float rf = 1.0 - smoothstep(40.0, 260.0, dist);
        float rx = cos(p.x * 1.9 + Time * 1.7) * 0.5 + cos((p.x + p.y) * 2.9 - Time * 2.3) * 0.5 + cos(p.x * 5.3 + p.y * 3.1 + Time * 3.1) * 0.25;
        float rz = cos(p.y * 2.3 - Time * 1.4) * 0.5 + cos((p.x - p.y) * 3.3 + Time * 2.1) * 0.5 + cos(p.y * 5.7 - p.x * 2.7 - Time * 2.7) * 0.25;
        N = normalize(N + vec3(rx, 0.0, rz) * 0.05 * rf);
    }}
    float ndv = max(dot(N, V), 0.0);
    float fres = 0.04 + 0.96 * pow(1.0 - ndv, 4.0);
    vec3 R = reflect(-V, N); R.y = abs(R.y);
    vec3 refl = skyCol(R, Daylight, SunDir);
    float tt = clamp(0.25 + 0.45 * vS + 0.35 * ndv, 0.0, 1.0);
    vec3 body = mix(vec3(0.02, 0.15, 0.30), vec3(0.05, 0.56, 0.62), tt) * (0.25 + 0.75 * Daylight);
    float shallow = max(1.0 - smoothstep(70.0, 250.0, length(vW.xz)), 1.0 - smoothstep(60.0, 170.0, length(vW.xz - vec2(-175.0, 165.0))));
    body = mix(body, vec3(0.12, 0.78, 0.74) * (0.3 + 0.7 * Daylight), shallow * 0.55);
    float open = smoothstep(420.0, 1100.0, length(vW.xz));
    body = mix(body, vec3(0.01, 0.10, 0.27) * (0.3 + 0.7 * Daylight) + vec3(0.0, 0.16, 0.22) * max(vS, 0.0) * Daylight, open * 0.8); // deep open-sea blue
    float patchy = sin(vW.x * 0.013 + Time * 0.09) * sin(vW.z * 0.017 - Time * 0.07) + 0.5 * sin((vW.x - vW.z) * 0.031);
    body *= 1.0 + 0.11 * patchy; // drifting light/shade so big water isn't one flat colour
    body += vec3(0.0, 0.10, 0.08) * smoothstep(0.3, 1.0, vS) * Daylight; // light scattering in crests
    body += vec3(0.02, 0.22, 0.18) * pow(max(dot(V, -SunDir * vec3(1.0, -1.0, 1.0)), 0.0), 3.0) * smoothstep(-0.2, 0.9, vS) * Daylight; // sun through the wave backs
    vec3 col = mix(body, refl, fres);
    float sh = max(dot(N, normalize(SunDir + V)), 0.0);
    vec2 cell = floor(vW.xz * 1.4);
    float twinkle = step(0.93, fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453 + Time * 0.6));
    col += SunColor * (pow(sh, 300.0) * 2.2 + pow(sh, 40.0) * 0.18 + pow(sh, 60.0) * twinkle * 1.4 * (1.0 - smoothstep(60.0, 320.0, dist))) * smoothstep(0.0, 0.2, SunDir.y);
    float foam = smoothstep(0.78, 1.05, vS + 0.08 * sin(vW.x * 0.9 + Time * 2.0) * sin(vW.z * 0.7 - Time * 1.6)) * (1.0 - fogF);
    col = mix(col, vec3(0.92, 0.97, 1.0) * dl, foam * 0.8);
    col = mix(col, FogColor, fogF);
    gl_FragColor = vec4(col, clamp(0.8 + 0.2 * fres + 0.3 * foam, 0.0, 1.0));
}}"#)
}

const SKY_VS: &str = r#"#version 100
attribute vec3 position;
varying vec3 vDir;
uniform mat4 Model; uniform mat4 Projection; uniform vec3 CamPos;
void main() {
    vDir = position;
    // .xyww pins depth to the far plane so the dome is always behind everything
    gl_Position = (Projection * Model * vec4(position * 50.0 + CamPos, 1.0)).xyww;
}"#;

fn sky_fs() -> String {
    format!(r#"#version 100
precision highp float;
varying vec3 vDir;
{COMMON_U}
{SKY_FN}
void main() {{
    vec3 d = normalize(vDir);
    vec3 c = skyCol(d, Daylight, SunDir);
    float sd = dot(d, SunDir);
    float vis = smoothstep(-0.05, 0.05, SunDir.y);
    c += vec3(1.0, 0.95, 0.8) * (smoothstep(0.9994, 0.9998, sd) * 3.0 + pow(max(sd, 0.0), 48.0) * 0.35) * vis;
    vec3 sp = floor(d * 420.0);
    float h = fract(sin(dot(sp, vec3(12.9898, 78.233, 37.719))) * 43758.5453);
    c += vec3(step(0.9985, h)) * (1.0 - smoothstep(0.05, 0.4, Daylight)) * step(0.02, d.y);
    c = mix(c, FogColor, smoothstep(0.2, 0.5, Under));
    gl_FragColor = vec4(c, 1.0);
}}"#)
}

// ---------------------------------------------------------------- Gfx

/// Owns shaders/materials. Create once after the window exists.
pub struct Gfx {
    opaque: Material, alpha: Material, additive: Material, sky: Material,
    ocean_gpu: (BufferId, BufferId, i32), ocean_pipe: Pipeline, sky_mesh: Mesh, statics: Vec<StaticGpu>, static_pipe: Pipeline, env: Option<Env>,
}

const OCEAN_CELLS: usize = 160;
const OCEAN_SIZE: f32 = 2000.0;

/// Run `f` (which queues macroquad draws) with depth writes disabled; flushes so the mask applies only to them.
fn no_depth_write(f: impl FnOnce()) {
    unsafe {
        get_internal_gl().flush();
        miniquad::gl::glDepthMask(0);
        f();
        get_internal_gl().flush();
        miniquad::gl::glDepthMask(1);
    }
}

fn grid_vert(x: f32, z: f32) -> Vertex { Vertex { position: vec3(x, 0.0, z), uv: Vec2::ZERO, color: [255; 4], normal: Vec4::ZERO } }

impl Gfx {
    pub fn new() -> Gfx {
        let uniforms = || {
            use UniformType::*;
            [("CamPos", Float3), ("FogColor", Float3), ("FogDensity", Float1), ("SunDir", Float3), ("SunColor", Float3),
             ("HemiSky", Float3), ("HemiGround", Float3), ("Under", Float1), ("Daylight", Float1), ("Time", Float1), ("Off", Float2)]
                .iter().map(|&(n, t)| UniformDesc::new(n, t)).collect::<Vec<_>>()
        };
        // miniquad only enables the depth TEST when depth_write is true (and never touches glDepthMask),
        // so every material says true; "no write" passes switch the mask off around their draws (see no_depth_write).
        let mk = |vs: &str, fs: &str, blend: Option<BlendState>| {
            load_material(
                ShaderSource::Glsl { vertex: vs, fragment: fs },
                MaterialParams {
                    pipeline_params: PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: blend, ..Default::default() },
                    uniforms: uniforms(),
                    ..Default::default()
                },
            ).unwrap_or_else(|e| panic!("shader compile failed: {e:?}"))
        };
        let alpha_blend = Some(BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha)));
        let add_blend = Some(BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::One));
        let (ofs, ocfs, sfs) = (opaque_fs(), ocean_fs(), sky_fs());

        // ocean grid: one GPU-resident vertex/index buffer pair (u16: 161*161 verts), drawn with ocean_pipe
        let cell = OCEAN_SIZE / OCEAN_CELLS as f32;
        let mut ov = Vec::with_capacity((OCEAN_CELLS + 1) * (OCEAN_CELLS + 1));
        for r in 0..=OCEAN_CELLS { for c in 0..=OCEAN_CELLS {
            ov.push(grid_vert(-OCEAN_SIZE / 2.0 + c as f32 * cell, -OCEAN_SIZE / 2.0 + r as f32 * cell));
        } }
        let mut oi: Vec<u16> = Vec::with_capacity(OCEAN_CELLS * OCEAN_CELLS * 6);
        let w = (OCEAN_CELLS + 1) as u16;
        for r in 0..OCEAN_CELLS as u16 { for c in 0..OCEAN_CELLS as u16 {
            let i = r * w + c;
            oi.extend_from_slice(&[i, i + 1, i + w + 1, i, i + w + 1, i + w]);
        } }

        // unit sphere for the sky
        let mut sky_mesh = Mesh { vertices: Vec::new(), indices: Vec::new(), texture: None };
        let (sg, rg) = (24usize, 16usize);
        for j in 0..=rg { for i in 0..=sg {
            let (th, ph) = (i as f32 / sg as f32 * TAU, j as f32 / rg as f32 * PI);
            sky_mesh.vertices.push(Vertex { position: vec3(ph.sin() * th.cos(), ph.cos(), ph.sin() * th.sin()), uv: Vec2::ZERO, color: [255; 4], normal: Vec4::ZERO });
        } }
        for j in 0..rg { for i in 0..sg {
            let a = (j * (sg + 1) + i) as u16; let b = a + (sg + 1) as u16;
            sky_mesh.indices.extend_from_slice(&[a, a + 1, b + 1, a, b + 1, b]);
        } }

        let static_pipe = unsafe {
            use UniformType::*;
            let ctx = &mut *get_internal_gl().quad_context;
            let shader = ctx.new_shader(
                ShaderSource::Glsl { vertex: STATIC_VS, fragment: &ofs },
                ShaderMeta {
                    images: vec![],
                    uniforms: UniformBlockLayout { uniforms: vec![
                        UniformDesc::new("Projection", Mat4), UniformDesc::new("CamPos", Float3), UniformDesc::new("FogColor", Float3),
                        UniformDesc::new("FogDensity", Float1), UniformDesc::new("SunDir", Float3), UniformDesc::new("SunColor", Float3),
                        UniformDesc::new("HemiSky", Float3), UniformDesc::new("HemiGround", Float3)] },
                },
            ).unwrap_or_else(|e| panic!("static shader failed: {e:?}"));
            ctx.new_pipeline(
                &[BufferLayout::default()],
                &[VertexAttribute::new("position", VertexFormat::Float3), VertexAttribute::new("texcoord", VertexFormat::Float2),
                  VertexAttribute::new("color0", VertexFormat::Byte4), VertexAttribute::new("normal", VertexFormat::Float4)],
                shader,
                PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, ..Default::default() },
            )
        };

        let (ocean_gpu, ocean_pipe) = unsafe {
            use UniformType::*;
            let ctx = &mut *get_internal_gl().quad_context;
            let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&ov));
            let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&oi));
            let shader = ctx.new_shader(
                ShaderSource::Glsl { vertex: OCEAN_VS, fragment: &ocfs },
                ShaderMeta {
                    images: vec![],
                    uniforms: UniformBlockLayout { uniforms: vec![
                        UniformDesc::new("Projection", Mat4), UniformDesc::new("Model", Mat4), UniformDesc::new("Off", Float2),
                        UniformDesc::new("CamPos", Float3), UniformDesc::new("FogColor", Float3), UniformDesc::new("FogDensity", Float1),
                        UniformDesc::new("SunDir", Float3), UniformDesc::new("SunColor", Float3), UniformDesc::new("HemiSky", Float3),
                        UniformDesc::new("HemiGround", Float3), UniformDesc::new("Under", Float1), UniformDesc::new("Daylight", Float1),
                        UniformDesc::new("Time", Float1)] },
                },
            ).unwrap_or_else(|e| panic!("ocean shader failed: {e:?}"));
            let pipe = ctx.new_pipeline(
                &[BufferLayout::default()],
                &[VertexAttribute::new("position", VertexFormat::Float3), VertexAttribute::new("texcoord", VertexFormat::Float2),
                  VertexAttribute::new("color0", VertexFormat::Byte4), VertexAttribute::new("normal", VertexFormat::Float4)],
                shader,
                PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, color_blend: alpha_blend.clone(), ..Default::default() },
            );
            ((vb, ib, oi.len() as i32), pipe)
        };

        Gfx {
            static_pipe, env: None,
            opaque: mk(MESH_VS, &ofs, None),
            alpha: mk(MESH_VS, FLAT_FS, alpha_blend.clone()),
            additive: mk(MESH_VS, FLAT_FS, add_blend),
            sky: mk(SKY_VS, &sfs, None),
            ocean_gpu, ocean_pipe, sky_mesh, statics: Vec::new(),
        }
    }

    fn set_env(m: &Material, e: &Env) {
        m.set_uniform("CamPos", e.cam_pos);
        m.set_uniform("FogColor", e.fog_color);
        m.set_uniform("FogDensity", e.fog_density);
        m.set_uniform("SunDir", e.sun_dir.normalize_or_zero());
        m.set_uniform("SunColor", e.sun_color * e.sun_intensity);
        m.set_uniform("HemiSky", e.hemi_sky * e.hemi_intensity);
        m.set_uniform("HemiGround", e.hemi_ground * e.hemi_intensity);
        m.set_uniform("Under", e.under);
        m.set_uniform("Daylight", e.daylight);
        m.set_uniform("Time", e.time);
    }

    /// Upload `env` to all materials. Call once per frame AFTER `set_camera`, before any draw call.
    pub fn begin(&mut self, env: &Env) {
        self.env = Some(env.clone());
        for m in [&self.opaque, &self.alpha, &self.additive, &self.sky] { Self::set_env(m, env); }
    }

    fn mat(&self, pass: Pass) -> &Material {
        match pass { Pass::Opaque => &self.opaque, Pass::Alpha => &self.alpha, Pass::Additive => &self.additive }
    }

    fn draw_chunks(&self, b: &MeshBuilder, pass: Pass) {
        if b.n == 0 { return; }
        let go = || {
            gl_use_material(self.mat(pass));
            for c in &b.chunks[..b.n] { if !c.indices.is_empty() { draw_mesh(c); } }
            gl_use_default_material();
        };
        if pass == Pass::Opaque { go() } else { no_depth_write(go) }
    }

    /// Draw a builder with the given pass. Safe to call with an empty builder.
    pub fn draw(&self, b: &MeshBuilder, pass: Pass) { self.draw_chunks(b, pass); }

    /// Sky dome centred on env.cam_pos (gradient horizon->zenith driven by env.daylight, plus sun disc).
    /// When env.under > 0.5 it must not look like open sky (fade to fog colour). Draw FIRST each frame.
    pub fn draw_sky(&self, _env: &Env) {
        gl_use_material(&self.sky);
        draw_mesh(&self.sky_mesh);
        gl_use_default_material();
    }

    /// 1400x1400 ocean plane (>=160x160 cells) following the camera snapped to whole grid cells (3 cells =
    /// 26.25 units, so vertices never swim), displaced in the VERTEX shader with exactly common::wave_height.
    /// Draw after opaque geometry.
    pub fn draw_ocean(&self, env: &Env) {
        let snap = OCEAN_SIZE / OCEAN_CELLS as f32 * 3.0;
        let off = [(env.cam_pos.x / snap).round() * snap, (env.cam_pos.z / snap).round() * snap];
        unsafe {
            let mut gl = get_internal_gl();
            gl.flush();
            let proj = gl.quad_gl.get_projection_matrix();
            let (w, h) = miniquad::window::screen_size();
            let u = OceanUniforms {
                proj: proj.to_cols_array(), model: Mat4::IDENTITY.to_cols_array(), off, cam: env.cam_pos.to_array(),
                fog: env.fog_color.to_array(), fog_d: env.fog_density, sun_dir: env.sun_dir.normalize_or_zero().to_array(),
                sun: (env.sun_color * env.sun_intensity).to_array(), hemi_sky: (env.hemi_sky * env.hemi_intensity).to_array(),
                hemi_gnd: (env.hemi_ground * env.hemi_intensity).to_array(), under: env.under, day: env.daylight, time: env.time,
            };
            let (vb, ib, n) = self.ocean_gpu;
            let ctx = &mut *gl.quad_context;
            ctx.begin_default_pass(PassAction::Nothing);
            ctx.apply_pipeline(&self.ocean_pipe);
            ctx.apply_viewport(0, 0, w as i32, h as i32);
            ctx.apply_scissor_rect(0, 0, w as i32, h as i32);
            ctx.apply_bindings(&Bindings { vertex_buffers: vec![vb], index_buffer: ib, images: vec![] });
            ctx.apply_uniforms(UniformsSource::table(&u));
            miniquad::gl::glDepthMask(0); // transparent water must not write depth
            ctx.draw(0, n, 1);
            miniquad::gl::glDepthMask(1);
            ctx.end_render_pass();
        }
    }

    /// Hand a builder over once; it is copied into GPU buffers (u16 indices, <= 12 builder chunks per buffer).
    pub fn upload_static(&mut self, b: MeshBuilder) -> StaticId {
        let mut chunks = Vec::new();
        let ctx = unsafe { &mut *get_internal_gl().quad_context };
        for group in b.chunks[..b.n].chunks(12) {
            let (mut v, mut i) = (Vec::new(), Vec::new());
            for c in group {
                let base = v.len() as u16;
                v.extend_from_slice(&c.vertices);
                i.extend(c.indices.iter().map(|x| x + base));
            }
            if i.is_empty() { continue; }
            let vb = ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&v));
            let ib = ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&i));
            chunks.push((vb, ib, i.len() as i32));
        }
        self.statics.push(StaticGpu { chunks, cpu: b });
        StaticId(self.statics.len() - 1)
    }
    /// Draw a mesh handed over via upload_static (Opaque: GPU-resident, no per-frame copy; other passes use the CPU path).
    pub fn draw_static(&self, id: StaticId, pass: Pass) {
        let st = &self.statics[id.0];
        let Some(e) = self.env.as_ref().filter(|_| pass == Pass::Opaque) else { return self.draw_chunks(&st.cpu, pass) };
        unsafe {
            let mut gl = get_internal_gl();
            gl.flush();
            let proj = gl.quad_gl.get_projection_matrix();
            let (w, h) = miniquad::window::screen_size();
            let u = StaticUniforms {
                proj: proj.to_cols_array(), cam: e.cam_pos.to_array(), fog: e.fog_color.to_array(), fog_d: e.fog_density,
                sun_dir: e.sun_dir.normalize_or_zero().to_array(), sun: (e.sun_color * e.sun_intensity).to_array(),
                hemi_sky: (e.hemi_sky * e.hemi_intensity).to_array(), hemi_gnd: (e.hemi_ground * e.hemi_intensity).to_array(),
            };
            let ctx = &mut *gl.quad_context;
            ctx.begin_default_pass(PassAction::Nothing);
            ctx.apply_pipeline(&self.static_pipe);
            ctx.apply_viewport(0, 0, w as i32, h as i32);
            ctx.apply_scissor_rect(0, 0, w as i32, h as i32);
            for &(vb, ib, n) in &st.chunks {
                ctx.apply_bindings(&Bindings { vertex_buffers: vec![vb], index_buffer: ib, images: vec![] });
                ctx.apply_uniforms(UniformsSource::table(&u));
                ctx.draw(0, n, 1);
            }
            ctx.end_render_pass();
        }
    }
}

#[derive(Clone, Copy)]
pub struct StaticId(pub usize);
