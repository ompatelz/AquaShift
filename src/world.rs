//! Static + animated scenery: seabed, islands, palms, lighthouse, dock, mountains, clouds, rocks, buoys,
//! coral, kelp, shipwreck, trench pillars, cave arch, underwater sun shafts.
use crate::common::*;
use crate::gfx::*;
use macroquad::prelude::*;
use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub struct World {
    pub colliders: Vec<Collider>,
    stat: StaticId,
    clouds: Vec<(Vec3, Vec3, f32)>,       // base pos, scale, yaw
    kelp: Vec<[f32; 7]>,                  // x, z, base_y, sy, yaw, tilt_x, tilt_z
    shafts: Vec<[f32; 4]>,                // x, z, tilt, phase
    shore: Vec<(f32, f32, f32, [f32; NB])>, // island x, z, phase, waterline radius per angle bin
    sea_rocks: Vec<[f32; 3]>,             // x, z, waterline radius
    glow: StaticId,                       // additive static: anemone glow (underwater only)
    buoys: Vec<(f32, f32)>,
    lantern: Vec3,
    wreck: Mat4,
    // scratch builders: opaque / alpha / additive (rebuilt every frame)
    dynb: RefCell<[MeshBuilder; 3]>,
    surf: RefCell<MeshBuilder>, // shoreline foam; drawn by draw_surf() after the ocean
}

fn col(r: f32, g: f32, b: f32) -> Color { Color::new(r, g, b, 1.0) }
fn tint(c: Color, k: f32) -> Color { Color::new((c.r * k).min(1.0), (c.g * k).min(1.0), (c.b * k).min(1.0), c.a) }
fn vary(c: Color, a: f32) -> Color { tint(c, 1.0 + rr(-a, a)) }
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t), 1.0)
}
fn hash2(x: f32, z: f32) -> f32 { ((x * 12.9898 + z * 78.233).sin() * 43758.547).fract().abs() }
fn tr(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_translation(vec3(x, y, z)) }
fn eul(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_euler(EulerRot::XYZ, x, y, z) }

impl World {
    /// Build everything (deterministic: macroquad rand seeded with 7).
    pub fn build(gfx: &mut Gfx) -> World {
        let (b, g, mut w) = Self::generate();
        w.stat = gfx.upload_static(b);
        w.glow = gfx.upload_static(g);
        w
    }

    /// GL-free part of build(): static geometry, colliders and animation data.
    fn generate() -> (MeshBuilder, MeshBuilder, World) {
        macroquad::rand::srand(7);
        let mut b = MeshBuilder::new();
        let mut glow = MeshBuilder::new();
        let mut colliders = Vec::new();
        let mut shore = Vec::new();

        // 1. Seabed: 256x256 cells over the whole world, colour by depth + hash speckle.
        let (n, half) = (256usize, WORLD_RADIUS + 200.0);
        let step = 2.0 * half / n as f32;
        let (sand, teal, deep) = (col(0.80, 0.72, 0.52), col(0.23, 0.56, 0.65), col(0.04, 0.13, 0.27));
        let hgt: Vec<f32> = (0..(n + 1) * (n + 1)).map(|i| {
            seabed_height(-half + (i % (n + 1)) as f32 * step, -half + (i / (n + 1)) as f32 * step)
        }).collect();
        for iz in 0..n {
            for ix in 0..n {
                let (x0, z0) = (-half + ix as f32 * step, -half + iz as f32 * step);
                let (x1, z1) = (x0 + step, z0 + step);
                let y = |dx: usize, dz: usize| hgt[(iz + dz) * (n + 1) + ix + dx];
                let (ya, yb, yc, yd) = (y(0, 0), y(0, 1), y(1, 1), y(1, 0));
                let avg = (ya + yb + yc + yd) * 0.25;
                let t = ((-avg - 3.0) / 22.0).clamp(0.0, 1.0);
                let c = if t < 0.5 { mix(sand, teal, t * 2.0) } else { mix(teal, deep, (t - 0.5) * 2.0) };
                let k = 0.96 + 0.08 * hash2(ix as f32, iz as f32); // faint speckle: stronger reads as squares through the water
                b.quad(vec3(x0, ya, z0), vec3(x0, yb, z1), vec3(x1, yc, z1), vec3(x1, yd, z0), tint(c, k));
            }
        }

        // 2. Islands
        let (sand_c, grass_c, rock_c) = (col(0.85, 0.77, 0.55), col(0.18, 0.48, 0.28), col(0.42, 0.45, 0.48));
        let (trunk_c, frond_c) = (col(0.49, 0.33, 0.20), col(0.16, 0.62, 0.31));
        let mut lantern = Vec3::ZERO;
        for isl in ISLANDS.iter() {
            let (x, z, r, h) = (isl.x, isl.z, isl.r, isl.h);
            b.cone(&tr(x, h * 0.12 - 2.2, z), r * 1.18, h * 0.55, 16, vary(if isl.rocky { rock_c } else { sand_c }, 0.08));
            let m = tr(x, h * 0.35, z) * eul(0.0, rr(0.0, TAU), 0.0) * Mat4::from_scale(vec3(1.0, h / (r * 0.65), 1.0));
            let cone_r = r * 1.18 * (h * 0.395 - 2.3).max(0.0) / (h * 0.55);
            let prof = waterline(&m, r * 0.68, x, z, cone_r);
            shore.push((x, z, hash2(x, z) * TAU, prof));
            b.rock(&m, r * 0.68, 1, vary(if isl.rocky { rock_c } else { grass_c }, 0.1));
            // inscribed circle only; the exact waterline outline is enforced by `shore_clip`
            colliders.push(Collider { x, y: 0.0, z, r: prof.iter().cloned().fold(f32::MAX, f32::min), under: false });

            if !isl.rocky {
                let count = (r / 4.2) as usize;
                for p in 0..count {
                    let ang = p as f32 / count as f32 * TAU + rr(0.0, 0.5);
                    let rad = r * rr(0.45, 0.82);
                    let (px, pz) = (x + ang.cos() * rad, z + ang.sin() * rad);
                    let py = h * 0.14 + 0.8;
                    let (tilt, rot, rot2) = (rr(0.08, 0.24), rr(0.0, 6.28), rr(0.0, 6.28));
                    b.cylinder(&(tr(px, py + 3.2, pz) * eul(tilt, rot, 0.0)), 0.22, 0.42, 6.8, 6, vary(trunk_c, 0.1));
                    b.cone(&(tr(px, py + 6.6, pz) * eul(0.15, rot2, 0.0) * Mat4::from_scale(vec3(1.15, 0.75, 1.15))), 3.2, 2.2, 7, vary(frond_c, 0.12));
                }
            }
            if isl.lighthouse {
                let (lx, ly, lz) = (x + 8.0, h * 0.55, z + 10.0);
                b.cylinder(&tr(lx, ly + 9.0, lz), 1.8, 3.0, 18.0, 12, col(0.97, 0.98, 0.98));
                b.cylinder(&tr(lx, ly + 10.0, lz), 2.15, 2.5, 5.0, 12, col(0.90, 0.22, 0.27));
                b.cylinder(&tr(lx, ly + 19.2, lz), 1.5, 1.5, 2.6, 10, col(1.0, 0.95, 0.69));
                b.cone(&tr(lx, ly + 21.6, lz), 2.0, 2.4, 10, col(0.11, 0.21, 0.34));
                lantern = vec3(lx, ly + 19.2, lz);
            }
            if isl.dock {
                b.cuboid(&tr(x, 1.2, z + r + 6.0), vec3(5.5, 0.6, 22.0), col(0.55, 0.35, 0.17));
            }
        }

        // 3. Mountain ring
        for i in 0..24 {
            let ang = i as f32 / 24.0 * TAU;
            let d = WORLD_RADIUS + 140.0 + (i % 3) as f32 * 45.0;
            let m = tr(ang.cos() * d, 38.0, ang.sin() * d) * eul(0.0, rr(0.0, 6.28), 0.0)
                * Mat4::from_scale(vec3(rr(1.2, 2.4), rr(0.7, 1.6), rr(1.2, 2.4)));
            b.cone(&m, 85.0, 115.0, 6, vary(col(0.18, 0.29, 0.38), 0.08));
        }

        // 4. Clouds (data only; drawn dynamically)
        let clouds = (0..45).map(|_| {
            let (ang, rad) = (rr(0.0, TAU), rr(120.0, 950.0));
            (vec3(ang.cos() * rad, rr(120.0, 190.0), ang.sin() * rad),
             vec3(rr(1.4, 3.2), rr(0.35, 0.65), rr(1.1, 2.2)), rr(0.0, 6.28))
        }).collect();

        // 5. Sea rocks
        let mut sea_rocks = Vec::new();
        for i in 0..90 {
            let (ang, rad) = (rr(0.0, TAU), if i < 22 { rr(130.0, 560.0) } else { rr(600.0, WORLD_RADIUS - 100.0) });
            let (rx, rz) = (ang.cos() * rad, ang.sin() * rad);
            let s = rr(0.8, 1.9);
            let rot = eul(rr(0.0, 1.0), rr(0.0, 1.0), rr(0.0, 1.0));
            if ISLANDS.iter().any(|i| dist2d(rx, rz, i.x, i.z) < i.r + 25.0) { continue; }
            b.rock(&(tr(rx, -0.5, rz) * rot * Mat4::from_scale(vec3(s, s * 0.75, s))), 4.5, 0, vary(rock_c, 0.12));
            colliders.push(Collider { x: rx, y: 0.0, z: rz, r: 4.2 * s, under: false });
            sea_rocks.push([rx, rz, 4.0 * s]);
        }
        let buoys = (0..16).map(|i| { let a = i as f32 / 16.0 * TAU; (a.cos() * 78.0, a.sin() * 78.0) }).collect();

        // 6. Coral + kelp
        let coral = [0xff5d8f, 0xff9f1c, 0x9b5de5, 0x00f5d4, 0xf15bb5];
        for i in 0..85 {
            let (ang, rad) = (rr(0.0, TAU), rr(12.0, 145.0));
            let cy = -16.0 - rr(0.0, 1.0) * 6.0;
            let sc = vec3(rr(0.7, 2.2), rr(0.8, 2.8), rr(0.7, 2.2));
            let rot = eul(rr(0.0, 1.0), rr(0.0, 1.0), rr(0.0, 1.0));
            b.rock(&(tr(-175.0 + ang.cos() * rad, cy, 165.0 + ang.sin() * rad) * rot * Mat4::from_scale(sc)), 2.4, 1, hex(coral[i % 5]));
        }
        let mut kelp: Vec<[f32; 7]> = (0..90).map(|_| {
            let (kx, kz) = (rr(-300.0, 260.0), rr(-180.0, 300.0));
            [kx, kz, (seabed_height(kx, kz) - 0.5).min(-10.0), rr(0.7, 1.8), rr(0.0, 6.28), rr(-0.15, 0.15), rr(-0.15, 0.15)]
        }).collect();

        // 7. Shipwreck
        let wreck = tr(195.0, -22.0, 200.0) * eul(0.08, 0.65, 0.24);
        let (wood, rust) = (col(0.29, 0.22, 0.16), col(0.36, 0.24, 0.18));
        b.cuboid(&wreck, vec3(12.0, 8.0, 38.0), wood);
        b.cone(&(wreck * tr(0.0, 0.5, -24.0) * eul(-FRAC_PI_2, 0.0, PI / 4.0)), 7.2, 12.0, 4, wood);
        b.cylinder(&(wreck * tr(0.0, 12.0, -5.0) * eul(0.0, 0.0, 0.22)), 0.45, 0.7, 22.0, 8, rust);
        b.cylinder(&(wreck * tr(0.0, 9.0, 9.0) * eul(0.0, 0.0, -0.35)), 0.4, 0.65, 16.0, 8, rust);
        colliders.push(Collider { x: 195.0, y: -22.0, z: 200.0, r: 13.0, under: true });

        // 8. Trench pillars + cave arch
        for i in 0..14 {
            let (ang, rad) = (i as f32 / 14.0 * TAU, rr(35.0, 125.0));
            let (px, pz, h) = (-240.0 + ang.cos() * rad, -240.0 + ang.sin() * rad, rr(18.0, 36.0));
            b.cylinder(&tr(px, -48.0 + h * 0.5, pz), 3.5, 7.5, h, 7, vary(col(0.12, 0.17, 0.23), 0.15));
            colliders.push(Collider { x: px, y: -32.0, z: pz, r: 6.5, under: true });
        }
        b.torus(&(tr(-165.0, -22.0, 155.0) * eul(0.0, 0.7, 0.0)), 16.0, 4.2, 8, 16, PI, rock_c);

        // 9. Sun shafts
        let shafts: Vec<[f32; 4]> = (0..16).map(|_| (rr(-320.0, 320.0), rr(-320.0, 320.0)))
            .chain((0..30).map(|_| (rr(-380.0, 380.0), rr(-380.0, 380.0))))
            .map(|(x, z)| [x, z, rr(0.12, 0.3), rr(0.0, TAU)]).collect();

        // 10. Seabed variety (appended after all older random draws so the original layout is unchanged)
        // taller kelp clusters
        for _ in 0..26 {
            let (cx, cz) = (rr(-300.0, 260.0), rr(-180.0, 300.0));
            for _ in 0..rr(4.0, 7.0) as usize {
                let (kx, kz) = (cx + rr(-2.5, 2.5), cz + rr(-2.5, 2.5));
                kelp.push([kx, kz, (seabed_height(kx, kz) - 0.5).min(-10.0), rr(1.6, 2.8), rr(0.0, 6.28), rr(-0.1, 0.1), rr(-0.1, 0.1)]);
            }
        }
        // random spot on the seabed near (cx,cz), not on an island slope
        let spot = |cx: f32, cz: f32, rad: f32| -> Option<Vec3> {
            let (a, d) = (rr(0.0, TAU), rr(0.0, 1.0).sqrt() * rad);
            let (x, z) = (cx + a.cos() * d, cz + a.sin() * d);
            if x.hypot(z) > WORLD_RADIUS - 20.0 || ISLANDS.iter().any(|i| dist2d(x, z, i.x, i.z) < i.r * 1.6) { return None; }
            Some(vec3(x, seabed_height(x, z), z))
        };
        let region = |i: usize| match i % 5 { 0 | 1 | 2 => (-175.0, 165.0, 150.0), 3 => (195.0, 200.0, 100.0), _ => (0.0, 0.0, 260.0) };
        // branching coral (4-sided cones: trunk + 4 branches + 4 tips)
        for i in 0..130 {
            let (cx, cz, rad) = region(i);
            let Some(p) = spot(cx, cz, rad) else { continue };
            let s = rr(0.8, 1.9);
            let c = vary(hex(coral[i % 5]), 0.1);
            b.cone(&tr(p.x, p.y + 0.75 * s, p.z), 0.45 * s, 1.6 * s, 4, c);
            for k in 0..4 {
                let (az, tilt, len) = (k as f32 * FRAC_PI_2 + rr(0.0, 1.0), rr(0.45, 0.85), rr(1.2, 1.8) * s);
                let base = tr(p.x, p.y + s, p.z) * eul(0.0, az, 0.0) * eul(tilt, 0.0, 0.0);
                b.cone(&(base * tr(0.0, len * 0.5, 0.0)), 0.28 * s, len, 4, c);
                let tip = base * tr(0.0, len * 0.85, 0.0) * eul(rr(-0.8, 0.8), 0.0, rr(-0.8, 0.8));
                b.cone(&(tip * tr(0.0, len * 0.3, 0.0)), 0.17 * s, len * 0.6, 3, tint(c, 1.2));
            }
        }
        // sea fans: upright disc on a stalk
        let fan_c = [0xff4d6d, 0xc77dff, 0xffb703];
        for i in 0..45 {
            let (cx, cz, rad) = region(i);
            let Some(p) = spot(cx, cz, rad) else { continue };
            let s = rr(1.0, 2.0);
            b.cone(&tr(p.x, p.y + 0.5 * s, p.z), 0.25 * s, 1.1 * s, 4, col(0.35, 0.22, 0.2));
            b.cylinder(&(tr(p.x, p.y + 1.5 * s, p.z) * eul(0.0, rr(0.0, TAU), 0.0) * eul(FRAC_PI_2, 0.0, 0.0)), 1.1 * s, 1.1 * s, 0.1, 8, vary(hex(fan_c[i % 3]), 0.1));
        }
        // sea urchins: dark core + 6 spikes
        for i in 0..70 {
            let (cx, cz, rad) = region(i);
            let Some(p) = spot(cx, cz, rad) else { continue };
            let s = rr(0.6, 1.2);
            let dark = col(0.12, 0.06, 0.2);
            b.octahedron(&tr(p.x, p.y + 0.4 * s, p.z), 0.45 * s, dark);
            for k in 0..6 {
                let m = tr(p.x, p.y + 0.4 * s, p.z) * eul(0.0, k as f32 * TAU / 6.0 + rr(0.0, 1.0), 0.0) * eul(rr(0.2, 1.5), 0.0, 0.0) * tr(0.0, 0.45 * s, 0.0);
                b.cone(&m, 0.06 * s, 0.9 * s, 3, tint(dark, 1.6));
            }
        }
        // stones and shells
        for i in 0..200 {
            let (cx, cz, rad) = region(i);
            let Some(p) = spot(cx, cz, rad) else { continue };
            let s = rr(0.3, 0.9);
            b.rock(&(tr(p.x, p.y + s * 0.15, p.z) * eul(rr(0.0, 1.0), rr(0.0, 1.0), rr(0.0, 1.0)) * Mat4::from_scale(vec3(1.0, 0.6, 1.1))), s, 0, vary(col(0.45, 0.44, 0.40), 0.15));
        }
        for i in 0..90 {
            let (cx, cz, rad) = region(i);
            let Some(p) = spot(cx, cz, rad) else { continue };
            b.cone(&(tr(p.x, p.y + 0.12, p.z) * eul(rr(0.0, 0.3), rr(0.0, TAU), rr(0.0, 0.3)) * Mat4::from_scale(vec3(1.0, 0.45, 1.0))), rr(0.3, 0.6), 0.5, 6, vary(hex(0xf4d6c0), 0.08));
        }
        // glowing anemones around the trench (stalk lit, tentacles + halo additive)
        let glow_c = [(0.2, 1.0, 0.9), (1.0, 0.3, 0.8), (0.5, 1.0, 0.4)];
        for i in 0..40 {
            let Some(p) = spot(-240.0, -240.0, 160.0) else { continue };
            let (s, (gr, gg, gb)) = (rr(0.8, 1.6), glow_c[i % 3]);
            b.cylinder(&tr(p.x, p.y + 0.7 * s, p.z), 0.35 * s, 0.5 * s, 1.4 * s, 6, col(0.2, 0.1, 0.3));
            for _ in 0..5 {
                let m = tr(p.x, p.y + 1.4 * s, p.z) * eul(0.0, rr(0.0, TAU), 0.0) * eul(rr(0.3, 0.9), 0.0, 0.0) * tr(0.0, 0.7 * s, 0.0);
                glow.cone(&m, 0.1 * s, 1.4 * s, 3, Color::new(gr, gg, gb, 0.55));
            }
            glow.octahedron(&tr(p.x, p.y + 1.6 * s, p.z), 1.0 * s, Color::new(gr, gg, gb, 0.12));
        }

        let w = World {
            colliders, stat: StaticId(0), clouds, kelp, shafts, shore, sea_rocks, glow: StaticId(0), buoys, lantern, wreck,
            dynb: RefCell::new([MeshBuilder::new(), MeshBuilder::new(), MeshBuilder::new()]),
            surf: RefCell::new(MeshBuilder::new()),
        };
        (b, glow, w)
    }

    /// Draw static scenery + animated parts.
    pub fn draw(&self, gfx: &Gfx, env: &Env) {
        let t = env.time;
        gfx.draw_static(self.stat, Pass::Opaque);
        let mut g = self.dynb.borrow_mut();
        let [opq, alp, add] = &mut *g;
        opq.clear(); alp.clear(); add.clear();

        // buoys bob on the waves
        for (i, &(bx, bz)) in self.buoys.iter().enumerate() {
            let f = i as f32;
            let m = tr(bx, wave_height(bx, bz, t), bz) * eul((t * 1.3 + f).sin() * 0.08, 0.0, (t * 1.1 + f).cos() * 0.08);
            opq.cylinder(&m, 0.9, 1.1, 1.6, 8, if i % 2 == 0 { col(1.0, 0.30, 0.43) } else { col(1.0, 1.0, 1.0) });
            opq.sphere(&(m * tr(0.0, 1.25, 0.0)), 0.35, 6, 4, col(1.0, 0.82, 0.40));
        }
        // kelp sways about its root (only near the camera)
        for (i, k) in self.kelp.iter().enumerate() {
            if dist2d(k[0], k[1], env.cam_pos.x, env.cam_pos.z) > 220.0 { continue; }
            let f = i as f32;
            let m = tr(k[0], k[2], k[1]) * eul(k[5] + (t * 0.9 + f).sin() * 0.12, k[4], k[6] + (t * 0.8 + f * 1.3).cos() * 0.12)
                * tr(0.0, 4.5 * k[3], 0.0) * Mat4::from_scale(vec3(1.0, k[3], 1.0));
            opq.cylinder(&m, 0.18, 0.35, 9.0, 5, col(0.11, 0.60, 0.55));
        }
        // clouds drift along +x, wrapping
        let cl = 0.1 + 0.9 * env.daylight;
        for &(p, s, yaw) in &self.clouds {
            let x = (p.x + t * 2.0 + 1000.0).rem_euclid(2000.0) - 1000.0;
            alp.sphere(&(tr(x, p.y, p.z) * eul(0.0, yaw, 0.0) * Mat4::from_scale(s)), 22.0, 6, 4, Color::new(cl, cl, cl * 1.05, 0.72));
        }
        // lantern glow, rotating night beams
        let night = 1.0 - env.daylight;
        add.sphere(&tr(self.lantern.x, self.lantern.y, self.lantern.z), 2.4 + (t * 3.0).sin() * 0.2, 8, 6,
            Color::new(1.0, 0.9, 0.5, 0.25 + 0.35 * night));
        if env.daylight < 0.6 {
            let a = 0.13 * (1.0 - env.daylight / 0.6);
            for s in [0.0, PI] {
                let m = tr(self.lantern.x, self.lantern.y, self.lantern.z) * eul(0.0, t * 0.5 + s, 0.0)
                    * eul(0.0, 0.0, -FRAC_PI_2) * tr(0.0, 35.0, 0.0);
                add.beam(&m, 7.0, 0.8, 70.0, 8, Color::new(1.0, 0.95, 0.6, a));
            }
        }
        // wreck lamp
        add.sphere(&(self.wreck * tr(0.0, 6.0, 0.0)), 2.2 + (t * 2.0).sin() * 0.4, 8, 6, Color::new(1.0, 0.72, 0.01, 0.45));
        if env.under > 0.05 { self.draw_underwater(add, env); }
        gfx.draw(opq, Pass::Opaque);
        gfx.draw(alp, Pass::Alpha);
        gfx.draw(add, Pass::Additive);
        if env.under > 0.05 { gfx.draw_static(self.glow, Pass::Additive); }
    }

    /// If (x,z) is within `margin` of an island's true waterline outline, the nearest point on that outline offset.
    pub fn shore_clip(&self, x: f32, z: f32, margin: f32) -> Option<(f32, f32)> {
        for (cx, cz, _, prof) in &self.shore {
            let (dx, dz) = (x - cx, z - cz);
            let d = dx.hypot(dz);
            if d < 0.001 || d > 200.0 { continue; }
            let f = dz.atan2(dx).rem_euclid(TAU) / TAU * NB as f32;
            let (k, fr) = (f.floor() as usize % NB, f.fract());
            let r = prof[k] * (1.0 - fr) + prof[(k + 1) % NB] * fr + margin;
            if d < r { return Some((cx + dx / d * r, cz + dz / d * r)); }
        }
        None
    }

    /// Shoreline surf + sea-rock foam. Call AFTER gfx.draw_ocean (the ocean is ~80% opaque and would hide it otherwise).
    pub fn draw_surf(&self, gfx: &Gfx, env: &Env) {
        let mut b = self.surf.borrow_mut();
        b.clear();
        self.draw_shore(&mut b, env);
        gfx.draw(&b, Pass::Alpha);
    }

    /// White surf: a foam band hugging each shoreline (land hides its inner part), plus rings that expand and fade.
    fn draw_shore(&self, alp: &mut MeshBuilder, env: &Env) {
        if env.under > 0.5 { return; }
        let t = env.time;
        let k = 0.4 + 0.6 * env.daylight;
        let white = |a: f32| Color::new(k, k, k, a.clamp(0.0, 1.0));
        let near = |x: f32, z: f32, r: f32| dist2d(x, z, env.cam_pos.x, env.cam_pos.z) < r + 380.0;
        for (x, z, ph, prof) in self.shore.iter().filter(|s| near(s.0, s.1, 40.0) && (vec3(s.0, 0.0, s.1) - env.cam_pos).dot(env.cam_fwd) > -80.0) {
            let (x, z, ph) = (*x, *z, *ph);
            let e = 1.0 + 0.5 * (t * 0.9 + ph).sin(); // pulsing surf width
            foam_strip(alp, t, x, z, prof, (0.6, 0.0), (1.0, 2.5 + 1.5 * e), ph, 0.0, white(0.55));
            foam_strip(alp, t, x, z, prof, (1.0, -0.6), (1.0, 1.2 + e), ph, 0.0, white(1.0));
            // crisp boundary line where the hull bumps (SHORE_MARGIN out from the waterline)
            foam_strip(alp, t, x, z, prof, (1.0, SHORE_MARGIN - 0.5), (1.0, SHORE_MARGIN + 0.5), ph, 0.0, white(0.9));
            for j in 0..3 {
                let p = (t * 0.09 + j as f32 / 3.0 + ph).rem_euclid(1.0);
                let a = 0.9 * (1.0 - p) * (p * 8.0).min(1.0);
                let rc = 4.0 + p * 11.0;
                foam_strip(alp, t, x, z, prof, (1.0, rc - 2.2 - p), (1.0, rc), ph, 0.02, white(a * 0.7));
                foam_strip(alp, t, x, z, prof, (1.0, rc - 0.9), (1.0, rc), ph, 0.02, white(a));
            }
        }
        for &[x, z, r] in self.sea_rocks.iter().filter(|s| dist2d(s[0], s[1], env.cam_pos.x, env.cam_pos.z) < 260.0) {
            let (ph, prof) = (hash2(x, z) * TAU, [r; 16]);
            foam_strip(alp, t, x, z, &prof, (0.5, 0.0), (1.0, 0.9), ph, 0.0, white(0.6));
            let p = (t * 0.12 + ph).rem_euclid(1.0);
            foam_strip(alp, t, x, z, &prof, (1.0, 0.9 + p * 4.0), (1.0, 1.8 + p * 4.0), ph, 0.04, white(0.45 * (1.0 - p)));
        }
    }

    /// Marine snow, sun shafts and seabed caustics (additive).
    fn draw_underwater(&self, add: &mut MeshBuilder, env: &Env) {
        let (t, u, cam) = (env.time, env.under, env.cam_pos);
        // sun shafts: wide faint beam + narrow bright core, swaying
        for (i, s) in self.shafts.iter().enumerate() {
            if dist2d(s[0], s[1], cam.x, cam.z) > 240.0 { continue; }
            let a = u * 0.12 * (0.7 + 0.3 * (t * 0.7 + s[3]).sin());
            let m = tr(s[0], -22.0, s[1]) * eul(0.0, s[3], 0.0) * eul(0.0, 0.0, s[2] + 0.04 * (t * 0.3 + i as f32).sin());
            add.beam(&m, 3.0, 10.0, 50.0, 8, Color::new(0.49, 0.98, 1.0, a));
            add.beam(&m, 1.0, 3.8, 50.0, 6, Color::new(0.7, 1.0, 1.0, a * 1.3));
        }
        // caustics: shimmering light patches on the seabed under the camera
        const CS: f32 = 5.0;
        let (gx, gz) = ((cam.x / CS).floor() * CS, (cam.z / CS).floor() * CS);
        let h = |x: f32, z: f32| seabed_height(x, z) + 0.15;
        for iz in -8..8 {
            for ix in -8..8 {
                let (x0, z0) = (gx + ix as f32 * CS, gz + iz as f32 * CS);
                let (x1, z1) = (x0 + CS, z0 + CS);
                let (xc, zc) = (x0 + CS * 0.5, z0 + CS * 0.5);
                let yc = h(xc, zc);
                let shallow = ((yc + 26.0) / 14.0).clamp(0.0, 1.0);
                let pat = ((xc * 0.6 + t * 1.2).sin() + (zc * 0.7 - t * 0.9).sin() + ((xc + zc) * 0.4 + t * 0.7).sin()) / 3.0;
                let fade = 1.0 - dist2d(xc, zc, cam.x, cam.z) / 42.0;
                let a = u * 0.25 * (pat - 0.1).max(0.0) * shallow * fade;
                if a < 0.01 { continue; }
                add.quad(vec3(x0, h(x0, z0), z0), vec3(x0, h(x0, z1), z1), vec3(x1, h(x1, z1), z1), vec3(x1, h(x1, z0), z0), Color::new(0.75, 1.0, 1.0, a));
            }
        }
        // marine snow: 300 specks in a 60-unit box around the camera, wrapped, slowly drifting
        const BOX: f32 = 60.0;
        let hs = |i: usize, k: f32| hash2(i as f32 * 1.713 + k, k * 3.17 + 0.5);
        for i in 0..300 {
            let w = vec3((t * 0.4 + i as f32).sin() * 0.6, -0.3, (t * 0.3 + i as f32 * 2.0).cos() * 0.6);
            let base = vec3(hs(i, 1.0), hs(i, 2.0), hs(i, 3.0)) * BOX;
            let rel = (base + w + vec3(0.5, -0.25, 0.3) * t - cam).rem_euclid(Vec3::splat(BOX)) - Vec3::splat(BOX * 0.5);
            let pos = cam + rel;
            if pos.y > -0.8 { continue; }
            let d = rel.length();
            let dir = rel / d.max(1e-3);
            let right = Vec3::Y.cross(dir).normalize_or_zero();
            if right == Vec3::ZERO { continue; }
            let up = dir.cross(right);
            let (s, a) = (0.05 + 0.07 * hs(i, 4.0), u * 0.55 * (1.0 - d / (BOX * 0.5)).max(0.0));
            add.quad(pos - right * s - up * s, pos + right * s - up * s, pos + right * s + up * s, pos - right * s + up * s, Color::new(0.8, 0.95, 1.0, a));
        }
    }
}

/// Flat foam annulus around (cx,cz) between prof*(m0)+a0 and prof*m1+a1 (prof = shoreline radius per angle bin),
/// riding the waves; `wob` adds a slow organic wobble to the radius.
fn foam_strip(b: &mut MeshBuilder, t: f32, cx: f32, cz: f32, prof: &[f32], (m0, a0): (f32, f32), (m1, a1): (f32, f32), ph: f32, wob: f32, c: Color) {
    let n = prof.len();
    let pt = |k: usize, m: f32, a: f32| {
        let th = k as f32 / n as f32 * TAU;
        let w = 1.0 + wob * ((3.0 * th + ph + t * 0.4).sin() + 0.6 * (7.0 * th - t * 0.8 + ph).sin());
        let r = (prof[k % n] * m + a) * w;
        let (px, pz) = (cx + th.cos() * r, cz + th.sin() * r);
        vec3(px, wave_height(px, pz, t) + 0.12, pz)
    };
    // each ring vertex is shared by two quads, so evaluate every wave height once
    debug_assert!(n <= NB);
    let (mut p0, mut p1) = ([Vec3::ZERO; NB + 1], [Vec3::ZERO; NB + 1]);
    for k in 0..=n { p0[k] = pt(k, m0, a0); p1[k] = pt(k, m1, a1); }
    for k in 0..n { b.quad(p0[k], p1[k], p1[k + 1], p0[k + 1], c); }
}

const NB: usize = 48;
/// How far off the waterline the boat is stopped.
pub const SHORE_MARGIN: f32 = 3.5;

/// True waterline radius (per angle bin) of an island: slice the peak rock (same icosphere + jitter as
/// MeshBuilder::rock, detail 1) at y=0.1 and merge with the beach cone radius `cone_r`.
fn waterline(m: &Mat4, rad: f32, cx: f32, cz: f32, cone_r: f32) -> [f32; NB] {
    let hash3 = |p: Vec3| { let h = p.dot(vec3(12.9898, 78.233, 37.719)).sin() * 43758.547; h - h.floor() };
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let v: Vec<Vec3> = [(-1., t, 0.), (1., t, 0.), (-1., -t, 0.), (1., -t, 0.), (0., -1., t), (0., 1., t), (0., -1., -t), (0., 1., -t), (t, 0., -1.), (t, 0., 1.), (-t, 0., -1.), (-t, 0., 1.)]
        .iter().map(|&(a, b, c)| vec3(a, b, c).normalize()).collect();
    let f: [[usize; 3]; 20] = [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    let seed = hash3(m.w_axis.truncate() + vec3(rad, rad * 3.1, 0.7));
    let jit = |d: Vec3| m.transform_point3(d * rad * (0.8 + 0.4 * hash3(d * 91.7 + Vec3::splat(seed * 57.0))));
    let mut out = [cone_r; NB];
    let mut rock = [0.0f32; NB];
    for tri in f {
        let (a, b, c) = (v[tri[0]], v[tri[1]], v[tri[2]]);
        let (ab, bc, ca) = ((a + b).normalize(), (b + c).normalize(), (c + a).normalize());
        for [p, q, s] in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
            let q3 = [jit(p), jit(q), jit(s)];
            let mut pts = Vec::new();
            for e in 0..3 {
                let (u, w) = (q3[e], q3[(e + 1) % 3]);
                if (u.y - 0.1) * (w.y - 0.1) < 0.0 { pts.push(u.lerp(w, (0.1 - u.y) / (w.y - u.y))); }
            }
            if pts.len() == 2 {
                for k in 0..=8 {
                    let pt = pts[0].lerp(pts[1], k as f32 / 8.0);
                    let (dx, dz) = (pt.x - cx, pt.z - cz);
                    let bin = ((dz.atan2(dx).rem_euclid(TAU) / TAU * NB as f32).round() as usize) % NB;
                    rock[bin] = rock[bin].max(dx.hypot(dz));
                }
            }
        }
    }
    for k in 0..NB { out[k] = out[k].max(rock[k]).max(rock[(k + 1) % NB]).max(rock[(k + NB - 1) % NB]); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shore_clip_pushes_boats_off_every_island() {
        let (_, _, w) = World::generate();
        for i in ISLANDS.iter() {
            assert!(w.shore_clip(i.x + 1.0, i.z + 1.0, SHORE_MARGIN).is_some(), "{}", i.name); // inside land
            let (x, z) = w.shore_clip(i.x + 2.0, i.z, SHORE_MARGIN).unwrap();
            assert!(w.shore_clip(x + (x - i.x) * 0.01, z + (z - i.z) * 0.01, SHORE_MARGIN).is_none(), "{}", i.name); // pushed point is clear
            assert!(w.shore_clip(i.x + i.r * 3.0, i.z, SHORE_MARGIN).is_none()); // open water
        }
    }

    // Needs only MeshBuilder (no GL window), once gfx.rs is implemented.
    #[test]
    fn generates_colliders_and_geometry() {
        let (b, g, w) = World::generate();
        let rocks = w.colliders.iter().filter(|c| !c.under).count() - ISLANDS.len();
        assert!(rocks <= 90);
        assert_eq!(w.colliders.iter().filter(|c| c.under).count(), 15);
        assert_eq!(w.colliders.len(), ISLANDS.len() + rocks + 15);
        assert!(b.vertex_count() > 30_000);
        println!("STATIC {} GLOW {}", b.vertex_count(), g.vertex_count());
    }
}
