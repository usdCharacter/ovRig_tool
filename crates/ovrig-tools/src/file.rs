//! File.
//!
//! The File wedge on every workspace's marking menu: start a new stage,
//! open one, or one of the last few opened or saved ([`recent`]), save the
//! layers that have unsaved edits, and save the root layer under
//! another name. A new stage has no file until Save as gives it one, as one
//! started without `--layer` has. Animate's has no Opinions, the opinion debugger being a
//! rigging tool. Open and Save as show the [`browser`]; everything on it is
//! a tap.
//!
//! The tool owns the storage ([`ovrig_storage`]) and never waits for it:
//! the storage is opened on a thread of its own the first time a
//! workspace draws, and every request is a ticket polled once a frame. It
//! owns no scene either. What only the scene can do (open another stage,
//! save layers, write a copy of the root layer, carry on under a new file)
//! it asks of the app through [`ovrig_core::StageRequest`], and the app
//! does it away from the thread that draws.
//!
//! A save first asks the storage whether each file is still the one that
//! was opened, by its etag, and asks before it overwrites another's work.
//! Save as writes a copy through the storage with `no_overwrite`, asks
//! when something is already there, and then makes the new file the root
//! layer's. A stage opened from a URL is read-only: its file is a
//! download, which Save as turns into a file of the user's.
//!
//! Edit as text shows a layer's usda in the [`text_editor`], docked beside
//! the stage. Opinions belongs to the layer opinions tool, which takes the
//! command. Live session shows the [`live`] panel: the stage's sessions on
//! a Live Edit service, to create, join and leave. While the stage is in a
//! session its edits go to the session and no file changes, so Open asks
//! to leave first and Save says there is nothing of the session's to save.
//!
//! Replaces: usdview's File menu.

pub mod browser;
pub mod live;
pub mod recent;
pub mod text_editor;

use crate::{Tool, ToolContext, ToolInfo};
use browser::{Act, Browser, Focus, Kind, Listing, Purpose, Question, Row, Typed};
use ovrig_core::{Panel, Session, StageRequest};
use ovrig_input::{Gesture, KeyChord, TextInput};
use ovrig_overlay::{Icon, MenuItem};
use ovrig_storage::{address, Detail, Dirs, Poll, Reply, Storage, Ticket};
use ovrig_types::{FileLayer, Rect, Result, Vec2};
use ovrig_viewport::Viewport;
use std::collections::HashMap;
use std::path::PathBuf;
use std::thread::JoinHandle;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "file",
    name: "File",
    workspaces: &["animate", "rig.prim_layer", "rig.rig", "rig.graph"],
    surface: "Marking menu: the File wedge of every workspace; the file browser panel",
    milestone: 4,
    replaces: "usdview File menu",
};

/// The File wedge's items: command id and label.
pub const ITEMS: [(&str, &str); 8] = [
    ("file.new", "New"),
    ("file.open", "Open\u{2026}"),
    ("file.recent", "Recent"),
    ("file.save", "Save"),
    ("file.save_as", "Save as\u{2026}"),
    ("file.edit_text", "Edit as text"),
    ("file.opinions", "Opinions"),
    ("file.live", "Live session"),
];

/// Frames between two looks at which layers have unsaved edits.
const LOOK_EVERY: u32 = 30;

type Store = Box<dyn Storage + Send>;

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(File::new())
}

enum Desk {
    Closed,
    Starting(JoinHandle<(Store, Option<String>)>),
    Open(Store),
}

/// The stage's root file as the storage knows it.
#[derive(Default)]
struct Doc {
    /// Whether the files below are those of the stage now open.
    known: bool,
    address: String,
    name: String,
    remote: bool,
    /// The fetch that keeps a downloaded stage's file in the cache.
    lease: Option<Ticket>,
    /// The directory holding a downloaded stage's file under its own name.
    named: Option<PathBuf>,
    /// Each layer file's etag as of the open or the last save.
    etags: HashMap<String, String>,
    stats: Vec<(Ticket, String)>,
}

/// What a save goes on to once it is done.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Then {
    /// Open this stage.
    Open(String),
    /// Start a stage with nothing in it and no file.
    New,
    /// Close the app.
    Quit,
}

enum Job {
    None,
    SaveCheck {
        stats: Vec<(Ticket, String)>,
        layers: Vec<String>,
        changed: Vec<String>,
        then: Option<Then>,
    },
    Saving {
        count: usize,
        then: Option<Then>,
    },
    Fetching {
        ticket: Ticket,
        address: String,
    },
    Opening {
        ticket: Ticket,
        address: String,
        named: Option<PathBuf>,
    },
    /// A new stage is on its way.
    Starting,
    Exporting {
        address: String,
        temp: String,
    },
    Putting {
        ticket: Ticket,
        address: String,
        temp: String,
    },
    Adopting {
        address: String,
        temp: String,
    },
}

impl Job {
    fn word(&self) -> &'static str {
        match self {
            Job::None => "none",
            Job::SaveCheck { .. } => "save_check",
            Job::Saving { .. } => "saving",
            Job::Fetching { .. } => "fetching",
            Job::Opening { .. } => "opening",
            Job::Starting => "starting",
            Job::Exporting { .. } => "exporting",
            Job::Putting { .. } => "putting",
            Job::Adopting { .. } => "adopting",
        }
    }
}

/// What a question on show is about.
enum Ask {
    /// The text editor has text that is not on the stage.
    Unapplied {
        then: Then,
    },
    Unsaved {
        then: Then,
    },
    Overwrite {
        address: String,
        temp: String,
    },
    Changed {
        layers: Vec<String>,
        then: Option<Then>,
    },
    Remote,
}

/// The File tool.
pub struct File {
    desk: Desk,
    dirs: Dirs,
    /// Why the storage is plain files, when the library did not start.
    fallback: Option<String>,
    browser: Option<Browser>,
    listing: Option<Ticket>,
    unlisted: bool,
    /// The panel opened before the stage's own directory was known.
    homing: bool,
    doc: Doc,
    job: Job,
    ask: Option<Ask>,
    layers: Vec<FileLayer>,
    /// What a save as goes on to, when it was asked for on the way out of
    /// a stage that has no file yet.
    next: Option<Then>,
    deferred: Option<&'static str>,
    /// The window's close button came while a save was on its way: the app
    /// is left once it is done, unless it fails or asks something.
    quit_next: bool,
    looked: u32,
    serial: u32,
    text: text_editor::TextPanel,
    live: live::LivePanel,
    recent: recent::Recent,
}

fn names(layers: &[String]) -> String {
    let names: Vec<String> = layers.iter().map(|l| file_name(l)).collect();
    names.join(", ")
}

fn file_name(path: &str) -> String {
    let path = path.replace('\\', "/");
    path.rsplit('/').next().unwrap_or("").to_string()
}

fn read_only(layers: &[String]) -> String {
    let (are, their) = if layers.len() == 1 {
        ("is", "its")
    } else {
        ("are", "their")
    };
    format!(
        "{} {are} read-only: {their} edits are not saved",
        names(layers)
    )
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl File {
    /// The tool with no storage yet: it opens the per-user one
    /// ([`Dirs::user`]) when a rigging workspace first draws.
    pub fn new() -> File {
        File::under(Dirs::user())
    }

    fn under(dirs: Dirs) -> File {
        File {
            desk: Desk::Closed,
            live: live::LivePanel::new(&dirs.state),
            recent: recent::Recent::new(&dirs.state),
            dirs,
            fallback: None,
            browser: None,
            listing: None,
            unlisted: false,
            homing: false,
            doc: Doc::default(),
            job: Job::None,
            ask: None,
            layers: Vec::new(),
            next: None,
            deferred: None,
            quit_next: false,
            looked: 0,
            serial: 0,
            text: text_editor::TextPanel::new(),
        }
    }

    /// The tool over a storage already open, keeping the files on their
    /// way to a save under `dirs`.
    pub fn with_storage(storage: Box<dyn Storage + Send>, dirs: Dirs) -> File {
        let _ = std::fs::create_dir_all(&dirs.state);
        File {
            desk: Desk::Open(storage),
            ..File::under(dirs)
        }
    }

    /// The tool with this client behind its live session panel.
    pub fn with_live(mut self, client: Box<dyn ovrig_live::Live + Send>) -> File {
        self.live = live::LivePanel::with_client(client, &self.dirs.state);
        self
    }

    fn store(&mut self) -> Option<&mut Store> {
        match &mut self.desk {
            Desk::Open(store) => Some(store),
            _ => None,
        }
    }

    fn busy(&self) -> bool {
        !matches!(self.job, Job::None) || self.live.asking_stage()
    }

    /// The stage as the live panel's subject.
    fn live_stage(&self) -> live::Stage {
        live::Stage {
            known: self.doc.known && !self.doc.address.is_empty(),
            address: self.doc.address.clone(),
            name: self.doc.name.clone(),
            remote: self.doc.remote,
        }
    }

    /// The panel when it is the browser and not a question on its own.
    fn panel(&mut self) -> Option<&mut Browser> {
        self.browser.as_mut().filter(|b| b.purpose != Purpose::Ask)
    }

    /// Says what is going on: on the panel when it is open, else at the
    /// top of the viewport.
    fn working(&mut self, session: &mut Session, text: &str) {
        match self.panel() {
            Some(panel) => {
                panel.busy = Some(text.to_string());
                panel.error = None;
            }
            None => session.said = Some(text.to_string()),
        }
    }

    /// Ends the job with what went wrong.
    fn fail(&mut self, session: &mut Session, why: &str) {
        self.quit_next = false;
        self.job = Job::None;
        match self.panel() {
            Some(panel) => {
                panel.busy = None;
                panel.error = Some(why.to_string());
            }
            None => session.said = Some(why.to_string()),
        }
    }

    fn ask(&mut self, ask: Ask, question: Question) {
        self.quit_next = false;
        let panel = self
            .browser
            .get_or_insert_with(|| Browser::new(Purpose::Ask));
        panel.busy = None;
        panel.error = None;
        panel.focus = Focus::None;
        panel.question = Some(question);
        self.ask = Some(ask);
    }

    fn close(&mut self) {
        self.browser = None;
        self.next = None;
        self.unlisted = false;
        self.homing = false;
        if let Some(ticket) = self.listing.take() {
            if let Some(store) = self.store() {
                store.cancel(ticket);
                store.release(ticket);
            }
        }
        if let Some(Ask::Overwrite { temp, .. }) = self.ask.take() {
            let _ = std::fs::remove_file(temp);
        }
    }

    fn start_desk(&mut self, session: &Session) {
        match std::mem::replace(&mut self.desk, Desk::Closed) {
            Desk::Closed if INFO.workspaces.contains(&session.workspace) => {
                let dirs = self.dirs.clone();
                // Loading the storage's plugins takes about a second.
                let spawned = std::thread::Builder::new()
                    .name("ovrig-storage".into())
                    .spawn(move || ovrig_storage::open(&dirs));
                if let Ok(handle) = spawned {
                    self.desk = Desk::Starting(handle);
                }
            }
            Desk::Starting(handle) if handle.is_finished() => {
                if let Ok((store, fallback)) = handle.join() {
                    if let Some(why) = &fallback {
                        eprintln!("ovrig: storage: {why}");
                    }
                    self.fallback = fallback;
                    self.desk = Desk::Open(store);
                }
            }
            other => self.desk = other,
        }
    }

    /// Reads which files the stage now open is made of and asks the
    /// storage for the etag of each.
    fn sync_doc(&mut self, ctx: &mut ToolContext<'_>) {
        if self.doc.known {
            return;
        }
        let layers = ctx.scene.file_layers();
        let Some(root) = layers.iter().find(|l| l.root).cloned() else {
            return;
        };
        let Desk::Open(store) = &mut self.desk else {
            return;
        };
        if self.doc.address.is_empty() {
            self.doc.address = store.normalize(&root.path, "").unwrap_or_default();
            self.doc.remote = false;
        }
        // A new stage has a name and no address.
        self.doc.name = if self.doc.address.is_empty() {
            root.name.clone()
        } else {
            address::name(&self.doc.address)
        };
        for (ticket, _) in self.doc.stats.drain(..) {
            store.release(ticket);
        }
        self.doc.etags.clear();
        for layer in layers.iter().filter(|l| !l.path.is_empty()) {
            let asked = store
                .normalize(&layer.path, "")
                .and_then(|address| store.stat(&address));
            if let Ok(ticket) = asked {
                self.doc.stats.push((ticket, layer.path.clone()));
            }
        }
        self.doc.known = true;
        // A stage opened, saved or named by the command line comes by here.
        // A download is left out: its address may hold a password.
        if !self.doc.remote {
            self.recent.add(&self.doc.address);
        }
        self.layers = layers;
        if self.homing {
            self.homing = false;
            let home = self.home();
            if let Some(panel) = self.panel() {
                panel.go(&home);
            }
            self.unlisted = true;
        }
    }

    fn poll_stats(&mut self) {
        let Desk::Open(store) = &mut self.desk else {
            return;
        };
        let etags = &mut self.doc.etags;
        self.doc.stats.retain(|(ticket, path)| {
            let poll = store.poll(*ticket);
            if poll == Poll::Pending {
                return true;
            }
            if let Poll::Done(Reply::Info(info)) = poll {
                let etag = if info.exists {
                    info.etag
                } else {
                    String::new()
                };
                etags.insert(path.clone(), etag);
            }
            store.release(*ticket);
            false
        });
    }

    fn poll_listing(&mut self) {
        let Desk::Open(store) = &mut self.desk else {
            return;
        };
        let Some(panel) = self.browser.as_mut().filter(|b| b.purpose != Purpose::Ask) else {
            return;
        };
        if std::mem::take(&mut self.unlisted) {
            if let Some(ticket) = self.listing.take() {
                store.cancel(ticket);
                store.release(ticket);
            }
            panel.listing = Listing::Loading;
            let asked = if panel.location.is_empty() {
                store.roots()
            } else {
                store.list(&panel.location)
            };
            match asked {
                Ok(ticket) => self.listing = Some(ticket),
                Err(error) => panel.listing = Listing::Failed(error.message),
            }
        }
        let Some(ticket) = self.listing else {
            return;
        };
        let rows = match store.poll(ticket) {
            Poll::Pending => return,
            Poll::Done(Reply::Entries(entries)) => Listing::Ready(
                entries
                    .into_iter()
                    .map(|entry| Row {
                        kind: if entry.is_directory {
                            Kind::Folder
                        } else if address::is_usd(&entry.name) {
                            Kind::Usd
                        } else {
                            Kind::Other
                        },
                        detail: match entry.size {
                            Some(size) if !entry.is_directory => browser::size_text(size),
                            _ => String::new(),
                        },
                        name: entry.name,
                        address: entry.address,
                    })
                    .collect(),
            ),
            Poll::Done(Reply::Roots(roots)) => Listing::Ready(
                roots
                    .into_iter()
                    .filter(|root| !root.hidden)
                    .map(|root| Row {
                        kind: Kind::Place,
                        detail: if root.listable {
                            root.backend
                        } else {
                            "type an address".to_string()
                        },
                        name: root.name,
                        address: root.address,
                    })
                    .collect(),
            ),
            Poll::Done(_) => Listing::Failed("The storage answered something else".into()),
            Poll::Failed(failure) => Listing::Failed(failure.message),
        };
        store.release(ticket);
        self.listing = None;
        panel.listing = rows;
    }

    /// The directory the panel starts in: the open stage's own, or the
    /// user's while the stage has no file.
    fn home(&self) -> String {
        if self.doc.remote {
            return String::new();
        }
        let own = address::parent(&self.doc.address).unwrap_or_default();
        let there =
            address::local_path(&own).is_some_and(|dir| std::path::Path::new(&dir).is_dir());
        if there || !self.doc.known {
            return own;
        }
        std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .ok()
            .and_then(|home| address::normalize(&format!("{home}/"), "").ok())
            .unwrap_or(own)
    }

    fn open_panel(&mut self, purpose: Purpose) {
        self.close();
        let mut panel = Browser::new(purpose);
        panel.go(&self.home());
        if purpose == Purpose::SaveAs {
            panel.name.set_text(&self.doc.name);
            panel.ask_name();
        }
        panel.note = match (&self.desk, &self.fallback) {
            (_, Some(why)) => why.clone(),
            (Desk::Open(store), None) => store.name().to_string(),
            _ => String::new(),
        };
        self.homing = !self.doc.known;
        self.unlisted = true;
        self.browser = Some(panel);
    }

    fn go(&mut self, location: &str) {
        if let Some(panel) = self.panel() {
            panel.go(location);
            panel.ask_name();
            self.unlisted = true;
        }
    }

    /// Gives a downloaded file its own name. The cache keeps an object
    /// under its hash, with no extension to tell USD what it is, so the
    /// stage is opened from a link to it (a copy where links are refused)
    /// in a directory of its own under the storage's state.
    fn name_download(
        &mut self,
        address: &str,
        cached: &str,
    ) -> std::result::Result<(String, PathBuf), String> {
        let name: String = address::name(address)
            .chars()
            .map(|c| match c {
                c if c.is_ascii_alphanumeric() || "._-".contains(c) => c,
                _ => '_',
            })
            .collect();
        if !address::is_usd(&name) {
            return Err(format!("{name} is not a USD layer"));
        }
        self.serial += 1;
        let dir = self
            .dirs
            .state
            .join(format!("open-{}-{}", std::process::id(), self.serial));
        let file = dir.join(&name);
        std::fs::create_dir_all(&dir)
            .and_then(|()| {
                std::fs::hard_link(cached, &file)
                    .or_else(|_| std::fs::copy(cached, &file).map(|_| ()))
            })
            .map_err(|e| format!("could not place the download: {e}"))?;
        Ok((file.to_string_lossy().replace('\\', "/"), dir))
    }

    /// Open: asks first when the stage has unsaved edits, and before that
    /// whether there is anything to leave it for.
    fn begin_open(&mut self, ctx: &mut ToolContext<'_>, address: String) {
        let gone = address::local_path(&address)
            .is_some_and(|path| !std::path::Path::new(&path).is_file());
        if gone {
            let why = format!("There is no file {}", address::name(&address));
            return self.fail(ctx.session, &why);
        }
        self.leave(ctx, Then::Open(address));
    }

    /// Leaves the stage for `then`, after asking what to do with the edits
    /// no file holds yet.
    fn leave(&mut self, ctx: &mut ToolContext<'_>, then: Then) {
        // Text typed and not applied is in no layer: saving would lose it.
        if self.text.unapplied() {
            let question = Question {
                kind: "unapplied",
                text: format!("Apply the text of {} first?", self.text.layer_name()),
                detail: "The text editor has changes that are not on the stage. \
                         Discard loses them."
                    .to_string(),
                answers: vec!["Back to the text", "Discard"],
            };
            return self.ask(Ask::Unapplied { then }, question);
        }
        let dirty: Vec<String> = ctx
            .scene
            .file_layers()
            .into_iter()
            .filter(|l| l.dirty)
            .map(|l| l.name)
            .collect();
        if dirty.is_empty() {
            return self.go_on(ctx.session, then);
        }
        let discard = match &then {
            Then::Open(address) => format!("opens {} without them", address::name(address)),
            Then::New => "starts a new stage without them".to_string(),
            Then::Quit => "closes ovRig and loses them".to_string(),
        };
        let question = Question {
            kind: "unsaved",
            text: format!("Save the edits to {} first?", self.doc.name),
            detail: format!("Unsaved: {}. Discard {discard}.", dirty.join(", ")),
            answers: vec!["Save", "Discard", "Cancel"],
        };
        self.ask(Ask::Unsaved { then }, question);
    }

    /// What a save says of text no layer has yet.
    fn still_typed(&self) -> String {
        format!(
            ". The text typed for {} is not applied yet and is not in it",
            self.text.layer_name()
        )
    }

    /// Does what the stage was left for.
    fn go_on(&mut self, session: &mut Session, then: Then) {
        match then {
            Then::Open(address) => self.fetch(session, address),
            Then::New => {
                session.stage_request = Some(StageRequest::Open {
                    layer: String::new(),
                });
                self.job = Job::Starting;
                self.working(session, "Starting a new stage\u{2026}");
            }
            Then::Quit => session.quit = true,
        }
    }

    fn fetch(&mut self, session: &mut Session, address: String) {
        let asked = match self.store() {
            Some(store) => store.fetch(&address).map_err(|e| e.message),
            None => Err("The storage is still starting".to_string()),
        };
        match asked {
            Ok(ticket) => {
                self.job = Job::Fetching { ticket, address };
                self.working(session, "Loading\u{2026}");
            }
            Err(why) => self.fail(session, &why),
        }
    }

    /// Save: every layer with unsaved edits, after asking the storage
    /// whether each file is still the one that was opened. `then` is the
    /// stage to open once they are saved.
    fn start_save(&mut self, ctx: &mut ToolContext<'_>, then: Option<Then>) {
        let layers = ctx.scene.file_layers();
        let dirty: Vec<&FileLayer> = layers.iter().filter(|l| l.dirty).collect();
        let fresh = layers.iter().any(|l| l.root && l.path.is_empty());
        if fresh && (dirty.is_empty() || dirty.iter().any(|l| l.root)) {
            // A new stage: where to is still to be said.
            self.open_panel(Purpose::SaveAs);
            self.next = then;
            return;
        }
        if dirty.is_empty() {
            match then {
                Some(then) => self.go_on(ctx.session, then),
                None if self.live.joined().is_some() => {
                    ctx.session.said = Some(
                        "Nothing to save: edits made in the session stay in the session".into(),
                    )
                }
                None if self.text.unapplied() => {
                    ctx.session.said = Some(format!("Nothing to save{}", self.still_typed()))
                }
                None => ctx.session.said = Some("Nothing to save".into()),
            }
            return;
        }
        if self.doc.remote {
            let question = Question {
                kind: "remote",
                text: format!("{} was opened from a URL and is read-only", self.doc.name),
                detail: "Save as keeps the edits in a file of your own.".into(),
                answers: vec!["Save as", "Cancel"],
            };
            return self.ask(Ask::Remote, question);
        }
        let paths: Vec<String> = dirty
            .iter()
            .filter(|l| l.writable)
            .map(|l| l.path.clone())
            .collect();
        if paths.is_empty() {
            let locked: Vec<String> = dirty.iter().map(|l| l.path.clone()).collect();
            return self.fail(ctx.session, &read_only(&locked));
        }
        let Some(store) = self.store() else {
            return;
        };
        let mut stats = Vec::new();
        for path in &paths {
            let asked = store
                .normalize(path, "")
                .and_then(|address| store.stat(&address));
            if let Ok(ticket) = asked {
                stats.push((ticket, path.clone()));
            }
        }
        self.job = Job::SaveCheck {
            stats,
            layers: paths,
            changed: Vec::new(),
            then,
        };
    }

    fn send_save(&mut self, session: &mut Session, layers: Vec<String>, then: Option<Then>) {
        self.job = Job::Saving {
            count: layers.len(),
            then,
        };
        session.stage_request = Some(StageRequest::Save { layers });
        self.working(session, "Saving\u{2026}");
    }

    /// Save as: the name is checked, the root layer's copy is written and
    /// handed to the storage, and the stage carries on under the new file.
    fn confirm_save_as(&mut self, ctx: &mut ToolContext<'_>) {
        if self.busy() {
            return;
        }
        let root = ctx.scene.file_layers().into_iter().find(|l| l.root);
        let own = self.doc.address.clone();
        let remote = self.doc.remote;
        let Some(panel) = self.panel() else {
            return;
        };
        let refuse = |panel: &mut Browser, why: &str| panel.error = Some(why.to_string());
        let Some(root) = root else {
            return refuse(panel, "No stage is open");
        };
        if panel.location.is_empty() {
            return refuse(panel, "Choose a folder first");
        }
        let mut name = panel.name.text().trim().to_string();
        if name.is_empty() {
            panel.focus = Focus::Name;
            return refuse(panel, "Type a file name");
        }
        if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
            return refuse(panel, "A file name cannot hold / \\ : * ? \" < > |");
        }
        let kind = address::extension(&root.name).unwrap_or_else(|| "usda".into());
        if kind == "usdz" {
            return refuse(panel, "A usdz package cannot be saved");
        }
        match address::extension(&name) {
            Some(typed) if address::is_usd(&name) => {
                if typed != kind {
                    return refuse(panel, &format!("Save as keeps the file type: .{kind}"));
                }
            }
            _ => name = format!("{name}.{kind}"),
        }
        panel.name.set_text(&name);
        panel.focus = Focus::None;
        let target = address::join(&panel.location, &name, false);
        if target == own && !remote {
            self.close();
            return self.start_save(ctx, None);
        }
        self.serial += 1;
        let _ = std::fs::create_dir_all(&self.dirs.state);
        let temp = self
            .dirs
            .state
            .join(format!(
                "save_as-{}-{}.{kind}",
                std::process::id(),
                self.serial
            ))
            .to_string_lossy()
            .replace('\\', "/");
        ctx.session.stage_request = Some(StageRequest::Export {
            to: temp.clone(),
            anchor: address::local_path(&target).unwrap_or_default(),
        });
        self.job = Job::Exporting {
            address: target,
            temp,
        };
        self.working(ctx.session, "Saving\u{2026}");
    }

    fn put(&mut self, session: &mut Session, address: String, temp: String, no_overwrite: bool) {
        let asked = match self.store() {
            Some(store) => store
                .put(&address, &temp, "", no_overwrite)
                .map_err(|e| e.message),
            None => Err("The storage is still starting".to_string()),
        };
        match asked {
            Ok(ticket) => {
                self.job = Job::Putting {
                    ticket,
                    address,
                    temp,
                };
                self.working(session, "Saving\u{2026}");
            }
            Err(why) => {
                let _ = std::fs::remove_file(temp);
                self.fail(session, &why);
            }
        }
    }

    fn answer(&mut self, ctx: &mut ToolContext<'_>, index: usize) {
        let Some(ask) = self.ask.take() else {
            return;
        };
        match self.browser.as_mut() {
            Some(panel) if panel.purpose != Purpose::Ask => panel.question = None,
            _ => self.browser = None,
        }
        match (ask, index) {
            (Ask::Unapplied { then }, 1) => {
                self.text.close();
                self.leave(ctx, then);
            }
            (Ask::Unsaved { then }, 0) => self.start_save(ctx, Some(then)),
            (Ask::Unsaved { then }, 1) => self.go_on(ctx.session, then),
            (Ask::Overwrite { address, temp }, 0) => self.put(ctx.session, address, temp, false),
            (Ask::Overwrite { temp, .. }, _) => {
                let _ = std::fs::remove_file(temp);
                if let Some(panel) = self.panel() {
                    panel.ask_name();
                }
            }
            (Ask::Changed { layers, then }, 0) => self.send_save(ctx.session, layers, then),
            (Ask::Remote, 0) => self.open_panel(Purpose::SaveAs),
            _ => {}
        }
    }

    /// Moves the job on by what the storage and the app have answered.
    fn advance(&mut self, ctx: &mut ToolContext<'_>) {
        match std::mem::replace(&mut self.job, Job::None) {
            Job::None => {}
            Job::SaveCheck {
                mut stats,
                layers,
                mut changed,
                then,
            } => {
                let Desk::Open(store) = &mut self.desk else {
                    return;
                };
                let etags = &self.doc.etags;
                stats.retain(|(ticket, path)| {
                    let poll = store.poll(*ticket);
                    if poll == Poll::Pending {
                        return true;
                    }
                    if let Poll::Done(Reply::Info(info)) = poll {
                        let now = if info.exists {
                            info.etag
                        } else {
                            String::new()
                        };
                        if etags.get(path).is_some_and(|opened| *opened != now) {
                            changed.push(path.clone());
                        }
                    }
                    store.release(*ticket);
                    false
                });
                if !stats.is_empty() {
                    self.job = Job::SaveCheck {
                        stats,
                        layers,
                        changed,
                        then,
                    };
                } else if changed.is_empty() {
                    self.send_save(ctx.session, layers, then);
                } else {
                    let question = Question {
                        kind: "changed",
                        text: format!("{} changed on disk since it was opened", names(&changed)),
                        detail: "Saving replaces what is there now with this stage's layer.".into(),
                        answers: vec!["Overwrite", "Cancel"],
                    };
                    self.ask(Ask::Changed { layers, then }, question);
                }
            }
            Job::Saving { count: saved, then } => match ctx.session.stage_reply.take() {
                None => self.job = Job::Saving { count: saved, then },
                Some(Ok(())) => {
                    self.doc.known = false;
                    self.looked = 0;
                    ctx.session.saves += 1;
                    let saved = format!("Saved {}", count(saved, "layer"));
                    let left: Vec<String> = ctx
                        .scene
                        .file_layers()
                        .into_iter()
                        .filter(|l| l.dirty && !l.writable)
                        .map(|l| l.name)
                        .collect();
                    if !left.is_empty() {
                        // The stage is not left with edits nobody has kept.
                        let text = format!("{saved}. {}", read_only(&left));
                        return self.fail(ctx.session, &text);
                    }
                    ctx.session.said = Some(saved);
                    let quit = std::mem::take(&mut self.quit_next);
                    match then {
                        Some(then) => self.go_on(ctx.session, then),
                        None if quit => self.leave(ctx, Then::Quit),
                        None => {}
                    }
                }
                Some(Err(why)) => {
                    // The layers that did save are other files now.
                    self.doc.known = false;
                    self.looked = 0;
                    self.fail(ctx.session, &why);
                }
            },
            Job::Fetching { ticket, address } => {
                let poll = match self.store() {
                    Some(store) => store.poll(ticket),
                    None => return,
                };
                let fetched = match poll {
                    Poll::Pending => {
                        self.job = Job::Fetching { ticket, address };
                        return;
                    }
                    Poll::Done(Reply::Fetched { path, .. }) if address::is_local(&address) => {
                        Ok((path, None))
                    }
                    Poll::Done(Reply::Fetched { path, .. }) => self
                        .name_download(&address, &path)
                        .map(|(file, dir)| (file, Some(dir))),
                    Poll::Done(_) => Err("The storage answered something else".to_string()),
                    Poll::Failed(failure) => Err(failure.message),
                };
                match fetched {
                    Ok((layer, named)) => {
                        ctx.session.stage_request = Some(StageRequest::Open { layer });
                        self.job = Job::Opening {
                            ticket,
                            address,
                            named,
                        };
                        self.working(ctx.session, "Opening\u{2026}");
                    }
                    Err(why) => {
                        if let Some(store) = self.store() {
                            store.release(ticket);
                        }
                        self.fail(ctx.session, &why);
                    }
                }
            }
            Job::Opening {
                ticket,
                address,
                named,
            } => match ctx.session.stage_reply.take() {
                None => {
                    self.job = Job::Opening {
                        ticket,
                        address,
                        named,
                    }
                }
                Some(reply) => {
                    let remote = !address::is_local(&address);
                    let opened = reply.is_ok();
                    let old = if opened { self.doc.lease.take() } else { None };
                    if let Some(store) = self.store() {
                        if let Some(old) = old {
                            store.release(old);
                        }
                        // A downloaded stage's file is the cache's, and
                        // stays there while the fetch is held.
                        if !(opened && remote) {
                            store.release(ticket);
                        }
                    }
                    match reply {
                        Err(why) => {
                            if let Some(dir) = named {
                                let _ = std::fs::remove_dir_all(dir);
                            }
                            let name = address::name(&address);
                            self.fail(ctx.session, &format!("{name} did not open: {why}"));
                        }
                        Ok(()) => {
                            self.close();
                            if let Some(dir) = std::mem::replace(&mut self.doc.named, named) {
                                let _ = std::fs::remove_dir_all(dir);
                            }
                            self.doc.lease = remote.then_some(ticket);
                            self.doc.name = address::name(&address);
                            self.doc.address = address;
                            self.doc.remote = remote;
                            self.doc.known = false;
                            self.looked = 0;
                            let lost = ctx.scene.root_assets().unresolved;
                            ctx.session.said = Some(if lost > 0 && remote {
                                format!(
                                    "Opened {}. {} did not resolve: only this file was downloaded",
                                    self.doc.name,
                                    count(lost as usize, "asset path")
                                )
                            } else if lost > 0 {
                                format!(
                                    "Opened {}. {} did not resolve",
                                    self.doc.name,
                                    count(lost as usize, "asset path")
                                )
                            } else {
                                format!("Opened {}", self.doc.name)
                            });
                        }
                    }
                }
            },
            Job::Starting => match ctx.session.stage_reply.take() {
                None => self.job = Job::Starting,
                Some(Err(why)) => {
                    self.fail(ctx.session, &format!("No new stage: {why}"));
                }
                Some(Ok(())) => {
                    self.close();
                    let lease = self.doc.lease.take();
                    if let (Some(lease), Some(store)) = (lease, self.store()) {
                        store.release(lease);
                    }
                    // Dropped, it takes a download's own folder along.
                    self.doc = Doc::default();
                    self.looked = 0;
                    ctx.session.said = Some("A new stage. Save as gives it a file".into());
                }
            },
            Job::Exporting { address, temp } => match ctx.session.stage_reply.take() {
                None => self.job = Job::Exporting { address, temp },
                Some(Ok(())) => self.put(ctx.session, address, temp, true),
                Some(Err(why)) => {
                    let _ = std::fs::remove_file(temp);
                    self.fail(ctx.session, &why);
                }
            },
            Job::Putting {
                ticket,
                address,
                temp,
            } => {
                let Desk::Open(store) = &mut self.desk else {
                    return;
                };
                let poll = store.poll(ticket);
                if poll == Poll::Pending {
                    self.job = Job::Putting {
                        ticket,
                        address,
                        temp,
                    };
                    return;
                }
                store.release(ticket);
                match poll {
                    Poll::Failed(failure) if failure.detail == Detail::AlreadyExists => {
                        let question = Question {
                            kind: "overwrite",
                            text: format!("{} already exists", address::name(&address)),
                            detail: "Saving replaces it.".into(),
                            answers: vec!["Overwrite", "Cancel"],
                        };
                        self.ask(Ask::Overwrite { address, temp }, question);
                    }
                    Poll::Failed(failure) => {
                        let _ = std::fs::remove_file(temp);
                        self.fail(ctx.session, &failure.message);
                    }
                    _ => match address::local_path(&address) {
                        Some(path) => {
                            ctx.session.stage_request = Some(StageRequest::Adopt { path });
                            self.job = Job::Adopting { address, temp };
                        }
                        None => {
                            let _ = std::fs::remove_file(temp);
                            self.close();
                            ctx.session.said = Some(format!(
                                "Uploaded a copy as {}. The stage stays on {}",
                                address::name(&address),
                                self.doc.name
                            ));
                        }
                    },
                }
            }
            Job::Adopting { address, temp } => match ctx.session.stage_reply.take() {
                None => self.job = Job::Adopting { address, temp },
                Some(reply) => {
                    let _ = std::fs::remove_file(temp);
                    match reply {
                        Err(why) => self.fail(ctx.session, &why),
                        Ok(()) => {
                            let next = self.next.take();
                            self.close();
                            if let Some(lease) = self.doc.lease.take() {
                                if let Some(store) = self.store() {
                                    store.release(lease);
                                }
                            }
                            if let Some(dir) = self.doc.named.take() {
                                let _ = std::fs::remove_dir_all(dir);
                            }
                            self.doc.name = address::name(&address);
                            self.doc.address = address;
                            self.doc.remote = false;
                            self.doc.known = false;
                            self.looked = 0;
                            ctx.session.saves += 1;
                            // The editor stays with the root layer.
                            self.text.root_moved(ctx.scene.text_layers());
                            let mut said = format!("Saved as {}", self.doc.name);
                            if self.text.unapplied() {
                                said.push_str(&self.still_typed());
                            }
                            ctx.session.said = Some(said);
                            if let Some(then) = next {
                                self.leave(ctx, then);
                            }
                        }
                    }
                }
            },
        }
    }

    /// One frame's look at the storage and at what the app answered.
    fn tick(&mut self, ctx: &mut ToolContext<'_>) {
        let stage = self.live_stage();
        self.live.tick(ctx, &stage);
        self.start_desk(ctx.session);
        if !matches!(self.desk, Desk::Open(_)) {
            return;
        }
        self.sync_doc(ctx);
        self.poll_stats();
        self.poll_listing();
        self.advance(ctx);
        if self.looked == 0 && !self.busy() {
            let layers = ctx.scene.file_layers();
            if !layers.is_empty() {
                self.layers = layers;
            }
        }
        self.looked = (self.looked + 1) % LOOK_EVERY;
        if let Some(command) = self.deferred.take() {
            if let Err(error) = self.run(ctx, command) {
                ctx.session.said = Some(error.reason());
            }
        }
    }

    fn typed_address(&mut self, ctx: &mut ToolContext<'_>, text: &str) {
        let Some(panel) = self.browser.as_ref() else {
            return;
        };
        let purpose = panel.purpose;
        let base = address::local_path(&panel.location).unwrap_or_default();
        let normal = match self.store() {
            Some(store) => store.normalize(text.trim(), &base).map_err(|e| e.message),
            None => Err("The storage is still starting".to_string()),
        };
        let found = match normal {
            Ok(found) => found,
            Err(why) => {
                if let Some(panel) = self.panel() {
                    panel.error = Some(why);
                }
                return;
            }
        };
        let name = address::name(&found);
        if !address::is_usd(&name) || found.ends_with('/') {
            let directory = format!("{}/", found.trim_end_matches('/'));
            return self.go(&directory);
        }
        match purpose {
            Purpose::SaveAs => {
                self.go(&address::parent(&found).unwrap_or_default());
                if let Some(panel) = self.panel() {
                    panel.name.set_text(&name);
                    panel.ask_name();
                }
            }
            _ => self.begin_open(ctx, found),
        }
    }

    fn act(&mut self, ctx: &mut ToolContext<'_>, act: Act) {
        match act {
            Act::Nothing => {}
            Act::Close => self.close(),
            Act::Up => {
                let above = self
                    .browser
                    .as_ref()
                    .and_then(|b| address::parent(&b.location))
                    .unwrap_or_default();
                self.go(&above);
            }
            Act::Places => self.go(""),
            Act::Go(location) => self.go(&location),
            Act::Pick(index) => {
                let Some(panel) = self.panel() else {
                    return;
                };
                let Some(row) = panel.rows().get(index).cloned() else {
                    return;
                };
                if panel.purpose == Purpose::SaveAs {
                    panel.name.set_text(&row.name);
                    panel.ask_name();
                    panel.error = None;
                } else if !self.busy() {
                    self.begin_open(ctx, row.address);
                }
            }
            Act::FocusAddress => {
                if let Some(panel) = self.panel() {
                    panel.open_field(Focus::Address);
                }
            }
            Act::FocusName => {
                if let Some(panel) = self.panel() {
                    panel.open_field(Focus::Name);
                }
            }
            Act::Confirm => self.confirm_save_as(ctx),
            Act::Answer(index) => self.answer(ctx, index),
        }
    }

    fn run(&mut self, ctx: &mut ToolContext<'_>, command: &'static str) -> Result<bool> {
        if self.busy() {
            ctx.session.said = Some("Still working on the last one".into());
            return Ok(true);
        }
        match command {
            "file.open" if self.live.holds_stage() => {
                ctx.session.said =
                    Some("Leave the live session before opening another stage".into())
            }
            "file.new" if self.live.holds_stage() => {
                ctx.session.said = Some("Leave the live session before starting a new stage".into())
            }
            "file.open" => self.open_panel(Purpose::Open),
            "file.save_as" => self.open_panel(Purpose::SaveAs),
            _ if !matches!(self.desk, Desk::Open(_)) => self.deferred = Some(command),
            "file.new" => {
                self.close();
                self.leave(ctx, Then::New);
            }
            _ => {
                self.close();
                self.start_save(ctx, None);
            }
        }
        Ok(true)
    }

    /// Opens one of the recent files, by its place in the list.
    fn open_recent(&mut self, ctx: &mut ToolContext<'_>, index: usize) {
        if self.busy() {
            ctx.session.said = Some("Still working on the last one".into());
        } else if self.live.holds_stage() {
            ctx.session.said = Some("Leave the live session before opening another stage".into());
        } else if let Some(address) = self.recent.get(index) {
            self.close();
            self.begin_open(ctx, address);
        }
    }
}

impl Drop for Doc {
    fn drop(&mut self) {
        if let Some(dir) = self.named.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl Default for File {
    fn default() -> File {
        File::new()
    }
}

impl Tool for File {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if !INFO.workspaces.contains(&session.workspace) {
            return Vec::new();
        }
        let dirty: Vec<&FileLayer> = self.layers.iter().filter(|l| l.dirty).collect();
        // The opinion debugger is a rigging tool: Animate has no Opinions.
        let animate = session.workspace == "animate";
        let items = ITEMS
            .iter()
            .filter(|(id, _)| !(animate && *id == "file.opinions"))
            .map(|(id, label)| match (*id, dirty.as_slice()) {
                ("file.save", [one]) => MenuItem::new(id, &format!("Save {}", one.name)),
                ("file.save", [_, _, ..]) => {
                    MenuItem::new(id, &format!("Save {} layers", dirty.len()))
                }
                ("file.new", _) => MenuItem::new(id, label).with_icon(Icon::Plus),
                ("file.recent", _) => {
                    // With none it still has its place, and says so.
                    let files = self.recent.labels(&self.doc.address);
                    let files = files.iter().enumerate();
                    let files = files
                        .map(|(i, name)| MenuItem::new(&format!("file.recent.{i}"), name))
                        .collect();
                    MenuItem::submenu(id, label, files).with_icon(Icon::Clock)
                }
                _ => MenuItem::new(id, label),
            })
            .collect();
        vec![MenuItem::submenu("file", "File", items)]
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        self.recent.look();
        if INFO.workspaces.contains(&ctx.session.workspace) && !self.busy() {
            let layers = ctx.scene.file_layers();
            if !layers.is_empty() {
                self.layers = layers;
            }
        }
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        if let Some(index) = command.strip_prefix("file.recent.") {
            if let Ok(index) = index.parse() {
                self.open_recent(ctx, index);
            }
            return Ok(true);
        }
        match command {
            "file.new" => self.run(ctx, "file.new"),
            "file.recent" => {
                ctx.session.said = Some("No recent files yet".into());
                Ok(true)
            }
            "file.open" => self.run(ctx, "file.open"),
            "file.save" => self.run(ctx, "file.save"),
            "file.save_as" => self.run(ctx, "file.save_as"),
            // The window's close button.
            "file.quit" if matches!(self.job, Job::SaveCheck { .. } | Job::Saving { .. }) => {
                self.quit_next = true;
                Ok(true)
            }
            "file.quit" if self.busy() => {
                ctx.session.said = Some("Still working on the last one".into());
                Ok(true)
            }
            "file.quit" => {
                if self.ask.is_none() {
                    self.close();
                    self.leave(ctx, Then::Quit);
                }
                Ok(true)
            }
            "file.edit_text" => {
                if self.text.is_open() && self.text.undocked() {
                    // In a window of its own: that window comes forward.
                    ctx.session.undocked.raise = Some(Panel::Text);
                } else if self.text.is_open() && self.text.has_keys() {
                    self.text.key(ctx, &KeyChord::plain("escape"));
                } else {
                    self.close();
                    self.text.open(ctx, None);
                }
                Ok(true)
            }
            // The layer opinions tool's.
            "file.opinions" => Ok(false),
            "file.live" => {
                self.close();
                self.live.show();
                Ok(true)
            }
            "dismiss" if self.browser.is_some() => {
                self.close();
                Ok(true)
            }
            "dismiss" if self.live.is_open() => {
                self.live.close();
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        let pane = ctx.view.rect;
        if self.browser.is_none() && self.live.is_open() {
            let busy = self.busy();
            self.live.gesture(ctx, gesture, busy);
            return Ok(true);
        }
        let Some(panel) = self.browser.as_mut() else {
            return Ok(self.text.gesture(ctx, gesture, false));
        };
        match gesture {
            Gesture::Tap { position, .. } => match panel.hit(pane, *position) {
                // A tap off the panel puts it away.
                None => self.close(),
                Some(act) => {
                    if act != Act::FocusAddress && act != Act::FocusName {
                        panel.focus = Focus::None;
                    }
                    self.act(ctx, act);
                }
            },
            Gesture::Scroll { lines, .. } => panel.scroll(pane, *lines),
            Gesture::DragBegin { point, .. } => panel.drag_begin(pane, point.position),
            Gesture::Drag { point, .. } => panel.drag_to(pane, point.position, false),
            Gesture::DragEnd { point, .. } => panel.drag_to(pane, point.position, true),
            _ => {}
        }
        Ok(true)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        self.tick(ctx);
        if self.text.tick(ctx) == text_editor::Outcome::Save {
            self.run(ctx, "file.save")?;
        }
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.text.draw(
            &mut list,
            viewport.rect,
            &mut viewport.claims,
            &mut ctx.session.undocked,
        );
        viewport.editor_overlay = list;
        if let Some(panel) = &self.browser {
            let mut list = std::mem::take(&mut viewport.editor_overlay);
            panel.draw(&mut list, viewport.rect);
            viewport.editor_overlay = list;
            viewport.dim_scene = viewport.dim_scene.max(0.45);
            // The whole pane is the panel's while it is open: a tap off it
            // closes it and reaches nothing behind.
            viewport.claims.push(viewport.rect);
        } else if self.live.is_open() {
            let mut list = std::mem::take(&mut viewport.editor_overlay);
            self.live.draw(&mut list, viewport.rect);
            viewport.editor_overlay = list;
            viewport.dim_scene = viewport.dim_scene.max(0.45);
            viewport.claims.push(viewport.rect);
        }
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.browser
            .as_ref()
            .is_some_and(|b| b.focus != Focus::None)
            || (self.browser.is_none() && self.live.wants_text())
    }

    fn wants_keys(&self) -> bool {
        self.browser.is_none()
            && !self.live.is_open()
            && self.text.has_keys()
            && !self.text.undocked()
    }

    fn on_key(&mut self, ctx: &mut ToolContext<'_>, chord: &KeyChord) -> Result<()> {
        self.text.key(ctx, chord);
        Ok(())
    }

    fn front(&self) -> bool {
        self.text.is_open() && !self.text.undocked()
    }

    fn blur(&mut self, pane: Rect, position: Vec2) {
        self.text.blur(pane, position);
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(panel) = self.browser.as_mut() else {
            if self.live.is_open() {
                let busy = self.busy();
                return Ok(self.live.text(ctx, input, busy));
            }
            if self.text.has_keys() && !self.text.undocked() {
                self.text.text(ctx, input);
                return Ok(true);
            }
            return Ok(false);
        };
        match panel.text(input) {
            Typed::Editing => {}
            Typed::Cancel => self.close(),
            Typed::Name => self.confirm_save_as(ctx),
            Typed::Address(text) => self.typed_address(ctx, &text),
        }
        Ok(true)
    }

    fn modal(&self) -> bool {
        self.browser.is_some() || self.live.is_open()
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        if what.starts_with("text:") {
            // In its own window the panel is reached there.
            if self.text.undocked() {
                return None;
            }
            return self.text.target(pane, what);
        }
        if what.starts_with("live:") {
            return self.live.target(pane, what);
        }
        self.browser.as_mut()?.target(pane, what)
    }

    fn windows(&self) -> &'static [Panel] {
        &[Panel::Text]
    }

    fn window_shown(&self, _session: &Session, panel: Panel) -> bool {
        panel == Panel::Text && self.text.is_open()
    }

    fn draw_window(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        list: &mut ovrig_types::draw::DrawList,
    ) -> Result<()> {
        if panel == Panel::Text {
            self.text.draw_window(list, ctx.view.rect);
        }
        Ok(())
    }

    fn window_gesture(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        gesture: &Gesture,
    ) -> Result<bool> {
        Ok(panel == Panel::Text && self.text.gesture(ctx, gesture, true))
    }

    fn window_keys(&self, panel: Panel) -> bool {
        panel == Panel::Text && self.text.is_open()
    }

    fn window_key(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        chord: &KeyChord,
    ) -> Result<bool> {
        // Ctrl+Tab goes round the workspaces from here too.
        let ring = chord.ctrl && chord.key == "tab";
        if panel != Panel::Text || !self.text.is_open() || ring {
            return Ok(false);
        }
        self.text.window_key(ctx, chord);
        Ok(true)
    }

    fn window_text(
        &mut self,
        ctx: &mut ToolContext<'_>,
        panel: Panel,
        input: &TextInput,
    ) -> Result<bool> {
        if panel != Panel::Text || !self.text.is_open() {
            return Ok(false);
        }
        self.text.window_text(ctx, input);
        Ok(true)
    }

    fn window_focus(&mut self, panel: Panel, focused: bool) {
        if panel == Panel::Text {
            self.text.window_focus(focused);
        }
    }

    fn window_target(&mut self, panel: Panel, rect: Rect, what: &str) -> Option<Vec2> {
        if panel != Panel::Text || !self.text.undocked() {
            return None;
        }
        self.text.target(rect, what)
    }

    fn describe(&self) -> Option<String> {
        let storage = match (&self.desk, &self.fallback) {
            (Desk::Open(_), Some(_)) => "fallback",
            (Desk::Open(store), None) => store.name(),
            (Desk::Starting(_), _) => "starting",
            (Desk::Closed, _) => "off",
        };
        let mut out = format!(
            "storage={storage} doc={} remote={} job={} dirty={}",
            self.doc.name.replace(' ', "_"),
            self.doc.remote,
            self.job.word(),
            self.layers.iter().filter(|l| l.dirty).count(),
        );
        match &self.browser {
            Some(panel) => out.push_str(&format!(" {}", panel.describe())),
            None => out.push_str(" panel=closed"),
        }
        out.push(' ');
        out.push_str(&self.text.describe());
        out.push(' ');
        out.push_str(&self.live.describe());
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::Transaction;
    use ovrig_live::{FakeLive, Live};
    use ovrig_render::NullRenderer;
    use ovrig_scene::{NullScene, Scene};
    use ovrig_storage::FsStorage;
    use ovrig_types::draw::PrimKind;
    use ovrig_types::{PointerDevice, TimeRange};
    use std::path::PathBuf;
    use std::sync::mpsc::{channel, Receiver, Sender};

    /// What a test asks of the service the panel owns.
    enum Order {
        Seed(String, String, bool),
        PeerJoins(String, String),
    }

    /// A scripted service the panel owns. The test that made it tells it
    /// what else happens at the service, which it takes in before it next
    /// does anything, and hears back every command it has been given.
    struct Shared {
        service: FakeLive,
        orders: Receiver<Order>,
        calls: Sender<Vec<String>>,
    }

    impl Shared {
        fn service(&mut self) -> &mut FakeLive {
            for order in self.orders.try_iter() {
                match order {
                    Order::Seed(key, name, has_layer) => {
                        self.service.seed(&key, &name, has_layer);
                    }
                    Order::PeerJoins(user, app) => self.service.peer_joins(&user, &app),
                }
            }
            &mut self.service
        }

        /// Runs a command and tells the test of it.
        fn call<T>(&mut self, run: impl FnOnce(&mut FakeLive) -> T) -> T {
            let out = run(self.service());
            let _ = self.calls.send(self.service.calls.clone());
            out
        }
    }

    impl Live for Shared {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn connect(
            &mut self,
            endpoint: &ovrig_live::Endpoint,
            base_key: &str,
        ) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.connect(endpoint, base_key))
        }
        fn disconnect(&mut self) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.disconnect())
        }
        fn list_sessions(&mut self, base_key: &str) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.list_sessions(base_key))
        }
        fn create_session(&mut self, base_key: &str, name: &str) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.create_session(base_key, name))
        }
        fn join(&mut self, session_uri: &str) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.join(session_uri))
        }
        fn leave(&mut self) -> Result<ovrig_live::Ticket> {
            self.call(|service| service.leave())
        }
        fn poll(&mut self) -> bool {
            self.call(|service| service.poll())
        }
        fn state(&self) -> &ovrig_live::State {
            self.service.state()
        }
        fn ticket(&self, ticket: ovrig_live::Ticket) -> ovrig_live::Outcome {
            self.service.ticket(ticket)
        }
    }

    /// The test's hand on a [`Shared`] service.
    struct Hand {
        orders: Sender<Order>,
        told: Receiver<Vec<String>>,
        calls: std::cell::RefCell<Vec<String>>,
    }

    impl Hand {
        /// A session the service already has for a stage.
        fn seed(&self, base_key: &str, name: &str, has_layer: bool) {
            let _ = self
                .orders
                .send(Order::Seed(base_key.into(), name.into(), has_layer));
        }

        /// Someone else joins the session this program is in.
        fn peer_joins(&self, user: &str, app: &str) {
            let _ = self.orders.send(Order::PeerJoins(user.into(), app.into()));
        }

        /// Every command the service has been given, in order.
        fn calls(&self) -> Vec<String> {
            if let Some(newest) = self.told.try_iter().last() {
                *self.calls.borrow_mut() = newest;
            }
            self.calls.borrow().clone()
        }
    }

    /// The tool over real files in a directory of the test's own, with the
    /// part of the app that answers a stage request.
    struct Bench {
        tool: File,
        scene: NullScene,
        session: Session,
        viewport: Viewport,
        dir: PathBuf,
        requests: Vec<StageRequest>,
        /// What the app's part answers a join with, when it is to fail.
        refuse_join: Option<String>,
        /// Whether the scene joins as a session that cannot carry curves.
        without_curves: bool,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            Bench::build(name, None)
        }

        /// A bench whose live panel talks to `service`.
        fn live(name: &str, service: FakeLive) -> (Bench, Hand) {
            let (orders, taken) = channel();
            let (tell, told) = channel();
            let shared = Shared {
                service,
                orders: taken,
                calls: tell,
            };
            let hand = Hand {
                orders,
                told,
                calls: Default::default(),
            };
            (Bench::build(name, Some(Box::new(shared))), hand)
        }

        fn build(name: &str, live: Option<Box<dyn Live + Send>>) -> Bench {
            let dir =
                std::env::temp_dir().join(format!("ovrig_file_tool_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("shot")).unwrap();
            let mut scene = NullScene::new();
            scene.keep_files(&dir.join("shot")).unwrap();
            std::fs::write(dir.join("shot/notes.txt"), "not a layer").unwrap();
            let mut session = Session::new(TimeRange::default());
            session.workspace = "rig.rig";
            let tool =
                File::with_storage(Box::new(FsStorage::inline()), Dirs::under(&dir.join("app")));
            let tool = match live {
                Some(client) => tool.with_live(client),
                None => tool,
            };
            let viewport = Viewport::new(Box::new(NullRenderer::new(1600, 804)), 1600, 804);
            let mut bench = Bench {
                tool,
                scene,
                session,
                viewport,
                dir,
                requests: Vec::new(),
                refuse_join: None,
                without_curves: false,
            };
            bench.frames(2);
            bench
        }

        /// A frame: the tool draws, then the app's part carries out what
        /// it asked for.
        fn frame(&mut self) {
            self.viewport.claims.clear();
            self.viewport.editor_overlay = Default::default();
            let view = self.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            self.tool.draw(&mut ctx, &mut self.viewport).unwrap();
            if let Some(request) = self.session.stage_request.take() {
                let reply = match &request {
                    StageRequest::Open { layer } if layer.is_empty() => {
                        self.scene.drop_root_file();
                        Ok(())
                    }
                    StageRequest::Open { layer } => std::fs::metadata(layer)
                        .map(|_| ())
                        .map_err(|e| e.to_string()),
                    StageRequest::Save { layers } => {
                        self.scene.save_layers(layers).map_err(|e| e.message)
                    }
                    StageRequest::Export { to, anchor } => {
                        self.scene.export_root(to, anchor).map_err(|e| e.message)
                    }
                    StageRequest::Adopt { path } => {
                        self.scene.adopt_root(path).map_err(|e| e.message)
                    }
                    StageRequest::JoinLive { layer_uri, create } => match &self.refuse_join {
                        Some(why) => Err(why.clone()),
                        None => self
                            .scene
                            .join_live(&ovrig_scene::LiveJoin {
                                layer_uri: layer_uri.clone(),
                                create: *create,
                                stand_in: false,
                                without_curves: self.without_curves,
                            })
                            .map_err(|e| e.message),
                    },
                    StageRequest::LeaveLive => self.scene.leave_live().map_err(|e| e.message),
                };
                self.requests.push(request);
                self.session.stage_reply = Some(reply);
            }
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                self.frame();
            }
        }

        fn command(&mut self, id: &str) -> Result<bool> {
            let view = self.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            let taken = self.tool.on_command(&mut ctx, id);
            self.frames(3);
            taken
        }

        fn tap_at(&mut self, position: Vec2) {
            let view = self.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            let tap = Gesture::Tap {
                device: PointerDevice::Pen,
                position,
                modifiers: Default::default(),
            };
            assert!(self.tool.on_gesture(&mut ctx, &tap).unwrap());
            self.frames(4);
        }

        fn tap(&mut self, what: &str) {
            let pane = self.viewport.rect;
            let at = self
                .tool
                .target(pane, what)
                .unwrap_or_else(|| panic!("{what} is on the panel: {}", self.line()));
            self.tap_at(at);
        }

        fn type_text(&mut self, text: &str, submit: bool) {
            let view = self.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            assert!(self.tool.wants_text());
            self.tool
                .on_text(&mut ctx, &TextInput::Insert(text.into()))
                .unwrap();
            if submit {
                self.tool.on_text(&mut ctx, &TextInput::Submit).unwrap();
            }
            self.frames(4);
        }

        fn edit(&mut self) {
            let edit = Transaction {
                label: "Edit".into(),
                commands: Vec::new(),
            };
            self.scene.apply(&edit).unwrap();
        }

        fn line(&self) -> String {
            self.tool.describe().unwrap()
        }

        fn has(&self, words: &str) -> bool {
            let line = self.line();
            let found: Vec<&str> = line.split(' ').collect();
            words.split(' ').all(|w| found.contains(&w))
        }

        fn dirty(&mut self) -> Vec<String> {
            self.scene
                .file_layers()
                .into_iter()
                .filter(|l| l.dirty)
                .map(|l| l.name)
                .collect()
        }

        fn said(&mut self) -> String {
            self.session.said.take().unwrap_or_default()
        }

        /// Every text the last frame drew on the panels.
        fn drawn(&self) -> Vec<String> {
            let list = &self.viewport.editor_overlay;
            list.prims
                .iter()
                .filter(|p| p.kind == PrimKind::Text)
                .map(|p| list.text[p.first as usize..(p.first + p.count) as usize].to_string())
                .collect()
        }

        fn key(&self) -> String {
            self.tool.doc.address.clone()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn the_file_wedge_is_on_every_menu_and_animates_has_no_opinions() {
        let mut session = Session::new(TimeRange::default());
        let tool = File::new();
        for workspace in ["rig.prim_layer", "rig.rig", "rig.graph"] {
            session.workspace = workspace;
            let items = tool.menu_items(&session);
            assert_eq!(items.len(), 1, "{workspace}");
            assert_eq!(items[0].label, "File");
            let ids: Vec<&str> = items[0].children.iter().map(|i| i.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "file.new",
                    "file.open",
                    "file.recent",
                    "file.save",
                    "file.save_as",
                    "file.edit_text",
                    "file.opinions",
                    "file.live"
                ]
            );
        }
        session.workspace = "animate";
        let items = tool.menu_items(&session);
        let ids: Vec<&str> = items[0].children.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "file.new",
                "file.open",
                "file.recent",
                "file.save",
                "file.save_as",
                "file.edit_text",
                "file.live"
            ]
        );
        assert!(crate::catalogue()
            .iter()
            .any(|t| t.info().id == "file" && t.info().workspaces.contains(&"animate")));
    }

    #[test]
    fn live_session_is_an_item_of_every_menu_and_no_tab() {
        let mut session = Session::new(TimeRange::default());
        let (bench, _service) = Bench::live("live_menu", FakeLive::answering());
        let live = |session: &Session| {
            bench
                .tool
                .menu_items(session)
                .iter()
                .flat_map(|item| item.children.iter())
                .any(|item| item.id == "file.live" && item.label == "Live session")
        };
        for workspace in INFO.workspaces {
            session.workspace = workspace;
            assert!(live(&session), "{workspace}");
        }
        session.workspace = "nowhere";
        assert!(!live(&session));
        // The panel is the File tool's: there is no tool or workspace of
        // its own for the Tab ring to hold.
        assert!(!crate::catalogue()
            .iter()
            .any(|t| t.info().id.contains("live") || t.info().name.contains("Live")));
    }

    #[test]
    fn the_storage_is_not_opened_until_a_workspace_with_the_tool_draws() {
        let mut tool = File::new();
        let mut session = Session::new(TimeRange::default());
        session.workspace = "nowhere";
        tool.start_desk(&session);
        assert!(
            matches!(tool.desk, Desk::Closed),
            "a workspace without it opens none"
        );
        assert!(tool.describe().unwrap().contains("storage=off"));
        session.workspace = "rig.rig";
        // Kept out of the user's own directories.
        tool.dirs = Dirs::under(&std::env::temp_dir().join("ovrig_file_tool_desk"));
        tool.start_desk(&session);
        assert!(!matches!(tool.desk, Desk::Closed));
        while !matches!(tool.desk, Desk::Open(_)) {
            std::thread::yield_now();
            tool.start_desk(&session);
        }
    }

    #[test]
    fn other_tools_commands_are_left_to_them() {
        let mut bench = Bench::new("others");
        assert!(!bench.command("file.opinions").unwrap(), "another tool's");
        assert!(!bench.command("gizmo.rotate").unwrap());
    }

    #[test]
    fn the_live_panel_connects_creates_joins_and_leaves_by_taps() {
        let (mut bench, service) = Bench::live("live_flow", FakeLive::answering());
        let key = bench.key();
        assert!(key.ends_with("/shot/shot.usda"), "{key}");
        service.seed(&key, "Blocking", true);
        service.seed("file:///another.usda", "Elsewhere", true);
        assert!(bench.has("live=closed conn=off joined=none"));

        assert!(bench.command("file.live").unwrap());
        assert!(bench.tool.modal());
        assert!(
            bench.has("live=open client=fake conn=off endpoint=localhost:50001 token=no"),
            "{}",
            bench.line()
        );
        assert_eq!(bench.viewport.claims, vec![bench.viewport.rect]);
        let remembered = bench.dir.join("app/state/live_endpoint.txt");
        assert!(!remembered.exists());

        // Connect lists the sessions of this stage and no other's.
        bench.tap("live:connect");
        assert!(
            bench.has("conn=connected sessions=1 session=Blocking wait=none"),
            "{}",
            bench.line()
        );
        assert_eq!(
            std::fs::read_to_string(&remembered).unwrap(),
            "localhost:50001"
        );
        assert!(bench.drawn().iter().any(|t| t == "Disconnect"));

        // A name and Create make another; a tap on it joins.
        bench.tap("live:create");
        assert!(bench.has("sessions=1 live_focus=name"), "{}", bench.line());
        bench.type_text("Review", true);
        assert!(
            bench.has("sessions=2 session=Review live_focus=none"),
            "{}",
            bench.line()
        );
        bench.tap("live:session:Review");
        bench.frames(4);
        assert!(
            bench.has("joined=Review people=1 curves=yes"),
            "{}",
            bench.line()
        );
        let joined = bench.requests.last().cloned();
        assert!(
            matches!(&joined, Some(StageRequest::JoinLive { layer_uri, create: true })
                if layer_uri.ends_with("/root.live")),
            "{joined:?}"
        );
        assert!(bench.scene.live_joined());
        assert_eq!(bench.session.live_session.as_deref(), Some("Review"));
        assert_eq!(bench.said(), "Joined Review: edits go to the session");
        assert!(bench.drawn().iter().any(|t| t == "Leave"));

        // Edits are the session's: no file is unsaved, Save has nothing to
        // write and Open waits for the leave.
        bench.edit();
        bench.frames(2);
        assert!(bench.dirty().is_empty());
        bench.command("file.save").unwrap();
        assert!(bench
            .said()
            .starts_with("Nothing to save: edits made in the session"));
        bench.command("file.open").unwrap();
        assert_eq!(
            bench.said(),
            "Leave the live session before opening another stage"
        );
        assert!(bench.has("panel=closed"));

        // Someone else joins and shows up; the panel put away keeps the
        // session.
        service.peer_joins("Mika", "Kit");
        bench.command("file.live").unwrap();
        assert!(bench.has("people=2"), "{}", bench.line());
        assert!(bench.drawn().iter().any(|t| t == "Mika"));
        bench.command("dismiss").unwrap();
        assert!(bench.has("live=closed joined=Review"));
        assert_eq!(bench.session.live_session.as_deref(), Some("Review"));

        bench.command("file.live").unwrap();
        bench.tap("live:leave");
        bench.frames(4);
        assert!(
            bench.has("joined=none conn=connected wait=none"),
            "{}",
            bench.line()
        );
        assert_eq!(bench.requests.last(), Some(&StageRequest::LeaveLive));
        assert!(!bench.scene.live_joined());
        assert_eq!(bench.session.live_session, None);
        assert_eq!(bench.said(), "Left Review");
        let calls = service.calls();
        let words: Vec<&str> = calls
            .iter()
            .map(|c| c.split(' ').next().unwrap_or(""))
            .collect();
        assert_eq!(words, ["connect", "create", "join", "leave"]);
        // The next to join finds the layer the first one started.
        bench.tap("live:session:Review");
        bench.frames(4);
        assert!(matches!(
            bench.requests.last(),
            Some(StageRequest::JoinLive { create: false, .. })
        ));
    }

    #[test]
    fn nothing_answering_says_so_in_plain_words_and_changes_nothing() {
        let (mut bench, service) = Bench::live("live_closed", FakeLive::silent().after(3));
        let steps = bench.session.history.changes();
        bench.command("file.live").unwrap();
        bench.tap("live:endpoint");
        assert!(bench.has("live_focus=endpoint"));
        bench.type_text("127.0.0.1:59999", true);
        bench.frames(6);
        assert!(
            bench.has(
                "conn=failed wait=none joined=none \
                 live_said=No_Live_Edit_service_answered_at_127.0.0.1:59999"
            ),
            "{}",
            bench.line()
        );
        assert!(bench
            .drawn()
            .iter()
            .any(|t| t == "No Live Edit service answered at 127.0.0.1:59999"));
        // Nothing was asked of the stage, nothing is unsaved, no step was
        // made and the address that did not work is not remembered.
        assert!(bench.requests.is_empty());
        assert!(bench.dirty().is_empty());
        assert_eq!(bench.session.history.changes(), steps);
        assert!(!bench.dir.join("app/state/live_endpoint.txt").exists());
        assert_eq!(service.calls().len(), 1);
        // The buttons that need a connection do nothing.
        bench.tap("live:create");
        bench.tap("live:refresh");
        assert_eq!(service.calls().len(), 1);
        bench.tap_at(Vec2::new(8.0, 8.0));
        assert!(bench.has("live=closed"));
    }

    #[test]
    fn a_token_goes_to_the_service_and_is_shown_and_kept_nowhere() {
        let (mut bench, service) = Bench::live("live_token", FakeLive::wanting("s3cret-token"));
        bench.command("file.live").unwrap();
        bench.tap("live:connect");
        assert!(
            bench.has("conn=failed live_said=The_service_at_localhost:50001_wants_an_access_token"),
            "{}",
            bench.line()
        );
        bench.tap("live:token");
        bench.type_text("s3cret-token", false);
        assert!(bench.has("token=yes live_focus=token"));
        let shown = format!("{:?} {}", bench.drawn(), bench.line());
        assert!(!shown.contains("s3cret"), "{shown}");
        assert!(bench
            .drawn()
            .iter()
            .any(|t| t.chars().count() == 12 && t.chars().all(|c| c == '*')));
        bench.type_text("", true);
        assert!(bench.has("conn=connected"), "{}", bench.line());
        let kept = std::fs::read_to_string(bench.dir.join("app/state/live_endpoint.txt")).unwrap();
        let said = format!(
            "{kept} {:?} {} {:?}",
            bench.drawn(),
            bench.line(),
            service.calls()
        );
        assert!(!said.contains("s3cret"), "{said}");
    }

    #[test]
    fn a_stage_that_refuses_the_sessions_layer_leaves_the_session_again() {
        let (mut bench, service) = Bench::live("live_refused", FakeLive::answering());
        let key = bench.key();
        service.seed(&key, "Blocking", true);
        bench.refuse_join = Some("The session's layer did not open: TIMEOUT".into());
        bench.command("file.live").unwrap();
        bench.tap("live:connect");
        bench.tap("live:session:Blocking");
        bench.frames(6);
        assert!(
            bench.has(
                "joined=none wait=none people=0 \
                 live_said=The_session's_layer_did_not_open:_TIMEOUT"
            ),
            "{}",
            bench.line()
        );
        assert!(!bench.scene.live_joined());
        assert_eq!(bench.session.live_session, None);
        assert_eq!(service.calls().last().map(String::as_str), Some("leave"));
    }

    #[test]
    fn a_session_whose_client_cannot_carry_curves_says_keys_are_refused() {
        let (mut bench, service) = Bench::live("live_no_curves", FakeLive::answering());
        let key = bench.key();
        service.seed(&key, "Blocking", true);
        bench.without_curves = true;
        bench.command("file.live").unwrap();
        bench.tap("live:connect");
        bench.tap("live:session:Blocking");
        bench.frames(6);
        assert!(bench.has("joined=Blocking curves=no"), "{}", bench.line());
        assert_eq!(
            bench.said(),
            "Joined Blocking: this ovlive cannot carry keys, so they are refused"
        );
        assert!(bench.drawn().iter().any(|t| t.contains("Keys are refused")));
    }

    #[test]
    fn a_build_without_the_client_says_so_on_the_panel() {
        // The test build has no ovrigLive behind it.
        let mut bench = Bench::new("live_none");
        assert!(bench.command("file.live").unwrap());
        for _ in 0..2000 {
            if bench.has("client=none") {
                break;
            }
            std::thread::yield_now();
            bench.frame();
        }
        assert!(
            bench.has("live=open client=none conn=off"),
            "{}",
            bench.line()
        );
        assert!(bench
            .drawn()
            .iter()
            .any(|t| t == "This build has no live sessions."));
        bench.tap("live:connect");
        assert!(bench.has("wait=none conn=off"));
        assert!(bench.requests.is_empty());
        bench.tap("live:close");
        assert!(bench.has("live=closed"));
    }

    #[test]
    fn open_starts_in_the_stages_directory_and_walks_up_and_down() {
        let mut bench = Bench::new("browse");
        assert!(bench.has("doc=shot.usda remote=false panel=closed"));
        assert!(bench.command("file.open").unwrap());
        assert!(bench.tool.modal());
        assert!(
            bench.has("panel=open at=shot listing=ready rows=6"),
            "{}",
            bench.line()
        );
        assert!(bench.has("row=shot.usda:usd row=notes.txt:other"));
        assert_eq!(bench.viewport.claims, vec![bench.viewport.rect]);
        // Up, then back down by the folder's row; a file that is no layer
        // does nothing.
        bench.tap("up");
        assert!(
            bench.has("row=shot:folder row=app:folder"),
            "{}",
            bench.line()
        );
        bench.tap("row:shot");
        assert!(bench.has("at=shot rows=6"));
        bench.tap("row:notes.txt");
        assert!(bench.has("panel=open job=none"));
        assert!(bench.requests.is_empty());
        // Places lists where to start; the trail goes back.
        bench.tap("places");
        assert!(bench.has("at=places listing=ready"), "{}", bench.line());
        // A typed path goes there.
        bench.tap("address");
        assert!(bench.tool.wants_text());
        let shot = bench.dir.join("shot").to_string_lossy().to_string();
        bench.type_text(&shot, true);
        assert!(bench.has("at=shot rows=6 focus=none"), "{}", bench.line());
        bench.tap("address");
        bench.type_text("no/such/place", true);
        assert!(bench.has("listing=failed"), "{}", bench.line());
        // A tap off the panel closes it; so does Escape.
        bench.tap_at(Vec2::new(8.0, 8.0));
        assert!(bench.has("panel=closed"));
        bench.command("file.open").unwrap();
        assert!(bench.command("dismiss").unwrap());
        assert!(!bench.tool.modal());
        assert!(!bench.command("dismiss").unwrap());
    }

    #[test]
    fn a_tap_on_a_stage_opens_it_and_unsaved_edits_are_asked_about_first() {
        let mut bench = Bench::new("open");
        bench.command("file.open").unwrap();
        bench.tap("row:rig.usda");
        let rig = bench
            .dir
            .join("shot/rig.usda")
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(bench.requests, [StageRequest::Open { layer: rig.clone() }]);
        assert!(
            bench.has("doc=rig.usda panel=closed job=none"),
            "{}",
            bench.line()
        );
        assert_eq!(bench.said(), "Opened rig.usda");

        // With an edit unsaved the same tap asks, and Cancel leaves it.
        bench.edit();
        assert_eq!(bench.dirty(), ["shot.usda"]);
        bench.command("file.open").unwrap();
        bench.tap("row:model.usda");
        assert!(bench.has("question=unsaved"), "{}", bench.line());
        assert_eq!(bench.requests.len(), 1);
        bench.tap("answer:2");
        assert!(bench.has("panel=open job=none") && !bench.has("question=unsaved"));
        assert_eq!(bench.requests.len(), 1);
        // Discard opens without saving.
        bench.tap("row:model.usda");
        bench.tap("answer:1");
        assert!(
            matches!(&bench.requests[1], StageRequest::Open { layer } if layer.ends_with("model.usda"))
        );
        assert_eq!(
            bench.dirty(),
            ["shot.usda"],
            "the stand-in scene stays as it was"
        );
        // Save saves, then opens.
        bench.command("file.open").unwrap();
        bench.tap("row:anim.usda");
        bench.tap("answer:0");
        bench.frames(4);
        assert!(matches!(&bench.requests[2], StageRequest::Save { layers } if layers.len() == 1));
        assert!(
            matches!(&bench.requests[3], StageRequest::Open { layer } if layer.ends_with("anim.usda"))
        );
        assert!(bench.dirty().is_empty());
        assert!(bench.has("doc=anim.usda panel=closed"));
    }

    #[test]
    fn closing_the_window_asks_about_unsaved_edits() {
        // Nothing unsaved: it closes.
        let mut bench = Bench::new("quit");
        bench.command("file.quit").unwrap();
        assert!(bench.session.quit);
        // Cancel stays, and nothing is written.
        let mut bench = Bench::new("quit_cancel");
        bench.edit();
        bench.command("file.quit").unwrap();
        assert!(bench.has("question=unsaved panel=ask"), "{}", bench.line());
        assert!(!bench.session.quit);
        bench.tap("answer:2");
        assert!(!bench.session.quit && bench.requests.is_empty());
        assert_eq!(bench.dirty(), ["shot.usda"]);
        // Save writes the layer, then closes.
        bench.command("file.quit").unwrap();
        bench.tap("answer:0");
        bench.frames(4);
        assert!(matches!(&bench.requests[0], StageRequest::Save { layers } if layers.len() == 1));
        assert!(bench.session.quit && bench.dirty().is_empty());
        // Discard closes without writing.
        let mut bench = Bench::new("quit_discard");
        bench.edit();
        bench.command("file.quit").unwrap();
        bench.tap("answer:1");
        assert!(bench.session.quit && bench.requests.is_empty());
    }

    #[test]
    fn closing_the_window_asks_about_text_that_is_not_applied() {
        let mut bench = Bench::new("quit_text");
        bench.command("file.edit_text").unwrap();
        let view = bench.viewport.view().clone();
        let mut ctx = ToolContext {
            session: &mut bench.session,
            scene: &mut bench.scene,
            view: &view,
        };
        bench
            .tool
            .on_text(&mut ctx, &TextInput::Insert("# a note\n".into()))
            .unwrap();
        assert!(bench.tool.text.unapplied());
        // Back to the text keeps the window and the words.
        bench.command("file.quit").unwrap();
        assert!(bench.has("question=unapplied"), "{}", bench.line());
        bench.tap("answer:0");
        assert!(!bench.session.quit && bench.tool.text.unapplied());
        // Discard goes on to the edits no file holds, which it still asks
        // about.
        bench.edit();
        bench.command("file.quit").unwrap();
        bench.tap("answer:1");
        assert!(!bench.tool.text.is_open() && !bench.session.quit);
        assert!(bench.has("question=unsaved"), "{}", bench.line());
        bench.tap("answer:1");
        assert!(bench.session.quit);
    }

    #[test]
    fn save_writes_the_unsaved_layers_and_asks_when_a_file_changed_on_disk() {
        let mut bench = Bench::new("save");
        bench.command("file.save").unwrap();
        assert_eq!(bench.said(), "Nothing to save");
        bench.edit();
        bench.frames(LOOK_EVERY as usize);
        assert!(bench.has("dirty=1"));
        let items = bench.tool.menu_items(&bench.session);
        let save = items[0].children.iter().find(|i| i.id == "file.save");
        assert_eq!(save.unwrap().label, "Save shot.usda");
        bench.command("file.save").unwrap();
        assert!(matches!(&bench.requests[0], StageRequest::Save { layers } if layers.len() == 1));
        assert_eq!(bench.said(), "Saved 1 layer");
        assert!(bench.dirty().is_empty());
        assert!(bench.has("job=none panel=closed"));

        // Someone else writes the file; the next save asks.
        bench.edit();
        std::fs::write(bench.dir.join("shot/shot.usda"), "#usda 1.0\n# theirs\n").unwrap();
        bench.command("file.save").unwrap();
        assert!(bench.has("question=changed panel=ask"), "{}", bench.line());
        assert_eq!(bench.requests.len(), 1);
        bench.tap("answer:1");
        assert!(bench.has("panel=closed job=none"));
        assert_eq!(bench.dirty(), ["shot.usda"]);
        assert_eq!(bench.requests.len(), 1, "Cancel saves nothing");
        bench.command("file.save").unwrap();
        bench.tap("answer:0");
        assert_eq!(bench.requests.len(), 2);
        assert!(bench.dirty().is_empty());
        // Its own save is not another's change.
        bench.edit();
        bench.command("file.save").unwrap();
        assert_eq!(bench.requests.len(), 3);
        assert!(bench.has("panel=closed"));
    }

    #[test]
    fn a_new_stage_saves_through_save_as_and_then_goes_on() {
        // Save asks for a name even before the first edit.
        let mut bench = Bench::new("untitled");
        bench.scene.drop_root_file();
        bench.tool.doc = Doc::default();
        bench.frames(2);
        assert_eq!(bench.key(), "");
        bench.command("file.save").unwrap();
        assert!(
            bench.has("panel=save_as name=untitled.usda"),
            "{}",
            bench.line()
        );
        assert_eq!(bench.said(), "");
        bench.tap("close");
        // Save on the way out does too, and closes the window after.
        bench.edit();
        bench.command("file.quit").unwrap();
        bench.tap("answer:0");
        assert!(bench.has("panel=save_as"), "{}", bench.line());
        assert!(!bench.session.quit && bench.dirty() == ["untitled.usda"]);
        let shot = bench.dir.join("shot").to_string_lossy().replace('\\', "/");
        bench
            .tool
            .browser
            .as_mut()
            .unwrap()
            .go(&format!("file:///{}/", shot.trim_start_matches('/')));
        bench.frames(2);
        bench.tap("name");
        bench.type_text("first", true);
        bench.frames(4);
        assert!(bench.dir.join("shot/first.usda").exists());
        assert!(bench.dirty().is_empty() && bench.session.quit);
        assert!(bench.key().ends_with("/shot/first.usda"));
    }

    #[test]
    fn new_asks_about_unsaved_edits_and_starts_a_stage_with_no_file() {
        let mut bench = Bench::new("new");
        bench.edit();
        bench.command("file.new").unwrap();
        assert!(bench.has("question=unsaved"), "{}", bench.line());
        assert!(bench.requests.is_empty());
        bench.tap("answer:2");
        assert!(bench.has("panel=closed") && bench.requests.is_empty());
        assert!(bench.key().ends_with("/shot/shot.usda"));
        // Save keeps the edits first, then the stage is a new one.
        bench.command("file.new").unwrap();
        bench.tap("answer:0");
        bench.frames(4);
        assert!(matches!(&bench.requests[0], StageRequest::Save { .. }));
        let new = StageRequest::Open {
            layer: String::new(),
        };
        assert_eq!(bench.requests[1], new);
        assert_eq!(bench.key(), "");
        assert!(bench.has("doc=untitled.usda job=none"), "{}", bench.line());
        assert_eq!(bench.said(), "A new stage. Save as gives it a file");
    }

    #[test]
    fn the_files_opened_and_saved_last_are_under_recent() {
        let mut bench = Bench::new("recent");
        let labels = |bench: &mut Bench| -> Vec<String> {
            let view = bench.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut bench.session,
                scene: &mut bench.scene,
                view: &view,
            };
            bench.tool.menu_opening(&mut ctx);
            let menu = bench.tool.menu_items(&bench.session);
            let recent = menu[0].children.iter().find(|i| i.id == "file.recent");
            let files = &recent.unwrap().children;
            files.iter().map(|i| i.label.clone()).collect()
        };
        // The stage the app started with counts as opened.
        assert_eq!(labels(&mut bench), ["shot.usda (current)"]);
        bench.command("file.open").unwrap();
        bench.tap("row:rig.usda");
        // The stand-in scene stays on shot.usda; the tool has moved on.
        bench.frames(2);
        assert_eq!(labels(&mut bench), ["rig.usda (current)", "shot.usda"]);
        bench.command("file.recent.1").unwrap();
        assert!(matches!(
            bench.requests.last(),
            Some(StageRequest::Open { layer }) if layer.ends_with("/shot.usda")
        ));
        assert_eq!(labels(&mut bench), ["shot.usda (current)", "rig.usda"]);
        // It is kept for the next start, and a file that is gone is left out.
        let again = recent::Recent::new(&bench.dir.join("app/state"));
        assert_eq!(again.labels(""), ["shot.usda", "rig.usda"]);
        std::fs::remove_file(bench.dir.join("shot/rig.usda")).unwrap();
        assert_eq!(labels(&mut bench), ["shot.usda (current)"]);
    }

    #[test]
    fn closing_the_save_as_of_a_new_stage_stays() {
        let mut bench = Bench::new("untitled_stay");
        bench.scene.drop_root_file();
        bench.tool.doc = Doc::default();
        bench.edit();
        bench.command("file.quit").unwrap();
        bench.tap("answer:0");
        bench.tap("close");
        assert!(bench.has("panel=closed") && bench.tool.next.is_none());
        assert!(!bench.session.quit);
        assert_eq!(bench.dirty(), ["untitled.usda"]);
    }

    #[test]
    fn a_read_only_layer_is_named_and_the_others_save() {
        let mut bench = Bench::new("locked");
        bench.edit();
        bench.scene.locked = vec![0];
        bench.command("file.save").unwrap();
        assert!(bench.requests.is_empty());
        assert_eq!(
            bench.said(),
            "shot.usda is read-only: its edits are not saved"
        );
        // With another one unsaved that one saves, the notice says both,
        // and the window it was to close stays.
        bench.scene.set_edit_target(1).unwrap();
        bench.edit();
        assert_eq!(bench.dirty().len(), 2);
        bench.command("file.quit").unwrap();
        bench.tap("answer:0");
        bench.frames(4);
        assert_eq!(bench.dirty(), ["shot.usda"]);
        assert!(!bench.session.quit);
        assert_eq!(
            bench.said(),
            "Saved 1 layer. shot.usda is read-only: its edits are not saved"
        );
    }

    #[test]
    fn a_stage_that_is_gone_is_said_before_anything_is_asked() {
        let mut bench = Bench::new("gone");
        bench.edit();
        bench.command("file.open").unwrap();
        std::fs::remove_file(bench.dir.join("shot/rig.usda")).unwrap();
        bench.tap("row:rig.usda");
        assert!(
            bench.has("panel=open error=true") && !bench.has("question=unsaved"),
            "{}",
            bench.line()
        );
        assert!(bench.requests.is_empty());
    }

    #[test]
    fn save_as_asks_before_it_overwrites_and_carries_on_under_the_new_file() {
        let mut bench = Bench::new("save_as");
        bench.edit();
        bench.command("file.save_as").unwrap();
        assert!(
            bench.has("panel=save_as at=shot name=shot.usda"),
            "{}",
            bench.line()
        );
        // The wrong type and an empty name are refused on the panel.
        assert!(bench.has("focus=name"), "{}", bench.line());
        bench.type_text("take.usdc", false);
        bench.tap("save");
        assert!(bench.has("error=true") && bench.requests.is_empty());
        // A tap on a file takes its name: saving over it asks.
        bench.tap("row:anim.usda");
        assert!(bench.has("name=anim.usda") && bench.has("focus=name"));
        bench.tap("save");
        assert!(bench.has("question=overwrite"), "{}", bench.line());
        assert_eq!(
            bench.requests.len(),
            1,
            "the copy is written, the stage not yet moved"
        );
        bench.tap("answer:1");
        assert!(bench.has("panel=save_as job=none") && bench.has("focus=name"));
        assert_eq!(bench.dirty(), ["shot.usda"]);
        // A new name needs no extension and no question.
        bench.type_text("take2", true);
        let take = bench
            .dir
            .join("shot/take2.usda")
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(
            bench.requests.last(),
            Some(&StageRequest::Adopt { path: take.clone() })
        );
        assert!(std::path::Path::new(&take).exists());
        assert!(
            bench.has("doc=take2.usda panel=closed job=none"),
            "{}",
            bench.line()
        );
        assert_eq!(bench.said(), "Saved as take2.usda");
        assert!(bench.dirty().is_empty());
        assert!(bench.scene.file_layers()[0].path.ends_with("take2.usda"));
        // Nothing is left of the copy on its way.
        let left: Vec<_> = std::fs::read_dir(bench.dir.join("app/state"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name() != "recent.txt")
            .collect();
        assert!(left.is_empty(), "{left:?}");
        // Overwrite, when asked, does.
        bench.edit();
        bench.command("file.save_as").unwrap();
        bench.tap("row:rig.usda");
        bench.tap("save");
        bench.tap("answer:0");
        assert!(bench.has("doc=rig.usda panel=closed"), "{}", bench.line());
    }

    #[test]
    fn save_as_keeps_the_text_that_is_not_applied_and_says_so() {
        let mut bench = Bench::new("save_as_text");
        bench.command("file.edit_text").unwrap();
        bench.frames(4);
        let view = bench.viewport.view().clone();
        let mut ctx = ToolContext {
            session: &mut bench.session,
            scene: &mut bench.scene,
            view: &view,
        };
        bench
            .tool
            .on_text(&mut ctx, &TextInput::Insert("# mine".into()))
            .unwrap();
        assert!(bench.tool.text.unapplied(), "{}", bench.line());
        bench.command("file.save_as").unwrap();
        bench.tap("name");
        bench.type_text("take9", true);
        bench.frames(6);
        assert!(bench.tool.text.is_open(), "{}", bench.line());
        assert!(bench.tool.text.unapplied());
        let said = bench.said();
        assert!(
            said.starts_with("Saved as take9.usda") && said.contains("not applied"),
            "{said}"
        );
    }

    #[test]
    fn a_stage_from_a_url_is_read_only_and_offers_save_as() {
        let mut bench = Bench::new("remote");
        bench.tool.doc.remote = true;
        bench.tool.doc.address = "https://example.com/shots/shot.usda".into();
        bench.edit();
        bench.command("file.save").unwrap();
        assert!(bench.has("question=remote remote=true"), "{}", bench.line());
        assert!(bench.requests.is_empty());
        bench.tap("answer:0");
        assert!(bench.has("panel=save_as at=places"), "{}", bench.line());
        // With no folder chosen there is nowhere to save.
        bench.tap("save");
        assert!(bench.has("error=true") && bench.requests.is_empty());
    }
}
