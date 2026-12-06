//! Player amphibious boat/submarine and AI rival boats, drawn through MeshBuilder.
//! Local space: bow points to -Z, up is +Y. Hulls are lofted from cross-section rings.
use crate::common::*;
use crate::gfx::*;
use macroquad::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

pub struct VehiclePose {
    pub pos: Vec3, pub yaw: f32, pub pitch: f32, pub roll: f32,
    pub transform_t: f32, // 0 boat .. 1 submarine
    pub night: f32,       // 0 day .. 1 dark: switches on lights
    pub speed: f32, pub time: f32, pub shield: bool, pub boosting: bool,
}

fn tr(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_translation(vec3(x, y, z)) }
fn alpha(c: Color, a: f32) -> Color { Color::new(c.r, c.g, c.b, a) }
fn mix(a: Color, b: Color, t: f32) -> Color { Color::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t), 1.0) }

/// Quad from local points; winding is fixed so the normal faces `hint` (a local direction).
fn q(o: &mut MeshBuilder, m: &Mat4, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: Color, hint: Vec3) {
    let (a, b, c, d) = (m.transform_point3(a), m.transform_point3(b), m.transform_point3(c), m.transform_point3(d));
    if (b - a).cross(c - a).dot(m.transform_vector3(hint)) < 0.0 { o.quad(a, d, c, b, col) } else { o.quad(a, b, c, d, col) }
}

/// Thin cylinder between two local points.
fn rod(o: &mut MeshBuilder, m: &Mat4, a: Vec3, b: Vec3, r: f32, col: Color) {
    let d = b - a;
    let l = d.length();
    if l < 1e-4 { return; }
    o.cylinder(&(*m * Mat4::from_translation((a + b) * 0.5) * Mat4::from_quat(Quat::from_rotation_arc(Vec3::Y, d / l))), r, r, l, 5, col);
}

// ---------------------------------------------------------------- lofted hull
const N: usize = 17;
/// Half-section profile, keel to sheer: (fraction of half-beam, fraction of height).
const FR: [(f32, f32); 5] = [(0.0, 0.0), (0.5, 0.16), (0.84, 0.5), (0.94, 0.72), (1.0, 1.0)];

struct Hull { bow: f32, stern: f32, beam: f32, sheer: f32, rise: f32, keel: f32, lower: Color, mid: Color, trim: Color }

impl Hull {
    fn s(&self, z: f32) -> f32 {
        let zb = self.bow + (self.stern - self.bow) * 0.5;
        ((zb - z) / (zb - self.bow)).clamp(0.0, 1.0)
    }
    fn w(&self, z: f32) -> f32 { self.beam * (1.0 - self.s(z).powf(1.8)) }
    fn ys(&self, z: f32) -> f32 { self.sheer + self.rise * self.s(z).powf(2.2) }
    fn yk(&self, z: f32) -> f32 {
        let a = ((z - (self.stern - 2.2)).max(0.0) / 2.2).min(1.0);
        lerp(self.keel + 0.17 * a * a, self.ys(z) - 0.08, self.s(z).powf(1.4))
    }
    /// Right-hand (+x) ring, keel to sheer.
    fn ring(&self, z: f32) -> [Vec3; 5] {
        let (w, yk, ys) = (self.w(z), self.yk(z), self.ys(z));
        std::array::from_fn(|j| vec3(w * FR[j].0, yk + (ys - yk) * FR[j].1, z))
    }
    fn z(&self, i: usize) -> f32 { self.bow + (self.stern - self.bow) * i as f32 / (N - 1) as f32 }
}

fn mir(p: Vec3, sx: f32) -> Vec3 { vec3(p.x * sx, p.y, p.z) }

/// Hull sides, transom and deck. `well`: cockpit starts at this z (None = fully decked).
fn draw_hull(o: &mut MeshBuilder, m: &Mat4, h: &Hull, stripe: Color, well: Option<f32>, deck: Color, floor: Color) {
    let rings: [[Vec3; 5]; N] = std::array::from_fn(|i| h.ring(h.z(i)));
    let cols = [h.lower, h.mid, stripe, h.mid];
    for i in 0..N - 1 {
        let (z0, z1) = (h.z(i), h.z(i + 1));
        for sx in [-1.0f32, 1.0] {
            for j in 0..4 {
                let hint = vec3(sx, if j == 0 { -1.5 } else { 0.0 }, 0.0);
                q(o, m, mir(rings[i][j], sx), mir(rings[i][j + 1], sx), mir(rings[i + 1][j + 1], sx), mir(rings[i + 1][j], sx), cols[j], hint);
            }
            let inboard = well.map_or(false, |wz| 0.5 * (z0 + z1) >= wz);
            let (w0, w1, y0, y1) = (h.w(z0), h.w(z1), h.ys(z0), h.ys(z1));
            if !inboard {
                // foredeck with a crowned centre line and a cyan gunwale edge
                let pt = |w: f32, y: f32, f: f32, z: f32| vec3(sx * w * f, y + 0.1 * (1.0 - f * f), z);
                let fs = [(1.0, h.trim), (0.93, h.mid), (0.55, deck)];
                for (k, &(f, c)) in fs.iter().enumerate() {
                    let f2 = if k + 1 < fs.len() { fs[k + 1].0 } else { 0.0 };
                    q(o, m, pt(w0, y0, f, z0), pt(w1, y1, f, z1), pt(w1, y1, f2, z1), pt(w0, y0, f2, z0), c, Vec3::Y);
                }
            } else {
                let (i0, i1, fl) = (w0 - 0.14, w1 - 0.14, 0.2);
                q(o, m, vec3(sx * w0, y0, z0), vec3(sx * w1, y1, z1), vec3(sx * i1, y1, z1), vec3(sx * i0, y0, z0), h.trim, Vec3::Y);
                q(o, m, vec3(sx * i0, y0, z0), vec3(sx * i1, y1, z1), vec3(sx * i1, fl, z1), vec3(sx * i0, fl, z0), h.mid, vec3(-sx, 0.0, 0.0));
                if sx > 0.0 {
                    q(o, m, vec3(-i0, fl, z0), vec3(i0, fl, z0), vec3(i1, fl, z1), vec3(-i1, fl, z1), floor, Vec3::Y);
                }
            }
        }
    }
    let r = &rings[N - 1];
    for j in 0..4 { q(o, m, r[j], r[j + 1], mir(r[j + 1], -1.0), mir(r[j], -1.0), cols[j], Vec3::Z); }
    // inside face of the transom so the cockpit has a back wall
    let zs = h.stern - 0.01;
    q(o, m, vec3(-r[4].x + 0.14, 0.2, zs), vec3(r[4].x - 0.14, 0.2, zs), vec3(r[4].x - 0.14, r[4].y, zs), vec3(-r[4].x + 0.14, r[4].y, zs), h.mid, -Vec3::Z);
}

/// Glowing seam lines on the hull (alpha builder).
fn draw_seams(a: &mut MeshBuilder, m: &Mat4, h: &Hull, t: f32) {
    let col = Color::new(0.0, 0.92, 1.0, 0.9 * t);
    for sx in [-1.0f32, 1.0] {
        for i in 0..N - 1 {
            let (r0, r1) = (h.ring(h.z(i)), h.ring(h.z(i + 1)));
            let o = vec3(0.03, 0.0, 0.0);
            let (p0, p1) = (mir(r0[1] + o, sx), mir(r1[1] + o, sx));
            q(a, m, p0, p1, p1 + Vec3::Y * 0.07, p0 + Vec3::Y * 0.07, col, vec3(sx, 0.0, 0.0));
        }
        for z in [-2.3f32, -1.0, 0.3, 1.6, 2.7] {
            let (r0, r1) = (h.ring(z), h.ring(z + 0.09));
            for j in 0..4 {
                let off = vec3(0.03, if j == 0 { -0.03 } else { 0.0 }, 0.0);
                q(a, m, mir(r0[j] + off, sx), mir(r0[j + 1] + off, sx), mir(r1[j + 1] + off, sx), mir(r1[j] + off, sx), col, vec3(sx, if j == 0 { -1.5 } else { 0.0 }, 0.0));
            }
        }
    }
}

fn prop(o: &mut MeshBuilder, m: &Mat4, pos: Vec3, spin: f32, col: Color, hub: Color) {
    let b = *m * Mat4::from_translation(pos);
    for k in 0..3 {
        let rot = Mat4::from_rotation_z(spin + k as f32 * 2.0 * PI / 3.0);
        o.cuboid(&(b * rot * tr(0.0, 0.26, 0.0) * Mat4::from_rotation_y(0.5)), vec3(0.13, 0.5, 0.03), col);
    }
    o.sphere(&(b * Mat4::from_scale(vec3(1.0, 1.0, 1.5))), 0.1, 6, 4, hub);
}

pub fn draw_player(o: &mut MeshBuilder, a: &mut MeshBuilder, p: &VehiclePose) {
    let base = tr(p.pos.x, p.pos.y, p.pos.z) * Mat4::from_euler(EulerRot::YXZ, p.yaw, p.pitch, p.roll);
    let m = &base;
    let (white, navy, cyan, teak, chrome, seat) = (hex(0xf4f8fc), hex(0x0b2545), hex(0x00d9ff), hex(0x9c6644), hex(0xdbe7f0), hex(0x1d3557));
    let t = p.transform_t;
    let h = Hull { bow: -4.1, stern: 3.0, beam: 1.5, sheer: 0.5, rise: 0.5, keel: -0.55, lower: hex(0x27486b), mid: white, trim: cyan };
    let wz = h.z(8);
    draw_hull(o, m, &h, mix(navy, cyan, t), Some(wz), hex(0xe3ebf2), teak);

    // console, display, wheel
    o.cuboid(&(base * tr(0.0, 0.55, wz + 0.18)), vec3(2.7, 0.6, 0.7), navy);
    o.cuboid(&(base * tr(0.0, 0.862, wz + 0.2)), vec3(2.7, 0.03, 0.74), white);
    o.cuboid(&(base * tr(-0.45, 0.88, wz + 0.2)), vec3(0.6, 0.02, 0.3), mix(hex(0x0a3a55), cyan, 0.4 + 0.3 * (p.time * 2.0).sin().abs()));
    o.torus(&(base * tr(0.5, 1.0, wz + 0.5) * Mat4::from_rotation_x(-0.9)), 0.17, 0.03, 5, 12, 2.0 * PI, chrome);
    rod(o, m, vec3(0.5, 0.86, wz + 0.4), vec3(0.5, 1.0, wz + 0.5), 0.03, chrome);

    // windscreen: chrome frame + tinted raked glass
    let (bl, br, tl, trr) = (vec3(-1.3, 0.86, wz + 0.1), vec3(1.3, 0.86, wz + 0.1), vec3(-1.02, 1.45, wz + 0.8), vec3(1.02, 1.45, wz + 0.8));
    rod(o, m, bl, tl, 0.04, chrome); rod(o, m, br, trr, 0.04, chrome); rod(o, m, tl, trr, 0.04, chrome);
    rod(o, m, vec3(0.0, 0.86, wz + 0.1), vec3(0.0, 1.45, wz + 0.8), 0.03, chrome);
    q(a, m, bl, br, trr, tl, Color::new(0.1, 0.4, 0.55, 0.55), vec3(0.0, 0.5, -1.0));
    // glass side wings (triangles)
    for sx in [-1.0f32, 1.0] {
        let (b0, b1, t0) = (vec3(sx * 1.3, 0.86, wz + 0.1), vec3(sx * 1.3, 0.86, wz + 0.8), vec3(sx * 1.02, 1.45, wz + 0.8));
        q(a, m, b0, b1, t0, t0, Color::new(0.1, 0.4, 0.55, 0.4), vec3(sx, 0.0, 0.0));
    }

    // two bucket seats + aft bench
    for sx in [-0.55f32, 0.55] {
        o.cylinder(&(base * tr(sx, 0.34, 1.0)), 0.2, 0.26, 0.3, 6, white);
        o.cuboid(&(base * tr(sx, 0.56, 1.0)), vec3(0.72, 0.18, 0.72), seat);
        o.cuboid(&(base * tr(sx, 0.98, 1.38) * Mat4::from_rotation_x(0.2)), vec3(0.68, 0.7, 0.14), seat);
        o.cuboid(&(base * tr(sx, 1.42, 1.46) * Mat4::from_rotation_x(0.2)), vec3(0.4, 0.2, 0.12), navy);
        o.cuboid(&(base * tr(sx, 0.985, 1.31) * Mat4::from_rotation_x(0.2)), vec3(0.2, 0.62, 0.03), cyan);
    }
    o.cuboid(&(base * tr(0.0, 0.42, 2.65)), vec3(2.6, 0.44, 0.6), white);
    o.cuboid(&(base * tr(0.0, 0.67, 2.65)), vec3(2.5, 0.08, 0.54), seat);

    // radar arch with spinning scanner
    o.torus(&(base * tr(0.0, 0.5, 2.0)), 1.2, 0.07, 6, 16, PI, chrome);
    for sx in [-1.2f32, 1.2] { o.cuboid(&(base * tr(sx, 0.4, 2.0)), vec3(0.2, 0.3, 0.2), navy); }
    o.cylinder(&(base * tr(0.0, 1.74, 2.0)), 0.1, 0.14, 0.14, 8, navy);
    o.cuboid(&(base * tr(0.0, 1.88, 2.0) * Mat4::from_rotation_y(p.time * 3.0)), vec3(0.95, 0.07, 0.13), chrome);
    o.sphere(&(base * tr(0.0, 1.96, 2.0)), 0.06, 6, 4, white);

    // twin outboards + spinning props
    let spin = p.time * (4.0 + p.speed.abs() * 0.8) * 2.0;
    for sx in [-0.62f32, 0.62] {
        o.cuboid(&(base * tr(sx, 0.62, 3.36)), vec3(0.52, 0.62, 0.72), hex(0x2a4d78));
        o.cuboid(&(base * tr(sx, 0.78, 3.37)), vec3(0.54, 0.1, 0.74), cyan);
        o.cuboid(&(base * tr(sx, 0.0, 3.5)), vec3(0.16, 1.0, 0.36), hex(0xaebdcb));
        o.cylinder(&(base * tr(sx, -0.5, 3.6) * Mat4::from_rotation_x(FRAC_PI_2)), 0.13, 0.13, 0.7, 7, chrome);
        o.cuboid(&(base * tr(sx, -0.66, 3.55)), vec3(0.04, 0.22, 0.4), chrome);
        prop(o, m, vec3(sx, -0.5, 3.98), spin, chrome, cyan);
    }

    // nav lights + bow lights
    let nz = -2.7;
    let r = h.ring(nz)[4];
    let (red, green) = (hex(0xff2a55), hex(0x00ff88));
    o.sphere(&(base * tr(-r.x, r.y + 0.12, nz)), 0.08, 6, 4, red);
    o.sphere(&(base * tr(r.x, r.y + 0.12, nz)), 0.08, 6, 4, green);

    // submarine parts, morphing with t
    if t > 0.02 {
        draw_seams(a, m, &h, t);
        for sx in [-1.0f32, 1.0] {
            // swept hydroplane fins
            let tip = 1.5 + 1.25 * t;
            let (r0, r1, t0, t1) = (-0.5, 0.8, 0.45 + 0.4 * (1.0 - t), 0.85);
            let (ra, rb, ta, tb) = (vec3(sx * 1.45, 0.14, r0), vec3(sx * 1.45, 0.14, r1), vec3(sx * tip, 0.14, t0), vec3(sx * tip, 0.14, t1));
            let (lo, up) = (vec3(0.0, -0.06, 0.0), vec3(0.0, 0.02, 0.0));
            q(o, m, ra + up, rb + up, tb + up, ta + up, cyan, Vec3::Y);
            q(o, m, ra + lo, rb + lo, tb + lo, ta + lo, navy, -Vec3::Y);
            q(o, m, ra + lo, ta + lo, ta + up, ra + up, cyan, vec3(0.0, 0.0, -1.0));
            q(o, m, ta + lo, tb + lo, tb + up, ta + up, cyan, vec3(sx, 0.0, 0.0));
            q(o, m, rb + lo, tb + lo, tb + up, rb + up, navy, Vec3::Z);
        }
        // glass bubble canopy with ribs
        let cm = base * tr(0.0, 0.62, 0.35);
        a.sphere(&(cm * Mat4::from_scale(vec3(t, 0.72 * t, 1.82 * t))), 1.22, 16, 10, Color::new(0.45, 0.92, 1.0, 0.28));
        for dz in [-1.1f32, 0.0, 1.1] {
            let k = (1.0 - (dz / 2.22) * (dz / 2.22)).sqrt();
            a.torus(&(cm * tr(0.0, 0.0, dz * t) * Mat4::from_scale(vec3(1.22 * k * t, 0.88 * k * t, 1.0))), 1.0, 0.035, 5, 14, PI, Color::new(0.0, 0.96, 1.0, t * 0.85));
        }
        for sx in [-0.62f32, 0.62] {
            a.torus(&(base * tr(sx, -0.5, 3.8)), 0.42, 0.05, 6, 14, 2.0 * PI, Color::new(0.0, 0.96, 1.0, t * 0.9));
            a.sphere(&(base * tr(sx, -0.5, 3.9)), 0.25, 6, 4, Color::new(0.4, 1.0, 1.0, t * 0.35));
        }
        a.beam(&(base * tr(0.0, 0.1, -13.2) * Mat4::from_rotation_x(FRAC_PI_2)), 0.4, 4.2, 18.0, 12, Color::new(0.38, 0.94, 1.0, t * 0.16));
    }
    if p.night > 0.02 {
        let n = p.night;
        if t < 0.5 {
            a.beam(&(base * tr(0.0, 0.3, -17.0) * Mat4::from_rotation_x(FRAC_PI_2)), 0.3, 5.5, 28.0, 12, Color::new(1.0, 0.95, 0.7, 0.10 * n));
        }
        let hz = -3.2;
        for sx in [-0.3f32, 0.3] { a.sphere(&(base * tr(sx, h.ys(hz) + 0.12, hz)), 0.2, 6, 4, Color::new(1.0, 0.97, 0.8, 0.9 * n)); }
        a.sphere(&(base * tr(-r.x, r.y + 0.12, nz)), 0.25, 6, 4, Color::new(1.0, 0.1, 0.3, 0.5 * n));
        a.sphere(&(base * tr(r.x, r.y + 0.12, nz)), 0.25, 6, 4, Color::new(0.0, 1.0, 0.5, 0.5 * n));
        a.sphere(&(base * tr(0.0, 1.96, 2.0)), 0.22, 6, 4, Color::new(1.0, 1.0, 1.0, 0.6 * n));
        a.sphere(&(base * tr(0.0, -0.55, -0.2) * Mat4::from_scale(vec3(1.9, 0.18, 4.2))), 1.0, 8, 5, Color::new(0.0, 0.85, 1.0, 0.16 * n * (1.0 - 0.5 * t)));
    }

    // water foam: bow spray (fast) and stern patch
    let surf = 1.0 - t;
    if surf > 0.02 {
        let k = ((p.speed.abs() - 6.0) / 18.0).clamp(0.0, 1.0) * surf;
        let wl = -0.14;
        if k > 0.01 {
            for sx in [-1.0f32, 1.0] {
                let pt = |i: usize| {
                    let (u, z) = (i as f32 / 7.0, h.bow + 3.1 * i as f32 / 7.0);
                    let w = h.w(z);
                    let wob = 0.8 + 0.2 * (p.time * 10.0 + z * 4.0).sin();
                    (vec3(sx * (w + 0.02), wl, z),
                     vec3(sx * (w + 0.1 + 0.25 * k * (1.0 - 0.7 * u)), wl + 0.45 * k * (1.0 - u).powf(0.8) * wob, z - 0.05),
                     vec3(sx * (w + 0.2 + 0.5 * k * (0.4 + 0.6 * u)), wl + 0.03, z + 0.1))
                };
                for i in 0..7 {
                    let (a0, a1) = (pt(i), pt(i + 1));
                    q(a, m, a0.0, a0.1, a1.1, a1.0, Color::new(1.0, 1.0, 1.0, 0.6 * k), Vec3::Y);
                    q(a, m, a0.1, a0.2, a1.2, a1.1, Color::new(0.9, 0.98, 1.0, 0.38 * k), Vec3::Y);
                }
            }
        }
        let len = 1.2 + 3.0 * k;
        for i in 0..5 {
            let (f0, f1) = (i as f32 / 5.0, (i + 1) as f32 / 5.0);
            let w = |f: f32, ph: f32| 1.1 + (0.3 + 0.6 * k) * f + (p.time * 6.0 + f * 7.0 + ph).sin() * 0.12;
            let (z0, z1) = (3.2 + len * f0, 3.2 + len * f1);
            q(a, m, vec3(-w(f0, 0.0), wl, z0), vec3(w(f0, 1.7), wl, z0), vec3(w(f1, 1.7), wl, z1), vec3(-w(f1, 0.0), wl, z1),
              Color::new(1.0, 1.0, 1.0, (0.18 + 0.12 * k) * (1.0 - f0).powi(2) * surf), Vec3::Y);
        }
    }

    if p.boosting {
        let fl = 2.2 + (p.time * 40.0).sin() * 0.4;
        for sx in [-0.62f32, 0.62] {
            a.cone(&(base * tr(sx, -0.5, 4.1 + fl * 0.5) * Mat4::from_rotation_x(FRAC_PI_2)), 0.35, fl, 6, Color::new(1.0, 0.65, 0.2, 0.7));
            a.cone(&(base * tr(sx, -0.5, 4.0 + fl * 0.3) * Mat4::from_rotation_x(FRAC_PI_2)), 0.18, fl * 0.6, 6, Color::new(1.0, 0.95, 0.7, 0.8));
        }
    }
    if p.shield {
        a.rock(&(base * Mat4::from_rotation_y(p.time * 1.5)), 3.8, 1, Color::new(0.0, 0.96, 0.83, 0.22));
    }
}

pub fn draw_rival(o: &mut MeshBuilder, pos: Vec3, yaw: f32, time: f32, color: Color) {
    let base = tr(pos.x, pos.y, pos.z) * Mat4::from_rotation_y(yaw);
    let m = &base;
    let (white, dark) = (hex(0xf2f6fa), hex(0x0a1e33));
    let h = Hull { bow: -3.9, stern: 2.8, beam: 1.2, sheer: 0.42, rise: 0.4, keel: -0.42, lower: dark, mid: color, trim: white };
    draw_hull(o, m, &h, white, None, mix(color, white, 0.25), color);
    o.sphere(&(base * tr(0.0, 0.55, 0.3) * Mat4::from_scale(vec3(0.9, 0.5, 1.7))), 0.85, 9, 6, dark);
    o.cuboid(&(base * tr(0.0, 0.5, 1.9)), vec3(1.3, 0.14, 0.9), white);
    // tail wing on two struts
    for sx in [-0.7f32, 0.7] { o.cuboid(&(base * tr(sx, 0.7, 2.3)), vec3(0.08, 0.5, 0.3), dark); }
    o.cuboid(&(base * tr(0.0, 0.98, 2.35)), vec3(2.0, 0.07, 0.5), color);
    o.cuboid(&(base * tr(0.0, 0.5, 3.0)), vec3(0.4, 0.5, 0.5), dark);
    o.cuboid(&(base * tr(0.0, -0.1, 3.2)), vec3(0.12, 0.8, 0.3), hex(0xaebdcb));
    prop(o, m, vec3(0.0, -0.45, 3.5), time * 30.0, hex(0xdbe7f0), white);
    o.sphere(&(base * tr(-0.9, 0.55, -2.2)), 0.06, 5, 3, hex(0xff2a55));
    o.sphere(&(base * tr(0.9, 0.55, -2.2)), 0.06, 5, 3, hex(0x00ff88));
}
