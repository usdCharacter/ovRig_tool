//! How the user has the view set, kept from one run of the app to the next.
//!
//! One small file of `name=value` lines beside the storage's own state. A
//! name this build does not know stays in it, for a newer one. It is written
//! by a thread of its own, since a disk can keep a frame waiting.

use ovrig_core::touch::{Setting, TouchSettings};
use ovrig_core::Session;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::thread::JoinHandle;

const FILE: &str = "view.txt";
const MATERIALS: &str = "materials";
/// Before the name of a touch setting.
const TOUCH: &str = "touch.";

/// The file and what it says.
#[derive(Debug)]
pub struct Remembered {
    file: PathBuf,
    lines: Vec<(String, String)>,
    /// What the session was last seen to have.
    seen: Option<(bool, TouchSettings)>,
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
            seen: None,
            writer: None,
        }
    }

    /// Sets a session as it was left.
    pub fn restore(&self, session: &mut Session) {
        if let Some((_, value)) = self.lines.iter().find(|(name, _)| name == MATERIALS) {
            session.materials = value != "off";
        }
        for (name, value) in &self.lines {
            if let Some(setting) = name.strip_prefix(TOUCH) {
                session.touch.set(setting, value);
            }
        }
    }

    /// Takes one value into the lines. Returns whether that changed them:
    /// what a new user has is not worth a file.
    fn keep(&mut self, name: &str, value: &str, at_first: bool) -> bool {
        match self.lines.iter_mut().find(|(n, _)| n == name) {
            Some((_, kept)) if kept == value => return false,
            Some((_, kept)) => *kept = value.to_string(),
            None if at_first => return false,
            None => self.lines.push((name.into(), value.into())),
        }
        true
    }

    /// Keeps how a session is set, if that is not what is kept.
    pub fn follow(&mut self, session: &Session) {
        let now = (session.materials, session.touch);
        if self.seen == Some(now) {
            return;
        }
        self.seen = Some(now);
        let first = TouchSettings::default();
        let materials = if session.materials { "on" } else { "off" };
        let mut changed = self.keep(MATERIALS, materials, session.materials);
        for setting in Setting::ALL {
            let value = session.touch.get(setting);
            let name = format!("{TOUCH}{}", setting.id());
            changed |= self.keep(&name, value, value == first.get(setting));
        }
        if !changed {
            return;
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
        // What a finger does is kept too, and a word there is none of is not
        // taken.
        let mut kept = Remembered::under(&dir);
        assert!(session.touch.set("tap_two", "menu"));
        kept.follow(&session);
        drop(kept);
        let mut next = Session::new(TimeRange::default());
        Remembered::under(&dir).restore(&mut next);
        assert_eq!(next.touch, session.touch);
        std::fs::write(dir.join(FILE), "touch.tap_two=fly\n").unwrap();
        Remembered::under(&dir).restore(&mut next);
        assert_eq!(next.touch, session.touch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
