//! Operators on a mesh.
//!
//! In the Rig: Rig workspace the marking menu opened on a mesh is about
//! that mesh. Its list names every operator that writes the mesh's points,
//! in the order they run: a tap on a row selects the operator and a tap on
//! the dot at its left turns it on or off, as the deformer panel's dot
//! does, in the session layer. The tools are the operator's own: a tap on
//! a row also opens it, one at a time, and under it sit the tools its type
//! supports, as the scene's operator types say ([`OperatorCaps`]): Edit
//! shapes and Firing poses for one that adds blend shapes, Weights for one
//! a weight object can be bound to. Every one has Remove operator: it
//! deactivates the operator's prim as one undo step, so nothing it holds
//! is lost and the node graph can activate it again. One that holds other
//! operators inside it stays, because they would go with it.
//!
//! Move up and Move down swap a running operator with the one that runs
//! before or after it on the mesh. The rig runs the operators of a group
//! from the group's last child to its first, and what is inside a prim
//! before the prim, so a move is a new place among the operator's siblings.
//! Two operators in different groups, or one inside the other, do not swap:
//! where they run is not up to their own places, and the refusal says what
//! it is up to. Once the move has landed the tool reads the order again and
//! says so when the rig still runs the two as it did.
//!
//! Rename opens a field at the top of the pane. The rename is one undo step
//! in the layer being edited, and what names the operator in the stage's
//! own layers follows it. The scene refuses one it cannot do whole, such as
//! for an operator another layer has a part of, and says why.
//!
//! The wheel's "Add operator" wedge opens the point-mover types the scene
//! offers, family by family, and Open graph, for the types whose inputs
//! are graph work; choosing a type authors a new operator on the mesh, run
//! after every other on it, with its schema's defaults, as one undo step,
//! and selects it. One that waits for wiring is then shown in the node
//! graph, where it is wired.
//!
//! Replaces: the usdview prim menu's "Add mover" entries.

use crate::deformer_toggles::{focus, short_type, Act};
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, SelectMode, Session, Transaction, WORKING};
use ovrig_input::{Gesture, TextInput};
use ovrig_overlay::icons::Icon;
use ovrig_overlay::{layers, MenuItem, MenuRow, TextField, TextFieldLayout, TextOutcome};
use ovrig_scene::Scene;
use ovrig_types::{
    Deformer, Error, OperatorCaps, OperatorType, PathId, Rect, Result, Status, Vec2,
};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "operators",
    name: "Operators on a mesh",
    workspaces: &["rig.rig"],
    surface: "Marking menu: the Add operator wedge and the list of a mesh's operators",
    milestone: 4,
    replaces: "usdview prim menu: Add mover",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Operators::default())
}

fn leaf(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

fn parent(text: &str) -> &str {
    text.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// The indices, in the scene's list, of `mesh`'s operators in the order
/// they run. One the compile set aside has no place and comes last.
pub fn in_order(deformers: &[Deformer], mesh: PathId) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..deformers.len())
        .filter(|&i| deformers[i].mesh == mesh)
        .collect();
    rows.sort_by_key(|&i| (deformers[i].ordinal < 0, deformers[i].ordinal));
    rows
}

/// From how many deformers on, a change to one of them takes the rig long
/// enough to build that the tool says it is at work.
const MANY: usize = 30;

/// The rename field's width, and how far under the pane's top edge it is.
const FIELD_WIDTH: f32 = 260.0;
const FIELD_TOP: f32 = 48.0;

/// The workspace the node graph is.
const GRAPH: &str = "rig.graph";

/// The picture a family's wedge carries.
fn family_icon(family: &str) -> Icon {
    match family {
        "Bind" => Icon::Bone,
        "Relax" => Icon::Relax,
        "Shape" => Icon::Shape,
        "Simulate" => Icon::Cloth,
        _ => Icon::Plus,
    }
}

/// The tools an operator with `caps` has, as sub-rows of row `index`.
fn tool_rows(caps: OperatorCaps, index: usize) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if caps.has_shapes {
        rows.push(MenuRow::new(&format!("shape_editor.operator.{index}"), "Edit shapes").sub());
    }
    if caps.has_firing_poses {
        rows.push(
            MenuRow::new(&format!("shape_editor.firing.{index}"), "Firing poses")
                .with_icon(Icon::Eye)
                .sub(),
        );
    }
    if caps.takes_weight {
        rows.push(
            MenuRow::new(&format!("weights.open.{index}"), "Weights")
                .with_icon(Icon::Brush)
                .sub(),
        );
    }
    rows
}

/// The row that takes an operator off the mesh, under every operator.
fn remove_row(index: usize) -> MenuRow {
    MenuRow::new(&format!("operators.remove.{index}"), "Remove operator")
        .with_icon(Icon::Cross)
        .sub()
}

/// The rows that change the operator itself. A rename is last, for the
/// reason Remove is not: it is the one a second tap may land on.
fn change_rows(index: usize) -> [MenuRow; 3] {
    [
        ("up", "Move up"),
        ("down", "Move down"),
        ("rename", "Rename\u{2026}"),
    ]
    .map(|(id, label)| {
        MenuRow::new(&format!("operators.{id}.{index}"), label)
            .with_icon(if id == "rename" {
                Icon::List
            } else {
                Icon::Switch
            })
            .sub()
    })
}

/// An edit on its way to the scene, for what to do once it has landed.
enum Sent {
    /// An operator was added, and whether the node graph then shows it.
    Added { prim: PathId, wire: bool },
    /// One was removed.
    Removed { name: String },
    /// One was sent past another.
    Moved {
        prim: PathId,
        past: PathId,
        earlier: bool,
    },
    /// One has another name, so another path.
    Renamed {
        was: PathId,
        prim: PathId,
        name: String,
    },
}

/// The open rename field.
struct Naming {
    prim: PathId,
    was: String,
    field: TextField,
}

impl Naming {
    fn layout(&self, pane: Rect) -> TextFieldLayout {
        let middle = (pane.min.x + pane.max.x) / 2.0;
        let at = Vec2::new(middle - FIELD_WIDTH / 2.0, pane.min.y + FIELD_TOP);
        self.field.layout(at, FIELD_WIDTH)
    }
}

/// The tool: what the menu last read of the mesh it is about.
#[derive(Default)]
struct Operators {
    deformers: Vec<Deformer>,
    names: Vec<String>,
    types: Vec<OperatorType>,
    mesh: Option<PathId>,
    mesh_path: String,
    /// The operator whose tools the list shows.
    open: Option<PathId>,
    /// The edit the scene has not answered yet, and how many undo steps
    /// there were before it.
    sent: Option<(Sent, usize)>,
    naming: Option<Naming>,
    added: u32,
}

impl Operators {
    fn on(session: &Session) -> bool {
        INFO.workspaces.contains(&session.workspace)
    }

    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        self.deformers = scene.deformers();
        self.names = self
            .deformers
            .iter()
            .map(|d| {
                scene
                    .path_text(d.mover)
                    .map(|t| leaf(&t).to_string())
                    .unwrap_or_default()
            })
            .collect();
        self.types = scene.operator_types();
        let lead = session.selection.lead();
        // A mesh nothing moves yet can still be given its first operator.
        self.mesh = focus(&self.deformers, lead).or_else(|| {
            lead.filter(|&prim| {
                scene
                    .prim_info(prim)
                    .is_some_and(|info| info.type_name == "Mesh")
            })
        });
        self.mesh_path = self
            .mesh
            .and_then(|m| scene.path_text(m).ok())
            .unwrap_or_default();
    }

    /// A path for a new operator of `kind`: beside the mesh's last
    /// operator, or under the rig nearest the mesh when it has none.
    fn new_path(&self, scene: &mut dyn Scene, kind: &OperatorType, last: Option<usize>) -> String {
        let home = match last {
            Some(i) => {
                parent(&scene.path_text(self.deformers[i].mover).unwrap_or_default()).to_string()
            }
            None => {
                let rigs: Vec<String> = scene
                    .rigs()
                    .into_iter()
                    .filter_map(|rig| scene.path_text(rig).ok())
                    .collect();
                let shared = |rig: &String| {
                    rig.split('/')
                        .zip(self.mesh_path.split('/'))
                        .take_while(|(a, b)| a == b)
                        .count()
                };
                rigs.iter()
                    .max_by_key(|rig| shared(rig))
                    .cloned()
                    .unwrap_or_else(|| parent(&self.mesh_path).to_string())
            }
        };
        let word: String = kind
            .name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let base = format!("{home}/{}_{word}", leaf(&self.mesh_path));
        let taken = |scene: &mut dyn Scene, path: &str| {
            scene.path_id(path).is_ok_and(|id| {
                self.deformers.iter().any(|d| d.mover == id) || scene.prim_info(id).is_some()
            })
        };
        let mut path = base.clone();
        let mut n = 2;
        while taken(scene, &path) {
            path = format!("{base}{n}");
            n += 1;
        }
        path
    }

    /// What operator `index`'s type supports; nothing for a type the
    /// scene does not know.
    fn caps(&self, index: usize) -> OperatorCaps {
        self.types
            .iter()
            .find(|t| t.type_name == self.deformers[index].type_name)
            .map(|t| t.caps)
            .unwrap_or_default()
    }

    /// Shows the mesh's operators in the node graph, selected and framed.
    fn open_graph(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let Some(mesh) = self.mesh else {
            return Err(Error::new(
                Status::InvalidArgument,
                "Open the menu on a mesh to see its operators in the graph",
            ));
        };
        let movers: Vec<PathId> = in_order(&self.deformers, mesh)
            .into_iter()
            .map(|i| self.deformers[i].mover)
            .collect();
        if !movers.is_empty() {
            ctx.session.selection.apply(SelectMode::Replace, &movers);
        }
        show_in_graph(ctx.session);
        Ok(())
    }

    fn add(&mut self, ctx: &mut ToolContext<'_>, type_name: &str) -> Result<()> {
        let Some(mesh) = self.mesh else {
            return Err(Error::new(
                Status::InvalidArgument,
                "Open the menu on a mesh to add an operator to it",
            ));
        };
        let Some(kind) = self
            .types
            .iter()
            .find(|t| t.type_name == type_name && t.caps.offered)
            .cloned()
        else {
            return Err(Error::new(
                Status::NotFound,
                format!("{type_name} is not an operator a mesh can be given"),
            ));
        };
        let last = in_order(&self.deformers, mesh)
            .into_iter()
            .rfind(|&i| self.deformers[i].ordinal >= 0);
        let path = self.new_path(ctx.scene, &kind, last);
        let prim = ctx.scene.path_id(&path)?;
        ctx.session.commit(
            Transaction {
                label: format!("Add {} to {}", kind.name, leaf(&self.mesh_path)),
                commands: vec![Command::AddOperator {
                    path,
                    type_name: kind.type_name,
                    mesh,
                    after: last.map(|i| self.deformers[i].mover),
                }],
            },
            false,
        );
        let sent = Sent::Added {
            prim,
            wire: kind.needs_wiring,
        };
        self.expect(ctx.session, sent);
        self.added += 1;
        Ok(())
    }

    /// Takes operator `index` off its mesh by deactivating its prim. What
    /// adding it wired is on the prim itself, so it goes quiet with it.
    fn remove(&mut self, ctx: &mut ToolContext<'_>, index: usize) -> Result<()> {
        let (mover, mesh) = (self.deformers[index].mover, self.deformers[index].mesh);
        let name = self.names[index].clone();
        // Operators nest, and one inside this one would go quiet with it.
        let inside = format!("{}/", ctx.scene.path_text(mover)?);
        for (d, other) in self.deformers.iter().zip(&self.names) {
            if ctx.scene.path_text(d.mover)?.starts_with(&inside) {
                return Err(Error::new(
                    Status::InvalidArgument,
                    format!(
                        "{name} holds {other}, which would go with it: turn {name} off at its dot"
                    ),
                ));
            }
        }
        let mesh_path = ctx.scene.path_text(mesh).unwrap_or_default();
        ctx.session.commit(
            Transaction {
                label: format!("Remove {name} from {}", leaf(&mesh_path)),
                commands: vec![Command::SetActive {
                    prim: mover,
                    active: false,
                }],
            },
            false,
        );
        // The mesh is what the list was about, and it is still there.
        ctx.session.selection.apply(SelectMode::Replace, &[mesh]);
        self.open = None;
        self.expect(ctx.session, Sent::Removed { name });
        Ok(())
    }

    /// Remembers what the edit just committed is for, and says that it will
    /// take a while on a big rig.
    fn expect(&mut self, session: &mut Session, sent: Sent) {
        self.sent = Some((sent, session.history.undo_depth()));
        if self.deformers.len() >= MANY {
            session.said = Some(WORKING.into());
        }
    }

    /// Swaps operator `index` with the one that runs just before it on its
    /// mesh, or just after.
    fn reorder(&mut self, ctx: &mut ToolContext<'_>, index: usize, earlier: bool) -> Result<()> {
        let refuse = |text: String| Err(Error::new(Status::InvalidArgument, text));
        let (mover, mesh) = (self.deformers[index].mover, self.deformers[index].mesh);
        let name = &self.names[index];
        if self.deformers[index].ordinal < 0 {
            return refuse(format!("{name} does not run, so it has no place to move"));
        }
        let runs: Vec<usize> = in_order(&self.deformers, mesh)
            .into_iter()
            .filter(|&i| self.deformers[i].ordinal >= 0)
            .collect();
        let at = runs.iter().position(|&i| i == index).unwrap_or(0);
        let next = if earlier {
            at.checked_sub(1).map(|i| runs[i])
        } else {
            runs.get(at + 1).copied()
        };
        let mesh_path = ctx.scene.path_text(mesh).unwrap_or_default();
        let Some(next) = next else {
            let end = if earlier { "first" } else { "last" };
            return refuse(format!("{name} already runs {end} on {}", leaf(&mesh_path)));
        };
        let (past, other) = (self.deformers[next].mover, &self.names[next]);
        let (mine, theirs) = (ctx.scene.path_text(mover)?, ctx.scene.path_text(past)?);
        let holds = |outer: &str, inner: &str| {
            inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        for (outer, inner, a, b) in [(&mine, &theirs, name, other), (&theirs, &mine, other, name)] {
            if holds(outer, inner) {
                return refuse(format!(
                    "{b} is inside {a}, and what is inside an operator runs before it"
                ));
            }
        }
        if parent(&mine) != parent(&theirs) {
            return refuse(format!(
                "{name} and {other} are in different groups, {} and {}: the groups' own order decides which runs first",
                leaf(parent(&mine)),
                leaf(parent(&theirs))
            ));
        }
        let way = if earlier { "up" } else { "down" };
        ctx.session.commit(
            Transaction {
                label: format!("Move {name} {way} on {}", leaf(&mesh_path)),
                // The last sibling runs first, so earlier is further down.
                commands: vec![Command::MoveChild {
                    prim: mover,
                    beside: Some(past),
                    after: earlier,
                }],
            },
            false,
        );
        let sent = Sent::Moved {
            prim: mover,
            past,
            earlier,
        };
        self.expect(ctx.session, sent);
        Ok(())
    }

    /// Operator `index`'s name, and that others are inside it: they run
    /// with it wherever it goes.
    fn with_inside(&self, scene: &mut dyn Scene, index: usize) -> String {
        let name = &self.names[index];
        let inside = scene
            .path_text(self.deformers[index].mover)
            .map(|path| format!("{path}/"));
        let holds = inside.is_ok_and(|inside| {
            self.deformers.iter().any(|d| {
                scene
                    .path_text(d.mover)
                    .is_ok_and(|path| path.starts_with(&inside))
            })
        });
        if holds {
            format!("{name} and what is inside it")
        } else {
            name.clone()
        }
    }

    /// Closes the rename field and gives the operator what was typed. A
    /// name left empty, or as it was, renames nothing.
    fn take_name(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(Naming { prim, was, field }) = self.naming.take() else {
            return;
        };
        let name = field.text().trim().to_string();
        if name.is_empty() || name == was {
            return;
        }
        let Ok(path) = ctx.scene.path_text(prim) else {
            return;
        };
        ctx.session.commit(
            Transaction {
                label: format!("Rename {was} to {name}"),
                commands: vec![Command::RenamePrim {
                    prim,
                    name: name.clone(),
                }],
            },
            false,
        );
        // A name that is none has no path, and the scene says what is wrong
        // with it.
        if let Ok(now) = ctx.scene.path_id(&format!("{}/{name}", parent(&path))) {
            let sent = Sent::Renamed {
                was: prim,
                prim: now,
                name,
            };
            self.expect(ctx.session, sent);
        }
    }

    /// Finishes an edit the scene has taken.
    fn landed(&mut self, ctx: &mut ToolContext<'_>, sent: Sent) {
        let session = &mut *ctx.session;
        match sent {
            Sent::Added { prim, wire } => {
                if !ctx.scene.deformers().iter().any(|d| d.mover == prim) {
                    return;
                }
                session.selection.apply(SelectMode::Replace, &[prim]);
                // One that moves nothing until it is wired goes where it is
                // wired, so the add is not a row that only says "not run".
                if wire {
                    show_in_graph(session);
                }
            }
            Sent::Removed { name } => {
                session.said = Some(format!(
                    "Removed {name}. It is deactivated, not deleted: Undo brings it back"
                ));
            }
            Sent::Moved {
                prim,
                past,
                earlier,
            } => {
                self.refresh(ctx.scene, session);
                let find = |mover| self.deformers.iter().position(|d| d.mover == mover);
                let (Some(i), Some(k)) = (find(prim), find(past)) else {
                    return;
                };
                let (moved, other) = (
                    self.with_inside(ctx.scene, i),
                    self.with_inside(ctx.scene, k),
                );
                let before = self.deformers[i].ordinal < self.deformers[k].ordinal;
                session.said = Some(if before == earlier {
                    let way = if earlier { "before" } else { "after" };
                    let run = if moved == self.names[i] {
                        "runs"
                    } else {
                        "run"
                    };
                    format!("{moved} now {run} {way} {other}")
                } else {
                    format!("{moved} was moved, but the rig still runs things in the order it did: Undo puts it back")
                });
            }
            Sent::Renamed { was, prim, name } => {
                if session.selection.items().contains(&was) {
                    let kept = session.selection.items().iter();
                    let now: Vec<PathId> = kept.map(|&p| if p == was { prim } else { p }).collect();
                    session.selection.apply(SelectMode::Replace, &now);
                }
                if self.open == Some(was) {
                    self.open = Some(prim);
                }
                session.said = Some(format!(
                    "Renamed to {name}. Files that are not part of this stage and name it are not changed"
                ));
            }
        }
    }
}

/// Switches to the node graph, which follows the selection and frames it.
fn show_in_graph(session: &mut Session) {
    session.workspace = GRAPH;
    session.graph_frame = true;
}

impl Tool for Operators {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        self.refresh(ctx.scene, ctx.session);
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        if !Self::on(session) || self.mesh.is_none() || self.types.is_empty() {
            return Vec::new();
        }
        let mut families: Vec<(&str, Vec<MenuItem>)> = Vec::new();
        for kind in self.types.iter().filter(|t| t.caps.offered) {
            let item = MenuItem::new(&format!("operators.add.{}", kind.type_name), &kind.name)
                .with_icon(family_icon(&kind.family));
            match families.iter_mut().find(|(f, _)| *f == kind.family) {
                Some((_, items)) => items.push(item),
                None => families.push((&kind.family, vec![item])),
            }
        }
        let mut rings: Vec<MenuItem> = families
            .into_iter()
            .map(|(family, items)| {
                let id = format!("operators.family.{}", family.to_ascii_lowercase());
                MenuItem::submenu(&id, family, items).with_icon(family_icon(family))
            })
            .collect();
        rings.push(MenuItem::new("operators.graph", "Open graph").with_icon(Icon::Nodes));
        vec![MenuItem::submenu("operators.add", "Add operator", rings)]
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        let Some(mesh) = self.mesh.filter(|_| Self::on(session)) else {
            return Vec::new();
        };
        let order = in_order(&self.deformers, mesh);
        if order.is_empty() {
            return Vec::new();
        }
        let title = format!("Operators on {}", leaf(&self.mesh_path));
        let mut rows = vec![MenuRow::header(&title)];
        for i in order {
            let d = &self.deformers[i];
            let kind = short_type(&d.type_name);
            let detail = if d.ordinal < 0 && d.enabled {
                format!("{kind}, not run")
            } else {
                kind.to_string()
            };
            let open = self.open == Some(d.mover);
            let row = MenuRow::new(&format!("operators.select.{i}"), &self.names[i])
                .detail(&detail)
                .state(d.enabled)
                .toggling(&Act::Toggle(i).command())
                .staying()
                .opening(open);
            rows.push(row);
            if open {
                // Not last: the list grows upward from the ring, so its last
                // row lands under the finger that opened it, where a second
                // tap would take the operator off.
                rows.push(remove_row(i));
                rows.extend(tool_rows(self.caps(i), i));
                rows.extend(change_rows(i));
            }
        }
        rows
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(rest) = command.strip_prefix("operators.") else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        if let Some(index) = rest.strip_prefix("select.") {
            let chosen = index.parse::<usize>().ok();
            let Some(d) = chosen.and_then(|i| self.deformers.get(i)) else {
                return Ok(false);
            };
            // A tap selects the operator and opens it; a second closes it.
            let mover = d.mover;
            ctx.session.selection.apply(SelectMode::Replace, &[mover]);
            self.open = (self.open != Some(mover)).then_some(mover);
            return Ok(true);
        }
        if let Some(index) = rest.strip_prefix("remove.") {
            let chosen = index.parse::<usize>().ok();
            let Some(index) = chosen.filter(|&i| i < self.deformers.len()) else {
                return Ok(false);
            };
            self.remove(ctx, index)?;
            return Ok(true);
        }
        for (prefix, earlier) in [("up.", true), ("down.", false)] {
            if let Some(index) = rest.strip_prefix(prefix) {
                let chosen = index.parse::<usize>().ok();
                let Some(index) = chosen.filter(|&i| i < self.deformers.len()) else {
                    return Ok(false);
                };
                self.reorder(ctx, index, earlier)?;
                return Ok(true);
            }
        }
        if let Some(index) = rest.strip_prefix("rename.") {
            let chosen = index.parse::<usize>().ok();
            let Some(index) = chosen.filter(|&i| i < self.deformers.len()) else {
                return Ok(false);
            };
            let was = self.names[index].clone();
            self.naming = Some(Naming {
                prim: self.deformers[index].mover,
                field: TextField::new("Operator name", &was),
                was,
            });
            return Ok(true);
        }
        if let Some(type_name) = rest.strip_prefix("add.") {
            self.add(ctx, type_name)?;
            return Ok(true);
        }
        if rest == "graph" {
            self.open_graph(ctx)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        // What lands on the field stays there.
        let at = match gesture {
            Gesture::Tap { position, .. } => *position,
            Gesture::DragBegin { point, .. } => point.position,
            _ => return Ok(false),
        };
        Ok(self
            .naming
            .as_ref()
            .is_some_and(|n| n.layout(ctx.view.rect).panel.contains(at)))
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if ctx.session.outbox.is_empty() {
            // Taken or refused by now, and one refused has said why.
            if let Some((sent, depth)) = self.sent.take() {
                if ctx.session.history.undo_depth() != depth {
                    self.landed(ctx, sent);
                }
            }
        }
        if !Self::on(ctx.session) {
            self.naming = None;
        }
        if let Some(naming) = &self.naming {
            let layout = naming.layout(ctx.view.rect);
            naming
                .field
                .draw(&mut viewport.editor_overlay, &layout, layers::MENU);
            viewport.claims.push(layout.panel);
        }
        Ok(())
    }

    fn wants_text(&self) -> bool {
        self.naming.is_some()
    }

    fn on_text(&mut self, ctx: &mut ToolContext<'_>, input: &TextInput) -> Result<bool> {
        let Some(naming) = self.naming.as_mut() else {
            return Ok(false);
        };
        match naming.field.apply(input) {
            TextOutcome::Editing => {}
            TextOutcome::Cancelled => self.naming = None,
            TextOutcome::Submitted(_) => self.take_name(ctx),
        }
        Ok(true)
    }

    fn leave(&mut self, ctx: &mut ToolContext<'_>, position: Option<Vec2>) {
        let on_it = self
            .naming
            .as_ref()
            .zip(position)
            .is_some_and(|(n, at)| n.layout(ctx.view.rect).panel.contains(at));
        if !on_it {
            self.take_name(ctx);
        }
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        let naming = self.naming.as_ref().filter(|_| what == "field:name")?;
        let field = naming.layout(pane).field;
        Some(Vec2::new(
            (field.min.x + field.max.x) / 2.0,
            (field.min.y + field.max.y) / 2.0,
        ))
    }

    fn describe(&self) -> Option<String> {
        let mesh = match self.mesh {
            Some(_) => leaf(&self.mesh_path),
            None => "none",
        };
        let on_mesh = self.mesh.map_or(0, |m| in_order(&self.deformers, m).len());
        let offered = self.types.iter().filter(|t| t.caps.offered).count();
        let open = self
            .open
            .and_then(|mover| self.deformers.iter().position(|d| d.mover == mover))
            .map_or("none", |i| self.names[i].as_str());
        Some(format!(
            "mesh={mesh} operators={on_mesh} types={} offered={offered} added={} open={open}",
            self.types.len(),
            self.added
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;
    use ovrig_scene::{land_here, NullScene};
    use ovrig_types::Rect;
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
        tool: Operators,
    }

    fn rig() -> Rig {
        let scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "rig.rig";
        let view = ViewState {
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            ..ViewState::default()
        };
        Rig {
            scene,
            session,
            view,
            tool: Operators::default(),
        }
    }

    fn aim(r: &mut Rig, path: &str) -> PathId {
        let prim = r.scene.path_id(path).unwrap();
        r.session.selection.apply(SelectMode::Replace, &[prim]);
        open(r);
        prim
    }

    fn open(r: &mut Rig) {
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.menu_opening(&mut ctx);
    }

    fn run(r: &mut Rig, command: &str) -> Result<bool> {
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.on_command(&mut ctx, command)
    }

    fn labels(rows: &[MenuRow]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn the_list_names_a_meshs_operators_in_the_order_they_run() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(
            labels(&rows),
            ["Operators on Body", "skin", "bulge", "smooth"]
        );
        assert!(rows[0].header);
        assert_eq!(rows[1].detail, "Matrix");
        assert_eq!(rows[1].state, Some(true));
        assert!(rows[1].stays && rows[1].toggle.starts_with("deformer_toggles.toggle."));
    }

    #[test]
    fn nothing_is_listed_or_offered_off_a_mesh_or_in_another_workspace() {
        let mut r = rig();
        open(&mut r);
        assert!(r.tool.menu_rows(&r.session).is_empty());
        assert!(r.tool.menu_items(&r.session).is_empty());
        aim(&mut r, "/Model/Body");
        r.session.workspace = "animate";
        assert!(r.tool.menu_rows(&r.session).is_empty());
        assert!(r.tool.menu_items(&r.session).is_empty());
    }

    #[test]
    fn a_row_selects_its_operator_and_the_list_stays_the_meshs() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        let rows = r.tool.menu_rows(&r.session);
        assert!(run(&mut r, &rows[2].id).unwrap());
        let bulge = r.scene.path_id("/Rig/Deform/bulge").unwrap();
        assert_eq!(r.session.selection.items(), [bulge]);
        open(&mut r);
        let after = r.tool.menu_rows(&r.session);
        let operators = |rows: &[MenuRow]| -> Vec<String> {
            let kept = rows.iter().filter(|row| !row.sub);
            kept.map(|row| row.label.clone()).collect()
        };
        assert_eq!(operators(&after), operators(&rows));
    }

    #[test]
    fn add_operator_opens_families_of_types_and_the_graph() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        let items = r.tool.menu_items(&r.session);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Add operator");
        let ring = &items[0].children;
        let families: Vec<&str> = ring.iter().map(|f| f.label.as_str()).collect();
        // No Driver, no Other: a type with no family is graph work.
        assert_eq!(families, ["Bind", "Relax", "Shape", "Open graph"]);
        assert_eq!(ring[3].id, "operators.graph");
        assert!(ring[3].children.is_empty());
        let relax = &ring[1].children;
        assert_eq!(relax[0].id, "operators.add.RigExecDeltaMushMover");
        assert_eq!(relax[1].label, "Smooth");
        let offered: Vec<&str> = ring
            .iter()
            .flat_map(|f| f.children.iter().map(|t| t.label.as_str()))
            .collect();
        assert_eq!(
            offered,
            ["Matrix", "Skin", "Delta Mush", "Smooth", "Blend Shape"]
        );
        // Every wedge has a picture of its own.
        let icons: Vec<Icon> = ring.iter().map(|f| f.icon).collect();
        assert_eq!(icons, [Icon::Bone, Icon::Relax, Icon::Shape, Icon::Nodes]);
    }

    #[test]
    fn a_tap_opens_an_operator_on_the_tools_its_type_supports() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        let rows = r.tool.menu_rows(&r.session);
        assert!(rows.iter().all(|row| !row.sub));
        assert_eq!(rows[1].open, Some(false));
        // The blend shape operator: shapes, firing poses, weights.
        assert!(run(&mut r, &rows[2].id).unwrap());
        open(&mut r);
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(
            labels(&rows),
            [
                "Operators on Body",
                "skin",
                "bulge",
                "Remove operator",
                "Edit shapes",
                "Firing poses",
                "Weights",
                "Move up",
                "Move down",
                "Rename\u{2026}",
                "smooth"
            ]
        );
        assert_eq!(rows[2].open, Some(true));
        let bulge = rows[2].id.rsplit('.').next().unwrap().to_string();
        assert_eq!(rows[3].id, format!("operators.remove.{bulge}"));
        assert_eq!(rows[4].id, format!("shape_editor.operator.{bulge}"));
        assert_eq!(rows[5].id, format!("shape_editor.firing.{bulge}"));
        assert_eq!(rows[6].id, format!("weights.open.{bulge}"));
        assert!(rows[3..10].iter().all(|row| row.sub && !row.stays));
        // The matrix operator takes a weight and has no shapes; opening
        // it closes the other.
        assert!(run(&mut r, &rows[1].id).unwrap());
        open(&mut r);
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(
            labels(&rows),
            [
                "Operators on Body",
                "skin",
                "Remove operator",
                "Weights",
                "Move up",
                "Move down",
                "Rename\u{2026}",
                "bulge",
                "smooth"
            ]
        );
        assert!(r.tool.describe().unwrap().ends_with("open=skin"));
        // A second tap closes it; it stays selected.
        assert!(run(&mut r, &rows[1].id).unwrap());
        open(&mut r);
        assert_eq!(r.tool.menu_rows(&r.session).len(), 4);
        let skin = r.scene.path_id("/Rig/Deform/skin").unwrap();
        assert_eq!(r.session.selection.items(), [skin]);
    }

    #[test]
    fn removing_an_operator_is_one_undo_step_and_leaves_the_mesh_selected() {
        let mut r = rig();
        let body = aim(&mut r, "/Model/Body");
        let rows = r.tool.menu_rows(&r.session);
        assert!(run(&mut r, &rows[3].id).unwrap());
        open(&mut r);
        let rows = r.tool.menu_rows(&r.session);
        // Under every operator, one with no tools of its own included.
        let remove = rows[4].clone();
        assert_eq!(remove.label, "Remove operator");
        assert!(run(&mut r, &remove.id).unwrap());
        assert_eq!(r.session.outbox.len(), 1);
        let step = &r.session.outbox[0].transaction;
        assert_eq!(step.label, "Remove smooth from Body");
        let smooth = r.scene.path_id("/Rig/Deform/smooth").unwrap();
        assert_eq!(
            step.commands,
            [Command::SetActive {
                prim: smooth,
                active: false
            }]
        );
        assert_eq!(r.session.selection.items(), [body]);
        // Nothing is said to be removed until it is.
        assert_eq!(r.session.said, None);
        land(&mut r).unwrap();
        assert!(r.session.said.take().unwrap().contains("Undo"));
        assert!(!run(&mut r, "operators.remove.99").unwrap());
    }

    #[test]
    fn an_operator_with_another_inside_it_is_not_removed() {
        let mut r = rig();
        let body = aim(&mut r, "/Model/Body");
        let skin = r.scene.path_id("/Rig/Deform/skin").unwrap();
        r.scene
            .apply(&Transaction {
                label: "nest".into(),
                commands: vec![Command::AddOperator {
                    path: "/Rig/Deform/skin/inner".into(),
                    type_name: "RigExecSmoothMover".into(),
                    mesh: body,
                    after: Some(skin),
                }],
            })
            .unwrap();
        open(&mut r);
        let at = r.tool.deformers.iter().position(|d| d.mover == skin);
        let error = run(&mut r, &format!("operators.remove.{}", at.unwrap())).unwrap_err();
        assert!(error.message.contains("skin holds inner"), "{error:?}");
        assert!(r.session.outbox.is_empty());
    }

    /// Lands what was committed and draws the frame after it.
    fn land(r: &mut Rig) -> Result<()> {
        let answer = land_here(&mut r.scene, &mut r.session);
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.draw(&mut ctx, &mut viewport).unwrap();
        answer
    }

    /// The command `what` of the operator called `name`.
    fn of(r: &mut Rig, what: &str, name: &str) -> String {
        let at = r.tool.names.iter().position(|n| n == name).unwrap();
        format!("operators.{what}.{at}")
    }

    fn listed(r: &mut Rig) -> Vec<String> {
        open(r);
        let rows = r.tool.menu_rows(&r.session);
        let kept = rows.iter().filter(|row| !row.sub && !row.header);
        kept.map(|row| row.label.clone()).collect()
    }

    #[test]
    fn an_operator_moves_up_and_down_the_order_one_undo_step_at_a_time() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        let down = of(&mut r, "down", "skin");
        assert!(run(&mut r, &down).unwrap());
        let step = &r.session.outbox[0].transaction;
        assert_eq!(step.label, "Move skin down on Body");
        land(&mut r).unwrap();
        let said = r.session.said.take().unwrap();
        assert_eq!(said, "skin now runs after bulge");
        assert_eq!(listed(&mut r), ["bulge", "skin", "smooth"]);
        let up = of(&mut r, "up", "smooth");
        assert!(run(&mut r, &up).unwrap());
        land(&mut r).unwrap();
        let said = r.session.said.take().unwrap();
        assert_eq!(said, "smooth now runs before skin");
        assert_eq!(listed(&mut r), ["bulge", "smooth", "skin"]);
        assert_eq!(r.session.history.undo_depth(), 2);
        r.scene.undo().unwrap();
        r.scene.undo().unwrap();
        assert_eq!(listed(&mut r), ["skin", "bulge", "smooth"]);
    }

    #[test]
    fn a_move_that_would_not_decide_the_order_is_refused_and_says_why() {
        let mut r = rig();
        let body = aim(&mut r, "/Model/Body");
        let up = of(&mut r, "up", "skin");
        let error = run(&mut r, &up).unwrap_err();
        assert_eq!(error.message, "skin already runs first on Body");
        let down = of(&mut r, "down", "smooth");
        let error = run(&mut r, &down).unwrap_err();
        assert_eq!(error.message, "smooth already runs last on Body");
        // The next to run is in another group, then inside the operator.
        for (path, why) in [
            ("/Rig/Late/tail", "Deform and Late"),
            ("/Rig/Late/tail/tip", "tip is inside tail"),
        ] {
            let last = listed(&mut r).pop().unwrap();
            let add = Transaction {
                label: "add".into(),
                commands: vec![Command::AddOperator {
                    path: path.into(),
                    type_name: "RigExecSmoothMover".into(),
                    mesh: body,
                    after: None,
                }],
            };
            r.scene.apply(&add).unwrap();
            open(&mut r);
            let down = of(&mut r, "down", &last);
            let error = run(&mut r, &down).unwrap_err();
            assert!(error.message.contains(why), "{error:?}");
        }
        assert!(r.session.outbox.is_empty());
    }

    fn typed(r: &mut Rig, inputs: &[TextInput]) {
        for input in inputs {
            let mut ctx = ToolContext {
                session: &mut r.session,
                scene: &mut r.scene,
                view: &r.view,
            };
            assert!(r.tool.on_text(&mut ctx, input).unwrap());
        }
    }

    #[test]
    fn an_operator_is_renamed_from_a_field_and_stays_selected() {
        let mut r = rig();
        aim(&mut r, "/Rig/Deform/bulge");
        let rename = of(&mut r, "rename", "bulge");
        assert!(run(&mut r, &rename).unwrap());
        assert!(r.tool.wants_text());
        typed(
            &mut r,
            &[TextInput::Insert("swell".into()), TextInput::Submit],
        );
        assert!(!r.tool.wants_text());
        assert_eq!(
            r.session.outbox[0].transaction.label,
            "Rename bulge to swell"
        );
        land(&mut r).unwrap();
        let swell = r.scene.path_id("/Rig/Deform/swell").unwrap();
        assert_eq!(r.session.selection.items(), [swell]);
        assert!(r.session.said.take().unwrap().starts_with("Renamed to"));
        assert_eq!(listed(&mut r), ["skin", "swell", "smooth"]);
        // A tap away takes the name too, and Escape does not.
        let rename = of(&mut r, "rename", "swell");
        run(&mut r, &rename).unwrap();
        typed(&mut r, &[TextInput::Insert("no".into()), TextInput::Cancel]);
        assert!(r.session.outbox.is_empty() && !r.tool.wants_text());
        run(&mut r, &rename).unwrap();
        typed(&mut r, &[TextInput::Insert("skin".into())]);
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.leave(&mut ctx, Some(Vec2::new(5.0, 500.0)));
        assert_eq!(r.session.outbox.len(), 1);
        // The scene's refusal is the answer, and nothing is said over it.
        let error = land(&mut r).unwrap_err();
        assert!(error.message.contains("there is a skin"), "{error:?}");
        assert_eq!(r.session.said, None);
        assert_eq!(listed(&mut r), ["skin", "swell", "smooth"]);
    }

    #[test]
    fn a_type_the_scene_says_nothing_of_has_no_tools() {
        assert!(tool_rows(OperatorCaps::default(), 0).is_empty());
        let joints = OperatorCaps {
            takes_weight: true,
            has_joint_weights: true,
            ..OperatorCaps::default()
        };
        assert_eq!(labels(&tool_rows(joints, 3)), ["Weights"]);
    }

    #[test]
    fn open_graph_shows_the_meshs_operators_in_the_node_graph() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        assert!(run(&mut r, "operators.graph").unwrap());
        assert_eq!(r.session.workspace, "rig.graph");
        assert!(r.session.graph_frame);
        let names: Vec<String> = r
            .session
            .selection
            .items()
            .iter()
            .map(|id| leaf(&r.scene.path_text(*id).unwrap()).to_string())
            .collect();
        assert_eq!(names, ["skin", "bulge", "smooth"]);
    }

    #[test]
    fn adding_an_operator_is_one_undo_step_that_runs_last_and_is_selected() {
        let mut r = rig();
        let body = aim(&mut r, "/Model/Body");
        assert!(run(&mut r, "operators.add.RigExecSmoothMover").unwrap());
        assert_eq!(r.session.outbox.len(), 1);
        assert_eq!(r.session.outbox[0].transaction.label, "Add Smooth to Body");
        land_here(&mut r.scene, &mut r.session).unwrap();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.draw(&mut ctx, &mut viewport).unwrap();
        let added = r.scene.path_id("/Rig/Deform/Body_smooth").unwrap();
        assert_eq!(r.session.selection.items(), [added]);
        assert_eq!(r.session.workspace, "rig.rig", "one that runs stays here");
        open(&mut r);
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(
            labels(&rows),
            [
                "Operators on Body",
                "skin",
                "bulge",
                "smooth",
                "Body_smooth"
            ]
        );
        assert_eq!(r.session.history.undo_depth(), 1);
        r.scene.undo().unwrap();
        r.session.selection.apply(SelectMode::Replace, &[body]);
        open(&mut r);
        assert_eq!(r.tool.menu_rows(&r.session).len(), 4);
    }

    #[test]
    fn a_second_operator_of_a_type_gets_a_name_of_its_own() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        run(&mut r, "operators.add.RigExecSmoothMover").unwrap();
        land_here(&mut r.scene, &mut r.session).unwrap();
        open(&mut r);
        run(&mut r, "operators.add.RigExecSmoothMover").unwrap();
        assert_eq!(
            r.session.outbox[0].transaction.commands,
            [Command::AddOperator {
                path: "/Rig/Deform/Body_smooth2".into(),
                type_name: "RigExecSmoothMover".into(),
                mesh: r.scene.path_id("/Model/Body").unwrap(),
                after: Some(r.scene.path_id("/Rig/Deform/Body_smooth").unwrap()),
            }]
        );
    }

    #[test]
    fn an_operator_that_waits_for_wiring_is_listed_as_not_run_and_shown_in_the_graph() {
        let mut r = rig();
        let body = aim(&mut r, "/Model/Body");
        run(&mut r, "operators.add.RigExecMatrixMover").unwrap();
        land_here(&mut r.scene, &mut r.session).unwrap();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut ctx = ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        };
        r.tool.draw(&mut ctx, &mut viewport).unwrap();
        // It moves nothing until it is wired, so the add ends where it
        // is wired, with the new operator selected and framed.
        assert_eq!(r.session.workspace, "rig.graph");
        assert!(r.session.graph_frame);
        let added = r.scene.path_id("/Rig/Deform/Body_matrix").unwrap();
        assert_eq!(r.session.selection.items(), [added]);
        r.session.workspace = "rig.rig";
        r.session.selection.apply(SelectMode::Replace, &[body]);
        open(&mut r);
        let rows = r.tool.menu_rows(&r.session);
        let last = rows.last().unwrap();
        assert_eq!(last.label, "Body_matrix");
        assert_eq!(last.detail, "Matrix, not run");
    }

    #[test]
    fn a_type_the_scene_does_not_offer_is_refused() {
        let mut r = rig();
        aim(&mut r, "/Model/Body");
        assert!(run(&mut r, "operators.add.RigExecCurveMover").is_err());
        // One the scene knows and no menu offers is refused too.
        assert!(run(&mut r, "operators.add.RigExecLatticeMover").is_err());
        assert!(r.session.outbox.is_empty());
        r.session.selection.apply(SelectMode::Replace, &[]);
        open(&mut r);
        assert!(run(&mut r, "operators.add.RigExecSmoothMover").is_err());
    }
}
