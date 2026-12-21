#![allow(dead_code, unused_variables)]
mod audio;
mod common;
mod gfx;
mod hud;
mod missions;
mod hunt;
mod save;
mod systems;
mod vehicle;
mod world;

use audio::{Audio, Sfx};
use common::*;
use gfx::*;
use hud::*;
use missions::{Metric, Missions};
use hunt::{Hunt, HuntEvent, Hit};
use macroquad::prelude::*;
use save::Save;
use systems::*;
use vehicle::VehiclePose;

#[derive(Clone, Copy, PartialEq)]
enum Mode { Surface, Diving, Submerged, Surfacing }

fn conf() -> Conf {
    Conf { window_title: "AQUASHIFT".into(), window_width: 1280, window_height: 720, sample_count: 4, high_dpi: true, ..Default::default() }
}

fn rgb(c: u32) -> Vec3 { let c = hex(c); vec3(c.r, c.g, c.b) }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// Sonar sweep radius.
const SONAR_RANGE: f32 = 240.0;
/// Harpoon target id of the Leviathan.
const BOSS_ID: usize = usize::MAX;
const START: Vec3 = Vec3::new(0.0, 0.0, 55.0);

struct Game {
    gfx: Gfx, audio: Audio, ui: Ui, world: world::World,
    collect: Collectibles, marine: Marine, racing: Racing, particles: Particles,
    save: Save, missions: Missions, retire_t: f32, hunt: Hunt,
    bolts: Vec<(Vec3, usize)>, fire_cd: f32, view_proj: Mat4,
    // vehicle state
    pos: Vec3, yaw: f32, pitch: f32, roll: f32, speed: f32,
    hull: f32, boost: f32, oxygen: f32, mode: Mode, transform_t: f32,
    shield: f32, magnet: f32, turbo: f32, wake_acc: f32,
    night: bool, tod: f32, // N toggles night; tod eases 0 (day) .. 1 (night)
    pads: Vec<Vec2>, air: f32, // jump pads; seconds airborne since a pad launch (0 = not a pad jump)
    water_y: f32, water_vs: f32, drift: f32, heave: f32, // wave under the hull, sideways skid, sub vertical momentum
    vy: f32, sonar_found: usize, pings: Vec<(Vec3, Color, f32)>, // hop velocity; sonar contacts (pos, colour, seconds left)
    orbit: Vec2, drag: Option<(Vec2, bool)>, // camera orbit offset (yaw, pitch); drag = (last mouse, moved)
    // presentation
    time: f32, cam_pos: Vec3, shake: f32, fov: f32, sonar: f32, damage_flash: f32, splash_flash: f32,
    toasts: Vec<(String, f32)>, combo_n: u32, combo_t: f32, shark_warn: bool,
    last_race: Option<usize>, race_done: Option<RaceDone>,
    opaque: MeshBuilder, alpha: MeshBuilder, additive: MeshBuilder, vig: Texture2D,
}

impl Game {
    fn toast(&mut self, s: impl Into<String>) { self.toasts.push((s.into(), 0.0)); if self.toasts.len() > 5 { self.toasts.remove(0); } }

    fn is_sub(&self) -> bool { self.mode == Mode::Submerged }
    fn under_factor(&self) -> f32 { (-self.cam_pos.y / 3.0).clamp(0.0, 1.0) }
    fn daylight(&self) -> f32 { smooth(-0.12, 0.3, self.sun_phase().cos()) }
    fn sun_phase(&self) -> f32 { lerp(0.5, std::f32::consts::PI, self.tod) } // noon -> midnight; N toggles

    fn restart(&mut self) {
        self.racing.quit();
        self.pos = START; self.yaw = 0.0; self.pitch = 0.0; self.roll = 0.0; self.speed = 0.0;
        self.hull = 100.0; self.boost = 100.0; self.oxygen = 100.0; self.mode = Mode::Surface; self.transform_t = 0.0;
        self.shield = 0.0; self.magnet = 0.0; self.turbo = 0.0; self.vy = 0.0; self.air = 0.0; self.drift = 0.0; self.heave = 0.0; self.pings.clear(); self.collect.reset();
        self.hunt = Hunt::new(self.save.hunt, self.save.slain);
        self.toast("Expedition Restarted!");
    }

    fn toggle_dive(&mut self) {
        if self.mode == Mode::Surface {
            if ISLANDS.iter().any(|i| dist2d(self.pos.x, self.pos.z, i.x, i.z) < i.r + 10.0) { self.toast("Move into deeper water to dive!"); return; }
            self.mode = Mode::Diving;
            self.missions.add(Metric::Dives, 1.0);
            self.audio.play(Sfx::Dive);
            self.particles.burst(self.pos + vec3(0.0, 0.5, 0.0), 26, vec3(0.6, 0.95, 1.0), 8.0, 4.0);
            self.toast("Engaging Dive Mode...");
        } else if self.mode == Mode::Submerged {
            self.mode = Mode::Surfacing;
            self.audio.play(Sfx::Surface);
            self.toast("Ascending to Surface...");
        }
    }

    fn damage(&mut self, amount: f32) {
        if self.shield > 0.0 { self.toast("Shield Absorbed Impact!"); return; }
        self.hull = (self.hull - amount).max(0.0);
        self.audio.play(Sfx::Collision);
        self.damage_flash = 1.0;
        if self.save.shake { self.shake = self.shake.max(0.65); }
        if self.hull <= 0.0 {
            self.toast("Hull Critical - Emergency Tow to Tropical Bay!");
            self.hull = 100.0; self.oxygen = 100.0; self.pos = vec3(0.0, 0.5, 55.0);
            self.speed = 0.0; self.mode = Mode::Surface; self.transform_t = 0.0;
        }
    }

    fn start_race(&mut self, idx: usize) {
        self.last_race = Some(idx);
        let s = self.racing.start(idx);
        self.pos = s.pos; self.yaw = s.yaw; self.speed = 0.0; self.pitch = 0.0; self.roll = 0.0;
        if s.underwater { self.mode = Mode::Submerged; self.transform_t = 1.0; self.oxygen = 100.0; }
        else { self.mode = Mode::Surface; self.transform_t = 0.0; }
        self.pos.y = if s.underwater { s.pos.y } else { 0.0 };
    }

    fn collect(&mut self, kind: ItemKind, p: Vec3) {
        let (c, burst) = match kind {
            ItemKind::Coin => {
                self.combo_n = if self.combo_t > 0.0 { self.combo_n + 1 } else { 0 };
                self.combo_t = 4.0;
                let mult = 1 + (self.combo_n / 3).min(4);
                self.save.gold += 15 * mult as i32;
                if mult > 1 { self.toast(format!("Coin combo x{}!", mult)); }
                self.audio.play(Sfx::Coin); (vec3(1.0, 0.85, 0.25), 12)
            }
            ItemKind::Crystal => {
                self.save.gold += 30; self.save.crystals += 1;
                self.boost = (self.boost + 35.0).min(100.0); self.oxygen = (self.oxygen + 18.0).min(100.0);
                self.audio.play(Sfx::Crystal); self.toast("Energy Crystal (+30 Gold, +Boost)"); (vec3(0.1, 0.95, 1.0), 16)
            }
            ItemKind::Pearl => { self.save.gold += 75; self.save.pearls += 1; self.audio.play(Sfx::Pearl); self.toast("Rare Glowing Pearl! (+75 Gold)"); (vec3(0.96, 0.65, 0.98), 18) }
            ItemKind::Chest => { self.save.gold += 150; self.audio.play(Sfx::Chest); self.toast("Sunken Treasure Chest! (+150 Gold)"); (vec3(1.0, 0.82, 0.2), 26) }
            _ => {
                self.audio.play(Sfx::PowerUp);
                match kind {
                    ItemKind::Turbo => { self.turbo = 8.0; self.boost = 100.0; self.toast("Turbo Boost Activated (8s)!"); }
                    ItemKind::Shield => { self.shield = 12.0; self.toast("Energy Shield Active (12s)!"); }
                    ItemKind::Magnet => { self.magnet = 15.0; self.toast("Magnetic Collector Active (15s)!"); }
                    ItemKind::Repair => { self.hull = (self.hull + 45.0).min(100.0); self.toast("Hull Repaired (+45%)!"); }
                    _ => { self.oxygen = 100.0; self.toast("Oxygen Tank Refilled (100%)!"); }
                }
                (vec3(0.3, 1.0, 0.85), 20)
            }
        };
        self.particles.burst(p, burst, c, 5.0, 3.0);
        match kind {
            ItemKind::Coin => self.missions.add(Metric::Coins, 1.0),
            ItemKind::Crystal => self.missions.add(Metric::Crystals, 1.0),
            ItemKind::Pearl => self.missions.add(Metric::Pearls, 1.0),
            ItemKind::Chest => self.missions.add(Metric::Chests, 1.0),
            _ => {}
        }
        self.save.write();
    }

    fn handle_events(&mut self, evs: Vec<Event>) {
        for e in evs {
            match e {
                Event::Toast(s) => self.toast(s),
                Event::Sfx(s) => self.audio.play(s),
                Event::Collect { kind, pos } => self.collect(kind, pos),
                Event::SharkBite => { self.damage(18.0); self.toast("Shark Attack! Use Deep Boost to escape!"); }
                Event::RaceFinished { def, time, best, new_best, place } => {
                    let d = &RACES[def];
                    let bonus = if place == 1 { 100 } else if place == 2 { 50 } else { 20 };
                    if place == 1 || !d.ai { self.missions.add(Metric::RaceWins, 1.0); }
                    let reward = ((d.reward + bonus + if new_best { 60 } else { 0 }) as f32 * if d.ai { self.racing.difficulty.reward() } else { 1.0 }) as i32;
                    self.save.gold += reward;
                    self.save.bests = self.racing.best;
                    if (place == 1 || !d.ai) && self.hunt.grant(hunt::RACE_BIT) { self.fragment_found(); }
                    self.save.write();
                    self.audio.play(Sfx::Chest);
                    self.race_done = Some(RaceDone { name: d.name.to_uppercase(), time, best, new_best, place, has_ai: d.ai, reward });
                    self.ui.screen = Screen::RaceDone;
                }
            }
        }
    }

    fn fragment_found(&mut self) {
        self.save.hunt = self.hunt.found;
        self.save.write();
        self.audio.play(Sfx::Pearl);
        if self.hunt.unlocked() { self.toast("The map is complete! Something huge stirs in the deep south..."); }
        else { self.toast(format!("Map fragment found! ({}/5)", self.hunt.count())); }
    }

    fn handle_hunt(&mut self, dt: f32) {
        for e in self.hunt.update(dt, self.pos) {
            match e {
                HuntEvent::Fragment(_) => self.fragment_found(),
                HuntEvent::Engaged => { self.oxygen = 100.0; self.audio.play(Sfx::Shark); self.toast("THE LEVIATHAN! Dodge its charge, shoot when it glows"); }
                HuntEvent::Windup => self.audio.play(Sfx::CountBeep),
                HuntEvent::Charge => self.audio.play(Sfx::Shark),
                HuntEvent::Bitten => self.damage(hunt::BOSS_DAMAGE),
                HuntEvent::Tired => { self.oxygen = (self.oxygen + 15.0).min(100.0); self.toast("It's tired - FIRE!"); }
            }
        }
    }

    /// One simulation step (only while playing).
    fn update(&mut self, dt: f32) {
        self.time += dt;
        let st = stats(&self.save.upgrades);
        let locked = self.racing.state == RaceState::Countdown;
        let k = |c| !locked && is_key_down(c);
        let gas = (k(KeyCode::W) as i32 - k(KeyCode::S) as i32) as f32;
        let steer = (k(KeyCode::A) as i32 + k(KeyCode::Left) as i32).min(1) as f32 - (k(KeyCode::D) as i32 + k(KeyCode::Right) as i32).min(1) as f32;
        let boost_held = (k(KeyCode::LeftShift) || k(KeyCode::RightShift)) && self.boost > 2.0;
        let climb = ((k(KeyCode::Q) || k(KeyCode::Up)) as i32 - (k(KeyCode::E) || k(KeyCode::Down)) as i32) as f32;

        self.shield = (self.shield - dt).max(0.0);
        self.magnet = (self.magnet - dt).max(0.0);
        self.turbo = (self.turbo - dt).max(0.0);
        self.combo_t = (self.combo_t - dt).max(0.0);
        let boosting = boost_held || self.turbo > 0.0;
        if boost_held && self.turbo <= 0.0 {
            self.boost = (self.boost - 28.0 * dt).max(0.0);
            if self.save.shake { self.shake = self.shake.max(0.14); }
        } else { self.boost = (self.boost + 11.0 * dt).min(100.0); }

        match self.mode {
            Mode::Diving => {
                self.transform_t = (self.transform_t + dt * 0.85).min(1.0);
                self.pos.y = lerp(self.pos.y, -7.5, dt * 1.8);
                self.pitch = lerp(self.pitch, -0.3, dt * 3.0);
                if rand::gen_range(0.0, 1.0) < 40.0 * dt {
                    self.particles.spawn(self.pos + vec3(rr(-1.4, 1.4), 0.0, rr(-1.4, 1.4)), vec3(0.0, 3.5, 0.0), vec3(0.55, 0.95, 1.0), 0.9);
                }
                if self.transform_t >= 1.0 && self.pos.y < -5.5 {
                    self.mode = Mode::Submerged; self.splash_flash = 1.0;
                    self.toast("Dive Mode Active - Q/E or Up/Down for Depth");
                }
            }
            Mode::Surfacing => {
                self.transform_t = (self.transform_t - dt * 0.95).max(0.0);
                self.pos.y += 14.0 * dt;
                self.pitch = lerp(self.pitch, 0.35, dt * 3.0);
                if self.pos.y >= 0.4 {
                    self.pos.y = 0.6; self.mode = Mode::Surface; self.transform_t = 0.0; self.splash_flash = 1.0;
                    self.vy = 9.0 + (self.speed.abs() * 0.1).min(3.0); // breach: hop out of the water
                    self.audio.play(Sfx::Splash);
                    self.particles.burst(vec3(self.pos.x, 0.6, self.pos.z), 34, vec3(0.9, 0.98, 1.0), 10.0, 6.0);
                    self.toast("Surface Mode Restored!");
                }
            }
            _ => {}
        }

        let (sy, cy) = self.yaw.sin_cos();
        if matches!(self.mode, Mode::Surface | Mode::Diving) {
            let on_surf = self.mode == Mode::Surface;
            let top = st.max_boat * if boosting { 1.48 } else { 1.0 };
            if gas > 0.0 { self.speed += st.accel * if boosting { 1.7 } else { 1.0 } * dt; }
            else if gas < 0.0 { self.speed -= st.accel * 0.75 * dt; }
            else { self.speed *= 0.28f32.powf(dt); }
            self.speed = self.speed.clamp(-12.0, top);
            let eff = (self.speed.abs() / 14.0).clamp(0.22, 1.0) * if self.speed >= -0.5 { 1.0 } else { -1.0 };
            self.yaw += steer * st.turn * eff * dt;
            let (sy, cy) = self.yaw.sin_cos();
            let (fx, fz) = (-sy, -cy);
            self.pos.x += fx * self.speed * dt; self.pos.z += fz * self.speed * dt;
            // momentum: the hull skids outward in turns and settles again
            let skid = if self.vy == 0.0 { steer * self.speed * 0.22 } else { self.drift };
            self.drift = lerp(self.drift, skid, (dt * 2.2).min(1.0));
            self.pos.x += cy * self.drift * dt; self.pos.z -= sy * self.drift * dt;
            let wh = wave_height(self.pos.x, self.pos.z, self.time);
            let wf = wave_height(self.pos.x + fx * 3.2, self.pos.z + fz * 3.2, self.time);
            let wp = (wf - wh).atan2(3.2) * 0.65;
            if on_surf {
                let water = wh + 0.18;
                let vs = ((water - self.water_y) / dt.max(1e-4)).clamp(-12.0, 12.0);
                if self.vy == 0.0 {
                    if let Some(v) = wave_launch(self.speed, self.water_vs, vs) { self.vy = v; }
                }
                (self.water_y, self.water_vs) = (water, vs);
                let at = vec2(self.pos.x, self.pos.z);
                if self.air == 0.0 && self.speed > 18.0 && self.pads.iter().any(|p| p.distance(at) < 7.0) {
                    self.vy = 17.0; self.air = dt;
                    self.audio.play(Sfx::PowerUp);
                } else if self.air > 0.0 { self.air += dt; }
                if self.vy != 0.0 || self.pos.y > wh + 0.6 {
                    self.vy -= 24.0 * dt;
                    self.pos.y += self.vy * dt;
                    if self.pos.y <= wh + 0.18 && self.vy < 0.0 {
                        if self.vy < -4.0 { self.speed *= 0.93; if self.save.shake { self.shake = self.shake.max(-self.vy * 0.03); }
                            self.audio.play(Sfx::Splash); self.splash_flash = 0.6; self.particles.burst(vec3(self.pos.x, wh + 0.4, self.pos.z), 26, vec3(0.9, 0.98, 1.0), 8.0, 5.0); }
                        self.pos.y = wh + 0.18; self.vy = 0.0;
                        if self.air > 0.5 {
                            let gold = air_reward(self.air);
                            self.save.gold += gold; self.save.write(); self.audio.play(Sfx::Coin);
                            self.toast(format!("Air time {:.1}s! +{} Gold", self.air, gold));
                        }
                        self.air = 0.0;
                    }
                } else { self.pos.y = lerp(self.pos.y, wh + 0.18, (dt * 10.0).clamp(0.0, 1.0)); }
                self.pitch = lerp(self.pitch, wp + (self.speed / top).clamp(0.0, 1.0) * 0.12 + if boosting { 0.08 } else { 0.0 } + self.vy * 0.025, dt * 6.0);
            }
            // lean with the turn and with the wave's side slope
            let side = |k: f32| wave_height(self.pos.x + cy * k, self.pos.z - sy * k, self.time);
            let slope = if on_surf && self.vy == 0.0 { (side(2.0) - side(-2.0)).atan2(4.0) * 0.7 } else { 0.0 };
            self.roll = lerp(self.roll, -steer * (self.speed.abs() / 28.0).clamp(0.0, 1.0) * 0.34 + slope, dt * 7.0);
            if on_surf { self.oxygen = (self.oxygen + 35.0 * dt).min(100.0); }
            if on_surf && self.speed.abs() > 5.0 {
                self.wake_acc += dt * if self.save.quality == 0 { 45.0 } else { 80.0 } * (self.speed.abs() / 30.0).clamp(0.3, 1.2);
                let n = self.wake_acc as usize; self.wake_acc -= n as f32;
                let (rx, rz) = (cy, -sy);
                for i in 0..n.min(8) {
                    let i = i % 2;
                    let side = if i == 0 { -1.0 } else { 1.0 } * rr(0.7, 1.3);
                    let p = vec3(self.pos.x - fx * 3.4 + rx * side, wh + 0.15, self.pos.z - fz * 3.4 + rz * side);
                    self.particles.spawn(p, vec3(rx * side * 1.6 - fx * 1.0, rr(0.2, 0.9), rz * side * 1.6 - fz * 1.0), vec3(0.92, 0.98, 1.0), rr(0.45, 0.8));
                }
            }
        } else if matches!(self.mode, Mode::Submerged | Mode::Surfacing) {
            let submerged = self.mode == Mode::Submerged;
            let top = st.max_sub * if boosting { 1.55 } else { 1.0 };
            if gas > 0.0 { self.speed += st.accel * 0.85 * if boosting { 1.65 } else { 1.0 } * dt; }
            else if gas < 0.0 { self.speed -= st.accel * 0.65 * dt; }
            else { self.speed *= 0.18f32.powf(dt); }
            // eased cap so leaving boat speed doesn't snap
            self.speed = if self.speed > top { lerp(self.speed, top, (dt * 1.5).min(1.0)) } else { self.speed.max(-10.0) };
            self.yaw += steer * st.turn * 0.92 * dt;
            if submerged { self.pitch = lerp(self.pitch, climb * 0.55, dt * 5.0); }
            self.roll = lerp(self.roll, -steer * 0.24, dt * 5.0);
            let (sy, cy) = self.yaw.sin_cos();
            let (fx, fz, fy) = (-sy * self.pitch.cos(), -cy * self.pitch.cos(), self.pitch.sin());
            self.pos.x += fx * self.speed * dt; self.pos.z += fz * self.speed * dt;
            if submerged {
                self.heave = lerp(self.heave, climb * 11.0, (dt * 2.6).min(1.0)); // ballast momentum
                self.pos.y += (fy * self.speed.abs().max(8.0) + self.heave) * dt;
            }
            // improvement over the original: the seabed is solid
            let floor = seabed_height(self.pos.x, self.pos.z) + 2.5;
            if submerged { self.pos.y = self.pos.y.clamp(-85.0, -2.5).max(floor.min(-2.5)); self.oxygen = (self.oxygen - st.o2_drain * dt).max(0.0); }
            if submerged && self.oxygen <= 0.0 { self.mode = Mode::Surfacing; self.audio.play(Sfx::Surface); self.toast("Oxygen Depleted - Emergency Auto-Surface!"); }
            if rand::gen_range(0.0, 1.0) < (if self.speed.abs() > 2.0 { 40.0 } else { 12.0 }) * dt {
                self.particles.spawn(self.pos - vec3(fx, 0.0, fz) * 3.5 + vec3(rr(-0.6, 0.6), rr(-0.3, 0.3), rr(-0.6, 0.6)),
                    vec3(rr(-0.6, 0.6), rr(1.8, 3.6), rr(-0.6, 0.6)), vec3(0.55, 0.95, 1.0), rr(0.7, 1.3));
            }
        }

        // world boundary
        let d0 = self.pos.x.hypot(self.pos.z);
        if d0 > WORLD_RADIUS {
            let pull = d0 - WORLD_RADIUS;
            self.pos.x -= self.pos.x / d0 * pull; self.pos.z -= self.pos.z / d0 * pull; self.speed *= 0.6;
        }
        // collisions
        let mut dmg = 0.0f32;
        for c in &self.world.colliders {
            if c.under && self.pos.y > -5.0 { continue; }
            if !c.under && self.pos.y < -10.0 { continue; }
            let d = dist2d(self.pos.x, self.pos.z, c.x, c.z);
            let min_d = c.r + 2.8;
            if d < min_d && d > 0.001 {
                self.pos.x = c.x + (self.pos.x - c.x) / d * min_d;
                self.pos.z = c.z + (self.pos.z - c.z) / d * min_d;
                if self.speed.abs() > 9.0 { dmg = dmg.max((self.speed.abs() * 0.25).min(14.0)); }
                self.speed *= -0.32;
            }
        }
        // island shorelines: follow the visible waterline, not a circle
        if self.pos.y > -10.0 {
            if let Some((x, z)) = self.world.shore_clip(self.pos.x, self.pos.z, world::SHORE_MARGIN) {
                self.pos.x = x; self.pos.z = z;
                if self.speed.abs() > 9.0 { dmg = dmg.max((self.speed.abs() * 0.25).min(14.0)); }
                self.speed *= -0.32;
            }
        }
        if dmg > 0.0 { self.pending_damage(dmg); }

        // camera
        let speed_norm = (self.speed.abs() / 42.0).clamp(0.0, 1.3);
        let sub = self.is_sub();
        let cam_dist = lerp(13.5, 17.5, speed_norm) + if sub { 1.5 } else { 0.0 };
        let cam_h = if sub { 4.2 } else { lerp(5.4, 6.8, speed_norm) };
        if self.drag.is_none() { self.orbit *= (1.0 - dt * 3.0).max(0.0); } // ease back behind the boat
        let (sy, cy) = (self.yaw + self.orbit.x).sin_cos();
        let (cp, sp) = (self.orbit.y.cos(), self.orbit.y.sin());
        let turn_off = steer * 2.2;
        let mut want = vec3(self.pos.x + sy * cam_dist * cp + cy * turn_off,
            self.pos.y + cam_h - if sub { self.pitch * 4.5 } else { 0.0 } + sp * cam_dist, self.pos.z + cy * cam_dist * cp - sy * turn_off);
        if self.mode == Mode::Surface { want.y = want.y.max(wave_height(want.x, want.z, self.time) + 2.2); }
        self.cam_pos = self.cam_pos.lerp(want, (dt * 6.5).clamp(0.0, 1.0));
        if self.shake > 0.005 {
            self.cam_pos += vec3(rr(-self.shake, self.shake), rr(-self.shake, self.shake), 0.0);
            self.shake *= 0.05f32.powf(dt);
        }
        self.fov = lerp(self.fov, 62.0 + if boosting { 9.0 } else { 0.0 } + speed_norm * 4.0, (dt * 4.0).clamp(0.0, 1.0));

        // goals
        if self.is_sub() { self.missions.best(Metric::Depth, -self.pos.y); }
        self.missions.best(Metric::Speed, self.speed.abs() * 1.15);
        for (label, reward) in self.missions.update() {
            self.save.gold += reward;
            self.audio.play(Sfx::Chest);
            self.toast(format!("Goal complete: {} (+{} Gold)", label, reward));
            self.save.write();
            self.retire_t = 3.0;
        }
        if self.missions.any_done() { self.retire_t -= dt; if self.retire_t <= 0.0 { self.missions.retire(); self.save.mission_next = self.missions.next_index(); self.save.write(); } }

        // systems
        let mut ev = Vec::new();
        self.shark_warn = self.marine.update(dt, self.time, self.pos, self.pos.y < -3.0, &mut ev);
        self.collect.update(dt, self.time, self.pos, self.magnet > 0.0, &mut ev);
        self.racing.update(dt, self.time, self.pos, &mut ev);
        self.particles.update(dt);
        self.handle_hunt(dt);
        self.update_bolts(dt);
        if self.sonar > 0.0 {
            // the ring takes ~4 s to reach SONAR_RANGE; contacts show up on the map as it passes them
            let (r0, r1) = (self.sonar, self.sonar + dt * 55.0);
            self.sonar = r1;
            for (k, p) in self.collect.in_ring(self.pos, r0, r1) {
                let c = match k { ItemKind::Coin => hex(0xffd166), ItemKind::Crystal => hex(0x00f5ff), ItemKind::Pearl => hex(0xf7aef8), ItemKind::Chest => hex(0xff9f1c), _ => hex(0x2ee59d) };
                self.pings.push((p, c, 15.0)); self.sonar_found += 1;
            }
            for p in self.marine.shark_positions().into_iter().filter(|p| { let d = p.distance(self.pos); d > r0 && d <= r1 }) {
                self.pings.push((p, hex(0xff3b3b), 6.0)); self.sonar_found += 1; // sharks move, so their blip fades fast
            }
            for (i, p) in hunt::FRAGMENTS.iter().enumerate() {
                let d = p.distance(self.pos);
                if self.hunt.found & (1 << i) == 0 && d > r0 && d <= r1 { self.pings.push((*p, hex(0xffffff), 15.0)); self.sonar_found += 1; }
            }
            if r1 > SONAR_RANGE { self.sonar = 0.0; let n = self.sonar_found; self.toast(format!("Sonar complete: {} contacts", n)); }
        }
        for p in self.pings.iter_mut() { p.2 -= dt; }
        self.pings.retain(|p| p.2 > 0.0);
        self.handle_events(ev);
        self.tod = lerp(self.tod, if self.night { 1.0 } else { 0.0 }, (dt * 0.8).min(1.0));
        if boosting && self.speed > 5.0 { // fiery boost trail from the stern
            let (sy, cy) = self.yaw.sin_cos();
            for _ in 0..2 {
                let p = self.pos + vec3(sy * 3.6 + rr(-0.4, 0.4), 0.3 + rr(0.0, 0.5), cy * 3.6 + rr(-0.4, 0.4));
                self.particles.spawn(p, vec3(sy * 4.0, rr(0.2, 1.0), cy * 4.0), vec3(1.0, rr(0.45, 0.8), 0.2), rr(0.25, 0.5));
            }
        }
        self.audio.update_engine(self.speed / st.max_boat, self.under_factor(), boosting, false);
    }

    fn pending_damage(&mut self, d: f32) {
        self.particles.burst(self.pos + vec3(0.0, 0.5, 0.0), 14, vec3(1.0, 0.85, 0.5), 6.0, 3.0);
        self.damage(d);
    }

    fn handle_keys(&mut self) {
        if is_key_pressed(KeyCode::Space) { self.toggle_dive(); }
        if is_key_pressed(KeyCode::V) && self.racing.state == RaceState::Idle {
            self.racing.difficulty = self.racing.difficulty.next();
            self.save.difficulty = self.racing.difficulty.index(); self.save.write();
            self.toast(format!("Rival difficulty: {}", self.racing.difficulty.name()));
        }
        if is_key_pressed(KeyCode::R) {
            if let Some(i) = self.racing.find_nearby(self.pos) { self.start_race(i); }
        }
        if is_key_pressed(KeyCode::G) { self.fire(); }
        // left-drag orbits the camera; a click without movement fires the harpoon
        let m = Vec2::from(mouse_position());
        if is_mouse_button_pressed(MouseButton::Left) { self.drag = Some((m, false)); }
        if let Some((last, moved)) = self.drag {
            let d = m - last;
            let moved = moved || d.length() > 4.0;
            if moved { self.orbit.x -= d.x * 0.005; self.orbit.y = (self.orbit.y + d.y * 0.004).clamp(-0.3, 1.2); }
            self.drag = Some((if moved { m } else { last }, moved));
            if is_mouse_button_released(MouseButton::Left) { if !moved { self.fire(); } self.drag = None; }
        }
        if is_key_pressed(KeyCode::X) {
            if self.sonar > 0.0 { self.toast("Sonar still sweeping..."); } else {
                self.audio.play(Sfx::Sonar); self.sonar = 1.0; self.sonar_found = 0;
                self.toast("Sonar sweeping...");
            }
        }
        if is_key_pressed(KeyCode::Tab) && self.racing.state != RaceState::Idle { self.racing.quit(); self.toast("Returned to Free Exploration"); }
        if is_key_pressed(KeyCode::U) || is_key_pressed(KeyCode::B) { self.ui.prev = Screen::Playing; self.ui.screen = Screen::Upgrades; }
        if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::P) { self.ui.esc_guard = true; self.ui.screen = Screen::Paused; }
        if is_key_pressed(KeyCode::M) { self.toggle_sound(); }
        if is_key_pressed(KeyCode::N) { self.night = !self.night; self.toast(if self.night { "Night falls..." } else { "Sunrise" }); }
    }

    /// Shark or fish under the mouse cursor (aim ray vs targets within 120 units of the boat).
    fn aimed_target(&self) -> Option<(usize, Vec3)> {
        let (mx, my) = mouse_position();
        let (nx, ny) = (mx / screen_width() * 2.0 - 1.0, 1.0 - my / screen_height() * 2.0);
        let inv = self.view_proj.inverse();
        let (a, b) = (inv.project_point3(vec3(nx, ny, -1.0)), inv.project_point3(vec3(nx, ny, 1.0)));
        let dir = (b - a).normalize_or_zero();
        let boss = self.hunt.pos;
        if self.hunt.fighting() && self.pos.distance(boss) < 120.0 && (boss - a).cross(dir).length() < 12.0 { return Some((BOSS_ID, boss)); }
        self.marine.pick_target(self.pos, 120.0, a, dir, 9.0)
    }

    /// Harpoon: homes on the shark/fish under the cursor (sharks take 3 hits, fish 1).
    fn fire(&mut self) {
        if self.fire_cd > 0.0 { return; }
        let Some((i, _)) = self.aimed_target() else { self.toast("Aim the cursor at any sea creature within 120 m"); self.fire_cd = 0.5; return };
        self.fire_cd = 0.35;
        let (sy, cy) = self.yaw.sin_cos();
        let muzzle = self.pos + vec3(-sy * 3.0, 0.8, -cy * 3.0);
        self.bolts.push((muzzle, i));
        self.particles.burst(muzzle, 8, vec3(1.0, 0.9, 0.5), 3.0, 1.0);
        self.audio.play(Sfx::Collision);
    }

    fn update_bolts(&mut self, dt: f32) {
        self.fire_cd = (self.fire_cd - dt).max(0.0);
        let (mut kills, mut caught, mut boss_hits) = (0, Vec::new(), 0);
        let mut bolts = std::mem::take(&mut self.bolts);
        bolts.retain_mut(|(p, t)| {
            let target = if *t == BOSS_ID { self.hunt.fighting().then_some(self.hunt.pos) } else { self.marine.target_pos(*t) };
            let Some(tp) = target else { return false }; // target died or respawned elsewhere
            let d = tp - *p;
            if d.length() < if *t == BOSS_ID { 5.0 } else { 3.0 } {
                if *t == BOSS_ID { boss_hits += 1; return false; }
                self.particles.burst(tp, 14, vec3(1.0, 0.45, 0.3), 6.0, 2.0);
                if *t >= PREY_ID { if let Some(c) = self.marine.hit_prey(*t) { caught.push(c); } }
                else if self.marine.hit_shark(*t) { kills += 1; self.particles.burst(tp, 30, vec3(1.0, 0.8, 0.3), 9.0, 4.0); }
                return false;
            }
            *p += d.normalize() * 95.0 * dt;
            self.particles.spawn(*p, Vec3::ZERO, vec3(0.9, 0.95, 1.0), 0.35);
            true
        });
        self.bolts = bolts;
        for _ in 0..boss_hits {
            let at = self.hunt.pos;
            match self.hunt.hit() {
                Hit::Blocked => self.particles.burst(at, 6, vec3(0.6, 0.7, 0.8), 6.0, 1.0),
                Hit::Damaged => self.particles.burst(at, 16, vec3(1.0, 0.75, 0.2), 9.0, 2.0),
                Hit::Killed => {
                    self.particles.burst(at, 120, vec3(1.0, 0.8, 0.3), 22.0, 6.0);
                    self.save.slain = true; self.save.gold += hunt::BOSS_REWARD; self.save.write();
                    self.audio.play(Sfx::Chest);
                    self.toast(format!("LEVIATHAN SLAIN! The treasure is yours (+{} Gold)", hunt::BOSS_REWARD));
                }
            }
        }
        for (name, gold) in caught { self.save.gold += gold; self.audio.play(Sfx::Coin); self.toast(format!("{} caught! (+{} Gold)", name, gold)); self.save.write(); }
        for _ in 0..kills { self.save.gold += 100; self.audio.play(Sfx::Chest); self.toast("Shark down! (+100 Gold)"); self.save.write(); }
    }

    fn toggle_sound(&mut self) { let on = !self.audio.enabled(); self.audio.set_enabled(on); self.save.sound = on; }

    /// Draw distance (Settings > Draw Distance: near / medium / far).
    fn view_dist(&self) -> f32 { [300.0, 500.0, 800.0][self.save.draw.min(2) as usize] }

    fn env(&self, menu_cam: Vec3) -> Env {
        let under = self.under_factor();
        let day = self.daylight();
        let sp = self.sun_phase();
        let surf = rgb(0x9be2f5) * (0.12 + 0.88 * day) + vec3(0.1, 0.06, 0.16) * (1.0 - day) * 0.5;
        let deep = rgb(0x042b47) * (0.25 + 0.75 * day);
        let fog = surf.lerp(deep, under);
        Env {
            cam_pos: menu_cam, time: self.time, fog_color: fog, fog_density: lerp(2.0 / self.view_dist(), 0.0105, under),
            sun_dir: vec3(sp.sin(), sp.cos().max(0.12), -0.35).normalize(),
            sun_color: vec3(1.0, 0.96, 0.88).lerp(vec3(1.0, 0.55, 0.3), (1.0 - day) * 0.8),
            sun_intensity: lerp(1.35, 0.55, under) * (0.1 + 0.9 * day),
            hemi_sky: rgb(0xbbeeff), hemi_ground: rgb(0x1b4965),
            hemi_intensity: lerp(0.95, 0.65, under) * (0.3 + 0.7 * day),
            under, daylight: day, cam_fwd: Vec3::NEG_Z,
        }
    }

    fn draw_scene(&mut self, menu: bool) {
        let (cam, target, aspect_fov) = if menu {
            let a = self.time * 0.16;
            let wh = wave_height(self.pos.x, self.pos.z, self.time);
            (vec3(self.pos.x + a.cos() * 24.0, 9.0 + (a * 0.7).sin() * 2.5, self.pos.z + a.sin() * 24.0), vec3(self.pos.x, 1.5, self.pos.z - 8.0), 62.0)
        } else {
            let (sy, cy) = self.yaw.sin_cos();
            { let k = (1.0 - self.orbit.length() / 0.5).clamp(0.0, 1.0); // look at the boat while orbiting
                (self.cam_pos, vec3(self.pos.x - sy * 10.0 * k, self.pos.y + 1.4, self.pos.z - cy * 10.0 * k), self.fov) }
        };
        let vd = self.view_dist();
        let zf = vd * 1.2;
        let camera = Camera3D { position: cam, target, up: Vec3::Y, fovy: aspect_fov.to_radians(), z_near: 0.5, z_far: zf, ..Default::default() };
        let mut env = self.env(cam);
        env.cam_fwd = (target - cam).normalize_or_zero();
        if menu { env.under = 0.0; }
        // colour AND depth must be cleared every frame (macroquad doesn't do it implicitly)
        clear_background(Color::new(env.fog_color.x, env.fog_color.y, env.fog_color.z, 1.0));
        self.view_proj = camera.matrix();
        set_camera(&camera);
        self.gfx.begin(&env);
        self.gfx.draw_sky(&env);
        self.world.draw(&self.gfx, &env);

        let fwd = (target - cam).normalize();
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);
        self.opaque.clear(); self.alpha.clear(); self.additive.clear();
        let t = self.time;
        let mut pose = VehiclePose { pos: self.pos, yaw: self.yaw, pitch: self.pitch, roll: self.roll, transform_t: self.transform_t, night: ((0.6 - self.daylight()) / 0.6).clamp(0.0, 1.0),
            speed: self.speed, time: t, shield: self.shield > 0.0, boosting: !menu && (self.turbo > 0.0 || (is_key_down(KeyCode::LeftShift) && self.boost > 2.0)) };
        if menu {
            pose.pos = vec3(self.pos.x, wave_height(self.pos.x, self.pos.z, t) + 0.15, self.pos.z);
            pose.yaw = 0.4; pose.pitch = (t * 1.4).sin() * 0.04; pose.roll = (t * 1.1).cos() * 0.05;
        }
        if std::env::var("AQUASHIFT_NOBOAT").is_err() { vehicle::draw_player(&mut self.opaque, &mut self.alpha, &pose); }
        self.marine.draw(&mut self.opaque, t, cam, vd);
        self.marine.draw_alpha(&mut self.alpha, t, cam, vd);
        for &(p, i) in &self.bolts {
            let dir = self.marine.shark_pos(i).map_or(Vec3::NEG_Z, |tp| (tp - p).normalize_or_zero());
            self.opaque.cone(&Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, dir), p), 0.25, 1.6, 6, hex(0xdde6ee));
            self.additive.billboard(p, 0.9, right, up, Color::new(1.0, 0.85, 0.4, 0.8));
        }
        self.collect.draw(&mut self.opaque, t, cam, vd);
        self.collect.draw_glow(&mut self.additive, right, up, t, cam, vd);
        for p in self.pads.iter().filter(|p| vec2(cam.x, cam.z).distance(**p) < vd) {
            let at = vec3(p.x, wave_height(p.x, p.y, t) + 0.2, p.y);
            let m = Mat4::from_translation(at);
            self.opaque.cylinder(&m, 6.0, 6.5, 0.5, 12, hex(0xff7b00));
            self.opaque.cylinder(&m, 3.5, 3.5, 0.7, 12, hex(0xffd166));
            for k in 0..3 { // rising lights mark it from a distance
                let f = (t * 0.8 + k as f32 / 3.0).fract();
                self.additive.billboard(at + vec3(0.0, 1.0 + f * 10.0, 0.0), 2.2 * (1.0 - f), right, up, Color::new(1.0, 0.6, 0.15, 0.5 * (1.0 - f)));
            }
        }
        self.hunt.draw(&mut self.opaque, &mut self.additive, t, right, up, cam, vd);
        for (p, c, ttl) in &self.pings { // sonar contacts: pulsing beacons
            let a = (ttl / 3.0).min(1.0) * (0.55 + 0.25 * (t * 6.0).sin());
            self.additive.billboard(*p, 3.2, right, up, Color::new(c.r, c.g, c.b, a));
        }
        self.racing.draw(&mut self.opaque, &mut self.alpha, t);
        self.particles.draw(&mut self.additive, right, up);
        if self.sonar > 0.0 {
            let a = (1.0 - self.sonar / SONAR_RANGE).clamp(0.0, 0.75);
            self.alpha.beam(&Mat4::from_translation(self.pos), self.sonar, self.sonar, 1.2, 40, Color::new(0.0, 0.96, 1.0, a));
        }
        // sun flare: soft additive sprites far along the sun direction (depth-tested, so hills/clouds hide it)
        let facing = fwd.dot(env.sun_dir);
        if facing > 0.25 && env.under < 0.3 && env.sun_dir.y > -0.05 {
            let k = ((facing - 0.25) / 0.75).powf(1.5) * smooth(-0.05, 0.25, env.sun_dir.y);
            let fk = zf * 0.9 / 1900.0; // keep the flare inside the (now shorter) far plane
            let sp = cam + env.sun_dir * 1900.0 * fk;
            let w = env.sun_color;
            self.additive.billboard(sp, 520.0 * fk, right, up, Color::new(w.x, w.y * 0.9, w.z * 0.7, 0.22 * k));
            self.additive.billboard(sp, 150.0 * fk, right, up, Color::new(1.0, 0.97, 0.85, 0.8 * k));
            // lens ghosts toward the screen centre
            let to_c = (cam + fwd * 1900.0 * fk - sp) * 0.7;
            self.additive.billboard(sp + to_c, 90.0 * fk, right, up, Color::new(0.5, 0.8, 1.0, 0.10 * k));
            self.additive.billboard(sp + to_c * 1.6, 160.0 * fk, right, up, Color::new(1.0, 0.7, 0.4, 0.07 * k));
        }
        self.gfx.draw(&self.opaque, Pass::Opaque);
        self.gfx.draw_ocean(&env);
        self.world.draw_surf(&self.gfx, &env);
        self.gfx.draw(&self.alpha, Pass::Alpha);
        self.gfx.draw(&self.additive, Pass::Additive);
        set_default_camera();
        // screen grade: soft vignette always, warm tint around dawn/dusk
        let (sw, sh) = (screen_width(), screen_height());
        draw_texture_ex(&self.vig, 0.0, 0.0, Color::new(0.0, 0.03, 0.06, 0.38), DrawTextureParams { dest_size: Some(vec2(sw, sh)), ..Default::default() });
        // speed lines while boosting
        if !menu && pose.boosting && self.speed > 5.0 {
            let k = (self.speed.abs() / 50.0).clamp(0.3, 1.0);
            for i in 0..36 {
                let a = i as f32 * 0.1745 + (t * 2.0 + i as f32).sin() * 0.04;
                let f = (t * 7.0 + i as f32 * 0.37).fract();
                let (r0, r1) = (sh * (0.34 + f * 0.3), sh * (0.34 + f * 0.3 + 0.09 * k));
                let (c, s) = (a.cos(), a.sin());
                draw_line(sw / 2.0 + c * r0 * 1.3, sh / 2.0 + s * r0, sw / 2.0 + c * r1 * 1.3, sh / 2.0 + s * r1, 2.0, Color::new(1.0, 1.0, 1.0, 0.32 * k * (1.0 - f)));
            }
        }
        let d = env.daylight;
        let warm = (d * (1.0 - d) * 4.0).powi(2) * (1.0 - env.under);
        if warm > 0.01 { draw_rectangle(0.0, 0.0, sw, sh, Color::new(1.0, 0.5, 0.15, 0.13 * warm)); }
    }

    fn hud_data(&self) -> HudData {
        let mut dots = Vec::new();
        for it in &self.collect.items {
            if it.collected { continue; }
            let color = match it.kind {
                ItemKind::Coin => hex(0xffd166), ItemKind::Crystal => hex(0x00f5ff), ItemKind::Pearl => hex(0xf7aef8),
                ItemKind::Chest => hex(0xff9f1c), _ => hex(0x2ee59d),
            };
            if dist2d(it.pos.x, it.pos.z, self.pos.x, self.pos.z) < 90.0 { dots.push(MapDot { x: it.pos.x, z: it.pos.z, color, big: false }); } // map render distance; farther ones need sonar
        }
        for p in self.pads.iter().filter(|p| p.distance(vec2(self.pos.x, self.pos.z)) < 220.0) { dots.push(MapDot { x: p.x, z: p.y, color: hex(0xff7b00), big: false }); }
        for (p, color, _) in &self.pings { dots.push(MapDot { x: p.x, z: p.z, color: *color, big: false }); }
        if let Some(w) = self.hunt.waypoint() { dots.push(MapDot { x: w.x, z: w.z, color: if self.hunt.unlocked() { hex(0xff3b3b) } else { hex(0xffffff) }, big: true }); }
        if let Some(cp) = self.racing.next_checkpoint() { dots.push(MapDot { x: cp.x, z: cp.z, color: hex(0x2ee59d), big: true }); }
        else {
            for r in RACES.iter() { dots.push(MapDot { x: r.start[0], z: r.start[2], color: if r.underwater { hex(0x00f5ff) } else { hex(0xffb703) }, big: true }); }
        }
        let mut buffs = Vec::new();
        if self.turbo > 0.0 { buffs.push(("TURBO", self.turbo)); }
        if self.shield > 0.0 { buffs.push(("SHIELD", self.shield)); }
        if self.magnet > 0.0 { buffs.push(("MAGNET", self.magnet)); }
        let race = self.racing.active.filter(|_| self.racing.state != RaceState::Idle).map(|i| RaceHud {
            title: RACES[i].name.to_uppercase(), timer: self.racing.timer, cp: self.racing.cp_index + 1,
            cp_total: RACES[i].checkpoints.len(), lap: self.racing.lap, laps: RACES[i].laps,
            place: self.racing.place(self.pos), has_ai: RACES[i].ai,
        });
        let sub = matches!(self.mode, Mode::Submerged | Mode::Diving);
        let prompt = self.racing.find_nearby(self.pos).map(|i| format!("Press R - Start {} ({})  |  Rivals: {} [V]", RACES[i].name, if RACES[i].underwater { "Sub" } else { "Boat" }, self.racing.difficulty.name()));
        let day = self.daylight();
        HudData {
            submarine: sub, racing: self.racing.state != RaceState::Idle, zone: zone_name(self.pos.x, self.pos.y, self.pos.z),
            hull: self.hull, boost: self.boost, oxygen: self.oxygen, show_o2: sub || self.oxygen < 99.0,
            gold: self.save.gold, crystals: self.save.crystals, pearls: self.save.pearls,
            speed_kts: (self.speed.abs() * 1.15).round() as i32, depth: (-self.pos.y).max(0.0),
            combo: if self.combo_t > 0.0 { 1 + (self.combo_n / 3).min(4) } else { 1 },
            buffs, prompt, shark_warning: self.shark_warn, race, countdown: self.racing.countdown_text(),
            toasts: self.toasts.clone(), map_player: self.pos, map_yaw: self.yaw, map_dots: dots,
            damage_flash: self.damage_flash, splash_flash: self.splash_flash, under: self.under_factor(),
            fps: if self.save.show_fps { Some(get_fps()) } else { None },
            objectives: std::iter::once(self.hunt.objective()).chain(self.missions.view()).collect(),
            clock: if day > 0.75 { "DAY" } else if day > 0.3 { "DUSK" } else { "NIGHT" },
        }
    }

    fn ui_data(&self) -> UiData {
        UiData { gold: self.save.gold, hull: self.hull, upgrades: self.save.upgrades, sound: self.audio.enabled(), shake: self.save.shake,
            quality: self.save.quality, fullscreen: self.save.fullscreen, show_fps: self.save.show_fps, draw: self.save.draw, bests: self.racing.best,
            race_done: self.race_done.take_ref() }
    }

    /// Returns true when the player asked to quit.
    fn handle_action(&mut self, a: UiAction) -> bool {
        match a {
            UiAction::Play | UiAction::Resume | UiAction::ContinueExploring => self.ui.screen = Screen::Playing,
            UiAction::Restart => { self.restart(); self.ui.screen = Screen::Playing; }
            UiAction::Quit => return true,
            UiAction::ToggleSound => self.toggle_sound(),
            UiAction::ToggleShake => self.save.shake = !self.save.shake,
            UiAction::ToggleFullscreen => { self.save.fullscreen = !self.save.fullscreen; set_fullscreen(self.save.fullscreen); }
            UiAction::ToggleFps => self.save.show_fps = !self.save.show_fps,
            UiAction::CycleDraw => self.save.draw = (self.save.draw + 1) % 3,
            UiAction::SetQuality(q) => self.save.quality = q,
            UiAction::Buy(i) => {
                let lvl = self.save.upgrades[i];
                let cost = upgrade_cost(lvl);
                if lvl >= 5 { }
                else if self.save.gold < cost { self.toast(format!("Need {} Gold!", cost)); }
                else { self.save.gold -= cost; self.save.upgrades[i] += 1; self.audio.play(Sfx::PowerUp); self.toast(format!("{} upgraded to Lv.{}!", UPGRADE_NAMES[i].0, lvl + 1)); }
            }
            UiAction::RepairHull => {
                if self.hull >= 100.0 { self.toast("Hull already at 100%"); }
                else if self.save.gold < 40 { self.toast("Need 40 Gold!"); }
                else { self.save.gold -= 40; self.hull = 100.0; self.audio.play(Sfx::PowerUp); self.toast("Hull fully repaired!"); }
            }
            UiAction::RaceAgain => { if let Some(i) = self.last_race { self.start_race(i); } self.ui.screen = Screen::Playing; }
            _ => {}
        }
        self.save.write();
        false
    }
}

trait TakeRef { fn take_ref(&self) -> Option<RaceDone>; }
impl TakeRef for Option<RaceDone> {
    fn take_ref(&self) -> Option<RaceDone> {
        self.as_ref().map(|r| RaceDone { name: r.name.clone(), time: r.time, best: r.best, new_best: r.new_best, place: r.place, has_ai: r.has_ai, reward: r.reward })
    }
}

fn vignette_tex() -> Texture2D {
    let n = 128u16;
    let mut img = Image::gen_image_color(n, n, WHITE);
    for y in 0..n as u32 { for x in 0..n as u32 {
        let (dx, dy) = ((x as f32 + 0.5) / n as f32 * 2.0 - 1.0, (y as f32 + 0.5) / n as f32 * 2.0 - 1.0);
        let a = ((dx.hypot(dy) - 0.55) / 0.9).clamp(0.0, 1.0);
        img.set_pixel(x, y, Color::new(1.0, 1.0, 1.0, a * a));
    } }
    let t = Texture2D::from_image(&img);
    t.set_filter(FilterMode::Linear);
    t
}

#[macroquad::main(conf)]
async fn main() {
    rand::srand(0x5EED);
    let save = Save::load();
    let save_mission_next = save.mission_next;
    let hunt = Hunt::new(save.hunt, save.slain);
    let mut gfx = Gfx::new();
    let world = world::World::build(&mut gfx);
    let mut audio = Audio::new().await;
    audio.set_enabled(save.sound);
    let ui = Ui::new().await;
    set_fullscreen(save.fullscreen);
    let mut racing = Racing::new();
    racing.best = save.bests;
    racing.difficulty = systems::Difficulty::from_index(save.difficulty);
    let mut g = Game {
        gfx, audio, ui, world, collect: Collectibles::new(), marine: Marine::new(), racing, particles: Particles::new(), save, missions: Missions::resume(save_mission_next), retire_t: 0.0, hunt, bolts: vec![], fire_cd: 0.0, view_proj: Mat4::IDENTITY,
        pos: START, yaw: 0.0, pitch: 0.0, roll: 0.0, speed: 0.0, hull: 100.0, boost: 100.0, oxygen: 100.0,
        mode: Mode::Surface, transform_t: 0.0, shield: 0.0, magnet: 0.0, turbo: 0.0, wake_acc: 0.0, orbit: Vec2::ZERO, drag: None, vy: 0.0, pads: jump_pads(), air: 0.0, water_y: 0.0, water_vs: 0.0, drift: 0.0, heave: 0.0, sonar_found: 0, pings: vec![], night: false, tod: 0.0,
        time: 0.0, cam_pos: vec3(0.0, 8.0, 70.0), shake: 0.0, fov: 62.0, sonar: 0.0, damage_flash: 0.0, splash_flash: 0.0,
        toasts: vec![], combo_n: 0, combo_t: 0.0, shark_warn: false, last_race: None, race_done: None,
        opaque: MeshBuilder::new(), alpha: MeshBuilder::new(), additive: MeshBuilder::new(), vig: vignette_tex(),
    };
    g.ui.screen = Screen::Menu;
    // dev aid: AQUASHIFT_SHOT=<png> [AQUASHIFT_DIVE=1] auto-plays, saves a screenshot after ~2s and exits
    let shot = std::env::var("AQUASHIFT_SHOT").ok();
    let mut frame = 0u32;
    if shot.is_some() && std::env::var("AQUASHIFT_MENU").is_err() { g.ui.screen = Screen::Playing; }
    loop {
        frame += 1;
        if let Some(p) = &shot {
            if frame == 20 && std::env::var("AQUASHIFT_DIVE").is_ok() { g.pos = vec3(60.0, 0.0, 200.0); g.mode = Mode::Submerged; g.transform_t = 1.0; g.pos.y = -12.0; g.cam_pos = g.pos + vec3(0.0, 4.0, 14.0); }
            if frame == 20 { if let Ok(y) = std::env::var("AQUASHIFT_YAW") { g.yaw = y.parse().unwrap_or(0.0); g.cam_pos = g.pos + vec3(g.yaw.sin(), 0.4, g.yaw.cos()) * 15.0; } }
            if frame == 20 && std::env::var("AQUASHIFT_BOSS").is_ok() { g.hunt = Hunt::new(31, false); g.pos = hunt::SITE + vec3(26.0, 0.0, 45.0); g.mode = Mode::Submerged; g.transform_t = 1.0; g.cam_pos = g.pos + vec3(0.0, 4.0, 14.0); }
            if frame == 20 && std::env::var("AQUASHIFT_FAR").is_ok() { g.pos = vec3(880.0, 0.0, 700.0); g.cam_pos = g.pos + vec3(0.0, 6.0, 15.0); }
            if frame == 20 && std::env::var("AQUASHIFT_PAD").is_ok() { g.pos = vec3(g.pads[0].x, 0.0, g.pads[0].y + 30.0); g.cam_pos = g.pos + vec3(0.0, 6.0, 15.0); }
            if frame == 1 && std::env::var("AQUASHIFT_NIGHT").is_ok() { g.night = true; g.tod = 1.0; }
            if frame == 1 { if let Ok(t) = std::env::var("AQUASHIFT_TIME") { g.time = t.parse().unwrap_or(0.0); } }
            if frame > 20 && frame < 120 { g.speed = 25.0; }
        }
        let dt = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::F11) { g.save.fullscreen = !g.save.fullscreen; set_fullscreen(g.save.fullscreen); }
        if is_key_pressed(KeyCode::F) { g.save.show_fps = !g.save.show_fps; }
        let playing = matches!(g.ui.screen, Screen::Playing);
        if playing { g.handle_keys(); }
        if matches!(g.ui.screen, Screen::Playing) {
            g.update(dt);
        } else {
            g.time += dt;
            g.audio.update_engine(0.0, 0.0, false, true);
        }
        g.damage_flash = (g.damage_flash - dt * 3.5).max(0.0);
        g.splash_flash = (g.splash_flash - dt * 3.0).max(0.0);
        for t in g.toasts.iter_mut() { t.1 += dt; }
        g.toasts.retain(|t| t.1 < 2.7);

        let menu = matches!(g.ui.screen, Screen::Menu);
        g.draw_scene(menu || std::env::var("AQUASHIFT_FORCEMENU").is_ok());
        if matches!(g.ui.screen, Screen::Playing) {
            let h = g.hud_data();
            g.ui.draw_hud(&h);
            if g.hunt.fighting() { // boss health bar
                let (w, x, y) = (screen_width() * 0.4, screen_width() * 0.3, screen_height() - 60.0);
                draw_rectangle(x - 3.0, y - 3.0, w + 6.0, 20.0, Color::new(0.0, 0.05, 0.1, 0.75));
                let c = if g.hunt.phase == hunt::Phase::Tired { Color::new(1.0, 0.8, 0.2, 1.0) } else { Color::new(0.85, 0.2, 0.2, 1.0) };
                draw_rectangle(x, y, w * g.hunt.hp as f32 / hunt::BOSS_HP as f32, 14.0, c);
                let name = "THE LEVIATHAN";
                draw_text(name, (screen_width() - measure_text(name, None, 26, 1.0).width) / 2.0, y - 10.0, 26.0, WHITE);
            }
            let (mx, my) = mouse_position();
            let c = if g.aimed_target().is_some() { Color::new(1.0, 0.25, 0.25, 0.95) } else { Color::new(1.0, 1.0, 1.0, 0.7) };
            draw_circle_lines(mx, my, 12.0, 2.0, c);
            draw_line(mx - 18.0, my, mx - 6.0, my, 2.0, c); draw_line(mx + 6.0, my, mx + 18.0, my, 2.0, c);
            draw_line(mx, my - 18.0, mx, my - 6.0, 2.0, c); draw_line(mx, my + 6.0, mx, my + 18.0, 2.0, c);
        } else {
            if !menu { let h = g.hud_data(); g.ui.draw_hud(&h); }
            let d = g.ui_data();
            let a = if std::env::var("AQUASHIFT_NOUI").is_ok() { UiAction::None } else { g.ui.run(&d) };
            if g.handle_action(a) { break; }
        }
        if let (Some(p), true) = (&shot, [5, 30, 60, 90, 130].contains(&frame)) {
            let mut img = get_screen_data();
            for px in img.bytes.chunks_mut(4) { px[3] = 255; }
            img.export_png(&p.replace(".png", &format!("_{}.png", frame)));
            if frame == 130 { println!("fps~{}", get_fps()); break; }
        }
        next_frame().await;
    }
    g.save.write();
}
