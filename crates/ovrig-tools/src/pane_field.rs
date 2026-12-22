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

/// An open rename field.
pub struct Naming {
    prim: PathId,
    was: String,
    /// What is typed.
    pub field: TextField,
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
        }
    }

    /// Gives the prim what was typed. A name left empty, or as it was,
    /// renames nothing. None too for a name that has no path: the scene says
    /// what is wrong with it.
    pub fn take(self, ctx: &mut ToolContext<'_>) -> Option<Renamed> {
        let name = self.field.text().trim().to_string();
        if name.is_empty() || name == self.was {
            return None;
        }
        let path = ctx.scene.path_text(self.prim).ok()?;
        ctx.session.commit(
            Transaction {
                label: format!("Rename {} to {name}", self.was),
                commands: vec![Command::RenamePrim {
                    prim: self.prim,
                    name: name.clone(),
                }],
            },
            false,
        );
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let prim = ctx.scene.path_id(&format!("{parent}/{name}")).ok()?;
        Some(Renamed {
            was: self.prim,
            prim,
            name,
        })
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
