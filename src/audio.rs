//! Procedurally synthesised sound (no asset files): WAV bytes generated in memory.
use macroquad::audio::{load_sound_from_bytes, play_sound, play_sound_once, set_sound_volume, PlaySoundParams, Sound};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sfx {
    Coin, Crystal, Pearl, Chest, PowerUp, Collision, Dive, Surface, Sonar, CountBeep, CountGo, Splash, Shark,
}

const SR: u32 = 44100;
const MASTER: f32 = 0.35;
const LOOP_SECS: u32 = 2; // every loop tone is a multiple of 0.5 Hz -> whole periods in 2 s

#[derive(Clone, Copy)]
enum Wave { Sine, Tri, Saw, Square }

fn wave(w: Wave, ph: f32) -> f32 {
    let p = ph - ph.floor();
    match w {
        Wave::Sine => (p * TAU).sin(),
        Wave::Tri => 4.0 * (p - 0.5).abs() - 1.0,
        Wave::Saw => 2.0 * p - 1.0,
        Wave::Square => if p < 0.5 { 1.0 } else { -1.0 },
    }
}

/// Tiny deterministic white noise (xorshift) in -1..1.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// RBJ biquad (lowpass or bandpass), Q fixed at 1 for band-pass, 0.707 for low-pass.
struct Biquad { b: [f32; 3], a: [f32; 2], z: [f32; 2] }
impl Biquad {
    fn new(band: bool, f: f32) -> Biquad {
        let w = TAU * f.clamp(20.0, 20000.0) / SR as f32;
        let (s, c) = w.sin_cos();
        let q = if band { 1.0 } else { 0.707 };
        let al = s / (2.0 * q);
        let a0 = 1.0 + al;
        let b = if band { [al, 0.0, -al] } else { [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0] };
        Biquad { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [-2.0 * c / a0, (1.0 - al) / a0], z: [0.0; 2] }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// 16-bit mono PCM WAV from float samples (clamped to -1..1).
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let n = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + n as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&SR.to_le_bytes());
    v.extend_from_slice(&(SR * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&n.to_le_bytes());
    for s in samples {
        let s = if s.is_finite() { *s } else { 0.0 };
        v.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    v
}

/// Add a pitched tone (exponential freq sweep + exponential decay like WebAudio playTone).
fn tone(buf: &mut Vec<f32>, at: f32, f0: f32, f1: f32, dur: f32, w: Wave, vol: f32) {
    let start = (at * SR as f32) as usize;
    let n = (dur * SR as f32) as usize;
    if buf.len() < start + n { buf.resize(start + n, 0.0); }
    let mut ph = 0.0;
    for i in 0..n {
        let t = i as f32 / n as f32;
        ph += f0 * (f1.max(20.0) / f0).powf(t) / SR as f32;
        let env = vol * (0.001f32 / vol).powf(t);
        let fade_in = (i as f32 / 100.0).min(1.0); // de-click
        buf[start + i] += wave(w, ph) * env * fade_in;
    }
}

/// Add band-passed noise with exponential decay.
fn noise(buf: &mut Vec<f32>, at: f32, dur: f32, cutoff: f32, vol: f32, seed: u32) {
    let start = (at * SR as f32) as usize;
    let n = (dur * SR as f32) as usize;
    if buf.len() < start + n { buf.resize(start + n, 0.0); }
    let (mut r, mut f) = (Rng(seed), Biquad::new(true, cutoff));
    for i in 0..n {
        let t = i as f32 / n as f32;
        buf[start + i] += f.tick(r.next()) * 2.0 * vol * (0.001f32 / vol).powf(t);
    }
}

/// Render one effect to WAV bytes.
pub fn render_sfx(s: Sfx) -> Vec<u8> {
    use Wave::*;
    let mut b: Vec<f32> = Vec::new();
    match s {
        Sfx::Coin => tone(&mut b, 0.0, 880.0, 1320.0, 0.14, Tri, 0.18),
        Sfx::Crystal | Sfx::Pearl => tone(&mut b, 0.0, 680.0, 1180.0, 0.22, Sine, 0.22),
        Sfx::Chest => {
            tone(&mut b, 0.0, 523.0, 523.0, 0.12, Tri, 0.25);
            tone(&mut b, 0.075, 659.0, 659.0, 0.12, Tri, 0.25);
            tone(&mut b, 0.15, 784.0, 1046.0, 0.25, Sine, 0.28);
        }
        Sfx::PowerUp => {
            tone(&mut b, 0.0, 360.0, 720.0, 0.16, Saw, 0.16);
            tone(&mut b, 0.09, 540.0, 1080.0, 0.22, Sine, 0.2);
        }
        Sfx::Collision => { tone(&mut b, 0.0, 130.0, 42.0, 0.24, Square, 0.28); noise(&mut b, 0.0, 0.22, 340.0, 0.24, 11); }
        Sfx::Dive => { tone(&mut b, 0.0, 460.0, 110.0, 0.85, Saw, 0.22); noise(&mut b, 0.0, 0.65, 420.0, 0.26, 12); }
        Sfx::Surface => { tone(&mut b, 0.0, 130.0, 560.0, 0.75, Saw, 0.22); noise(&mut b, 0.0, 0.55, 1100.0, 0.28, 13); }
        Sfx::Sonar => {
            tone(&mut b, 0.0, 1480.0, 1460.0, 0.55, Sine, 0.24);
            tone(&mut b, 0.24, 1480.0, 1450.0, 0.45, Sine, 0.1);
        }
        Sfx::CountBeep => tone(&mut b, 0.0, 520.0, 520.0, 0.16, Tri, 0.26),
        Sfx::CountGo => tone(&mut b, 0.0, 980.0, 1240.0, 0.35, Tri, 0.26),
        Sfx::Splash => noise(&mut b, 0.0, 0.45, 900.0, 0.3, 14),
        Sfx::Shark => { // low ominous minor-second sting
            tone(&mut b, 0.0, 82.0, 80.0, 0.7, Saw, 0.2);
            tone(&mut b, 0.45, 77.0, 72.0, 1.1, Saw, 0.24);
            tone(&mut b, 0.45, 116.0, 110.0, 1.1, Sine, 0.12);
        }
    }
    for x in b.iter_mut() { *x *= MASTER; }
    wav_bytes(&b)
}

/// Round to a multiple of 0.5 Hz so it fits a whole number of periods in the loop.
fn q(f: f32) -> f32 { (f * 2.0).round().max(1.0) / 2.0 }

/// Seamless engine loop (saw + triangle at 1.98x through lowpass), normalised to ~0.9 peak.
/// `s` = speed 0..1.3, `under` 1.0 for the muffled/underwater variant.
pub fn render_engine_loop(s: f32, under: f32) -> Vec<u8> {
    let n = (SR * LOOP_SECS) as usize;
    let lerp = |a: f32, b: f32| a + (b - a) * under;
    let base = q(lerp(48.0 + s * 95.0, 36.0 + s * 48.0));
    let cutoff = lerp(240.0 + s * 680.0, 115.0 + s * 130.0);
    let (f1, f2) = (base, q(base * 1.98));
    let mut f = Biquad::new(false, cutoff);
    let mut out = vec![0.0; n];
    for pass in 0..2 { // second pass starts with warmed-up filter state -> no seam
        for i in 0..n {
            let t = i as f32 / SR as f32;
            let y = f.tick(wave(Wave::Saw, f1 * t) * 0.5 + wave(Wave::Tri, f2 * t) * 0.5);
            if pass == 1 { out[i] = y; }
        }
    }
    normalise(&mut out);
    wav_bytes(&out)
}

/// Seamless filtered-noise ocean loop at the given lowpass cutoff.
pub fn render_ocean_loop(cutoff: f32) -> Vec<u8> {
    let n = (SR * LOOP_SECS) as usize;
    let mut r = Rng(0x9e3779b9);
    let raw: Vec<f32> = (0..n).map(|_| r.next()).collect();
    let mut f = Biquad::new(false, cutoff);
    let mut out = vec![0.0; n];
    for pass in 0..2 {
        for i in 0..n {
            let y = f.tick(raw[i]);
            if pass == 1 { out[i] = y; }
        }
    }
    normalise(&mut out);
    wav_bytes(&out)
}

/// High thin whine for boost (two sines, whole periods in the loop).
pub fn render_whine_loop() -> Vec<u8> {
    let n = (SR * LOOP_SECS) as usize;
    let out: Vec<f32> = (0..n).map(|i| {
        let t = i as f32 / SR as f32;
        0.6 * (TAU * 620.0 * t).sin() + 0.3 * (TAU * 931.0 * t).sin() + 0.1 * (TAU * 1240.0 * t).sin()
    }).collect();
    wav_bytes(&out.iter().map(|x| x * 0.9).collect::<Vec<_>>())
}

fn normalise(v: &mut [f32]) {
    let m = v.iter().fold(1e-6f32, |a, x| a.max(x.abs()));
    for x in v.iter_mut() { *x *= 0.9 / m; }
}

const SFX: [Sfx; 13] = [Sfx::Coin, Sfx::Crystal, Sfx::Pearl, Sfx::Chest, Sfx::PowerUp, Sfx::Collision, Sfx::Dive,
    Sfx::Surface, Sfx::Sonar, Sfx::CountBeep, Sfx::CountGo, Sfx::Splash, Sfx::Shark];

/// Loops: engine idle/cruise/full, muffled engine, ocean, muffled ocean, whine.
struct Loops { eng: [Sound; 3], eng_muf: Sound, ocean: Sound, ocean_muf: Sound, whine: Sound }
impl Loops {
    fn all(&self) -> [&Sound; 7] { [&self.eng[0], &self.eng[1], &self.eng[2], &self.eng_muf, &self.ocean, &self.ocean_muf, &self.whine] }
}

pub struct Audio { sfx: Vec<(Sfx, Sound)>, loops: Option<Loops>, on: bool }

async fn load(b: Vec<u8>) -> Option<Sound> { load_sound_from_bytes(&b).await.ok() }

async fn build() -> Option<(Vec<(Sfx, Sound)>, Loops)> {
    let mut sfx = Vec::new();
    for s in SFX { sfx.push((s, load(render_sfx(s)).await?)); }
    let loops = Loops {
        eng: [load(render_engine_loop(0.0, 0.0)).await?, load(render_engine_loop(0.65, 0.0)).await?, load(render_engine_loop(1.3, 0.0)).await?],
        eng_muf: load(render_engine_loop(0.65, 1.0)).await?,
        ocean: load(render_ocean_loop(700.0)).await?,
        ocean_muf: load(render_ocean_loop(175.0)).await?,
        whine: load(render_whine_loop()).await?,
    };
    for s in loops.all() { play_sound(s, PlaySoundParams { looped: true, volume: 0.0 }); }
    Some((sfx, loops))
}

impl Audio {
    /// Synthesise every effect (sines/noise/envelopes) and the looping engine+water bed.
    pub async fn new() -> Audio {
        match build().await {
            Some((sfx, loops)) => Audio { sfx, loops: Some(loops), on: true },
            None => Audio { sfx: Vec::new(), loops: None, on: true },
        }
    }
    pub fn play(&self, s: Sfx) {
        if !self.on { return; }
        if let Some((_, snd)) = self.sfx.iter().find(|(k, _)| *k == s) { play_sound_once(snd); }
    }
    /// Call every frame. `speed_norm` 0..~1.3, `under` 0..1 (muffle / pitch down), `boost` adds whine,
    /// `silent` mutes the engine (menu / pause). Drive loop volume+pitch from these (set_sound_volume).
    pub fn update_engine(&mut self, speed_norm: f32, under: f32, boost: bool, silent: bool) {
        let Some(l) = &self.loops else { return };
        if silent || !self.on {
            for s in l.all() { set_sound_volume(s, 0.0); }
            return;
        }
        let s = speed_norm.abs().clamp(0.0, 1.6);
        let u = under.clamp(0.0, 1.0);
        // triangular crossfade between idle (0), cruise (0.65), full (1.3)
        let w = [(1.0 - s / 0.65).clamp(0.0, 1.0), 1.0 - ((s - 0.65) / 0.65).abs().min(1.0), ((s - 0.65) / 0.65).clamp(0.0, 1.0)];
        let eng_vol = (0.06 + s * 0.14) * MASTER * 2.2;
        for i in 0..3 { set_sound_volume(&l.eng[i], w[i] * eng_vol * (1.0 - u)); }
        set_sound_volume(&l.eng_muf, eng_vol * u);
        let amb = (0.08 + s * 0.06) * (1.0 - u) + 0.14 * u;
        set_sound_volume(&l.ocean, amb * MASTER * 2.5 * (1.0 - u));
        set_sound_volume(&l.ocean_muf, amb * MASTER * 2.5 * u);
        set_sound_volume(&l.whine, if boost { 0.05 * (0.5 + s.min(1.0) * 0.5) * (1.0 - 0.6 * u) } else { 0.0 });
    }
    pub fn set_enabled(&mut self, on: bool) {
        self.on = on;
        if !on { if let Some(l) = &self.loops { for s in l.all() { set_sound_volume(s, 0.0); } } }
    }
    pub fn enabled(&self) -> bool { self.on }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(w: &[u8]) -> Vec<i16> {
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        let data = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data);
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, 36 + data);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), SR);
        w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }

    #[test]
    fn sfx_valid_and_audible() {
        for s in SFX {
            let p = check(&render_sfx(s));
            assert!(p.len() > 2000 && p.iter().any(|x| x.abs() > 500), "{s:?}");
        }
    }

    #[test]
    fn loops_valid_and_seamless() {
        let n = (SR * LOOP_SECS) as usize;
        for w in [render_engine_loop(0.0, 0.0), render_engine_loop(1.3, 1.0), render_ocean_loop(175.0), render_whine_loop()] {
            let p = check(&w);
            assert_eq!(p.len(), n);
            // seam step is comparable to a typical neighbouring step (no click)
            let step = (p[0] as i32 - p[n - 1] as i32).abs();
            let typ = p.windows(2).map(|x| (x[0] as i32 - x[1] as i32).abs()).max().unwrap();
            assert!(step <= typ.max(1) * 2, "seam {step} vs {typ}");
        }
    }
}
