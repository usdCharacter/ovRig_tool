//! The picture drawn well once nothing moves.
//!
//! While the view or a mesh moves, the materials' pictures are read quickly
//! ([`super::solid::Solids::renew`]). When that has stopped for [`REST`] the
//! same picture is drawn again with care, on threads of its own and not on
//! those a frame waits for, and is put in band by band as they are done. The
//! next move drops what is left of it, and a hand that touches anything has it
//! stopped until it has been still as long again.

use super::solid::Sight;
use super::Image;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long nothing has moved before it is drawn well: longer than between
/// two moves of a hand that has not stopped.
const REST: Duration = Duration::from_millis(100);

/// The rows of a band, and the threads that draw them.
const TALL: usize = 32;
const THREADS: usize = 4;

/// What is to be drawn well, or is being.
#[derive(Debug, Default)]
pub(crate) struct Rest {
    /// What to draw, kept until it is done: it may have to begin again.
    sight: Option<Arc<Sight>>,
    /// Since when nothing has moved or been touched.
    since: Option<Instant>,
    work: Option<Work>,
}

#[derive(Debug)]
struct Work {
    dropped: Arc<AtomicBool>,
    bands: Receiver<(Range<usize>, Vec<u32>)>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

impl Rest {
    /// Something moves: what was being drawn is no longer right.
    pub(crate) fn drop_all(&mut self) {
        *self = Rest::default();
    }

    /// The picture was drawn quickly, and this is to be drawn well.
    pub(crate) fn wait(&mut self, sight: Option<Sight>) {
        self.work = None;
        self.sight = sight.map(Arc::new);
        self.since = Some(Instant::now());
    }

    /// Somebody touches something: whatever comes of it has the machine to
    /// itself. What is not done begins again once that is over.
    pub(crate) fn give_way(&mut self) {
        self.work = None;
        self.since = Some(Instant::now());
    }

    /// Whether it is being drawn, and whether any of it is yet to be.
    #[cfg(test)]
    pub(crate) fn state(&self) -> (bool, bool) {
        (self.work.is_some(), self.sight.is_some())
    }

    /// Begins when it is time, and puts in `image` what is done. `ground` is
    /// the picture without the meshes.
    pub(crate) fn step(&mut self, image: &mut Image, ground: &Arc<Image>) {
        if self.since.is_some_and(|since| since.elapsed() >= REST) {
            self.since = None;
            self.work = self.sight.clone().and_then(|sight| begin(sight, ground));
        }
        let Some(work) = &self.work else {
            return;
        };
        loop {
            match work.bands.try_recv() {
                Ok((band, pixels)) => {
                    if let Some(there) = image.pixels.get_mut(band) {
                        there.copy_from_slice(&pixels);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        self.work = None;
        self.sight = None;
    }
}

/// Has the bands drawn, away from the thread that asks.
fn begin(sight: Arc<Sight>, ground: &Arc<Image>) -> Option<Work> {
    let dropped = Arc::new(AtomicBool::new(false));
    let (done, bands) = channel();
    let (off, ground) = (dropped.clone(), ground.clone());
    let draw = move || {
        let on = || !off.load(Ordering::Relaxed);
        let sight = sight.sharpened();
        let (all, next) = (sight.bands(TALL), AtomicUsize::new(0));
        let some = || {
            while let Some(band) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                let Some(under) = ground.pixels.get(band.clone()) else {
                    return;
                };
                let mut pixels = under.to_vec();
                if !sight.draw(band.start, &mut pixels, &on)
                    || done.send((band.clone(), pixels)).is_err()
                {
                    return;
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..THREADS {
                scope.spawn(some);
            }
            some();
        });
    };
    let thread = std::thread::Builder::new().name("ovrig-rest".into());
    match thread.spawn(draw) {
        Ok(_) => Some(Work { dropped, bands }),
        Err(error) => {
            eprintln!("ovrig: no thread to draw the picture well on: {error}");
            None
        }
    }
}
