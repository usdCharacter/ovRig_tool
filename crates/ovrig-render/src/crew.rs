//! The threads that draw on the CPU, started once and kept.
//!
//! A frame's bands used to be drawn by threads started for that frame and
//! joined at its end. Starting sixteen takes about 2 ms on a quiet machine
//! and many times that on a busy one, two or three times a frame. Here they
//! stand by instead: [`run`] hands them jobs, and the thread that asks takes
//! jobs itself until none are left, so a frame never waits for a thread that
//! has not been given a processor yet to begin work nobody else has begun.
//!
//! A job owns what it works on: nothing here borrows from the caller, which
//! is what lets the threads outlive the call without any `unsafe`.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};

/// The most threads that draw at once, the asking one among them.
pub const MOST: usize = 16;

type Queued = Box<dyn FnOnce() + Send>;

/// A piece of work for [`run`], which gives back what it returns.
pub type Job<T> = Box<dyn FnOnce() -> T + Send>;

struct Crew {
    jobs: Mutex<VecDeque<Queued>>,
    wake: Condvar,
}

static CREW: Crew = Crew {
    jobs: Mutex::new(VecDeque::new()),
    wake: Condvar::new(),
};

impl Crew {
    fn jobs(&self) -> MutexGuard<'_, VecDeque<Queued>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next job, if one waits.
    fn take(&self) -> Option<Queued> {
        self.jobs().pop_front()
    }

    /// A standing thread: a job after another, asleep while there is none.
    fn stand(&self) {
        loop {
            let job = {
                let mut jobs = self.jobs();
                loop {
                    match jobs.pop_front() {
                        Some(job) => break job,
                        None => {
                            jobs = (self.wake.wait(jobs)).unwrap_or_else(PoisonError::into_inner);
                        }
                    }
                }
            };
            // A job that panics is its caller's to hear of, which it does
            // when the answer never comes; the thread stands for the next.
            let _ = catch_unwind(AssertUnwindSafe(job));
        }
    }
}

/// How many threads a caller can count on, itself among them: one for each
/// processor, [`MOST`] at most.
pub fn hands() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(MOST))
}

/// Starts the standing threads, the first time it is called. One that the
/// system will not start is done without: the caller draws its share.
fn muster() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        for n in 1..hands() {
            let _ = std::thread::Builder::new()
                .name(format!("ovrig-draw-{n}"))
                .spawn(|| CREW.stand());
        }
    });
}

/// Runs the jobs, on this thread and the standing ones, and returns what
/// each gave, in their order. Panics if a job did.
pub fn run<T: Send + 'static>(jobs: Vec<Job<T>>) -> Vec<T> {
    let count = jobs.len();
    if count <= 1 || hands() <= 1 {
        return jobs.into_iter().map(|job| job()).collect();
    }
    muster();
    let (done, results) = mpsc::channel();
    {
        let mut queue = CREW.jobs();
        for (n, job) in jobs.into_iter().enumerate() {
            let done = done.clone();
            queue.push_back(Box::new(move || {
                let out = job();
                let _ = done.send((n, out));
            }));
        }
    }
    drop(done);
    for _ in 1..count.min(hands()) {
        CREW.wake.notify_one();
    }
    // Its own share, and anyone else's that waits: a job only ever needs a
    // thread, whichever. One that panics is heard of below, by its caller.
    while let Some(job) = CREW.take() {
        let _ = catch_unwind(AssertUnwindSafe(job));
    }
    let mut out: Vec<Option<T>> = (0..count).map(|_| None).collect();
    for _ in 0..count {
        match results.recv() {
            Ok((n, result)) => out[n] = Some(result),
            Err(_) => panic!("a drawing job panicked"),
        }
    }
    out.into_iter().flatten().collect()
}

/// Buffers bands were drawn in, for the next ones.
static SPARE: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
/// How many are kept.
const SPARES: usize = 4 * MOST;

/// Draws some bands of whole rows of an image, each by a job: `draw` is
/// given a band's first pixel and the band, whose pixels are the image's
/// there, and what it leaves in it is the image's afterwards. The bands
/// must not overlap. A job has its own copy to draw in, so that it can run
/// on a standing thread; the pixels are copied in again here.
pub fn bands(
    pixels: &mut Vec<u32>,
    bands: Vec<std::ops::Range<usize>>,
    draw: impl Fn(usize, &mut [u32]) + Send + Sync + 'static,
) {
    if bands.len() <= 1 || hands() <= 1 {
        for band in bands {
            draw(band.start, &mut pixels[band]);
        }
        return;
    }
    let base = Arc::new(std::mem::take(pixels));
    let drawn = copies(&base, &bands, draw);
    *pixels = Arc::try_unwrap(base).unwrap_or_else(|shared| (*shared).clone());
    for (band, copy) in bands.into_iter().zip(drawn) {
        pixels[band].copy_from_slice(&copy);
        spare(copy);
    }
}

/// [`bands`] drawn over another picture: `pixels` become `under`'s, with the
/// bands drawn over them. The jobs copy what they draw over from `under`,
/// side by side, and every pixel is written here once, where copying
/// `under` and then drawing would write those of the bands twice. `under`
/// is left as it was, and is as long as `pixels`. The bands must be in
/// order.
pub fn bands_over(
    pixels: &mut [u32],
    under: &mut Vec<u32>,
    bands: Vec<std::ops::Range<usize>>,
    draw: impl Fn(usize, &mut [u32]) + Send + Sync + 'static,
) {
    if bands.len() <= 1 || hands() <= 1 {
        pixels.copy_from_slice(under);
        for band in bands {
            draw(band.start, &mut pixels[band]);
        }
        return;
    }
    let base = Arc::new(std::mem::take(under));
    let drawn = copies(&base, &bands, draw);
    let mut at = 0;
    for (band, copy) in bands.into_iter().zip(drawn) {
        pixels[at..band.start].copy_from_slice(&base[at..band.start]);
        pixels[band.clone()].copy_from_slice(&copy);
        at = band.end;
        spare(copy);
    }
    pixels[at..].copy_from_slice(&base[at..]);
    *under = Arc::try_unwrap(base).unwrap_or_else(|shared| (*shared).clone());
}

/// The bands of `base`, each copied and drawn on by a job.
fn copies(
    base: &Arc<Vec<u32>>,
    bands: &[std::ops::Range<usize>],
    draw: impl Fn(usize, &mut [u32]) + Send + Sync + 'static,
) -> Vec<Vec<u32>> {
    let draw = Arc::new(draw);
    let jobs = (bands.iter().cloned())
        .map(|band| {
            let (base, draw) = (base.clone(), draw.clone());
            Box::new(move || {
                let kept = SPARE.lock().ok().and_then(|mut kept| kept.pop());
                let mut copy = kept.unwrap_or_default();
                copy.clear();
                copy.extend_from_slice(&base[band.clone()]);
                // The picture is the caller's alone again once every job has
                // let go of it, which is before its band is handed back.
                drop(base);
                draw(band.start, &mut copy);
                drop(draw);
                copy
            }) as Job<Vec<u32>>
        })
        .collect();
    run(jobs)
}

/// Keeps a band's buffer for a next one.
fn spare(copy: Vec<u32>) {
    if let Ok(mut kept) = SPARE.lock() {
        if kept.len() < SPARES {
            kept.push(copy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_give_their_answers_in_order() {
        for count in [0usize, 1, 2, 7, 100] {
            let jobs = (0..count)
                .map(|n| Box::new(move || n * n) as Job<usize>)
                .collect();
            let squares: Vec<usize> = (0..count).map(|n| n * n).collect();
            assert_eq!(run(jobs), squares);
        }
    }

    #[test]
    fn callers_on_many_threads_each_get_their_own() {
        std::thread::scope(|scope| {
            for caller in 0..8usize {
                scope.spawn(move || {
                    for _ in 0..50 {
                        let jobs = (0..9)
                            .map(|n| Box::new(move || caller * 100 + n) as Job<usize>)
                            .collect();
                        let own: Vec<usize> = (0..9).map(|n| caller * 100 + n).collect();
                        assert_eq!(run(jobs), own);
                    }
                });
            }
        });
    }

    #[test]
    fn a_job_that_panics_is_heard_of_and_the_next_jobs_run() {
        let failed = std::panic::catch_unwind(|| {
            let jobs = (0..40)
                .map(|n| Box::new(move || assert!(n != 23, "as meant")) as Job<()>)
                .collect();
            run(jobs);
        });
        assert!(failed.is_err());
        let jobs = (0..40).map(|n| Box::new(move || n) as Job<i32>).collect();
        assert_eq!(run(jobs).len(), 40);
    }

    #[test]
    fn bands_are_drawn_where_they_lie_and_the_rest_is_left() {
        let mut pixels: Vec<u32> = (0..1000).collect();
        let bands = vec![0..100, 100..250, 400..401, 700..1000];
        bands_of(&mut pixels, bands);
        for (i, p) in pixels.iter().enumerate() {
            let inside = i < 250 || i == 400 || i >= 700;
            assert_eq!(*p, i as u32 + if inside { 5000 } else { 0 }, "{i}");
        }
    }

    #[test]
    fn bands_over_another_picture_are_what_copying_it_and_drawing_gives() {
        let under: Vec<u32> = (0..1000).collect();
        let some = vec![0..100, 100..250, 400..401, 700..1000];
        for all in [vec![], some[2..3].to_vec(), some] {
            let mut copied = under.clone();
            bands_of(&mut copied, all.clone());
            let (mut pixels, mut kept) = (vec![7; 1000], under.clone());
            bands_over(&mut pixels, &mut kept, all, |first, band| {
                for (i, p) in band.iter_mut().enumerate() {
                    assert_eq!(*p, (first + i) as u32);
                    *p += 5000;
                }
            });
            assert_eq!(pixels, copied);
            assert_eq!(kept, under);
        }
    }

    fn bands_of(pixels: &mut Vec<u32>, all: Vec<std::ops::Range<usize>>) {
        bands(pixels, all, |first, band| {
            for (i, p) in band.iter_mut().enumerate() {
                assert_eq!(*p, (first + i) as u32);
                *p += 5000;
            }
        });
    }
}
