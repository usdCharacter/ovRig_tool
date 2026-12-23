//! Wrap: one mesh rides another's surface.
//!
//! A detailed mesh is often moved by a simpler one: round cords by flat
//! strips the cloth mover can simulate, say. A wrap is a mover, a surface
//! binding mover: the wheel's Add operator wedge has it under Bind, as
//! Wrap, and adding one opens the Wrap panel on the mesh. Until a mesh has
//! one, its menu has no Wrap row and there is no panel; once it has one,
//! the menu's Wrap row opens the panel again, and the panel closes when
//! the mover goes, by undo or a delete. The panel lists the other meshes,
//! the nearest first, to pick the one it follows: the driver. Bind ties
//! every point of the mesh, where both rest, to the nearest spot on the
//! driver's triangles, as barycentric weights and an offset in that spot's
//! frame, in the mesh's wrap mover ([`Command::Wrap`]). The driver is read
//! once its own movers have run, so the mesh follows the cloth that moves
//! it. Binding again after a change of either mesh's rest shape, or of the
//! driver, rebinds the same mover, one undo step each.
//!
//! "Each piece follows its nearest piece" ties each connected piece of the
//! mesh, a cord, to the one piece of the driver nearest it as a whole, a
//! strip, so where two cords lie close neither pulls on the other's
//! strip. The eye hides or shows the driver, which is usually only there
//! to move the mesh, by its `visibility` in the edit target.
//!
//! Replaces: Maya's Wrap deformer and Houdini's Point Deform, set up from
//! one panel.

use crate::deformer_toggles::focus;
use crate::{Tool, ToolContext, ToolInfo};
use ovrig_core::{Command, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::{layers, theme, Icon, MenuRow};
use ovrig_scene::Scene;
use ovrig_types::draw::DrawList;
use ovrig_types::{font, PathId, Rect, Result, Rgba, Vec2};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "wrap",
    name: "Wrap",
    workspaces: &["rig.rig"],
    surface: "Row of the menu on a mesh with a wrap mover; panel that binds it to ride another mesh's surface",
    milestone: 4,
    replaces: "Maya Wrap deformer; Houdini Point Deform",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Wrap::default())
}

/// The mover that carries a wrap.
pub const MOVER: &str = "RigExecSurfaceBindingMover";

/// What a mesh with no wrap mover is told.
const NO_MOVER: &str = "Add a Wrap from Add operator, under Bind, first";

const ROW: f32 = 22.0;
const WIDTH: f32 = 312.0;
const PAD: f32 = 6.0;
/// Where the panel sits in the pane.
const HOME: Vec2 = Vec2::new(352.0, 48.0);
/// How many meshes the list shows at once.
const LIST_ROWS: usize = 6;
/// How many prims are looked through for meshes, at most.
const LOOK: usize = 20_000;
const LAYER: u32 = layers::EDITOR;

const DIM: Rgba = Rgba::new(0.55, 0.56, 0.6, 1.0);
const HEADER: Rgba = Rgba::new(0.95, 0.62, 0.18, 1.0);
const BUTTON: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.08);
const CHOSEN: Rgba = Rgba::new(0.95, 0.62, 0.18, 0.3);
const WELL: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.35);

fn leaf(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

/// A mesh the panel can bind to.
#[derive(Clone, Debug)]
struct Candidate {
    mesh: PathId,
    name: String,
    /// How far its middle is from the wrapped mesh's.
    distance: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Header,
    Close,
    Label,
    Row(usize),
    Pieces,
    Bind,
    Hide,
}

#[derive(Clone, Debug)]
struct Item {
    rect: Rect,
    what: What,
    text: String,
    detail: String,
    on: bool,
}

#[derive(Clone, Debug, Default)]
struct Layout {
    panel: Rect,
    items: Vec<Item>,
}

/// The panel.
#[derive(Default)]
pub struct Wrap {
    /// The mesh the menu opened on, and its name.
    menu: Option<(PathId, String, String)>,
    /// The mesh the panel wraps, while it is open.
    mesh: Option<PathId>,
    mesh_name: String,
    candidates: Vec<Candidate>,
    /// The driver picked in the list.
    chosen: Option<PathId>,
    /// The mesh's surface binding mover, and the driver it follows.
    mover: Option<PathId>,
    bound: Option<PathId>,
    each_piece: bool,
    /// Whether the chosen driver is hidden.
    hidden: bool,
    top: usize,
    wheel: f32,
    /// What the last act came to.
    said: String,
    /// The scene's authored count when it was last read.
    seen: u64,
    /// A drag begun on the panel is under way.
    held: bool,
}

impl Wrap {
    fn on(session: &Session) -> bool {
        INFO.workspaces.contains(&session.workspace)
    }

    /// The mesh the selection is about: a mesh itself, or the one a
    /// selected operator moves.
    fn mesh_of(ctx: &mut ToolContext<'_>) -> Option<PathId> {
        let lead = ctx.session.selection.lead()?;
        let is_mesh = ctx
            .scene
            .prim_info(lead)
            .is_some_and(|info| info.type_name == "Mesh");
        if is_mesh {
            return Some(lead);
        }
        focus(&ctx.scene.deformers(), Some(lead))
    }

    /// The mesh's wrap mover and the driver it follows, if it has one.
    fn wrapped(scene: &mut dyn Scene, mesh: PathId) -> Option<(PathId, Option<PathId>)> {
        let mover = scene
            .deformers()
            .into_iter()
            .find(|d| d.mesh == mesh && d.type_name == MOVER)?
            .mover;
        let surface = format!("{}.rigExec:surface", scene.path_text(mover).ok()?);
        let driver = scene
            .path_id(&surface)
            .ok()
            .and_then(|rel| scene.property_links(rel).first().copied());
        Some((mover, driver))
    }

    /// Every active mesh on the stage, as the outliner would list them.
    fn meshes(scene: &mut dyn Scene) -> Vec<PathId> {
        let mut found = Vec::new();
        let mut stack: Vec<Option<PathId>> = vec![None];
        let mut looked = 0;
        while let Some(at) = stack.pop() {
            for info in scene.prim_children(at) {
                looked += 1;
                if looked > LOOK {
                    return found;
                }
                if !info.active || info.class {
                    continue;
                }
                if info.type_name == "Mesh" {
                    found.push(info.path);
                }
                if info.children > 0 {
                    stack.push(Some(info.path));
                }
            }
        }
        // A scene that lists no prims still has the meshes its movers move.
        for d in scene.deformers() {
            if !found.contains(&d.mesh) {
                found.push(d.mesh);
            }
        }
        found
    }

    fn middle(scene: &mut dyn Scene, mesh: PathId) -> Option<[f32; 3]> {
        let points = scene.mesh_points(mesh);
        if points.is_empty() {
            return None;
        }
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &points {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        Some([
            (lo[0] + hi[0]) * 0.5,
            (lo[1] + hi[1]) * 0.5,
            (lo[2] + hi[2]) * 0.5,
        ])
    }

    fn open(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId) -> Result<()> {
        let path = ctx.scene.path_text(mesh)?;
        *self = Wrap {
            menu: self.menu.take(),
            mesh: Some(mesh),
            mesh_name: leaf(&path).to_string(),
            each_piece: true,
            ..Wrap::default()
        };
        // One tool at a time has the mesh.
        ctx.session.mesh_panel = INFO.id;
        ctx.session.heat = None;
        let middle = Self::middle(ctx.scene, mesh);
        let mut candidates: Vec<Candidate> = Self::meshes(ctx.scene)
            .into_iter()
            .filter(|&m| m != mesh)
            .filter_map(|m| {
                let name = leaf(&ctx.scene.path_text(m).ok()?).to_string();
                let distance = match (middle, Self::middle(ctx.scene, m)) {
                    (Some(a), Some(b)) => {
                        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2))
                            .sqrt()
                    }
                    _ => f32::MAX,
                };
                Some(Candidate {
                    mesh: m,
                    name,
                    distance,
                })
            })
            .collect();
        candidates.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.name.cmp(&b.name)));
        self.candidates = candidates;
        self.read(ctx.scene);
        self.chosen = self.bound.or(self.candidates.first().map(|c| c.mesh));
        self.read_hidden(ctx.scene);
        self.said = match (self.bound, self.candidates.is_empty()) {
            (Some(driver), _) => format!("{} follows {}", self.mesh_name, self.name(driver)),
            (None, true) => "There is no other mesh to follow".into(),
            (None, false) => "Pick the mesh it follows, then Bind".into(),
        };
        Ok(())
    }

    /// Reads the mesh's wrap as the scene has it now.
    fn read(&mut self, scene: &mut dyn Scene) {
        self.seen = scene.authored();
        let Some(mesh) = self.mesh else {
            return;
        };
        match Self::wrapped(scene, mesh) {
            Some((mover, driver)) => {
                self.mover = Some(mover);
                self.bound = driver;
            }
            None => {
                self.mover = None;
                self.bound = None;
            }
        }
    }

    fn read_hidden(&mut self, scene: &mut dyn Scene) {
        self.hidden = self.chosen.is_some_and(|driver| {
            scene
                .properties(driver)
                .iter()
                .any(|p| p.name == "visibility" && p.value == "invisible")
        });
    }

    fn close(&mut self, ctx: &mut ToolContext<'_>) {
        if ctx.session.mesh_panel == INFO.id {
            ctx.session.mesh_panel = "";
            ctx.session.mesh_panel_rect = None;
        }
        *self = Wrap {
            menu: self.menu.take(),
            ..Wrap::default()
        };
    }

    /// Closes the panel when another tool has taken the mesh.
    fn give_way(&mut self, ctx: &mut ToolContext<'_>) {
        if self.mesh.is_some() && ctx.session.mesh_panel != INFO.id {
            self.close(ctx);
        }
    }

    fn name(&self, mesh: PathId) -> String {
        self.candidates
            .iter()
            .find(|c| c.mesh == mesh)
            .map_or_else(|| "its driver".to_string(), |c| c.name.clone())
    }

    fn bind(&mut self, ctx: &mut ToolContext<'_>) {
        let (Some(mesh), Some(driver)) = (self.mesh, self.chosen) else {
            self.said = "Pick the mesh it follows first".into();
            return;
        };
        let Some(mover) = self.mover else {
            self.said = NO_MOVER.into();
            return;
        };
        let driver_name = self.name(driver);
        let again = self.bound == Some(driver);
        ctx.session.commit(
            Transaction {
                label: format!("Wrap {} to {driver_name}", self.mesh_name),
                commands: vec![Command::Wrap {
                    mover,
                    mesh,
                    driver,
                    each_piece: self.each_piece,
                }],
            },
            false,
        );
        self.mover = Some(mover);
        self.bound = Some(driver);
        self.said = if again {
            format!("{} bound to {driver_name} again", self.mesh_name)
        } else {
            format!("{} follows {driver_name}", self.mesh_name)
        };
    }

    fn hide(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(driver) = self.chosen else {
            return;
        };
        let name = self.name(driver);
        let Ok(path) = ctx.scene.path_text(driver) else {
            return;
        };
        let Ok(attribute) = ctx.scene.path_id(&format!("{path}.visibility")) else {
            return;
        };
        let hide = !self.hidden;
        ctx.session.commit(
            Transaction {
                label: format!("{} {name}", if hide { "Hide" } else { "Show" }),
                commands: vec![Command::SetText {
                    attribute,
                    text: if hide { "invisible" } else { "inherited" }.into(),
                }],
            },
            false,
        );
        self.hidden = hide;
        self.said = format!("{name} {}", if hide { "hidden" } else { "shown" });
    }

    fn act(&mut self, ctx: &mut ToolContext<'_>, what: What) {
        match what {
            What::Close => self.close(ctx),
            What::Row(i) => {
                if let Some(c) = self.candidates.get(i) {
                    self.chosen = Some(c.mesh);
                    self.said = if self.bound == Some(c.mesh) {
                        format!("{} follows {}", self.mesh_name, c.name)
                    } else {
                        format!("Bind to make {} follow {}", self.mesh_name, c.name)
                    };
                    self.read_hidden(ctx.scene);
                }
            }
            What::Pieces => self.each_piece = !self.each_piece,
            What::Bind => self.bind(ctx),
            What::Hide => self.hide(ctx),
            What::Header | What::Label => {}
        }
    }

    fn scroll(&mut self, by: i64) {
        let most = self.candidates.len().saturating_sub(LIST_ROWS) as i64;
        self.top = (self.top as i64 + by).clamp(0, most.max(0)) as usize;
    }

    fn layout(&self, pane: Rect) -> Layout {
        if self.mesh.is_none() {
            return Layout::default();
        }
        let origin = Vec2::new(pane.min.x + HOME.x, pane.min.y + HOME.y);
        let mut items: Vec<Item> = Vec::new();
        let mut y = origin.y + PAD;
        let mut line = |cells: Vec<(What, String, String, bool)>, y: &mut f32| {
            let width = (WIDTH - PAD * 2.0) / cells.len().max(1) as f32;
            for (i, (what, text, detail, on)) in cells.into_iter().enumerate() {
                items.push(Item {
                    rect: Rect::from_xywh(
                        origin.x + PAD + width * i as f32 + 1.0,
                        *y + 1.0,
                        width - 2.0,
                        ROW - 2.0,
                    ),
                    what,
                    text,
                    detail,
                    on,
                });
            }
            *y += ROW;
        };
        let cell = |what: What, text: &str, on: bool| (what, text.to_string(), String::new(), on);
        line(
            vec![cell(
                What::Header,
                &format!("Wrap: {}", self.mesh_name),
                false,
            )],
            &mut y,
        );
        line(vec![cell(What::Label, "Follows", false)], &mut y);
        if self.candidates.is_empty() {
            line(vec![cell(What::Label, "No other mesh", false)], &mut y);
        }
        for (i, c) in self
            .candidates
            .iter()
            .enumerate()
            .skip(self.top)
            .take(LIST_ROWS)
        {
            let detail = if self.bound == Some(c.mesh) {
                "bound".to_string()
            } else if i == 0 {
                "nearest".to_string()
            } else {
                String::new()
            };
            line(
                vec![(
                    What::Row(i),
                    c.name.clone(),
                    detail,
                    self.chosen == Some(c.mesh),
                )],
                &mut y,
            );
        }
        line(
            vec![cell(
                What::Pieces,
                "Each piece follows its nearest piece",
                self.each_piece,
            )],
            &mut y,
        );
        let chosen = self.chosen.map(|c| self.name(c)).unwrap_or_default();
        let bind = if self.chosen.is_some() && self.bound == self.chosen {
            "Bind again"
        } else {
            "Bind"
        };
        let hide = if self.hidden {
            format!("Show {chosen}")
        } else {
            format!("Hide {chosen}")
        };
        line(
            vec![
                cell(What::Bind, bind, false),
                cell(What::Hide, &hide, self.hidden),
            ],
            &mut y,
        );
        line(vec![cell(What::Label, &self.said, false)], &mut y);
        let panel = Rect::from_xywh(origin.x, origin.y, WIDTH, y - origin.y + PAD);
        if let Some(header) = items.first() {
            let close = Rect::from_xywh(header.rect.max.x - ROW, header.rect.min.y, ROW, ROW - 2.0);
            items.push(Item {
                rect: close,
                what: What::Close,
                text: "x".into(),
                detail: String::new(),
                on: false,
            });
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
                self.candidates.get(*i).map_or("", |c| c.name.as_str())
            ),
            What::Pieces => "pieces".into(),
            What::Bind => "bind".into(),
            What::Hide => "eye:driver".into(),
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
                    let room = r.width() - 24.0 - font::width(&item.detail, 12.0);
                    let text = font::fit(&item.text, room, 13.0);
                    list.text(text_at, 13.0, theme::TEXT, &text, LAYER + 2);
                    let detail = Vec2::new(
                        r.max.x - 8.0 - font::width(&item.detail, 12.0),
                        r.min.y + 4.0,
                    );
                    list.text(detail, 12.0, DIM, &item.detail, LAYER + 2);
                }
                What::Pieces => {
                    let tick = Rect::from_xywh(r.min.x + 6.0, r.min.y + 4.0, 12.0, 12.0);
                    let fill = if item.on { HEADER } else { WELL };
                    list.rect(tick, 3.0, fill, theme::LINE, LAYER + 2);
                    let left = tick.max.x + 8.0;
                    let text = font::fit(&item.text, r.max.x - left - 6.0, 12.0);
                    list.text(
                        Vec2::new(left, r.min.y + 4.0),
                        12.0,
                        theme::TEXT,
                        &text,
                        LAYER + 2,
                    );
                }
                What::Bind | What::Hide => {
                    let fill = if item.on { CHOSEN } else { BUTTON };
                    list.rect(r, 4.0, fill, theme::NONE, LAYER + 1);
                    let mut left = r.min.x + 8.0;
                    if item.what == What::Hide {
                        let colour = if item.on { WELL } else { theme::TEXT };
                        let centre = Vec2::new(r.min.x + 14.0, (r.min.y + r.max.y) * 0.5);
                        Icon::Eye.draw(list, centre, 14.0, colour, LAYER + 3);
                        left += 16.0;
                    }
                    let text = font::fit(&item.text, r.max.x - left - 6.0, 12.0);
                    list.text(
                        Vec2::new(left, r.min.y + 4.0),
                        12.0,
                        theme::TEXT,
                        &text,
                        LAYER + 2,
                    );
                }
            }
        }
    }
}

impl Tool for Wrap {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn front(&self) -> bool {
        self.mesh.is_some()
    }

    fn menu_opening(&mut self, ctx: &mut ToolContext<'_>) {
        // Only a mesh that has a wrap mover has a Wrap row.
        self.menu = Self::mesh_of(ctx).and_then(|mesh| {
            let name = leaf(&ctx.scene.path_text(mesh).ok()?).to_string();
            let detail = match Self::wrapped(ctx.scene, mesh)? {
                (_, Some(driver)) => format!("on {}", leaf(&ctx.scene.path_text(driver).ok()?)),
                (_, None) => "unbound".to_string(),
            };
            Some((mesh, name, detail))
        });
    }

    fn menu_rows(&self, session: &Session) -> Vec<MenuRow> {
        let Some((_, _, detail)) = self.menu.as_ref().filter(|_| Self::on(session)) else {
            return Vec::new();
        };
        vec![MenuRow::new("wrap.open", "Wrap").detail(detail)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        match command {
            "wrap.open" => {
                if !Self::on(ctx.session) {
                    return Ok(false);
                }
                let mesh = Self::mesh_of(ctx).or(self.menu.as_ref().map(|m| m.0));
                match mesh {
                    Some(mesh) if Self::wrapped(ctx.scene, mesh).is_some() => {
                        self.open(ctx, mesh)?;
                    }
                    Some(_) => ctx.session.said = Some(NO_MOVER.into()),
                    None => {}
                }
                Ok(true)
            }
            "wrap.close" => {
                self.close(ctx);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        self.give_way(ctx);
        if self.mesh.is_none() || !Self::on(ctx.session) {
            return Ok(false);
        }
        let layout = self.layout(ctx.view.rect);
        match gesture {
            Gesture::Tap { position, .. } => {
                if !layout.panel.contains(*position) {
                    return Ok(false);
                }
                let hit = layout
                    .items
                    .iter()
                    .rev()
                    .find(|item| item.rect.contains(*position))
                    .map(|item| item.what.clone());
                if let Some(what) = hit {
                    self.act(ctx, what);
                }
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
        let Some(_) = self.mesh else {
            return Some("open=none".into());
        };
        let word = |text: &str| {
            if text.is_empty() {
                "none".to_string()
            } else {
                text.replace(' ', "_")
            }
        };
        let name = |mesh: Option<PathId>| mesh.map_or_else(|| "none".to_string(), |m| self.name(m));
        Some(
            [
                format!("open={}", self.mesh_name),
                format!("driver={}", name(self.chosen)),
                format!("bound={}", name(self.bound)),
                format!(
                    "mover={}",
                    if self.mover.is_some() { "yes" } else { "none" }
                ),
                format!("pieces={}", if self.each_piece { "on" } else { "off" }),
                format!("hidden={}", if self.hidden { "on" } else { "off" }),
                format!("meshes={}", self.candidates.len()),
                format!("said={}", word(&self.said)),
            ]
            .join(" "),
        )
    }

    fn target(&mut self, pane: Rect, what: &str) -> Option<Vec2> {
        // A mesh out of the list's sight is brought into it.
        if let Some(name) = what.strip_prefix("row:") {
            if let Some(at) = self.candidates.iter().position(|c| c.name == name) {
                if at < self.top || at >= self.top + LIST_ROWS {
                    self.top = at.min(self.candidates.len().saturating_sub(LIST_ROWS));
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
        if self.mesh.is_none() {
            // A Wrap just added from the wheel hands its mesh to the panel.
            if ctx.session.mesh_panel != INFO.id {
                return Ok(());
            }
            match Self::mesh_of(ctx).filter(|&m| Self::wrapped(ctx.scene, m).is_some()) {
                Some(mesh) if Self::on(ctx.session) => self.open(ctx, mesh)?,
                _ => {
                    ctx.session.mesh_panel = "";
                    return Ok(());
                }
            }
        }
        if ctx.scene.authored() != self.seen {
            // An undo, or an edit made elsewhere, shows here.
            self.read(ctx.scene);
            self.read_hidden(ctx.scene);
            // No wrap mover, no panel.
            if self.mover.is_none() {
                self.close(ctx);
                return Ok(());
            }
        }
        let layout = self.layout(viewport.rect);
        let mut list = std::mem::take(&mut viewport.editor_overlay);
        self.draw_panel(&mut list, &layout);
        viewport.editor_overlay = list;
        viewport.claims.push(layout.panel);
        ctx.session.mesh_panel_rect = Some(layout.panel);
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
        tool: Wrap,
        view: ViewState,
    }

    const PANE: Rect = Rect {
        min: Vec2::new(0.0, 0.0),
        max: Vec2::new(1280.0, 800.0),
    };
    const BODY: &str = "/Model/Body";
    const STRIPS: &str = "/Model/Strips";
    const WRAP: &str = "/Rig/Deform/Body_wrap";

    impl Rig {
        /// The body selected in Rig: Rig, with a second mesh beside it.
        fn new() -> Rig {
            let mut scene = NullScene::new();
            let mut session = Session::new(scene.time_range());
            session.workspace = "rig.rig";
            scene
                .apply(&Transaction {
                    label: "Strips".into(),
                    commands: vec![Command::DefinePrim {
                        path: STRIPS.into(),
                        type_name: "Mesh".into(),
                    }],
                })
                .unwrap();
            let body = scene.path_id(BODY).unwrap();
            session.selection.apply(SelectMode::Replace, &[body]);
            let view = ViewState {
                rect: PANE,
                ..Default::default()
            };
            Rig {
                scene,
                session,
                tool: Wrap::default(),
                view,
            }
        }

        fn ctx(&mut self) -> (ToolContext<'_>, &mut Wrap) {
            (
                ToolContext {
                    session: &mut self.session,
                    scene: &mut self.scene,
                    view: &self.view,
                },
                &mut self.tool,
            )
        }

        fn command(&mut self, id: &str) -> bool {
            let (mut ctx, tool) = self.ctx();
            tool.on_command(&mut ctx, id).unwrap()
        }

        fn frame(&mut self) {
            land_here(&mut self.scene, &mut self.session).unwrap();
            let mut viewport = Viewport::new(Box::new(NullRenderer::new(1280, 800)), 1280, 800);
            let (mut ctx, tool) = self.ctx();
            tool.draw(&mut ctx, &mut viewport).unwrap();
        }

        fn tap(&mut self, what: &str) {
            let position = self
                .tool
                .target(PANE, what)
                .unwrap_or_else(|| panic!("the panel has no {what}: {}", self.said()));
            let (mut ctx, tool) = self.ctx();
            assert!(tool
                .on_gesture(
                    &mut ctx,
                    &Gesture::Tap {
                        device: PointerDevice::Mouse,
                        position,
                        modifiers: Modifiers::default(),
                    }
                )
                .unwrap());
            self.frame();
        }

        fn said(&self) -> String {
            self.tool.describe().unwrap()
        }

        fn menu_opening(&mut self) {
            let (mut ctx, tool) = self.ctx();
            tool.menu_opening(&mut ctx);
        }

        /// Gives the body a wrap mover, as the wheel's Add operator does.
        fn add_wrap(&mut self) -> PathId {
            let body = self.scene.path_id(BODY).unwrap();
            self.session.commit(
                Transaction {
                    label: "Add Wrap to Body".into(),
                    commands: vec![Command::AddOperator {
                        path: WRAP.into(),
                        type_name: MOVER.into(),
                        mesh: body,
                        after: None,
                    }],
                },
                false,
            );
            land_here(&mut self.scene, &mut self.session).unwrap();
            self.scene.path_id(WRAP).unwrap()
        }

        fn says(&self, word: &str) -> bool {
            self.said().split(' ').any(|w| w == word)
        }
    }

    #[test]
    fn the_menu_has_a_wrap_row_only_once_the_mesh_has_a_wrap_mover() {
        let mut r = Rig::new();
        r.menu_opening();
        assert!(r.tool.menu_rows(&r.session).is_empty());
        // Nor does the panel open without one: it says how to get one.
        assert!(r.command("wrap.open"));
        r.frame();
        assert!(r.says("open=none"), "{}", r.said());
        assert_eq!(r.session.said.as_deref(), Some(NO_MOVER));
        r.add_wrap();
        r.menu_opening();
        let rows = r.tool.menu_rows(&r.session);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "wrap.open");
        assert_eq!(rows[0].detail, "unbound");
    }

    #[test]
    fn a_wrap_added_from_the_wheel_opens_its_panel_and_undo_closes_it() {
        let mut r = Rig::new();
        let mover = r.add_wrap();
        // The wheel's add selects the new mover and hands the panel its
        // mesh.
        r.session.selection.apply(SelectMode::Replace, &[mover]);
        r.session.mesh_panel = INFO.id;
        r.frame();
        assert!(
            r.says("open=Body") && r.says("mover=yes") && r.says("bound=none"),
            "{}",
            r.said()
        );
        // No mover, no panel.
        r.scene.undo().unwrap();
        r.frame();
        assert!(r.says("open=none"), "{}", r.said());
        assert_eq!(r.session.mesh_panel, "");
    }

    #[test]
    fn a_hand_off_with_no_wrap_mover_opens_nothing() {
        let mut r = Rig::new();
        r.session.mesh_panel = INFO.id;
        r.frame();
        assert!(r.says("open=none"), "{}", r.said());
        assert_eq!(r.session.mesh_panel, "");
    }

    #[test]
    fn bind_ties_the_wrap_mover_to_the_driver() {
        let mut r = Rig::new();
        let mover = r.add_wrap();
        assert!(r.command("wrap.open"));
        r.frame();
        assert!(r.says("open=Body"), "{}", r.said());
        assert!(r.says("mover=yes") && r.says("pieces=on"), "{}", r.said());
        r.tap("row:Strips");
        assert!(r.says("driver=Strips"), "{}", r.said());
        r.tap("bind");
        assert!(
            r.says("bound=Strips") && r.says("mover=yes"),
            "{}",
            r.said()
        );
        let surface = format!("{}.rigExec:surface", r.scene.path_text(mover).unwrap());
        let surface = r.scene.path_id(&surface).unwrap();
        let strips = r.scene.path_id(STRIPS).unwrap();
        assert_eq!(r.scene.property_links(surface), vec![strips]);
        // A second bind rebinds the same mover.
        r.tap("bind");
        let body = r.scene.path_id(BODY).unwrap();
        let wraps = r
            .scene
            .deformers()
            .into_iter()
            .filter(|d| d.mesh == body && d.type_name == MOVER)
            .count();
        assert_eq!(wraps, 1);
        // Undo takes the binds away and keeps the mover, and the panel
        // sees it; one more takes the mover, and the panel goes with it.
        r.scene.undo().unwrap();
        r.scene.undo().unwrap();
        r.frame();
        assert!(r.says("bound=none") && r.says("mover=yes"), "{}", r.said());
        r.scene.undo().unwrap();
        r.frame();
        assert!(r.says("open=none"), "{}", r.said());
    }

    #[test]
    fn the_eye_hides_and_shows_the_driver() {
        let mut r = Rig::new();
        r.add_wrap();
        assert!(r.command("wrap.open"));
        r.frame();
        r.tap("row:Strips");
        r.tap("eye:driver");
        assert!(r.says("hidden=on"), "{}", r.said());
        let strips = r.scene.path_id(STRIPS).unwrap();
        let hidden = r
            .scene
            .properties(strips)
            .iter()
            .any(|p| p.name == "visibility" && p.value == "invisible");
        assert!(hidden);
        r.tap("eye:driver");
        assert!(r.says("hidden=off"), "{}", r.said());
    }

    #[test]
    fn pieces_toggle_and_close() {
        let mut r = Rig::new();
        r.add_wrap();
        assert!(r.command("wrap.open"));
        r.frame();
        r.tap("pieces");
        assert!(r.says("pieces=off"), "{}", r.said());
        r.tap("close");
        assert!(r.says("open=none"), "{}", r.said());
    }
}
