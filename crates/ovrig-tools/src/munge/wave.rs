//! A numeric array of any length as something to see and to pull.
//!
//! The numbers stay in one buffer that is edited in place. Over it, for each
//! lane (the xs, the ys), stands a pyramid of lows and highs, so what a few
//! hundred columns of pixels show of a million numbers is read in a few
//! thousand steps, and an edit mends only what stands over it.

/// Numbers under one entry of the pyramid's first level.
const BLOCK: usize = 32;
/// Entries under one entry of the next level.
const FAN: usize = 8;

/// The least and the most of some numbers.
type Span = (f64, f64);
const NOTHING: Span = (f64::INFINITY, f64::NEG_INFINITY);

fn join(a: Span, b: Span) -> Span {
    (a.0.min(b.0), a.1.max(b.1))
}

/// An array being looked at and edited.
#[derive(Clone, Debug, Default)]
pub struct Wave {
    stride: usize,
    data: Vec<f64>,
    /// For each lane, its levels from the finest up.
    lanes: Vec<Vec<Vec<Span>>>,
}

impl Wave {
    /// Takes an array's numbers, `stride` to an element.
    pub fn new(stride: usize, data: Vec<f64>) -> Wave {
        let stride = stride.max(1);
        let mut wave = Wave {
            stride,
            data,
            lanes: vec![Vec::new(); stride],
        };
        let len = wave.len();
        for lane in 0..stride {
            let mut level: Vec<Span> = (0..len.div_ceil(BLOCK))
                .map(|b| wave.block(lane, b))
                .collect();
            while level.len() > 1 {
                let next = level
                    .chunks(FAN)
                    .map(|c| c.iter().copied().fold(NOTHING, join))
                    .collect();
                wave.lanes[lane].push(std::mem::replace(&mut level, next));
            }
            wave.lanes[lane].push(level);
        }
        wave
    }

    /// How many elements.
    pub fn len(&self) -> usize {
        self.data.len() / self.stride
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Numbers in an element.
    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Every number, element after element.
    pub fn numbers(&self) -> &[f64] {
        &self.data
    }

    /// An element's numbers.
    pub fn element(&self, i: usize) -> &[f64] {
        let at = i * self.stride;
        self.data.get(at..at + self.stride).unwrap_or(&[])
    }

    fn block(&self, lane: usize, b: usize) -> Span {
        let from = b * BLOCK;
        let to = (from + BLOCK).min(self.len());
        (from..to)
            .map(|i| self.data[i * self.stride + lane])
            .fold(NOTHING, |s, v| join(s, (v, v)))
    }

    /// Mends the pyramid of `lane` over elements `from..to`.
    fn mend(&mut self, lane: usize, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let (mut low, mut high) = (from / BLOCK, (to - 1) / BLOCK);
        for b in low..=high {
            let span = self.block(lane, b);
            self.lanes[lane][0][b] = span;
        }
        for level in 1..self.lanes[lane].len() {
            (low, high) = (low / FAN, high / FAN);
            for n in low..=high {
                let under = &self.lanes[lane][level - 1];
                let last = ((n + 1) * FAN).min(under.len());
                let span = under[n * FAN..last].iter().copied().fold(NOTHING, join);
                self.lanes[lane][level][n] = span;
            }
        }
    }

    /// The least and most of a lane over elements `from..to`, or `None`
    /// for none.
    pub fn span(&self, lane: usize, from: usize, to: usize) -> Option<Span> {
        let to = to.min(self.len());
        if from >= to {
            return None;
        }
        let one = |i: usize| {
            let v = self.data[i * self.stride + lane];
            (v, v)
        };
        let mut out = NOTHING;
        let (first, last) = (from.div_ceil(BLOCK), to / BLOCK);
        if first >= last {
            return Some((from..to).map(one).fold(out, join));
        }
        out = (from..first * BLOCK).map(one).fold(out, join);
        out = (last * BLOCK..to).map(one).fold(out, join);
        // Up the levels, taking the ragged ends of each on the way.
        let (mut low, mut high) = (first, last);
        for level in &self.lanes[lane] {
            if low >= high {
                break;
            }
            let (next_low, next_high) = (low.div_ceil(FAN), high / FAN);
            if next_low >= next_high {
                out = level[low..high].iter().copied().fold(out, join);
                break;
            }
            out = level[low..next_low * FAN].iter().copied().fold(out, join);
            out = level[next_high * FAN..high].iter().copied().fold(out, join);
            (low, high) = (next_low, next_high);
        }
        Some(out)
    }

    /// Writes one element.
    pub fn set(&mut self, i: usize, numbers: &[f64]) {
        let at = i * self.stride;
        if at + self.stride > self.data.len() || numbers.len() != self.stride {
            return;
        }
        self.data[at..at + self.stride].copy_from_slice(numbers);
        for lane in 0..self.stride {
            self.mend(lane, i, i + 1);
        }
    }

    /// Takes the triples at `elements` out of a buffer of floats: what a
    /// stroke over a mesh moved.
    pub fn take(&mut self, elements: &[u32], floats: &[f32]) {
        let (mut low, mut high) = (usize::MAX, 0);
        for &element in elements {
            let i = element as usize;
            let at = i * self.stride;
            for lane in 0..self.stride {
                self.data[at + lane] = f64::from(floats[at + lane]);
            }
            (low, high) = (low.min(i), high.max(i + 1));
        }
        for lane in 0..self.stride {
            self.mend(lane, low.min(high), high);
        }
    }
}

/// How much of a pull a thing `far` of the way out from it feels: all of it
/// at the middle and none at the edge, smooth at both.
pub fn falloff(far: f64) -> f64 {
    let t = (1.0 - far).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A stretch of a lane in a hand: it moves with the hand at the middle and
/// less and less toward its ends, and a wider hand takes in more.
#[derive(Clone, Debug)]
pub struct Pull {
    lane: usize,
    centre: f64,
    /// The numbers under the widest it has been, before it moved them.
    first: usize,
    before: Vec<f64>,
    /// What it covers now.
    from: usize,
    to: usize,
    whole: bool,
}

impl Pull {
    /// Takes hold of `lane` about element `centre`.
    pub fn new(lane: usize, centre: f64, whole: bool) -> Pull {
        Pull {
            lane,
            centre,
            first: centre.max(0.0) as usize,
            before: Vec::new(),
            from: 0,
            to: 0,
            whole,
        }
    }

    /// Moves what is within `reach` elements by `by` at the middle. What a
    /// narrower hand lets go of falls back to where it was.
    pub fn to(&mut self, wave: &mut Wave, reach: f64, by: f64) {
        let len = wave.len();
        if len == 0 {
            return;
        }
        let reach = reach.max(0.5);
        let from = (self.centre - reach).ceil().max(0.0) as usize;
        let to = ((self.centre + reach).floor() as usize + 1).min(len);
        let read = |wave: &Wave, i: usize| wave.data[i * wave.stride + self.lane];
        // Remember what comes under the hand for the first time.
        let had = self.first..self.first + self.before.len();
        let (low, high) = if had.is_empty() {
            (from, to)
        } else {
            (from.min(had.start), to.max(had.end))
        };
        if low < had.start || high > had.end || had.is_empty() {
            let mut before = Vec::with_capacity(high - low);
            for i in low..high {
                before.push(if had.contains(&i) {
                    self.before[i - had.start]
                } else {
                    read(wave, i)
                });
            }
            (self.first, self.before) = (low, before);
        }
        let (changed_from, changed_to) = (from.min(self.from.max(low)), to.max(self.to));
        for i in changed_from..changed_to.min(high) {
            let far = (i as f64 - self.centre).abs() / reach;
            let value = self.before[i - self.first] + by * falloff(far);
            wave.data[i * wave.stride + self.lane] = if self.whole { value.round() } else { value };
        }
        wave.mend(self.lane, changed_from, changed_to.min(high));
        (self.from, self.to) = (from, to);
    }

    /// The elements it changed, and every number of each.
    pub fn changed(&self, wave: &Wave) -> (Vec<u32>, Vec<f64>) {
        let mut elements = Vec::new();
        let mut values = Vec::new();
        for (n, before) in self.before.iter().enumerate() {
            let i = self.first + n;
            if wave.data[i * wave.stride + self.lane] != *before {
                elements.push(i as u32);
                values.extend_from_slice(wave.element(i));
            }
        }
        (elements, values)
    }

    /// Puts everything back.
    pub fn cancel(&mut self, wave: &mut Wave) {
        for (n, before) in self.before.iter().enumerate() {
            wave.data[(self.first + n) * wave.stride + self.lane] = *before;
        }
        wave.mend(self.lane, self.first, self.first + self.before.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(wave: &Wave, lane: usize, from: usize, to: usize) -> Option<Span> {
        (from..to.min(wave.len()))
            .map(|i| wave.element(i)[lane])
            .map(|v| (v, v))
            .reduce(join)
    }

    /// A run of numbers with no pattern a pyramid could hide a slip in.
    fn noise(n: usize) -> Vec<f64> {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        (0..n)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % 10_007) as f64 - 5_000.0
            })
            .collect()
    }

    #[test]
    fn the_pyramid_says_what_reading_every_number_says() {
        for len in [0usize, 1, 31, 32, 33, 257, 5_000] {
            let mut wave = Wave::new(3, noise(len * 3));
            assert_eq!(wave.len(), len);
            let check = |wave: &Wave| {
                for (from, to) in [
                    (0, len),
                    (1, len),
                    (7, 40),
                    (30, 4_321),
                    (100, 100),
                    (9, 9_999),
                ] {
                    for lane in 0..3 {
                        assert_eq!(
                            wave.span(lane, from, to),
                            plain(wave, lane, from, to),
                            "{len}: {from}..{to}"
                        );
                    }
                }
            };
            check(&wave);
            let mut pull = Pull::new(1, len as f64 * 0.4, false);
            pull.to(&mut wave, 900.0, 7_000.0);
            check(&wave);
            pull.to(&mut wave, 60.0, -9_000.0);
            check(&wave);
            if len > 0 {
                wave.set(len / 2, &[1e6, -1e6, 0.0]);
                check(&wave);
            }
        }
    }

    #[test]
    fn a_pull_is_soft_goes_where_the_hand_goes_and_lets_go_of_what_it_leaves() {
        let mut wave = Wave::new(1, vec![0.0; 101]);
        let mut pull = Pull::new(0, 50.0, false);
        pull.to(&mut wave, 20.0, 4.0);
        assert_eq!(wave.element(50), &[4.0]);
        assert_eq!(wave.element(60), &[2.0]);
        assert_eq!(wave.element(70), &[0.0]);
        // The same hand elsewhere does not add up.
        pull.to(&mut wave, 20.0, 1.0);
        assert_eq!(wave.element(50), &[1.0]);
        // Narrower: what it let go of is back.
        pull.to(&mut wave, 5.0, 1.0);
        assert_eq!(wave.element(60), &[0.0]);
        let (elements, values) = pull.changed(&wave);
        assert_eq!(elements, (46..=54).collect::<Vec<u32>>());
        assert_eq!(values.len(), 9);
        pull.cancel(&mut wave);
        assert_eq!(wave.numbers(), &[0.0; 101]);
        // Whole numbers stay whole.
        let mut pull = Pull::new(0, 50.0, true);
        pull.to(&mut wave, 20.0, 3.0);
        assert!(wave.numbers().iter().all(|v| v.fract() == 0.0));
    }

    #[test]
    fn what_a_stroke_moved_is_taken_from_its_floats() {
        let mut wave = Wave::new(3, vec![0.0; 300]);
        let mut floats = vec![0.0f32; 300];
        floats[3 * 40 + 1] = 2.5;
        floats[3 * 90 + 2] = -1.0;
        wave.take(&[90, 40], &floats);
        assert_eq!(wave.element(40), &[0.0, 2.5, 0.0]);
        assert_eq!(wave.span(1, 0, 100), Some((0.0, 2.5)));
        assert_eq!(wave.span(2, 0, 100), Some((-1.0, 0.0)));
        wave.take(&[], &floats);
    }
}
