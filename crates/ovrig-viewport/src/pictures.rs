//! The pictures of materials, read once each on threads of their own.
//!
//! A frame asks for a picture and goes on: until it has been read the
//! material is drawn by the number that stands in for it. What has been read
//! is taken up between two frames.

use ovrig_scene::{PictureJob, Scene};
use ovrig_types::{Picture, PictureFile};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// The longest side a picture is kept at.
const MOST: usize = 1024;

/// How many are read at once.
const READERS: usize = 4;

type Read = (PictureFile, Option<Picture>);

/// What the readers and the frame share.
#[derive(Default)]
struct Queue {
    due: VecDeque<(PictureFile, PictureJob)>,
    readers: usize,
}

/// Pictures by their files.
pub(crate) struct Pictures {
    /// `None` for one that is being read, or could not be.
    known: HashMap<PictureFile, Option<Arc<Picture>>>,
    queue: Arc<Mutex<Queue>>,
    sender: Sender<Read>,
    receiver: Receiver<Read>,
    waiting: usize,
}

impl std::fmt::Debug for Pictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pictures")
            .field("known", &self.known.len())
            .field("waiting", &self.waiting)
            .finish()
    }
}

impl Default for Pictures {
    fn default() -> Pictures {
        let (sender, receiver) = channel();
        Pictures {
            known: HashMap::new(),
            queue: Arc::default(),
            sender,
            receiver,
            waiting: 0,
        }
    }
}

impl Drop for Pictures {
    /// What nobody will look at is not read.
    fn drop(&mut self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.due.clear();
        }
    }
}

impl Pictures {
    /// Has a picture read, if it has not been asked for before.
    pub(crate) fn ask(&mut self, scene: &dyn Scene, file: &PictureFile) {
        if self.known.contains_key(file) {
            return;
        }
        self.known.insert(file.clone(), None);
        let Some(job) = scene.picture(file, MOST) else {
            return;
        };
        self.waiting += 1;
        // Held by a reader only to take the next one out.
        let Ok(mut queue) = self.queue.lock() else {
            return;
        };
        queue.due.push_back((file.clone(), job));
        if queue.readers == READERS {
            return;
        }
        let (shared, sender) = (self.queue.clone(), self.sender.clone());
        let reader = std::thread::Builder::new().name("pictures".into());
        let begun = reader.spawn(move || loop {
            let next = match shared.lock() {
                Ok(mut queue) => match queue.due.pop_front() {
                    Some(next) => next,
                    None => {
                        queue.readers -= 1;
                        return;
                    }
                },
                Err(_) => return,
            };
            if sender.send((next.0, next.1())).is_err() {
                return;
            }
        });
        match begun {
            Ok(_) => queue.readers += 1,
            Err(error) => eprintln!("ovrig: no thread to read pictures on: {error}"),
        }
    }

    /// Takes up what has been read. Returns whether there is any to draw.
    pub(crate) fn arrived(&mut self) -> bool {
        let mut any = false;
        while let Ok((file, picture)) = self.receiver.try_recv() {
            self.waiting -= 1;
            match picture {
                Some(picture) => {
                    any = true;
                    self.known.insert(file, Some(Arc::new(picture)));
                }
                None => eprintln!("ovrig: a material's picture cannot be read: {}", file.file),
            }
        }
        any
    }

    /// A picture that has been read.
    pub(crate) fn get(&self, file: &PictureFile) -> Option<Arc<Picture>> {
        self.known.get(file)?.clone()
    }

    /// Whether some are still being read.
    #[cfg(test)]
    pub(crate) fn waits(&self) -> bool {
        self.waiting > 0
    }
}
