//! Tiny key=value save file (aquashift_save.txt in the working directory). No serde needed.
use crate::common::Upgrades;

pub struct Save {
    pub gold: i32, pub crystals: i32, pub pearls: i32, pub upgrades: Upgrades, pub bests: [f32; 4],
    pub sound: bool, pub shake: bool, pub quality: u8, pub fullscreen: bool, pub show_fps: bool,
    pub difficulty: u8, pub draw: u8, pub mission_next: usize, // rival difficulty, draw distance (0..2), next mission template
    pub hunt: u8, pub slain: bool, // map fragments found (bits), Leviathan killed
}

const FILE: &str = "aquashift_save.txt";

impl Save {
    fn default() -> Save {
        Save { gold: 0, crystals: 0, pearls: 0, upgrades: [1; 5], bests: [0.0; 4], sound: true, shake: true, quality: 1, fullscreen: false, show_fps: false, difficulty: 1, draw: 1, mission_next: 3, hunt: 0, slain: false }
    }

    pub fn load() -> Save {
        let mut s = Save::default();
        let Ok(text) = std::fs::read_to_string(FILE) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let nums = || v.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect::<Vec<_>>();
            match k {
                "gold" => s.gold = v.parse().unwrap_or(0),
                "crystals" => s.crystals = v.parse().unwrap_or(0),
                "pearls" => s.pearls = v.parse().unwrap_or(0),
                "upgrades" => for (i, n) in nums().iter().take(5).enumerate() { s.upgrades[i] = (*n as u8).clamp(1, 5); },
                "bests" => for (i, n) in nums().iter().take(4).enumerate() { s.bests[i] = n.max(0.0); },
                "sound" => s.sound = v == "1",
                "shake" => s.shake = v == "1",
                "quality" => s.quality = v.parse::<u8>().unwrap_or(1).min(2),
                "fullscreen" => s.fullscreen = v == "1",
                "fps" => s.show_fps = v == "1",
                "difficulty" => s.difficulty = v.parse::<u8>().unwrap_or(1).min(2),
                "draw" => s.draw = v.parse::<u8>().unwrap_or(1).min(2),
                "mission_next" => s.mission_next = v.parse().unwrap_or(3),
                "hunt" => s.hunt = v.parse().unwrap_or(0),
                "slain" => s.slain = v == "1",
                _ => {}
            }
        }
        s
    }

    pub fn write(&self) {
        let j = |a: &[String]| a.join(",");
        let text = format!(
            "gold={}\ncrystals={}\npearls={}\nupgrades={}\nbests={}\nsound={}\nshake={}\nquality={}\nfullscreen={}\nfps={}\ndifficulty={}\ndraw={}\nmission_next={}\nhunt={}\nslain={}\n",
            self.gold, self.crystals, self.pearls,
            j(&self.upgrades.iter().map(|x| x.to_string()).collect::<Vec<_>>()),
            j(&self.bests.iter().map(|x| x.to_string()).collect::<Vec<_>>()),
            self.sound as u8, self.shake as u8, self.quality, self.fullscreen as u8, self.show_fps as u8, self.difficulty, self.draw, self.mission_next, self.hunt, self.slain as u8);
        let _ = std::fs::write(FILE, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_is_sane() { let s = Save::default(); assert_eq!(s.upgrades, [1; 5]); assert!(s.sound); assert_eq!((s.difficulty, s.draw), (1, 1)); }
}
