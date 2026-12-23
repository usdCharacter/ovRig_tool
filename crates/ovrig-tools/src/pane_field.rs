//! A text field at the top of the viewport's pane, for a value a menu item
//! asks for: an operator's name, a gizmo's step.
//!
//! The tool that opens one keeps it, sends it what is typed
//! ([`TextField::apply`]) and draws it last; a press on it is the tool's.

use crate::ToolContext;
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_overlay::{layers, TextField, TextFieldLayout};
use ovrig_types::{PathId, Rect, Vec2};
use ovrig_viewport::Viewport;

/// The field's width, and how far under the pane's top edge it is.
const WIDTH: f32 = 260.0;
const TOP: f32 = 48.0;

fn layout(field: &TextField, pane: Rect) -> TextFieldLayout {
    let middle = (pane.min.x + pane.max.x) / 2.0;
    let at = Vec2::new(middle - WIDTH / 2.0, pane.min.y + TOP);
    field.layout(at, WIDTH)
}

/// Whether `at` is on the field.
pub fn over(field: &TextField, pane: Rect, at: Vec2) -> bool {
    layout(field, pane).panel.contains(at)
}

/// Draws the field and claims its place in the pane.
pub fn draw(field: &TextField, pane: Rect, viewport: &mut Viewport) {
    let layout = layout(field, pane);
    field.draw(&mut viewport.editor_overlay, &layout, layers::MENU);
    viewport.claims.push(layout.panel);
}

/// The middle of the field, for a script to tap.
pub fn middle(field: &TextField, pane: Rect) -> Vec2 {
    let field = layout(field, pane).field;
    Vec2::new(
        (field.min.x + field.max.x) / 2.0,
        (field.min.y + field.max.y) / 2.0,
    )
}

/// A rename field: open, or closed and waiting for the scene's answer. A
/// name the scene refuses leaves it open, holding what was typed, for the
/// notice to be read and the name put right.
pub struct Naming {
    prim: PathId,
    was: String,
    /// What is typed.
    pub field: TextField,
    sent: Option<Sent>,
    /// The name refused last.
    refused: Option<String>,
    left: bool,
}

/// A name the scene has not answered for yet.
struct Sent {
    name: String,
    /// `None` for a name that has no path, which is refused.
    renamed: Option<Renamed>,
    /// The undo steps there were: one more says it was taken.
    depth: usize,
}

/// A rename on its way to the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Renamed {
    /// The prim under its old name.
    pub was: PathId,
    /// The prim under its new one.
    pub prim: PathId,
    /// The new name.
    pub name: String,
}

impl Naming {
    /// A field asking for `prim`'s name, holding the one it has.
    pub fn new(prompt: &str, prim: PathId, was: &str) -> Naming {
        Naming {
            prim,
            was: was.to_string(),
            field: TextField::new(prompt, was),
            sent: None,
            refused: None,
            left: false,
        }
    }

    /// Whether the field is on show and has the keyboard. It keeps both
    /// until the scene has answered, or what is typed next would go to the
    /// hotkeys if the name is refused.
    pub fn open(&self) -> bool {
        !self.left
    }

    /// Sends the scene what was typed. Returns false when there is nothing
    /// to send and the field is done with: a name left empty, or as it was,
    /// renames nothing.
    pub fn send(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        if self.sent.is_some() {
            return true;
        }
        let name = self.field.text().trim().to_string();
        if name.is_empty() || name == self.was {
            return false;
        }
        let Ok(path) = ctx.scene.path_text(self.prim) else {
            return false;
        };
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let renamed = ctx.scene.path_id(&format!("{parent}/{name}")).ok();
        let renamed = renamed.map(|prim| Renamed {
            was: self.prim,
            prim,
            name: name.clone(),
        });
        self.sent = Some(Sent {
            name: name.clone(),
            renamed,
            depth: ctx.session.history.undo_depth(),
        });
        ctx.session.commit(
            Transaction {
                label: format!("Rename {} to {name}", self.was),
                commands: vec![Command::RenamePrim {
                    prim: self.prim,
                    name,
                }],
            },
            false,
        );
        true
    }

    /// The pointer or the workspace went elsewhere: what was typed is sent,
    /// unless it was refused before, and the field closes. Returns false
    /// when it is done with.
    pub fn leave(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        self.left = true;
        self.refused.as_deref() != Some(self.field.text().trim()) && self.send(ctx)
    }

    /// Escape: a name already sent is still heard of. Returns false when
    /// the field is done with.
    pub fn cancel(&mut self) -> bool {
        self.left = true;
        self.sent.is_some()
    }

    /// The scene's answer to the name sent, once there is one. `None`
    /// leaves the field as it is; else it is done with, and holds the
    /// rename when it was taken.
    pub fn answer(&mut self, session: &Session) -> Option<Option<Renamed>> {
        if !session.outbox.is_empty() {
            return None;
        }
        let sent = self.sent.take()?;
        if session.history.undo_depth() != sent.depth {
            return Some(sent.renamed);
        }
        self.refused = Some(sent.name);
        self.left.then_some(None)
    }
}

impl Renamed {
    /// The rename is in: a selection of the old name becomes one of the new,
    /// and the status line says what a rename does not reach.
    pub fn landed(&self, session: &mut Session) {
        if session.selection.items().contains(&self.was) {
            let kept = session.selection.items().iter();
            let now: Vec<PathId> = kept
                .map(|&p| if p == self.was { self.prim } else { p })
                .collect();
            session.selection.apply(SelectMode::Replace, &now);
        }
        session.said = Some(format!(
            "Renamed to {}. Files that are not part of this stage and name it are not changed",
            self.name
        ));
    }
}
