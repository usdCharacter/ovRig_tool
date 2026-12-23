//! Widgets.
//!
//! The handles a rig brings with it. A `RigExecWidget` on the stage says what
//! to draw, what it moves with, which avars it drives and which ops a drag
//! runs; a control with `RigExecWidgetAPI` applied gives its own guide shape
//! a drag. This tool draws them and turns drags on them into avar edits. It
//! reads the composed stage through [`Scene::widgets`] and nothing else, so
//! how a rig brought a widget, by payload, reference or in place, makes no
//! difference.
//!
//! What draws a widget is its kind ([`kinds`]) and what a drag does is its
//! callback's list of ops ([`ops`]). Both are registries of names: a name
//! that is not registered draws nothing, or leaves the widget undraggable,
//! and is said once in the viewport.
//!
//! A widget has a value of its own, on the range the rigger gives it, and is
//! never stored: it is worked out from where its avars are in their ranges
//! ([`kinds::level`]), so an avar keyed anywhere else moves the widget too.
//!
//! A tap on a widget selects its owner, the control above it, by the
//! picker's rules, and runs its `click` callback. A drag selects the owner,
//! previews through [`Scene::set_overrides`] and on release writes the avars
//! that changed as one undo step: keyed at the current time in Animate, the
//! rest value in Rig: Rig. Escape drops it.
//!
//! The gizmo is on the owner once it is selected, so its handles lie over
//! some widgets. A knob or a track there is still the widget's: it is small
//! and the gizmo's arrow has the rest of its length. A wire under a handle
//! gives way.
//!
//! Replaces: controlPicking (one fixed wire a control).

pub(crate) mod kinds;
pub(crate) mod ops;
mod wires;

use crate::avar::{takes_edits, tolerate_unavailable, write, write_time};
use crate::gizmo::wrap;
use crate::{picker, Tool, ToolContext, ToolInfo};
use kinds::{Handle, Laid, Place};
use ops::{Drive, Grabbed, Run};
use ovrig_core::{Command, SelectMode, Session, Transaction};
use ovrig_input::Gesture;
use ovrig_overlay::layers;
use ovrig_scene::Scene;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Channel, GuideLine, Matrix4, Modifiers, PathId, PointerDevice, Rect, Result, Vec2, Widget,
    WidgetCallback, WidgetSpace,
};
use ovrig_viewport::{ViewState, Viewport};
use std::collections::{HashMap, HashSet};
use wires::{Placed, Wires};

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "widgets",
    name: "Widgets",
    workspaces: &["animate", "rig.rig"],
    surface:
        "The handles a rig brings: wires, curves, dials, sliders and faders that drive its avars",
    milestone: 3,
    replaces: "controlPicking (one fixed wire a control)",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Widgets::default())
}

/// A widget with what the scene says of its avars.
struct Ready {
    widget: Widget,
    /// Its prim's name.
    name: String,
    /// Its avars' channels, in their order.
    channels: Vec<Channel>,
    /// Why it cannot be dragged, if it cannot.
    problem: Option<String>,
}

impl Ready {
    fn callback(&self, event: &str) -> Option<&WidgetCallback> {
        self.widget.callbacks.iter().find(|c| c.event == event)
    }

    /// The avars as they are now, previews included.
    fn drives(&self, scene: &dyn Scene) -> Vec<Drive> {
        let (low, high) = self.widget.range;
        let share = self.widget.rest.map(|rest| (rest - low) / (high - low));
        self.channels
            .iter()
            .enumerate()
            .map(|(i, channel)| {
                let range = self.widget.drive_ranges.get(i).copied();
                // Where the widget's default puts it, else its own.
                let rest = share.map_or(channel.fallback, |share| {
                    let (low, high) = range.unwrap_or((channel.minimum, channel.maximum));
                    low + share * (high - low)
                });
                Drive {
                    channel: channel.clone(),
                    start: current(scene, channel),
                    range,
                    rest,
                }
            })
            .collect()
    }

    /// Why a gesture on a handle does nothing, for one that ought to do
    /// something.
    fn refusal(&self, handle: &Handle, event: &str) -> Option<String> {
        let callback = self.callback(event)?;
        self.problem
            .clone()
            .or_else(|| ops::refusal(callback, handle))
    }
}

/// A drag under way.
struct Held {
    widget: Widget,
    name: String,
    index: usize,
    callback: WidgetCallback,
    handle: Handle,
    drives: Vec<Drive>,
    grabbed: Option<Grabbed>,
    turn: f64,
    from: Vec2,
    /// How far the handle's arm has turned since the press, and its angle at
    /// the last move.
    swept: f64,
    angle: f64,
    values: Vec<f64>,
}

/// A handle: its widget and its place in it.
type Which = (PathId, usize);

/// The tool's state.
#[derive(Default)]
pub struct Widgets {
    ready: Vec<Ready>,
    lines: Vec<GuideLine>,
    /// What the widgets were read for: the stage as edited, then the time.
    read: Option<(u64, u64)>,
    timed: Option<u64>,
    wires: Wires,
    laid: Vec<(usize, Laid)>,
    hover: Option<Which>,
    drag: Option<Held>,
    /// The axis the avar a dial turns with turns its source about, in the
    /// source's frame; `None` for one that does not turn it.
    axes: HashMap<PathId, Option<Vec3>>,
    /// What has been said of the widgets, each once.
    said: HashSet<String>,
}

/// The name of a prim: its last path element.
fn prim_name(scene: &dyn Scene, prim: PathId) -> String {
    let path = scene.path_text(prim).unwrap_or_default();
    path.rsplit('/').next().unwrap_or("widget").to_string()
}

fn active(session: &Session) -> bool {
    INFO.workspaces.contains(&session.workspace)
}

/// The channels of a widget's avars. The first that cannot be edited is why
/// the widget cannot be dragged.
fn channels(
    scene: &mut dyn Scene,
    widget: &Widget,
    known: &mut HashMap<String, Vec<Channel>>,
) -> std::result::Result<Vec<Channel>, String> {
    widget
        .drives
        .iter()
        .map(|drive| {
            let path = scene.path_text(*drive).unwrap_or_default();
            let prim = path.split('.').next().unwrap_or_default().to_string();
            let listed = known.entry(prim.clone()).or_insert_with(|| {
                scene
                    .path_id(&prim)
                    .map(|id| scene.channels(id))
                    .unwrap_or_default()
            });
            match listed.iter().find(|c| c.attribute == *drive) {
                Some(channel) if takes_edits(channel) => Ok(channel.clone()),
                Some(channel) if channel.driven => Err(format!("a mover writes {path}")),
                _ => Err(format!("{path} takes no edits")),
            }
        })
        .collect()
}

/// A prim's posed world frame: the one on screen, or the scene's.
fn frame(scene: &mut dyn Scene, view: &ViewState, prim: PathId) -> Option<Matrix4> {
    view.world
        .get(&prim)
        .copied()
        .or_else(|| scene.posed_world(prim))
}

/// An avar's value now, previews included, or its default when the scene has
/// none.
fn current(scene: &dyn Scene, channel: &Channel) -> f64 {
    scene
        .attribute_value(channel.attribute)
        .and_then(|v| v.first().copied())
        .unwrap_or(channel.fallback)
}

/// The world axis that a step up of an avar turns a prim about, by asking the
/// rig. `None` when it does not turn it. Drops any preview.
fn turning_axis(scene: &mut dyn Scene, prim: PathId, channel: &Channel) -> Option<Vec3> {
    let drive = channel.attribute;
    let value = current(scene, channel);
    let before = scene.posed_world(prim)?;
    scene.set_overrides(&[(drive, vec![value + 1.0])]).ok()?;
    let after = scene.posed_world(prim);
    scene.set_overrides(&[]).ok()?;
    let turned = math::mul(
        &math::inverse(&math::rotation_only(&before))?,
        &math::rotation_only(&after?),
    );
    let (axis, degrees) = crate::gizmo::axis_angle(&turned);
    (degrees > 1e-3).then_some(axis)
}

/// Which way a turn about a world axis goes on screen: 1 for
/// counter-clockwise, -1 for clockwise.
fn on_screen(axis: Option<Vec3>, view: &ViewState, at: Vec3) -> f64 {
    match axis {
        Some(axis) if math::dot(axis, crate::gizmo::toward_eye(view, at)) < 0.0 => -1.0,
        _ => 1.0,
    }
}

impl Widgets {
    /// Reads the widgets again when the stage or the time has changed.
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        let read = Some((session.structure_epoch, scene.authored()));
        let timed = Some(session.time().to_bits());
        if self.read == read && self.timed == timed {
            return;
        }
        let edited = self.read != read;
        self.read = read;
        self.timed = timed;
        let widgets = scene.widgets();
        self.lines = if widgets.is_empty() {
            Vec::new()
        } else {
            scene.widget_lines()
        };
        if !edited && widgets.len() == self.ready.len() {
            // Only the time moved: the colours and what shows.
            for (ready, widget) in self.ready.iter_mut().zip(widgets) {
                ready.widget = widget;
            }
            return;
        }
        self.axes.clear();
        let mut known = HashMap::new();
        self.ready = widgets
            .into_iter()
            .map(|widget| {
                let mut problem = (!widget.problem.is_empty()).then(|| widget.problem.clone());
                let channels = match channels(scene, &widget, &mut known) {
                    Ok(channels) => channels,
                    Err(why) => {
                        problem.get_or_insert(why);
                        Vec::new()
                    }
                };
                if kinds::find(&widget.kind).is_none() {
                    problem = Some(format!("no kind named {}", widget.kind));
                }
                Ready {
                    name: prim_name(scene, widget.prim),
                    widget,
                    channels,
                    problem,
                }
            })
            .collect();
    }

    /// Lays out every widget that shows, for the frame on screen.
    fn lay(&mut self, scene: &mut dyn Scene, session: &Session, view: &ViewState) {
        self.laid.clear();
        let mut frames: HashMap<PathId, Option<Matrix4>> = HashMap::new();
        let mut placed: Vec<Placed> = Vec::new();
        let shows = |w: &Widget| w.visible && !session.hidden.contains(&w.owner);
        // The wires of the guide kind, and the controls' own that have a
        // drag, each where its first source is.
        let own: HashSet<PathId> = self
            .ready
            .iter()
            .filter(|r| r.widget.own_guide)
            .map(|r| r.widget.prim)
            .collect();
        let guides = if own.is_empty() {
            Vec::new()
        } else {
            scene.guide_lines()
        };
        for line in self
            .lines
            .iter()
            .chain(guides.iter().filter(|l| own.contains(&l.control)))
        {
            let Some(ready) = self.ready.iter().find(|r| r.widget.prim == line.control) else {
                continue;
            };
            if !shows(&ready.widget) || line.points.len() < 2 {
                continue;
            }
            let source = ready.widget.sources[0];
            let at = *frames
                .entry(source)
                .or_insert_with(|| frame(scene, view, source));
            let Some(world) = at else {
                continue;
            };
            placed.push(Placed {
                key: line.control,
                colour: line.colour,
                points: line
                    .points
                    .iter()
                    .map(|p| math::transform_point(&world, *p))
                    .collect(),
            });
        }
        self.wires.project(scene, view, &placed);

        for index in 0..self.ready.len() {
            let ready = &self.ready[index];
            let widget = &ready.widget;
            let Some(kind) = kinds::find(&widget.kind) else {
                continue;
            };
            if !shows(widget) {
                continue;
            }
            let mut sources = Vec::with_capacity(widget.sources.len());
            if widget.space == WidgetSpace::Frame {
                for source in &widget.sources {
                    let at = *frames
                        .entry(*source)
                        .or_insert_with(|| frame(scene, view, *source));
                    sources.extend(at);
                }
                // One source with no pose would shift the rest along.
                if sources.len() != widget.sources.len() {
                    continue;
                }
            }
            let mut avars = ready.drives(scene);
            if avars.is_empty() {
                // Nothing to show a value of: a widget whose avars are not
                // there is still drawn, at the bottom of its track.
                avars = vec![Drive::default(); widget.drives.len().max(1)];
            }
            let drag = ready.callback("drag");
            let all: Vec<usize> = (0..avars.len()).collect();
            let turning = match drag {
                Some(drag) if !ops::turns(drag) => None,
                _ => ops::widest(&avars, &all),
            };
            let turn = match turning.and_then(|i| ready.channels.get(i)) {
                Some(channel) if widget.kind == "dial" => dial_turn(
                    &mut self.axes,
                    scene,
                    view,
                    widget,
                    channel,
                    sources.first(),
                ),
                _ => 1.0,
            };
            let place = Place {
                widget,
                view,
                frames: &sources,
                avars: &avars,
                level: kinds::level(&avars, &ops::weights(drag, &avars)),
                turning,
                wire: self.wires.drawn.iter().find(|w| w.key == widget.prim),
                turn,
            };
            if let Some(laid) = (kind.lay)(&place) {
                self.laid.push((index, laid));
            }
        }
    }

    /// The handle under a window pixel: the nearest, and of two as near the
    /// one drawn last.
    fn at(&self, position: Vec2) -> Option<(usize, usize)> {
        let mut best: Option<(f32, usize, usize)> = None;
        for (index, laid) in &self.laid {
            let key = self.ready[*index].widget.prim;
            let wire = self.wires.drawn.iter().find(|w| w.key == key);
            if let Some((handle, distance)) = kinds::hit(laid, wire, position) {
                if !matches!(best, Some((d, _, _)) if d < distance) {
                    best = Some((distance, *index, handle));
                }
            }
        }
        best.map(|(_, index, handle)| (index, handle))
    }

    fn handle(&self, index: usize, handle: usize) -> Option<&Handle> {
        let laid = &self.laid.iter().find(|(i, _)| *i == index)?.1;
        laid.handles.get(handle)
    }

    /// Says what is wrong with the widgets, each thing once.
    fn report(&mut self, session: &mut Session) {
        if session.said.is_some() {
            return;
        }
        for (index, ready) in self.ready.iter().enumerate() {
            let handle = self.handle(index, 0);
            let wrong = ready
                .problem
                .clone()
                .or_else(|| {
                    let handle = handle?;
                    ["drag", "click"]
                        .iter()
                        .find_map(|event| ready.refusal(handle, event))
                })
                .or_else(|| ready.widget.callbacks.iter().find_map(ops::stray_setting));
            if let Some(wrong) = wrong {
                let text = format!("{}: {wrong}", ready.name);
                if self.said.insert(text.clone()) {
                    session.said = Some(text);
                    return;
                }
            }
        }
    }

    fn begin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        (index, at): (usize, usize),
        position: Vec2,
    ) -> Result<bool> {
        let (Some(handle), Some(ready)) = (self.handle(index, at).cloned(), self.ready.get(index))
        else {
            return Ok(false);
        };
        let Some(callback) = ready.callback("drag").cloned() else {
            return Ok(false);
        };
        if let Some(why) = ready.refusal(&handle, "drag") {
            ctx.session.said = Some(format!("{}: {why}", ready.name));
            return Ok(false);
        }
        let widget = ready.widget.clone();
        let drives = ready.drives(ctx.scene);
        let source = handle.source.and_then(|s| widget.sources.get(s)).copied();
        let mut turn = 1.0;
        let mut grabbed = None;
        match callback.ops[0].as_str() {
            "grabPoint" => {
                let Some((source, world)) =
                    source.zip(self.held_point(ctx, index, &handle, position))
                else {
                    return Ok(false);
                };
                grabbed = Grabbed::new(ctx.scene, ctx.view, source, world, drives.len());
                if grabbed.is_none() {
                    return Ok(false);
                }
            }
            "angleDelta" => {
                turn = match (source, ops::widest(&drives, &handle.drives)) {
                    (Some(source), Some(widest)) => {
                        let axis = turning_axis(ctx.scene, source, &drives[widest].channel);
                        let origin = frame(ctx.scene, ctx.view, source)
                            .map(|m| math::translation(&m))
                            .unwrap_or_default();
                        on_screen(axis, ctx.view, origin)
                    }
                    // A dial on screen goes up clockwise.
                    _ => -1.0,
                };
            }
            _ => {}
        }
        if !ctx.session.selection.items().contains(&widget.owner) {
            ctx.session
                .selection
                .apply(SelectMode::Replace, &[widget.owner]);
        }
        let values = drives.iter().map(|d| d.start).collect();
        let still = Vec2::new(0.0, 0.0);
        self.drag = Some(Held {
            name: ready_name(&self.ready, index),
            swept: 0.0,
            angle: handle.arm.map_or(0.0, |arm| arm.angle(still)),
            widget,
            index: at,
            callback,
            handle,
            drives,
            grabbed,
            turn,
            from: position,
            values,
        });
        Ok(true)
    }

    /// The world point a drag takes hold of: the place on the wire under the
    /// pointer, or the handle's own.
    fn held_point(
        &self,
        ctx: &mut ToolContext<'_>,
        index: usize,
        handle: &Handle,
        position: Vec2,
    ) -> Option<Vec3> {
        let widget = &self.ready[index].widget;
        if handle.reach == kinds::Reach::Wire {
            let wire = self.wires.drawn.iter().find(|w| w.key == widget.prim)?;
            return wire.under(position).map(|(_, world)| world);
        }
        let source = *widget.sources.get(handle.source?)?;
        let frame = frame(ctx.scene, ctx.view, source)?;
        Some(math::transform_point(&frame, widget.offset))
    }

    /// Runs the drag's callback for the pointer at `position` and shows what
    /// it gives.
    fn preview(&mut self, ctx: &mut ToolContext<'_>, position: Vec2) -> Result<()> {
        let Some(held) = self.drag.as_mut() else {
            return Ok(());
        };
        if let Some(arm) = held.handle.arm {
            let by = Vec2::new(position.x - held.from.x, position.y - held.from.y);
            let angle = arm.angle(by);
            held.swept += wrap(angle - held.angle);
            held.angle = angle;
        }
        held.values = Run {
            scene: &mut *ctx.scene,
            view: ctx.view,
            drives: &held.drives,
            handle: &held.handle,
            from: held.from,
            to: position,
            swept: held.swept,
            turn: held.turn,
            grabbed: held.grabbed.as_mut(),
            change: Vec::new(),
            travel: None,
        }
        .values(&held.callback);
        let changed: Vec<(PathId, Vec<f64>)> = moved(&held.drives, &held.values)
            .map(|(id, value)| (id, vec![value]))
            .collect();
        tolerate_unavailable(ctx.scene.set_overrides(&changed))
    }

    fn commit(&mut self, ctx: &mut ToolContext<'_>, position: Vec2) -> Result<()> {
        self.preview(ctx, position)?;
        let Some(held) = self.drag.take() else {
            return Ok(());
        };
        let time = write_time(ctx.session);
        let commands: Vec<Command> = moved(&held.drives, &held.values)
            .map(|(attribute, value)| Command::SetValues {
                attribute,
                time,
                values: vec![value],
            })
            .collect();
        if commands.is_empty() {
            return tolerate_unavailable(ctx.scene.set_overrides(&[]));
        }
        // The preview stays up until the stage holds what it shows.
        let label = label(ctx.scene, &held.widget, &held.name);
        ctx.session.commit(Transaction { label, commands }, true);
        Ok(())
    }

    /// Selects a widget's owner and runs its `click` callback.
    fn click(
        &mut self,
        ctx: &mut ToolContext<'_>,
        (index, at): (usize, usize),
        position: Vec2,
        device: PointerDevice,
        modifiers: Modifiers,
    ) -> Result<bool> {
        let Some(handle) = self.handle(index, at).cloned() else {
            return Ok(false);
        };
        let ready = &self.ready[index];
        let callback = ready.callback("click").cloned();
        if callback.is_none() && ready.widget.own_guide {
            // The control's own wire, which the control wires select by.
            return Ok(false);
        }
        let owner = ready.widget.owner;
        let mode = picker::select_mode(device, modifiers);
        ctx.session.selection.apply(mode, &[owner]);
        if mode != SelectMode::Remove && ctx.session.selection.items().contains(&owner) {
            let _ = crate::ikfk::present(ctx.scene, ctx.session, &[owner]);
        }
        let Some(callback) = callback.filter(|_| mode == SelectMode::Replace) else {
            return Ok(true);
        };
        if let Some(why) = ready.refusal(&handle, "click") {
            ctx.session.said = Some(format!("{}: {why}", ready.name));
            return Ok(true);
        }
        let drives = ready.drives(ctx.scene);
        let values = Run {
            scene: &mut *ctx.scene,
            view: ctx.view,
            drives: &drives,
            handle: &handle,
            from: position,
            to: position,
            swept: 0.0,
            turn: 1.0,
            grabbed: None,
            change: Vec::new(),
            travel: None,
        }
        .values(&callback);
        let values: Vec<(PathId, f64)> = moved(&drives, &values).collect();
        let label = label(ctx.scene, &ready.widget, &ready.name);
        write(ctx.scene, ctx.session, &values, label)?;
        Ok(true)
    }
}

fn ready_name(ready: &[Ready], index: usize) -> String {
    ready.get(index).map(|r| r.name.clone()).unwrap_or_default()
}

/// The undo label of an edit through a widget: `Ring2 on Tail`.
fn label(scene: &dyn Scene, widget: &Widget, name: &str) -> String {
    if widget.own_guide {
        format!("Drag {name}")
    } else {
        format!("{name} on {}", prim_name(scene, widget.owner))
    }
}

/// The avars a run changed, with their new values.
fn moved<'a>(drives: &'a [Drive], values: &'a [f64]) -> impl Iterator<Item = (PathId, f64)> + 'a {
    drives
        .iter()
        .zip(values)
        .map(|(drive, value)| (drive, drive.channel.coerce(*value)))
        .filter(|(drive, value)| (value - drive.start).abs() > 1e-9)
        .map(|(drive, value)| (drive.channel.attribute, value))
}

/// Which way a dial in a frame turns on screen. The axis is asked of the rig
/// once, when nothing is being previewed, and kept in the source's frame.
fn dial_turn(
    axes: &mut HashMap<PathId, Option<Vec3>>,
    scene: &mut dyn Scene,
    view: &ViewState,
    widget: &Widget,
    channel: &Channel,
    frame: Option<&Matrix4>,
) -> f64 {
    let (Some(frame), Some(source)) = (frame, widget.sources.first()) else {
        return 1.0;
    };
    let turned = math::rotation_only(frame);
    if !axes.contains_key(&widget.prim) && !scene.overriding() {
        let axis = turning_axis(scene, *source, channel).and_then(|axis| {
            math::inverse(&turned).map(|inverse| math::transform_vector(&inverse, axis))
        });
        axes.insert(widget.prim, axis);
    }
    let axis = axes.get(&widget.prim).copied().flatten();
    on_screen(
        axis.map(|a| math::transform_vector(&turned, a)),
        view,
        math::translation(frame),
    )
}

/// The control a tap at a window pixel would select through a widget: its
/// owner. None outside the tool's workspaces or away from every widget.
pub fn control_at(
    scene: &mut dyn Scene,
    session: &Session,
    view: &ViewState,
    position: Vec2,
) -> Option<PathId> {
    if !active(session) {
        return None;
    }
    let mut widgets = Widgets::default();
    widgets.refresh(scene, session);
    widgets.lay(scene, session, view);
    widgets
        .at(position)
        .map(|(index, _)| widgets.ready[index].widget.owner)
}

impl Tool for Widgets {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if !active(ctx.session) {
            return Ok(false);
        }
        match gesture {
            Gesture::Hover { position, .. } => {
                self.hover = self
                    .at(*position)
                    .map(|(index, handle)| (self.ready[index].widget.prim, handle));
                Ok(false)
            }
            Gesture::Tap {
                device,
                position,
                modifiers,
            } if !ctx.session.playing => {
                self.refresh(ctx.scene, ctx.session);
                self.lay(ctx.scene, ctx.session, ctx.view);
                match self.at(*position) {
                    Some(at) => self.click(ctx, at, *position, *device, *modifiers),
                    None => Ok(false),
                }
            }
            Gesture::DragBegin { point, .. } if !ctx.session.playing => {
                self.refresh(ctx.scene, ctx.session);
                self.lay(ctx.scene, ctx.session, ctx.view);
                let Some(at) = self.at(point.position) else {
                    return Ok(false);
                };
                let wire = self
                    .handle(at.0, at.1)
                    .is_some_and(|h| h.reach == kinds::Reach::Wire);
                if wire && ctx.session.over_handle {
                    return Ok(false);
                }
                if !self.begin(ctx, at, point.position)? {
                    return Ok(false);
                }
                self.preview(ctx, point.position)?;
                Ok(true)
            }
            Gesture::Drag { point, .. } if self.drag.is_some() => {
                self.preview(ctx, point.position)?;
                Ok(true)
            }
            Gesture::DragEnd { point, .. } if self.drag.is_some() => {
                self.commit(ctx, point.position)?;
                Ok(true)
            }
            Gesture::Cancel if self.drag.take().is_some() => {
                tolerate_unavailable(ctx.scene.set_overrides(&[]))?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !active(ctx.session) {
            self.laid.clear();
            self.wires.drawn.clear();
            return Ok(());
        }
        self.refresh(ctx.scene, ctx.session);
        self.lay(ctx.scene, ctx.session, ctx.view);
        self.report(ctx.session);
        let selected = ctx.session.selection.items();
        for (index, laid) in &self.laid {
            let widget = &self.ready[*index].widget;
            let wire = self.wires.drawn.iter().find(|w| w.key == widget.prim);
            for handle in &laid.handles {
                viewport.tap_claims.push(match handle.reach {
                    kinds::Reach::Knob(r) => {
                        Rect::from_xywh(handle.at.x - r, handle.at.y - r, r * 2.0, r * 2.0)
                    }
                    kinds::Reach::Box(area) => area,
                    kinds::Reach::Wire => match wire {
                        Some(wire) => wire.claim(),
                        None => continue,
                    },
                });
            }
            let lit = match (&self.drag, self.hover) {
                (Some(held), _) => (held.widget.prim == widget.prim).then_some(held.index),
                (None, Some((prim, handle))) => (prim == widget.prim).then_some(handle),
                _ => None,
            };
            let list = &mut viewport.editor_overlay;
            kinds::draw(
                list,
                laid,
                widget.colour,
                lit,
                selected.contains(&widget.owner),
                layers::HANDLES,
            );
            // The control's own wire is drawn with the others; the light on
            // it is this tool's.
            if let Some(wire) = wire.filter(|_| widget.own_guide && lit.is_some()) {
                let (width, colour) = wires::style(wire.colour, true);
                for (a, b) in &wire.segments {
                    list.polyline(&[*a, *b], width, colour, layers::HANDLES);
                }
            }
        }
        Ok(())
    }

    /// `Ring2` is the middle of a widget's wire, or its first handle;
    /// `Curve:1` its second handle, or that segment of a wire.
    fn target(&mut self, _pane: Rect, what: &str) -> Option<Vec2> {
        let (name, place) = match what.split_once(':') {
            Some((name, place)) => (name, Some(place.parse::<usize>().ok()?)),
            None => (what, None),
        };
        let (index, laid) = self
            .laid
            .iter()
            .find(|(i, _)| self.ready[*i].name == name)?;
        let key = self.ready[*index].widget.prim;
        match self.wires.drawn.iter().find(|w| w.key == key) {
            Some(wire) => {
                let place = place.unwrap_or(wire.segments.len() / 2);
                let (a, b) = wire.segments.get(place)?;
                Some(Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5))
            }
            None => laid.handles.get(place.unwrap_or(0)).map(|h| h.at),
        }
    }

    fn describe(&self) -> Option<String> {
        let name = |which: &Which| {
            self.ready
                .iter()
                .find(|r| r.widget.prim == which.0)
                .map_or_else(|| "off".to_string(), |r| format!("{}:{}", r.name, which.1))
        };
        let held = self.drag.as_ref().map(|d| (d.widget.prim, d.index));
        Some(format!(
            "widgets={} shown={} problems={} hover={} drag={}",
            self.ready.len(),
            self.laid.len(),
            self.ready.iter().filter(|r| r.problem.is_some()).count(),
            self.hover.as_ref().map_or("off".to_string(), name),
            held.as_ref().map_or("off".to_string(), name),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_input::StrokePoint;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Buttons, Rgba};
    use ovrig_viewport::OrbitCamera;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
        tool: Widgets,
        control: PathId,
        prims: u32,
    }

    /// The null scene's first control seen from in front, with no widget.
    fn rig() -> Rig {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        let control = scene.guide_lines()[0].control;
        let at = math::translation(&scene.control_frame(control).unwrap().world);
        let camera = OrbitCamera {
            target: at,
            yaw: 0.0,
            pitch: 20.0,
            distance: 30.0,
            ..OrbitCamera::default()
        };
        let view = ViewState {
            camera: camera.camera(),
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            ..ViewState::default()
        };
        Rig {
            scene,
            session,
            view,
            tool: Widgets::default(),
            control,
            prims: 0,
        }
    }

    impl Rig {
        fn avar(&mut self, name: &str) -> PathId {
            let path = self.scene.path_text(self.control).unwrap();
            self.scene.path_id(&format!("{path}.{name}")).unwrap()
        }

        fn value(&mut self, name: &str) -> f64 {
            let id = self.avar(name);
            self.scene
                .attribute_value(id)
                .and_then(|v| v.first().copied())
                .unwrap_or(0.0)
        }

        /// Puts a widget on the control, with its callback's ops.
        fn add(&mut self, kind: &str, avars: &[&str], event: &str, ops: &[&str]) -> PathId {
            self.prims += 1;
            let path = self.scene.path_text(self.control).unwrap();
            let prim = self
                .scene
                .path_id(&format!("{path}/{kind}{}", self.prims))
                .unwrap();
            let drives = avars.iter().map(|a| self.avar(a)).collect();
            self.scene.widgets.push(Widget {
                prim,
                owner: self.control,
                kind: kind.to_string(),
                space: match kind {
                    "slider" | "faders" => WidgetSpace::Screen,
                    _ => WidgetSpace::Frame,
                },
                sources: vec![self.control],
                drives,
                callbacks: vec![WidgetCallback {
                    event: event.to_string(),
                    ops: ops.iter().map(|o| o.to_string()).collect(),
                    ..WidgetCallback::default()
                }],
                ..Widget::default()
            });
            if kind == "guide" {
                self.scene.widget_lines.push(GuideLine {
                    control: prim,
                    colour: Rgba::new(1.0, 1.0, 1.0, 1.0),
                    // In front of the demo character, which hides what is
                    // inside it.
                    points: vec![[-3.0, 0.0, 6.0], [3.0, 0.0, 6.0]],
                });
            }
            prim
        }

        fn gesture(&mut self, gesture: Gesture) -> bool {
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            };
            self.tool.on_gesture(&mut ctx, &gesture).unwrap()
        }

        fn draw(&mut self) -> Viewport {
            let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            };
            self.tool.draw(&mut ctx, &mut viewport).unwrap();
            viewport
        }

        fn target(&mut self, what: &str) -> Vec2 {
            let pane = self.view.rect;
            self.tool.target(pane, what).unwrap()
        }

        fn press(&mut self, at: Vec2) -> bool {
            self.gesture(Gesture::DragBegin {
                device: PointerDevice::Mouse,
                point: point(at),
                modifiers: Modifiers::default(),
                buttons: Buttons::default(),
            })
        }

        fn drag(&mut self, to: Vec2) -> bool {
            let gesture = Gesture::Drag {
                device: PointerDevice::Mouse,
                point: point(to),
            };
            self.gesture(gesture)
        }

        fn release(&mut self, at: Vec2) -> bool {
            let gesture = Gesture::DragEnd {
                device: PointerDevice::Mouse,
                point: point(at),
            };
            self.gesture(gesture)
        }

        fn tap(&mut self, at: Vec2) -> bool {
            self.gesture(Gesture::Tap {
                device: PointerDevice::Mouse,
                position: at,
                modifiers: Modifiers::default(),
            })
        }
    }

    fn point(position: Vec2) -> StrokePoint {
        StrokePoint {
            position,
            pressure: 1.0,
            tilt: Vec2::new(0.0, 0.0),
            contact_size: 0.0,
            time: 0.0,
        }
    }

    fn off(a: Vec2, dx: f32, dy: f32) -> Vec2 {
        Vec2::new(a.x + dx, a.y + dy)
    }

    #[test]
    fn a_grabbed_wire_stays_under_the_pointer_and_lands_as_one_edit() {
        let mut r = rig();
        r.add("guide", &["avars:tx", "avars:ty"], "drag", &["grabPoint"]);
        r.draw();
        let from = r.target("guide1");
        assert!(r.press(from));
        assert_eq!(r.session.selection.items(), [r.control], "it selects");
        for (dx, dy) in [(10.0, -5.0), (60.0, -40.0), (-90.0, 70.0)] {
            assert!(r.drag(off(from, dx, dy)));
            r.draw();
            let held = r.target("guide1");
            let miss = (held.x - from.x - dx).hypot(held.y - from.y - dy);
            assert!(miss < 0.5, "the wire is {miss} px from the pointer");
        }
        assert!(r.session.outbox.is_empty(), "a drag only previews");
        assert!(r.release(off(from, -90.0, 70.0)));
        let commit = &r.session.outbox[0];
        assert!(commit.release && r.session.outbox.len() == 1);
        assert_eq!(commit.transaction.commands.len(), 2);
        assert!(commit.transaction.label.starts_with("guide1 on "));
    }

    #[test]
    fn a_turned_wire_follows_the_pointer_round() {
        let mut r = rig();
        r.add("guide", &["avars:rz"], "drag", &["grabPoint"]);
        r.draw();
        // The right end of the wire, which rises as rz grows.
        let at = {
            let wire = &r.tool.wires.drawn[0].segments[0];
            off(wire.1, -1.0, 0.0)
        };
        assert!(r.press(at));
        assert!(r.drag(off(at, -4.0, -30.0)));
        assert!(r.value("avars:rz") > 5.0, "{}", r.value("avars:rz"));
        assert!(r.gesture(Gesture::Cancel));
        assert_eq!(r.value("avars:rz"), 0.0, "Escape drops the preview");
        assert!(r.session.outbox.is_empty());
    }

    #[test]
    fn a_dial_follows_the_pointer_from_either_side() {
        for (yaw, sign) in [(0.0, 1.0), (180.0, -1.0)] {
            let mut r = rig();
            let at = math::translation(&r.scene.control_frame(r.control).unwrap().world);
            r.view.camera = OrbitCamera {
                target: at,
                yaw,
                pitch: 0.0,
                distance: 30.0,
                ..OrbitCamera::default()
            }
            .camera();
            r.add("dial", &["avars:rz"], "drag", &["angleDelta"]);
            r.draw();
            let knob = r.target("dial1");
            let centre = r.view.project(at).unwrap();
            assert!(r.press(knob));
            // A quarter turn to the left.
            let radius = centre.y - knob.y;
            assert!(r.drag(Vec2::new(centre.x - radius, centre.y)));
            let turned = r.value("avars:rz");
            assert!((turned - 90.0 * sign).abs() < 1.0, "{yaw}: {turned}");
            r.draw();
            let now = r.target("dial1");
            assert!(
                (now.x - centre.x + radius).abs() < 1.0 && (now.y - centre.y).abs() < 1.0,
                "{yaw}: the knob is where the pointer is"
            );
        }
    }

    #[test]
    fn a_dial_goes_on_past_half_a_turn() {
        let mut r = rig();
        r.add("dial", &["avars:rz"], "drag", &["angleDelta"]);
        r.draw();
        let at = math::translation(&r.scene.control_frame(r.control).unwrap().world);
        let centre = r.view.project(at).unwrap();
        let knob = r.target("dial1");
        assert!(r.press(knob));
        for tenths in 1..=25 {
            let (sin, cos) = (tenths as f32 * 0.1 * std::f32::consts::PI).sin_cos();
            assert!(r.drag(off(centre, -100.0 * sin, -100.0 * cos)));
        }
        let turned = r.value("avars:rz");
        assert!((turned.abs() - 450.0).abs() < 2.0, "{turned}");
    }

    /// Three avars on one widget, with the rigger's ranges and default.
    fn ranged(kind: &str, ops: &[&str]) -> Rig {
        let mut r = rig();
        r.add(kind, &AVARS, "drag", ops);
        let widget = &mut r.scene.widgets[0];
        widget.drive_ranges = vec![(-25.0, 25.0), (60.0, -20.0), (0.0, 90.0)];
        widget.range = (0.0, 1.0);
        widget.rest = Some(0.5);
        widget.space = WidgetSpace::Screen;
        r
    }

    const AVARS: [&str; 3] = ["avars:rx", "avars:ry", "avars:rz"];

    fn near(r: &mut Rig, want: [f64; 3]) {
        let got = AVARS.map(|a| r.value(a));
        let miss = got.iter().zip(want).map(|(g, w)| (g - w).abs());
        assert!(miss.fold(0.0, f64::max) < 1e-3, "{got:?} is not {want:?}");
    }

    fn set(r: &mut Rig, values: [f64; 3]) {
        let edits: Vec<(PathId, f64)> = AVARS
            .iter()
            .zip(values)
            .map(|(a, v)| (r.avar(a), v))
            .collect();
        assert!(write(&mut r.scene, &mut r.session, &edits, "Set".into()).unwrap());
    }

    #[test]
    fn a_slider_takes_each_avar_over_the_range_it_is_given() {
        let mut r = ranged("slider", &["slideDelta", "clamp"]);
        set(&mut r, [0.0, 20.0, 45.0]);
        r.draw();
        let from = r.target("slider1");
        let Some(kinds::Track::Line(low, high)) = r.tool.laid[0].1.handles[0].track else {
            panic!("a slider has a straight track");
        };
        assert_eq!(from.x, (low.x + high.x) * 0.5, "at its default, half way");
        let quarter = (high.x - low.x) * 0.25;
        assert!(r.press(from) && r.drag(off(from, quarter, 0.0)));
        near(&mut r, [12.5, 0.0, 67.5]);
        r.draw();
        assert!((r.target("slider1").x - from.x - quarter).abs() < 0.1);
        assert!(r.drag(off(from, 4000.0, 0.0)));
        near(&mut r, [25.0, -20.0, 90.0]);
        assert!(r.drag(off(from, -4000.0, 0.0)));
        near(&mut r, [-25.0, 60.0, 0.0]);
    }

    #[test]
    fn a_slider_keeps_what_one_avar_was_given_of_its_own() {
        let mut r = ranged("slider", &["slideDelta", "clamp"]);
        // The first avar was posed by hand, a fifth of its range on.
        set(&mut r, [10.0, 20.0, 45.0]);
        r.draw();
        let from = r.target("slider1");
        let Some(kinds::Track::Line(low, high)) = r.tool.laid[0].1.handles[0].track else {
            panic!("a slider has a straight track");
        };
        let long = high.x - low.x;
        let along = (from.x - low.x) / long;
        assert!((along - 0.5 - 0.2 / 3.0).abs() < 1e-3, "{along}");
        assert!(r.press(from) && r.drag(off(from, long * 0.1, 0.0)));
        near(&mut r, [15.0, 12.0, 54.0]);
        // A press alone does not make them agree.
        assert!(r.drag(from));
        near(&mut r, [10.0, 20.0, 45.0]);
    }

    #[test]
    fn a_click_resets_to_the_widgets_default() {
        let mut r = ranged("slider", &["slideDelta"]);
        r.scene.widgets[0].callbacks[0].event = "click".to_string();
        r.scene.widgets[0].callbacks[0].ops = vec!["reset".to_string()];
        set(&mut r, [10.0, -20.0, 80.0]);
        r.draw();
        let at = r.target("slider1");
        assert!(r.tap(at));
        near(&mut r, [0.0, 20.0, 45.0]);
    }

    #[test]
    fn a_dial_goes_degree_for_degree_or_by_its_range() {
        // Turned by an angle: the widest avar takes all of it.
        let mut r = ranged("dial", &["angleDelta", "clamp"]);
        set(&mut r, [0.0, 20.0, 45.0]);
        r.draw();
        let arm = |r: &Rig| r.tool.laid[0].1.handles[0].arm.unwrap();
        let turned = |a: kinds::Arm, degrees: f64| {
            let angle = (a.angle(Vec2::new(0.0, 0.0)) + degrees).to_radians();
            let radius = (a.end.x - a.pivot.x).hypot(a.end.y - a.pivot.y);
            off(
                a.pivot,
                radius * angle.cos() as f32,
                -radius * angle.sin() as f32,
            )
        };
        let a = arm(&r);
        // 45 degrees clockwise of straight up.
        assert!((a.angle(Vec2::new(0.0, 0.0)) - 45.0).abs() < 0.1);
        assert!(r.press(a.end) && r.drag(turned(a, -18.0)));
        near(&mut r, [10.0, 4.0, 63.0]);
        // By its range: a knob, three quarters of a turn from end to end.
        let mut r = ranged("dial", &["slideDelta", "clamp"]);
        set(&mut r, [0.0, 20.0, 45.0]);
        r.draw();
        let a = arm(&r);
        assert!((a.angle(Vec2::new(0.0, 0.0)) - 90.0).abs() < 0.1);
        assert!(r.press(a.end) && r.drag(turned(a, -67.5)));
        near(&mut r, [12.5, 0.0, 67.5]);
        // Round past the end it stays there, and comes back the same way.
        for degrees in [-130.0, -200.0, -260.0] {
            assert!(r.drag(turned(a, degrees)));
        }
        near(&mut r, [25.0, -20.0, 90.0]);
        r.draw();
        let end = arm(&r).angle(Vec2::new(0.0, 0.0));
        assert!((end + 45.0).abs() < 0.1, "{end}");
    }

    #[test]
    fn a_press_and_release_in_place_is_no_edit() {
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta", "clamp"]);
        r.draw();
        let at = r.target("slider1");
        assert!(r.press(at) && r.release(at));
        assert!(r.session.outbox.is_empty());
    }

    #[test]
    fn a_tap_selects_the_owner_and_runs_the_click() {
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta"]);
        r.add("guide", &["avars:rz"], "click", &["reset"]);
        let rz = r.avar("avars:rz");
        r.draw();
        let slider = r.target("slider1");
        assert!(r.tap(slider));
        assert_eq!(r.session.selection.items(), [r.control]);
        assert!(write(&mut r.scene, &mut r.session, &[(rz, 30.0)], "Set".into()).unwrap());
        r.draw();
        let wire = r.target("guide2");
        assert!(r.tap(wire));
        assert_eq!(r.value("avars:rz"), 0.0);
        assert!(!r.tap(Vec2::new(5.0, 5.0)), "off every widget");
    }

    #[test]
    fn a_wire_gives_way_to_the_gizmo_and_a_knob_does_not() {
        let mut r = rig();
        r.add("guide", &["avars:tx"], "drag", &["grabPoint"]);
        r.add("slider", &["avars:rz"], "drag", &["slideDelta"]);
        r.draw();
        let (wire, knob) = (r.target("guide1"), r.target("slider2"));
        r.session.over_handle = true;
        assert!(!r.press(wire));
        assert!(r.press(knob));
    }

    #[test]
    fn a_control_with_the_api_drags_by_its_own_guide() {
        let mut r = rig();
        r.add("guide", &["avars:tx", "avars:ty"], "drag", &["grabPoint"]);
        r.scene.widget_lines.clear();
        let control = r.control;
        let widget = &mut r.scene.widgets[0];
        widget.prim = control;
        widget.own_guide = true;
        r.draw();
        let name = prim_name(&r.scene, control);
        let at = r.target(&format!("{name}:4"));
        assert!(!r.tap(at), "a tap is the control wires'");
        assert!(r.press(at) && r.drag(off(at, 25.0, 0.0)));
        assert!(r.value("avars:tx") > 0.0);
    }

    #[test]
    fn a_widget_that_cannot_be_dragged_is_drawn_and_says_why_once() {
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta", "wobble"]);
        let viewport = r.draw();
        assert!(!viewport.editor_overlay.prims.is_empty(), "it is drawn");
        assert_eq!(
            r.session.said.take().as_deref(),
            Some("slider1: no op named wobble")
        );
        r.draw();
        assert_eq!(r.session.said, None, "said once");
        let at = r.target("slider1");
        assert!(!r.press(at));
        assert!(r.session.said.is_some(), "and again when it is tried");
        assert_eq!(r.value("avars:rz"), 0.0);
    }

    #[test]
    fn a_widget_whose_avar_is_not_there_is_still_drawn() {
        for kind in ["slider", "faders", "dial", "curve"] {
            let mut r = rig();
            r.add(kind, &["avars:nowhere"], "drag", &["slideDelta"]);
            assert!(!r.draw().editor_overlay.prims.is_empty(), "{kind}");
            let said = r.session.said.take().unwrap();
            assert!(said.ends_with("avars:nowhere takes no edits"), "{said}");
            let at = r.target(&format!("{kind}1"));
            assert!(!r.press(at), "{kind}");
        }
    }

    #[test]
    fn an_unknown_kind_and_the_stages_own_problem_are_said() {
        let mut r = rig();
        r.add("hologram", &["avars:rz"], "drag", &["slideDelta"]);
        r.draw();
        assert_eq!(
            r.session.said.take().as_deref(),
            Some("hologram1: no kind named hologram")
        );
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta"]);
        r.scene.widgets[0].problem = "/Rig/A.avars:x is not an avar".to_string();
        r.draw();
        assert_eq!(
            r.session.said.take().as_deref(),
            Some("slider1: /Rig/A.avars:x is not an avar")
        );
    }

    #[test]
    fn hidden_owners_and_other_workspaces_show_no_widget_and_playback_holds_them() {
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta"]);
        r.draw();
        assert_eq!(r.tool.laid.len(), 1);
        let at = r.target("slider1");
        r.session.hidden.insert(r.control);
        r.draw();
        assert!(r.tool.laid.is_empty());
        r.session.hidden.clear();
        r.session.playing = true;
        r.draw();
        assert_eq!(r.tool.laid.len(), 1, "drawn as it plays");
        assert!(!r.press(at) && !r.tap(at));
        r.session.playing = false;
        r.session.workspace = "rig.graph";
        r.draw();
        assert!(r.tool.laid.is_empty() && !r.press(at));
    }

    #[test]
    fn the_menus_control_is_the_widgets_owner() {
        let mut r = rig();
        r.add("slider", &["avars:rz"], "drag", &["slideDelta"]);
        r.draw();
        let at = r.target("slider1");
        let found = control_at(&mut r.scene, &r.session, &r.view, at);
        assert_eq!(found, Some(r.control));
        let far = Vec2::new(5.0, 5.0);
        assert_eq!(control_at(&mut r.scene, &r.session, &r.view, far), None);
    }
}
