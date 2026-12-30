//! The renderer.
//!
//! [`Renderer`] is how the app draws: it binds the scene's path ids, takes
//! one [`PosePacket`] per generation, composites the overlay [`DrawList`]
//! and answers picks a frame later. The native renderer (feature `native`)
//! wraps `ovrigRender`, whose ovrtx backend writes poses into ovstage at the
//! packet's generation and whose Metal backend does the same on macOS.
//! [`NullRenderer`] keeps the same contract with no GPU, and draws its frame
//! on the CPU with [`raster`] so a window has something to show.

use ovrig_types::draw::DrawList;
use ovrig_types::{Camera, Error, Generation, Matrix4, PathId, PosePacket, Result, Status, Vec2};
pub use raster::solid::{Eye, Map, Paint, Skin, Solid};
pub use raster::Image;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

mod crew;
mod font_data;
pub mod raster;

#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub use native::NativeRenderer;

/// The system clipboard's text, for a tool's text editor. Tools reach the
/// window system through this crate.
pub mod clipboard {
    use std::sync::atomic::{AtomicBool, Ordering};

    static AWAY: AtomicBool = AtomicBool::new(false);

    /// From here on nothing of this program reads the clipboard or writes to
    /// it: a script leaves what the user has copied alone.
    pub fn keep_away() {
        AWAY.store(true, Ordering::Relaxed);
    }

    /// The text on the clipboard, when it holds some.
    pub fn read() -> Option<String> {
        if AWAY.load(Ordering::Relaxed) {
            return None;
        }
        ovrig_sys::clipboard::read()
    }

    /// Puts text on the clipboard. Returns whether it is there.
    pub fn write(text: &str) -> bool {
        if AWAY.load(Ordering::Relaxed) {
            return false;
        }
        ovrig_sys::clipboard::write(text)
    }
}

/// One attribute's value on its way to a renderer.
#[derive(Clone, Copy, Debug)]
pub struct ValueWrite<'a> {
    /// The prim, bound.
    pub prim: PathId,
    /// The attribute's name (`inputs:intensity`).
    pub name: &'a str,
    /// Its Sdf value type (`color3f`, `float[]`).
    pub type_name: &'a str,
    /// Its numbers, element after element; a quaternion's real part first.
    pub numbers: &'a [f64],
    /// Its text, for a token, a string or an asset path.
    pub texts: &'a [String],
}

/// Which backend draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// No GPU: keeps state, draws nothing.
    Null,
    /// NVIDIA ovrtx (RTX), Windows and Linux.
    Ovrtx,
    /// ovRig's own Metal renderer, macOS.
    Metal,
}

impl Backend {
    /// The default backend for this platform.
    pub fn platform_default() -> Backend {
        if cfg!(target_os = "macos") {
            Backend::Metal
        } else {
            Backend::Ovrtx
        }
    }
}

/// Real-time or progressive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Interactive frame rate.
    Interactive,
    /// Progressive path tracing, for look checks and playblasts.
    PathTraced,
}

/// One pick hit.
#[derive(Clone, Debug, PartialEq)]
pub struct PickHit {
    /// The prim under the pointer.
    pub prim_path: String,
    /// World position of the hit.
    pub world_position: [f64; 3],
}

/// A native window a renderer can present into. The handles are the raw
/// values `raw-window-handle` reports; the window must outlive the renderer's
/// presenter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWindow {
    /// A Win32 `HWND`, and the `HINSTANCE` that made it (0 when unknown).
    Win32 {
        /// The window.
        hwnd: isize,
        /// Its module.
        hinstance: isize,
    },
    /// An Xlib `Display *` and `Window`.
    Xlib {
        /// The connection.
        display: usize,
        /// The window id.
        window: u64,
    },
    /// An XCB connection and window id.
    Xcb {
        /// The connection.
        connection: usize,
        /// The window id.
        window: u32,
    },
    /// A Wayland `wl_display *` and `wl_surface *`.
    Wayland {
        /// The display.
        display: usize,
        /// The surface.
        surface: usize,
    },
    /// An AppKit `NSView *` (macOS).
    AppKit {
        /// The view.
        view: usize,
    },
}

/// The graphics API a presenter draws the window with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresentApi {
    /// D3D12 on Windows, Metal on macOS, Vulkan elsewhere.
    #[default]
    Auto,
    /// Direct3D 12 (Windows).
    D3D12,
    /// Vulkan (built with `OVRIG_WITH_VULKAN_PRESENTER`).
    Vulkan,
    /// Metal (macOS, the Metal backend).
    Metal,
}

/// How a renderer presents into a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentOptions {
    /// The graphics API.
    pub api: PresentApi,
    /// Wait for vertical blank.
    pub vsync: bool,
    /// Keep copying each frame to the CPU so [`Renderer::read_color`] still
    /// answers (headless saves, checks).
    pub keep_cpu_color: bool,
}

impl Default for PresentOptions {
    fn default() -> PresentOptions {
        PresentOptions {
            api: PresentApi::Auto,
            vsync: true,
            keep_cpu_color: false,
        }
    }
}

/// A pick request handed back by [`Renderer::enqueue_pick`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PickTicket(pub u32);

/// Where a renderer puts the onion skin's ghosts.
pub const GHOSTS_ROOT: &str = "/OvRig/Ghosts";
/// Where a renderer puts the weight heat mesh's layer; the mesh is `mesh`
/// under it.
pub const HEAT_ROOT: &str = "/OvRig/Heat";

/// The renderer interface.
pub trait Renderer {
    /// Which backend this is.
    fn backend(&self) -> Backend;
    /// The viewport size changed.
    fn resize(&mut self, width: u32, height: u32) -> Result<()>;
    /// How many pixels a point takes: the app lays everything out in
    /// points, and the scene, the overlay and the window's chrome are drawn
    /// that many times as large, so a display with dense pixels shows
    /// them at a size to read. 1 by default, and where a renderer cannot.
    fn set_ui_scale(&mut self, _scale: f32) -> Result<()> {
        Ok(())
    }
    /// What [`Renderer::set_ui_scale`] set.
    fn ui_scale(&self) -> f32 {
        1.0
    }
    /// Interactive or path traced.
    fn set_mode(&mut self, mode: Mode) -> Result<()>;
    /// The view.
    fn set_camera(&mut self, camera: &Camera) -> Result<()>;
    /// Binds scene path ids to prim paths before poses name them.
    fn bind_paths(&mut self, paths: &[(PathId, String)]) -> Result<()>;
    /// Publishes a generation's poses. Generations must increase.
    fn publish_pose(&mut self, packet: &PosePacket) -> Result<()>;
    /// The newest published generation.
    fn published_generation(&self) -> Option<Generation>;
    /// Whether [`Renderer::set_ghosts`] draws them.
    fn draws_ghosts(&self) -> bool {
        false
    }
    /// Replaces the onion skin's ghosts with a layer the scene wrote
    /// (`Scene::ghost_layer`), added at [`GHOSTS_ROOT`]; `None` removes
    /// them. A renderer that cannot draw ghosts accepts and ignores it, and
    /// [says so](Renderer::draws_ghosts).
    fn set_ghosts(&mut self, _layer: Option<&str>) -> Result<()> {
        Ok(())
    }
    /// Replaces the weight heat mesh with a layer the scene wrote
    /// (`Scene::heat_layer`), added at [`HEAT_ROOT`]; `None` removes it. A
    /// renderer that cannot draw it accepts and ignores it.
    fn set_heat(&mut self, _layer: Option<&str>) -> Result<()> {
        Ok(())
    }
    /// Sets the display colour of bound prims, a colour a point as r, g, b:
    /// the heat mesh's.
    fn write_colors(&mut self, _colors: &[(PathId, &[f32])]) -> Result<()> {
        Ok(())
    }
    /// Moves the points of bound prims outside a pose: the ghosts'.
    fn write_points(&mut self, _points: &[(PathId, &[f32])]) -> Result<()> {
        Ok(())
    }
    /// As [`Renderer::write_colors`] for one prim of which only the colours
    /// `changed` names are others than when it was last written. A renderer
    /// that cannot take a part of an array is given the whole.
    fn write_colors_at(&mut self, prim: PathId, colors: &[f32], changed: &[u32]) -> Result<()> {
        let _ = changed;
        self.write_colors(&[(prim, colors)])
    }
    /// As [`Renderer::write_points`] for one prim of which only the points
    /// `changed` names have moved since it was last written.
    fn write_points_at(&mut self, prim: PathId, points: &[f32], changed: &[u32]) -> Result<()> {
        let _ = changed;
        self.write_points(&[(prim, points)])
    }
    /// Places bound prims in the world outside a pose.
    fn write_xforms(&mut self, _xforms: &[(PathId, Matrix4)]) -> Result<()> {
        Ok(())
    }
    /// Shows attributes of bound prims at values the stage does not have: one
    /// under a hand, or an edit of a stage the renderer reads with a USD of
    /// its own. Authors nothing. Says of each whether it shows. Not to be
    /// called while another thread has the scene.
    fn write_values(&mut self, values: &[ValueWrite<'_>]) -> Result<Vec<bool>> {
        Ok(vec![false; values.len()])
    }
    /// A hand touches something. What the renderer does that nobody waits
    /// for stops at once, and may begin again when all is still.
    fn give_way(&mut self) {}
    /// Lets go of values [`Renderer::write_values`] holds over a stage the
    /// renderer shares with the app, which shows again.
    fn release_values(&mut self, _values: &[(PathId, &str)]) -> Result<()> {
        Ok(())
    }
    /// Whether the renderer draws only the meshes it is handed
    /// ([`Renderer::set_solids`]), having no stage to read them from.
    fn takes_solids(&self) -> bool {
        false
    }
    /// The meshes to draw from now on, for a renderer that
    /// [takes them](Renderer::takes_solids).
    fn set_solids(&mut self, _solids: &[Solid]) -> Result<()> {
        Ok(())
    }

    /// The world points of each mesh it was handed that way and draws, for
    /// a script to compare. Whoever keeps them has the next bend copy.
    fn solid_points(&self) -> Vec<Arc<Vec<f32>>> {
        Vec::new()
    }
    /// Moves some points of the `index`th mesh of [`Renderer::set_solids`]'
    /// last: `to` holds each one's place in the world. False when it has to
    /// be handed the meshes for that.
    fn bend_solid(&mut self, index: usize, points: &[u32], to: &[[f32; 3]]) -> Result<bool> {
        let _ = (index, points, to);
        Ok(false)
    }
    /// Colours some points of a mesh of [`Renderer::set_solids`]' last that
    /// has a colour a point, as [`Renderer::bend_solid`] moves them.
    fn tint_solid(&mut self, index: usize, points: &[u32], to: &[[f32; 3]]) -> Result<bool> {
        let _ = (index, points, to);
        Ok(false)
    }
    /// Authored prims changed; reload them.
    fn notify_edits(&mut self, prim_paths: &[String], structural: bool) -> Result<()>;
    /// Whether the renderer reads the stage with a USD of its own (ovrtx's
    /// ovstage), from the files on disk, so the edits the app holds in
    /// memory reach it only through [`Renderer::reload_stage`].
    fn reads_own_stage(&self) -> bool {
        false
    }
    /// Replaces what the renderer draws of the stage with `usda`, the app's
    /// stage flattened into one layer. For a renderer that
    /// [reads its own stage](Renderer::reads_own_stage); the others need no
    /// copy and refuse it with `Unavailable`.
    fn reload_stage(&mut self, _usda: &str) -> Result<()> {
        Err(Error::new(
            Status::Unavailable,
            "this renderer reads the app's stage",
        ))
    }
    /// The in-viewport UI for the next frame.
    fn set_overlay(&mut self, overlay: &DrawList) -> Result<()>;
    /// Selection outline group (0 clears).
    fn set_selection(&mut self, group: u32, prim_paths: &[String]) -> Result<()>;
    /// Queues a pick over a pixel rectangle for the next frame.
    fn enqueue_pick(&mut self, min: Vec2, max: Vec2) -> Result<PickTicket>;
    /// Hits for a ticket; `Status::Pending` until its frame is done.
    fn fetch_pick(&mut self, ticket: PickTicket) -> Result<Vec<PickHit>>;
    /// Renders and presents one frame.
    fn frame(&mut self) -> Result<()>;
    /// Copies the last frame into `image`, resizing it, for a host that
    /// presents the pixels itself. Backends that present to their own
    /// surface answer `Unavailable`.
    fn read_color(&mut self, image: &mut Image) -> Result<()> {
        let _ = image;
        Err(Error::new(
            Status::Unavailable,
            "this backend presents to its own surface",
        ))
    }
    /// [`Renderer::read_color`] into the rows of a window's image from `top`
    /// down, the frame's left edge at the window's; returns how many rows
    /// the frame has. `scratch` is an image to read into on the way, for a
    /// renderer that cannot draw straight into the window's.
    fn read_color_at(&mut self, window: &mut Image, top: u32, scratch: &mut Image) -> Result<u32> {
        self.read_color(scratch)?;
        raster::blit(window, scratch, 0, top);
        Ok(scratch.height)
    }
    /// Presents into `window` from now on, keeping each frame on the GPU.
    /// `Unavailable` when this renderer cannot; the host then presents
    /// [`Renderer::read_color`]'s pixels itself.
    fn attach_window(
        &mut self,
        window: NativeWindow,
        width: u32,
        height: u32,
        options: PresentOptions,
    ) -> Result<()> {
        let _ = (window, width, height, options);
        Err(Error::new(
            Status::Unavailable,
            "this renderer cannot present to a window",
        ))
    }
    /// Whether [`Renderer::attach_window`] succeeded.
    fn presents_window(&self) -> bool {
        false
    }
    /// The attached window's size changed.
    fn resize_window(&mut self, width: u32, height: u32) -> Result<()> {
        let _ = (width, height);
        Ok(())
    }
    /// Shows the newest frame with its top-left at `origin` in the window,
    /// under the overlay (clipped to the frame) and `chrome`, a list in
    /// window pixels drawn last. With `read_back`, keeps a copy of what was
    /// shown for [`Renderer::read_presented`].
    fn present_window(
        &mut self,
        origin: (u32, u32),
        chrome: &DrawList,
        read_back: bool,
    ) -> Result<()> {
        let _ = (origin, chrome, read_back);
        Err(Error::new(Status::Unavailable, "no window is attached"))
    }
    /// What it has shown so far, for a host that times its frames.
    fn shown(&self) -> Shown {
        Shown::default()
    }
    /// What the last [`Renderer::present_window`] with `read_back` showed.
    fn read_presented(&mut self, image: &mut Image) -> Result<()> {
        let _ = image;
        Err(Error::new(Status::Unavailable, "no window is attached"))
    }
}

/// What a renderer has shown since it was made ([`Renderer::shown`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// The time the host waited for its frames and presents, which is the
    /// renderer's own and none of the host's work.
    pub waited: std::time::Duration,
    /// How often what it was given to show was not what it showed: a pose,
    /// colours, a view, or the lists drawn over them.
    pub changes: u64,
}

/// A renderer with no GPU. It enforces the same contract as the native one
/// (bound ids, increasing generations, picks served a frame later) and
/// records what it was given, so tests can check the viewport's wiring.
#[derive(Debug, Default)]
pub struct NullRenderer {
    size: (u32, u32),
    camera: Camera,
    paths: HashMap<PathId, String>,
    generation: Option<Generation>,
    /// The last pose published.
    pub last_pose: Option<PosePacket>,
    /// The last overlay.
    pub last_overlay: DrawList,
    /// Selection groups.
    pub selection: BTreeMap<u32, Vec<String>>,
    /// Frames rendered.
    pub frames: u64,
    next_ticket: u32,
    queued: Vec<PickTicket>,
    served: Vec<PickTicket>,
    /// Hits every pick returns; tests set this to stand in for the scene.
    pub scripted_hits: Vec<PickHit>,
    /// Whether a heat layer is attached.
    pub heat: bool,
    /// The colours last written, and how many times colours, points and
    /// placements were written outside a pose.
    pub colors: Vec<f32>,
    /// Writes outside a pose: colours, points, placements.
    pub writes: (u64, u64, u64),
    /// How many writes, and moves of a mesh's points, were of a part of it.
    pub partial: u64,
    /// The numbers of each value held over the stage, by prim and name.
    pub values: BTreeMap<(PathId, String), Vec<f64>>,
    /// The meshes it draws.
    pub solids: raster::solid::Solids,
    /// The meshes on their grid, and what they were drawn from: the camera
    /// and [`raster::solid::Solids::changes`].
    stood: Image,
    stood_for: Option<(Camera, u64)>,
    /// The backdrop and the grid alone, for that camera: what a part of the
    /// picture is drawn over again when a mesh changes there.
    ground: std::sync::Arc<Image>,
    /// That picture being drawn well, when it was drawn quickly.
    rest: raster::rest::Rest,
    shown: Shown,
}

impl NullRenderer {
    /// A null renderer of the given size.
    pub fn new(width: u32, height: u32) -> NullRenderer {
        NullRenderer {
            size: (width, height),
            next_ticket: 1,
            ..NullRenderer::default()
        }
    }

    /// The viewport size.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

impl Renderer for NullRenderer {
    fn backend(&self) -> Backend {
        Backend::Null
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(Error::new(Status::InvalidArgument, "zero viewport size"));
        }
        self.size = (width, height);
        Ok(())
    }

    fn set_mode(&mut self, _mode: Mode) -> Result<()> {
        Ok(())
    }

    fn set_camera(&mut self, camera: &Camera) -> Result<()> {
        self.camera = *camera;
        Ok(())
    }

    fn bind_paths(&mut self, paths: &[(PathId, String)]) -> Result<()> {
        for (id, path) in paths {
            if !id.is_valid() || path.is_empty() {
                return Err(Error::new(
                    Status::InvalidArgument,
                    "invalid id or empty path",
                ));
            }
        }
        self.paths.extend(paths.iter().cloned());
        Ok(())
    }

    fn set_heat(&mut self, layer: Option<&str>) -> Result<()> {
        self.heat = layer.is_some();
        Ok(())
    }

    fn write_colors(&mut self, colors: &[(PathId, &[f32])]) -> Result<()> {
        self.colors = colors.first().map_or(Vec::new(), |(_, c)| c.to_vec());
        self.writes.0 += 1;
        Ok(())
    }

    fn write_points(&mut self, _points: &[(PathId, &[f32])]) -> Result<()> {
        self.writes.1 += 1;
        Ok(())
    }

    fn write_colors_at(&mut self, prim: PathId, colors: &[f32], changed: &[u32]) -> Result<()> {
        if self.colors.len() != colors.len() {
            return self.write_colors(&[(prim, colors)]);
        }
        for i in changed {
            let at = *i as usize * 3;
            self.colors[at..at + 3].copy_from_slice(&colors[at..at + 3]);
        }
        self.writes.0 += 1;
        self.partial += 1;
        Ok(())
    }

    fn write_xforms(&mut self, _xforms: &[(PathId, Matrix4)]) -> Result<()> {
        self.writes.2 += 1;
        Ok(())
    }

    fn write_values(&mut self, values: &[ValueWrite<'_>]) -> Result<Vec<bool>> {
        for value in values {
            let at = (value.prim, value.name.to_string());
            self.values.insert(at, value.numbers.to_vec());
        }
        Ok(vec![true; values.len()])
    }

    fn release_values(&mut self, values: &[(PathId, &str)]) -> Result<()> {
        for (prim, name) in values {
            self.values.remove(&(*prim, name.to_string()));
        }
        Ok(())
    }

    fn publish_pose(&mut self, packet: &PosePacket) -> Result<()> {
        if self.generation.is_some_and(|g| packet.generation <= g) {
            return Err(Error::new(
                Status::InvalidArgument,
                "generation did not increase",
            ));
        }
        let unbound = packet
            .xforms
            .iter()
            .map(|(id, _)| id)
            .chain(packet.points.iter().map(|(id, _)| id))
            .find(|id| !self.paths.contains_key(id));
        if let Some(id) = unbound {
            return Err(Error::new(
                Status::NotFound,
                format!("path id {} is not bound", id.0),
            ));
        }
        self.generation = Some(packet.generation);
        self.last_pose = Some(packet.clone());
        Ok(())
    }

    fn published_generation(&self) -> Option<Generation> {
        self.generation
    }

    fn takes_solids(&self) -> bool {
        true
    }

    fn set_solids(&mut self, solids: &[Solid]) -> Result<()> {
        self.solids.set(solids);
        Ok(())
    }

    fn solid_points(&self) -> Vec<Arc<Vec<f32>>> {
        self.solids.points()
    }

    fn bend_solid(&mut self, index: usize, points: &[u32], to: &[[f32; 3]]) -> Result<bool> {
        let bent = self.solids.bend(index, points, to);
        self.partial += u64::from(bent);
        Ok(bent)
    }

    fn tint_solid(&mut self, index: usize, points: &[u32], to: &[[f32; 3]]) -> Result<bool> {
        let tinted = self.solids.tint(index, points, to);
        self.partial += u64::from(tinted);
        Ok(tinted)
    }

    fn notify_edits(&mut self, _prim_paths: &[String], _structural: bool) -> Result<()> {
        Ok(())
    }

    fn set_overlay(&mut self, overlay: &DrawList) -> Result<()> {
        if self.last_overlay != *overlay {
            self.last_overlay.clone_from(overlay);
            self.shown.changes += 1;
        }
        Ok(())
    }

    fn set_selection(&mut self, group: u32, prim_paths: &[String]) -> Result<()> {
        if group == 0 {
            self.selection.clear();
        } else {
            self.selection.insert(group, prim_paths.to_vec());
        }
        Ok(())
    }

    fn enqueue_pick(&mut self, _min: Vec2, _max: Vec2) -> Result<PickTicket> {
        let ticket = PickTicket(self.next_ticket);
        self.next_ticket += 1;
        self.queued.push(ticket);
        Ok(ticket)
    }

    fn fetch_pick(&mut self, ticket: PickTicket) -> Result<Vec<PickHit>> {
        if self.queued.contains(&ticket) {
            return Err(Error::new(Status::Pending, "pick waits for a frame"));
        }
        match self.served.iter().position(|t| *t == ticket) {
            Some(index) => {
                self.served.remove(index);
                Ok(self.scripted_hits.clone())
            }
            None => Err(Error::new(
                Status::NotFound,
                "unknown or already fetched ticket",
            )),
        }
    }

    fn frame(&mut self) -> Result<()> {
        self.served.append(&mut self.queued);
        self.frames += 1;
        Ok(())
    }

    fn read_color(&mut self, image: &mut Image) -> Result<()> {
        self.stand();
        raster::scene_under(image, &mut self.stood, &self.last_overlay);
        Ok(())
    }

    fn read_color_at(&mut self, window: &mut Image, top: u32, scratch: &mut Image) -> Result<u32> {
        self.stand();
        if !raster::scene_under_at(window, top, &mut self.stood, &self.last_overlay) {
            raster::scene_under(scratch, &mut self.stood, &self.last_overlay);
            raster::blit(window, scratch, 0, top);
        }
        Ok(self.size.1)
    }

    fn shown(&self) -> Shown {
        self.shown
    }

    fn give_way(&mut self) {
        self.rest.give_way();
    }
}

impl NullRenderer {
    /// Brings the kept picture of the meshes on their grid up to the camera
    /// and the meshes.
    fn stand(&mut self) {
        let (width, height) = self.size;
        if self.stood.width != width || self.stood.height != height {
            self.stood.resize(width, height);
            self.stood_for = None;
            self.rest.drop_all();
        }
        // The meshes are most of the work, and most frames move only what is
        // laid over them.
        let shows = Some((self.camera, self.solids.changes()));
        if self.stood_for != shows {
            let since = std::time::Instant::now();
            let anew = self
                .stood_for
                .is_none_or(|(camera, _)| camera != self.camera);
            if anew {
                // One that is still being drawn from is let go of.
                if std::sync::Arc::get_mut(&mut self.ground).is_none() {
                    self.ground = Default::default();
                }
                let ground = std::sync::Arc::make_mut(&mut self.ground);
                ground.resize(width, height);
                raster::backdrop(ground);
                raster::grid(ground, &self.camera, 1.0, 20.0);
            }
            self.rest.drop_all();
            self.solids
                .renew(&mut self.stood, &self.ground, &self.camera, anew);
            self.rest.wait(self.solids.take_sight());
            self.stood_for = shows;
            self.shown.changes += 1;
            self.shown.waited += since.elapsed();
        } else {
            self.rest.step(&mut self.stood, &self.ground);
        }
    }
}

/// Opens a renderer: the native backend when the `native` feature is on and
/// the backend can run, otherwise the null renderer. Returns why the native
/// backend was not used, for the status HUD.
pub fn open(
    requested: Backend,
    width: u32,
    height: u32,
    root_layer: &str,
) -> (Box<dyn Renderer>, Option<String>) {
    if requested == Backend::Null {
        return (Box::new(NullRenderer::new(width, height)), None);
    }
    #[cfg(feature = "native")]
    {
        match NativeRenderer::create(requested, width, height, root_layer) {
            Ok(renderer) => (Box::new(renderer), None),
            Err(error) => (
                Box::new(NullRenderer::new(width, height)),
                Some(error.to_string()),
            ),
        }
    }
    #[cfg(not(feature = "native"))]
    {
        let _ = root_layer;
        (
            Box::new(NullRenderer::new(width, height)),
            Some(format!(
                "{requested:?} needs the `native` feature; using the null renderer"
            )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_types::IDENTITY;

    fn packet(generation: Generation, id: u64) -> PosePacket {
        PosePacket {
            generation,
            time: 1.0,
            xforms: vec![(PathId(id), IDENTITY)],
            points: Vec::new(),
            primvars: Vec::new(),
        }
    }

    #[test]
    fn the_picture_kept_between_frames_gives_way_when_the_view_or_a_mesh_moves() {
        let shown = |renderer: &mut NullRenderer| {
            let mut image = Image::default();
            renderer.read_color(&mut image).unwrap();
            image
        };
        let mut renderer = NullRenderer::new(96, 64);
        let camera = Camera {
            world_from_camera: ovrig_types::math::translate([0.0, 0.0, 5.0]),
            ..Camera::default()
        };
        let sheet = |x: f32| Solid {
            points: std::sync::Arc::new(vec![x, -1.0, 0.0, x + 1.0, -1.0, 0.0, x, 1.0, 0.0]),
            triangles: std::sync::Arc::new(vec![[0, 1, 2]]),
            colours: Default::default(),
            skin: None,
            eye: None,
        };
        renderer.set_camera(&camera).unwrap();
        let bare = shown(&mut renderer);
        renderer.set_solids(&[sheet(0.0)]).unwrap();
        let first = shown(&mut renderer);
        assert_ne!(first, bare);
        assert_eq!(shown(&mut renderer), first);
        renderer.set_solids(&[sheet(-1.0)]).unwrap();
        let moved = shown(&mut renderer);
        assert_ne!(moved, first);
        let back = ovrig_types::math::translate([0.5, 0.0, 6.0]);
        renderer
            .set_camera(&Camera {
                world_from_camera: back,
                ..camera
            })
            .unwrap();
        assert_ne!(shown(&mut renderer), moved);
        // A new size draws it anew, and what is laid over it never stays.
        renderer.set_camera(&camera).unwrap();
        renderer.resize(48, 32).unwrap();
        assert_eq!(shown(&mut renderer).width, 48);
        renderer.resize(96, 64).unwrap();
        renderer
            .set_overlay(&DrawList {
                dim_scene: 0.8,
                ..DrawList::default()
            })
            .unwrap();
        assert_ne!(shown(&mut renderer), moved);
        renderer.set_overlay(&DrawList::default()).unwrap();
        assert_eq!(shown(&mut renderer), moved);
    }

    #[test]
    fn contract_matches_the_native_renderer() {
        let mut r = NullRenderer::new(640, 360);
        assert_eq!(
            r.publish_pose(&packet(1, 5)).unwrap_err().status,
            Status::NotFound
        );
        r.bind_paths(&[(PathId(5), "/Rig/Root_ctl".into())])
            .unwrap();
        r.publish_pose(&packet(1, 5)).unwrap();
        assert_eq!(
            r.publish_pose(&packet(1, 5)).unwrap_err().status,
            Status::InvalidArgument
        );
        r.publish_pose(&packet(2, 5)).unwrap();
        assert_eq!(r.published_generation(), Some(2));
    }

    #[test]
    fn picks_are_served_a_frame_later_and_once() {
        let mut r = NullRenderer::new(640, 360);
        r.scripted_hits = vec![PickHit {
            prim_path: "/Rig/Root_ctl".into(),
            world_position: [0.0; 3],
        }];
        let ticket = r
            .enqueue_pick(Vec2::new(10.0, 10.0), Vec2::new(12.0, 12.0))
            .unwrap();
        assert_eq!(r.fetch_pick(ticket).unwrap_err().status, Status::Pending);
        r.frame().unwrap();
        assert_eq!(r.fetch_pick(ticket).unwrap().len(), 1);
        assert_eq!(r.fetch_pick(ticket).unwrap_err().status, Status::NotFound);
    }

    #[test]
    fn open_falls_back_to_null_without_native() {
        let (renderer, reason) = open(Backend::platform_default(), 320, 200, "shot.usda");
        if cfg!(feature = "native") {
            return;
        }
        assert_eq!(renderer.backend(), Backend::Null);
        assert!(reason.is_some());
    }

    #[test]
    fn null_renderer_reads_back_its_overlay() {
        let mut r = NullRenderer::new(64, 48);
        let mut overlay = DrawList::default();
        overlay.rect(
            ovrig_types::Rect::from_xywh(0.0, 0.0, 8.0, 8.0),
            0.0,
            ovrig_types::Rgba::new(1.0, 0.0, 0.0, 1.0),
            ovrig_types::Rgba::new(0.0, 0.0, 0.0, 0.0),
            0,
        );
        r.set_overlay(&overlay).unwrap();
        r.frame().unwrap();
        let mut image = Image::default();
        r.read_color(&mut image).unwrap();
        assert_eq!((image.width, image.height), (64, 48));
        assert_eq!(image.rgb(3, 3), [255, 0, 0]);
        r.resize(32, 16).unwrap();
        r.read_color(&mut image).unwrap();
        assert_eq!(image.pixels.len(), 32 * 16);
    }
}
