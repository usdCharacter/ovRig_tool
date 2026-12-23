//! What draws a widget: the kinds `rigExec:widget:kind` names.
//!
//! A kind lays a widget out for the frame being drawn: its handles, each
//! with the avars it holds, its reach, and what a drag on it is measured by;
//! and the marks that draw it. The tool lights, draws and drags every kind
//! the same way from that, so a kind is one function, registered here.
//!
//! | Kind | Draws | Handles |
//! | --- | --- | --- |
//! | `guide` | its guide shape in the scene, hidden by what is in front | the wire, holding every avar |
//! | `curve` | a line through its sources, over the scene | a knot a source, holding that place's avar |
//! | `dial` | an arc about its source, or on screen | its knob, holding every avar |
//! | `slider` | a track and a knob | the track, holding every avar |
//! | `faders` | an upright track an avar | a track an avar, holding it |

use super::wires::{nearest, Drawn};
use crate::control_wires::WIDTH;
use ovrig_overlay::theme;
use ovrig_types::draw::DrawList;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{font, Matrix4, Rect, Rgba, Vec2, Widget, WidgetSpace};
use ovrig_viewport::ViewState;

/// How far a finger may land from a knob or a track and still have it.
const REACH: f32 = 8.0;
const KNOB: f32 = 6.0;
const TEXT: f32 = 11.0;
/// The room a label takes above a track.
const LABEL: f32 = 14.0;
const TRACK: f32 = 4.0;
/// Least radius of a dial, so a small or far one can be turned.
const DIAL: f32 = 28.0;

/// Where a pointer has hold of a handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// Within this of its place.
    Knob(f32),
    /// Inside this box.
    Box(Rect),
    /// On the widget's wire.
    Wire,
}

/// What an angle is measured by: the sweep of `end` about `pivot`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    /// The centre.
    pub pivot: Vec2,
    /// The end a drag moves.
    pub end: Vec2,
}

/// Something of a widget a drag can take hold of.
#[derive(Clone, Debug, PartialEq)]
pub struct Handle {
    /// The avars it holds, by their places in the widget's drives.
    pub drives: Vec<usize>,
    /// Where it is on screen.
    pub at: Vec2,
    /// How a pointer takes hold of it.
    pub reach: Reach,
    /// The source whose frame carries it, by its place in the widget's
    /// sources; `None` for one pinned to the screen.
    pub source: Option<usize>,
    /// How an angle is measured, for one that turns.
    pub arm: Option<Arm>,
    /// Its track from the low end of the range to the high one.
    pub track: Option<(Vec2, Vec2)>,
}

/// The colour of a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tint {
    /// The widget's own, lit with the handle at this place, or with any.
    Own(Option<usize>),
    /// The ground of a track.
    Track,
    /// The middle of a knob.
    Core,
    /// Text.
    Text,
}

/// A mark that draws a widget.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A polyline and its width.
    Line(Vec<Vec2>, f32, Tint),
    /// A disc and its radius.
    Disc(Vec2, f32, Tint),
    /// Text from its top left.
    Text(Vec2, String, Tint),
}

/// A widget laid out for a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    /// What a drag can take hold of.
    pub handles: Vec<Handle>,
    /// What draws it, first at the back.
    pub marks: Vec<Mark>,
}

/// One avar as a kind shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// Its value now, previews included.
    pub value: f64,
    /// The low end of its range.
    pub low: f64,
    /// The high end.
    pub high: f64,
    /// What it rests at, where a track's fill starts.
    pub rest: f64,
}

impl Shown {
    fn share(&self, value: f64) -> f32 {
        if self.high > self.low {
            (((value - self.low) / (self.high - self.low)) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// What a kind lays a widget out from.
pub struct Place<'a> {
    /// The widget.
    pub widget: &'a Widget,
    /// The camera and pane.
    pub view: &'a ViewState,
    /// Its sources' posed frames, in their order.
    pub frames: &'a [Matrix4],
    /// Its avars, in their order.
    pub avars: &'a [Shown],
    /// Its wire as drawn, for the guide kind.
    pub wire: Option<&'a Drawn>,
    /// Which way the last avar turns on screen: 1 counter-clockwise, -1
    /// clockwise.
    pub turn: f64,
}

impl Place<'_> {
    fn all(&self) -> Vec<usize> {
        (0..self.widget.drives.len()).collect()
    }

    /// Where a point of a source's frame is on screen.
    fn seen(&self, source: usize, point: Vec3) -> Option<Vec2> {
        let world = math::transform_point(self.frames.get(source)?, point);
        self.view.project(world)
    }

    /// The box of a widget with a track: at its anchor for a screen one,
    /// about its place in its source's frame for the rest.
    fn area(&self) -> Option<Rect> {
        let size = self.widget.size;
        match self.widget.space {
            WidgetSpace::Screen => Some(anchored(
                self.view.rect,
                &self.widget.anchor,
                self.widget.position,
                size,
            )),
            WidgetSpace::Frame => {
                let at = self.seen(0, self.widget.offset)?;
                Some(Rect::from_xywh(
                    at.x - size.x * 0.5,
                    at.y - size.y * 0.5,
                    size.x,
                    size.y,
                ))
            }
        }
    }

    /// The source a track in this space is carried by.
    fn carrier(&self) -> Option<usize> {
        (self.widget.space == WidgetSpace::Frame).then_some(0)
    }

    /// The avar a widget that holds several shows: the last, which a `ramp`
    /// gives the whole of a change, so the knob keeps under the pointer.
    fn lead(&self) -> Option<Shown> {
        self.avars.last().copied()
    }
}

/// A registered kind.
pub struct Kind {
    /// The name a widget gives.
    pub name: &'static str,
    /// Lays a widget out; `None` when it is not in view.
    pub lay: fn(&Place<'_>) -> Option<Laid>,
}

/// Every kind. Registration is the only way to add one.
pub fn kinds() -> &'static [Kind] {
    &[
        Kind {
            name: "guide",
            lay: guide,
        },
        Kind {
            name: "curve",
            lay: curve,
        },
        Kind {
            name: "dial",
            lay: dial,
        },
        Kind {
            name: "slider",
            lay: slider,
        },
        Kind {
            name: "faders",
            lay: faders,
        },
    ]
}

/// The kind a widget names.
pub fn find(name: &str) -> Option<&'static Kind> {
    kinds().iter().find(|kind| kind.name == name)
}

fn centre(area: Rect) -> Vec2 {
    Vec2::new(
        (area.min.x + area.max.x) * 0.5,
        (area.min.y + area.max.y) * 0.5,
    )
}

/// The box of a screen widget: `inset` in from the edges its anchor names,
/// from the middle where it names none, and never off the pane.
pub fn anchored(pane: Rect, anchor: &str, inset: Vec2, size: Vec2) -> Rect {
    let anchor = anchor.to_ascii_lowercase();
    let x = if anchor.contains("left") {
        pane.min.x + inset.x
    } else if anchor.contains("right") {
        pane.max.x - inset.x - size.x
    } else {
        (pane.min.x + pane.max.x - size.x) * 0.5 + inset.x
    };
    let y = if anchor.contains("top") {
        pane.min.y + inset.y
    } else if anchor.contains("bottom") {
        pane.max.y - inset.y - size.y
    } else {
        (pane.min.y + pane.max.y - size.y) * 0.5 + inset.y
    };
    Rect::from_xywh(
        x.min(pane.max.x - size.x).max(pane.min.x),
        y.min(pane.max.y - size.y).max(pane.min.y),
        size.x,
        size.y,
    )
}

fn guide(place: &Place<'_>) -> Option<Laid> {
    let wire = place.wire?;
    let (a, b) = wire.segments.get(wire.segments.len() / 2)?;
    let end = Vec2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let handle = Handle {
        drives: place.all(),
        at: end,
        reach: Reach::Wire,
        source: Some(0),
        arm: place.seen(0, [0.0; 3]).map(|pivot| Arm { pivot, end }),
        track: None,
    };
    // A control's own guide is drawn with the other controls'.
    let marks = if place.widget.own_guide {
        Vec::new()
    } else {
        wire.segments
            .iter()
            .map(|(a, b)| Mark::Line(vec![*a, *b], WIDTH, Tint::Own(None)))
            .collect()
    };
    Some(Laid {
        handles: vec![handle],
        marks,
    })
}

/// Points of a smooth line through the knots (Catmull-Rom).
fn smooth(knots: &[Vec2]) -> Vec<Vec2> {
    const STEPS: usize = 12;
    let at = |i: isize| knots[i.clamp(0, knots.len() as isize - 1) as usize];
    let mut line = Vec::with_capacity(knots.len() * STEPS);
    for i in 0..knots.len() as isize - 1 {
        let (p, a, b, n) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let blend = |p: f32, a: f32, b: f32, n: f32| {
                a + 0.5
                    * t
                    * (b - p + t * (2.0 * p - 5.0 * a + 4.0 * b - n + t * (3.0 * (a - b) + n - p)))
            };
            line.push(Vec2::new(
                blend(p.x, a.x, b.x, n.x),
                blend(p.y, a.y, b.y, n.y),
            ));
        }
    }
    line.extend(knots.last());
    line
}

fn curve(place: &Place<'_>) -> Option<Laid> {
    let sources = place.widget.sources.len();
    let knots: Vec<Vec2> = (0..sources)
        .map(|i| place.seen(i, place.widget.offset))
        .collect::<Option<_>>()?;
    let mut laid = Laid::default();
    if knots.len() > 1 {
        laid.marks
            .push(Mark::Line(smooth(&knots), 2.0, Tint::Own(None)));
    }
    for (i, at) in knots.iter().enumerate() {
        // A knot turns about its source's origin. One that sits on it has no
        // arm of its own, so the curve on from it is the arm: the knot bends
        // the curve there.
        let pivot = place.seen(i, [0.0; 3])?;
        let end = if nearest(*at, pivot, pivot).1 >= REACH {
            *at
        } else {
            let (from, to) = match knots.get(i + 1) {
                Some(next) => (*at, *next),
                None => (knots[i.saturating_sub(1)], *at),
            };
            Vec2::new(pivot.x + to.x - from.x, pivot.y + to.y - from.y)
        };
        let held = i < place.widget.drives.len();
        let radius = if held { KNOB } else { KNOB * 0.5 };
        if held {
            laid.handles.push(Handle {
                drives: vec![i],
                at: *at,
                reach: Reach::Knob(KNOB + REACH),
                source: Some(i),
                arm: Some(Arm { pivot, end }),
                track: None,
            });
        }
        laid.marks.push(Mark::Disc(*at, radius, Tint::Own(Some(i))));
        laid.marks.push(Mark::Disc(*at, radius * 0.5, Tint::Core));
    }
    Some(laid)
}

fn dial(place: &Place<'_>) -> Option<Laid> {
    let shown = place.lead()?;
    let (centre, radius, turn) = match place.widget.space {
        WidgetSpace::Frame => {
            let frame = place.frames.first()?;
            let world = math::transform_point(frame, place.widget.offset);
            let size = place.widget.scale[0].abs() * math::length(math::axis(frame, 0));
            let pixels = (size / place.view.units_per_pixel(world)) as f32;
            (place.view.project(world)?, pixels.max(DIAL), place.turn)
        }
        // A dial on screen is a knob: up the range is clockwise.
        WidgetSpace::Screen => {
            let area = place.area()?;
            let radius = area.width().min(area.height()) * 0.5;
            (centre(area), radius.max(DIAL), -1.0)
        }
    };
    // Zero is straight up; a degree of the avar is a degree of the dial.
    let point = |value: f64, radius: f32| {
        let angle = (90.0 + value * turn).to_radians();
        Vec2::new(
            centre.x + radius * angle.cos() as f32,
            centre.y - radius * angle.sin() as f32,
        )
    };
    let arc = |from: f64, to: f64| -> Vec<Vec2> {
        let steps = ((to - from).abs() / 5.0).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|i| point(from + (to - from) * i as f64 / steps as f64, radius))
            .collect()
    };
    // More than a turn of range is a whole ring.
    let (low, high) = if shown.high - shown.low >= 360.0 {
        (-180.0, 180.0)
    } else {
        (shown.low, shown.high)
    };
    let knob = point(shown.value, radius);
    let mut marks = vec![
        Mark::Line(arc(low, high), TRACK, Tint::Track),
        Mark::Line(arc(shown.rest, shown.value), 3.0, Tint::Own(None)),
        Mark::Disc(knob, KNOB + 1.0, Tint::Own(Some(0))),
        Mark::Disc(knob, KNOB * 0.5, Tint::Core),
    ];
    label(
        place,
        &mut marks,
        Vec2::new(centre.x, centre.y - TEXT * 0.5),
        true,
    );
    Some(Laid {
        handles: vec![Handle {
            drives: place.all(),
            at: knob,
            reach: Reach::Knob(KNOB + REACH),
            source: place.carrier(),
            arm: Some(Arm {
                pivot: centre,
                end: knob,
            }),
            track: None,
        }],
        marks,
    })
}

/// The widget's label, from `at` or centred on it.
fn label(place: &Place<'_>, marks: &mut Vec<Mark>, at: Vec2, centred: bool) {
    let text = &place.widget.text;
    if text.is_empty() {
        return;
    }
    let left = if centred {
        at.x - font::width(text, TEXT) * 0.5
    } else {
        at.x
    };
    marks.push(Mark::Text(Vec2::new(left, at.y), text.clone(), Tint::Text));
}

/// A track from `low` to `high` with the avar on it, and the handle on it.
fn track(place: &Place<'_>, laid: &mut Laid, shown: Shown, ends: (Vec2, Vec2), drives: Vec<usize>) {
    let (low, high) = ends;
    let at = |share: f32| {
        Vec2::new(
            low.x + (high.x - low.x) * share,
            low.y + (high.y - low.y) * share,
        )
    };
    let knob = at(shown.share(shown.value));
    let index = laid.handles.len();
    laid.marks
        .push(Mark::Line(vec![low, high], TRACK, Tint::Track));
    laid.marks.push(Mark::Line(
        vec![at(shown.share(shown.rest)), knob],
        TRACK,
        Tint::Own(Some(index)),
    ));
    laid.marks
        .push(Mark::Disc(knob, KNOB + 1.0, Tint::Own(Some(index))));
    laid.marks.push(Mark::Disc(knob, KNOB * 0.5, Tint::Core));
    let pad = KNOB + REACH * 0.5;
    laid.handles.push(Handle {
        drives,
        at: knob,
        reach: Reach::Box(Rect {
            min: Vec2::new(low.x.min(high.x) - pad, low.y.min(high.y) - pad),
            max: Vec2::new(low.x.max(high.x) + pad, low.y.max(high.y) + pad),
        }),
        source: place.carrier(),
        arm: None,
        track: Some((low, high)),
    });
}

/// The part of a box under its label, for the tracks.
fn under_label(place: &Place<'_>, area: Rect) -> Rect {
    let top = if place.widget.text.is_empty() {
        0.0
    } else {
        LABEL
    };
    Rect {
        min: Vec2::new(area.min.x, (area.min.y + top).min(area.max.y)),
        max: area.max,
    }
}

fn slider(place: &Place<'_>) -> Option<Laid> {
    let area = place.area()?;
    let shown = place.lead()?;
    let mut laid = Laid::default();
    label(place, &mut laid.marks, area.min, false);
    let y = centre(under_label(place, area)).y;
    let ends = (
        Vec2::new(area.min.x + KNOB, y),
        Vec2::new(area.max.x - KNOB, y),
    );
    track(place, &mut laid, shown, ends, place.all());
    Some(laid)
}

fn faders(place: &Place<'_>) -> Option<Laid> {
    let area = place.area()?;
    let mut laid = Laid::default();
    label(place, &mut laid.marks, area.min, false);
    let room = under_label(place, area);
    let step = room.width() / place.avars.len().max(1) as f32;
    for (i, shown) in place.avars.iter().enumerate() {
        let x = room.min.x + step * (i as f32 + 0.5);
        let ends = (
            Vec2::new(x, room.max.y - KNOB),
            Vec2::new(x, room.min.y + KNOB),
        );
        track(place, &mut laid, *shown, ends, vec![i]);
    }
    Some(laid)
}

/// The handle under a pointer and how far off it is. A wire answers with the
/// wire's own reach.
pub fn hit(laid: &Laid, wire: Option<&Drawn>, position: Vec2) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for (i, handle) in laid.handles.iter().enumerate() {
        let off = nearest(position, handle.at, handle.at).1;
        let distance = match handle.reach {
            Reach::Knob(reach) => (off <= reach).then_some(off),
            Reach::Box(area) => area.contains(position).then_some(0.0),
            Reach::Wire => wire.and_then(|w| w.under(position)).map(|(d, _)| d),
        };
        if let Some(distance) = distance {
            if !matches!(best, Some((_, d)) if d <= distance) {
                best = Some((i, distance));
            }
        }
    }
    best
}

/// Draws a widget. `lit` is the handle under the pointer or held; `chosen`,
/// that the widget's control is selected.
pub fn draw(
    list: &mut DrawList,
    laid: &Laid,
    colour: Rgba,
    lit: Option<usize>,
    chosen: bool,
    layer: u32,
) {
    let lift = |c: Rgba| {
        let up = |v: f32| v + (1.0 - v) * 0.5;
        Rgba::new(up(c.r), up(c.g), up(c.b), 1.0)
    };
    let tint = |tint: &Tint| match tint {
        Tint::Own(handle) => {
            let on = lit.is_some() && (handle.is_none() || *handle == lit);
            (if on || chosen { lift(colour) } else { colour }, on)
        }
        // Solid, so the joints of a line do not show, and light enough to
        // see on the empty viewport.
        Tint::Track => (Rgba::new(0.4, 0.42, 0.46, colour.a), false),
        Tint::Core => (Rgba::new(0.08, 0.09, 0.1, colour.a), false),
        Tint::Text => (theme::TEXT, false),
    };
    for mark in &laid.marks {
        match mark {
            Mark::Line(points, width, t) => {
                let (colour, on) = tint(t);
                let width = if on { width + 1.5 } else { *width };
                list.polyline(points, width, colour, layer);
            }
            Mark::Disc(at, radius, t) => {
                let (colour, on) = tint(t);
                let radius = if on { radius + 1.5 } else { *radius };
                list.disc(*at, radius, colour, layer);
            }
            Mark::Text(at, text, t) => list.text(*at, TEXT, tint(t).0, text, layer),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane() -> Rect {
        Rect::from_xywh(100.0, 50.0, 800.0, 600.0)
    }

    fn view() -> ViewState {
        ViewState {
            camera: ovrig_viewport::OrbitCamera {
                yaw: 0.0,
                pitch: 0.0,
                target: [0.0; 3],
                ..Default::default()
            }
            .camera(),
            rect: pane(),
            ..ViewState::default()
        }
    }

    fn widget(kind: &str, space: WidgetSpace, avars: u64) -> Widget {
        Widget {
            kind: kind.to_string(),
            space,
            sources: vec![ovrig_types::PathId(1)],
            drives: (0..avars).map(|i| ovrig_types::PathId(10 + i)).collect(),
            ..Widget::default()
        }
    }

    fn lay(widget: &Widget, frames: &[Matrix4], values: &[f64]) -> Laid {
        let avars: Vec<Shown> = values
            .iter()
            .map(|value| Shown {
                value: *value,
                low: -75.0,
                high: 75.0,
                rest: 0.0,
            })
            .collect();
        let place = Place {
            widget,
            view: &view(),
            frames,
            avars: &avars,
            wire: None,
            turn: 1.0,
        };
        (find(&widget.kind).unwrap().lay)(&place).unwrap()
    }

    #[test]
    fn a_screen_widget_keeps_its_inset_from_every_anchor() {
        let (inset, size) = (Vec2::new(10.0, 20.0), Vec2::new(120.0, 24.0));
        for (anchor, x, y) in [
            ("topLeft", 110.0, 70.0),
            ("top", 450.0, 70.0),
            ("topRight", 770.0, 70.0),
            ("left", 110.0, 358.0),
            ("center", 450.0, 358.0),
            ("right", 770.0, 358.0),
            ("bottomLeft", 110.0, 606.0),
            ("bottom", 450.0, 606.0),
            ("bottomRight", 770.0, 606.0),
        ] {
            let at = anchored(pane(), anchor, inset, size);
            assert_eq!((at.min.x, at.min.y), (x, y), "{anchor}");
        }
        // Further in than there is room for: kept on the pane.
        let at = anchored(pane(), "topLeft", Vec2::new(5000.0, 0.0), size);
        assert_eq!(at.max.x, pane().max.x);
    }

    #[test]
    fn a_slider_has_its_knob_where_the_value_is() {
        let widget = widget("slider", WidgetSpace::Screen, 1);
        let laid = lay(&widget, &[], &[0.0]);
        let (low, high) = laid.handles[0].track.unwrap();
        assert_eq!(laid.handles[0].at.x, (low.x + high.x) * 0.5);
        assert_eq!(lay(&widget, &[], &[75.0]).handles[0].at, high);
        // Past its limits it stays on the track.
        assert_eq!(lay(&widget, &[], &[500.0]).handles[0].at, high);
        assert_eq!(laid.handles[0].source, None);
    }

    #[test]
    fn faders_have_an_upright_track_an_avar() {
        let widget = Widget {
            size: Vec2::new(120.0, 80.0),
            ..widget("faders", WidgetSpace::Screen, 3)
        };
        let laid = lay(&widget, &[], &[0.0, 75.0, -75.0]);
        assert_eq!(laid.handles.len(), 3);
        for (i, handle) in laid.handles.iter().enumerate() {
            let (low, high) = handle.track.unwrap();
            assert!(low.x == high.x && low.y > high.y);
            assert_eq!(handle.drives, vec![i]);
        }
        assert!(laid.handles[1].at.y < laid.handles[0].at.y);
        assert!(laid.handles[2].at.y > laid.handles[0].at.y);
    }

    #[test]
    fn a_curves_knots_hold_an_avar_each_and_turn_about_their_sources() {
        let mut widget = widget("curve", WidgetSpace::Frame, 2);
        widget.sources = (1..4).map(ovrig_types::PathId).collect();
        let frames: Vec<Matrix4> = (0..3)
            .map(|i| math::translate([0.0, i as f64, 0.0]))
            .collect();
        let laid = lay(&widget, &frames, &[0.0; 2]);
        // Three knots, two avars: the last knot is drawn and not held.
        assert_eq!(laid.handles.len(), 2);
        let arm = laid.handles[0].arm.unwrap();
        assert_eq!(arm.pivot, laid.handles[0].at);
        let off = nearest(arm.end, laid.handles[1].at, laid.handles[1].at).1;
        assert!(off < 0.01, "the curve on is the arm");
        // Off its source's origin a knot is its own arm.
        widget.offset = [0.0, 0.5, 0.0];
        let laid = lay(&widget, &frames, &[0.0; 2]);
        let arm = laid.handles[0].arm.unwrap();
        assert_eq!(arm.end, laid.handles[0].at);
        assert!(arm.pivot.y > arm.end.y);
    }

    #[test]
    fn a_dial_turns_the_way_its_avar_does() {
        let widget = widget("dial", WidgetSpace::Frame, 1);
        let laid = lay(&widget, &[math::translate([0.0; 3])], &[45.0]);
        let arm = laid.handles[0].arm.unwrap();
        // Counter-clockwise from straight up is to the left.
        assert!(arm.end.x < arm.pivot.x && arm.end.y < arm.pivot.y);
        let on_screen = Widget {
            space: WidgetSpace::Screen,
            ..widget
        };
        let laid = lay(&on_screen, &[], &[45.0]);
        let arm = laid.handles[0].arm.unwrap();
        assert!(arm.end.x > arm.pivot.x, "a knob goes up clockwise");
    }

    #[test]
    fn the_line_through_the_knots_meets_each() {
        let knots = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 5.0),
            Vec2::new(20.0, -5.0),
        ];
        let line = smooth(&knots);
        for knot in knots {
            assert!(line.contains(&knot));
        }
    }

    #[test]
    fn kind_names_are_unique() {
        for kind in kinds() {
            assert_eq!(kinds().iter().filter(|k| k.name == kind.name).count(), 1);
        }
    }
}
