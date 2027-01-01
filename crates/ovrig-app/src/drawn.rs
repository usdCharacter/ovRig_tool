//! What is drawn after a press, for a script: when the meshes last moved,
//! and whether any frame showed them as they never should have been.
//!
//! An act shows the meshes as they were, then as they are to be. A frame in
//! between that has them any other way is a wrong picture, however short.

use std::sync::Arc;

/// World points of every mesh drawn, xyz after xyz.
pub type Meshes = Vec<Arc<Vec<f32>>>;

/// Points this far apart are in one place.
const NEAR: f32 = 1e-3;
/// How many pictures of the meshes a lap keeps to compare.
const KEPT: usize = 64;

/// The meshes a script has seen since its last `lap`.
#[derive(Debug, Default)]
pub struct Drawn {
    now: Meshes,
    /// Those of the lap's start and of each `keep drawn` in it.
    right: Vec<Meshes>,
    /// Each time they were others: when, and how.
    seen: Vec<(f64, Meshes)>,
    unkept: usize,
    pressed: Option<f64>,
    /// When the window last showed something else.
    changed: f64,
}

impl Drawn {
    /// A press, a key or a command, or it was let go of.
    pub fn act(&mut self, now: f64) {
        self.pressed = Some(now);
    }

    /// A frame is on screen: the meshes in it, and whether it showed
    /// anything else than the last.
    pub fn frame(&mut self, end: f64, changed: bool, meshes: Meshes) {
        if changed {
            self.changed = end;
        }
        if apart(&self.now, &meshes) > 0.0 {
            match self.seen.len() < KEPT {
                true => self.seen.push((end, meshes.clone())),
                false => self.unkept += 1,
            }
        }
        self.now = meshes;
    }

    /// What is drawn now is right too.
    pub fn keep(&mut self) {
        self.right.push(self.now.clone());
    }

    /// Begins a lap with what is drawn now.
    pub fn lap(&mut self) {
        self.right = vec![self.now.clone()];
        self.seen.clear();
        self.unkept = 0;
    }

    /// From the last press to the last frame that moved a mesh, and to the
    /// last that changed anything, in milliseconds.
    fn rested(&self) -> Option<(f64, f64)> {
        let pressed = self.pressed?;
        let since = |at: f64| (at - pressed).max(0.0) * 1e3;
        let moved = self.seen.last().map_or(0.0, |(at, _)| since(*at));
        Some((moved, since(self.changed)))
    }

    /// What `drawn` prints.
    pub fn line(&self) -> String {
        match self.rested() {
            Some((moved, changed)) => format!(
                "the meshes last moved after {moved:.2} ms, in {} steps, and the window changed until {changed:.2} ms",
                self.seen.len() + self.unkept
            ),
            None => "nothing was pressed".into(),
        }
    }

    /// Whether the last frame that moved a mesh came in `below`.
    pub fn check_rest(&self, below: f64) -> Result<String, String> {
        match self.rested() {
            Some((moved, _)) if moved <= below => Ok(self.line()),
            Some(_) => Err(format!("{}, over {below}", self.line())),
            None => Err(self.line()),
        }
    }

    /// Whether every frame of the lap showed the meshes as they were at its
    /// start, at a `keep drawn`, or as they are now.
    pub fn check_right(&self) -> Result<String, String> {
        if self.unkept > 0 {
            return Err(format!(
                "the meshes moved {} times, which is more than are compared",
                self.seen.len() + self.unkept
            ));
        }
        let mut worst = 0.0f32;
        let mut wrong = Vec::new();
        for (n, (at, meshes)) in self.seen.iter().enumerate() {
            let right = self.right.iter().chain([&self.now]);
            let off = right
                .map(|r| apart(r, meshes))
                .fold(f32::INFINITY, f32::min);
            if off > NEAR {
                worst = worst.max(off);
                let until = self.seen.get(n + 1).map_or(*at, |next| next.0);
                wrong.push(format!("{:.2} ms", (until - at) * 1e3));
            }
        }
        match wrong.is_empty() {
            true => Ok(format!(
                "each of {} pictures of the meshes was one that is right",
                self.seen.len()
            )),
            false => Err(format!(
                "{} of {} pictures of the meshes were wrong, by up to {worst:.4}, for {}",
                wrong.len(),
                self.seen.len(),
                wrong.join(" and ")
            )),
        }
    }
}

/// The furthest any point is from where it is in the other.
fn apart(a: &Meshes, b: &Meshes) -> f32 {
    if a.len() != b.len() || a.iter().zip(b).any(|(a, b)| a.len() != b.len()) {
        return f32::INFINITY;
    }
    let mut most = 0.0f32;
    for (a, b) in a.iter().zip(b).filter(|(a, b)| !Arc::ptr_eq(a, b)) {
        for (a, b) in a.iter().zip(b.iter()) {
            most = most.max((a - b).abs());
        }
    }
    most
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> Meshes {
        vec![Arc::new(vec![x, 0.0, 0.0])]
    }

    fn after(shown: &[f32]) -> Drawn {
        let mut drawn = Drawn::default();
        drawn.frame(0.0, true, at(1.0));
        drawn.lap();
        drawn.act(1.0);
        for (n, x) in shown.iter().enumerate() {
            drawn.frame(1.01 + 0.01 * n as f64, true, at(*x));
        }
        drawn
    }

    #[test]
    fn a_picture_that_is_neither_old_nor_new_is_wrong() {
        assert!(after(&[1.0, 2.0, 2.0]).check_right().is_ok());
        let off = after(&[1.0, 5.0, 5.0, 2.0]);
        let why = off.check_right().unwrap_err();
        assert!(why.contains("1 of 2") && why.contains("3.0000"), "{why}");
        assert!(why.contains("for 20.00 ms"), "{why}");
        // Off and back on is wrong too, though it ends where it began.
        assert!(after(&[5.0, 1.0]).check_right().is_err());
    }

    #[test]
    fn what_was_kept_on_the_way_is_right() {
        let mut drawn = after(&[2.0]);
        drawn.keep();
        drawn.frame(2.0, true, at(3.0));
        drawn.frame(2.1, true, at(2.0));
        drawn.frame(2.2, true, at(1.0));
        assert!(drawn.check_right().is_err());
        drawn.lap();
        assert!(drawn.check_right().is_ok(), "a new lap has seen nothing");
    }

    #[test]
    fn the_last_move_is_timed_from_the_press() {
        let drawn = after(&[1.0, 2.0, 2.0]);
        assert!(drawn.check_rest(20.1).is_ok());
        assert!(drawn.check_rest(19.9).is_err());
        assert!(drawn.line().contains("until 30.00 ms"), "{}", drawn.line());
        assert!(Drawn::default().check_rest(1.0).is_err());
    }
}
