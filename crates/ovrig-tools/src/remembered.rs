//! How the user has the view set, kept from one run of the app to the next.
//!
//! One small file of `name=value` lines beside the storage's own state. A
//! name this build does not know stays in it, for a newer one. It is written
//! by a thread of its own, since a disk can keep a frame waiting.

use ovrig_core::Session;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::thread::JoinHandle;

const FILE: &str = "view.txt";
const MATERIALS: &str = "materials";

/// The file and what it says.
#[derive(Debug)]
pub struct Remembered {
    file: PathBuf,
    lines: Vec<(String, String)>,
    /// The thread that writes, from the first change on.
    writer: Option<(Sender<String>, JoinHandle<()>)>,
}

impl Remembered {
    /// What the user last had, kept where the app keeps its state.
    pub fn user() -> Remembered {
        Remembered::under(&ovrig_storage::Dirs::user().state)
    }

    /// What is kept in `dir`.
    pub fn under(dir: &Path) -> Remembered {
        let file = dir.join(FILE);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let lines = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
            .collect();
        Remembered {
            file,
            lines,
            writer: None,
        }
    }

    /// Sets a session as it was left.
    pub fn restore(&self, session: &mut Session) {
        if let Some((_, value)) = self.lines.iter().find(|(name, _)| name == MATERIALS) {
            session.materials = value != "off";
        }
    }

    /// Keeps how a session is set, if that is not what is kept.
    pub fn follow(&mut self, session: &Session) {
        let value = if session.materials { "on" } else { "off" };
        match self.lines.iter_mut().find(|(name, _)| name == MATERIALS) {
            Some((_, kept)) if kept == value => return,
            Some((_, kept)) => *kept = value.to_string(),
            // What a new user has is not worth a file.
            None if session.materials => return,
            None => self.lines.push((MATERIALS.into(), value.into())),
        }
        let text = self
            .lines
            .iter()
            .map(|(name, value)| format!("{name}={value}\n"));
        let text: String = text.collect();
        let file = self.file.clone();
        let (sender, _) = self.writer.get_or_insert_with(|| {
            let (sender, due) = channel::<String>();
            let write = move || {
                while let Ok(text) = due.recv() {
                    // Only the newest matters.
                    let text = due.try_iter().last().unwrap_or(text);
                    let dir = file.parent().unwrap_or(Path::new("."));
                    let kept =
                        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, text));
                    if let Err(error) = kept {
                        eprintln!("ovrig: the view's settings were not kept: {error}");
                    }
                }
            };
            (sender, std::thread::spawn(write))
        });
        let _ = sender.send(text);
    }
}

impl Drop for Remembered {
    fn drop(&mut self) {
        if let Some((sender, writer)) = self.writer.take() {
            drop(sender);
            let _ = writer.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::TimeRange;

    #[test]
    fn the_switch_is_as_it_was_left_and_other_lines_stay() {
        let dir = std::env::temp_dir().join(format!("ovrig_view_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut session = Session::new(TimeRange::default());
        let mut kept = Remembered::under(&dir);
        kept.restore(&mut session);
        assert!(session.materials, "on until it is turned off");
        kept.follow(&session);
        drop(kept);
        assert!(!dir.join(FILE).exists(), "nothing to keep yet");

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "newer=3\n").unwrap();
        for on in [false, true] {
            let mut kept = Remembered::under(&dir);
            session.materials = on;
            kept.follow(&session);
            kept.follow(&session);
            drop(kept);
            let mut next = Session::new(TimeRange::default());
            next.materials = !on;
            Remembered::under(&dir).restore(&mut next);
            assert_eq!(next.materials, on);
            let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
            assert!(text.starts_with("newer=3\n"), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
