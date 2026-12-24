//! A number that follows another the way a thing with weight does.
//!
//! What a hand moves is drawn where the hand is; everything that answers it
//! (a pad opening, a lever falling over, a ruler changing scale) goes
//! through a [`Spring`], so it can be redirected halfway without a jump.

/// A damped spring toward a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Where it is.
    pub at: f32,
    /// Where it is going.
    pub to: f32,
    speed: f32,
    /// How quickly it answers, in radians a second.
    pull: f32,
    /// 1 settles without passing the target; less overshoots.
    damping: f32,
}

impl Spring {
    /// At rest at `at`; settles in about a fifth of a second.
    pub fn new(at: f32) -> Spring {
        Spring {
            at,
            to: at,
            speed: 0.0,
            pull: 24.0,
            damping: 1.0,
        }
    }

    /// The spring with an overshoot: for what lands, a lever or a dropped
    /// chip.
    pub fn lively(mut self) -> Spring {
        self.pull = 26.0;
        self.damping = 0.62;
        self
    }

    /// The spring slack: it swings past and back a few times before it
    /// rests, as a limb let go of does.
    pub fn slack(mut self) -> Spring {
        self.pull = 13.0;
        self.damping = 0.28;
        self
    }

    /// Sets where it is going.
    pub fn aim(&mut self, to: f32) {
        self.to = to;
    }

    /// Puts it at a place, at rest: a hand has hold of it.
    pub fn put(&mut self, at: f32) {
        self.at = at;
        self.to = at;
        self.speed = 0.0;
    }

    /// Gives it a speed, as a hand letting go of it does.
    pub fn fling(&mut self, speed: f32) {
        self.speed = speed;
    }

    /// Moves it on by `dt` seconds. A long gap is taken in short steps, so
    /// a slow frame never throws it.
    pub fn step(&mut self, dt: f32) -> f32 {
        const STEP: f32 = 1.0 / 240.0;
        let mut left = dt.clamp(0.0, 0.5);
        while left > 0.0 {
            let h = left.min(STEP);
            let force = self.pull * self.pull * (self.to - self.at)
                - 2.0 * self.damping * self.pull * self.speed;
            self.speed += force * h;
            self.at += self.speed * h;
            left -= h;
        }
        if self.still() {
            self.put(self.to);
        }
        self.at
    }

    /// Whether it has arrived, to within what an eye sees.
    pub fn still(&self) -> bool {
        (self.to - self.at).abs() < 1e-3 && self.speed.abs() < 1e-2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_settles_without_passing_unless_it_is_lively() {
        let run = |mut s: Spring| {
            s.aim(1.0);
            let mut most: f32 = 0.0;
            for _ in 0..60 {
                most = most.max(s.step(1.0 / 60.0));
            }
            (most, s)
        };
        let (most, plain) = run(Spring::new(0.0));
        assert!(most <= 1.0001 && plain.still() && plain.at == 1.0);
        let (most, lively) = run(Spring::new(0.0).lively());
        assert!(most > 1.03 && lively.still(), "{most}");
        let (most, slack) = run(Spring::new(0.0).slack());
        assert!(most > 1.3 && !slack.still(), "{most}");
    }

    #[test]
    fn a_long_gap_lands_it_rather_than_throwing_it() {
        let mut s = Spring::new(0.0);
        s.aim(100.0);
        s.step(30.0);
        assert!((s.at - 100.0).abs() < 2.0, "{}", s.at);
        s.put(5.0);
        assert!(s.still());
    }
}
