//! Gameplay systems: particles, collectibles, marine life, racing. Pure logic + drawing into builders.
//! They never touch audio/HUD/toasts directly; they push `Event`s that the game loop handles.
//! CONTRACT FILE: keep every `pub` signature exactly as written; fill in the bodies.
use crate::audio::Sfx;
use crate::common::*;
use crate::gfx::*;
use crate::vehicle;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind { Coin, Crystal, Pearl, Chest, Turbo, Shield, Magnet, Repair, O2 }

pub enum Event {
    Toast(String),
    Sfx(Sfx),
    Collect { kind: ItemKind, pos: Vec3 },
    SharkBite,
    RaceFinished { def: usize, time: f32, best: f32, new_best: bool, place: u32 },
}

use std::f32::consts::{PI, TAU};

fn ca(c: u32, a: f32) -> Color { let mut k = hex(c); k.a = a; k }
fn tr(p: Vec3) -> Mat4 { Mat4::from_translation(p) }
fn v3(a: [f32; 3]) -> Vec3 { vec3(a[0], a[1], a[2]) }
fn sc3(x: f32, y: f32, z: f32) -> Mat4 { Mat4::from_scale(vec3(x, y, z)) }

// ---------------------------------------------------------------- particles
#[derive(Clone, Copy)]
struct P { pos: Vec3, vel: Vec3, rgb: Vec3, life: f32, max: f32 }
pub struct Particles { ps: Vec<P>, cursor: usize }
const MAX_P: usize = 600;
impl Particles {
    pub fn new() -> Self {
        Particles { ps: vec![P { pos: Vec3::ZERO, vel: Vec3::ZERO, rgb: Vec3::ONE, life: 0.0, max: 1.0 }; MAX_P], cursor: 0 }
    }
    pub fn spawn(&mut self, pos: Vec3, vel: Vec3, rgb: Vec3, life: f32) {
        self.ps[self.cursor] = P { pos, vel, rgb, life, max: life.max(0.01) };
        self.cursor = (self.cursor + 1) % MAX_P;
    }
    /// Radial burst (collect sparkle / splash / crash). `speed` outward, `up` extra upward velocity.
    pub fn burst(&mut self, pos: Vec3, count: usize, rgb: Vec3, speed: f32, up: f32) {
        for _ in 0..count {
            let p = pos + vec3(rr(-1.0, 1.0), rr(-0.5, 0.5), rr(-1.0, 1.0));
            let v = vec3(rr(-speed, speed), rr(-speed * 0.4, speed) + up, rr(-speed, speed));
            self.spawn(p, v, rgb, rr(0.45, 1.0));
        }
    }
    pub fn update(&mut self, dt: f32) {
        for p in self.ps.iter_mut().filter(|p| p.life > 0.0) {
            p.life -= dt;
            if p.life > 0.0 { p.pos += p.vel * dt; p.vel.y -= 4.5 * dt; }
        }
    }
    /// Draw as additive billboards (draw into the builder passed to Gfx::draw(.., Pass::Additive)).
    pub fn draw(&self, b: &mut MeshBuilder, cam_right: Vec3, cam_up: Vec3) {
        for p in self.ps.iter().filter(|p| p.life > 0.0) {
            let f = p.life / p.max;
            b.billboard(p.pos, 0.26 + 0.3 * f, cam_right, cam_up, Color::new(p.rgb.x, p.rgb.y, p.rgb.z, 0.5 * f));
        }
    }
}

// ------------------------------------------------------------- collectibles
pub struct Item {
    pub kind: ItemKind, pub pos: Vec3, pub base_y: f32, pub collected: bool, pub respawn: f32,
    home: Vec3, spin: f32, scale: f32,
}
pub struct Collectibles { pub items: Vec<Item> }
fn is_pu(k: ItemKind) -> bool { !matches!(k, ItemKind::Coin | ItemKind::Crystal | ItemKind::Pearl | ItemKind::Chest) }
impl Collectibles {
    pub fn new() -> Self {
        macroquad::rand::srand(11);
        let mut c = Collectibles { items: vec![] };
        c.reset();
        c
    }
    /// Re-spawn everything (port spawnAll(), original.html 1904-1965).
    pub fn reset(&mut self) {
        self.items.clear();
        let mut add = |kind: ItemKind, x: f32, y: f32, z: f32| {
            let pos = vec3(x, y, z);
            self.items.push(Item { kind, pos, base_y: y, collected: false, respawn: 0.0, home: pos, spin: 0.0, scale: 1.0 });
        };
        for i in 0..36 {
            let ang = i as f32 / 36.0 * TAU;
            let rad = if i < 18 { rr(48.0, 155.0) } else { rr(180.0, 440.0) };
            let (cx, cz) = (ang.cos() * rad, ang.sin() * rad);
            if ISLANDS.iter().any(|s| dist2d(cx, cz, s.x, s.z) < s.r + 12.0) { continue; }
            add(ItemKind::Coin, cx, 1.4, cz);
        }
        for i in 0..24 {
            let tr = i < 10;
            let cx = if tr { -240.0 + rr(-110.0, 110.0) } else { -175.0 + rr(-120.0, 120.0) };
            let cz = if tr { -240.0 + rr(-110.0, 110.0) } else { 165.0 + rr(-120.0, 120.0) };
            let cy = if tr { rr(-40.0, -24.0) } else { rr(-16.0, -7.0) };
            add(ItemKind::Crystal, cx, cy, cz);
        }
        for p in [[-165., -15., 155.], [-205., -13., 195.], [-140., -14., 180.], [-225., -36., -230.], [-265., -40., -255.],
            [-210., -34., -270.], [180., -20., 188.], [212., -21., 212.]] { add(ItemKind::Pearl, p[0], p[1], p[2]); }
        for p in [[195., -18., 200.], [186., -21., 210.], [208., -20., 190.], [-180., -16., 145.], [-250., -41., -240.]] {
            add(ItemKind::Chest, p[0], p[1], p[2]);
        }
        use ItemKind::*;
        for (k, p) in [(Turbo, [42., 1.8, -32.]), (Shield, [-62., 1.8, 38.]), (Magnet, [95., 1.8, 52.]), (Repair, [-20., 1.8, -155.]),
            (Turbo, [210., 1.8, -110.]), (Shield, [290., 1.8, 120.]), (O2, [-160., -11., 140.]), (O2, [-220., -28., -210.]),
            (O2, [180., -15., 185.]), (Turbo, [-195., -13., 175.]), (Magnet, [200., -16., 210.]), (Shield, [-255., -33., -255.])] {
            add(k, p[0], p[1], p[2]);
        }
        // outer ocean: coin trails, crystals, a few deep chests and boosts so the long trips pay off
        let mut placed = 0;
        while placed < 130 {
            let (ang, rad) = (rr(0.0, TAU), rr(600.0, 2200.0));
            let (x, z) = (ang.cos() * rad, ang.sin() * rad);
            if ISLANDS.iter().any(|s| dist2d(x, z, s.x, s.z) < s.r * 1.6) { continue; }
            match placed % 13 {
                0 => add(ItemKind::Chest, x, seabed_height(x, z) + 2.0, z),
                1 => add(Turbo, x, 1.8, z),
                2 | 3 => add(ItemKind::Crystal, x, rr(-50.0, -12.0), z),
                _ => add(ItemKind::Coin, x, 1.4, z),
            }
            placed += 1;
        }
    }
    /// Bob/spin, sonar scale pulse, magnet pull (radius 34, never powerups), grab radius 5.4,
    /// respawn 25s powerups / 45s others. Pushes Event::Collect.
    pub fn update(&mut self, dt: f32, time: f32, player: Vec3, magnet: bool, ev: &mut Vec<Event>) {
        let pull = if magnet { 34.0 } else { 0.0 };
        for it in self.items.iter_mut() {
            if it.collected {
                it.respawn -= dt;
                if it.respawn <= 0.0 { it.collected = false; it.pos = it.home; }
                continue;
            }
            let pu = is_pu(it.kind);
            it.spin += dt * if pu { 2.4 } else { 1.7 };
            let bob = (time * 2.5 + it.home.x).sin() * 0.45;
            it.pos.y = if it.base_y > 0.0 { wave_height(it.pos.x, it.pos.z, time) + 1.5 + bob * 0.4 } else { it.base_y + bob };
            let d = it.pos.distance(player);
            if pull > 0.0 && d < pull && !pu { it.pos = it.pos.lerp(player, (dt * 7.5).clamp(0.0, 1.0)); }
            if d < 5.4 {
                it.collected = true;
                it.respawn = if pu { 25.0 } else { 45.0 };
                ev.push(Event::Collect { kind: it.kind, pos: it.pos });
            }
        }
    }
    /// Uncollected items whose distance from `c` lies in (r0, r1]: what a sonar sweep just reached.
    pub fn in_ring(&self, c: Vec3, r0: f32, r1: f32) -> Vec<(ItemKind, Vec3)> {
        self.items.iter().filter(|i| !i.collected && { let d = i.pos.distance(c); d > r0 && d <= r1 }).map(|i| (i.kind, i.pos)).collect()
    }
    /// Opaque builder. Only items within `vd` of camera `c` are emitted (render distance).
    pub fn draw(&self, b: &mut MeshBuilder, time: f32, c: Vec3, vd: f32) {
        for it in self.items.iter().filter(|i| !i.collected && i.pos.distance(c) < vd) {
            let m = tr(it.pos) * Mat4::from_rotation_y(it.spin) * Mat4::from_scale(Vec3::splat(it.scale));
            match it.kind {
                ItemKind::Coin => {
                    let cm = m * Mat4::from_rotation_x(PI / 2.0);
                    b.cylinder(&cm, 1.15, 1.15, 0.28, 10, hex(0xd99a00)); // rim
                    b.cylinder(&(cm * Mat4::from_rotation_y(0.3)), 0.8, 0.8, 0.36, 5, hex(0xffe08a)); // embossed centre
                }
                ItemKind::Crystal => {
                    b.octahedron(&(m * sc3(0.75, 1.5, 0.75)), 1.4, hex(0x00c8e0));
                    b.octahedron(&(m * Mat4::from_rotation_y(PI / 4.0) * sc3(0.55, 1.15, 0.55)), 1.4, hex(0xb8fbff));
                }
                ItemKind::Pearl => {
                    b.sphere(&(tr(it.pos) * Mat4::from_scale(Vec3::splat(it.scale))), 1.1, 8, 6, hex(0xf7aef8));
                    b.sphere(&(tr(it.pos + vec3(-0.4, 0.45, 0.5) * it.scale)), 0.28 * it.scale, 4, 3, hex(0xffffff)); // fixed highlight
                }
                ItemKind::Chest => {
                    let (wood, gold) = (hex(0x8a5a1a), hex(0xd4a017));
                    b.cuboid(&(m * tr(vec3(0.0, -0.3, 0.0))), vec3(2.4, 1.0, 1.7), wood);
                    let lid = Mat4::from_rotation_z(PI / 2.0);
                    b.cylinder(&(m * tr(vec3(0.0, 0.2, 0.0)) * lid * sc3(0.8, 1.0, 1.0)), 0.88, 0.88, 2.4, 6, wood);
                    for sx in [-0.8, 0.8] {
                        b.cuboid(&(m * tr(vec3(sx, -0.3, 0.0))), vec3(0.22, 1.02, 1.78), gold);
                        b.cylinder(&(m * tr(vec3(sx, 0.2, 0.0)) * lid * sc3(0.8, 1.0, 1.0)), 0.93, 0.93, 0.22, 6, gold);
                    }
                    b.cuboid(&(m * tr(vec3(0.0, 0.1, 0.9))), vec3(0.4, 0.5, 0.15), hex(0xffd166));
                }
                ItemKind::Turbo => b.octahedron(&m, 1.3, hex(0xff6b00)),
                ItemKind::Shield => b.octahedron(&m, 1.3, hex(0x00f5d4)),
                ItemKind::Repair => b.octahedron(&m, 1.3, hex(0x2ee59d)),
                ItemKind::Magnet => b.rock(&m, 1.2, 0, hex(0x9b5de5)),
                ItemKind::O2 => b.rock(&m, 1.2, 0, hex(0x90e0ef)),
            }
        }
    }
    /// Additive builder: pulsing glow billboards behind power-ups.
    pub fn draw_glow(&self, b: &mut MeshBuilder, cam_right: Vec3, cam_up: Vec3, time: f32, c: Vec3, vd: f32) {
        for it in self.items.iter().filter(|i| !i.collected && i.kind == ItemKind::Chest && i.base_y < 0.0 && i.pos.distance(c) < vd) {
            // faint rising beacon: soft base glow + 3 fading motes drifting up
            b.billboard(it.pos, 5.5 + (time * 2.0 + it.home.x).sin() * 0.6, cam_right, cam_up, ca(0xffd166, 0.16));
            for k in 0..3 {
                let f = ((time * 0.35 + k as f32 / 3.0 + it.home.z * 0.01).fract()).clamp(0.0, 1.0);
                b.billboard(it.pos + vec3(0.0, 2.0 + f * 9.0, 0.0), 1.3 * (1.0 - f * 0.5), cam_right, cam_up, ca(0xffe9a8, 0.22 * (1.0 - f)));
            }
        }
        for it in self.items.iter().filter(|i| !i.collected && is_pu(i.kind) && i.pos.distance(c) < vd) {
            let c = match it.kind {
                ItemKind::Turbo => 0xff6b00, ItemKind::Shield => 0x00f5d4, ItemKind::Magnet => 0x9b5de5,
                ItemKind::Repair => 0x2ee59d, _ => 0x90e0ef,
            };
            let s = 2.8 + (time * 3.0 + it.home.x).sin() * 0.4;
            b.billboard(it.pos, s * it.scale, cam_right, cam_up, ca(c, 0.35));
        }
    }
}

// -------------------------------------------------------------- marine life
struct Fish { c: Vec3, ang: f32, rad: f32, spd: f32, y_off: f32, col: u32, pos: Vec3, dead_t: f32 }
/// Harpoon target ids: sharks are 0..n; other creatures are PREY_ID * kind + index.
pub const PREY_ID: usize = 1000;
const PREY_RESPAWN: f32 = 20.0;
/// Orbiter (dolphin / turtle / manta): centre, angle, radius, speed + computed pose.
struct Orb { c: Vec3, ang: f32, rad: f32, spd: f32, pos: Vec3, pitch: f32, dead_t: f32 }
struct Shark { home: Vec3, pos: Vec3, ang: f32, chasing: bool, chase_t: f32, cooldown: f32, yaw: f32, pitch: f32, hp: i32, dead_t: f32 }
struct Jelly { base: Vec3, pos: Vec3, ph: f32, col: u32, sc: f32, dead_t: f32 }
pub struct Marine { fish: Vec<Fish>, dolphins: Vec<Orb>, turtles: Vec<Orb>, sharks: Vec<Shark>, mantas: Vec<Orb>, jellies: Vec<Jelly> }

/// Quad from 4 local points transformed by `m` (fins; the pipelines don't cull so one quad is double-sided).
fn fq(b: &mut MeshBuilder, m: &Mat4, p: [Vec3; 4], col: Color) {
    b.quad(m.transform_point3(p[0]), m.transform_point3(p[1]), m.transform_point3(p[2]), m.transform_point3(p[3]), col);
}
fn lighten(c: Color, t: f32) -> Color { Color::new(c.r + (1.0 - c.r) * t, c.g + (1.0 - c.g) * t, c.b + (1.0 - c.b) * t, c.a) }
const SHARK_HP: i32 = 3;
const SHARK_RESPAWN: f32 = 30.0;
impl Marine {
    /// Living shark or other sea creature within `range` of `from` whose closest approach to the aim ray is
    /// < `tol`; the one nearest the ray wins. Returns (target id, position). Ids: sharks 0..n, then
    /// `PREY_ID * kind + index` for fish(1) dolphins(2) turtles(3) mantas(4) jellies(5).
    pub fn pick_target(&self, from: Vec3, range: f32, ray_o: Vec3, ray_d: Vec3, tol: f32) -> Option<(usize, Vec3)> {
        let off = |p: Vec3| { let v = p - ray_o; let t = v.dot(ray_d).max(0.0); (v - ray_d * t).length() };
        fn orbs(k: usize, l: &[Orb]) -> impl Iterator<Item = (usize, Vec3)> + '_ { l.iter().enumerate().filter(|(_, o)| o.dead_t <= 0.0).map(move |(i, o)| (PREY_ID * k + i, o.pos)) }
        let sharks = self.sharks.iter().enumerate().filter(|(_, s)| s.dead_t <= 0.0).map(|(i, s)| (i, s.pos));
        let fish = self.fish.iter().enumerate().filter(|(_, f)| f.dead_t <= 0.0).map(|(i, f)| (PREY_ID + i, f.pos));
        let jel = self.jellies.iter().enumerate().filter(|(_, j)| j.dead_t <= 0.0).map(|(i, j)| (PREY_ID * 5 + i, j.pos));
        sharks.chain(fish).chain(orbs(2, &self.dolphins)).chain(orbs(3, &self.turtles)).chain(orbs(4, &self.mantas)).chain(jel)
            .filter(|(_, p)| p.distance(from) <= range && off(*p) < tol)
            .min_by(|a, b| off(a.1).total_cmp(&off(b.1)))
    }
    pub fn shark_pos(&self, i: usize) -> Option<Vec3> { self.sharks.get(i).filter(|s| s.dead_t <= 0.0).map(|s| s.pos) }
    pub fn target_pos(&self, id: usize) -> Option<Vec3> {
        let (k, i) = (id / PREY_ID, id % PREY_ID);
        let orb = |l: &[Orb]| l.get(i).filter(|o| o.dead_t <= 0.0).map(|o| o.pos);
        match k {
            0 => self.shark_pos(i),
            1 => self.fish.get(i).filter(|f| f.dead_t <= 0.0).map(|f| f.pos),
            2 => orb(&self.dolphins), 3 => orb(&self.turtles), 4 => orb(&self.mantas),
            _ => self.jellies.get(i).filter(|j| j.dead_t <= 0.0).map(|j| j.pos),
        }
    }
    /// One hit on a non-shark creature: it dies at once and respawns after 20 s. Returns (name, gold) if it was alive.
    pub fn hit_prey(&mut self, id: usize) -> Option<(&'static str, i32)> {
        let (k, i) = (id / PREY_ID, id % PREY_ID);
        let slot: Option<&mut f32> = match k {
            1 => self.fish.get_mut(i).map(|f| &mut f.dead_t),
            2 => self.dolphins.get_mut(i).map(|o| &mut o.dead_t),
            3 => self.turtles.get_mut(i).map(|o| &mut o.dead_t),
            4 => self.mantas.get_mut(i).map(|o| &mut o.dead_t),
            _ => self.jellies.get_mut(i).map(|j| &mut j.dead_t),
        };
        let t = slot.filter(|t| **t <= 0.0)?;
        *t = PREY_RESPAWN;
        Some([("Fish", 10), ("Dolphin", 40), ("Turtle", 30), ("Manta", 60), ("Jellyfish", 20)][(k.clamp(1, 5)) - 1])
    }
    /// One hit; true when it killed the shark (it respawns at home after 30 s).
    pub fn hit_shark(&mut self, i: usize) -> bool {
        let Some(s) = self.sharks.get_mut(i).filter(|s| s.dead_t <= 0.0) else { return false };
        s.hp -= 1; s.chasing = false;
        if s.hp <= 0 { s.dead_t = SHARK_RESPAWN; true } else { false }
    }
    pub fn new() -> Self {
        macroquad::rand::srand(11);
        let centers = [[-175., -12., 165.], [195., -18., 200.], [0., -10., -30.], [-120., -14., 90.]];
        let cols = [0xffbe0b, 0x00f5d4, 0xff5d8f, 0x3a86ff, 0xfb5607];
        let fish = (0..140).map(|i| Fish {
            c: v3(centers[i % 4]), ang: rr(0.0, TAU), rad: rr(12.0, 42.0), spd: rr(0.45, 0.95), y_off: rr(-4.0, 4.0),
            col: cols[i % 5], pos: Vec3::ZERO, dead_t: 0.0,
        }).collect();
        let dolphins = (0..6).map(|i| Orb {
            c: if i < 3 { vec3(35.0, 0.0, 25.0) } else { vec3(-55.0, 0.0, -130.0) }, ang: i as f32 * 1.4,
            rad: 45.0 + (i % 3) as f32 * 18.0, spd: 0.48 + (i % 2) as f32 * 0.12, pos: Vec3::ZERO, pitch: 0.0, dead_t: 0.0,
        }).collect();
        let turtles = (0..6).map(|_| Orb {
            c: vec3(-175.0 + rr(-50.0, 50.0), rr(-14.0, -7.0), 165.0 + rr(-50.0, 50.0)), ang: rr(0.0, 6.28),
            rad: rr(16.0, 34.0), spd: rr(0.18, 0.3), pos: Vec3::ZERO, pitch: 0.0, dead_t: 0.0,
        }).collect();
        let sharks = [[-230., -26., -220.], [-275., -32., -270.], [185., -17., 215.], [-195., -18., 120.]].iter().map(|p| Shark {
            home: v3(*p), pos: v3(*p), ang: rr(0.0, 6.28), chasing: false, chase_t: 0.0, cooldown: 0.0, yaw: 0.0, pitch: 0.0, hp: SHARK_HP, dead_t: 0.0,
        }).collect();
        let mantas = (0..2).map(|i| Orb {
            c: vec3(195.0, -15.0, 200.0), ang: i as f32 * 3.1, rad: 28.0 + i as f32 * 16.0, spd: 0.2 + i as f32 * 0.05,
            pos: Vec3::ZERO, pitch: 0.0, dead_t: 0.0,
        }).collect();
        let jcols = [0xff7ad9, 0x7ae7ff, 0xb28dff, 0xffa8d8];
        let jellies = (0..10).map(|i| {
            let reef = i < 6;
            let base = if reef { vec3(-175.0 + rr(-45.0, 45.0), rr(-13.0, -8.0), 165.0 + rr(-45.0, 45.0)) }
                       else { vec3(-240.0 + rr(-45.0, 45.0), rr(-34.0, -24.0), -240.0 + rr(-45.0, 45.0)) };
            Jelly { base, pos: base, ph: rr(0.0, TAU), col: jcols[i % 4], sc: rr(0.9, 1.5), dead_t: 0.0 }
        }).collect();
        Marine { fish, dolphins, turtles, sharks, mantas, jellies }
    }
    /// Returns true while any shark is chasing. Pushes Event::SharkBite (+ Event::Sfx(Sfx::Shark) on lock-on).
    pub fn update(&mut self, dt: f32, time: f32, player: Vec3, underwater: bool, ev: &mut Vec<Event>) -> bool {
        for (i, f) in self.fish.iter_mut().enumerate() {
            f.ang += f.spd * dt;
            f.dead_t = (f.dead_t - dt).max(0.0);
            f.pos = vec3(f.c.x + f.ang.cos() * f.rad, f.c.y + f.y_off + (time * 2.2 + i as f32).sin() * 0.7, f.c.z + f.ang.sin() * f.rad);
        }
        for o in self.dolphins.iter_mut().chain(&mut self.turtles).chain(&mut self.mantas) { o.dead_t = (o.dead_t - dt).max(0.0); }
        for j in self.jellies.iter_mut() { j.dead_t = (j.dead_t - dt).max(0.0); }
        for d in self.dolphins.iter_mut() {
            d.ang += d.spd * dt;
            let leap = (time * 2.6 + d.ang * 2.0).sin();
            let y = if leap > 0.0 { leap * 3.8 - 0.5 } else { leap * 2.2 - 0.5 };
            d.pos = vec3(d.c.x + d.ang.cos() * d.rad, y, d.c.z + d.ang.sin() * d.rad);
            d.pitch = (time * 2.6 + d.ang * 2.0).cos() * 0.55;
        }
        for t in self.turtles.iter_mut() {
            t.ang += t.spd * dt;
            t.pos = vec3(t.c.x + t.ang.cos() * t.rad, t.c.y + (time + t.ang).sin() * 0.8, t.c.z + t.ang.sin() * t.rad);
        }
        for m in self.mantas.iter_mut() {
            m.ang += m.spd * dt;
            m.pos = vec3(m.c.x + m.ang.cos() * m.rad, m.c.y + (time * 0.5 + m.ang).sin() * 1.8, m.c.z + m.ang.sin() * m.rad);
        }
        for j in self.jellies.iter_mut() {
            j.pos = j.base + vec3((time * 0.13 + j.ph).sin() * 7.0, (time * 0.4 + j.ph).sin() * 1.6, (time * 0.11 + j.ph * 1.3).cos() * 7.0);
        }
        let mut any = false;
        for s in self.sharks.iter_mut() {
            if s.dead_t > 0.0 {
                s.dead_t -= dt;
                if s.dead_t <= 0.0 { s.hp = SHARK_HP; s.pos = s.home; s.cooldown = 4.0; }
                continue;
            }
            if s.cooldown > 0.0 { s.cooldown -= dt; }
            let dp = s.pos.distance(player);
            if underwater && s.cooldown <= 0.0 && dp < 58.0 && !s.chasing {
                s.chasing = true;
                s.chase_t = 6.5;
                ev.push(Event::Sfx(Sfx::Shark));
            }
            if !underwater || s.chase_t <= 0.0 || dp > 95.0 { s.chasing = false; }
            if s.chasing {
                any = true;
                s.chase_t -= dt;
                let dir = (player - s.pos) / dp.max(0.01);
                s.pos += dir * 19.5 * dt;
                s.pos.y = s.pos.y.min(-3.5);
                s.yaw = (-dir.x).atan2(-dir.z);
                s.pitch = dir.y.clamp(-1.0, 1.0).asin();
                if dp < 5.2 {
                    ev.push(Event::SharkBite);
                    s.chasing = false;
                    s.cooldown = 8.0;
                }
            } else {
                s.ang += 0.35 * dt;
                let t = vec3(s.home.x + s.ang.cos() * 34.0, s.home.y + (time * 0.8 + s.ang).sin() * 2.5, s.home.z + s.ang.sin() * 34.0);
                s.pos = s.pos.lerp(t, (dt * 1.4).clamp(0.0, 1.0));
                s.yaw = PI - s.ang;
                s.pitch = 0.0;
            }
        }
        any
    }
    /// Opaque builder. All models face -z in local space.
    pub fn shark_positions(&self) -> Vec<Vec3> { self.sharks.iter().filter(|s| s.dead_t <= 0.0).map(|s| s.pos).collect() }
    /// Draws creatures within `vd` of camera `c` (render distance).
    pub fn draw(&self, b: &mut MeshBuilder, time: f32, c: Vec3, vd: f32) {
        let n = |p: Vec3| p.distance(c) < vd;
        let rx = |a: f32| Mat4::from_rotation_x(a);
        // fish: tapered body, wagging forked tail, dorsal fin
        for (i, f) in self.fish.iter().enumerate().filter(|(_, f)| f.dead_t <= 0.0 && n(f.pos)) {
            let col = hex(f.col);
            let wag = (time * 9.0 + i as f32 * 1.7).sin();
            let m = tr(f.pos) * Mat4::from_rotation_y(PI - f.ang) * Mat4::from_rotation_y(wag * 0.1);
            b.cone(&(m * rx(-PI / 2.0) * sc3(0.6, 1.0, 1.0)), 0.32, 1.35, 4, col);
            let tx = wag * 0.38;
            fq(b, &m, [vec3(0.0, 0.1, 0.6), vec3(tx, 0.5, 1.3), vec3(tx * 0.6, 0.0, 1.0), vec3(tx, -0.5, 1.3)], lighten(col, 0.3));
            fq(b, &m, [vec3(0.0, 0.26, -0.2), vec3(0.0, 0.62, 0.2), vec3(0.0, 0.5, 0.35), vec3(0.0, 0.24, 0.45)], lighten(col, 0.3));
        }
        // dolphins: body + pale belly, beak, dorsal, flippers, flukes that pump up/down
        let (dc, dl) = (hex(0x5d8aa8), hex(0xcfe3ee));
        for d in self.dolphins.iter().filter(|o| o.dead_t <= 0.0 && n(o.pos)) {
            let m = tr(d.pos) * Mat4::from_rotation_y(PI - d.ang) * rx(d.pitch);
            b.sphere(&(m * sc3(0.5, 0.5, 1.8)), 1.0, 8, 6, dc);
            b.sphere(&(m * tr(vec3(0.0, -0.17, -0.1)) * sc3(0.44, 0.34, 1.6)), 1.0, 6, 3, dl);
            b.cone(&(m * tr(vec3(0.0, -0.05, -2.0)) * rx(-PI / 2.0)), 0.17, 1.0, 5, dc);
            fq(b, &m, [vec3(0.0, 0.42, -0.4), vec3(0.0, 1.15, 0.35), vec3(0.0, 0.9, 0.5), vec3(0.0, 0.4, 0.6)], dc);
            for sx in [-1.0, 1.0] {
                fq(b, &m, [vec3(sx * 0.3, -0.15, -1.05), vec3(sx * 1.2, -0.7, -0.5), vec3(sx * 1.1, -0.7, -0.3), vec3(sx * 0.3, -0.2, -0.5)], dc);
            }
            let mt = m * tr(vec3(0.0, 0.0, 1.5)) * rx((time * 6.0 + d.ang).sin() * 0.35);
            b.cone(&(mt * tr(vec3(0.0, 0.0, 0.8)) * rx(PI / 2.0)), 0.38, 1.6, 6, dc);
            fq(b, &mt, [vec3(0.0, 0.0, 1.4), vec3(1.1, 0.0, 2.1), vec3(0.0, 0.0, 1.85), vec3(-1.1, 0.0, 2.1)], dc);
        }
        // turtles: domed shell, bobbing head, four flapping flippers
        let (shell, skin) = (hex(0x386641), hex(0x6a994e));
        for t in self.turtles.iter().filter(|o| o.dead_t <= 0.0 && n(o.pos)) {
            let m = tr(t.pos) * Mat4::from_rotation_y(PI - t.ang);
            let flap = (time * 2.2 + t.ang * 3.0).sin() * 0.5;
            b.sphere(&(m * sc3(1.0, 0.42, 1.25)), 1.1, 8, 5, shell);
            b.sphere(&(m * tr(vec3(0.0, 0.05 + flap * 0.05, -1.45))), 0.35, 6, 3, skin);
            for sx in [-1.0, 1.0] {
                let f = m * tr(vec3(sx * 1.0, -0.05, -0.6)) * Mat4::from_rotation_z(sx * flap);
                fq(b, &f, [vec3(0.0, 0.0, -0.45), vec3(sx * 1.9, 0.0, -0.7), vec3(sx * 1.7, 0.0, -0.15), vec3(0.0, 0.0, 0.25)], skin);
                let r = m * tr(vec3(sx * 0.8, -0.1, 0.95)) * Mat4::from_rotation_z(-sx * flap * 0.6);
                fq(b, &r, [vec3(0.0, 0.0, -0.2), vec3(sx * 0.9, 0.0, 0.1), vec3(sx * 0.8, 0.0, 0.5), vec3(0.0, 0.0, 0.3)], skin);
            }
        }
        // sharks: head/body, pale belly, dorsal + pectoral fins, tail that sweeps (faster while chasing)
        let (sc, sl) = (hex(0x495867), hex(0xd8e0e6));
        for (i, s) in self.sharks.iter().enumerate().filter(|(_, s)| s.dead_t <= 0.0 && n(s.pos)) {
            let m = tr(s.pos) * Mat4::from_rotation_y(s.yaw) * rx(s.pitch);
            b.sphere(&(m * tr(vec3(0.0, 0.0, -0.8)) * sc3(0.95, 0.9, 1.9)), 1.0, 8, 5, sc);
            b.sphere(&(m * tr(vec3(0.0, -0.4, -0.8)) * sc3(0.85, 0.5, 1.7)), 1.0, 6, 3, sl);
            b.cone(&(m * tr(vec3(0.0, 0.0, -2.9)) * rx(-PI / 2.0)), 0.5, 1.0, 6, sc);
            fq(b, &m, [vec3(0.0, 0.85, -0.5), vec3(0.0, 2.1, 0.7), vec3(0.0, 1.5, 0.8), vec3(0.0, 0.8, 0.9)], sc);
            for sx in [-1.0, 1.0] {
                fq(b, &m, [vec3(sx * 0.6, -0.3, -1.2), vec3(sx * 2.2, -1.3, 0.2), vec3(sx * 1.7, -1.0, 0.4), vec3(sx * 0.7, -0.4, 0.0)], sc);
            }
            let w = (time * if s.chasing { 8.0 } else { 3.5 } + i as f32 * 2.0).sin() * 0.3;
            let mt = m * tr(vec3(0.0, 0.0, 1.0)) * Mat4::from_rotation_y(w);
            b.cone(&(mt * tr(vec3(0.0, 0.0, 1.3)) * rx(PI / 2.0)), 0.75, 2.6, 6, sc);
            fq(b, &mt, [vec3(0.0, 0.0, 2.0), vec3(0.0, 1.6, 3.3), vec3(0.0, 0.5, 3.0), vec3(0.0, 0.0, 2.7)], sc);
            fq(b, &mt, [vec3(0.0, 0.0, 2.2), vec3(0.0, -1.0, 3.0), vec3(0.0, -0.2, 2.7), vec3(0.0, 0.0, 2.5)], sc);
        }
        // manta rays: flat body, wings that undulate, thin tail
        let mc = hex(0x2f4252);
        for m_ in self.mantas.iter().filter(|o| o.dead_t <= 0.0 && n(o.pos)) {
            let m = tr(m_.pos) * Mat4::from_rotation_y(PI - m_.ang) * Mat4::from_rotation_z((time * 0.9 + m_.ang).sin() * 0.06);
            let f = (time * 1.8 + m_.ang).sin() * 0.9;
            b.sphere(&(m * sc3(1.0, 0.28, 1.6)), 1.0, 8, 4, mc);
            for sx in [-1.0, 1.0] {
                let (p1, p2) = (vec3(sx * 2.2, f * 0.7, -0.5), vec3(sx * 2.2, f * 0.7, 0.7));
                fq(b, &m, [vec3(sx * 0.3, 0.0, -0.8), p1, p2, vec3(sx * 0.3, 0.0, 0.8)], mc);
                fq(b, &m, [p1, vec3(sx * 4.6, f * 1.9, 0.2), vec3(sx * 3.4, f * 1.6, 0.9), p2], mc);
            }
            b.cone(&(m * tr(vec3(0.0, 0.0, 2.8)) * rx(PI / 2.0)), 0.1, 2.6, 4, mc);
        }
    }
    /// Translucent parts (jellyfish bells + tentacles). Call with the Alpha-pass builder.
    pub fn draw_alpha(&self, b: &mut MeshBuilder, time: f32, c: Vec3, vd: f32) {
        for j in self.jellies.iter().filter(|j| j.dead_t <= 0.0 && j.pos.distance(c) < vd) {
            let p = (time * 2.2 + j.ph).sin();
            let s = j.sc;
            let c = |a: f32| { let mut k = lighten(hex(j.col), 0.0); k.a = a; k };
            b.sphere(&(tr(j.pos) * sc3(s * (1.0 + 0.1 * p), s * (0.65 - 0.12 * p), s * (1.0 + 0.1 * p))), 1.0, 8, 4, c(0.36));
            for k in 0..4 {
                let a = k as f32 * TAU / 4.0 + j.ph;
                let root = j.pos + vec3(a.cos() * 0.55 * s, -0.25 * s, a.sin() * 0.55 * s);
                let mut prev = root;
                for seg in 1..=3 {
                    let sw = (time * 2.0 + j.ph + seg as f32 * 0.9 + k as f32).sin() * 0.28 * seg as f32;
                    let q = root + vec3(sw, -(seg as f32) * 0.9 * s, sw * 0.6);
                    let w = vec3(0.07 * s, 0.0, 0.0);
                    b.quad(prev - w, prev + w, q + w, q - w, c(0.5));
                    prev = q;
                }
            }
        }
    }
}

// ------------------------------------------------------------------- racing
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RaceState { Idle, Countdown, Racing }

pub struct RaceStart { pub pos: Vec3, pub yaw: f32, pub underwater: bool }

struct Rival { pos: Vec3, yaw: f32, cp: usize, lap: u32, spd: f32, active: bool, color: u32, roll: f32, lane: f32 }

/// Island-avoiding heading (x,z unit vector): the wanted direction plus a repulsion + tangential
/// "go around" push from every island whose clearance ring is near. shortcut: purely local field, no path
/// planning; concave island clusters could trap it, the hard projection in `step_rival` is the backstop.
fn steer_dir(pos: Vec2, yaw: f32, want: Vec2, look: f32) -> Vec2 {
    let fwd = vec2(-yaw.sin(), -yaw.cos());
    let mut d = want;
    for i in ISLANDS.iter() {
        let e = pos - vec2(i.x, i.z);
        let dist = e.length().max(0.01);
        let reach = i.r * 0.92 + 8.0 + look;
        if dist > reach || (e.dot(fwd) > 0.3 * dist && dist > i.r + 14.0) { continue; } // behind us: ignore
        let w = ((reach - dist) / look).clamp(0.0, 1.0);
        let rad = e / dist;
        let mut tan = vec2(-rad.y, rad.x);
        if tan.dot(want) < 0.0 || (tan.dot(want).abs() < 0.05 && tan.dot(fwd) < 0.0) { tan = -tan; }
        d += (rad * 0.6 + tan) * (w * w * 3.0 + w);
    }
    d.normalize_or_zero()
}

/// One AI step toward `t`. Returns the pre-move distance to `t`.
fn step_rival(r: &mut Rival, t: Vec3, dt: f32, time: f32, idx: usize, mul: f32) -> f32 {
    let (dx, dz) = (t.x - r.pos.x, t.z - r.pos.z);
    let dist = dx.hypot(dz);
    let to = vec2(dx, dz) / dist.max(0.01);
    let aim = (to * dist + vec2(-to.y, to.x) * r.lane * (dist / 60.0).min(1.0)).normalize_or_zero();
    let d = steer_dir(vec2(r.pos.x, r.pos.z), r.yaw, aim, 55.0);
    let mut diff = (-d.x).atan2(-d.y) - r.yaw;
    while diff > PI { diff -= TAU; }
    while diff < -PI { diff += TAU; }
    let turn = diff.clamp(-2.5 * dt, 2.5 * dt);
    r.yaw += turn;
    let bank = ((turn / dt.max(1e-4)) * 0.16).clamp(-0.4, 0.4);
    r.roll += (bank - r.roll) * (dt * 5.0).min(1.0);
    let spd = r.spd * mul * (1.0 + 0.03 * (time * 0.7 + idx as f32 * 2.3).sin()) * (1.0 - 0.4 * (diff.abs() / 1.2).min(1.0));
    r.pos.x += -r.yaw.sin() * spd * dt;
    r.pos.z += -r.yaw.cos() * spd * dt;
    for i in ISLANDS.iter() { // hard backstop: never inside the collision circle
        let (ex, ez) = (r.pos.x - i.x, r.pos.z - i.z);
        let (dd, lim) = (ex.hypot(ez).max(0.01), i.r * 0.92 + 3.0);
        if dd < lim { r.pos.x = i.x + ex / dd * lim; r.pos.z = i.z + ez / dd * lim; }
    }
    r.pos.y = wave_height(r.pos.x, r.pos.z, time) + 0.15;
    dist
}

fn race_score(def: &RaceDef, lap: u32, cp: usize, p: Vec3) -> f32 {
    let g = def.checkpoints[cp];
    lap as f32 * 10000.0 + cp as f32 * 500.0 - dist2d(p.x, p.z, g[0], g[2])
}

/// Rival strength. `speed`: top-speed multiplier; `ahead`/`behind`: how strongly a rival slows when it leads /
/// speeds up when it trails the player (rubber band); `reward`: gold multiplier.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Difficulty { Easy, Medium, Undefeatable }
impl Difficulty {
    pub fn next(self) -> Self { match self { Difficulty::Easy => Difficulty::Medium, Difficulty::Medium => Difficulty::Undefeatable, Difficulty::Undefeatable => Difficulty::Easy } }
    pub fn from_index(i: u8) -> Self { match i { 0 => Difficulty::Easy, 1 => Difficulty::Medium, _ => Difficulty::Undefeatable } }
    pub fn index(self) -> u8 { self as u8 }
    pub fn name(self) -> &'static str { match self { Difficulty::Easy => "Easy", Difficulty::Medium => "Medium", Difficulty::Undefeatable => "Undefeatable" } }
    fn speed(self) -> f32 { match self { Difficulty::Easy => 0.7, Difficulty::Medium => 1.0, Difficulty::Undefeatable => 1.4 } }
    fn ahead(self) -> f32 { match self { Difficulty::Easy => 0.15, Difficulty::Medium => 0.07, Difficulty::Undefeatable => 0.0 } }
    fn behind(self) -> f32 { match self { Difficulty::Easy => 0.03, Difficulty::Medium => 0.07, Difficulty::Undefeatable => 0.22 } }
    pub fn reward(self) -> f32 { match self { Difficulty::Easy => 0.6, Difficulty::Medium => 1.0, Difficulty::Undefeatable => 2.0 } }
}

pub struct Racing {
    pub difficulty: Difficulty,
    pub state: RaceState,
    pub active: Option<usize>, // index into RACES
    pub countdown: f32,        // seconds left (3.2 -> 0)
    pub timer: f32,
    pub cp_index: usize,
    pub lap: u32,
    pub best: [f32; 4],        // personal bests, 0.0 = none (game loads/saves these)
    last_count: i32,
    rivals: [Rival; 2],
}
impl Racing {
    pub fn new() -> Self {
        let rv = |spd, color| Rival { pos: Vec3::ZERO, yaw: 0.0, cp: 0, lap: 1, spd, active: false, color, roll: 0.0, lane: 0.0 };
        Racing { difficulty: Difficulty::Medium, state: RaceState::Idle, active: None, countdown: 0.0, timer: 0.0, cp_index: 0, lap: 1, best: [0.0; 4],
            last_count: 4, rivals: [rv(37.0, 0xff4d6d), rv(33.0, 0xffb703)] }
    }
    /// Index of a race whose start marker is within 22 units (only when Idle).
    pub fn find_nearby(&self, player: Vec3) -> Option<usize> {
        if self.state != RaceState::Idle { return None; }
        RACES.iter().position(|r| dist2d(player.x, player.z, r.start[0], r.start[2]) < 22.0)
    }
    /// Begin countdown; returns where to teleport the player (facing first checkpoint).
    pub fn start(&mut self, def: usize) -> RaceStart {
        let d = &RACES[def];
        self.active = Some(def);
        self.state = RaceState::Countdown;
        self.countdown = 3.2;
        self.last_count = 4;
        self.timer = 0.0;
        self.cp_index = 0;
        self.lap = 1;
        let cp = d.checkpoints[0];
        let h = (d.start[0] - cp[0]).atan2(d.start[2] - cp[2]);
        for (i, r) in self.rivals.iter_mut().enumerate() {
            let off = if i == 0 { -7.0 } else { 7.0 };
            r.active = d.ai;
            r.cp = 0;
            r.lap = 1;
            r.spd = if i == 0 { 37.0 } else { 33.0 } * self.difficulty.speed();
            r.pos = vec3(d.start[0] + h.cos() * off, 0.2, d.start[2] - h.sin() * off);
            r.yaw = h;
            r.roll = 0.0;
            r.lane = if i == 0 { -6.0 } else { 6.0 };
        }
        RaceStart { pos: vec3(d.start[0], if d.underwater { d.start[1] } else { 0.0 }, d.start[2]), yaw: h, underwater: d.underwater }
    }
    pub fn quit(&mut self) {
        self.active = None;
        self.state = RaceState::Idle;
        for r in self.rivals.iter_mut() { r.active = false; }
    }
    /// Countdown beeps (Sfx::CountBeep each of 3,2,1; Sfx::CountGo), checkpoint pass radius 14,
    /// laps, finish -> Event::RaceFinished, AI rivals (speeds 37/33, turn 2.5 rad/s, ride wave_height).
    pub fn update(&mut self, dt: f32, time: f32, player: Vec3, ev: &mut Vec<Event>) {
        let Some(di) = self.active else { return };
        if self.state == RaceState::Idle { return; }
        let def = &RACES[di];
        if self.state == RaceState::Countdown {
            self.countdown -= dt;
            let ci = self.countdown.ceil() as i32;
            if ci != self.last_count && (1..=3).contains(&ci) {
                self.last_count = ci;
                ev.push(Event::Sfx(Sfx::CountBeep));
            }
            if self.countdown <= 0.0 {
                self.state = RaceState::Racing;
                ev.push(Event::Sfx(Sfx::CountGo));
            }
            return;
        }
        self.timer += dt;
        let g = v3(def.checkpoints[self.cp_index]);
        let dg = if def.underwater { player.distance(g) } else { dist2d(player.x, player.z, g.x, g.z) };
        if dg < 14.0 {
            ev.push(Event::Sfx(Sfx::Coin));
            self.cp_index += 1;
            if self.cp_index >= def.checkpoints.len() {
                if self.lap < def.laps {
                    self.lap += 1;
                    self.cp_index = 0;
                    ev.push(Event::Toast(format!("Lap {}/{}!", self.lap, def.laps)));
                } else {
                    let place = self.place(player);
                    let new_best = self.best[di] <= 0.0 || self.timer < self.best[di];
                    if new_best { self.best[di] = self.timer; }
                    let (time_, best) = (self.timer, self.best[di]);
                    self.quit();
                    ev.push(Event::RaceFinished { def: di, time: time_, best, new_best, place });
                    return;
                }
            }
        }
        let (n, dif) = (def.checkpoints.len(), self.difficulty);
        let ps = race_score(def, self.lap, self.cp_index, player);
        for (i, r) in self.rivals.iter_mut().enumerate().filter(|(_, r)| r.active) {
            let t = v3(def.checkpoints[r.cp]);
            // rubber band: +-7% by how far ahead of / behind the player it is (finished rivals just idle)
            let lead = ((race_score(def, r.lap, r.cp, r.pos) - ps) / 300.0).clamp(-1.0, 1.0); // >0: rival ahead
            let mul = if r.spd <= 10.0 { 1.0 } else if lead > 0.0 { 1.0 - lead * dif.ahead() } else { 1.0 - lead * dif.behind() };
            let d = step_rival(r, t, dt, time, i, mul);
            if d < 14.0 {
                r.cp += 1;
                if r.cp >= n {
                    if r.lap < def.laps { r.lap += 1; r.cp = 0; } else { r.cp = n - 1; r.spd = 5.0; }
                }
            }
        }
    }
    /// 1-based position vs rivals (original computePlace).
    pub fn place(&self, player: Vec3) -> u32 {
        let Some(di) = self.active else { return 1 };
        let def = &RACES[di];
        if !def.ai { return 1; }
        let score = |lap: u32, cp: usize, p: Vec3| race_score(def, lap, cp, p);
        let ps = score(self.lap, self.cp_index, player);
        1 + self.rivals.iter().filter(|r| r.active && score(r.lap, r.cp, r.pos) > ps).count() as u32
    }
    /// Text for the big countdown overlay ("3","2","1","GO!") if one should be on screen now.
    pub fn countdown_text(&self) -> Option<&'static str> {
        match self.state {
            RaceState::Countdown => match self.countdown.ceil() as i32 { 3 => Some("3"), 2 => Some("2"), 1 => Some("1"), _ => None },
            RaceState::Racing if self.timer < 0.65 => Some("GO!"),
            _ => None,
        }
    }
    /// Idle: start beacons for all 4 races (beam+spinning ring) into `alpha`/`opaque`.
    /// Active: next-checkpoint gate (ring + beam) and rival boats.
    /// `opaque` gets rival boats; `alpha` gets beams and rings.
    pub fn draw(&self, opaque: &mut MeshBuilder, alpha: &mut MeshBuilder, time: f32) {
        let Some(di) = self.active.filter(|_| self.state != RaceState::Idle) else {
            for r in RACES.iter() {
                let (col, s) = (if r.underwater { 0x00f5ff } else { 0xffb703 }, v3(r.start));
                let (bh, by) = if r.underwater { (22.0, 0.0) } else { (42.0, 18.0) };
                alpha.beam(&tr(s + vec3(0.0, by, 0.0)), 1.6, 1.6, bh, 12, ca(col, 0.34));
                let rot = if r.underwater { Mat4::IDENTITY } else { Mat4::from_rotation_x(PI / 2.0) };
                let y = if r.underwater { 0.0 } else { 1.5 };
                alpha.torus(&(tr(s + vec3(0.0, y, 0.0)) * rot * Mat4::from_rotation_z(time * 1.4)), 6.5, 0.5, 8, 24, TAU, ca(col, 1.0));
            }
            return;
        };
        let def = &RACES[di];
        let g = v3(def.checkpoints[self.cp_index]);
        let gp = vec3(g.x, if g.y == 0.0 { 2.5 } else { g.y }, g.z);
        let col = if def.underwater { 0x00f5ff } else { 0x2ee59d };
        alpha.torus(&(tr(gp) * Mat4::from_rotation_z(time * 2.2)), 9.5, 0.75, 10, 28, TAU, ca(col, 1.0));
        if !def.underwater { alpha.beam(&tr(gp + vec3(0.0, 22.0, 0.0)), 2.5, 2.5, 55.0, 10, ca(0x00ffaa, 0.2)); }
        for r in self.rivals.iter().filter(|r| r.active) {
            if r.roll.abs() < 0.01 { vehicle::draw_rival(opaque, r.pos, r.yaw, time, hex(r.color)); continue; }
            // draw_rival has no roll parameter: same hull geometry with a bank rotation (keep in sync with vehicle.rs)
            let base = tr(r.pos) * Mat4::from_rotation_y(r.yaw) * Mat4::from_rotation_z(r.roll);
            let col = hex(r.color);
            opaque.cuboid(&(base * tr(vec3(0.0, 0.1, 0.0))), vec3(2.5, 0.9, 5.8), col);
            opaque.cone(&(base * tr(vec3(0.0, 0.1, -4.0)) * Mat4::from_scale(vec3(1.0, 0.42, 1.0)) * Mat4::from_rotation_x(-PI / 2.0)), 1.35, 2.4, 5, col);
            opaque.cuboid(&(base * tr(vec3(0.0, 0.78, -0.3))), vec3(1.8, 0.65, 2.0), hex(0x0a1e33));
            opaque.cuboid(&(base * tr(vec3(0.0, 0.48, 2.8))), vec3(1.0, 0.35, 0.5), hex(0x223344));
        }
    }
    /// Position of the next checkpoint for the minimap, if racing.
    pub fn next_checkpoint(&self) -> Option<Vec3> {
        let di = self.active.filter(|_| self.state != RaceState::Idle)?;
        Some(v3(RACES[di].checkpoints[self.cp_index]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(c: &Collectibles, k: ItemKind) -> usize { c.items.iter().filter(|i| i.kind == k).count() }

    #[test]
    fn spawn_counts() {
        let mut c = Collectibles::new();
        let outer: Vec<_> = c.items.iter().filter(|i| i.pos.x.hypot(i.pos.z) > 590.0).map(|i| i.kind).collect();
        assert_eq!(outer.len(), 130);
        c.items.retain(|i| i.pos.x.hypot(i.pos.z) <= 590.0);
        let coins = count(&c, ItemKind::Coin);
        assert!(coins >= 20 && coins <= 36, "coins {coins}");
        assert_eq!(count(&c, ItemKind::Crystal), 24);
        assert_eq!(count(&c, ItemKind::Pearl), 8);
        assert_eq!(count(&c, ItemKind::Chest), 5);
        assert_eq!(c.items.iter().filter(|i| is_pu(i.kind)).count(), 12);
    }

    #[test]
    fn grab_and_respawn() {
        let mut c = Collectibles::new();
        let i = c.items.iter().position(|i| i.kind == ItemKind::Pearl).unwrap();
        let p = c.items[i].pos;
        let mut ev = vec![];
        c.update(0.016, 0.0, p, false, &mut ev);
        assert!(c.items[i].collected && ev.iter().any(|e| matches!(e, Event::Collect { kind: ItemKind::Pearl, .. })));
        c.update(44.0, 0.0, Vec3::splat(9999.0), false, &mut ev);
        assert!(c.items[i].collected);
        c.update(1.5, 0.0, Vec3::splat(9999.0), false, &mut ev);
        assert!(!c.items[i].collected);
        let j = c.items.iter().position(|i| i.kind == ItemKind::Turbo).unwrap();
        c.items[j].collected = true;
        c.items[j].respawn = 25.0;
        c.update(25.1, 0.0, Vec3::splat(9999.0), false, &mut ev);
        assert!(!c.items[j].collected);
    }

    #[test]
    fn magnet_skips_powerups() {
        let mut c = Collectibles::new();
        c.items.retain(|i| matches!(i.kind, ItemKind::Turbo | ItemKind::Pearl));
        let pu = c.items.iter().position(|i| i.kind == ItemKind::Turbo).unwrap();
        let pe = c.items.iter().position(|i| i.kind == ItemKind::Pearl).unwrap();
        let player = c.items[pu].pos + vec3(20.0, 0.0, 0.0);
        let (p0, q0) = (c.items[pu].pos.x, c.items[pe].pos);
        let mut ev = vec![];
        c.update(0.016, 0.0, player, true, &mut ev);
        assert_eq!(c.items[pu].pos.x, p0);
        // pearl far from player is untouched too, but near one is pulled
        let player2 = q0 + vec3(15.0, 0.0, 0.0);
        c.update(0.016, 0.0, player2, true, &mut ev);
        assert!(c.items[pe].pos.distance(player2) < 15.0);
    }

    #[test]
    fn countdown_then_race_finishes_first() {
        let mut r = Racing::new();
        let mut ev = vec![];
        let s = r.start(2); // slalom: no AI, 1 lap
        assert!((-s.yaw.sin() - (RACES[2].checkpoints[0][0] - RACES[2].start[0]) / 
            dist2d(RACES[2].start[0], RACES[2].start[2], RACES[2].checkpoints[0][0], RACES[2].checkpoints[0][2])).abs() < 1e-4);
        assert_eq!(r.countdown_text(), None);
        for _ in 0..200 { r.update(0.02, 0.0, s.pos, &mut ev); }
        assert!(r.state == RaceState::Racing);
        assert_eq!(ev.iter().filter(|e| matches!(e, Event::Sfx(Sfx::CountBeep))).count(), 3);
        assert!(ev.iter().any(|e| matches!(e, Event::Sfx(Sfx::CountGo))));
        ev.clear();
        for cp in RACES[2].checkpoints {
            r.update(0.5, 0.0, v3(*cp), &mut ev);
        }
        assert!(r.state == RaceState::Idle);
        match ev.last() {
            Some(Event::RaceFinished { def: 2, place: 1, new_best: true, .. }) => {}
            _ => panic!("no finish"),
        }
        assert!(r.best[2] > 0.0);
    }

    #[test]
    fn laps_and_place() {
        let mut r = Racing::new();
        let mut ev = vec![];
        let s = r.start(0); // 2 laps, AI
        r.state = RaceState::Racing;
        r.countdown = 0.0;
        for cp in RACES[0].checkpoints { r.update(0.1, 0.0, v3(*cp), &mut ev); }
        assert_eq!(r.lap, 2);
        assert!(ev.iter().any(|e| matches!(e, Event::Toast(t) if t == "Lap 2/2!")));
        // rivals still at lap 1 start: player ahead
        assert_eq!(r.place(s.pos), 1);
        r.rivals[0].lap = 2; r.rivals[0].cp = 3;
        assert_eq!(r.place(s.pos), 2);
        r.rivals[1].lap = 3;
        assert_eq!(r.place(s.pos), 3);
    }

    #[test]
    fn shark_dies_in_three_hits_and_respawns() {
        let mut m = Marine::new();
        let p = m.sharks[0].pos;
        let ray = |o: Vec3| m.pick_target(p + vec3(10.0, 0.0, 0.0), 70.0, o, Vec3::Y, 3.0);
        assert_eq!(ray(p + vec3(1.0, -20.0, 0.0)).map(|x| x.0), Some(0));
        assert!(ray(p + vec3(30.0, -20.0, 0.0)).is_none()); // ray misses by 30
        assert!(!m.hit_shark(0) && !m.hit_shark(0) && m.hit_shark(0));
        assert!(m.pick_target(p, 5.0, p - Vec3::Y, Vec3::Y, 5.0).is_none());
        assert!(!m.hit_shark(0)); // already dead
        let mut ev = Vec::new();
        for _ in 0..(31 * 60) { m.update(1.0 / 60.0, 0.0, vec3(0.0, 50.0, 0.0), false, &mut ev); }
        // respawns at home, then drifts toward its 34-unit orbit within the spare second
        assert!(m.pick_target(p, 70.0, p - Vec3::Y, Vec3::Y, 70.0).is_some());
    }

    #[test]
    fn difficulty_scales_rival_speed_and_cycles() {
        let mut r = Racing::new();
        let mut speeds = vec![];
        for d in [Difficulty::Easy, Difficulty::Medium, Difficulty::Undefeatable] { r.difficulty = d; r.start(0); speeds.push(r.rivals[0].spd); }
        assert!(speeds[0] < speeds[1] && speeds[1] < speeds[2], "{:?}", speeds);
        assert_eq!(Difficulty::Easy.next().next().next(), Difficulty::Easy);
    }

    #[test]
    fn every_creature_can_be_picked_and_caught_once() {
        let mut m = Marine::new();
        let mut ev = Vec::new();
        m.update(0.01, 0.0, vec3(0.0, 50.0, 0.0), false, &mut ev); // fills positions
        let mut kinds = std::collections::HashSet::new();
        for (k, p) in [(1, m.fish[0].pos), (2, m.dolphins[0].pos), (3, m.turtles[0].pos), (4, m.mantas[0].pos), (5, m.jellies[0].pos)] {
            let (id, _) = m.pick_target(p, 1.0, p - Vec3::Y * 5.0, Vec3::Y, 1.0).expect("pickable");
            assert_eq!(id / PREY_ID, k);
            assert!(m.hit_prey(id).is_some() && m.hit_prey(id).is_none());
            assert!(m.target_pos(id).is_none());
            kinds.insert(k);
        }
        assert_eq!(kinds.len(), 5);
    }

    #[test]
    fn shark_chase_and_bite() {
        let mut m = Marine::new();
        let mut ev = vec![];
        let p = m.sharks[0].pos + vec3(20.0, 0.0, 0.0);
        let mut bit = false;
        for _ in 0..200 {
            m.update(0.05, 0.0, p, true, &mut ev);
            if ev.iter().any(|e| matches!(e, Event::SharkBite)) { bit = true; break; }
        }
        assert!(bit);
    }

    fn rival_at(pos: Vec3, yaw: f32, lane: f32) -> Rival {
        Rival { pos, yaw, cp: 0, lap: 1, spd: 37.0, active: true, color: 0xff0000, roll: 0.0, lane }
    }
    fn inside_island(p: Vec3) -> Option<&'static str> {
        ISLANDS.iter().find(|i| dist2d(p.x, p.z, i.x, i.z) < i.r * 0.92).map(|i| i.name)
    }

    #[test]
    fn rival_avoids_islands_aimed_straight_at_them() {
        for isl in ISLANDS.iter() {
            // start 90 units out, aimed at the island centre; target is the mirrored point beyond it
            let dir = vec2(1.0, 0.4).normalize();
            let start = vec2(isl.x, isl.z) - dir * (isl.r + 90.0);
            let goal = vec2(isl.x, isl.z) + dir * (isl.r + 90.0);
            let free = |p: Vec2| ISLANDS.iter().all(|o| dist2d(p.x, p.y, o.x, o.z) > o.r + 20.0);
            if !free(start) || !free(goal) { continue; }
            let mut r = rival_at(vec3(start.x, 0.0, start.y), (-dir.x).atan2(-dir.y), 0.0);
            let t = vec3(goal.x, 0.0, goal.y);
            let mut reached = false;
            for k in 0..3600 {
                let d = step_rival(&mut r, t, 1.0 / 60.0, k as f32 / 60.0, 0, 1.0);
                assert!(inside_island(r.pos).is_none(), "rival entered {:?} at step {k}", inside_island(r.pos));
                if d < 14.0 { reached = true; break; }
            }
            assert!(reached, "rival never got past {}", isl.name);
        }
    }

    #[test]
    fn rivals_finish_island_circuit_without_hitting_islands() {
        let mut r = Racing::new();
        let mut ev = vec![];
        let s = r.start(0);
        r.state = RaceState::Racing;
        r.countdown = 0.0;
        let mut done = false;
        for k in 0..(200 * 60) {
            r.update(1.0 / 60.0, k as f32 / 60.0, s.pos, &mut ev);
            for rv in &r.rivals { assert!(inside_island(rv.pos).is_none(), "rival in {:?} at step {k}", inside_island(rv.pos)); }
            if r.rivals.iter().all(|v| v.lap == 2 && v.spd < 6.0) { done = true; break; }
        }
        assert!(done, "rivals did not finish: {:?}", r.rivals.iter().map(|v| (v.lap, v.cp)).collect::<Vec<_>>());
    }

    #[test]
    fn marine_vertex_budget() {
        let m = Marine::new();
        let (mut o, mut a) = (MeshBuilder::new(), MeshBuilder::new());
        m.draw(&mut o, 1.0, Vec3::ZERO, 1.0e6);
        m.draw_alpha(&mut a, 1.0, Vec3::ZERO, 1.0e6);
        let (vo, va) = (o.vertex_count(), a.vertex_count());
        println!("marine verts opaque {vo} alpha {va}");
        assert!(vo + va < 17000, "{vo}+{va}");
    }
}
