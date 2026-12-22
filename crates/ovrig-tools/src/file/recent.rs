//! The files opened or saved last, for the File wedge's Recent.
//!
//! The list is a line a file, newest first, in `recent.txt` in the app's
//! state folder. It is read again before each menu, so what another ovRig
//! opened shows too, and a file that is gone is left out of the menu but
//! kept in the list: its drive may only be away. Local files alone are kept,
//! since the address of a download may hold a password.

use ovrig_storage::address;
use std::path::{Path, PathBuf};

/// The list's file, in the state folder.
const REMEMBERED: &str = "recent.txt";
/// How many files it keeps.
pub const MOST: usize = 8;

/// The recent files.
pub struct Recent {
    file: PathBuf,
    /// Those there now, newest first, as storage addresses.
    there: Vec<String>,
}

fn is_there(address: &str) -> bool {
    address::local_path(address).is_some_and(|path| Path::new(&path).is_file())
}

impl Recent {
    /// The list kept in `state`.
    pub fn new(state: &Path) -> Recent {
        let mut recent = Recent {
            file: state.join(REMEMBERED),
            there: Vec::new(),
        };
        recent.look();
        recent
    }

    fn read(&self) -> Vec<String> {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        lines.take(MOST).map(String::from).collect()
    }

    /// Reads which files are listed and still there.
    pub fn look(&mut self) {
        self.there = self.read();
        self.there.retain(|address| is_there(address));
    }

    /// Puts a file that was opened or saved first. Keeping the list is not
    /// worth a word when the folder cannot be written.
    pub fn add(&mut self, address: &str) {
        if !is_there(address) {
            return;
        }
        let mut all = self.read();
        if all.first().map(String::as_str) != Some(address) {
            all.retain(|kept| kept != address);
            all.insert(0, address.to_string());
            all.truncate(MOST);
            if let Some(folder) = self.file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(&self.file, all.join("\n") + "\n");
        }
        all.retain(|address| is_there(address));
        self.there = all;
    }

    /// The file at a place in the menu.
    pub fn get(&self, index: usize) -> Option<String> {
        self.there.get(index).cloned()
    }

    /// The menu's labels: each file's name, with its folder's where two
    /// share one. `current` is the stage now open.
    pub fn labels(&self, current: &str) -> Vec<String> {
        let names: Vec<String> = self.there.iter().map(|a| address::name(a)).collect();
        let label = |(address, name): (&String, &String)| {
            let mut label = name.clone();
            if names.iter().filter(|n| *n == name).count() > 1 {
                let folder = address::parent(address).unwrap_or_default();
                label = format!("{}/{name}", address::name(folder.trim_end_matches('/')));
            }
            if address == current {
                label.push_str(" (current)");
            }
            label
        };
        self.there.iter().zip(&names).map(label).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_eight_are_kept_newest_first_and_twins_name_their_folder() {
        let dir = std::env::temp_dir().join(format!("ovrig_recent_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = |name: &str| {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "#usda 1.0\n").unwrap();
            address::normalize(&path.to_string_lossy(), "").unwrap()
        };
        let mut recent = Recent::new(&dir.join("state"));
        assert!(recent.labels("").is_empty());
        for n in 0..10 {
            recent.add(&file(&format!("s{n}.usda")));
        }
        recent.add(&file("s5.usda"));
        recent.add(&file("biped/s5.usda"));
        let labels = recent.labels("");
        assert_eq!(labels.len(), MOST);
        assert_eq!(labels[0], "biped/s5.usda");
        assert!(labels[1].ends_with("/s5.usda"), "{labels:?}");
        assert_eq!(
            labels[2..],
            ["s9.usda", "s8.usda", "s7.usda", "s6.usda", "s4.usda", "s3.usda"]
        );
        // A download's address is not kept.
        recent.add("https://user:secret@example.com/a.usda");
        assert_eq!(recent.labels(""), labels);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
