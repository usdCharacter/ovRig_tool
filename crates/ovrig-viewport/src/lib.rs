//! The viewport, ovRig's main pane.
//!
//! The viewport owns the camera, the open marking menu, the HUDs and the
//! renderer. Each frame it takes the scene's newest pose, binds any new path
//! ids, publishes the pose, hands the overlay to the renderer and resolves
//! picks from the frame before. Gestures it does not consume (strokes on a
//! tool, menu choices, picks) come back as [`ViewportEvent`]s for the
//! workspace to route to its tools.

mod ghosts;
mod heat;
mod live;
mod pictures;
pub use live::draws;
pub mod view_cube;

use ovrig_core::touch::Setting;
use ovrig_core::{SelectMode, Session};
use ovrig_input::Gesture;
use ovrig_overlay::{layers, theme, Closer, DrawList, Hud, MarkingMenu, MenuContent, MenuOutcome};
use ovrig_render::raster::Projector;
use ovrig_render::{PickTicket, Renderer};
use ovrig_scene::Scene;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Buttons, Camera, Matrix4, Modifiers, PathId, PointerDevice, PosePacket, Rect, Result, Rgba,
    Status, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use view_cube::ViewCube;

/// An orbit camera around a target point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    /// The point orbited.
    pub target: [f64; 3],
    /// Degrees around +y.
    pub yaw: f64,
    /// Degrees above the horizon.
    pub pitch: f64,
    /// Distance from the target.
    pub distance: f64,
    /// Vertical field of view.
    pub fov: f64,
}

impl Default for OrbitCamera {
    fn default() -> OrbitCamera {
        OrbitCamera {
            target: [0.0, 1.0, 0.0],
            yaw: 30.0,
            pitch: 15.0,
            distance: 8.0,
            fov: 35.0,
        }
    }
}

impl OrbitCamera {
    /// Orbits by pixel motion.
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw -= delta.x as f64 * 0.3;
        self.pitch = (self.pitch + delta.y as f64 * 0.3).clamp(-89.0, 89.0);
    }

    /// Dollies by a scale factor (pinch out zooms in).
    pub fn dolly(&mut self, scale: f32) {
        if scale > 0.0 {
            self.distance = (self.distance / scale as f64).clamp(0.05, 1.0e5);
        }
    }

    /// Pans the target by pixel motion in a viewport of the given height.
    pub fn pan(&mut self, delta: Vec2, viewport_height: f32) {
        let units_per_pixel = 2.0 * self.distance * (self.fov.to_radians() * 0.5).tan()
            / viewport_height.max(1.0) as f64;
        let (right, up, _) = self.basis();
        for i in 0..3 {
            self.target[i] +=
                (-right[i] * delta.x as f64 + up[i] * delta.y as f64) * units_per_pixel;
        }
    }

    fn basis(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        // Backward axis: from target toward the eye.
        let back = [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
        ];
        let right = [yaw.cos(), 0.0, -yaw.sin()];
        let up = [
            back[1] * right[2] - back[2] * right[1],
            back[2] * right[0] - back[0] * right[2],
            back[0] * right[1] - back[1] * right[0],
        ];
        (right, up, back)
    }

    /// Camera-to-world, row-vector.
    pub fn world_from_camera(&self) -> Matrix4 {
        let (r, u, b) = self.basis();
        let eye = [
            self.target[0] + b[0] * self.distance,
            self.target[1] + b[1] * self.distance,
            self.target[2] + b[2] * self.distance,
        ];
        [
            r[0], r[1], r[2], 0.0, //
            u[0], u[1], u[2], 0.0, //
            b[0], b[1], b[2], 0.0, //
            eye[0], eye[1], eye[2], 1.0,
        ]
    }

    /// Aims at the centre of `points` from far enough to see them all.
    pub fn frame_points(&mut self, points: &[Vec3]) {
        self.frame_points_within(points, 0.5);
    }

    /// Frames `points`, treating them as at least `least` across from their
    /// centre, so one point is framed with its surroundings.
    pub fn frame_points_within(&mut self, points: &[Vec3], least: f64) {
        self.frame_points_close(points, least.max(0.5));
    }

    /// Frames `points` as closely as `least` allows, however small they
    /// are together: part of a mesh, which half a unit could be all of.
    pub fn frame_points_close(&mut self, points: &[Vec3], least: f64) {
        if points.is_empty() {
            return;
        }
        let n = points.len() as f64;
        let mut centre = [0.0; 3];
        for p in points {
            centre = math::add(centre, *p);
        }
        centre = math::scaled(centre, 1.0 / n);
        let radius = points
            .iter()
            .map(|p| math::length(math::sub(*p, centre)))
            .fold(least.max(1e-6), f64::max);
        self.target = centre;
        // Never so near that the camera's near plane cuts into them.
        self.distance = (radius * 1.25 / (self.fov.to_radians() * 0.5).sin()).clamp(0.25, 1.0e5);
    }

    /// The renderer's camera.
    pub fn camera(&self) -> Camera {
        Camera {
            world_from_camera: self.world_from_camera(),
            vertical_fov_degrees: self.fov,
            ..Camera::default()
        }
    }
}

/// The corners of a box.
fn corners((lo, hi): (Vec3, Vec3)) -> Vec<Vec3> {
    (0..8)
        .map(|corner| {
            let pick = |k: usize| if corner >> k & 1 == 0 { lo[k] } else { hi[k] };
            [pick(0), pick(1), pick(2)]
        })
        .collect()
}

/// What the viewport hands back to the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewportEvent {
    /// A pick resolved; the selection was updated with `mode`.
    Picked {
        /// The prims hit, topmost first.
        prims: Vec<PathId>,
        /// How the selection changed.
        mode: SelectMode,
    },
    /// A marking-menu item was chosen.
    MenuChosen(String),
    /// A gesture the viewport did not consume, for the active tool.
    Gesture(Gesture),
}

/// How a drag moves the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavMode {
    /// Turn about the target.
    Orbit,
    /// Slide the target across the view.
    Pan,
    /// Move toward or away from the target.
    Dolly,
}

/// The navigation a drag starts, if any: Maya's Alt combinations on the
/// mouse (left orbits, middle pans, right dollies) and the middle button
/// alone for pan.
pub fn mouse_navigation(
    device: PointerDevice,
    modifiers: Modifiers,
    buttons: Buttons,
) -> Option<NavMode> {
    if device != PointerDevice::Mouse {
        return None;
    }
    if modifiers.alt {
        if buttons.tertiary {
            Some(NavMode::Pan)
        } else if buttons.secondary {
            Some(NavMode::Dolly)
        } else {
            Some(NavMode::Orbit)
        }
    } else if buttons.tertiary {
        Some(NavMode::Pan)
    } else {
        None
    }
}

/// Radius of a navigation puck in pixels.
pub const PUCK_RADIUS: f32 = 18.0;

/// The command a tap on the undo puck sends as a [`ViewportEvent::MenuChosen`].
pub const UNDO: &str = "edit.undo";
/// The command a tap on the redo puck sends.
pub const REDO: &str = "edit.redo";

/// Meshes and their points as a pose has them.
pub type Posed = HashMap<PathId, Arc<Vec<f32>>>;

/// What tools see of the view: the camera, the pane and the newest pose,
/// as of the last frame drawn (what is on screen).
#[derive(Clone, Debug, Default)]
pub struct ViewState {
    /// The camera.
    pub camera: Camera,
    /// The pane in window pixels.
    pub rect: Rect,
    /// World matrices from the newest published pose.
    pub world: HashMap<PathId, Matrix4>,
    /// Each posed mesh's points in that pose, xyz triples in its own space.
    pub points: Posed,
    /// Another once the scene is back from being away while the camera
    /// moved: what was asked of it about this view meanwhile, what a mesh
    /// hides from the eye say, it answered for the view before.
    pub looks: u64,
    /// Which of a drag's values the pose in `world` is of: the session's
    /// count of them (`Session::previews`) when the scene made it.
    pub pose_of: u64,
}

impl ViewState {
    /// A projector for the pane.
    pub fn projector(&self) -> Projector {
        Projector::new(
            &self.camera,
            self.rect.width().max(1.0) as u32,
            self.rect.height().max(1.0) as u32,
        )
    }

    /// Pane pixel of a world point, if in front of the camera.
    pub fn project(&self, p: Vec3) -> Option<Vec2> {
        self.projector()
            .project(p)
            .map(|q| Vec2::new(q[0] as f32 + self.rect.min.x, q[1] as f32 + self.rect.min.y))
    }

    /// The world ray under a window pixel.
    pub fn ray(&self, pixel: Vec2) -> (Vec3, Vec3) {
        self.projector().ray(
            (pixel.x - self.rect.min.x) as f64,
            (pixel.y - self.rect.min.y) as f64,
        )
    }

    /// World units per pixel at a point's depth, for sizing handles.
    pub fn units_per_pixel(&self, p: Vec3) -> f64 {
        let to_eye = math::sub(p, math::translation(&self.camera.world_from_camera));
        let depth = math::length(to_eye).max(1e-6);
        2.0 * depth * (self.camera.vertical_fov_degrees.to_radians() * 0.5).tan()
            / self.rect.height().max(1.0) as f64
    }

    /// The camera's eye.
    pub fn eye(&self) -> Vec3 {
        math::translation(&self.camera.world_from_camera)
    }
}

/// Supplies the marking menu's wheel and list when one opens: the
/// workspace's tools and the selection decide what is on them.
pub type MenuSource<'a> = &'a dyn Fn(&Session) -> MenuContent;

/// The viewport pane.
pub struct Viewport {
    renderer: Box<dyn Renderer>,
    /// The camera.
    pub camera: OrbitCamera,
    /// Pane rectangle in window pixels.
    pub rect: Rect,
    menu: Option<MarkingMenu>,
    /// The open menu is a tool's own.
    menu_of_tool: bool,
    /// A setting was chosen from the open menu: its labels are out of date.
    menu_stale: bool,
    /// HUDs drawn this frame; tools and workspaces push them.
    pub huds: Vec<Hud>,
    /// Dims the scene under a full-viewport editor, 0..1.
    pub dim_scene: f32,
    /// Extra overlay a full-viewport editor drew this frame.
    pub editor_overlay: DrawList,
    /// Screen areas a tool drew controls in this frame (a picker panel). A
    /// tap or drag that starts inside one goes to the tools instead of
    /// picking or navigating. The host clears them before tools draw.
    pub claims: Vec<Rect>,
    /// The X of each panel a tool drew this frame. The host clears them
    /// with `claims`, draws them and takes the presses on them.
    pub closers: Vec<Closer>,
    /// Screen areas a tool offers to read taps in this frame (a touch
    /// mesh's bounds). A tap inside one goes to the tools first, and picks
    /// as usual when none takes it (see [`Viewport::decline`]); drags and
    /// navigation are not affected. The host clears them with `claims`.
    pub tap_claims: Vec<Rect>,
    /// A tool takes a drag of the middle button with no Alt this frame (a
    /// weight nudge): it goes to the tools and does not pan. With Alt the
    /// middle button pans as ever. The host clears it with `claims`.
    pub middle_claim: bool,
    bound: HashSet<PathId>,
    ghosts: ghosts::Ghosts,
    heat: heat::HeatMesh,
    live: live::LiveScene,
    /// Changes polled away from here, for the next frame.
    arrived: Vec<ovrig_types::Change>,
    /// The stage flattened, for the next frame to hand the renderer.
    restaged: Option<Result<String>>,
    wants_stage: bool,
    /// The camera moved while the scene was away.
    looked_away: bool,
    /// The pose the scene made while it was away, for what else follows it,
    /// and whether the renderer has it.
    early: Option<(PosePacket, bool)>,
    /// Whether a pose came since the last frame, and the ghosts with it.
    fresh: bool,
    /// Whether the app flattens the stage when asked
    /// ([`Viewport::wants_stage`]) and this thread never does.
    pub stage_comes: bool,
    /// Picks on their way, and whether each came through a handle.
    picks: Vec<(PickTicket, SelectMode, bool)>,
    navigating: Option<(NavMode, Vec2)>,
    view: ViewState,
    /// Shows the navigation pucks for pen and touch.
    pub show_pucks: bool,
    /// Frame every posed transform once the first pose is in, before that
    /// frame renders; cleared once done.
    pub frame_first_pose: bool,
    /// The camera [`Viewport::frame_ahead`] set.
    framed_ahead: Option<OrbitCamera>,
    /// The view cube in the pane's top right corner.
    pub cube: ViewCube,
    /// The host's clock in seconds, which times the cube's orbits.
    pub clock: f64,
}

fn select_mode(device: PointerDevice, modifiers: Modifiers) -> SelectMode {
    if device == PointerDevice::Eraser || modifiers.ctrl {
        SelectMode::Remove
    } else if modifiers.shift {
        SelectMode::Add
    } else {
        SelectMode::Replace
    }
}

impl Viewport {
    /// A viewport drawing through `renderer`.
    pub fn new(renderer: Box<dyn Renderer>, width: u32, height: u32) -> Viewport {
        Viewport {
            renderer,
            camera: OrbitCamera::default(),
            rect: Rect::from_xywh(0.0, 0.0, width as f32, height as f32),
            menu: None,
            menu_of_tool: false,
            menu_stale: false,
            huds: Vec::new(),
            dim_scene: 0.0,
            editor_overlay: DrawList::default(),
            claims: Vec::new(),
            closers: Vec::new(),
            tap_claims: Vec::new(),
            middle_claim: false,
            bound: HashSet::new(),
            ghosts: ghosts::Ghosts::default(),
            heat: heat::HeatMesh::default(),
            live: live::LiveScene::default(),
            arrived: Vec::new(),
            restaged: None,
            wants_stage: false,
            looked_away: false,
            early: None,
            fresh: false,
            stage_comes: false,
            picks: Vec::new(),
            navigating: None,
            view: ViewState {
                rect: Rect::from_xywh(0.0, 0.0, width as f32, height as f32),
                ..ViewState::default()
            },
            show_pucks: true,
            frame_first_pose: false,
            framed_ahead: None,
            cube: ViewCube::default(),
            clock: 0.0,
        }
    }

    /// The view as of the last frame.
    pub fn view(&self) -> &ViewState {
        &self.view
    }

    /// The navigation pucks, right to left in the pane's bottom-right
    /// corner: orbit, pan, dolly. Dragging from one navigates with any
    /// device, which is how a pen alone reaches all three.
    pub fn pucks(&self) -> [(NavMode, Vec2); 3] {
        let y = self.rect.max.y - PUCK_RADIUS - 12.0;
        let x = |i: f32| self.rect.max.x - PUCK_RADIUS - 12.0 - i * (PUCK_RADIUS * 2.0 + 8.0);
        [
            (NavMode::Orbit, Vec2::new(x(2.0), y)),
            (NavMode::Pan, Vec2::new(x(1.0), y)),
            (NavMode::Dolly, Vec2::new(x(0.0), y)),
        ]
    }

    /// The history pucks, left of the navigation ones with a gap between:
    /// undo, then redo. A tap on one is that command, so a hand that is
    /// painting takes a stroke back without leaving the mesh for a menu.
    pub fn history_pucks(&self) -> [(&'static str, Vec2); 2] {
        let y = self.rect.max.y - PUCK_RADIUS - 12.0;
        let x = |i: f32| self.rect.max.x - PUCK_RADIUS - 12.0 - i * (PUCK_RADIUS * 2.0 + 8.0);
        [(UNDO, Vec2::new(x(4.5), y)), (REDO, Vec2::new(x(3.5), y))]
    }

    /// Where a hand would tap for something the viewport itself shows, for
    /// a script: `undo` and `redo`, the history pucks.
    pub fn target(&self, what: &str) -> Option<Vec2> {
        if !self.show_pucks {
            return None;
        }
        let id = match what {
            "undo" => UNDO,
            "redo" => REDO,
            _ => return None,
        };
        self.history_pucks()
            .into_iter()
            .find(|(puck, _)| *puck == id)
            .map(|(_, centre)| centre)
    }

    /// Which of the corner's Undo and Redo a tap is on.
    pub fn history_puck(&self, gesture: &Gesture) -> Option<&'static str> {
        match gesture {
            Gesture::Tap { position, .. } if self.menu.is_none() && !self.claimed(gesture) => {
                self.history_puck_at(*position)
            }
            _ => None,
        }
    }

    fn history_puck_at(&self, p: Vec2) -> Option<&'static str> {
        if !self.show_pucks {
            return None;
        }
        self.history_pucks()
            .into_iter()
            .find(|(_, c)| c.distance(p) <= PUCK_RADIUS)
            .map(|(id, _)| id)
    }

    fn puck_at(&self, p: Vec2) -> Option<NavMode> {
        if !self.show_pucks {
            return None;
        }
        self.pucks()
            .into_iter()
            .find(|(_, c)| c.distance(p) <= PUCK_RADIUS)
            .map(|(mode, _)| mode)
    }

    fn navigate(&mut self, mode: NavMode, delta: Vec2) {
        match mode {
            NavMode::Orbit => self.camera.orbit(delta),
            NavMode::Pan => self.camera.pan(delta, self.rect.height()),
            NavMode::Dolly => self.camera.dolly(((delta.x - delta.y) * 0.01).exp()),
        }
    }

    /// Tells the renderer the stage changed: the poses it is sent every
    /// frame carry points and transforms, not a prim deleted in the text
    /// editor. A failure is said and not raised: the stage is right, only
    /// the picture is stale.
    ///
    /// A renderer with a USD of its own (ovrtx's ovstage) reads the stage's
    /// files from disk and so never sees an edit held here. An edit of a
    /// property goes to it as a value; when prims come or go or the layers
    /// change, or it cannot take a value that way, it is handed the whole
    /// stage flattened, and then the pose shown so far, which the reload put
    /// back to rest.
    fn notify_renderer(&mut self, scene: &mut dyn Scene, changes: &[ovrig_types::Change]) {
        if self.renderer.takes_solids() {
            self.live.rebind(scene, changes);
            return;
        }
        // A property's first opinion in a layer makes no prim.
        let structural = changes.iter().any(|change| {
            change.kind == ovrig_types::ChangeKind::Rig || live::reshapes(scene, change)
        });
        if !self.renderer.reads_own_stage() {
            let mut paths: Vec<String> = changes
                .iter()
                .filter(|change| change.prim.is_valid())
                .filter_map(|change| scene.path_text(change.prim).ok())
                .collect();
            paths.sort();
            paths.dedup();
            if let Err(error) = self.renderer.notify_edits(&paths, structural) {
                eprintln!("ovrig: the renderer did not take the stage's edits: {error}");
            }
        } else if changes.iter().any(|change| live::reshapes(scene, change)) {
            self.ask_for_stage(scene);
            return;
        }
        let left = self.live.follow(
            scene,
            self.renderer.as_mut(),
            &mut self.bound,
            changes,
            &self.view.points,
        );
        if left {
            self.ask_for_stage(scene);
        }
    }

    /// Has the renderer handed the stage as it is now: when the app next
    /// has it flattened ([`Viewport::wants_stage`]), or here and now for
    /// whoever draws without one.
    fn ask_for_stage(&mut self, scene: &mut dyn Scene) {
        if self.stage_comes {
            self.wants_stage = self.restaged.is_none();
            return;
        }
        let flattened = scene.flattened_text();
        self.reload_renderer_stage(scene, flattened);
    }

    /// Whether the renderer waits for the stage flattened
    /// ([`Viewport::restage`]), which takes a while and is for the app to do
    /// away from the thread that draws.
    pub fn wants_stage(&self) -> bool {
        self.wants_stage
    }

    /// Whether the renderer is to be handed the stage for changes like
    /// these: what the thread a commit lands on flattens it by.
    pub fn restages(&self) -> Option<fn(&dyn Scene, &ovrig_types::Change) -> bool> {
        self.renderer
            .reads_own_stage()
            .then_some(live::reshapes as fn(&dyn Scene, &ovrig_types::Change) -> bool)
    }

    /// Takes the stage as it now is, flattened, for the renderer. It is
    /// handed over by the next frame.
    pub fn restage(&mut self, usda: Result<String>) {
        self.wants_stage = false;
        self.restaged = Some(usda);
    }

    /// Takes changes polled where a commit landed; the next frame passes
    /// them on with its own.
    pub fn arrived(&mut self, changes: Vec<ovrig_types::Change>) {
        self.arrived.extend(changes);
    }

    /// Hands a renderer with a USD of its own the stage as it is now, and
    /// writes the shown pose back over it.
    fn reload_renderer_stage(&mut self, scene: &mut dyn Scene, usda: Result<String>) {
        let reloaded = usda.and_then(|usda| self.renderer.reload_stage(&usda));
        if let Err(error) = reloaded {
            eprintln!("ovrig: the renderer did not take the stage's edits: {error}");
            return;
        }
        // The prims an edit took away stay out of what is shown.
        self.view
            .world
            .retain(|id, _| scene.prim_info(*id).is_some());
        self.view
            .points
            .retain(|id, _| scene.prim_info(*id).is_some());
        let xforms: Vec<(PathId, Matrix4)> =
            self.view.world.iter().map(|(id, m)| (*id, *m)).collect();
        let points: Vec<(PathId, &[f32])> = self
            .view
            .points
            .iter()
            .map(|(id, p)| (*id, p.as_slice()))
            .collect();
        let restored = self
            .renderer
            .write_xforms(&xforms)
            .and_then(|()| self.renderer.write_points(&points));
        if let Err(error) = restored {
            eprintln!("ovrig: the reloaded stage did not take the shown pose: {error}");
        }
    }

    /// The points that stand for the selection: a control's or a joint's
    /// origin, the box around a drawn mesh's posed points, and for any
    /// other prim (a group, a rig) the origins of the controls and joints
    /// under it.
    fn selection_points(&self, scene: &mut dyn Scene, session: &Session) -> Vec<Vec3> {
        let mut points = Vec::new();
        let mut groups: Vec<String> = Vec::new();
        for id in session.selection.items() {
            if let Some(world) = self.view.world.get(id) {
                points.push(math::translation(world));
                continue;
            }
            let mesh = scene.mesh_points(*id);
            if !mesh.is_empty() {
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for p in &mesh {
                    for k in 0..3 {
                        lo[k] = lo[k].min(f64::from(p[k]));
                        hi[k] = hi[k].max(f64::from(p[k]));
                    }
                }
                points.extend((0..8).map(|corner| {
                    let pick = |k: usize| if corner >> k & 1 == 0 { lo[k] } else { hi[k] };
                    [pick(0), pick(1), pick(2)]
                }));
                continue;
            }
            if let Ok(path) = scene.path_text(*id) {
                groups.push(path);
            }
        }
        if !groups.is_empty() {
            let under = |path: &str| {
                groups.iter().any(|root| {
                    root == "/"
                        || path
                            .strip_prefix(root.as_str())
                            .is_some_and(|rest| rest.starts_with('/'))
                })
            };
            for (id, world) in &self.view.world {
                if scene.path_text(*id).is_ok_and(|p| under(&p)) {
                    points.push(math::translation(world));
                }
            }
        }
        points
    }

    /// Frames the selection, or everything drawn when nothing is selected
    /// or nothing selected has a place.
    pub fn frame_selection(&mut self, scene: &mut dyn Scene, session: &Session) {
        let selected = self.selection_points(scene, session);
        if selected.is_empty() {
            self.frame_all(scene);
        } else {
            // One control is a point, and a camera framing a point sits
            // inside the character it belongs to. A fifth of the scene's
            // extent keeps the control's surroundings in view at any scale.
            let all = self.extent(scene);
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in &all {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let extent = math::length(math::sub(hi, lo));
            let least = if extent.is_finite() {
                extent * 0.1
            } else {
                0.0
            };
            self.camera.frame_points_within(&selected, least);
        }
    }

    /// The points a camera has to keep in view to see the whole scene: the
    /// corners of the box around what is drawn. The posed transforms are
    /// controls and joints, which can all sit inside the mesh they move, so
    /// their origins stand in only for a scene that draws nothing.
    fn extent(&self, scene: &mut dyn Scene) -> Vec<Vec3> {
        match scene.bounds() {
            Some(bounds) => corners(bounds),
            None => self.view.world.values().map(math::translation).collect(),
        }
    }

    /// Frames the box a stage at rest is in, before there is a pose of it.
    /// The first pose is framed too, unless a hand has moved the camera.
    pub fn frame_ahead(&mut self, bounds: (Vec3, Vec3)) {
        self.camera.frame_points(&corners(bounds));
        self.framed_ahead = Some(self.camera);
    }

    /// Frames everything drawn. Returns whether there was anything.
    pub fn frame_all(&mut self, scene: &mut dyn Scene) -> bool {
        let points = self.extent(scene);
        self.camera.frame_points(&points);
        !points.is_empty()
    }

    fn draw_pucks(&self, overlay: &mut DrawList, history: &ovrig_core::UndoHistory) {
        if !self.show_pucks {
            return;
        }
        for (id, centre) in self.history_pucks() {
            let (label, steps) = match id {
                UNDO => ("Undo", history.undo_depth()),
                _ => ("Redo", history.redo_depth()),
            };
            // With nothing to take back the puck is there and faint.
            let ink = if steps > 0 {
                theme::TEXT
            } else {
                Rgba::new(theme::TEXT.r, theme::TEXT.g, theme::TEXT.b, 0.35)
            };
            overlay.disc(centre, PUCK_RADIUS, theme::PANEL, layers::HUD);
            overlay.text(
                Vec2::new(
                    centre.x - ovrig_types::font::width(label, 10.0) * 0.5,
                    centre.y - 6.0,
                ),
                10.0,
                ink,
                label,
                layers::HUD,
            );
        }
        for (mode, centre) in self.pucks() {
            let active = self.navigating.is_some_and(|(m, _)| m == mode);
            let fill = if active { theme::ACTIVE } else { theme::PANEL };
            overlay.disc(centre, PUCK_RADIUS, fill, layers::HUD);
            let label = match mode {
                NavMode::Orbit => "O",
                NavMode::Pan => "P",
                NavMode::Dolly => "D",
            };
            overlay.text(
                Vec2::new(
                    centre.x - ovrig_types::font::width(label, 12.0) * 0.5,
                    centre.y - 7.0,
                ),
                12.0,
                theme::TEXT,
                label,
                layers::HUD,
            );
        }
    }

    /// Each mesh's points as last published to the renderer, xyz triples.
    pub fn shown_points(&self) -> &Posed {
        &self.view.points
    }

    /// The same with a pose shown before the scene was back.
    pub fn drawn_points(&self) -> Posed {
        let mut points = self.view.points.clone();
        if let Some((pose, true)) = &self.early {
            let early = pose.points.iter();
            points.extend(early.map(|(id, points)| (*id, Arc::new(points.clone()))));
        }
        points
    }

    /// The renderer, for the status HUD.
    pub fn renderer(&self) -> &dyn Renderer {
        self.renderer.as_ref()
    }

    /// The renderer, for a host that attaches a window to it.
    pub fn renderer_mut(&mut self) -> &mut dyn Renderer {
        self.renderer.as_mut()
    }

    /// Reads the last frame's pixels, for a host that presents them itself.
    pub fn read_color(&mut self, image: &mut ovrig_render::Image) -> Result<()> {
        self.renderer.read_color(image)
    }

    /// Reads the last frame's pixels into the rows of a window's image from
    /// `top` down, and returns how many rows they are
    /// ([`Renderer::read_color_at`]).
    pub fn read_color_at(
        &mut self,
        window: &mut ovrig_render::Image,
        top: u32,
        scratch: &mut ovrig_render::Image,
    ) -> Result<u32> {
        self.renderer.read_color_at(window, top, scratch)
    }

    /// True while a marking menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// Whether a menu gesture at `position` would open the viewport's own
    /// menu: none is open, the camera is not moving, and no panel claims
    /// the spot.
    pub fn offers_menu(&self, position: Vec2) -> bool {
        !self.menu.as_ref().is_some_and(|menu| !menu.pinned())
            && self.navigating.is_none()
            && self.rect.contains(position)
            && !self.claims.iter().any(|claim| claim.contains(position))
    }

    /// Whether a panel has a position, for a menu of its own there.
    pub fn on_panel(&self, position: Vec2) -> bool {
        !self.menu.as_ref().is_some_and(|menu| !menu.pinned())
            && self.navigating.is_none()
            && self.claims.iter().any(|claim| claim.contains(position))
    }

    /// Draws the open menu, if there is one.
    pub fn draw_menu(&self, overlay: &mut DrawList) {
        if let Some(menu) = &self.menu {
            menu.draw(overlay, layers::MENU);
        }
    }

    /// Opens a tool's own menu in place of the workspace's. It is read again
    /// from the tool, not from the workspace, when a setting on it changes.
    pub fn open_menu(&mut self, mut menu: MarkingMenu) {
        menu.settle();
        self.menu = Some(menu);
        self.menu_of_tool = true;
    }

    /// Whether the menu that is open is a tool's own.
    pub fn menu_of_tool(&self) -> bool {
        self.menu.is_some() && self.menu_of_tool
    }

    /// Closes the menu without a choice. Returns whether one was open.
    pub fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

    /// Whether the open menu's labels are out of date, a setting having been
    /// chosen from it.
    pub fn menu_stale(&self) -> bool {
        self.menu_stale && self.menu.is_some()
    }

    /// Gives the open menu its items and rows as they now read.
    pub fn relabel_menu(&mut self, content: impl Into<MenuContent>) {
        self.menu_stale = false;
        if let Some(menu) = &mut self.menu {
            let content = content.into();
            menu.relabel(content.items);
            menu.set_rows(content.rows);
            menu.settle();
        }
    }

    /// Whether a weight field is drawn on a mesh ([`Session::heat`]).
    pub fn heat_shown(&self) -> bool {
        self.heat.shown()
    }

    /// Where a hand would tap for something the open marking menu shows
    /// ([`MarkingMenu::target`]).
    pub fn menu_target(&mut self, what: &str) -> Option<Vec2> {
        self.menu.as_mut()?.target(what)
    }

    /// One line on the open menu, for `--script` checks: its title, the
    /// first ring's wedge ids, how many rows its list has and how many
    /// lines they take, the first line shown and how many are, where the
    /// list is in pane pixels, and each row as `row=` (`sub=` for a
    /// sub-row), its label, its detail, `on` or `off` and, for a row with
    /// sub-rows, `open` or `shut`, joined by colons with spaces as
    /// underscores. `closed` when no menu is open.
    pub fn describe_menu(&self) -> String {
        let Some(menu) = &self.menu else {
            return "closed".to_string();
        };
        let word = |text: &str| text.replace(' ', "_");
        let wedges: Vec<&str> = menu.wedges().iter().map(|w| w.id.as_str()).collect();
        let mut line = format!(
            "open title={} pinned={} wedges={} rows={} lines={} top={}",
            word(&menu.title),
            menu.pinned(),
            wedges.join(","),
            menu.rows().len(),
            menu.list_lines(),
            menu.list_top(),
        );
        if let Some((rect, shown)) = menu.list_rect() {
            line += &format!(
                " shown={shown} list={:.0},{:.0},{:.0},{:.0}",
                rect.min.x - self.rect.min.x,
                rect.min.y - self.rect.min.y,
                rect.width(),
                rect.height()
            );
        }
        for row in menu.rows() {
            let mut parts = vec![word(&row.label)];
            if !row.detail.is_empty() {
                parts.push(word(&row.detail));
            }
            match row.state {
                Some(true) => parts.push("on".into()),
                Some(false) => parts.push("off".into()),
                None => {}
            }
            if let Some(open) = row.open {
                parts.push(if open { "open" } else { "shut" }.into());
            }
            let kind = if row.header {
                "header"
            } else if row.sub {
                "sub"
            } else {
                "row"
            };
            line += &format!(" {kind}={}", parts.join(":"));
        }
        line
    }

    /// Names what the open menu is about.
    pub fn title_menu(&mut self, title: &str) {
        if let Some(menu) = &mut self.menu {
            menu.title = title.to_string();
        }
    }

    /// Runs a command of the viewport's own. Returns whether `id` was one:
    /// `view.cube` shows or hides the view cube.
    pub fn command(&mut self, id: &str) -> bool {
        match id {
            "view.cube" => self.cube.shown = !self.cube.shown,
            _ => return false,
        }
        true
    }

    /// One line on the view cube, for a script.
    pub fn describe_cube(&self) -> String {
        self.cube.describe(&self.camera, self.rect)
    }

    /// Takes a gesture that is the view cube's. A tap on the cube orbits to
    /// the view under it and one on the house goes home; a drag from the
    /// cube tumbles until it ends.
    fn cube_takes(&mut self, gesture: &Gesture) -> bool {
        match gesture {
            Gesture::Hover { position, .. } | Gesture::Tap { position, .. } => {
                self.cube.point(*position);
            }
            Gesture::DragBegin { point, .. }
            | Gesture::Drag { point, .. }
            | Gesture::DragEnd { point, .. } => self.cube.point(point.position),
            _ => {}
        }
        match gesture {
            Gesture::Drag { point, .. } if self.cube.dragging() => {
                self.cube.drag_to(point.position, &mut self.camera);
                return true;
            }
            Gesture::DragEnd { .. } if self.cube.dragging() => {
                self.cube.release();
                return true;
            }
            Gesture::Tap { position, .. } if !self.claimed(gesture) => {
                if let Some(hit) = self.cube.hit(&self.camera, self.rect, *position) {
                    self.cube.click(hit, &self.camera, self.clock);
                    return true;
                }
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } if !self.claimed(gesture)
                && mouse_navigation(*device, *modifiers, *buttons).is_none() =>
            {
                let hit = self.cube.hit(&self.camera, self.rect, point.position);
                if hit.is_some() {
                    self.cube.press(point.position);
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// Resizes the pane.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        self.renderer.resize(width, height)?;
        self.rect = Rect::from_xywh(
            self.rect.min.x,
            self.rect.min.y,
            width as f32,
            height as f32,
        );
        Ok(())
    }

    /// True when a tap or the start of a drag lands in a tool's claim, or
    /// two fingers move over one: a pinch on a panel is the panel's.
    fn claimed(&self, gesture: &Gesture) -> bool {
        let at = match gesture {
            Gesture::Tap { position, .. } => *position,
            Gesture::DragBegin { point, .. } => point.position,
            Gesture::Navigate { center, .. } => *center,
            _ => return false,
        };
        self.claimed_at(at)
    }

    /// True where a tool drew a panel.
    pub fn claimed_at(&self, at: Vec2) -> bool {
        self.claims.iter().any(|claim| claim.contains(at))
    }

    /// True when a tap lands in a tap claim and in no full claim.
    fn tap_offered(&self, gesture: &Gesture) -> bool {
        match gesture {
            Gesture::Tap { position, .. } => {
                !self.claimed(gesture) && self.tap_claims.iter().any(|c| c.contains(*position))
            }
            _ => false,
        }
    }

    /// A gesture the tools turned down. A tap the viewport offered them
    /// through a tap claim picks as if it had never been offered; anything
    /// else is dropped.
    pub fn decline(&mut self, gesture: &Gesture, session: &Session) -> Result<()> {
        if let Gesture::Navigate {
            pan, scale, rotate, ..
        } = gesture
        {
            // Two fingers over a panel that has no use for them.
            self.fingers(*pan, *scale, *rotate);
            return Ok(());
        }
        // One finger over nothing, for a user who turns the camera with it.
        if let Gesture::DragBegin { device, point, .. } = gesture {
            let turns = session.touch.get(Setting::Drag) == "orbit";
            if *device == PointerDevice::Touch && turns && !self.claimed(gesture) {
                self.navigating = Some((NavMode::Orbit, point.position));
                self.cube.cancel_orbit();
            }
            return Ok(());
        }
        if !self.tap_offered(gesture) {
            return Ok(());
        }
        if let Gesture::Tap {
            device,
            position,
            modifiers,
        } = gesture
        {
            self.pick(*device, *position, *modifiers, session.through_handle)?;
        }
        Ok(())
    }

    /// Moves the camera as two fingers do.
    fn fingers(&mut self, pan: Vec2, scale: f32, rotate: f32) {
        self.cube.cancel_orbit();
        self.camera.dolly(scale);
        self.camera.pan(pan, self.rect.height());
        self.camera
            .orbit(Vec2::new(-rotate.to_degrees() * 3.0, 0.0));
    }

    /// Queues a pick under a pixel; it resolves on a later frame.
    fn pick(
        &mut self,
        device: PointerDevice,
        position: Vec2,
        modifiers: Modifiers,
        through: bool,
    ) -> Result<()> {
        let half = Vec2::new(2.0, 2.0);
        let ticket = self.renderer.enqueue_pick(
            position - half,
            Vec2::new(position.x + 2.0, position.y + 2.0),
        )?;
        let mode = select_mode(device, modifiers);
        self.picks.push((ticket, mode, through));
        Ok(())
    }

    /// Routes one gesture. Navigation, menus and taps are handled here;
    /// everything else goes back to the caller.
    pub fn handle(
        &mut self,
        gesture: &Gesture,
        session: &Session,
        menu_source: MenuSource<'_>,
    ) -> Result<Vec<ViewportEvent>> {
        let mut events = Vec::new();
        // A pinned menu gives way to one opened somewhere else.
        if matches!(gesture, Gesture::MenuOpen { .. })
            && self.menu.as_ref().is_some_and(MarkingMenu::pinned)
        {
            self.menu = None;
        }
        if let Some(menu) = self.menu.as_mut() {
            match menu.handle(gesture) {
                MenuOutcome::Open => {}
                MenuOutcome::Chosen(id) => {
                    self.menu = None;
                    if !self.command(&id) {
                        events.push(ViewportEvent::MenuChosen(id));
                    }
                }
                MenuOutcome::Applied(id) => {
                    self.menu_stale = true;
                    if !self.command(&id) {
                        events.push(ViewportEvent::MenuChosen(id));
                    }
                }
                MenuOutcome::Dismissed => self.menu = None,
            }
            return Ok(events);
        }
        if self.navigating.is_none() && self.cube_takes(gesture) {
            return Ok(events);
        }
        if self.navigating.is_none() && !self.claimed(gesture) {
            // A history puck is the viewport's own, before a brush or a
            // control wire is offered the tap or the drag that begins on it.
            match gesture {
                Gesture::Tap { position, .. } => {
                    if let Some(id) = self.history_puck_at(*position) {
                        events.push(ViewportEvent::MenuChosen(id.to_string()));
                        return Ok(events);
                    }
                }
                Gesture::DragBegin { point, .. }
                    if self.history_puck_at(point.position).is_some() =>
                {
                    return Ok(events);
                }
                _ => {}
            }
        }
        if self.navigating.is_none() && (self.claimed(gesture) || self.tap_offered(gesture)) {
            events.push(ViewportEvent::Gesture(gesture.clone()));
            return Ok(events);
        }
        match gesture {
            Gesture::MenuOpen { position, .. } => {
                let content = menu_source(session);
                let mut menu = MarkingMenu::open(content.items, *position);
                menu.set_rows(content.rows);
                menu.bounds = Some(self.rect);
                menu.settle();
                self.menu = Some(menu);
                self.menu_of_tool = false;
            }
            Gesture::Navigate {
                pan, scale, rotate, ..
            } => self.fingers(*pan, *scale, *rotate),
            Gesture::DragBegin {
                point,
                modifiers,
                buttons,
                ..
            } if self.middle_claim
                && buttons.tertiary
                && !modifiers.alt
                && self.puck_at(point.position).is_none() =>
            {
                events.push(ViewportEvent::Gesture(gesture.clone()));
            }
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } if mouse_navigation(*device, *modifiers, *buttons).is_some()
                || self.puck_at(point.position).is_some() =>
            {
                let mode = self
                    .puck_at(point.position)
                    .or_else(|| mouse_navigation(*device, *modifiers, *buttons));
                self.navigating = mode.map(|m| (m, point.position));
                self.cube.cancel_orbit();
            }
            Gesture::Drag { point, .. } if self.navigating.is_some() => {
                if let Some((mode, last)) = self.navigating {
                    self.navigating = Some((mode, point.position));
                    self.navigate(mode, point.position - last);
                }
            }
            Gesture::DragEnd { .. } if self.navigating.is_some() => self.navigating = None,
            Gesture::Tap { position, .. } if self.puck_at(*position).is_some() => {}
            Gesture::Tap {
                device,
                position,
                modifiers,
            } => self.pick(*device, *position, *modifiers, session.through_handle)?,
            other => events.push(ViewportEvent::Gesture(other.clone())),
        }
        Ok(events)
    }

    fn bind_new_paths(
        &mut self,
        scene: &dyn Scene,
        ids: impl Iterator<Item = PathId>,
    ) -> Result<()> {
        let mut fresh = Vec::new();
        for id in ids {
            if self.bound.insert(id) {
                fresh.push((id, scene.path_text(id)?));
            }
        }
        if fresh.is_empty() {
            Ok(())
        } else {
            self.renderer.bind_paths(&fresh)
        }
    }

    /// Draws the last frame again: the same pose, camera and overlay, with
    /// nothing asked of the scene.
    pub fn hold(&mut self) -> Result<()> {
        self.huds.clear();
        self.editor_overlay = DrawList::default();
        self.renderer.frame()
    }

    /// Draws a frame while the scene is away with a commit: the picture the
    /// renderer has, from where the camera now is, under what the tools have
    /// drawn of what the scene last said. Nothing is asked of the scene, and
    /// what needs it (a pick, a change to pass on) waits for the next
    /// [`Viewport::frame`]. A stroke that goes on without the scene is seen
    /// to: its points and colours are the session's.
    pub fn still(&mut self, session: &mut Session) -> Result<()> {
        self.turn(session);
        self.heat.still(session, self.renderer.as_mut())?;
        self.live.still(session, self.renderer.as_mut())?;
        let before = self.view.camera;
        self.compose(session)?;
        self.looked_away |= self.view.camera != before;
        Ok(())
    }

    /// Shows a pose the scene made while it is still away. One with something
    /// new in it, which only the scene can name, waits until it is back.
    /// `of` is which of a drag's values it is of, when it is known.
    pub fn posed(&mut self, pose: PosePacket, of: Option<u64>, session: &Session) -> Result<()> {
        let mut ids =
            (pose.xforms.iter().map(|(id, _)| id)).chain(pose.points.iter().map(|(id, _)| id));
        let shown = ids.all(|id| self.bound.contains(id));
        if shown {
            self.renderer.publish_pose(&pose)?;
            self.live.posed(&pose, session, self.renderer.as_mut())?;
            self.view.world.extend(pose.xforms.iter().copied());
            self.view.pose_of = of.unwrap_or(self.view.pose_of);
        }
        self.early = Some((pose, shown));
        Ok(())
    }

    /// The scene is back: what the tools asked of it about a view it never
    /// saw is asked again ([`ViewState::looks`]).
    pub fn scene_back(&mut self) {
        if std::mem::take(&mut self.looked_away) {
            self.view.looks += 1;
        }
    }

    /// Turns the camera by what a tool asked on the session.
    fn turn(&mut self, session: &mut Session) {
        let turn = std::mem::take(&mut session.turn);
        if turn != Vec2::default() {
            self.cube.cancel_orbit();
            self.camera.orbit(turn);
        }
    }

    /// The camera, the overlay and the renderer's frame.
    fn compose(&mut self, session: &Session) -> Result<()> {
        self.cube.advance(&mut self.camera, self.clock);
        let camera = self.camera.camera();
        self.renderer.set_camera(&camera)?;
        self.view.camera = camera;
        self.view.rect = self.rect;

        let mut overlay = std::mem::take(&mut self.editor_overlay);
        overlay.dim_scene = overlay.dim_scene.max(self.dim_scene);
        for hud in &self.huds {
            hud.draw(&mut overlay, self.rect, layers::HUD);
        }
        self.draw_pucks(&mut overlay, &session.history);
        self.cube.covered = !self.cube.place(self.rect, &self.claims) || overlay.dim_scene > 0.0;
        self.cube.draw(&self.camera, self.rect, &mut overlay);
        if let Some(menu) = &self.menu {
            menu.draw(&mut overlay, layers::MENU);
        }
        self.renderer.set_overlay(&overlay)?;
        self.huds.clear();
        self.renderer.frame()?;
        Ok(())
    }

    /// Whether the pointer is moving the camera.
    pub fn steering(&self) -> bool {
        self.navigating.is_some() || self.cube.dragging()
    }

    /// Whether a tap or the beginning of a drag is none of the viewport's:
    /// on no panel, puck or cube, with no menu open and no camera moving.
    /// Changes nothing, for a gesture made while a commit has the scene.
    pub fn leaves(&self, gesture: &Gesture) -> bool {
        let at = match gesture {
            Gesture::Tap { position, .. } if self.tap_offered(gesture) => *position,
            Gesture::DragBegin { point, .. } => point.position,
            _ => return false,
        };
        self.menu.is_none()
            && !self.steering()
            && self.rect.contains(at)
            && !self.claimed(gesture)
            && !self.steers(gesture)
            && self.puck_at(at).is_none()
            && self.history_puck_at(at).is_none()
    }

    /// Whether a gesture only moves the camera, so that it asks nothing of
    /// the scene and is not held while a commit has it.
    pub fn steers(&self, gesture: &Gesture) -> bool {
        if self.menu.is_some() {
            return false;
        }
        if self.steering() {
            return matches!(
                gesture,
                Gesture::Drag { .. } | Gesture::DragEnd { .. } | Gesture::DragLost { .. }
            );
        }
        let on_cube = |at: Vec2| self.cube.hit(&self.camera, self.rect, at).is_some();
        match gesture {
            _ if self.claimed(gesture) => false,
            Gesture::Navigate { .. } => true,
            Gesture::Tap { position, .. } => on_cube(*position),
            Gesture::DragBegin {
                device,
                point,
                modifiers,
                buttons,
            } => {
                let tools = self.middle_claim && buttons.tertiary && !modifiers.alt;
                on_cube(point.position)
                    || self.puck_at(point.position).is_some()
                    || !tools && mouse_navigation(*device, *modifiers, *buttons).is_some()
            }
            _ => false,
        }
    }

    /// Shows the pose of the session's time, before the tools draw: what they
    /// draw on it, a control's wire or a handle, is then in the same frame as
    /// the body. [`Viewport::frame`] shows one the tools brought about.
    pub fn follow(&mut self, scene: &mut dyn Scene, session: &mut Session) -> Result<()> {
        scene.set_time(session.time())?;
        let early = self.early.take();
        let (pose, shown) = match scene.take_pose() {
            Some(pose) => {
                // Made here, of what the tools last gave.
                self.view.pose_of = session.previews;
                (pose, false)
            }
            None => match early {
                Some(early) => early,
                None => return Ok(()),
            },
        };
        let ids: Vec<PathId> = pose
            .xforms
            .iter()
            .map(|(id, _)| *id)
            .chain(pose.points.iter().map(|(id, _)| *id))
            .collect();
        self.bind_new_paths(scene, ids.into_iter())?;
        if !shown {
            self.renderer.publish_pose(&pose)?;
        }
        self.live.gaze(&pose.primvars);
        self.view.world.extend(pose.xforms.iter().copied());
        let steered = (self.framed_ahead.as_ref()).is_some_and(|ahead| *ahead != self.camera);
        if self.frame_first_pose && (steered || self.frame_all(scene)) {
            self.framed_ahead = None;
            self.frame_first_pose = false;
        }
        self.haunt(scene, session, Some(&pose));
        let points = pose.points.into_iter();
        let points = points.map(|(id, points)| (id, Arc::new(points)));
        self.view.points.extend(points);
        self.fresh = true;
        Ok(())
    }

    /// The onion skin's ghosts, about the pose that came if one did.
    fn haunt(&mut self, scene: &mut dyn Scene, session: &mut Session, pose: Option<&PosePacket>) {
        self.ghosts.update(
            scene,
            session,
            self.renderer.as_mut(),
            &mut self.bound,
            pose,
            math::translation(&self.camera.world_from_camera()),
        );
    }

    /// Renders one frame and resolves picks from earlier frames.
    pub fn frame(
        &mut self,
        scene: &mut dyn Scene,
        session: &mut Session,
    ) -> Result<Vec<ViewportEvent>> {
        self.turn(session);
        self.follow(scene, session)?;
        let fresh = std::mem::take(&mut self.fresh);
        if !fresh {
            self.haunt(scene, session, None);
        }
        self.heat.update(
            scene,
            session,
            self.renderer.as_mut(),
            &mut self.bound,
            heat::Shown {
                points: &self.view.points,
                fresh,
                eye: math::translation(&self.camera.world_from_camera()),
            },
        );
        let mut changes = std::mem::take(&mut self.arrived);
        changes.extend(scene.poll_changes());
        if !changes.is_empty() {
            self.notify_renderer(scene, &changes);
            session.changes.push(changes);
        }
        if let Some(usda) = self.restaged.take() {
            self.wants_stage = false;
            self.reload_renderer_stage(scene, usda);
        }
        self.live.update(
            scene,
            session,
            self.renderer.as_mut(),
            &mut self.bound,
            &self.view.points,
            fresh,
        );

        let selected: Vec<String> = session
            .selection
            .items()
            .iter()
            .filter_map(|id| scene.path_text(*id).ok())
            .collect();
        self.renderer.set_selection(1, &selected)?;
        if let Some((points, least)) = session.frame_points.take() {
            self.camera.frame_points_close(&points, least);
        }
        if std::mem::take(&mut self.cube.home) {
            self.frame_selection(scene, session);
            self.cube
                .orbit_to(view_cube::Region::HOME, &self.camera, self.clock);
        }
        self.compose(session)?;

        let mut events = Vec::new();
        let mut waiting = Vec::new();
        for (ticket, mode, through) in std::mem::take(&mut self.picks) {
            match self.renderer.fetch_pick(ticket) {
                Ok(hits) => {
                    let mut prims = Vec::new();
                    for hit in hits {
                        prims.push(scene.path_id(&hit.prim_path)?);
                    }
                    if through && prims.is_empty() {
                        continue;
                    }
                    session.selection.apply(mode, &prims);
                    events.push(ViewportEvent::Picked { prims, mode });
                }
                Err(error) if error.status == Status::Pending => {
                    waiting.push((ticket, mode, through));
                }
                Err(error) => return Err(error),
            }
        }
        self.picks = waiting;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_overlay::MenuItem;
    use ovrig_render::{NullRenderer, PickHit};
    use ovrig_scene::NullScene;

    fn viewport_with_hit(path: &str) -> Viewport {
        let mut renderer = NullRenderer::new(800, 450);
        renderer.scripted_hits = vec![PickHit {
            prim_path: path.into(),
            world_position: [0.0; 3],
        }];
        Viewport::new(Box::new(renderer), 800, 450)
    }

    fn menu(_: &Session) -> MenuContent {
        vec![MenuItem::new("key", "Key"), MenuItem::new("frame", "Frame")].into()
    }

    #[test]
    fn tap_picks_on_the_next_frame_and_selects() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = viewport_with_hit("/Rig/Arm_L/hand_ctl");
        let tap = Gesture::Tap {
            device: PointerDevice::Pen,
            position: Vec2::new(100.0, 100.0),
            modifiers: Modifiers::default(),
        };
        assert!(viewport.handle(&tap, &session, &menu).unwrap().is_empty());
        // The pick is served by this frame and fetched right after it.
        let events = viewport.frame(&mut scene, &mut session).unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        assert_eq!(
            events,
            vec![ViewportEvent::Picked {
                prims: vec![hand],
                mode: SelectMode::Replace
            }]
        );
        assert_eq!(session.selection.lead(), Some(hand));
    }

    #[test]
    fn a_tap_claim_offers_taps_and_a_declined_one_still_picks() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = viewport_with_hit("/Rig/Arm_L/hand_ctl");
        viewport
            .tap_claims
            .push(Rect::from_xywh(50.0, 50.0, 200.0, 200.0));
        let tap = Gesture::Tap {
            device: PointerDevice::Touch,
            position: Vec2::new(100.0, 100.0),
            modifiers: Modifiers::default(),
        };
        assert_eq!(
            viewport.handle(&tap, &session, &menu).unwrap(),
            vec![ViewportEvent::Gesture(tap.clone())]
        );
        // A middle-button drag there still pans: only taps are offered.
        let pan = Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: ovrig_input::StrokePoint {
                position: Vec2::new(95.0, 95.0),
                pressure: 0.0,
                tilt: Vec2::default(),
                contact_size: 0.0,
                time: 0.0,
            },
            modifiers: Modifiers::default(),
            buttons: Buttons {
                tertiary: true,
                ..Buttons::default()
            },
        };
        assert!(viewport.handle(&pan, &session, &menu).unwrap().is_empty());
        viewport
            .handle(
                &Gesture::DragEnd {
                    device: PointerDevice::Mouse,
                    point: match &pan {
                        Gesture::DragBegin { point, .. } => *point,
                        _ => unreachable!(),
                    },
                },
                &session,
                &menu,
            )
            .unwrap();
        // No tool took the tap, so it picks.
        viewport.decline(&tap, &session).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        assert_eq!(session.selection.lead(), Some(hand));

        // A tap in a full claim that the tools decline is dropped.
        session.selection.apply(SelectMode::Replace, &[]);
        viewport
            .claims
            .push(Rect::from_xywh(90.0, 90.0, 20.0, 20.0));
        viewport.decline(&tap, &session).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(session.selection.is_empty());
    }

    #[test]
    fn taps_and_drags_in_a_claim_go_to_the_tools() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = viewport_with_hit("/Rig/Arm_L/hand_ctl");
        viewport
            .claims
            .push(Rect::from_xywh(90.0, 90.0, 20.0, 20.0));
        let tap = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: Vec2::new(100.0, 100.0),
            modifiers: Modifiers::default(),
        };
        assert_eq!(
            viewport.handle(&tap, &session, &menu).unwrap(),
            vec![ViewportEvent::Gesture(tap.clone())]
        );
        // The middle button would pan; inside a claim it is the tool's.
        let pan = Gesture::DragBegin {
            device: PointerDevice::Mouse,
            point: ovrig_input::StrokePoint {
                position: Vec2::new(95.0, 95.0),
                pressure: 0.0,
                tilt: Vec2::default(),
                contact_size: 0.0,
                time: 0.0,
            },
            modifiers: Modifiers::default(),
            buttons: Buttons {
                tertiary: true,
                ..Buttons::default()
            },
        };
        assert_eq!(
            viewport.handle(&pan, &session, &menu).unwrap(),
            vec![ViewportEvent::Gesture(pan.clone())]
        );
        // Nothing was picked.
        assert!(viewport.frame(&mut scene, &mut session).unwrap().is_empty());
        assert!(session.selection.is_empty());
    }

    #[test]
    fn eraser_tap_deselects() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        let mut viewport = viewport_with_hit("/Rig/Arm_L/hand_ctl");
        let tap = Gesture::Tap {
            device: PointerDevice::Eraser,
            position: Vec2::new(1.0, 1.0),
            modifiers: Modifiers::default(),
        };
        viewport.handle(&tap, &session, &menu).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(session.selection.is_empty());
    }

    #[test]
    fn frames_publish_poses_with_bound_paths() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        session.set_time(12.0);
        viewport.frame(&mut scene, &mut session).unwrap();
        assert_eq!(viewport.renderer().published_generation(), Some(2));
    }

    #[test]
    fn the_view_cube_takes_its_own_taps_and_drags() {
        use view_cube::Hit;
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = viewport_with_hit("/Rig/Arm_L/hand_ctl");
        let on_cube = Vec2::new(733.0, 67.0);
        let Some(Hit::Region(region)) = viewport.cube.hit(&viewport.camera, viewport.rect, on_cube)
        else {
            panic!("the widget's centre is on the cube");
        };
        let tap = |position| Gesture::Tap {
            device: PointerDevice::Mouse,
            position,
            modifiers: Modifiers::default(),
        };
        // A tap on the cube orbits to the view under it and picks nothing.
        assert!(viewport
            .handle(&tap(on_cube), &session, &menu)
            .unwrap()
            .is_empty());
        assert!(viewport.cube.orbiting());
        viewport.clock = view_cube::ORBIT_SECONDS;
        assert!(viewport.frame(&mut scene, &mut session).unwrap().is_empty());
        assert!(session.selection.is_empty());
        let line = viewport.describe_cube();
        assert!(
            line.contains(&format!("view={} ", region.name())) && line.contains("orbiting=false"),
            "{line}"
        );

        // A drag from the cube tumbles, and the tools never see it.
        let point = |x: f32| ovrig_input::StrokePoint {
            position: Vec2::new(x, 67.0),
            pressure: 0.0,
            tilt: Vec2::default(),
            contact_size: 0.0,
            time: 0.0,
        };
        let yaw = viewport.camera.yaw;
        let drag = [
            Gesture::DragBegin {
                device: PointerDevice::Mouse,
                point: point(733.0),
                modifiers: Modifiers::default(),
                buttons: Buttons {
                    primary: true,
                    ..Buttons::default()
                },
            },
            Gesture::Drag {
                device: PointerDevice::Mouse,
                point: point(773.0),
            },
            Gesture::DragEnd {
                device: PointerDevice::Mouse,
                point: point(773.0),
            },
        ];
        for gesture in &drag {
            assert!(viewport
                .handle(gesture, &session, &menu)
                .unwrap()
                .is_empty());
        }
        assert_eq!(viewport.camera.yaw, yaw - 10.0);
        assert!(!viewport.cube.dragging());

        // The house frames and goes to the front-top-right view.
        viewport.camera.distance = 500.0;
        let corner = viewport.cube.rect(viewport.rect).min;
        let house = Vec2::new(corner.x + 8.0, corner.y + 8.0);
        viewport.handle(&tap(house), &session, &menu).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(viewport.camera.distance < 500.0);
        viewport.clock += view_cube::ORBIT_SECONDS;
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(viewport.describe_cube().contains("view=front-top-right "));

        // Off the cube, the widget's square is the scene's: a tap picks.
        let beside = Vec2::new(780.0, 115.0);
        viewport.handle(&tap(beside), &session, &menu).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(!session.selection.is_empty());

        // Hidden, the cube takes nothing.
        assert!(viewport.command("view.cube"));
        session.selection.apply(SelectMode::Replace, &[]);
        viewport.handle(&tap(on_cube), &session, &menu).unwrap();
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(!session.selection.is_empty() && !viewport.cube.orbiting());
    }

    #[test]
    fn marking_menu_opens_and_chooses() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport
            .handle(
                &Gesture::MenuOpen {
                    device: PointerDevice::Touch,
                    position: Vec2::new(300.0, 200.0),
                },
                &session,
                &menu,
            )
            .unwrap();
        assert!(viewport.menu_open());
        viewport.frame(&mut scene, &mut session).unwrap();
        let events = viewport
            .handle(
                &Gesture::MenuRelease {
                    position: Vec2::new(300.0, 120.0),
                },
                &session,
                &menu,
            )
            .unwrap();
        assert_eq!(events, vec![ViewportEvent::MenuChosen("key".into())]);
        assert!(!viewport.menu_open());
    }

    #[test]
    fn a_setting_chosen_from_the_menu_leaves_it_open_for_new_labels() {
        let scene = NullScene::new();
        let session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        let settings = |_: &Session| -> MenuContent {
            vec![MenuItem::new("whole", "Whole: off").staying()].into()
        };
        let at = Vec2::new(300.0, 200.0);
        viewport
            .handle(
                &Gesture::MenuOpen {
                    device: PointerDevice::Mouse,
                    position: at,
                },
                &session,
                &settings,
            )
            .unwrap();
        let events = viewport
            .handle(
                &Gesture::MenuRelease {
                    position: Vec2::new(300.0, 120.0),
                },
                &session,
                &settings,
            )
            .unwrap();
        assert_eq!(events, vec![ViewportEvent::MenuChosen("whole".into())]);
        assert!(viewport.menu_open() && viewport.menu_stale());
        viewport.relabel_menu(vec![MenuItem::new("whole", "Whole: on").staying()]);
        assert!(viewport.menu_open() && !viewport.menu_stale());
        let mut list = DrawList::default();
        viewport.draw_menu(&mut list);
        assert!(list.text.contains("Whole: on"));
    }

    #[test]
    fn a_menu_row_is_chosen_like_a_wedge_and_the_list_stays_on_the_pane() {
        use ovrig_overlay::MenuRow;
        let session = Session::new(NullScene::new().time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 480)), 640, 480);
        let content = |on: bool| MenuContent {
            items: vec![MenuItem::new("key", "Key")],
            rows: vec![
                MenuRow::header("Operators on Body"),
                MenuRow::new("op.select.0", "skin")
                    .detail("Matrix")
                    .state(on)
                    .toggling("op.toggle.0")
                    .staying(),
                MenuRow::new("weights.paint", "Paint weights"),
            ],
        };
        let source = |_: &Session| content(true);
        // Near the pane's bottom the list has no room under the wheel.
        let at = Vec2::new(320.0, 400.0);
        let open = Gesture::MenuOpen {
            device: PointerDevice::Mouse,
            position: at,
        };
        viewport.handle(&open, &session, &source).unwrap();
        let line = viewport.describe_menu();
        assert!(
            line.contains(" wedges=key rows=3 lines=3 top=0 shown=3 "),
            "{line}"
        );
        assert!(line.contains(" header=Operators_on_Body row=skin:Matrix:on "));
        let list: Vec<f32> = line
            .split(' ')
            .find_map(|w| w.strip_prefix("list="))
            .unwrap()
            .split(',')
            .map(|n| n.parse().unwrap())
            .collect();
        assert!(list[1] + list[3] < 400.0, "the list is above the wheel");
        // Letting go on the dot of the first row toggles and keeps the menu.
        let row = |line: f32, dx: f32| Vec2::new(list[0] + dx, list[1] + 4.0 + 28.0 * line);
        let events = viewport
            .handle(
                &Gesture::MenuRelease {
                    position: row(1.5, 20.0),
                },
                &session,
                &source,
            )
            .unwrap();
        assert_eq!(
            events,
            vec![ViewportEvent::MenuChosen("op.toggle.0".into())]
        );
        assert!(viewport.menu_stale());
        viewport.relabel_menu(content(false));
        assert!(viewport.describe_menu().contains(" row=skin:Matrix:off "));
        // A tap on the plain row runs it and closes the menu.
        let tap = Gesture::Tap {
            device: PointerDevice::Mouse,
            position: row(2.5, 150.0),
            modifiers: Modifiers::default(),
        };
        let events = viewport.handle(&tap, &session, &source).unwrap();
        assert_eq!(
            events,
            vec![ViewportEvent::MenuChosen("weights.paint".into())]
        );
        assert_eq!(viewport.describe_menu(), "closed");
    }

    fn drag(viewport: &mut Viewport, session: &Session, begin: Gesture, to: Vec2) {
        let start = match &begin {
            Gesture::DragBegin { point, .. } => *point,
            _ => unreachable!(),
        };
        viewport.handle(&begin, session, &menu).unwrap();
        let mut end = start;
        end.position = to;
        viewport
            .handle(
                &Gesture::Drag {
                    device: PointerDevice::Mouse,
                    point: end,
                },
                session,
                &menu,
            )
            .unwrap();
        viewport
            .handle(
                &Gesture::DragEnd {
                    device: PointerDevice::Mouse,
                    point: end,
                },
                session,
                &menu,
            )
            .unwrap();
    }

    fn begin(device: PointerDevice, at: Vec2, alt: bool, buttons: Buttons) -> Gesture {
        Gesture::DragBegin {
            device,
            point: ovrig_input::StrokePoint {
                position: at,
                pressure: 1.0,
                tilt: Vec2::default(),
                contact_size: 0.0,
                time: 0.0,
            },
            modifiers: Modifiers {
                alt,
                ..Modifiers::default()
            },
            buttons,
        }
    }

    #[test]
    fn alt_mouse_buttons_orbit_pan_and_dolly() {
        let session = Session::new(Default::default());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        let at = Vec2::new(100.0, 100.0);
        let left = Buttons {
            primary: true,
            ..Buttons::default()
        };
        let middle = Buttons {
            tertiary: true,
            ..Buttons::default()
        };
        let right = Buttons {
            secondary: true,
            ..Buttons::default()
        };
        let yaw = viewport.camera.yaw;
        drag(
            &mut viewport,
            &session,
            begin(PointerDevice::Mouse, at, true, left),
            Vec2::new(150.0, 100.0),
        );
        assert!(viewport.camera.yaw < yaw);
        let target = viewport.camera.target;
        drag(
            &mut viewport,
            &session,
            begin(PointerDevice::Mouse, at, true, middle),
            Vec2::new(150.0, 100.0),
        );
        assert_ne!(viewport.camera.target, target);
        let distance = viewport.camera.distance;
        drag(
            &mut viewport,
            &session,
            begin(PointerDevice::Mouse, at, true, right),
            Vec2::new(150.0, 100.0),
        );
        assert!(viewport.camera.distance < distance);
        // Without Alt the left button is a tool stroke, not navigation.
        let events = viewport
            .handle(
                &begin(PointerDevice::Mouse, at, false, left),
                &session,
                &menu,
            )
            .unwrap();
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn a_claimed_middle_drag_goes_to_the_tools_and_alt_still_pans() {
        let session = Session::new(Default::default());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        let at = Vec2::new(100.0, 100.0);
        let to = Vec2::new(150.0, 100.0);
        let middle = Buttons {
            tertiary: true,
            ..Buttons::default()
        };
        // Unclaimed, the middle button pans.
        let target = viewport.camera.target;
        let plain = begin(PointerDevice::Mouse, at, false, middle);
        drag(&mut viewport, &session, plain.clone(), to);
        assert_ne!(viewport.camera.target, target);
        // Claimed, it is the tools' and the camera stays.
        viewport.middle_claim = true;
        let target = viewport.camera.target;
        let events = viewport.handle(&plain, &session, &menu).unwrap();
        assert_eq!(events, vec![ViewportEvent::Gesture(plain.clone())]);
        drag(&mut viewport, &session, plain, to);
        assert_eq!(viewport.camera.target, target);
        drag(
            &mut viewport,
            &session,
            begin(PointerDevice::Mouse, at, true, middle),
            to,
        );
        assert_ne!(viewport.camera.target, target);
    }

    #[test]
    fn a_tap_on_a_history_puck_is_undo_or_redo_and_a_drag_from_one_is_nothing() {
        let session = Session::new(Default::default());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        for (what, id) in [("undo", UNDO), ("redo", REDO)] {
            let at = viewport.target(what).unwrap();
            let tap = Gesture::Tap {
                device: PointerDevice::Touch,
                position: at,
                modifiers: Modifiers::default(),
            };
            let events = viewport.handle(&tap, &session, &menu).unwrap();
            assert_eq!(events, vec![ViewportEvent::MenuChosen(id.into())]);
        }
        let at = viewport.target("undo").unwrap();
        let yaw = viewport.camera.yaw;
        let pen = begin(PointerDevice::Pen, at, false, Buttons::default());
        assert!(viewport.handle(&pen, &session, &menu).unwrap().is_empty());
        assert_eq!(viewport.camera.yaw, yaw);
        // A panel over a puck keeps what lands on it.
        viewport
            .claims
            .push(Rect::from_xywh(at.x - 30.0, at.y - 30.0, 60.0, 60.0));
        let tap = Gesture::Tap {
            device: PointerDevice::Touch,
            position: at,
            modifiers: Modifiers::default(),
        };
        let events = viewport.handle(&tap, &session, &menu).unwrap();
        assert_eq!(events, vec![ViewportEvent::Gesture(tap)]);
        viewport.show_pucks = false;
        assert_eq!(viewport.target("undo"), None);
    }

    #[test]
    fn a_pen_drag_from_a_puck_navigates() {
        let session = Session::new(Default::default());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        let (mode, centre) = viewport.pucks()[0];
        assert_eq!(mode, NavMode::Orbit);
        let yaw = viewport.camera.yaw;
        let pen = begin(PointerDevice::Pen, centre, false, Buttons::default());
        drag(
            &mut viewport,
            &session,
            pen,
            Vec2::new(centre.x + 40.0, centre.y),
        );
        assert!(viewport.camera.yaw < yaw);
        // A tap on a puck is not a pick.
        let tap = Gesture::Tap {
            device: PointerDevice::Pen,
            position: centre,
            modifiers: Modifiers::default(),
        };
        viewport.handle(&tap, &session, &menu).unwrap();
        assert!(viewport.picks.is_empty());
    }

    #[test]
    fn framing_aims_at_the_selection() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        viewport.frame_selection(&mut scene, &session);
        let hand_at = math::translation(&viewport.view().world[&hand]);
        assert_eq!(viewport.camera.target, hand_at);
        // The view state follows the next frame, and the hand projects to
        // the middle of the pane.
        viewport.frame(&mut scene, &mut session).unwrap();
        let p = viewport.view().project(hand_at).unwrap();
        assert!((p.x - 320.0).abs() < 1e-3 && (p.y - 180.0).abs() < 1e-3);
    }

    #[test]
    fn framing_a_group_aims_at_the_controls_under_it() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        let arm = scene.path_id("/Rig/Arm_L").unwrap();
        let under: Vec<Vec3> = viewport
            .view()
            .world
            .iter()
            .filter(|(id, _)| {
                scene
                    .path_text(**id)
                    .is_ok_and(|p| p.starts_with("/Rig/Arm_L/"))
            })
            .map(|(_, m)| math::translation(m))
            .collect();
        assert!(!under.is_empty());
        session.selection.apply(SelectMode::Replace, &[arm]);
        assert_eq!(
            viewport.selection_points(&mut scene, &session).len(),
            under.len()
        );
        viewport.frame_selection(&mut scene, &session);
        let framed = viewport.camera.target;
        viewport.frame_all(&mut scene);
        assert_ne!(framed, viewport.camera.target, "not everything");
    }

    #[test]
    fn a_tool_s_points_are_framed_once_and_as_closely_as_they_are_small() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        // Part of a mesh a fifth of a unit across.
        let points = vec![[2.0, 1.0, 0.0], [2.25, 1.0, 0.0]];
        session.frame_points = Some((points.clone(), 0.001));
        viewport.frame(&mut scene, &mut session).unwrap();
        assert!(session.frame_points.is_none(), "taken");
        assert_eq!(viewport.camera.target, [2.125, 1.0, 0.0]);
        let close = viewport.camera.distance;
        assert!(close > Camera::default().near_clip * 2.0);
        for point in &points {
            let p = viewport.view().project(*point).expect("in front");
            assert!(p.x > 0.0 && p.x < 640.0 && p.y > 0.0 && p.y < 360.0);
        }
        // Selected prims as near together stay half a unit across.
        viewport.camera.frame_points(&points);
        assert!(close < viewport.camera.distance * 0.5);
    }

    #[test]
    fn framing_everything_stands_outside_what_is_drawn() {
        // A mesh far larger than the spread of the controls inside it: the
        // camera frames the mesh, from outside it.
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        viewport.frame_selection(&mut scene, &session);
        let by_origins = viewport.camera.distance;
        let (lo, hi) = ([-300.0, -20.0, -500.0], [700.0, 900.0, 100.0]);
        scene.draw_box(lo, hi);
        viewport.frame_selection(&mut scene, &session);
        assert_eq!(viewport.camera.target, [200.0, 440.0, -200.0]);
        let half = math::length(math::sub(hi, lo)) * 0.5;
        assert!(viewport.camera.distance > half, "outside the box");
        assert!(viewport.camera.distance > by_origins * 10.0);
        // Every corner lands in the pane.
        viewport.frame(&mut scene, &mut session).unwrap();
        for corner in [lo, hi, [lo[0], hi[1], lo[2]], [hi[0], lo[1], hi[2]]] {
            let p = viewport.view().project(corner).expect("in front");
            assert!(p.x >= 0.0 && p.x <= 640.0 && p.y >= 0.0 && p.y <= 360.0);
        }
        // A newly opened stage is framed the same way.
        let mut fresh = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        fresh.frame_first_pose = true;
        let mut scene = NullScene::new();
        scene.draw_box(lo, hi);
        fresh.frame(&mut scene, &mut session).unwrap();
        assert_eq!(fresh.camera.target, [200.0, 440.0, -200.0]);
        // Where it is at rest is framed before that, and a hand on the
        // camera meanwhile keeps what it did.
        for steered in [false, true] {
            let mut fresh = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
            fresh.frame_first_pose = true;
            fresh.frame_ahead(([0.0; 3], [2.0; 3]));
            assert_eq!(fresh.camera.target, [1.0; 3]);
            fresh.camera.yaw += if steered { 30.0 } else { 0.0 };
            let mut scene = NullScene::new();
            scene.draw_box(lo, hi);
            fresh.frame(&mut scene, &mut session).unwrap();
            let kept = fresh.camera.target == [1.0; 3];
            assert_eq!(kept, steered);
        }
    }

    #[test]
    fn framing_one_control_keeps_its_surroundings_in_view() {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        viewport.frame(&mut scene, &mut session).unwrap();
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        // A rig in centimetres: the same control, a hundred times the size.
        let points: Vec<Vec3> = viewport
            .view()
            .world
            .values()
            .map(math::translation)
            .collect();
        viewport.camera.frame_points(&points);
        let whole = viewport.camera.distance;
        session.selection.apply(SelectMode::Replace, &[hand]);
        viewport.frame_selection(&mut scene, &session);
        let one = viewport.camera.distance;
        assert!(one <= whole, "a control frames closer than the rig");
        assert!(
            one > whole * 0.05,
            "but not inside it: {one} against {whole}"
        );
        let mut camera = viewport.camera;
        camera.frame_points_within(&[[0.0, 140.0, 0.0]], 20.0);
        assert!(camera.distance > 20.0);
        camera.frame_points_within(&[[0.0, 140.0, 0.0]], f64::NAN);
        assert!(camera.distance.is_finite());
    }

    #[test]
    fn pinch_dollies_the_camera() {
        let session = Session::new(Default::default());
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        let before = viewport.camera.distance;
        let pinch = Gesture::Navigate {
            center: Vec2::new(0.0, 0.0),
            pan: Vec2::default(),
            scale: 2.0,
            rotate: 0.0,
        };
        viewport.handle(&pinch, &session, &menu).unwrap();
        assert!((viewport.camera.distance - before / 2.0).abs() < 1e-9);
    }
}
