//! All 2D UI: in-game HUD, minimap, toasts, screen flashes and the menu / modal screens.
//! Uses macroquad 2D drawing only. Load a real UI font at runtime from C:\Windows\Fonts
//! (segoeui.ttf / segoeuib.ttf, fall back to the macroquad default if missing; never embed fonts).
//! CONTRACT FILE: keep every `pub` signature exactly as written; fill in the bodies.
use crate::common::*;
use macroquad::prelude::*;

pub struct RaceHud {
    pub title: String, pub timer: f32, pub cp: usize, pub cp_total: usize, pub lap: u32, pub laps: u32,
    pub place: u32, pub has_ai: bool,
}

pub struct MapDot { pub x: f32, pub z: f32, pub color: Color, pub big: bool }

pub struct HudData {
    pub submarine: bool,            // mode text: SUBMARINE MODE / SURFACE BOAT
    pub racing: bool,               // activity: RACING / FREE ROAM
    pub zone: &'static str,
    pub hull: f32, pub boost: f32, pub oxygen: f32, // 0..100
    pub show_o2: bool,
    pub gold: i32, pub crystals: i32, pub pearls: i32,
    pub speed_kts: i32, pub depth: f32,
    pub combo: u32,                 // coin combo multiplier (1 = none); show badge when > 1
    pub buffs: Vec<(&'static str, f32)>, // ("TURBO", secs left) ...
    pub prompt: Option<String>,     // "Press R — Start Island Circuit"
    pub shark_warning: bool,
    pub race: Option<RaceHud>,
    pub countdown: Option<&'static str>,
    pub toasts: Vec<(String, f32)>, // (text, age seconds); fade out after ~2.3 s
    pub map_player: Vec3, pub map_yaw: f32, pub map_dots: Vec<MapDot>, // dots in WORLD coords
    pub damage_flash: f32, pub splash_flash: f32, // 0..1
    pub under: f32,                 // 0..1, draws the underwater vignette
    pub fps: Option<i32>,
    pub objectives: Vec<(String, f32, bool)>, // (label, progress 0..1, done) rolling expedition goals, draw as a small list
    pub clock: &'static str,        // "DAY" / "DUSK" / "NIGHT" label shown under the zone name
}

#[derive(Clone, Copy, PartialEq)]
pub enum Screen { Menu, Playing, Paused, Upgrades, Controls, Settings, RaceDone }

pub struct RaceDone { pub name: String, pub time: f32, pub best: f32, pub new_best: bool, pub place: u32, pub has_ai: bool, pub reward: i32 }

/// Everything the menu screens need to display.
pub struct UiData {
    pub gold: i32, pub hull: f32, pub upgrades: Upgrades,
    pub sound: bool, pub shake: bool, pub quality: u8, // 0 low, 1 med, 2 high (render scale)
    pub fullscreen: bool, pub show_fps: bool, pub draw: u8,
    pub bests: [f32; 4],
    pub race_done: Option<RaceDone>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum UiAction {
    None, Play, Resume, Restart, Quit, ToggleSound, ToggleShake, ToggleFullscreen, ToggleFps, CycleDraw,
    SetQuality(u8), Buy(usize), RepairHull, RaceAgain, ContinueExploring, Open(u8), // Open: 0 menu 1 controls 2 settings 3 upgrades
    Back,
}

pub struct Ui {
    pub screen: Screen,
    pub prev: Screen, // screen Controls/Settings/Upgrades return to
    pub esc_guard: bool, // set when Esc just paused the game, so the pause menu doesn't see the same keypress
    font: Option<Font>, bold: Option<Font>,
    sel: usize, last_screen: Option<Screen>, last_mouse: Vec2,
    glow: Texture2D, // white radial gradient: transparent centre, opaque edges (tinted for vignettes/flashes)
}

struct Item { label: String, sub: String, right: String, act: UiAction, on: bool, pips: Option<u8>, tall: bool, mark: bool,
    icon: &'static str, stat: Option<(String, String, String)>, frac: Option<f32> }
fn item(label: &str, act: UiAction) -> Item {
    Item { label: label.into(), sub: String::new(), right: String::new(), act, on: true, pips: None, tall: false, mark: false, icon: "", stat: None, frac: None }
}

fn col(r: u8, g: u8, b: u8, a: f32) -> Color { Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a) }
fn cyan() -> Color { hex(0x00e5ff) }
fn gold() -> Color { hex(0xffb703) }
fn danger() -> Color { hex(0xff4d6d) }
fn success() -> Color { hex(0x2ee59d) }
fn alpha(c: Color, a: f32) -> Color { Color::new(c.r, c.g, c.b, c.a * a) }

fn rr_pts(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Vec2> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut v = Vec::new();
    for (cx, cy, a0) in [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)] {
        for k in 0..=6 {
            let a = (a0 + 15.0 * k as f32).to_radians();
            v.push(vec2(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    v
}
/// Filled rounded rect as one triangle fan (no overlap, so translucent colours blend evenly).
fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let p = rr_pts(x, y, w, h, r);
    let m = vec2(x + w / 2.0, y + h / 2.0);
    for i in 0..p.len() { draw_triangle(m, p[i], p[(i + 1) % p.len()], c); }
}
fn rr_lines(x: f32, y: f32, w: f32, h: f32, r: f32, th: f32, c: Color) {
    let p = rr_pts(x, y, w, h, r);
    for i in 0..p.len() { let q = p[(i + 1) % p.len()]; draw_line(p[i].x, p[i].y, q.x, q.y, th, c); }
}
fn glass(x: f32, y: f32, w: f32, h: f32, r: f32, s: f32) {
    rrect(x, y, w, h, r, col(5, 28, 46, 0.66));
    rr_lines(x, y, w, h, r, s.max(1.0), col(0, 229, 255, 0.25));
}
fn bar(x: f32, y: f32, w: f32, h: f32, f: f32, c: Color) {
    rrect(x, y, w, h, h / 2.0, col(255, 255, 255, 0.12));
    let f = f.clamp(0.0, 1.0);
    if f > 0.0 { rrect(x, y, (w * f).max(h), h, h / 2.0, c); }
}
fn fade_icon(a: f32) -> Color { col(255, 255, 255, a) }
/// Polyline arc, degrees, screen-space (0 = +x, 90 = down).
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, th: f32, c: Color) {
    let n = ((a1 - a0).abs() / 6.0).ceil().max(2.0) as i32;
    let pt = |a: f32| vec2(cx + r * a.to_radians().cos(), cy + r * a.to_radians().sin());
    let mut p = pt(a0);
    for k in 1..=n { let q = pt(a0 + (a1 - a0) * k as f32 / n as f32); draw_line(p.x, p.y, q.x, q.y, th, c); p = q; }
    draw_circle(pt(a0).x, pt(a0).y, th / 2.0, c); draw_circle(p.x, p.y, th / 2.0, c); // round caps
}
/// Small shape-built icons centred on (cx, cy), nominal radius r. `c` tints the mono icons; the white tint passed by
/// the wallet/toasts only dims via alpha (coin/crystal/pearl keep their own colours).
fn icon(k: &str, cx: f32, cy: f32, r: f32, c: Color) {
    let tri = |t: [(f32, f32); 3], c: Color| draw_triangle(vec2(cx + t[0].0 * r, cy + t[0].1 * r), vec2(cx + t[1].0 * r, cy + t[1].1 * r), vec2(cx + t[2].0 * r, cy + t[2].1 * r), c);
    let th = (r * 0.24).max(1.3);
    let a = if c.r > 0.99 && c.g > 0.99 && c.b > 0.99 { c.a } else { 1.0 };
    match k {
        "coin" => {
            draw_circle(cx, cy, r, col(255, 183, 3, a)); draw_circle(cx, cy, r * 0.74, col(255, 214, 92, a));
            draw_circle_lines(cx, cy, r * 0.74, 1.0, col(201, 132, 0, a));
            draw_rectangle(cx - r * 0.1, cy - r * 0.38, r * 0.2, r * 0.76, col(201, 132, 0, a));
        }
        "crystal" => {
            tri([(0.0, -1.0), (0.7, -0.25), (-0.7, -0.25)], col(150, 245, 255, a));
            tri([(-0.7, -0.25), (0.7, -0.25), (0.0, 1.0)], col(0, 190, 225, a));
            tri([(-0.7, -0.25), (0.0, -0.25), (0.0, 1.0)], col(0, 150, 190, a));
        }
        "pearl" => {
            draw_circle(cx, cy, r * 0.9, col(247, 174, 248, a)); draw_circle_lines(cx, cy, r * 0.9, 1.0, col(200, 120, 210, a));
            draw_circle(cx - r * 0.3, cy - r * 0.3, r * 0.28, col(255, 255, 255, 0.9 * a));
        }
        "hull" => { // wrench
            draw_line(cx - r * 0.8, cy + r * 0.8, cx + r * 0.3, cy - r * 0.3, th * 1.7, c);
            draw_circle(cx + r * 0.42, cy - r * 0.42, r * 0.55, c);
            draw_circle(cx + r * 0.62, cy - r * 0.62, r * 0.24, col(5, 28, 46, 1.0));
        }
        "bolt" => {
            tri([(0.35, -1.0), (-0.55, 0.15), (0.12, 0.15)], c);
            tri([(-0.35, 1.0), (0.55, -0.2), (-0.12, -0.2)], c);
            tri([(0.12, 0.15), (-0.12, -0.2), (0.12, -0.2)], c);
            tri([(0.12, 0.15), (-0.12, 0.15), (-0.12, -0.2)], c);
        }
        "o2" => {
            draw_circle_lines(cx, cy, r * 0.78, th, c);
            draw_circle(cx - r * 0.28, cy - r * 0.28, r * 0.17, c);
        }
        "shield" => {
            tri([(-0.8, -0.85), (0.8, -0.85), (0.0, -0.1)], c);
            tri([(-0.8, -0.85), (-0.8, 0.15), (0.0, -0.1)], c);
            tri([(0.8, -0.85), (0.8, 0.15), (0.0, -0.1)], c);
            tri([(-0.8, 0.15), (0.8, 0.15), (0.0, 1.0)], c);
        }
        "magnet" => {
            arc(cx, cy + r * 0.1, r * 0.55, 180.0, 360.0, th * 1.8, c);
            for sx in [-1.0f32, 1.0] {
                draw_line(cx + sx * r * 0.55, cy + r * 0.1, cx + sx * r * 0.55, cy + r * 0.7, th * 1.8, c);
                draw_rectangle(cx + sx * r * 0.55 - th, cy + r * 0.6, th * 2.0, r * 0.4, col(255, 255, 255, 0.9));
            }
        }
        "compass" => {
            draw_circle_lines(cx, cy, r, th * 0.8, c);
            tri([(0.0, -0.8), (0.28, 0.0), (-0.28, 0.0)], col(255, 90, 100, 1.0));
            tri([(0.0, 0.8), (0.28, 0.0), (-0.28, 0.0)], col(235, 245, 250, 0.95));
        }
        "depth" => {
            draw_line(cx, cy - r * 0.9, cx, cy + r * 0.35, th, c);
            tri([(0.0, 1.0), (-0.55, 0.2), (0.55, 0.2)], c);
            for i in 0..3 { let y = cy - r * (0.8 - i as f32 * 0.5); draw_line(cx - r * 0.7, y, cx - r * 0.3, y, th * 0.7, c); }
        }
        _ => {}
    }
}
fn ordinal(n: u32) -> &'static str { match n { 1 => "1st", 2 => "2nd", 3 => "3rd", _ => "4th" } }

impl Ui {
    pub async fn new() -> Ui {
        let font = load_ttf_font("C:\\Windows\\Fonts\\segoeui.ttf").await.ok();
        let bold = load_ttf_font("C:\\Windows\\Fonts\\segoeuib.ttf").await.ok();
        let n = 128u16;
        let mut img = Image::gen_image_color(n, n, Color::new(1.0, 1.0, 1.0, 0.0));
        for yy in 0..n as u32 { for xx in 0..n as u32 {
            let dx = (xx as f32 + 0.5) / n as f32 * 2.0 - 1.0; let dy = (yy as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let a = ((dx.hypot(dy) - 0.45) / 0.8).clamp(0.0, 1.0); // 0 inside, 1 in the corners
            img.set_pixel(xx, yy, Color::new(1.0, 1.0, 1.0, a * a));
        } }
        let glow = Texture2D::from_image(&img);
        glow.set_filter(FilterMode::Linear);
        Ui { screen: Screen::Menu, prev: Screen::Menu, esc_guard: false, font, bold, sel: 0, last_screen: None, last_mouse: Vec2::ZERO, glow }
    }

    fn sc(&self) -> f32 { (screen_width() / 1280.0).min(screen_height() / 720.0).clamp(0.75, 2.0) }
    fn txt(&self, s: &str, x: f32, y: f32, size: f32, c: Color, b: bool) {
        let f = if b { self.bold.as_ref() } else { self.font.as_ref() };
        draw_text_ex(s, x, y, TextParams { font: f, font_size: size.round().max(1.0) as u16, color: c, ..Default::default() });
    }
    fn tw(&self, s: &str, size: f32, b: bool) -> f32 {
        let f = if b { self.bold.as_ref() } else { self.font.as_ref() };
        measure_text(s, f, size.round().max(1.0) as u16, 1.0).width
    }
    fn txt_c(&self, s: &str, cx: f32, y: f32, size: f32, c: Color, b: bool) { self.txt(s, cx - self.tw(s, size, b) / 2.0, y, size, c, b); }
    fn txt_r(&self, s: &str, rx: f32, y: f32, size: f32, c: Color, b: bool) { self.txt(s, rx - self.tw(s, size, b), y, size, c, b); }
    fn full(&self, c: Color) { draw_texture_ex(&self.glow, 0.0, 0.0, c, DrawTextureParams { dest_size: Some(vec2(screen_width(), screen_height())), ..Default::default() }); }

    pub fn draw_hud(&mut self, h: &HudData) {
        let (sw, sh, s) = (screen_width(), screen_height(), self.sc());
        let t = get_time() as f32;
        // screen effects first, under the HUD
        if h.under > 0.0 {
            draw_rectangle(0.0, 0.0, sw, sh, col(0, 60, 90, 0.16 * h.under));
            self.full(col(0, 30, 55, 0.85 * h.under));
        }
        if h.damage_flash > 0.0 { self.full(col(255, 30, 50, (h.damage_flash * 1.2).min(1.0))); }
        if h.splash_flash > 0.0 { draw_rectangle(0.0, 0.0, sw, sh, col(120, 230, 255, 0.3 * h.splash_flash)); }

        // top-left: mode + bars (panel is at least wide enough for both header labels)
        let (px, py, pad) = (16.0 * s, 16.0 * s, 14.0 * s);
        let mode = if h.submarine { "SUBMARINE MODE" } else { "SURFACE BOAT" };
        let (act, ac) = if h.racing { ("RACING", gold()) } else { ("FREE ROAM", col(190, 220, 235, 0.8)) };
        let pw = (260.0 * s).max(pad * 2.0 + self.tw(mode, 17.0 * s, true) + 18.0 * s + self.tw(act, 12.0 * s, true));
        let rows = if h.show_o2 { 3 } else { 2 };
        let ph = (44.0 + rows as f32 * 24.0 + 8.0) * s;
        glass(px, py, pw, ph, 12.0 * s, s);
        self.txt(mode, px + pad, py + 26.0 * s, 17.0 * s, cyan(), true);
        self.txt_r(act, px + pw - pad, py + 26.0 * s, 12.0 * s, ac, true);
        let hc = if h.hull > 50.0 { success() } else if h.hull > 25.0 { gold() } else { danger() };
        let low_o2 = h.oxygen < 25.0;
        let mut bars = vec![("hull", h.hull, hc), ("bolt", h.boost, gold())];
        if h.show_o2 { bars.push(("o2", h.oxygen, if low_o2 && (t * 6.0).sin() > 0.0 { danger() } else { cyan() })); }
        for (i, (k, v, c)) in bars.iter().enumerate() {
            let y = py + (44.0 + i as f32 * 24.0) * s;
            icon(k, px + pad + 7.0 * s, y + 7.0 * s, 7.5 * s, *c);
            bar(px + 40.0 * s, y + 2.0 * s, pw - 40.0 * s - 56.0 * s, 10.0 * s, v / 100.0, *c);
            self.txt_r(&format!("{:.0}%", v.max(0.0)), px + pw - pad, y + 11.0 * s, 12.0 * s, WHITE, false);
        }
        let mut ly = py + ph + 10.0 * s; // next card goes here

        // race panel under the bars
        if let Some(r) = &h.race {
            let y = ly;
            let rh = 112.0 * s;
            glass(px, y, pw, rh, 12.0 * s, s);
            self.txt(&r.title.to_uppercase(), px + 14.0 * s, y + 24.0 * s, 15.0 * s, gold(), true);
            self.txt(&format_time(r.timer), px + 14.0 * s, y + 62.0 * s, 32.0 * s, WHITE, true);
            self.txt(&format!("CP {}/{}", r.cp.min(r.cp_total), r.cp_total), px + 14.0 * s, y + 96.0 * s, 14.0 * s, cyan(), true);
            self.txt(&format!("LAP {}/{}", r.lap.min(r.laps), r.laps), px + 90.0 * s, y + 96.0 * s, 14.0 * s, cyan(), true);
            if r.has_ai {
                let pc = if r.place == 1 { gold() } else { WHITE };
                self.txt_r(ordinal(r.place), px + pw - 14.0 * s, y + 62.0 * s, 30.0 * s, pc, true);
                self.txt_r("POSITION", px + pw - 14.0 * s, y + 96.0 * s, 11.0 * s, col(200, 225, 240, 0.7), true);
            }
            ly += rh + 10.0 * s;
        }

        // expedition goals: compact, translucent, below the left panels
        if !h.objectives.is_empty() {
            let n = h.objectives.len().min(5);
            let oh = (32.0 + n as f32 * 30.0) * s;
            rrect(px, ly, pw, oh, 12.0 * s, col(5, 28, 46, 0.5));
            rr_lines(px, ly, pw, oh, 12.0 * s, s.max(1.0), col(0, 229, 255, 0.15));
            self.txt("EXPEDITION GOALS", px + pad, ly + 21.0 * s, 11.0 * s, col(0, 229, 255, 0.85), true);
            for (i, (label, p, done)) in h.objectives.iter().take(n).enumerate() {
                let y = ly + (32.0 + i as f32 * 30.0) * s;
                let (tc, bc) = if *done { (col(150, 230, 195, 0.6), alpha(success(), 0.55)) } else { (col(225, 238, 245, 0.92), cyan()) };
                let (ix, iy) = (px + pad + 5.0 * s, y + 7.0 * s);
                if *done {
                    draw_circle(ix, iy, 6.0 * s, alpha(success(), 0.3));
                    draw_line(ix - 3.0 * s, iy, ix - 0.8 * s, iy + 2.6 * s, 1.8 * s, success());
                    draw_line(ix - 0.8 * s, iy + 2.6 * s, ix + 3.2 * s, iy - 2.8 * s, 1.8 * s, success());
                } else { draw_circle_lines(ix, iy, 5.0 * s, 1.3 * s, col(0, 229, 255, 0.7)); }
                let pct = if *done { String::new() } else { format!("{:.0}%", p.clamp(0.0, 1.0) * 100.0) };
                let lx = px + pad + 20.0 * s;
                let maxw = pw - pad - 20.0 * s - pad - self.tw("100%", 11.0 * s, false) - 6.0 * s;
                self.txt(&self.fit(label, 12.0 * s, maxw), lx, y + 11.0 * s, 12.0 * s, tc, false);
                self.txt_r(&pct, px + pw - pad, y + 11.0 * s, 11.0 * s, col(200, 225, 240, 0.7), false);
                bar(lx, y + 17.0 * s, pw - pad - 20.0 * s - pad, 4.0 * s, if *done { 1.0 } else { *p }, bc);
            }
        }

        // top-right: wallet + speed
        let (rw, rx) = (300.0 * s, sw - 316.0 * s);
        glass(rx, py, rw, 46.0 * s, 12.0 * s, s);
        for (i, (v, k)) in [(h.gold, "coin"), (h.crystals, "crystal"), (h.pearls, "pearl")].iter().enumerate() {
            let cx = rx + 16.0 * s + i as f32 * 98.0 * s;
            let cy = py + 23.0 * s;
            icon(k, cx + 7.0 * s, cy, 8.0 * s, WHITE);
            self.txt(&v.to_string(), cx + 21.0 * s, cy + 6.0 * s, 18.0 * s, WHITE, true);
        }
        let y2 = py + 54.0 * s;
        glass(rx, y2, rw, 64.0 * s, 12.0 * s, s);
        // speedometer: 270 degree arc that fills with speed, number inside
        let (gx, gy, gr) = (rx + 38.0 * s, y2 + 32.0 * s, 24.0 * s);
        let f = (h.speed_kts as f32 / 90.0).clamp(0.0, 1.0);
        arc(gx, gy, gr, 135.0, 405.0, 4.0 * s, col(255, 255, 255, 0.12));
        if f > 0.01 { arc(gx, gy, gr, 135.0, 135.0 + 270.0 * f, 4.0 * s, if f > 0.8 { gold() } else { cyan() }); }
        self.txt_c(&h.speed_kts.to_string(), gx, gy + 7.0 * s, 22.0 * s, WHITE, true);
        self.txt("KTS", rx + 76.0 * s, y2 + 37.0 * s, 14.0 * s, cyan(), true);
        if h.depth.abs() > 0.5 || h.under > 0.5 {
            let dt = format!("{:.0} m", h.depth.abs());
            icon("depth", rx + rw - 22.0 * s - self.tw(&dt, 18.0 * s, true) - 10.0 * s, y2 + 31.0 * s, 8.0 * s, cyan());
            self.txt_r(&dt, rx + rw - 16.0 * s, y2 + 37.0 * s, 18.0 * s, WHITE, true);
        }
        if h.combo > 1 {
            let s2 = format!("COMBO x{}", h.combo);
            let w = self.tw(&s2, 16.0 * s, true) + 28.0 * s;
            let y = y2 + 74.0 * s;
            rrect(rx + rw - w, y, w, 30.0 * s, 15.0 * s, alpha(gold(), 0.92));
            self.txt_c(&s2, rx + rw - w / 2.0, y + 21.0 * s, 16.0 * s, hex(0x2a1800), true);
        }

        // zone banner
        let cw = self.tw(h.clock, 12.0 * s, true) + 18.0 * s;
        let zw = self.tw(h.zone, 22.0 * s, true).max(cw) + 48.0 * s;
        glass(sw / 2.0 - zw / 2.0, py, zw, 54.0 * s, 14.0 * s, s);
        self.txt_c(h.zone, sw / 2.0, py + 26.0 * s, 22.0 * s, WHITE, true);
        icon("compass", sw / 2.0 - cw / 2.0 + 6.0 * s, py + 41.0 * s, 6.0 * s, cyan());
        self.txt(h.clock, sw / 2.0 - cw / 2.0 + 18.0 * s, py + 45.0 * s, 12.0 * s, cyan(), true);
        let mut ty = py + 66.0 * s;

        if h.shark_warning {
            let pulse = 0.55 + 0.45 * (t * 8.0).sin().abs();
            let msg = "SHARK NEARBY - STAY ALERT!";
            let w = self.tw(msg, 18.0 * s, true) + 44.0 * s;
            rrect(sw / 2.0 - w / 2.0, ty, w, 36.0 * s, 18.0 * s, alpha(col(120, 10, 30, 1.0), 0.55 + 0.35 * pulse));
            rr_lines(sw / 2.0 - w / 2.0, ty, w, 36.0 * s, 18.0 * s, 2.0 * s, alpha(danger(), pulse));
            self.txt_c(msg, sw / 2.0, ty + 25.0 * s, 18.0 * s, WHITE, true);
            ty += 46.0 * s;
        }
        // toasts: ease-out slide + fade in, fade out at the end
        for (text, age) in &h.toasts {
            let a = (age / 0.18).clamp(0.0, 1.0) * ((2.7 - age) / 0.5).clamp(0.0, 1.0);
            if a <= 0.0 { continue; }
            let e = 1.0 - (1.0 - (age / 0.3).clamp(0.0, 1.0)).powi(3);
            let slide = (1.0 - e) * -16.0 * s;
            let lo = text.to_lowercase();
            let ik = if lo.contains("gold") || lo.contains("coin") { "coin" } else if lo.contains("crystal") { "crystal" } else if lo.contains("pearl") { "pearl" }
                else if lo.contains("hull") || lo.contains("repair") { "hull" } else if lo.contains("turbo") || lo.contains("boost") { "bolt" }
                else if lo.contains("shield") { "shield" } else if lo.contains("magnet") { "magnet" } else if lo.contains("oxygen") || lo.contains("o2") { "o2" } else { "" };
            let iw = if ik.is_empty() { 0.0 } else { 22.0 * s };
            let w = self.tw(text, 16.0 * s, true) + 36.0 * s + iw;
            let (x, y) = (sw / 2.0 - w / 2.0, ty + slide);
            rrect(x, y, w, 34.0 * s, 17.0 * s, col(5, 28, 46, 0.78 * a));
            rr_lines(x, y, w, 34.0 * s, 17.0 * s, s.max(1.0), col(0, 229, 255, 0.4 * a));
            if !ik.is_empty() { icon(ik, x + 22.0 * s, y + 17.0 * s, 7.5 * s, fade_icon(a)); }
            self.txt(text, x + 18.0 * s + iw, y + 23.0 * s, 16.0 * s, alpha(WHITE, a), true);
            ty += 40.0 * s * (0.4 + 0.6 * e);
        }

        // centre prompt + countdown
        if let Some(p) = &h.prompt {
            let w = self.tw(p, 20.0 * s, true) + 48.0 * s;
            let y = sh * 0.72;
            glass(sw / 2.0 - w / 2.0, y, w, 44.0 * s, 22.0 * s, s);
            self.txt_c(p, sw / 2.0, y + 29.0 * s, 20.0 * s, WHITE, true);
        }
        if let Some(c) = h.countdown {
            let size = 170.0 * s;
            let c_col = if c.contains('G') { success() } else { gold() };
            self.txt_c(c, sw / 2.0 + 4.0 * s, sh * 0.42 + 4.0 * s, size, col(0, 0, 0, 0.45), true);
            self.txt_c(c, sw / 2.0, sh * 0.42, size, c_col, true);
        }

        for (i, (name, secs)) in h.buffs.iter().enumerate() {
            let label = format!("{} {:.0}s", name, secs);
            let w = self.tw(&label, 15.0 * s, true) + 50.0 * s;
            let y = sh - (16.0 + 36.0 * (i as f32 + 1.0)) * s;
            rrect(16.0 * s, y, w, 30.0 * s, 15.0 * s, col(5, 28, 46, 0.72));
            rr_lines(16.0 * s, y, w, 30.0 * s, 15.0 * s, s.max(1.0), alpha(gold(), 0.7));
            let k = match *name { "SHIELD" => "shield", "MAGNET" => "magnet", _ => "bolt" };
            icon(k, 34.0 * s, y + 15.0 * s, 8.0 * s, gold());
            self.txt(&label, 50.0 * s, y + 21.0 * s, 15.0 * s, gold(), true);
        }
        if let Some(f) = h.fps { self.txt_c(&format!("{} FPS", f), sw / 2.0, sh - 14.0 * s, 13.0 * s, col(255, 255, 255, 0.6), false); }

        self.minimap(h, s);
    }

    fn minimap(&self, h: &HudData, s: f32) {
        let m = 160.0 * s;
        let (x, y) = (screen_width() - 16.0 * s - m, screen_height() - 16.0 * s - m);
        let (cx, cy, k) = (x + m / 2.0, y + m / 2.0, 0.21 * s); // k: world unit -> screen px
        rrect(x, y, m, m, 14.0 * s, if h.map_player.y < -3.0 { hex(0x031d33) } else { hex(0x062b49) });
        let dpi = screen_dpi_scale();
        let clip = ((x + 2.0 * s) * dpi, (y + 2.0 * s) * dpi, (m - 4.0 * s) * dpi, (m - 4.0 * s) * dpi);
        unsafe { get_internal_gl().quad_gl.scissor(Some((clip.0 as i32, clip.1 as i32, clip.2 as i32, clip.3 as i32))); }
        for r in [28.0, 56.0] { draw_circle_lines(cx, cy, r * s, 1.0, col(0, 229, 255, 0.14)); }
        draw_line(cx - m / 2.0, cy, cx + m / 2.0, cy, 1.0, col(0, 229, 255, 0.07));
        draw_line(cx, cy - m / 2.0, cx, cy + m / 2.0, 1.0, col(0, 229, 255, 0.07));
        let p = h.map_player;
        for i in ISLANDS.iter() {
            let (dx, dz) = ((i.x - p.x) * k, (i.z - p.z) * k);
            if dx.hypot(dz) > 60.0 * s { continue; } // map render distance
            draw_circle(cx + dx, cy + dz, (i.r * k).max(3.0 * s), if i.rocky { hex(0x5c6b73) } else { hex(0xd8c28a) });
        }
        for d in &h.map_dots {
            let (dx, dz) = ((d.x - p.x) * k, (d.z - p.z) * k);
            if d.big {
                let lim = 72.0 * s;
                draw_circle(cx + dx.clamp(-lim, lim), cy + dz.clamp(-lim, lim), 4.5 * s, d.color);
            } else if dx.hypot(dz) <= 74.0 * s {
                draw_rectangle(cx + dx - 1.5 * s, cy + dz - 1.5 * s, 3.0 * s, 3.0 * s, d.color);
            }
        }
        // radar sweep: a fading wedge trailing a rotating line
        let ang = get_time() as f32 * 1.3;
        for j in 0..10 {
            let (a0, a1) = (ang - j as f32 * 0.07, ang - (j + 1) as f32 * 0.07);
            draw_triangle(vec2(cx, cy), vec2(cx + 90.0 * s * a0.cos(), cy + 90.0 * s * a0.sin()),
                vec2(cx + 90.0 * s * a1.cos(), cy + 90.0 * s * a1.sin()), col(0, 229, 255, 0.10 * (1.0 - j as f32 / 10.0)));
        }
        // player arrow, canvas-style rotate(-yaw)
        let (sn, cs) = (-h.map_yaw).sin_cos();
        let rot = |px: f32, py: f32| vec2(cx + (px * cs - py * sn) * s, cy + (px * sn + py * cs) * s);
        draw_triangle(rot(0.0, -7.0), rot(5.0, 5.0), rot(0.0, 2.5), WHITE);
        draw_triangle(rot(0.0, -7.0), rot(0.0, 2.5), rot(-5.0, 5.0), WHITE);
        unsafe { get_internal_gl().quad_gl.scissor(None); }
        draw_circle(cx, y + 14.0 * s, 8.5 * s, col(3, 20, 36, 0.85));
        draw_circle_lines(cx, y + 14.0 * s, 8.5 * s, 1.0, col(0, 229, 255, 0.5));
        self.txt_c("N", cx, y + 18.5 * s, 12.0 * s, col(255, 120, 130, 1.0), true);
        rr_lines(x, y, m, m, 14.0 * s, 1.5 * s, col(0, 229, 255, 0.45));
    }

    /// Truncate `s` with an ellipsis so it fits in `maxw` pixels.
    fn fit(&self, s: &str, size: f32, maxw: f32) -> String {
        if self.tw(s, size, false) <= maxw { return s.to_string(); }
        let mut t: String = s.to_string();
        while t.pop().is_some() { let c = format!("{}..", t.trim_end()); if self.tw(&c, size, false) <= maxw { return c; } }
        String::new()
    }

    /// Two-line-plus-stat garage row (upgrade or hull repair).
    fn garage_row(&self, it: &Item, r: &(f32, f32, f32, f32), s: f32) {
        let maxed = it.right == "MAX" || it.right == "INTACT";
        let a: f32 = if it.on || maxed { 1.0 } else { 0.6 };
        let x0 = r.0 + 46.0 * s;
        let right = r.0 + r.2 - 18.0 * s;
        let ic = if it.on { cyan() } else if maxed { success() } else { col(150, 175, 190, 1.0) };
        draw_circle(r.0 + 24.0 * s, r.1 + 22.0 * s, 15.0 * s, col(255, 255, 255, 0.07));
        icon(it.icon, r.0 + 24.0 * s, r.1 + 22.0 * s, 9.0 * s, alpha(ic, a));
        self.txt(&it.label, x0, r.1 + 25.0 * s, 18.0 * s, alpha(WHITE, a), true);
        let cc = if maxed { success() } else if it.on { gold() } else { alpha(danger(), 0.85) };
        self.txt_r(&it.right, right, r.1 + 25.0 * s, 17.0 * s, cc, true);
        self.txt(&it.sub, x0, r.1 + 43.0 * s, 12.0 * s, col(190, 215, 230, 0.75 * a), false);
        if let Some(lv) = it.pips {
            for k in 0..5 { rrect(right - (5.0 - k as f32) * 19.0 * s + 5.0 * s, r.1 + 33.0 * s, 14.0 * s, 8.0 * s, 3.0 * s, if (k as u8) < lv { alpha(cyan(), a) } else { col(255, 255, 255, 0.15) }); }
        }
        if let Some((lab, cur, nxt)) = &it.stat {
            self.txt(lab, x0, r.1 + 62.0 * s, 11.0 * s, col(160, 195, 215, 0.8 * a), true);
            let cx = x0 + 100.0 * s;
            self.txt(cur, cx, r.1 + 62.0 * s, 14.0 * s, alpha(WHITE, a), true);
            if nxt.is_empty() { self.txt("fully upgraded", cx + self.tw(cur, 14.0 * s, true) + 10.0 * s, r.1 + 62.0 * s, 12.0 * s, alpha(success(), 0.9), false); }
            else {
                let ax = cx + self.tw(cur, 14.0 * s, true) + 8.0 * s;
                draw_line(ax, r.1 + 57.0 * s, ax + 14.0 * s, r.1 + 57.0 * s, 1.6 * s, alpha(cyan(), 0.8 * a));
                draw_triangle(vec2(ax + 18.0 * s, r.1 + 57.0 * s), vec2(ax + 11.0 * s, r.1 + 53.0 * s), vec2(ax + 11.0 * s, r.1 + 61.0 * s), alpha(cyan(), 0.8 * a));
                self.txt(nxt, ax + 26.0 * s, r.1 + 62.0 * s, 14.0 * s, alpha(success(), a), true);
            }
        }
        if let Some(f) = it.frac {
            let hc = if f > 0.5 { success() } else if f > 0.25 { gold() } else { danger() };
            bar(x0, r.1 + 55.0 * s, 220.0 * s, 8.0 * s, f, alpha(hc, a));
            self.txt(&format!("{:.0}%", f * 100.0), x0 + 230.0 * s, r.1 + 63.0 * s, 12.0 * s, alpha(WHITE, a), true);
        }
    }

    fn items(&self, d: &UiData) -> Vec<Item> {
        let mut v = Vec::new();
        match self.screen {
            Screen::Menu => {
                v.push(item("Start Expedition", UiAction::Play));
                v.push(item("Garage / Upgrades", UiAction::Open(3)));
                v.push(item("Controls", UiAction::Open(1)));
                v.push(item("Settings", UiAction::Open(2)));
                v.push(item("Quit", UiAction::Quit));
            }
            Screen::Paused => {
                v.push(item("Resume", UiAction::Resume));
                v.push(item("Upgrades", UiAction::Open(3)));
                v.push(item("Controls", UiAction::Open(1)));
                v.push(item("Settings", UiAction::Open(2)));
                v.push(item("Restart Expedition", UiAction::Restart));
                v.push(item("Main Menu", UiAction::Open(0)));
            }
            Screen::Upgrades => {
                let cur = stats(&d.upgrades);
                for (i, (n, desc)) in UPGRADE_NAMES.iter().enumerate() {
                    let lv = d.upgrades[i];
                    let cost = upgrade_cost(lv);
                    let mut nu = d.upgrades; if lv < 5 { nu[i] += 1; }
                    let nx = stats(&nu);
                    let fmt = |s: &Stats| match i {
                        0 => format!("{:.0} kts", s.max_boat * 1.15), 1 => format!("{:.1} m/s2", s.accel),
                        2 => format!("{:.0} deg/s", s.turn.to_degrees()), 3 => format!("{:.0} s", 100.0 / s.o2_drain),
                        _ => format!("{:.0} kts", s.max_sub * 1.15),
                    };
                    let lab = ["TOP SPEED", "ACCELERATION", "TURN RATE", "DIVE TIME", "SUB SPEED"][i];
                    let mut it = item(n, UiAction::Buy(i));
                    it.sub = desc.to_string(); it.pips = Some(lv); it.tall = true;
                    it.icon = ["bolt", "bolt", "compass", "o2", "depth"][i];
                    it.stat = Some((lab.into(), fmt(&cur), if lv < 5 { fmt(&nx) } else { String::new() }));
                    it.on = lv < 5 && d.gold >= cost;
                    it.right = if lv >= 5 { "MAX".into() } else { format!("{} Gold", cost) };
                    v.push(it);
                }
                let mut r = item("Repair Hull", UiAction::RepairHull);
                r.sub = "Patch up the hull so you can take more hits".into(); r.icon = "hull"; r.frac = Some(d.hull / 100.0);
                r.right = if d.hull >= 99.5 { "INTACT".into() } else { "40 Gold".into() };
                r.on = d.gold >= 40 && d.hull < 99.5; r.tall = true;
                v.push(r);
                v.push(item("Back", UiAction::Back));
            }
            Screen::Controls => v.push(item("Back", UiAction::Back)),
            Screen::Settings => {
                for (i, n) in ["Graphics: Low", "Graphics: Medium", "Graphics: High"].iter().enumerate() {
                    let mut it = item(n, UiAction::SetQuality(i as u8)); it.mark = d.quality as usize == i; v.push(it);
                }
                let mut it = item("Draw Distance", UiAction::CycleDraw); it.right = ["Near", "Medium", "Far"][d.draw.min(2) as usize].into(); v.push(it);
                let on = |b: bool| if b { "ON" } else { "OFF" }.to_string();
                for (n, b, a) in [("Sound", d.sound, UiAction::ToggleSound), ("Camera Shake", d.shake, UiAction::ToggleShake),
                    ("Fullscreen", d.fullscreen, UiAction::ToggleFullscreen), ("Show FPS", d.show_fps, UiAction::ToggleFps)] {
                    let mut it = item(n, a); it.right = on(b); it.mark = b; v.push(it);
                }
                v.push(item("Back", UiAction::Back));
            }
            Screen::RaceDone => {
                v.push(item("Race Again", UiAction::RaceAgain));
                v.push(item("Continue Exploring", UiAction::ContinueExploring));
            }
            Screen::Playing => {}
        }
        v
    }

    pub fn run(&mut self, d: &UiData) -> UiAction {
        let (sw, sh, s) = (screen_width(), screen_height(), self.sc());
        if self.last_screen != Some(self.screen) {
            if matches!(self.screen, Screen::Menu | Screen::Paused) { self.prev = self.screen; }
            self.sel = 0; self.last_screen = Some(self.screen);
        }
        let items = self.items(d);
        let scr = self.screen;
        let (title, header_h, body_h, cw) = match scr {
            Screen::Menu => ("AQUASHIFT", 150.0, 0.0, 440.0),
            Screen::Paused => ("PAUSED", 70.0, 0.0, 440.0),
            Screen::Upgrades => ("GARAGE & UPGRADES", 70.0, 30.0, 640.0),
            Screen::Controls => ("CONTROLS", 70.0, 17.0 * 26.0 + 10.0, 520.0),
            Screen::Settings => ("SETTINGS", 70.0, 0.0, 440.0),
            Screen::RaceDone => ("RACE COMPLETE", 70.0, 200.0, 440.0),
            Screen::Playing => return UiAction::None,
        };
        let row_h = |it: &Item| if it.tall { 76.0 } else { 46.0 };
        let rows_h: f32 = items.iter().map(|i| row_h(i)).sum();
        let (cw, ch) = (cw * s, (header_h + body_h + rows_h + 36.0) * s);
        let (cx, cy) = ((sw - cw) / 2.0, ((sh - ch) / 2.0).max(8.0));
        let mut y = cy + (header_h + body_h + 8.0) * s;
        let rects: Vec<(f32, f32, f32, f32)> = items.iter().map(|i| { let r = (cx + 20.0 * s, y, cw - 40.0 * s, (row_h(i) - 6.0) * s); y += row_h(i) * s; r }).collect();

        // input
        let n = items.len();
        let m = Vec2::from(mouse_position());
        let mut act = UiAction::None;
        if is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S) { self.sel = (self.sel + 1) % n; }
        if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W) { self.sel = (self.sel + n - 1) % n; }
        if m != self.last_mouse {
            for (i, r) in rects.iter().enumerate() { if m.x >= r.0 && m.x <= r.0 + r.2 && m.y >= r.1 && m.y <= r.1 + r.3 { self.sel = i; } }
            self.last_mouse = m;
        }
        self.sel = self.sel.min(n - 1);
        let r = rects[self.sel];
        let clicked = is_mouse_button_pressed(MouseButton::Left) && m.x >= r.0 && m.x <= r.0 + r.2 && m.y >= r.1 && m.y <= r.1 + r.3;
        if clicked || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) || is_key_pressed(KeyCode::Space) {
            if items[self.sel].on { act = items[self.sel].act; }
        }
        let esc_guard = std::mem::take(&mut self.esc_guard);
        if is_key_pressed(KeyCode::Escape) && !esc_guard {
            act = match scr { Screen::Paused => UiAction::Resume, Screen::Menu => UiAction::None, Screen::RaceDone => UiAction::ContinueExploring, _ => UiAction::Back };
        }

        // draw
        draw_rectangle(0.0, 0.0, sw, sh, col(2, 14, 26, if scr == Screen::Menu { 0.72 } else { 0.6 }));
        glass(cx, cy, cw, ch, 20.0 * s, s);
        if scr == Screen::Menu {
            self.txt_c("AQUASHIFT", sw / 2.0 + 3.0 * s, cy + 78.0 * s + 3.0 * s, 62.0 * s, col(0, 90, 120, 0.6), true);
            self.txt_c("AQUASHIFT", sw / 2.0, cy + 78.0 * s, 62.0 * s, cyan(), true);
            self.txt_c("BOAT  /  SUBMARINE  OPEN-WORLD EXPEDITION", sw / 2.0, cy + 112.0 * s, 13.0 * s, col(200, 225, 240, 0.75), true);
        } else {
            self.txt_c(title, sw / 2.0, cy + 46.0 * s, 28.0 * s, cyan(), true);
        }
        let by = cy + (header_h + 6.0) * s;
        match scr {
            Screen::Upgrades => self.txt_c(&format!("Balance: {} Gold", d.gold), sw / 2.0, by + 16.0 * s, 17.0 * s, gold(), true),
            Screen::Controls => {
                let keys = [("W / S", "Gas / reverse"), ("A / D", "Steer"), ("Space", "Dive / surface"), ("Shift", "Turbo"),
                    ("Q / E or Up / Down", "Adjust depth"), ("R", "Start nearby race"), ("V", "Rival difficulty"), ("X", "Sonar sweep"), ("U or B", "Open garage / shop"),
                    ("Click / G", "Harpoon shark or fish"), ("Drag LMB", "Orbit camera"), ("Esc", "Pause"), ("M", "Mute"), ("N", "Day / night"), ("F", "Toggle FPS"), ("F11", "Fullscreen"), ("Tab", "Quit race")];
                for (i, (k, a)) in keys.iter().enumerate() {
                    let yy = by + (22.0 + i as f32 * 26.0) * s;
                    self.txt(k, cx + 40.0 * s, yy, 16.0 * s, gold(), true);
                    self.txt(a, cx + 250.0 * s, yy, 16.0 * s, WHITE, false);
                }
            }
            Screen::RaceDone => if let Some(rd) = &d.race_done {
                self.txt_c(&rd.name.to_uppercase(), sw / 2.0, by + 22.0 * s, 20.0 * s, gold(), true);
                let (mc, ml) = if !rd.has_ai { (cyan(), "FINISHED") } else { match rd.place { 1 => (gold(), "GOLD"), 2 => (hex(0xc0c8d0), "SILVER"), 3 => (hex(0xcd7f32), "BRONZE"), _ => (hex(0x5c6b73), "FINISHED") } };
                draw_circle(sw / 2.0, by + 62.0 * s, 24.0 * s, mc);
                draw_circle_lines(sw / 2.0, by + 62.0 * s, 24.0 * s, 2.0 * s, WHITE);
                if rd.has_ai { self.txt_c(&rd.place.to_string(), sw / 2.0, by + 72.0 * s, 28.0 * s, hex(0x1a1a1a), true); }
                self.txt_c(ml, sw / 2.0, by + 104.0 * s, 14.0 * s, mc, true);
                let rows = [("TIME", format_time(rd.time), WHITE),
                    ("BEST", if rd.best > 0.0 && rd.best < 1e8 { format_time(rd.best) } else { "--".into() }, if rd.new_best { success() } else { WHITE }),
                    ("REWARD", format!("+{} Gold", rd.reward), gold())];
                for (i, (l, v, c)) in rows.iter().enumerate() {
                    let yy = by + (130.0 + i as f32 * 24.0) * s;
                    self.txt(l, cx + 90.0 * s, yy, 15.0 * s, col(200, 225, 240, 0.8), true);
                    self.txt_r(v, cx + cw - 90.0 * s, yy, 17.0 * s, *c, true);
                }
                if rd.new_best { self.txt("NEW BEST!", cx + 160.0 * s, by + 154.0 * s, 13.0 * s, success(), true); }
            },
            _ => {}
        }
        for (i, (it, r)) in items.iter().zip(&rects).enumerate() {
            let hot = i == self.sel;
            rrect(r.0, r.1, r.2, r.3, 12.0 * s, if hot { col(0, 229, 255, 0.22) } else { col(255, 255, 255, 0.06) });
            rr_lines(r.0, r.1, r.2, r.3, 12.0 * s, s.max(1.0), if hot { cyan() } else { col(0, 229, 255, 0.15) });
            if it.tall { self.garage_row(it, r, s); continue; }
            let base: f32 = if it.on { 1.0 } else { 0.45 };
            let ty = r.1 + r.3 / 2.0 + 6.0 * s;
            let lc = if it.mark && it.right.is_empty() { cyan() } else { alpha(WHITE, base) };
            let label = if it.mark && it.right.is_empty() { format!("{}  \u{25cf}", it.label) } else { it.label.clone() };
            self.txt(&label, r.0 + 18.0 * s, ty, 18.0 * s, lc, true);
            if !it.right.is_empty() {
                self.txt_r(&it.right, r.0 + r.2 - 18.0 * s, ty, 17.0 * s, if it.mark { success() } else { col(200, 215, 225, 0.8) }, true);
            }
        }

        // navigation handled here too
        match act {
            UiAction::Open(n) => {
                if matches!(scr, Screen::Menu | Screen::Paused) { self.prev = scr; }
                self.screen = match n { 1 => Screen::Controls, 2 => Screen::Settings, 3 => Screen::Upgrades, _ => Screen::Menu };
            }
            UiAction::Back => if matches!(scr, Screen::Controls | Screen::Settings | Screen::Upgrades) { self.screen = self.prev; },
            _ => {}
        }
        act
    }
}
