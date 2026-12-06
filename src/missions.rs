//! Rolling expedition goals: three active at a time, replaced (and harder) when completed.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metric { Coins, Depth, Crystals, Speed, Pearls, Chests, RaceWins, Dives }

// (metric, label with {}, base target, growth per tier, cap, reward)
const TEMPLATES: [(Metric, &str, f32, f32, f32, i32); 8] = [
    (Metric::Coins, "Collect {} gold coins", 8.0, 4.0, 40.0, 60),
    (Metric::Depth, "Dive deeper than {} m", 20.0, 6.0, 42.0, 80),
    (Metric::Crystals, "Gather {} energy crystals", 3.0, 2.0, 14.0, 90),
    (Metric::Speed, "Reach {} knots", 40.0, 6.0, 70.0, 70),
    (Metric::Pearls, "Find {} glowing pearls", 1.0, 1.0, 6.0, 120),
    (Metric::Chests, "Open {} treasure chests", 1.0, 1.0, 5.0, 150),
    (Metric::RaceWins, "Win {} race", 1.0, 0.0, 1.0, 200),
    (Metric::Dives, "Dive {} times", 2.0, 1.0, 8.0, 50),
];

struct Goal { tpl: usize, target: f32, progress: f32, done: bool }

pub struct Missions { goals: Vec<Goal>, next: usize, pub completed: u32 }

impl Missions {
    pub fn new() -> Self {
        let mut m = Missions { goals: Vec::new(), next: 0, completed: 0 };
        for _ in 0..3 { m.spawn(); }
        m
    }

    /// Resume at a saved tier: the three goals that were active reappear (progress restarts).
    pub fn resume(next: usize) -> Self {
        let mut m = Missions { goals: Vec::new(), next: next.saturating_sub(3), completed: 0 };
        for _ in 0..3 { m.spawn(); }
        m
    }
    pub fn next_index(&self) -> usize { self.next }

    fn spawn(&mut self) {
        let tpl = self.next % TEMPLATES.len();
        let tier = (self.next / TEMPLATES.len()) as f32;
        let (_, _, base, step, cap, _) = TEMPLATES[tpl];
        self.goals.push(Goal { tpl, target: (base + step * tier).min(cap).round(), progress: 0.0, done: false });
        self.next += 1;
    }

    /// Add to a cumulative metric (coins, crystals, ...).
    pub fn add(&mut self, m: Metric, n: f32) {
        for g in self.goals.iter_mut().filter(|g| TEMPLATES[g.tpl].0 == m && !g.done) { g.progress += n; }
    }

    /// Record an instantaneous value (depth, speed): progress is the best value seen.
    pub fn best(&mut self, m: Metric, v: f32) {
        for g in self.goals.iter_mut().filter(|g| TEMPLATES[g.tpl].0 == m && !g.done) { g.progress = g.progress.max(v); }
    }

    /// Finish goals that reached their target; returns (label, reward) for each. Completed goals are
    /// replaced by the next template after `retire()` so the HUD can show the check mark briefly.
    pub fn update(&mut self) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        for g in self.goals.iter_mut().filter(|g| !g.done && g.progress >= g.target) {
            g.done = true;
            out.push((Self::label(g), TEMPLATES[g.tpl].5));
        }
        self.completed += out.len() as u32;
        out
    }

    /// Replace finished goals with fresh ones (call a couple of seconds after they complete).
    pub fn retire(&mut self) {
        let n = self.goals.iter().filter(|g| g.done).count();
        self.goals.retain(|g| !g.done);
        for _ in 0..n { self.spawn(); }
    }

    pub fn any_done(&self) -> bool { self.goals.iter().any(|g| g.done) }

    fn label(g: &Goal) -> String { TEMPLATES[g.tpl].1.replace("{}", &format!("{}", g.target as i32)) }

    pub fn view(&self) -> Vec<(String, f32, bool)> {
        self.goals.iter().map(|g| (Self::label(g), (g.progress / g.target).clamp(0.0, 1.0), g.done)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_reward_and_replace() {
        let mut m = Missions::new();
        assert_eq!(m.view().len(), 3);
        m.add(Metric::Coins, 8.0);
        let done = m.update();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].1, 60);
        assert!(m.update().is_empty()); // no double reward
        m.retire();
        let v = m.view();
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|g| !g.2));
    }
    #[test]
    fn best_value_metrics_and_tier_growth() {
        let mut m = Missions::new();
        m.best(Metric::Depth, 25.0);
        assert_eq!(m.update().len(), 1);
        let mut later = Missions::new();
        later.next = TEMPLATES.len(); // tier 1
        later.goals.clear();
        later.spawn();
        assert_eq!(later.view()[0].0, "Collect 12 gold coins");
    }
}
