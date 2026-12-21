//! Shared constants, world layout data and pure math. Ported 1:1 from the HTML original.
use macroquad::prelude::*;

pub const WORLD_RADIUS: f32 = 2400.0;

pub fn hex(c: u32) -> Color {
    Color::from_rgba((c >> 16 & 255) as u8, (c >> 8 & 255) as u8, (c & 255) as u8, 255)
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
pub fn dist2d(x1: f32, z1: f32, x2: f32, z2: f32) -> f32 { (x2 - x1).hypot(z2 - z1) }
pub fn rr(a: f32, b: f32) -> f32 { macroquad::rand::gen_range(a, b) }

pub fn format_time(sec: f32) -> String {
    let m = (sec / 60.0).floor() as i32;
    let s = (sec % 60.0).floor() as i32;
    let d = ((sec * 10.0) % 10.0).floor() as i32;
    format!("{:02}:{:02}.{}", m, s, d)
}

pub struct Island {
    pub x: f32, pub z: f32, pub r: f32, pub h: f32,
    pub name: &'static str, pub rocky: bool, pub lighthouse: bool, pub dock: bool,
}
const fn isl(x: f32, z: f32, r: f32, h: f32, name: &'static str, rocky: bool, lighthouse: bool, dock: bool) -> Island {
    Island { x, z, r, h, name, rocky, lighthouse, dock }
}
pub static ISLANDS: [Island; 25] = [
    isl(0.0, -95.0, 44.0, 16.0, "Bay Haven", false, true, true),
    isl(115.0, -35.0, 36.0, 13.0, "Palm Key", false, false, false),
    isl(-110.0, -25.0, 34.0, 12.0, "Lagoon Atoll", false, false, false),
    isl(65.0, 105.0, 30.0, 11.0, "Sunburst Cay", false, false, false),
    isl(260.0, -220.0, 52.0, 28.0, "Crag Spire", true, false, false),
    isl(350.0, 40.0, 42.0, 22.0, "Storm Rock", true, false, false),
    isl(110.0, -340.0, 48.0, 25.0, "North Bastion", true, false, false),
    isl(-240.0, 210.0, 38.0, 14.0, "Coral Atoll", false, false, false),
    isl(250.0, 270.0, 44.0, 18.0, "Wreck Point", true, false, false),
    isl(-330.0, -280.0, 58.0, 34.0, "Abyssal Cliff", true, false, false),
    isl(-420.0, -60.0, 40.0, 24.0, "Basalt Ridge", true, false, false),
    // outer ocean
    isl(820.0, 520.0, 34.0, 12.0, "Gull Shoal", false, false, false),
    isl(1150.0, -180.0, 62.0, 42.0, "Ember Peak", true, false, false),
    isl(760.0, -760.0, 40.0, 14.0, "Twin Palms", false, false, false),
    isl(-820.0, 420.0, 55.0, 30.0, "Serpent Back", true, false, false),
    isl(-700.0, -760.0, 36.0, 12.0, "Mango Cay", false, false, false),
    isl(180.0, -1150.0, 66.0, 46.0, "Thunder Head", true, false, false),
    isl(-250.0, 1150.0, 48.0, 16.0, "Far Haven", false, true, false),
    isl(1350.0, 900.0, 70.0, 48.0, "Iron Crown", true, false, false),
    isl(-1300.0, -250.0, 42.0, 15.0, "Quiet Isle", false, false, false),
    isl(-1100.0, 1050.0, 58.0, 34.0, "Widow Rocks", true, false, false),
    isl(1750.0, 200.0, 46.0, 15.0, "Sunset Atoll", false, true, false),
    isl(-300.0, -1800.0, 64.0, 44.0, "Frost Fang", true, false, false),
    isl(500.0, 1850.0, 40.0, 13.0, "Lost Key", false, false, false),
    isl(-1900.0, 600.0, 72.0, 52.0, "World's End", true, false, false),
];

/// Deterministic wave height shared by the ocean vertex shader and buoyancy.
pub fn wave_height(x: f32, z: f32, t: f32) -> f32 {
    let d = x.hypot(z);
    // calm bay, choppier further out, big swell in the open sea (mirrored in gfx::OCEAN_VS)
    let amp = lerp(0.55, 1.35, ((d - 120.0) / 360.0).clamp(0.0, 1.0)) + 1.5 * ((d - 600.0) / 500.0).clamp(0.0, 1.0);
    let w1 = (x * 0.045 + t * 1.35).sin() * 0.55;
    let w2 = (z * 0.052 + t * 1.15).cos() * 0.45;
    let w3 = ((x + z) * 0.085 - t * 1.85).sin() * 0.24;
    (w1 + w2 + w3) * amp
}

/// Arcade wave jump: fast boat leaving a rising wave face. `prev`/`now` are the water's vertical speed under
/// the hull last frame and this frame. Returns the launch velocity.
pub fn wave_launch(speed: f32, prev: f32, now: f32) -> Option<f32> {
    (speed > 22.0 && prev > 1.6 && now <= prev).then(|| (prev * 2.6).min(11.0))
}

/// Jump pads on a golden-angle spiral, so they are spread from the bay to the far ocean.
pub fn jump_pads() -> Vec<Vec2> {
    (0..30).map(|i| { let (a, r) = (i as f32 * 2.399963, 100.0 + i as f32 * 58.0); vec2(a.cos() * r, a.sin() * r) })
        .filter(|p| ISLANDS.iter().all(|s| dist2d(p.x, p.y, s.x, s.z) > s.r * 1.3 + 20.0))
        .collect()
}
/// Gold for landing a pad jump.
pub fn air_reward(seconds: f32) -> i32 { (seconds * 25.0).round() as i32 }

pub fn zone_name(x: f32, y: f32, z: f32) -> &'static str {
    if y < -4.0 {
        if x < -140.0 && z < -120.0 && y < -20.0 { return "DEEP OCEAN TRENCH"; }
        if dist2d(x, z, 195.0, 200.0) < 150.0 { return "SUNKEN SHIPWRECK"; }
        if dist2d(x, z, -175.0, 165.0) < 165.0 { return "CORAL REEF"; }
        if y < -28.0 { return "DEEP OCEAN"; }
        return "SUBSEA WATERS";
    }
    if x.hypot(z) < 190.0 { return "TROPICAL BAY"; }
    if x < -160.0 && z < -140.0 { return "ABYSSAL WATERS"; }
    if dist2d(x, z, -175.0, 165.0) < 165.0 { return "CORAL LAGOON"; }
    if dist2d(x, z, 195.0, 200.0) < 150.0 { return "SHIPWRECK COVE"; }
    "OPEN OCEAN"
}

/// Seabed height. Same formula the original used to sculpt the seabed mesh.
pub fn seabed_height(x: f32, z: f32) -> f32 {
    let mut y = -28.0;
    let d0 = x.hypot(z);
    if d0 < 220.0 { y = lerp(-12.0, -26.0, d0 / 220.0); }
    let dr = dist2d(x, z, -175.0, 165.0);
    if dr < 170.0 { y = f32::max(y, lerp(-14.0, -26.0, dr / 170.0)); }
    let dt = dist2d(x, z, -240.0, -240.0);
    if dt < 200.0 { y -= (1.0 - dt / 200.0) * 28.0; }
    y += (x * 0.03).sin() * (z * 0.03).cos() * 2.5;
    if d0 > 300.0 { y -= ((d0 - 300.0) / 250.0).clamp(0.0, 1.0) * 50.0; } // deep open ocean (down to ~-78)
    for i in ISLANDS.iter() {
        let d = dist2d(x, z, i.x, i.z);
        if d < i.r * 1.9 { y += (1.0 - d / (i.r * 1.9)).powi(2) * (28.0 + i.h * 0.3); }
    }
    y
}

pub struct Collider { pub x: f32, pub y: f32, pub z: f32, pub r: f32, pub under: bool }

pub struct RaceDef {
    pub name: &'static str, pub underwater: bool, pub laps: u32, pub ai: bool, pub reward: i32,
    pub start: [f32; 3], pub checkpoints: &'static [[f32; 3]],
}
pub static RACES: [RaceDef; 4] = [
    RaceDef { name: "Island Circuit", underwater: false, laps: 2, ai: true, reward: 220, start: [22.0, 0.0, 36.0],
        checkpoints: &[[75.0, 0.0, 15.0], [145.0, 0.0, -90.0], [60.0, 0.0, -165.0], [-65.0, 0.0, -155.0],
            [-160.0, 0.0, -70.0], [-145.0, 0.0, 55.0], [-40.0, 0.0, 125.0], [22.0, 0.0, 36.0]] },
    RaceDef { name: "Ocean Sprint", underwater: false, laps: 1, ai: true, reward: 260, start: [155.0, 0.0, -120.0],
        checkpoints: &[[210.0, 0.0, -165.0], [320.0, 0.0, -150.0], [385.0, 0.0, -40.0], [340.0, 0.0, 120.0],
            [240.0, 0.0, 150.0], [150.0, 0.0, 80.0]] },
    RaceDef { name: "Slalom Challenge", underwater: false, laps: 1, ai: false, reward: 190, start: [-75.0, 0.0, 58.0],
        checkpoints: &[[-45.0, 0.0, 95.0], [-95.0, 0.0, 135.0], [-40.0, 0.0, 175.0], [-90.0, 0.0, 215.0],
            [-30.0, 0.0, 255.0], [30.0, 0.0, 210.0], [85.0, 0.0, 165.0]] },
    RaceDef { name: "Abyssal Dive Run", underwater: true, laps: 1, ai: false, reward: 320, start: [-135.0, -10.0, 125.0],
        checkpoints: &[[-165.0, -13.0, 155.0], [-205.0, -14.0, 185.0], [-165.0, -16.0, 225.0],
            [-80.0, -18.0, 220.0], [30.0, -18.0, 215.0], [135.0, -19.0, 205.0], [195.0, -16.0, 200.0]] },
];

/// Upgrade levels: speed, accel, handling, oxygen, sub_prop (each 1..=5).
pub type Upgrades = [u8; 5];
pub const UPGRADE_NAMES: [(&str, &str); 5] = [
    ("Hydro-Jet Engine", "Higher top surface speed"),
    ("Twin Turbochargers", "Faster throttle response & acceleration"),
    ("Carbon Rudder Fins", "Sharper turning & stability in waves"),
    ("Deep O2 Rebreather", "Longer underwater dive duration"),
    ("Abyssal Thrusters", "Stronger submerged propulsion speed"),
];
pub fn upgrade_cost(level: u8) -> i32 { level as i32 * 80 }

pub struct Stats { pub max_boat: f32, pub accel: f32, pub turn: f32, pub o2_drain: f32, pub max_sub: f32 }
pub fn stats(u: &Upgrades) -> Stats {
    let f = |i: usize| (u[i] as f32) - 1.0;
    Stats {
        max_boat: 38.0 + f(0) * 5.5, accel: 24.0 + f(1) * 4.5, turn: 1.75 + f(2) * 0.22,
        o2_drain: 2.3 / (1.0 + f(3) * 0.28), max_sub: 24.0 + f(4) * 3.8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jump_pads_are_in_open_water() {
        let pads = jump_pads();
        assert!(pads.len() >= 18, "{}", pads.len());
        assert!(pads.iter().all(|p| p.length() < WORLD_RADIUS && ISLANDS.iter().all(|s| dist2d(p.x, p.y, s.x, s.z) > s.r)));
        assert_eq!(air_reward(1.4), 35);
    }
    #[test]
    fn boat_launches_only_when_fast_off_a_crest() {
        assert!(wave_launch(35.0, 3.0, 2.0).is_some());
        assert!(wave_launch(10.0, 3.0, 2.0).is_none()); // too slow
        assert!(wave_launch(35.0, 3.0, 3.5).is_none()); // still climbing
        assert!(wave_launch(35.0, 0.5, 0.2).is_none()); // flat water
    }
}
