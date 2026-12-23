//! Touch groups: give each control the parts of the model that pick it.
//!
//! In Animate, Touch Pose selects a control when the animator touches the
//! model ([`crate::touch_pose`]). What it reads are touch regions: a
//! `RigExecTouchRegions` scope names a mesh, and each `RigExecTouchRegion`
//! under it lists faces of that mesh and the control they pick. This panel,
//! in Rig: Rig, authors them. Its rows are the rig's controls, and each
//! control's touch group is the parts whose faces pick it: one region on
//! each part, every face of it, in the group's colour.
//!
//! The menu on a mesh has a Touch groups row, which says the control that
//! mesh picks. The panel it opens lists the controls; pick one, and a tap
//! on a part of the model adds the part to that control's group, or, if it
//! is in another group, moves it over; a tap on a part already in the
//! group takes it out. "Add the parts it moves" gives the picked control
//! every mesh under the joints its constraints move, down to the next joint
//! another constraint moves, and "Every control" does that for every
//! control, leaving parts already in a group where they are. Each is one
//! undo step. The picked control's parts are lit in its colour.
//!
//! The scopes go under the rig root, in a `Touch` scope, one for each mesh
//! and named after it, so the rig carries them; Touch Pose finds them by
//! type, wherever they are.
//!
//! Replaces: touchPoseModel's region painting and saving, for whole parts.

use crate::deformer_toggles::focus;
use crate::touch_pose::{append, fill_key, TouchPose};
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::{layers, theme, MenuRow};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Result, Rgba, TouchRegion, Vec2};
use ovrig_viewport::Viewport;
use std::collections::HashSet;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "touch_groups",
    name: "Touch groups",
    workspaces: &["rig.rig"],
    surface: "Row of the menu on a mesh; panel that gives each control the parts of the model that pick it in Touch Pose",
    milestone: 4,
    replaces: "touchPoseModel's region painting and saving, for whole parts",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(TouchGroups::default())
}

/// The scope that names a mesh and holds its regions.
pub const REGIONS: &str = "RigExecTouchRegions";
/// One region: faces of the mesh, and the control they pick.
pub const REGION: &str = "RigExecTouchRegion";
/// The scope under the rig root that holds them.
const FOLDER: &str = "Touch";
/// How strongly Touch Pose tints a region it lights.
const ALPHA: f64 = 0.5;

const ROW: f32 = 22.0;
const WIDTH: f32 = 312.0;
const PAD: f32 = 6.0;
/// Where the panel sits in the pane.
const HOME: Vec2 = Vec2::new(352.0, 48.0);
/// How many controls the list shows at once.
const LIST_ROWS: usize = 8;
/// How many prims are looked through for the rig's wiring, at most.
const LOOK: usize = 20_000;
const LAYER: u32 = layers::EDITOR;

const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const HEADER: Rgba = Rgba::new(0.95, 0.62, 0.18, 1.0);
const BUTTON: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
const CHOSEN: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.3);

fn leaf(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

fn parent(text: &str) -> &str {
    text.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Each control's name in the panel, which also names its regions: its
/// own, or, where controls share it (fingers made from one class each have
/// a ProxCtrl), its own led by the nearest prim above it that tells it
/// apart, `Index_ProxCtrl`, `Thumb_MidCtrl`.
fn group_names(paths: &[&str]) -> Vec<String> {
    let split: Vec<Vec<&str>> = paths
        .iter()
        .map(|p| p.split('/').filter(|s| !s.is_empty()).collect())
        .collect();
    let own = |parts: &[&str]| parts.last().copied().unwrap_or("").to_string();
    split
        .iter()
        .enumerate()
        .map(|(me, parts)| {
            let name = own(parts);
            let twins: Vec<&Vec<&str>> = split
                .iter()
                .enumerate()
                .filter(|&(other, o)| other != me && own(o) == name)
                .map(|(_, o)| o)
                .collect();
            if twins.is_empty() {
                return name;
            }
            let above = &parts[..parts.len().saturating_sub(1)];
            above
                .iter()
                .rev()
                .find(|lead| twins.iter().all(|t| !t[..t.len() - 1].contains(lead)))
                .map_or_else(
                    || above.join("_") + "_" + &name,
                    |lead| format!("{lead}_{name}"),
                )
        })
        .collect()
}

/// The colour of the nth control's group: hues a golden angle apart, so
/// neighbours differ.
fn colour(n: usize) -> Rgba {
    let h = (n as f32 * 0.618_034).fract() * 6.0;
    let (s, v) = (0.65_f32, 0.95_f32);
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    Rgba::new(r + m, g + m, b + m, 1.0)
}

/// One control and its touch group.
#[derive(Clone, Debug)]
struct Group {
    control: PathId,
    name: String,
    colour: Rgba,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Header,
    Close,
    Label,
    Row(usize),
    Moves,
    Every,
}

#[derive(Clone, Debug)]
struct Item {
    rect: Rect,
    what: What,
    text: String,
    detail: String,
    on: bool,
    swatch: Option<Rgba>,
}

#[derive(Clone, Debug, Default)]
struct Layout {
    panel: Rect,
    items: Vec<Item>,
}

/// The panel.
#[derive(Default)]
pub struct TouchGroups {
    /// The mesh the menu opened on, and what its row says.
    menu: Option<(PathId, String)>,
    open: bool,
    rig: PathId,
    rig_path: String,
    groups: Vec<Group>,
    /// The group taps add to.
    current: Option<usize>,
    /// Every touch region on the stage, as last read.
    regions: Vec<TouchRegion>,
    top: usize,
    wheel: f32,
    /// What the last act came to.
    said: String,
    /// The scene's authored count when it was last read.
    seen: u64,
    /// A drag begun on the panel is under way.
    held: bool,
    /// How many faces the last frame lit.
    lit: usize,
    /// The lit parts as last drawn, and what they were drawn for (the
    /// camera, the pane, the time, the scene's authored count and the
    /// group), so a still frame does not cast every face again.
    lit_list: DrawList,
    lit_for: Vec<f64>,
}

impl TouchGroups {
    fn on(session: &Session) -> bool {
        INFO.workspaces.contains(&session.workspace)
    }

    fn is_mesh(scene: &mut dyn Scene, prim: PathId) -> bool {
        scene
            .prim_info(prim)
            .is_some_and(|info| info.type_name == "Mesh")
    }

    /// The mesh the selection is about: a mesh itself, or the one a
    /// selected operator moves.
    fn mesh_of(ctx: &mut ToolContext<'_>) -> Option<PathId> {
        let lead = ctx.session.selection.lead()?;
        if Self::is_mesh(ctx.scene, lead) {
            return Some(lead);
        }
        focus(&ctx.scene.deformers(), Some(lead))
    }

    /// The rig the mesh belongs with: the one whose path shares the most
    /// of the mesh's, else the first.
    fn rig_for(scene: &mut dyn Scene, mesh: Option<PathId>) -> Option<(PathId, String)> {
        let near = mesh
            .and_then(|m| scene.path_text(m).ok())
            .unwrap_or_default();
        let shared = |rig: &str| {
            rig.split('/')
                .zip(near.split('/'))
                .take_while(|(a, b)| a == b)
                .count()
        };
        let mut best: Option<(PathId, String, usize)> = None;
        for rig in scene.rigs() {
            let Ok(path) = scene.path_text(rig) else {
                continue;
            };
            let score = shared(&path);
            if best.as_ref().is_none_or(|b| score > b.2) {
                best = Some((rig, path, score));
            }
        }
        best.map(|(rig, path, _)| (rig, path))
    }

    fn open(&mut self, ctx: &mut ToolContext<'_>, mesh: Option<PathId>) {
        let Some((rig, rig_path)) = Self::rig_for(ctx.scene, mesh) else {
            ctx.session.said = Some("There is no rig to give touch groups to".into());
            return;
        };
        *self = TouchGroups {
            menu: self.menu.take(),
            open: true,
            rig,
            rig_path,
            ..TouchGroups::default()
        };
        // One tool at a time has the mesh, and taps on the model are this
        // panel's while it is open.
        ctx.session.mesh_panel = INFO.id;
        ctx.session.heat = None;
        let controls: Vec<(PathId, String)> = ctx
            .scene
            .controls(rig)
            .into_iter()
            .filter_map(|control| Some((control, ctx.scene.path_text(control).ok()?)))
            .collect();
        let paths: Vec<&str> = controls.iter().map(|(_, path)| path.as_str()).collect();
        self.groups = controls
            .iter()
            .zip(group_names(&paths))
            .enumerate()
            .map(|(n, ((control, _), name))| Group {
                control: *control,
                name,
                colour: colour(n),
            })
            .collect();
        self.read(ctx.scene);
        let picked = mesh
            .and_then(|m| self.region_on(m))
            .map(|r| r.control)
            .and_then(|c| self.groups.iter().position(|g| g.control == c));
        self.current = picked.or((!self.groups.is_empty()).then_some(0));
        self.said = if self.groups.is_empty() {
            "This rig has no controls yet".into()
        } else {
            "Pick a control, then tap the parts that pick it".into()
        };
    }

    /// Reads the touch regions as the scene has them now.
    fn read(&mut self, scene: &mut dyn Scene) {
        self.seen = scene.authored();
        self.regions = scene.touch_regions();
        for (n, group) in self.groups.iter_mut().enumerate() {
            group.colour = self
                .regions
                .iter()
                .find(|r| r.control == group.control)
                .map_or(colour(n), |r| {
                    Rgba::new(r.color.r, r.color.g, r.color.b, 1.0)
                });
        }
    }

    fn close(&mut self, ctx: &mut ToolContext<'_>) {
        if ctx.session.mesh_panel == INFO.id {
            ctx.session.mesh_panel = "";
            ctx.session.mesh_panel_rect = None;
        }
        *self = TouchGroups {
            menu: self.menu.take(),
            ..TouchGroups::default()
        };
    }

    /// Closes the panel when another tool has taken the mesh.
    fn give_way(&mut self, ctx: &mut ToolContext<'_>) {
        if self.open && ctx.session.mesh_panel != INFO.id {
            self.close(ctx);
        }
    }

    /// The region a mesh has, whichever control it picks.
    fn region_on(&self, mesh: PathId) -> Option<&TouchRegion> {
        self.regions.iter().find(|r| r.mesh == mesh)
    }

    fn parts(&self, group: usize) -> usize {
        self.groups.get(group).map_or(0, |g| {
            self.regions
                .iter()
                .filter(|r| r.control == g.control)
                .count()
        })
    }

    fn name_of_control(&self, control: PathId, scene: &mut dyn Scene) -> String {
        self.groups
            .iter()
            .find(|g| g.control == control)
            .map(|g| g.name.clone())
            .or_else(|| scene.path_text(control).ok().map(|p| leaf(&p).to_string()))
            .unwrap_or_else(|| "no control".into())
    }

    /// Every constraint's sources and the prims it moves, under the rig.
    fn wiring(scene: &mut dyn Scene, rig: PathId) -> Vec<(Vec<PathId>, Vec<PathId>)> {
        let mut out = Vec::new();
        let mut stack = vec![rig];
        let mut looked = 0;
        while let Some(at) = stack.pop() {
            for info in scene.prim_children(Some(at)) {
                looked += 1;
                if looked > LOOK {
                    return out;
                }
                // A class is a template, wired only in what inherits it.
                if info.class {
                    continue;
                }
                if info.children > 0 {
                    stack.push(info.path);
                }
                let Ok(path) = scene.path_text(info.path) else {
                    continue;
                };
                let links = |scene: &mut dyn Scene, name: &str| {
                    scene
                        .path_id(&format!("{path}.rigExec:{name}"))
                        .map(|p| scene.property_links(p))
                        .unwrap_or_default()
                };
                let sources = links(scene, "sources");
                if sources.is_empty() {
                    continue;
                }
                let moves = links(scene, "moves");
                if !moves.is_empty() {
                    out.push((sources, moves));
                }
            }
        }
        out
    }

    /// The meshes a control moves: every mesh under the joints its
    /// constraints move, down to the next joint another constraint moves.
    fn moved_parts(scene: &mut dyn Scene, rig: PathId, control: PathId) -> Vec<PathId> {
        let wiring = Self::wiring(scene, rig);
        let mut joints: HashSet<PathId> = HashSet::new();
        for (_, moves) in &wiring {
            for &m in moves {
                if !Self::is_mesh(scene, m) {
                    joints.insert(m);
                }
            }
        }
        let mut parts = Vec::new();
        for (sources, moves) in &wiring {
            if !sources.contains(&control) {
                continue;
            }
            for &joint in moves {
                if !joints.contains(&joint) {
                    continue;
                }
                let mut stack = vec![joint];
                while let Some(at) = stack.pop() {
                    for info in scene.prim_children(Some(at)) {
                        if !info.active || joints.contains(&info.path) {
                            continue;
                        }
                        if info.type_name == "Mesh" {
                            if !parts.contains(&info.path) {
                                parts.push(info.path);
                            }
                        } else if info.children > 0 {
                            stack.push(info.path);
                        }
                    }
                }
            }
        }
        parts
    }

    fn exists(scene: &mut dyn Scene, path: &str) -> bool {
        scene
            .path_id(path)
            .ok()
            .and_then(|id| scene.prim_info(id))
            .is_some()
    }

    /// The commands that put `mesh` in `group`, taking it out of the group
    /// it is in. False when it has no faces or is in the group already.
    fn add_commands(
        &self,
        scene: &mut dyn Scene,
        mesh: PathId,
        group: usize,
        made: &mut HashSet<String>,
        out: &mut Vec<Command>,
    ) -> Result<bool> {
        let Some(group) = self.groups.get(group) else {
            return Ok(false);
        };
        let faces = scene.mesh_topology(mesh).map_or(0, |t| t.counts.len());
        if faces == 0 {
            return Ok(false);
        }
        let scope = match self.region_on(mesh) {
            Some(region) if region.control == group.control => return Ok(false),
            Some(region) => {
                out.push(Command::RemovePrim {
                    prim: region.region,
                });
                parent(&scene.path_text(region.region)?).to_string()
            }
            None => {
                let folder = format!("{}/{FOLDER}", self.rig_path);
                if !made.contains(&folder) && !Self::exists(scene, &folder) {
                    out.push(Command::DefinePrim {
                        path: folder.clone(),
                        type_name: "Scope".into(),
                    });
                    made.insert(folder.clone());
                }
                let name = leaf(&scene.path_text(mesh)?).to_string();
                let mut scope = format!("{folder}/{name}");
                let mut n = 2;
                while made.contains(&scope) || Self::exists(scene, &scope) {
                    scope = format!("{folder}/{name}_{n}");
                    n += 1;
                }
                made.insert(scope.clone());
                out.push(Command::DefinePrim {
                    path: scope.clone(),
                    type_name: REGIONS.into(),
                });
                out.push(Command::SetTargets {
                    relationship: scene.path_id(&format!("{scope}.rigExec:touch:mesh"))?,
                    targets: vec![mesh],
                });
                out.push(Command::SetValues {
                    attribute: scene.path_id(&format!("{scope}.rigExec:touch:alpha"))?,
                    time: f64::NAN,
                    values: vec![ALPHA],
                });
                scope
            }
        };
        let region = format!("{scope}/{}", group.name);
        out.push(Command::DefinePrim {
            path: region.clone(),
            type_name: REGION.into(),
        });
        out.push(Command::SetTargets {
            relationship: scene.path_id(&format!("{region}.rigExec:touch:control"))?,
            targets: vec![group.control],
        });
        out.push(Command::SetValues {
            attribute: scene.path_id(&format!("{region}.rigExec:touch:faces"))?,
            time: f64::NAN,
            values: (0..faces).map(|f| f as f64).collect(),
        });
        let c = group.colour;
        out.push(Command::SetValues {
            attribute: scene.path_id(&format!("{region}.rigExec:touch:color"))?,
            time: f64::NAN,
            values: vec![f64::from(c.r), f64::from(c.g), f64::from(c.b)],
        });
        Ok(true)
    }

    /// The command that takes a region away: its scope with it, when the
    /// scope holds nothing else.
    fn remove_command(&self, scene: &mut dyn Scene, region: &TouchRegion) -> Result<Command> {
        let path = scene.path_text(region.region)?;
        let scope = parent(&path).to_string();
        let others = self
            .regions
            .iter()
            .filter(|r| r.region != region.region)
            .filter_map(|r| scene.path_text(r.region).ok())
            .any(|p| parent(&p) == scope);
        if others {
            return Ok(Command::RemovePrim {
                prim: region.region,
            });
        }
        Ok(Command::RemovePrim {
            prim: scene.path_id(&scope)?,
        })
    }

    fn commit(&mut self, ctx: &mut ToolContext<'_>, label: String, commands: Vec<Command>) {
        ctx.session.commit(Transaction { label, commands }, false);
    }

    /// A tap on a part of the model.
    fn tap_part(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId) -> Result<()> {
        let Some(current) = self.current.filter(|&c| c < self.groups.len()) else {
            self.said = "Pick a control first".into();
            return Ok(());
        };
        let part = leaf(&ctx.scene.path_text(mesh)?).to_string();
        let name = self.groups[current].name.clone();
        if let Some(region) = self.region_on(mesh).cloned() {
            if region.control == self.groups[current].control {
                let command = self.remove_command(ctx.scene, &region)?;
                self.commit(
                    ctx,
                    format!("Take {part} out of {name}'s touch group"),
                    vec![command],
                );
                self.said = format!("{part} no longer picks {name}");
                return Ok(());
            }
        }
        let was = self
            .region_on(mesh)
            .map(|r| r.control)
            .map(|c| self.name_of_control(c, ctx.scene));
        let mut commands = Vec::new();
        if !self.add_commands(ctx.scene, mesh, current, &mut HashSet::new(), &mut commands)? {
            self.said = format!("{part} has no faces to touch");
            return Ok(());
        }
        self.commit(ctx, format!("Add {part} to {name}'s touch group"), commands);
        self.said = match was {
            Some(was) => format!("{part} picks {name} now, not {was}"),
            None => format!("{part} picks {name}"),
        };
        Ok(())
    }

    /// Gives the picked control the parts it moves.
    fn add_moved(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let Some(current) = self.current.filter(|&c| c < self.groups.len()) else {
            self.said = "Pick a control first".into();
            return Ok(());
        };
        let group = self.groups[current].clone();
        let parts = Self::moved_parts(ctx.scene, self.rig, group.control);
        let (mut commands, mut made, mut added) = (Vec::new(), HashSet::new(), 0);
        for part in parts.iter().copied() {
            if self.add_commands(ctx.scene, part, current, &mut made, &mut commands)? {
                added += 1;
            }
        }
        self.said = if parts.is_empty() {
            format!(
                "{} moves no parts: wire its constraint to a joint",
                group.name
            )
        } else if added == 0 {
            format!("{} has every part it moves", group.name)
        } else {
            self.commit(
                ctx,
                format!("Give {} the parts it moves", group.name),
                commands,
            );
            format!("{} picks {added} parts", group.name)
        };
        Ok(())
    }

    /// Gives every control the parts it moves that are in no group yet.
    fn add_every(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        let (mut commands, mut made) = (Vec::new(), HashSet::new());
        let mut taken: HashSet<PathId> = self.regions.iter().map(|r| r.mesh).collect();
        let (mut added, mut controls) = (0, 0);
        for n in 0..self.groups.len() {
            let parts = Self::moved_parts(ctx.scene, self.rig, self.groups[n].control);
            let before = added;
            for part in parts {
                if taken.contains(&part) {
                    continue;
                }
                if self.add_commands(ctx.scene, part, n, &mut made, &mut commands)? {
                    taken.insert(part);
                    added += 1;
                }
            }
            if added > before {
                controls += 1;
            }
        }
        self.said = if added == 0 {
            "Every part the controls move has a group".into()
        } else {
            self.commit(
                ctx,
                "Give every control the parts it moves".into(),
                commands,
            );
            format!("{added} parts for {controls} controls")
        };
        Ok(())
    }

    fn act(&mut self, ctx: &mut ToolContext<'_>, what: What) -> Result<()> {
        match what {
            What::Close => self.close(ctx),
            What::Row(i) => {
                if let Some(group) = self.groups.get(i) {
                    self.current = Some(i);
                    let parts = self.parts(i);
                    self.said = if parts == 0 {
                        format!("Tap the parts that pick {}", group.name)
                    } else {
                        format!("{} is picked by {parts} parts", group.name)
                    };
                }
            }
            What::Moves => self.add_moved(ctx)?,
            What::Every => self.add_every(ctx)?,
            What::Header | What::Label => {}
        }
        Ok(())
    }

    fn scroll(&mut self, by: i64) {
        let most = self.groups.len().saturating_sub(LIST_ROWS) as i64;
        self.top = (self.top as i64 + by).clamp(0, most.max(0)) as usize;
    }

    fn layout(&self, pane: Rect) -> Layout {
        if !self.open {
            return Layout::default();
        }
        let origin = Vec2::new(pane.min.x + HOME.x, pane.min.y + HOME.y);
        let mut items: Vec<Item> = Vec::new();
        let mut y = origin.y + PAD;
        let mut line = |cells: Vec<Item>, y: &mut f32| {
            let width = (WIDTH - PAD * 2.0) / cells.len().max(1) as f32;
            for (i, mut item) in cells.into_iter().enumerate() {
                item.rect = Rect::from_xywh(
                    origin.x + PAD + width * i as f32 + 1.0,
                    *y + 1.0,
                    width - 2.0,
                    ROW - 2.0,
                );
                items.push(item);
            }
            *y += ROW;
        };
        let cell = |what: What, text: &str| Item {
            rect: Rect::default(),
            what,
            text: text.to_string(),
            detail: String::new(),
            on: false,
            swatch: None,
        };
        line(vec![cell(What::Header, "Touch groups")], &mut y);
        line(
            vec![cell(What::Label, "Control, and the parts that pick it")],
            &mut y,
        );
        if self.groups.is_empty() {
            line(vec![cell(What::Label, "No controls")], &mut y);
        }
        for (i, group) in self
            .groups
            .iter()
            .enumerate()
            .skip(self.top)
            .take(LIST_ROWS)
        {
            let parts = self.parts(i);
            let detail = match parts {
                0 => String::new(),
                1 => "1 part".to_string(),
                n => format!("{n} parts"),
            };
            line(
                vec![Item {
                    rect: Rect::default(),
                    what: What::Row(i),
                    text: group.name.clone(),
                    detail,
                    on: self.current == Some(i),
                    swatch: Some(group.colour),
                }],
                &mut y,
            );
        }
        line(
            vec![
                cell(What::Moves, "Add the parts it moves"),
                cell(What::Every, "Every control"),
            ],
            &mut y,
        );
        line(vec![cell(What::Label, &self.said)], &mut y);
        let panel = Rect::from_xywh(origin.x, origin.y, WIDTH, y - origin.y + PAD);
        if let Some(header) = items.first() {
            let close = Rect::from_xywh(header.rect.max.x - ROW, header.rect.min.y, ROW, ROW - 2.0);
            let mut x = cell(What::Close, "x");
            x.rect = close;
            items.push(x);
        }
        Layout { panel, items }
    }

    /// The name a script taps an item by.
    fn name_of(&self, what: &What) -> String {
        match what {
            What::Header => "header".into(),
            What::Close => "close".into(),
            What::Label => "label".into(),
            What::Row(i) => format!(
                "row:{}",
                self.groups.get(*i).map_or("", |g| g.name.as_str())
            ),
            What::Moves => "moves".into(),
            What::Every => "every".into(),
        }
    }

    fn draw_panel(&self, list: &mut DrawList, layout: &Layout) {
        list.rect(layout.panel, 8.0, theme::PANEL, theme::NONE, LAYER);
        for item in &layout.items {
            let r = item.rect;
            let text_at = Vec2::new(r.min.x + 8.0, r.min.y + 4.0);
            match &item.what {
                What::Header => {
                    let text = font::fit(&item.text, r.width() - ROW - 12.0, 13.0);
                    list.text(text_at, 13.0, HEADER, &text, LAYER + 2);
                }
                What::Close => {
                    list.text(text_at, 13.0, DIM, &item.text, LAYER + 2);
                }
                What::Label => {
                    let text = font::fit(&item.text, r.width() - 12.0, 12.0);
                    list.text(text_at, 12.0, DIM, &text, LAYER + 2);
                }
                What::Row(_) => {
                    if item.on {
                        list.rect(r, 4.0, CHOSEN, theme::NONE, LAYER + 1);
                    }
                    let swatch = Rect::from_xywh(r.min.x + 6.0, r.min.y + 4.0, 12.0, 12.0);
                    let fill = item.swatch.unwrap_or(DIM);
                    list.rect(swatch, 3.0, fill, theme::LINE, LAYER + 2);
                    let left = swatch.max.x + 8.0;
                    let room = r.max.x - left - 16.0 - font::width(&item.detail, 12.0);
                    let text = font::fit(&item.text, room, 13.0);
                    list.text(
                        Vec2::new(left, r.min.y + 4.0),
                        13.0,
                        theme::TEXT,
                        &text,
                        LAYER + 2,
                    );
                    let detail = Vec2::new(
                        r.max.x - 8.0 - font::width(&item.detail, 12.0),
                        r.min.y + 4.0,
                    );
                    list.text(detail, 12.0, DIM, &item.detail, LAYER + 2);
                }
                What::Moves | What::Every => {
                    list.rect(r, 4.0, BUTTON, theme::NONE, LAYER + 1);
                    let text = font::fit(&item.text, r.width() - 14.0, 12.0);
                    list.text(text_at, 12.0, theme::TEXT, &text, LAYER + 2);
                }
            }
        }
    }
}

impl Tool for TouchGroups {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn front(&self) -> bool {
        self.open
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        // Every mesh has the row; it says the control the mesh picks.
        self.menu = Self::mesh_of(ctx).map(|mesh| {
            let regions = ctx.scene.touch_regions();
            let detail = regions
                .iter()
                .find(|r| r.mesh == mesh)
                .and_then(|r| ctx.scene.path_text(r.control).ok())
                .map_or_else(|| "none".to_string(), |c| format!("picks {}", leaf(&c)));
            (mesh, detail)
        });
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        let Some((_, detail)) = self.menu.as_ref().filter(|_| Self::on(session)) else {
            return Vec::new();
        };
        vec![MenuRow::new("touch_groups.open", "Touch groups").detail(detail)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        match command {
            "touch_groups.open" => {
                if !Self::on(ctx.session) {
                    return Ok(false);
                }
                let mesh = Self::mesh_of(ctx).or(self.menu.as_ref().map(|m| m.0));
                self.open(ctx, mesh);
                Ok(true)
            }
            "touch_groups.close" => {
                self.close(ctx);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        self.give_way(ctx);
        if !self.open || !Self::on(ctx.session) {
            return Ok(false);
        }
        let layout = self.layout(ctx.view.rect);
        match gesture {
            Gesture::Tap {
                position,
                modifiers,
                ..
            } => {
                if layout.panel.contains(*position) {
                    let hit = layout
                        .items
                        .iter()
                        .rev()
                        .find(|item| item.rect.contains(*position))
                        .map(|item| item.what.clone());
                    if let Some(what) = hit {
                        self.act(ctx, what)?;
                    }
                    return Ok(true);
                }
                // Alt is the camera's.
                if modifiers.alt {
                    return Ok(false);
                }
                let (origin, direction) = ctx.view.ray(*position);
                let Some(hit) = ctx.scene.mesh_cast(origin, direction) else {
                    return Ok(false);
                };
                self.tap_part(ctx, hit.mesh)?;
                Ok(true)
            }
            Gesture::Scroll { position, lines } => {
                if !layout.panel.contains(*position) {
                    return Ok(false);
                }
                self.wheel -= lines * 3.0;
                let whole = self.wheel.trunc();
                self.wheel -= whole;
                self.scroll(whole as i64);
                Ok(true)
            }
            // A drag begun on the panel is the panel's until it ends, so
            // nothing under it moves.
            Gesture::DragBegin { point, .. } => {
                self.held = layout.panel.contains(point.position);
                Ok(self.held)
            }
            Gesture::Drag { .. } => Ok(self.held),
            Gesture::DragEnd { .. } => Ok(std::mem::take(&mut self.held)),
            _ => Ok(false),
        }
    }

    fn describe(&self) -> Option<String> {
        if !self.open {
            return Some("open=none".into());
        }
        let current = self
            .current
            .and_then(|c| self.groups.get(c))
            .map_or("none", |g| g.name.as_str());
        let grouped = (0..self.groups.len())
            .filter(|&g| self.parts(g) > 0)
            .count();
        let total: usize = (0..self.groups.len()).map(|g| self.parts(g)).sum();
        let said = if self.said.is_empty() {
            "none".to_string()
        } else {
            self.said.replace(' ', "_")
        };
        Some(format!(
            "open=yes current={current} parts={} groups={grouped} total={total} lit={} said={said}",
            self.current.map_or(0, |c| self.parts(c)),
            self.lit
        ))
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        // A control out of the list's sight is brought into it.
        if let Some(name) = what.strip_prefix("row:") {
            if let Some(at) = self.groups.iter().position(|g| g.name == name) {
                if at < self.top || at >= self.top + LIST_ROWS {
                    self.top = at.min(self.groups.len().saturating_sub(LIST_ROWS));
                }
            }
        }
        let layout = self.layout(pane);
        layout
            .items
            .iter()
            .rev()
            .find(|item| self.name_of(&item.what) == what)
            .map(|item| {
                Vec2::new(
                    (item.rect.min.x + item.rect.max.x) * 0.5,
                    (item.rect.min.y + item.rect.max.y) * 0.5,
                )
            })
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        self.give_way(ctx);
        if !self.open {
            return Ok(());
        }
        if ctx.scene.authored() != self.seen {
            // An undo, or an edit made elsewhere, shows here.
            self.read(ctx.scene);
        }
        let layout = self.layout(viewport.rect);
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_panel(&mut list, &layout);
        // The picked control's parts, lit in its colour, cast again only
        // when what they were drawn for changes.
        let group = self.current.and_then(|c| self.groups.get(c)).cloned();
        match group {
            Some(group) if !ctx.session.playing => {
                let mut key = fill_key(ctx.view, ctx.session.time(), self.seen);
                key.push(group.control.0 as f64);
                if key != self.lit_for {
                    let regions: Vec<PathId> = self
                        .regions
                        .iter()
                        .filter(|r| r.control == group.control)
                        .map(|r| r.region)
                        .collect();
                    self.lit_list.clear();
                    self.lit = 0;
                    for region in regions {
                        self.lit += TouchPose::fill(
                            &mut self.lit_list,
                            ctx.scene,
                            ctx.view,
                            region,
                            group.colour,
                            0.55,
                        );
                    }
                    self.lit_for = key;
                }
                append(&mut list, &self.lit_list);
            }
            _ => {
                self.lit = 0;
                self.lit_for.clear();
            }
        }
        viewport.editor_overlay = list;
        viewport.claims.push(layout.panel);
        ctx.session.mesh_panel_rect = Some(layout.panel);
        // A tap on a part gives it to the group; one off every part still
        // picks.
        viewport.tap_claims.push(viewport.rect);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_render::NullRenderer;
    use ovrig_scene::{land_here, NullScene};
    use ovrig_types::{Modifiers, PointerDevice};
    use ovrig_viewport::ViewState;

    struct Rig {
        scene: NullScene,
        session: Session,
        tool: TouchGroups,
        view: ViewState,
    }

    const PANE: Rect = Rect {
        min: Vec2::new(0.0, 0.0),
        max: Vec2::new(1280.0, 800.0),
    };
    const ROOT: &str = "/Rig/Root_ctl";
    const SPINE: &str = "/Rig/Spine_ctl";
    /// The model: a chest under a spine joint, a hand under a hand joint
    /// inside it, and a prop no constraint moves.
    const CHEST: &str = "/Model/Spine/Chest";
    const BELT: &str = "/Model/Spine/Belt";
    const HAND: &str = "/Model/Spine/Hand/Palm";
    const PROP: &str = "/Model/Prop";

    impl Rig {
        fn new() -> Rig {
            let mut scene = NullScene::new();
            let mut session = Session::new(scene.time_range());
            session.workspace = "rig.rig";
            let mut commands = Vec::new();
            for (path, type_name) in [
                ("/Model/Spine", "Xform"),
                (CHEST, "Mesh"),
                (BELT, "Mesh"),
                ("/Model/Spine/Hand", "Xform"),
                (HAND, "Mesh"),
                (PROP, "Mesh"),
                ("/Rig/SpineParent", "RigExecParentConstraint"),
                ("/Rig/HandParent", "RigExecParentConstraint"),
            ] {
                commands.push(Command::DefinePrim {
                    path: path.into(),
                    type_name: type_name.into(),
                });
            }
            let link = |scene: &mut NullScene, rel: &str, to: &str| Command::SetTargets {
                relationship: scene.path_id(rel).unwrap(),
                targets: vec![scene.path_id(to).unwrap()],
            };
            commands.push(link(&mut scene, "/Rig/SpineParent.rigExec:sources", SPINE));
            commands.push(link(
                &mut scene,
                "/Rig/SpineParent.rigExec:moves",
                "/Model/Spine",
            ));
            commands.push(link(&mut scene, "/Rig/HandParent.rigExec:sources", ROOT));
            commands.push(link(
                &mut scene,
                "/Rig/HandParent.rigExec:moves",
                "/Model/Spine/Hand",
            ));
            scene
                .apply(&Transaction {
                    label: "model".into(),
                    commands,
                })
                .unwrap();
            let view = ViewState {
                rect: PANE,
                ..Default::default()
            };
            Rig {
                scene,
                session,
                tool: TouchGroups::default(),
                view,
            }
        }

        fn id(&mut self, path: &str) -> PathId {
            self.scene.path_id(path).unwrap()
        }

        fn ctx(&mut self) -> (ToolContext<'_>, &mut TouchGroups) {
            (
                ToolContext {
                    session: &mut self.session,
                    scene: &mut self.scene,
                    view: &self.view,
                },
                &mut self.tool,
            )
        }

        fn draw(&mut self) {
            let mut viewport = Viewport::new(Box::new(NullRenderer::new(1280, 800)), 1280, 800);
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            };
            self.tool.draw(&mut ctx, &mut viewport).unwrap();
        }

        fn land(&mut self) {
            land_here(&mut self.scene, &mut self.session).unwrap();
            self.draw();
        }

        fn select(&mut self, path: &str) {
            let id = self.id(path);
            self.session.selection.apply(SelectMode::Replace, &[id]);
        }

        fn open_on(&mut self, path: &str) {
            self.select(path);
            let (mut ctx, tool) = self.ctx();
            tool.menu_opening(&mut ctx);
            assert!(tool.on_command(&mut ctx, "touch_groups.open").unwrap());
            self.draw();
        }

        fn tap(&mut self, what: &str) {
            let at = self.tool.target(PANE, what).expect(what);
            self.gesture(at);
        }

        fn gesture(&mut self, at: Vec2) {
            let gesture = Gesture::Tap {
                device: PointerDevice::Mouse,
                position: at,
                modifiers: Modifiers::default(),
            };
            let (mut ctx, tool) = self.ctx();
            tool.on_gesture(&mut ctx, &gesture).unwrap();
            self.land();
        }

        /// A tap on the model, landing on `mesh`.
        fn touch(&mut self, mesh: &str) {
            let hit = ovrig_types::MeshHit {
                mesh: self.id(mesh),
                face: 0,
                point: 0,
                edge: [0, 1],
                position: [0.0; 3],
                distance: 5.0,
            };
            self.scene.set_mesh_under(Some(hit));
            self.gesture(Vec2::new(100.0, 600.0));
        }

        fn said(&self) -> String {
            self.tool.describe().unwrap()
        }

        /// Each authored region: its mesh's name and its control's name.
        fn regions(&mut self) -> Vec<(String, String)> {
            let body = self.scene.path_id("/Geom/body").unwrap();
            let mut out: Vec<(String, String)> = self
                .scene
                .touch_regions()
                .into_iter()
                .filter(|r| r.mesh != body)
                .map(|r| {
                    let mesh = self.scene.path_text(r.mesh).unwrap();
                    let control = self.scene.path_text(r.control).unwrap();
                    (leaf(&mesh).to_string(), leaf(&control).to_string())
                })
                .collect();
            out.sort();
            out
        }
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn controls_that_share_a_name_are_told_apart_by_the_prim_above_them() {
        let names = group_names(&[
            "/Arm/Rig/WristCtrl",
            "/Arm/Rig/WristCtrl/Index/ProxCtrl",
            "/Arm/Rig/WristCtrl/Index/ProxCtrl/MidCtrl",
            "/Arm/Rig/WristCtrl/Thumb/ProxCtrl",
            "/Arm/Rig/WristCtrl/Thumb/ProxCtrl/MidCtrl",
        ]);
        assert_eq!(
            names,
            [
                "WristCtrl",
                "Index_ProxCtrl",
                "Index_MidCtrl",
                "Thumb_ProxCtrl",
                "Thumb_MidCtrl"
            ]
        );
        // With nothing above to tell them apart, the whole path does.
        assert_eq!(group_names(&["/A/B/C", "/A/B/C"]), ["A_B_C", "A_B_C"]);
    }

    #[test]
    fn every_mesh_menu_has_a_row_that_says_what_it_picks() {
        let mut r = Rig::new();
        r.select(CHEST);
        let (mut ctx, tool) = r.ctx();
        tool.menu_opening(&mut ctx);
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "Touch groups");
        assert_eq!(rows[0].detail, "none");
        // Not in Animate, and not on a control.
        r.session.workspace = "animate";
        assert!(r.tool.menu_rows(&r.session).is_empty());
        r.session.workspace = "rig.rig";
        r.select(ROOT);
        let (mut ctx, tool) = r.ctx();
        tool.menu_opening(&mut ctx);
        assert!(r.tool.menu_rows(&r.session).is_empty());
    }

    #[test]
    fn a_tap_on_a_part_adds_it_to_the_picked_control_and_again_takes_it_out() {
        let mut r = Rig::new();
        r.open_on(CHEST);
        // The stand-in's demo body is already a part of each of its three
        // controls' groups.
        assert!(
            r.said()
                .starts_with("open=yes current=Root_ctl parts=1 groups=3"),
            "{}",
            r.said()
        );
        assert_eq!(r.session.mesh_panel, INFO.id);
        r.tap("row:Spine_ctl");
        r.touch(CHEST);
        assert_eq!(r.regions(), pairs(&[("Chest", "Spine_ctl")]));
        assert!(
            r.said().contains("current=Spine_ctl parts=2"),
            "{}",
            r.said()
        );
        assert!(
            r.said().contains("said=Chest_picks_Spine_ctl"),
            "{}",
            r.said()
        );
        // Every face, in the group's colour, under the rig's Touch scope.
        let region = *r.scene.touch_regions().last().unwrap();
        assert_eq!(
            r.scene.path_text(region.region).unwrap(),
            "/Rig/Touch/Chest/Spine_ctl"
        );
        // Spine_ctl's group keeps the colour its demo region already has.
        assert!((region.color.r - 0.3).abs() < 1e-6 && (region.color.a - 0.5).abs() < 1e-6);
        r.touch(BELT);
        assert_eq!(
            r.regions(),
            pairs(&[("Belt", "Spine_ctl"), ("Chest", "Spine_ctl")])
        );
        // Again: out, and its scope with it.
        r.touch(CHEST);
        assert_eq!(r.regions(), pairs(&[("Belt", "Spine_ctl")]));
        let chest = r.id("/Rig/Touch/Chest");
        assert!(r.scene.prim_info(chest).is_none());
        // Each tap is one undo step.
        r.scene.undo().unwrap();
        r.draw();
        assert_eq!(
            r.regions(),
            pairs(&[("Belt", "Spine_ctl"), ("Chest", "Spine_ctl")])
        );
    }

    #[test]
    fn a_part_in_another_group_moves_over() {
        let mut r = Rig::new();
        r.open_on(CHEST);
        r.tap("row:Spine_ctl");
        r.touch(CHEST);
        r.tap("row:Root_ctl");
        r.touch(CHEST);
        assert_eq!(r.regions(), pairs(&[("Chest", "Root_ctl")]));
        assert!(
            r.said()
                .contains("said=Chest_picks_Root_ctl_now,_not_Spine_ctl"),
            "{}",
            r.said()
        );
        // The menu says so.
        r.select(CHEST);
        let (mut ctx, tool) = r.ctx();
        tool.menu_opening(&mut ctx);
        assert_eq!(r.tool.menu_rows(&r.session)[0].detail, "picks Root_ctl");
    }

    #[test]
    fn a_control_takes_the_parts_its_constraints_move_and_every_control_fills_the_rest() {
        let mut r = Rig::new();
        r.open_on(CHEST);
        r.tap("row:Spine_ctl");
        r.tap("moves");
        // The spine moves the chest and the belt; the hand is the root's.
        assert_eq!(
            r.regions(),
            pairs(&[("Belt", "Spine_ctl"), ("Chest", "Spine_ctl")])
        );
        assert!(
            r.said().contains("said=Spine_ctl_picks_2_parts"),
            "{}",
            r.said()
        );
        // Moving the belt to the root by hand stays as it is when every
        // control is filled.
        r.tap("row:Root_ctl");
        r.touch(BELT);
        r.tap("every");
        assert_eq!(
            r.regions(),
            pairs(&[
                ("Belt", "Root_ctl"),
                ("Chest", "Spine_ctl"),
                ("Palm", "Root_ctl")
            ])
        );
        assert!(
            r.said().contains("said=1_parts_for_1_controls"),
            "{}",
            r.said()
        );
        // One undo takes the whole fill back.
        r.scene.undo().unwrap();
        r.draw();
        assert_eq!(
            r.regions(),
            pairs(&[("Belt", "Root_ctl"), ("Chest", "Spine_ctl")])
        );
        r.tap("every");
        r.tap("every");
        assert!(
            r.said()
                .contains("said=Every_part_the_controls_move_has_a_group"),
            "{}",
            r.said()
        );
    }

    #[test]
    fn a_control_that_moves_nothing_says_so() {
        let mut r = Rig::new();
        r.open_on(PROP);
        let hand = r
            .tool
            .groups
            .iter()
            .position(|g| g.name == "hand_ctl")
            .unwrap();
        r.tool.current = Some(hand);
        r.tap("moves");
        assert!(r.regions().is_empty());
        assert!(r.said().contains("moves_no_parts"), "{}", r.said());
    }

    #[test]
    fn closing_and_another_panel_taking_the_mesh_close_it() {
        let mut r = Rig::new();
        r.open_on(CHEST);
        r.tap("close");
        assert_eq!(r.said(), "open=none");
        assert_eq!(r.session.mesh_panel, "");
        r.open_on(CHEST);
        r.session.mesh_panel = "wrap";
        r.draw();
        assert_eq!(r.said(), "open=none");
        // A tap off every mesh is left to the viewport.
        r.open_on(CHEST);
        r.scene.set_mesh_under(None);
        let gesture = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: Vec2::new(100.0, 600.0),
            modifiers: Modifiers::default(),
        };
        let (mut ctx, tool) = r.ctx();
        assert!(!tool.on_gesture(&mut ctx, &gesture).unwrap());
    }
}
