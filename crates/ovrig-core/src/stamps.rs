//! What tells whether a file is still the one the stage was read from, for a
//! save to ask before it writes over what somebody else has saved.
//!
//! It is taken where the files are read and written, away from the thread
//! that draws, and never later: what a file is like a second after it was
//! read says nothing of what was read.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

/// A file's clock may be this far behind the system's.
const COARSE: Duration = Duration::from_millis(50);

/// One state of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stamp {
    /// There is none.
    Gone,
    /// It was written then, and is this long.
    Written(SystemTime, u64),
}

impl Stamp {
    /// Of the file as it is now, or None when that cannot be told. It may
    /// wait for a disk or a network: not for the thread that draws.
    pub fn of(path: &str) -> Option<Stamp> {
        if path.contains("://") {
            return None; // of a storage, and no path to ask the system about
        }
        match std::fs::metadata(path) {
            Ok(meta) => Some(Stamp::Written(meta.modified().ok()?, meta.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Stamp::Gone),
            Err(_) => None,
        }
    }
}

/// The files of a stage as they were read or last written by it. One that is
/// not here may have been written by somebody else since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamps(HashMap<String, Stamp>);

impl Stamps {
    /// Of a file, if it is known which one the stage has.
    pub fn get(&self, path: &str) -> Option<&Stamp> {
        self.0.get(path)
    }

    /// The stage has the file as it is now: it has just written it.
    pub fn written(&mut self, path: &str) {
        self.set(path, Stamp::of(path));
    }

    /// The stage has read the file, which was `before` when it began to.
    pub fn read(&mut self, path: &str, before: Option<Stamp>) {
        let same = Stamp::of(path) == before;
        self.set(path, before.filter(|_| same));
    }

    fn set(&mut self, path: &str, stamp: Option<Stamp>) {
        match stamp {
            Some(stamp) => self.0.insert(path.into(), stamp),
            None => self.0.remove(path),
        };
    }
}

/// A stage about to be read. Which files it is made of is known only once it
/// is, so of all but the root's this has to go by when they were written.
pub struct Reading {
    root: Option<Stamp>,
    since: SystemTime,
}

impl Reading {
    /// Called right before the stage in the file `root` is read.
    pub fn begin(root: &str) -> Reading {
        Reading {
            root: Stamp::of(root),
            since: SystemTime::now(),
        }
    }

    /// Called once it is, with its files, the root's marked. `shown` are
    /// those of the stage on show: a layer they share is not read again.
    pub fn end<'a>(
        self,
        files: impl IntoIterator<Item = (&'a str, bool)>,
        shown: &Stamps,
    ) -> Stamps {
        let mut stamps = Stamps::default();
        for (path, root) in files {
            let stamp = match (shown.get(path), Stamp::of(path)) {
                (Some(shown), _) => Some(shown.clone()),
                (None, now) if root => now.filter(|now| self.root.as_ref() == Some(now)),
                (None, Some(Stamp::Written(at, _))) if at + COARSE >= self.since => None,
                (None, now) => now,
            };
            stamps.set(path, stamp);
        }
        stamps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files written an hour ago in a folder of the test's own.
    fn files(name: &str) -> (std::path::PathBuf, [String; 2]) {
        let dir = std::env::temp_dir().join(format!("ovrig_stamps_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let paths = ["shot.usda", "rig.usda"].map(|name| {
            let path = dir.join(name);
            std::fs::write(&path, "#usda 1.0\n").unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            let hour = Duration::from_secs(3600);
            file.set_modified(SystemTime::now() - hour).unwrap();
            path.to_string_lossy().into_owned()
        });
        (dir, paths)
    }

    #[test]
    fn a_file_written_while_the_stage_is_read_is_not_known() {
        let (dir, [shot, rig]) = files("read");
        let both = || [(shot.as_str(), true), (rig.as_str(), false)];
        let known = Reading::begin(&shot).end(both(), &Stamps::default());
        assert_eq!(known.get(&shot), Stamp::of(&shot).as_ref());
        assert_eq!(known.get(&rig), Stamp::of(&rig).as_ref());
        assert!(known.get(&shot).is_some() && known.get(&rig).is_some());
        for theirs in [&shot, &rig] {
            let reading = Reading::begin(&shot);
            std::fs::write(theirs, "#usda 1.0\n# theirs\n").unwrap();
            let stamps = reading.end(both(), &Stamps::default());
            assert_eq!(stamps.get(theirs), None);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The layer in memory is the one that was read first.
    #[test]
    fn a_layer_two_stages_share_keeps_its_stamp() {
        let (dir, [shot, rig]) = files("shared");
        let files = [(rig.as_str(), false)];
        let first = Reading::begin(&shot).end(files, &Stamps::default());
        std::fs::write(&rig, "#usda 1.0\n# theirs\n").unwrap();
        let second = Reading::begin(&shot).end(files, &first);
        assert_eq!(second, first);
        assert_ne!(second.get(&rig), Stamp::of(&rig).as_ref());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_cannot_be_told_is_not_known() {
        let (dir, [shot, _]) = files("told");
        assert_eq!(Stamp::of("omniverse://server/shot.usda"), None);
        let mut stamps = Stamps::default();
        stamps.written(&shot);
        assert_eq!(stamps.get(&shot), Stamp::of(&shot).as_ref());
        stamps.read(&shot, Some(Stamp::Gone));
        assert_eq!(stamps.get(&shot), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
