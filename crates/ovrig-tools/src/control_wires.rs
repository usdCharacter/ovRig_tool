//! Control Wires.
//!
//! Draws each control's wire guide in the viewport of every workspace, and
//! selects a control by clicking its wire. The guides are scene data read through
//! [`Scene::guide_lines`]: each line is in its control's local frame and is
//! placed with the control's posed world matrix, so wires follow the pose.
//!
//! A tap within [`PICK_RADIUS`] pixels of a wire selects that control by
//! the picker's rules (Shift toggles, Ctrl or the eraser removes); when
//! several wires are that close the nearest wins. A tap that misses every
//! wire is left to the tools after this one. Selected controls are drawn
//! wider and brighter. Hidden controls draw nothing and cannot be picked, and
//! while Shape Studio has a brush in hand only the selected ones are there.
//!
//! The character occludes the wires: a segment whose middle is behind a
//! touch mesh ([`Scene::touch_occluded`]) is neither drawn nor picked. A
//! rig with no touch meshes shows every wire. While a drag or the time moves
//! the character this is asked now and then ([`EVERY`]) and as soon as it
//! holds still: the meshes have to be made ready for rays in each new pose,
//! which takes most of the frame the hand is waiting for.
//!
//! Replaces: controlPicking (wire controls).

use crate::{picker, Tool, ToolContext, ToolInfo};
use ovrig_core::{CoverAsk, SelectMode, Session};
use ovrig_input::Gesture;
use ovrig_overlay::layers;
use ovrig_scene::Scene;
use ovrig_types::{math, GuideLine, Matrix4, PathId, Rect, Result, Rgba, Vec2};
use ovrig_viewport::{ViewState, Viewport};

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "control_wires",
    name: "Control Wires",
    workspaces: &["animate", "rig.prim_layer", "rig.rig", "rig.graph"],
    surface: "Draws the controls' wire guides and selects a control by clicking its wire",
    milestone: 3,
    replaces: "controlPicking",
};

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(ControlWires::default())
}

/// How far from a wire a tap still picks it, in pixels.
pub const PICK_RADIUS: f32 = 6.0;

/// Width of a wire, in pixels.
pub const WIDTH: f32 = 1.5;

/// Width of a selected control's wire, in pixels.
pub const SELECTED_WIDTH: f32 = 3.0;

/// Whether the wires are on: in the workspaces the tool belongs to.
fn active(session: &Session) -> bool {
    INFO.workspaces.contains(&session.workspace)
}

/// A wire as last drawn: window-pixel segments of one control.
#[derive(Clone, Debug)]
struct Drawn {
    control: PathId,
    colour: Rgba,
    segments: Vec<(Vec2, Vec2)>,
    bounds: Rect,
}

/// The tool's state.
#[derive(Default)]
pub struct ControlWires {
    lines: Vec<GuideLine>,
    stamp: Option<(u64, u64, u64)>,
    drawn: Vec<Drawn>,
    picked: Option<PathId>,
    occlusion: Occlusion,
    /// The time of the last frame, bit for bit.
    time: u64,
    /// Where the wires were placed last, as one number, for the log.
    placed: u64,
    /// Which pose of a lent drag the answer in use is of.
    taken: Option<u64>,
    /// Whether the answer taken last was of the pose then on show.
    of_this: bool,
    /// Where the eye was in the last frame.
    eye: math::Vec3,
}

/// Whether each frame says on stderr where the wires are and which of them
/// are hidden (`OVRIG_WIRE_LOG`), to hold two runs against each other.
fn wire_log() -> bool {
    static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LOG.get_or_init(|| std::env::var_os("OVRIG_WIRE_LOG").is_some())
}

/// How many frames of a moving character go by one answer.
const EVERY: u32 = 24;

/// Over how many frames all are asked for again while only the camera moves:
/// the rays for a character's wires take 5 ms and more, a good part of a
/// frame.
const TURNS: usize = 8;

/// Whether the eye went so far in one frame, a new view and not a turned one,
/// that the older answers say little of what it sees: more than a quarter of
/// the way to the middle of the points.
fn jumped(from: math::Vec3, to: math::Vec3, points: &[math::Vec3]) -> bool {
    let sum = points.iter().fold([0.0; 3], |sum, p| math::add(sum, *p));
    let middle = math::scaled(sum, 1.0 / points.len().max(1) as f64);
    let far = |a: math::Vec3, b: math::Vec3| math::length(math::sub(a, b));
    far(from, to) * 4.0 > far(to, middle)
}

/// Which segment middles the character hides.
#[derive(Default)]
struct Occlusion {
    hidden: Vec<bool>,
    /// What they were all worked out for, when they were.
    key: Option<u64>,
    /// What it would be for as of the last frame.
    last: u64,
    /// The frames that went by without asking.
    old: u32,
    /// The pose and the places the answers are of, from whichever eye.
    placed: Option<u64>,
    /// While only the eye moves: what was asked for last, from where on the
    /// next are asked, and how many were for this very eye.
    sweep: (u64, usize, usize),
}

impl Occlusion {
    /// Brings the answers up to an eye that moved over a pose that did not:
    /// some in each frame, and none left out once the eye holds still.
    /// Returns false, having done nothing, where the answers are not of
    /// `placed`, the pose and the places.
    fn turn(
        &mut self,
        key: u64,
        placed: u64,
        middles: &[math::Vec3],
        ask: impl FnOnce(&[math::Vec3]) -> Vec<bool>,
    ) -> bool {
        if self.placed != Some(placed) || self.hidden.len() != middles.len() {
            return false;
        }
        self.last = key;
        if self.key == Some(key) || middles.is_empty() {
            return true;
        }
        let (of, from, done) = self.sweep;
        let from = if from < middles.len() { from } else { 0 };
        let done = if of == key { done } else { 0 };
        let to = (from + middles.len().div_ceil(TURNS)).min(middles.len());
        let said = ask(&middles[from..to]);
        self.hidden[from..to].copy_from_slice(&said);
        let done = done + to - from;
        self.key = (done >= middles.len()).then_some(key);
        self.sweep = (key, to, done);
        true
    }

    /// Brings the answers up to `middles`, which `key` stands for. While they
    /// move (`rolling`) the older answers do for a while; those that hold
    /// still are asked for, once, and again while `ask` has no answer yet.
    /// A scene that is `away` with an edit casts
    /// no rays, and says that nothing is hidden: the older answers do until
    /// it is back, and what it says meanwhile is not kept as the answer.
    fn renew(
        &mut self,
        key: u64,
        middles: &[math::Vec3],
        rolling: bool,
        away: bool,
        ask: impl FnOnce(&[math::Vec3]) -> Option<Vec<bool>>,
    ) {
        let still = std::mem::replace(&mut self.last, key) == key;
        if self.key == Some(key) {
            return;
        }
        if away {
            // An edit can change the skin where no control moves: all are
            // asked again when the scene is back.
            self.placed = None;
            if self.hidden.len() != middles.len() {
                if let Some(hidden) = ask(middles) {
                    self.hidden = hidden;
                }
            }
            self.key = None;
            return;
        }
        self.old += 1;
        if rolling && !still && self.old < EVERY && self.hidden.len() == middles.len() {
            self.key = None;
            return;
        }
        // A scene that is lent answers with a pose to come: the older
        // answers do until then, and it is asked again.
        self.key = None;
        if let Some(hidden) = ask(middles) {
            self.hidden = hidden;
            self.key = Some(key);
            self.old = 0;
        }
    }
}

/// Identifies the published pose: the rays are cast against meshes that
/// move with it. A scene that is back from being away while the camera moved
/// counts as another, so what a turned view hides is asked again.
pub(crate) fn pose_stamp(view: &ViewState) -> u64 {
    use std::hash::{Hash, Hasher};
    let looks = view.looks.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    view.world.iter().fold(looks, |sum, (prim, matrix)| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        prim.hash(&mut hasher);
        for c in matrix {
            c.to_bits().hash(&mut hasher);
        }
        sum.wrapping_add(hasher.finish())
    })
}

/// Identifies an eye, a set of world points and a pose, so the rays are
/// cast again only when one of them changes.
fn occlusion_key(eye: math::Vec3, points: &[math::Vec3], pose: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pose.hash(&mut hasher);
    for v in std::iter::once(&eye).chain(points) {
        for c in v {
            c.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Distance from a point to a segment, in pixels.
fn distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (x, y) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
    (x * x + y * y).sqrt()
}

impl ControlWires {
    /// Reads the guides again when the rig or the time has changed.
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        // A wire's colour and how faint it is can follow a value, an IK/FK
        // switch's say, so an edit that changes no structure is one too.
        let stamp = (
            session.structure_epoch,
            session.time().to_bits(),
            session.history.changes(),
        );
        if self.stamp != Some(stamp) {
            self.lines = scene.guide_lines();
            self.stamp = Some(stamp);
        }
    }

    /// Whether a control's wire is out of the way: a brush is in hand, whose
    /// surface the wires would cover, and the control is not one the user has
    /// selected to pose with it.
    fn aside(session: &Session, control: PathId) -> bool {
        session.mesh_panel == crate::studio::INFO.id
            && !session.selection.items().contains(&control)
    }

    /// Projects every wire with the posed world matrices, leaving out the
    /// segments the character hides.
    ///
    /// Returns what to ask a lent scene, when its answer is wanted and not
    /// there: the thread that has the scene casts the rays for a pose it
    /// makes, as this thread would have for the same pose.
    fn project(
        &mut self,
        scene: &mut dyn Scene,
        session: &Session,
        view: &ViewState,
    ) -> Option<CoverAsk> {
        self.drawn.clear();
        let mut worlds: Vec<(PathId, Option<Matrix4>)> = Vec::new();
        let mut placed: Vec<(usize, Vec<math::Vec3>)> = Vec::new();
        let mut middles: Vec<math::Vec3> = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            if session.hidden.contains(&line.control)
                || line.points.len() < 2
                || ControlWires::aside(session, line.control)
            {
                continue;
            }
            let world = match worlds.iter().find(|(c, _)| *c == line.control) {
                Some((_, w)) => *w,
                None => {
                    let w = view
                        .world
                        .get(&line.control)
                        .copied()
                        .or_else(|| scene.control_frame(line.control).ok().map(|f| f.world));
                    worlds.push((line.control, w));
                    w
                }
            };
            let Some(world) = world else {
                continue;
            };
            let points: Vec<math::Vec3> = line
                .points
                .iter()
                .map(|p| math::transform_point(&world, *p))
                .collect();
            middles.extend(
                points
                    .windows(2)
                    .map(|w| math::scaled(math::add(w[0], w[1]), 0.5)),
            );
            placed.push((index, points));
        }
        let eye = view.eye();
        let from = std::mem::replace(&mut self.eye, eye);
        let key = occlusion_key(eye, &middles, pose_stamp(view));
        self.placed = occlusion_key(eye, &middles, 0);
        // The frame that ends a drag asks for all: what it is told stands
        // until the edit has landed.
        let time = session.time().to_bits();
        let runs = std::mem::replace(&mut self.time, time) != time;
        let lent = session.lent;
        let held = scene.overriding() && (lent || !session.unsettled());
        // A run that holds every pose against another asks at every pose.
        let rolling = (held || runs || session.playing) && !ovrig_core::wires_every();
        let mut wanted = false;
        if lent {
            // Held still, the answer is of the pose on show. On the move
            // one of a pose since the last does, as an older one does for
            // a drag that is not lent.
            let exact = self.occlusion.last == key || ovrig_core::wires_every();
            let taken = self.taken;
            let cover = session.cover.as_ref().filter(|cover| {
                let of = match exact {
                    true => cover.number == view.pose_of,
                    // MSRV 1.75: no Option::is_none_or.
                    false => !taken.is_some_and(|taken| cover.number <= taken),
                };
                of && cover.eye == eye && cover.hidden.len() == middles.len()
            });
            let mut took = None;
            self.occlusion.renew(key, &middles, rolling, false, |_| {
                wanted = cover.is_none();
                took = cover.map(|cover| cover.number);
                cover.map(|cover| cover.hidden.clone())
            });
            self.taken = took.or(self.taken);
            self.of_this = took.is_some_and(|number| number == view.pose_of);
        } else {
            self.taken = None;
            self.of_this = true;
            // The camera alone moves: no edit is on its way and no drag, run
            // or playback has the character move.
            let placed = occlusion_key([0.0; 3], &middles, pose_stamp(view));
            let turns = !rolling
                && !session.landing
                && !ovrig_core::wires_every()
                && !jumped(from, eye, &middles)
                && self.occlusion.turn(key, placed, &middles, |points| {
                    scene.touch_occluded(eye, points)
                });
            if !turns {
                self.occlusion
                    .renew(key, &middles, rolling, session.landing, |points| {
                        Some(scene.touch_occluded(eye, points))
                    });
                self.occlusion.placed = (self.occlusion.key == Some(key)).then_some(placed);
            }
        }
        let ask = wanted.then(|| CoverAsk {
            eye,
            lines: placed
                .iter()
                .map(|(index, _)| {
                    let line = &self.lines[*index];
                    (line.control, line.points.clone())
                })
                .collect(),
        });
        let covered = &self.occlusion.hidden[..];

        let projector = view.projector();
        let offset = view.rect.min;
        let at = |s: [f64; 2]| Vec2::new(s[0] as f32 + offset.x, s[1] as f32 + offset.y);
        let mut next = 0;
        for (index, points) in &placed {
            let line = &self.lines[*index];
            let first = next;
            next += points.len() - 1;
            let segments: Vec<(Vec2, Vec2)> = points
                .windows(2)
                .enumerate()
                .filter(|(i, _)| !covered.get(first + i).copied().unwrap_or(false))
                .filter_map(|(_, w)| projector.segment(w[0], w[1]))
                .map(|(a, b)| (at(a), at(b)))
                .collect();
            let Some(start) = segments.first() else {
                continue;
            };
            let mut bounds = Rect {
                min: start.0,
                max: start.0,
            };
            for (a, b) in &segments {
                for p in [a, b] {
                    bounds.min = Vec2::new(bounds.min.x.min(p.x), bounds.min.y.min(p.y));
                    bounds.max = Vec2::new(bounds.max.x.max(p.x), bounds.max.y.max(p.y));
                }
            }
            match self.drawn.last_mut() {
                Some(d) if d.control == line.control => {
                    d.segments.extend(segments);
                    d.bounds = Rect {
                        min: Vec2::new(
                            d.bounds.min.x.min(bounds.min.x),
                            d.bounds.min.y.min(bounds.min.y),
                        ),
                        max: Vec2::new(
                            d.bounds.max.x.max(bounds.max.x),
                            d.bounds.max.y.max(bounds.max.y),
                        ),
                    };
                }
                _ => self.drawn.push(Drawn {
                    control: line.control,
                    colour: line.colour,
                    segments,
                    bounds,
                }),
            }
        }
        ask
    }

    /// The control whose wire is nearest a window pixel, within the pick
    /// radius.
    fn control_at(&self, position: Vec2) -> Option<PathId> {
        let mut best: Option<(f32, PathId)> = None;
        for wire in &self.drawn {
            let near = wire.bounds.min.x - PICK_RADIUS <= position.x
                && position.x <= wire.bounds.max.x + PICK_RADIUS
                && wire.bounds.min.y - PICK_RADIUS <= position.y
                && position.y <= wire.bounds.max.y + PICK_RADIUS;
            if !near {
                continue;
            }
            for (a, b) in &wire.segments {
                let d = distance(position, *a, *b);
                if d <= PICK_RADIUS && !matches!(best, Some((e, _)) if e <= d) {
                    best = Some((d, wire.control));
                }
            }
        }
        best.map(|(_, control)| control)
    }
}

/// The control whose wire a tap at a window pixel would select; none
/// outside the tool's workspaces or away from every wire.
pub fn control_at(
    scene: &mut dyn Scene,
    session: &Session,
    view: &ViewState,
    position: Vec2,
) -> Option<PathId> {
    if !active(session) {
        return None;
    }
    let mut wires = ControlWires::default();
    wires.refresh(scene, session);
    let _ = wires.project(scene, session, view);
    wires.control_at(position)
}

impl Tool for ControlWires {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn on_gesture(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> Result<bool> {
        if let Gesture::Hover { position, .. } = gesture {
            // By the wires as last drawn: what a press here would take.
            let on = active(ctx.session) && !ctx.session.playing;
            ctx.session.over_wire = on.then(|| self.control_at(*position)).flatten();
            return Ok(false);
        }
        if !active(ctx.session) || ctx.session.playing {
            return Ok(false);
        }
        let Gesture::Tap {
            device,
            position,
            modifiers,
        } = gesture
        else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        let _ = self.project(ctx.scene, ctx.session, ctx.view);
        let Some(control) = self.control_at(*position) else {
            return Ok(false);
        };
        let mode = picker::select_mode(*device, *modifiers);
        ctx.session.selection.apply(mode, &[control]);
        self.picked = Some(control);
        if mode != SelectMode::Remove && ctx.session.selection.items().contains(&control) {
            let _ = crate::ikfk::present(ctx.scene, ctx.session, &[control]);
        }
        Ok(true)
    }

    /// A pick can switch a limb, which a rig that is being compiled holds up.
    fn not_yet(&mut self, ctx: &mut ToolContext<'_>, gesture: &Gesture) -> bool {
        let Gesture::Tap { position, .. } = gesture else {
            return false;
        };
        if !ctx.scene.compiling() || !active(ctx.session) || ctx.session.playing {
            return false;
        }
        let _ = self.project(ctx.scene, ctx.session, ctx.view);
        self.control_at(*position).is_some()
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        if !active(ctx.session) {
            self.drawn.clear();
            return Ok(());
        }
        self.refresh(ctx.scene, ctx.session);
        if let Some(ask) = self.project(ctx.scene, ctx.session, ctx.view) {
            ctx.session.cover_ask = Some(ask);
        }
        if wire_log() && ctx.scene.overriding() {
            let hidden = &self.occlusion.hidden;
            let bits = hidden.iter().fold(0u64, |sum, h| {
                sum.wrapping_mul(0x0000_0100_0000_01B3) ^ u64::from(*h)
            });
            eprintln!(
                "ovrig: wires of pose {}: placed {:016x}, hidden {} of {} ({bits:016x}){}",
                ctx.view.pose_of,
                self.placed,
                hidden.iter().filter(|h| **h).count(),
                hidden.len(),
                if self.occlusion.key.is_some() && self.of_this {
                    ", asked of this pose"
                } else {
                    ""
                }
            );
        }
        let selected = ctx.session.selection.items();
        for wire in &self.drawn {
            let pad = Vec2::new(PICK_RADIUS, PICK_RADIUS);
            viewport.tap_claims.push(Rect {
                min: Vec2::new(wire.bounds.min.x - pad.x, wire.bounds.min.y - pad.y),
                max: Vec2::new(wire.bounds.max.x + pad.x, wire.bounds.max.y + pad.y),
            });
            // The wire a press would take is lit as a chosen one is.
            let chosen =
                selected.contains(&wire.control) || ctx.session.over_wire == Some(wire.control);
            let (width, colour) = if chosen {
                let c = wire.colour;
                let lift = |v: f32| v + (1.0 - v) * 0.5;
                (
                    SELECTED_WIDTH,
                    Rgba::new(lift(c.r), lift(c.g), lift(c.b), 1.0),
                )
            } else {
                (WIDTH, wire.colour)
            };
            for (a, b) in &wire.segments {
                viewport
                    .editor_overlay
                    .polyline(&[*a, *b], width, colour, layers::HANDLES);
            }
        }
        Ok(())
    }

    fn describe(&self) -> Option<String> {
        let covered = self.occlusion.hidden.iter().filter(|h| **h).count();
        let faint = self.drawn.iter().filter(|w| w.colour.a < 1.0).count();
        let mut text = format!("wires={} covered={covered} faint={faint}", self.drawn.len());
        if let Some(picked) = self.picked {
            text.push_str(&format!(" picked={}", picked.0));
        }
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{Modifiers, PointerDevice};
    use ovrig_viewport::OrbitCamera;

    struct Rig {
        scene: NullScene,
        session: Session,
        view: ViewState,
    }

    fn rig() -> Rig {
        let mut scene = NullScene::new();
        let mut session = Session::new(scene.time_range());
        session.workspace = "animate";
        let points: Vec<math::Vec3> = scene
            .guide_lines()
            .iter()
            .filter_map(|l| scene.control_frame(l.control).ok())
            .map(|f| math::translation(&f.world))
            .collect();
        let mut camera = OrbitCamera::default();
        camera.frame_points(&points);
        let view = ViewState {
            camera: camera.camera(),
            rect: Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
            ..ViewState::default()
        };
        Rig {
            scene,
            session,
            view,
        }
    }

    fn ctx(r: &mut Rig) -> ToolContext<'_> {
        ToolContext {
            session: &mut r.session,
            scene: &mut r.scene,
            view: &r.view,
        }
    }

    fn tap(position: Vec2, modifiers: Modifiers) -> Gesture {
        Gesture::Tap {
            device: PointerDevice::Mouse,
            position,
            modifiers,
        }
    }

    /// A window pixel on the first drawn segment of a control's wire.
    fn on_wire(tool: &ControlWires, control: PathId) -> Vec2 {
        let wire = tool.drawn.iter().find(|w| w.control == control).unwrap();
        let (a, b) = wire.segments[0];
        Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
    }

    #[test]
    fn what_a_scene_that_is_away_says_is_not_kept() {
        let middles: Vec<math::Vec3> = (0..20).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        let mut occlusion = Occlusion::default();
        // Whether it asks, and how many are hidden then. Away, none are.
        let renew = |o: &mut Occlusion, key, away: bool| {
            let mut asked = false;
            o.renew(key, &middles, false, away, |points| {
                asked = true;
                Some(points.iter().map(|p| !away && p[0] >= 15.0).collect())
            });
            (asked, o.hidden.iter().filter(|h| **h).count())
        };
        assert_eq!(renew(&mut occlusion, 1, false), (true, 5));
        // An undo lands: its pose is shown while the scene is still away.
        assert_eq!(renew(&mut occlusion, 2, true), (false, 5), "the older do");
        assert_eq!(renew(&mut occlusion, 2, true), (false, 5));
        assert_eq!(
            renew(&mut occlusion, 2, false),
            (true, 5),
            "asked once back"
        );
        assert_eq!(renew(&mut occlusion, 2, false), (false, 5));
        // With none of that size to go by it shows all, and asks again.
        let mut fresh = Occlusion::default();
        assert_eq!(renew(&mut fresh, 1, true), (true, 0));
        assert_eq!(renew(&mut fresh, 1, false), (true, 5), "not kept");
    }

    #[test]
    fn a_drag_goes_by_older_answers_until_it_holds_still_or_ends() {
        let middles: Vec<math::Vec3> = (0..20).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        let mut occlusion = Occlusion::default();
        // Whether it asks, and how many are hidden then: all past `edge`.
        let renew = |o: &mut Occlusion, key, rolling, edge: f64| {
            let mut asked = false;
            o.renew(key, &middles, rolling, false, |points| {
                asked = true;
                Some(points.iter().map(|p| p[0] >= edge).collect())
            });
            (asked, o.hidden.iter().filter(|h| **h).count())
        };
        assert_eq!(renew(&mut occlusion, 1, false, 15.0), (true, 5));
        assert_eq!(renew(&mut occlusion, 1, false, 15.0), (false, 5));
        for key in 2..1 + u64::from(EVERY) {
            assert_eq!(renew(&mut occlusion, key, true, 10.0), (false, 5));
        }
        assert_eq!(renew(&mut occlusion, 98, true, 10.0), (true, 10));
        assert_eq!(renew(&mut occlusion, 99, true, 12.0), (false, 10));
        assert_eq!(renew(&mut occlusion, 99, true, 12.0), (true, 8), "still");
        assert_eq!(renew(&mut occlusion, 99, true, 12.0), (false, 8));
        assert_eq!(renew(&mut occlusion, 100, true, 14.0), (false, 8));
        assert_eq!(
            renew(&mut occlusion, 101, false, 14.0),
            (true, 6),
            "its end"
        );
    }

    #[test]
    fn a_camera_that_turns_asks_for_some_and_for_all_once_it_holds_still() {
        let middles: Vec<math::Vec3> = (0..20).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        let mut occlusion = Occlusion::default();
        // How many it asks for, and the answers then: all past `edge`.
        let turn = |o: &mut Occlusion, key, edge: f64| {
            let mut asked = 0;
            let done = o.turn(key, 7, &middles, |points| {
                asked = points.len();
                points.iter().map(|p| p[0] >= edge).collect()
            });
            (done, asked)
        };
        assert_eq!(turn(&mut occlusion, 1, 15.0), (false, 0), "none to go by");
        occlusion.renew(1, &middles, false, false, |points| {
            Some(points.iter().map(|p| p[0] >= 15.0).collect())
        });
        occlusion.placed = Some(7);
        assert_eq!(turn(&mut occlusion, 1, 15.0), (true, 0), "they stand");
        for key in 2..40 {
            let (done, asked) = turn(&mut occlusion, key, 5.0);
            assert!(done && asked > 0 && asked <= 3, "{asked}");
        }
        assert!(occlusion.hidden.iter().filter(|h| **h).count() == 15);
        // The last eye's answers are all its own, whatever came before.
        let mut asked = 0;
        for _ in 0..=TURNS {
            asked += turn(&mut occlusion, 40, 12.0).1;
        }
        assert!(asked >= 20 && occlusion.key == Some(40));
        let exact: Vec<bool> = middles.iter().map(|p| p[0] >= 12.0).collect();
        assert_eq!(occlusion.hidden, exact);
        assert_eq!(turn(&mut occlusion, 40, 0.0), (true, 0), "once");
        // Another pose has them all asked at once.
        occlusion.placed = Some(8);
        assert_eq!(turn(&mut occlusion, 41, 0.0), (false, 0));
    }

    #[test]
    fn a_camera_that_jumps_is_told_from_one_that_turns() {
        let points = [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let from = [0.0, 0.0, 10.0];
        assert!(!jumped(from, from, &points));
        assert!(!jumped(from, [1.0, 0.0, 9.95], &points), "six degrees");
        assert!(!jumped(from, [0.0, 0.0, 8.5], &points), "a step nearer");
        assert!(jumped(from, [10.0, 0.0, 0.0], &points), "from the side");
        assert!(jumped([0.0; 3], from, &points), "the first view");
    }

    /// The wires of a turned view are, once it holds still, those a tool
    /// draws that never saw another.
    #[test]
    fn the_wires_of_a_turned_view_are_the_ones_of_that_view() {
        let mut r = rig();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut tool = ControlWires::default();
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        let mut camera = OrbitCamera::default();
        let points: Vec<math::Vec3> = (r.view.world.values())
            .map(math::translation)
            .chain([[0.0; 3], [0.0, 2.0, 0.0]])
            .collect();
        camera.frame_points(&points);
        for _ in 0..5 {
            camera.orbit(Vec2::new(40.0, 12.0));
            r.view.camera = camera.camera();
            tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        }
        for _ in 0..=TURNS {
            tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        }
        let mut fresh = ControlWires::default();
        fresh.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        assert_eq!(tool.occlusion.hidden, fresh.occlusion.hidden);
        assert_eq!(tool.occlusion.key, fresh.occlusion.key);
    }

    /// A lent scene answers with a pose to come: until then the older
    /// answers stand, and each frame asks again, in a drag and held still.
    #[test]
    fn a_question_without_an_answer_is_asked_again_and_the_older_stand() {
        let middles: Vec<math::Vec3> = (0..20).map(|i| [f64::from(i), 0.0, 0.0]).collect();
        let mut occlusion = Occlusion::default();
        let renew = |o: &mut Occlusion, key, rolling, answer: Option<f64>| {
            let mut asked = false;
            o.renew(key, &middles, rolling, false, |points| {
                asked = true;
                answer.map(|edge| points.iter().map(|p| p[0] >= edge).collect())
            });
            (asked, o.hidden.iter().filter(|h| **h).count())
        };
        assert_eq!(renew(&mut occlusion, 1, false, Some(15.0)), (true, 5));
        // Held still at another pose: asked each frame until it is said.
        assert_eq!(renew(&mut occlusion, 2, true, None), (false, 5));
        assert_eq!(renew(&mut occlusion, 2, true, None), (true, 5), "still");
        assert_eq!(renew(&mut occlusion, 2, true, None), (true, 5), "again");
        assert_eq!(renew(&mut occlusion, 2, true, Some(12.0)), (true, 8));
        assert_eq!(
            renew(&mut occlusion, 2, true, Some(1.0)),
            (false, 8),
            "once"
        );
        // On the move: after the frames an answer does for, until one comes.
        for key in 3..3 + u64::from(EVERY) - 1 {
            assert_eq!(renew(&mut occlusion, key, true, None), (false, 8));
        }
        assert_eq!(renew(&mut occlusion, 98, true, None), (true, 8));
        assert_eq!(renew(&mut occlusion, 99, true, None), (true, 8), "again");
        assert_eq!(renew(&mut occlusion, 100, true, Some(10.0)), (true, 10));
        assert_eq!(renew(&mut occlusion, 101, true, None), (false, 10));
    }

    #[test]
    fn the_wires_make_way_for_a_brush_but_for_those_of_what_is_selected() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        let mut drawn = |r: &mut Rig| {
            tool.draw(&mut ctx(r), &mut viewport).unwrap();
            let controls = tool.drawn.iter().map(|w| w.control);
            controls.collect::<Vec<PathId>>()
        };
        let all = drawn(&mut r);
        assert!(all.len() > 1);
        r.session.mesh_panel = crate::studio::INFO.id;
        assert!(drawn(&mut r).is_empty());
        r.session.selection.apply(SelectMode::Replace, &[all[1]]);
        assert_eq!(drawn(&mut r), [all[1]]);
        // As they were: those the user has hidden stay so.
        r.session.selection = Default::default();
        r.session.hidden.insert(all[0]);
        r.session.mesh_panel = "";
        assert_eq!(drawn(&mut r), all[1..]);
    }

    #[test]
    fn a_pointer_within_reach_of_a_wire_says_whose_it_is() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        let control = tool.drawn[0].control;
        let at = on_wire(&tool, control);
        let hover = |position| Gesture::Hover {
            device: PointerDevice::Mouse,
            position,
        };
        assert!(!tool.on_gesture(&mut ctx(&mut r), &hover(at)).unwrap());
        assert_eq!(r.session.over_wire, Some(control), "what a tap here takes");
        let off = Vec2::new(-50.0, -50.0);
        assert!(!tool.on_gesture(&mut ctx(&mut r), &hover(off)).unwrap());
        assert_eq!(r.session.over_wire, None);
        // Not while it plays: a tap takes no wire then.
        tool.on_gesture(&mut ctx(&mut r), &hover(at)).unwrap();
        r.session.playing = true;
        tool.on_gesture(&mut ctx(&mut r), &hover(at)).unwrap();
        assert_eq!(r.session.over_wire, None);
    }

    #[test]
    fn a_tap_on_a_wire_selects_its_control() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        assert!(!tool.drawn.is_empty());
        assert_eq!(viewport.tap_claims.len(), tool.drawn.len());
        let control = tool.drawn[0].control;
        let at = on_wire(&tool, control);
        assert!(tool
            .on_gesture(&mut ctx(&mut r), &tap(at, Modifiers::default()))
            .unwrap());
        assert_eq!(r.session.selection.items(), [control]);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert!(tool.on_gesture(&mut ctx(&mut r), &tap(at, shift)).unwrap());
        assert!(r.session.selection.items().is_empty());
    }

    #[test]
    fn every_workspace_draws_the_wires() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        for (workspace, drawn) in [
            ("rig.rig", true),
            ("rig.graph", true),
            ("rig.prim_layer", true),
            ("nowhere", false),
        ] {
            r.session.workspace = workspace;
            tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
            assert_eq!(!tool.drawn.is_empty(), drawn, "{workspace}");
        }
    }

    #[test]
    fn a_tap_away_from_every_wire_is_declined() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        let far = Vec2::new(-500.0, -500.0);
        assert!(!tool
            .on_gesture(&mut ctx(&mut r), &tap(far, Modifiers::default()))
            .unwrap());
    }

    #[test]
    fn hidden_controls_draw_no_wire() {
        let mut r = rig();
        let mut tool = ControlWires::default();
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(800, 600)), 800, 600);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        let count = tool.drawn.len();
        let control = tool.drawn[0].control;
        r.session.hidden.insert(control);
        tool.draw(&mut ctx(&mut r), &mut viewport).unwrap();
        assert_eq!(tool.drawn.len(), count - 1);
    }

    #[test]
    fn distance_to_a_segment_clamps_at_its_ends() {
        let (a, b) = (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        assert_eq!(distance(Vec2::new(5.0, 3.0), a, b), 3.0);
        assert_eq!(distance(Vec2::new(13.0, 4.0), a, b), 5.0);
    }
}
