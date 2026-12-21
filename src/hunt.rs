//! Treasure hunt: five map fragments unlock a boss fight with the Leviathan in the deep south.

use crate::gfx::MeshBuilder;
use macroquad::prelude::*;

/// World fragments (bits 0..3). Bit 4 is the race prize.
pub const FRAGMENTS: [Vec3; 4] = [
    Vec3::new(205.0, -22.0, 188.0),
    Vec3::new(-175.0, -13.0, 165.0),
    Vec3::new(-240.0, -37.0, -240.0),
    Vec3::new(60.0, -34.0, -480.0),
];
const NAMES: [&str; 5] = ["Sunken Shipwreck", "Coral Reef", "Abyssal Trench", "Northern Deep", "win a race"];
pub const RACE_BIT: u8 = 4;
const ALL: u8 = 0b11111;
pub const SITE: Vec3 = Vec3::new(0.0, -55.0, 520.0);
pub const BOSS_HP: i32 = 24;
pub const BOSS_DAMAGE: f32 = 25.0;
pub const BOSS_REWARD: i32 = 2000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase { Idle, Circle, Windup, Charge, Tired }

#[derive(PartialEq, Debug)]
pub enum HuntEvent { Fragment(u8), Engaged, Windup, Charge, Bitten, Tired }

#[derive(PartialEq, Debug)]
pub enum Hit { Blocked, Damaged, Killed }

pub struct Hunt {
    pub found: u8,
    pub slain: bool,
    pub phase: Phase,
    pub pos: Vec3,
    pub hp: i32,
    dir: Vec3,
    t: f32,
    bitten: bool,
}

impl Hunt {
    pub fn new(found: u8, slain: bool) -> Self {
        Hunt { found: found & ALL, slain, phase: Phase::Idle, pos: SITE, hp: BOSS_HP, dir: Vec3::X, t: 0.0, bitten: false }
    }

    pub fn unlocked(&self) -> bool { self.found == ALL }
    pub fn count(&self) -> u32 { self.found.count_ones() }
    /// The boss is in the world (fragments complete and not yet slain).
    pub fn boss_alive(&self) -> bool { self.unlocked() && !self.slain }
    pub fn fighting(&self) -> bool { self.boss_alive() && self.phase != Phase::Idle }

    /// True if this fragment is new.
    pub fn grant(&mut self, bit: u8) -> bool {
        let new = self.found & (1 << bit) == 0;
        self.found |= 1 << bit;
        new
    }

    /// Where the player should go next (None for the race prize or once finished).
    pub fn waypoint(&self) -> Option<Vec3> {
        if self.slain { return None; }
        if self.unlocked() { return Some(self.pos); }
        (0..4).find(|i| self.found & (1 << i) == 0).map(|i| FRAGMENTS[i])
    }

    /// HUD line: (label, progress 0..1, done).
    pub fn objective(&self) -> (String, f32, bool) {
        if self.slain { return ("Leviathan slain!".into(), 1.0, true); }
        if self.unlocked() { return ("Kill the Leviathan (south)".into(), 1.0 - self.hp as f32 / BOSS_HP as f32, false); }
        let next = (0..5).find(|i| self.found & (1 << i) == 0).unwrap_or(0);
        (format!("Map {}/5: {}", self.count(), NAMES[next]), self.count() as f32 / 5.0, false)
    }

    fn set(&mut self, phase: Phase, t: f32) { self.phase = phase; self.t = t; }

    pub fn update(&mut self, dt: f32, player: Vec3) -> Vec<HuntEvent> {
        let mut out = Vec::new();
        for (i, f) in FRAGMENTS.iter().enumerate() {
            if player.distance(*f) < 7.0 && self.grant(i as u8) { out.push(HuntEvent::Fragment(i as u8)); }
        }
        if !self.boss_alive() { return out; }
        // surfacing or fleeing ends the fight and heals the boss
        if self.phase != Phase::Idle && (player.y > -10.0 || player.distance(SITE) > 170.0) {
            self.set(Phase::Idle, 0.0);
            self.hp = BOSS_HP;
        }
        self.t -= dt;
        match self.phase {
            Phase::Idle | Phase::Circle => {
                let a = (self.pos.z - SITE.z).atan2(self.pos.x - SITE.x) + dt * 0.5;
                let want = SITE + vec3(a.cos() * 26.0, 0.0, a.sin() * 26.0);
                let step = (want - self.pos).clamp_length_max(24.0 * dt);
                self.dir = step.try_normalize().unwrap_or(self.dir);
                self.pos += step;
                if self.phase == Phase::Idle {
                    if player.y < -20.0 && player.distance(self.pos) < 70.0 { self.set(Phase::Circle, 2.5); out.push(HuntEvent::Engaged); }
                } else if self.t <= 0.0 { self.set(Phase::Windup, 1.2); out.push(HuntEvent::Windup); }
            }
            Phase::Windup => {
                self.dir = (player - self.pos).try_normalize().unwrap_or(self.dir);
                if self.t <= 0.0 {
                    // direction locks here, so moving after this dodges it
                    self.bitten = false;
                    self.set(Phase::Charge, (player.distance(self.pos) / 45.0 + 0.35).min(2.2));
                    out.push(HuntEvent::Charge);
                }
            }
            Phase::Charge => {
                self.pos += self.dir * 45.0 * dt;
                if !self.bitten && player.distance(self.pos) < 9.0 { self.bitten = true; out.push(HuntEvent::Bitten); }
                if self.t <= 0.0 { self.set(Phase::Tired, 3.2); out.push(HuntEvent::Tired); }
            }
            Phase::Tired => if self.t <= 0.0 { self.set(Phase::Circle, 2.0); },
        }
        out
    }

    /// A harpoon arrived. It only hurts while the boss is tired.
    pub fn hit(&mut self) -> Hit {
        if !self.fighting() || self.phase != Phase::Tired { return Hit::Blocked; }
        self.hp -= 1;
        if self.hp > 0 { return Hit::Damaged; }
        self.slain = true;
        self.phase = Phase::Idle;
        Hit::Killed
    }

    pub fn draw(&self, opaque: &mut MeshBuilder, glow: &mut MeshBuilder, time: f32, right: Vec3, up: Vec3, cam: Vec3, view: f32) {
        for (i, f) in FRAGMENTS.iter().enumerate() {
            if self.found & (1 << i) != 0 || f.distance(cam) > view { continue; }
            let m = Mat4::from_translation(*f + vec3(0.0, (time * 2.0).sin() * 0.6, 0.0)) * Mat4::from_rotation_y(time * 1.5);
            opaque.octahedron(&(m * Mat4::from_scale(vec3(1.0, 1.4, 0.25))), 1.6, Color::new(1.0, 0.85, 0.4, 1.0));
            glow.billboard(*f, 5.0 + (time * 3.0).sin(), right, up, Color::new(1.0, 0.8, 0.3, 0.35));
        }
        if !self.boss_alive() || self.pos.distance(cam) > view { return; }
        let body = match self.phase { Phase::Windup => Color::new(0.85, 0.22, 0.28, 1.0), _ => Color::new(0.34, 0.42, 0.62, 1.0) };
        let belly = Color::new(0.6, 0.65, 0.72, 1.0);
        let m = Mat4::from_translation(self.pos) * Mat4::from_quat(Quat::from_rotation_arc(Vec3::NEG_Z, self.dir));
        let at = |p: Vec3, s: Vec3| m * Mat4::from_translation(p) * Mat4::from_scale(s);
        opaque.sphere(&at(Vec3::ZERO, vec3(3.6, 3.4, 8.0)), 1.0, 10, 7, body);
        opaque.sphere(&at(vec3(0.0, -1.4, -0.8), vec3(3.0, 2.2, 6.8)), 1.0, 8, 5, belly);
        let p = |x: f32, y: f32, z: f32| m.transform_point3(vec3(x, y, z));
        let swish = (time * if self.phase == Phase::Charge { 12.0 } else { 4.0 }).sin() * 2.2;
        opaque.quad(p(0.0, 0.0, 6.5), p(swish, 5.0, 12.5), p(swish * 0.7, 0.0, 10.0), p(swish, -3.5, 12.0), body);
        opaque.quad(p(0.0, 3.0, -1.5), p(0.0, 7.5, 2.5), p(0.0, 5.0, 2.8), p(0.0, 3.0, 3.0), body);
        for s in [-1.0f32, 1.0] {
            opaque.quad(p(s * 3.0, -1.0, -3.0), p(s * 9.0, -3.5, 1.5), p(s * 7.0, -3.0, 2.0), p(s * 3.0, -1.0, 1.0), body);
            let eye = p(s * 3.1, 0.9, -5.0);
            opaque.sphere(&Mat4::from_translation(eye), 0.55, 6, 4, Color::new(1.0, 0.2, 0.15, 1.0));
            glow.billboard(eye, if self.phase == Phase::Windup { 4.0 } else { 1.6 }, right, up, Color::new(1.0, 0.2, 0.15, 0.7));
        }
        if self.phase == Phase::Tired {
            glow.billboard(self.pos, 13.0 + (time * 10.0).sin() * 1.5, right, up, Color::new(1.0, 0.85, 0.2, 0.45));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until(h: &mut Hunt, player: Vec3, want: Phase) -> Vec<HuntEvent> {
        let mut ev = Vec::new();
        for _ in 0..600 {
            if h.phase == want { return ev; }
            ev.extend(h.update(1.0 / 60.0, player));
        }
        panic!("never reached {want:?}");
    }

    #[test]
    fn fragments_unlock_the_boss_once() {
        let mut h = Hunt::new(0, false);
        for (i, f) in FRAGMENTS.iter().enumerate() {
            assert_eq!(h.update(0.016, *f), vec![HuntEvent::Fragment(i as u8)]);
            assert!(h.update(0.016, *f).is_empty());
        }
        assert!(!h.unlocked());
        assert!(h.grant(RACE_BIT) && !h.grant(RACE_BIT));
        assert!(h.boss_alive());
    }

    #[test]
    fn standing_still_gets_bitten_and_moving_dodges() {
        let player = SITE + vec3(0.0, 0.0, 10.0);
        let mut h = Hunt::new(ALL, false);
        run_until(&mut h, player, Phase::Windup);
        run_until(&mut h, player, Phase::Charge);
        assert!(run_until(&mut h, player, Phase::Tired).contains(&HuntEvent::Bitten));

        let mut h = Hunt::new(ALL, false);
        run_until(&mut h, player, Phase::Windup);
        run_until(&mut h, player, Phase::Charge);
        let dodged = player + vec3(0.0, 22.0, 0.0);
        assert!(!run_until(&mut h, dodged, Phase::Tired).contains(&HuntEvent::Bitten));
    }

    #[test]
    fn only_a_tired_boss_takes_damage_and_surfacing_heals_it() {
        let player = SITE + vec3(0.0, 0.0, 10.0);
        let mut h = Hunt::new(ALL, false);
        run_until(&mut h, player, Phase::Windup);
        assert_eq!(h.hit(), Hit::Blocked);
        run_until(&mut h, player, Phase::Tired);
        assert_eq!(h.hit(), Hit::Damaged);
        h.update(0.016, vec3(player.x, 0.0, player.z));
        assert_eq!((h.phase, h.hp), (Phase::Idle, BOSS_HP));

        run_until(&mut h, player, Phase::Tired);
        for _ in 1..BOSS_HP { assert_eq!(h.hit(), Hit::Damaged); }
        assert_eq!(h.hit(), Hit::Killed);
        assert!(h.slain && !h.boss_alive());
    }
}
