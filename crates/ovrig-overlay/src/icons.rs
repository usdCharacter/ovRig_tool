//! The pie menu's icons.
//!
//! Each icon is a few strokes and fills in a box two units across, drawn
//! into the [`DrawList`] at any size, so the menu needs no image atlas. An
//! item's icon follows from its command id ([`Icon::for_command`]): a tool
//! names its commands and gets the right picture without saying so.

use ovrig_types::draw::DrawList;
use ovrig_types::{Rgba, Vec2};
use std::f32::consts::{PI, TAU};

/// What a menu item shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// A plain dot: a command with no picture of its own.
    Dot,
    /// Four arrows: translate.
    Move,
    /// A turning arrow: rotate.
    Rotate,
    /// A box growing out of a box: scale.
    Scale,
    /// A pointer: select.
    Select,
    /// A diamond: set a key.
    Key,
    /// A triangle: play.
    Play,
    /// A square: stop.
    Stop,
    /// A bar and a triangle: first or last frame.
    Skip,
    /// A closed loop: looping, cycling, resetting.
    Loop,
    /// A clock face: rate, timing, the profiler.
    Clock,
    /// Four tiles: workspaces.
    Tiles,
    /// A grid of dots: the picker.
    Picker,
    /// Two opposed arrows: a switch between two states.
    Switch,
    /// Three axes: a space, a pivot, an orientation.
    Axes,
    /// Sliders: avars.
    Sliders,
    /// Stacked sheets: layers.
    Layers,
    /// A curve through keys: the graph editor.
    Curve,
    /// A cross: delete, clear, mute.
    Cross,
    /// A plus: add, insert, create, bigger.
    Plus,
    /// A minus: smaller.
    Minus,
    /// Corner brackets: frame what matters.
    Frame,
    /// A lens: find.
    Search,
    /// Lines of text: a list, the exec stack.
    List,
    /// An eye: show, hide, solo.
    Eye,
    /// A padlock.
    Lock,
    /// Joined boxes: nodes, composition arcs.
    Nodes,
    /// A bulging patch: shapes and deformers.
    Shape,
    /// A magnet: snapping.
    Magnet,
    /// An arrow into a tray: save.
    Save,
    /// Three dots: the rest of a long menu.
    More,
    /// A bone between two joints: binding a mesh to transforms.
    Bone,
    /// A jagged line settling into a smooth one: relaxing.
    Relax,
    /// A sheet hanging from two pins: simulation.
    Cloth,
    /// A brush over a stroke: painting weights.
    Brush,
    /// A ball inside a dashed shell: a volume's falloff.
    Volume,

    /// What is under the pen comes with it.
    Grab,
    /// Grab that gives like soft rubber.
    ElasticGrab,
    /// Smears along the surface.
    Thumb,
    /// Draws out a strand.
    SnakeHook,
    /// Pushes the skin along.
    Nudge,
    /// Turns about where you press.
    Twist,
    /// Grows or shrinks about where you press.
    Resize,
    /// Raises the skin.
    Draw,
    /// Raises to one even height.
    Layer,
    /// Builds up in flat strips.
    Clay,
    /// Puffs out along the normals.
    Inflate,
    /// Swells into a round lump.
    Blob,
    /// Cuts a sharp line in.
    Crease,
    /// Draws the skin together.
    Pinch,
    /// Evens it out.
    Smooth,
    /// Presses to a plane.
    Flatten,
    /// Raises only the hollows.
    Fill,
    /// Lowers only the bumps.
    Scrape,
    /// Points of a mesh, some of them taken.
    Points,
    /// Evens the spacing, keeps the form.
    RelaxPoints,
    /// Heightens detail.
    Sharpen,
    /// Takes the shape away here.
    EraseShape,
    /// Smooths the change, not the skin.
    SmoothShape,
    /// Makes more of the shape.
    AmplifyShape,
    /// Paints from another shape.
    CloneShape,
    /// Protects the skin.
    Mask,
    /// Frees it again.
    Unmask,
    /// Softens the mask's edge.
    SmoothMask,
    /// Paints weight on.
    WeightAdd,
    /// Takes weight off.
    WeightTake,
    /// Sets one value.
    WeightSet,
    /// Multiplies.
    WeightScale,
    /// Levels what is under the brush.
    WeightAverage,
    /// Runs from one value to another.
    WeightRamp,
    /// The opposite, while held.
    Flip,
    /// Choose the joint by touching the skin.
    Pick,
    /// Both sides at once.
    Mirror,
    /// Move the joint to test it.
    Wiggle,
    /// Take the rig to this pose.
    GoToPose,
    /// Back to rest.
    Neutral,
    /// A shape on the way.
    InBetween,
    /// A shape for two poses at once.
    Combine,
    /// Hold the shape on.
    HoldOn,
    /// A new shape here.
    NewShape,
    /// Copy.
    Copy,
    /// Paste on top.
    PasteAdd,
    /// Paste in place of.
    PasteOver,
    /// Weight that is far from the rest.
    Stray,
    /// Make weights sum to one.
    Normalise,
    /// One joint's weights.
    OneJoint,
    /// Every joint in its own colour.
    AllJoints,
    /// Lines of equal weight.
    Contours,
    /// Swap the side the brush sits on.
    OtherHand,
    /// Name it.
    Rename,
    /// Take it back.
    Undo,
    /// An open lock.
    Unlock,
    /// Scissors: cut.
    Cut,
}

impl Icon {
    /// The icon for a command id, from the words in it. The last matching
    /// word wins, so `graph_editor.delete` is a cross and not a curve.
    pub fn for_command(id: &str) -> Icon {
        const WORDS: [(&str, Icon); 52] = [
            ("gizmo", Icon::Move),
            ("playback", Icon::Play),
            ("workspace", Icon::Tiles),
            ("picker", Icon::Picker),
            ("ikfk", Icon::Switch),
            ("space", Icon::Axes),
            ("avar", Icon::Sliders),
            ("layer", Icon::Layers),
            ("graph", Icon::Curve),
            ("exec", Icon::List),
            ("profiler", Icon::Clock),
            ("shape", Icon::Shape),
            ("deformer", Icon::Shape),
            ("noodles", Icon::Nodes),
            ("arc", Icon::Nodes),
            ("translate", Icon::Move),
            ("rotate", Icon::Rotate),
            ("scale", Icon::Scale),
            ("select", Icon::Select),
            ("snap", Icon::Magnet),
            ("pivot", Icon::Axes),
            ("orient", Icon::Axes),
            ("bigger", Icon::Plus),
            ("smaller", Icon::Minus),
            ("play", Icon::Play),
            ("key", Icon::Key),
            ("first", Icon::Skip),
            ("last", Icon::Skip),
            ("loop", Icon::Loop),
            ("rate", Icon::Clock),
            ("measure", Icon::Clock),
            ("samples", Icon::Clock),
            ("reset", Icon::Loop),
            ("switch", Icon::Switch),
            ("toggle", Icon::Eye),
            ("opaque", Icon::Eye),
            ("show", Icon::Eye),
            ("solo", Icon::Eye),
            ("firing", Icon::Eye),
            ("mute", Icon::Cross),
            ("lock", Icon::Lock),
            ("delete", Icon::Cross),
            ("clear", Icon::Cross),
            ("break", Icon::Cross),
            ("add", Icon::Plus),
            ("insert", Icon::Plus),
            ("create", Icon::Plus),
            ("expand", Icon::Plus),
            ("collapse", Icon::Minus),
            ("frame", Icon::Frame),
            ("find", Icon::Search),
            ("save", Icon::Save),
        ];
        if id == "more" {
            return Icon::More;
        }
        // The id's words, split at dots and underscores; a word matches a
        // table entry it starts with, so `layers` is `layer` and
        // `workspace` is not `space`.
        let mut found = Icon::Dot;
        for part in id.split(['.', '_']) {
            for (word, icon) in WORDS {
                // Showing and hiding say less than what is shown: a
                // panel's toggle keeps the panel's picture.
                let weak = matches!(word, "toggle" | "show") && found != Icon::Dot;
                if part.starts_with(word) && !weak {
                    found = icon;
                }
            }
        }
        found
    }

    /// Draws the icon centred on `at`, `size` pixels across.
    pub fn draw(self, list: &mut DrawList, at: Vec2, size: f32, colour: Rgba, layer: u32) {
        let s = size * 0.5;
        let p = |x: f32, y: f32| Vec2::new(at.x + x * s, at.y + y * s);
        let w = (size * 0.09).max(1.4);
        let none = Rgba::new(0.0, 0.0, 0.0, 0.0);
        let line = |list: &mut DrawList, points: &[Vec2]| list.polyline(points, w, colour, layer);
        match self {
            Icon::Dot => list.disc(at, s * 0.35, colour, layer),
            Icon::Move => {
                line(list, &[p(-0.9, 0.0), p(0.9, 0.0)]);
                line(list, &[p(0.0, -0.9), p(0.0, 0.9)]);
                line(list, &[p(-0.25, -0.6), p(0.0, -0.9), p(0.25, -0.6)]);
                line(list, &[p(-0.25, 0.6), p(0.0, 0.9), p(0.25, 0.6)]);
                line(list, &[p(-0.6, -0.25), p(-0.9, 0.0), p(-0.6, 0.25)]);
                line(list, &[p(0.6, -0.25), p(0.9, 0.0), p(0.6, 0.25)]);
            }
            Icon::Rotate | Icon::Loop => {
                let gap = if self == Icon::Rotate { 1.1 } else { 0.5 };
                line(list, &ring(at, s * 0.7, -PI * 0.5 + gap, TAU - gap));
                line(list, &[p(0.05, -0.98), p(0.5, -0.62), p(0.0, -0.3)]);
            }
            Icon::Scale => {
                line(
                    list,
                    &[
                        p(-0.85, -0.05),
                        p(-0.05, -0.05),
                        p(-0.05, 0.85),
                        p(-0.85, 0.85),
                        p(-0.85, -0.05),
                    ],
                );
                line(list, &[p(0.1, -0.2), p(0.85, -0.85)]);
                line(list, &[p(0.35, -0.85), p(0.85, -0.85), p(0.85, -0.35)]);
            }
            Icon::Select => {
                let arrow = [
                    p(-0.55, -0.9),
                    p(-0.55, 0.55),
                    p(-0.15, 0.2),
                    p(0.2, 0.9),
                    p(0.45, 0.78),
                    p(0.1, 0.1),
                    p(0.6, 0.1),
                ];
                list.polygon(&arrow, colour, none, layer);
            }
            Icon::Key => {
                list.polygon(
                    &[p(0.0, -0.9), p(0.7, 0.0), p(0.0, 0.9), p(-0.7, 0.0)],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Play => {
                list.polygon(
                    &[p(-0.55, -0.85), p(0.85, 0.0), p(-0.55, 0.85)],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Stop => {
                list.polygon(
                    &[p(-0.7, -0.7), p(0.7, -0.7), p(0.7, 0.7), p(-0.7, 0.7)],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Skip => {
                list.polygon(
                    &[p(-0.75, -0.8), p(0.45, 0.0), p(-0.75, 0.8)],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(0.7, -0.8), p(0.7, 0.8)]);
            }
            Icon::Clock => {
                line(list, &ring(at, s * 0.82, 0.0, TAU));
                line(list, &[p(0.0, -0.5), p(0.0, 0.0), p(0.38, 0.22)]);
            }
            Icon::Tiles => {
                for (x, y) in [(-0.85, -0.85), (0.1, -0.85), (-0.85, 0.1), (0.1, 0.1)] {
                    list.polygon(
                        &[
                            p(x, y),
                            p(x + 0.75, y),
                            p(x + 0.75, y + 0.75),
                            p(x, y + 0.75),
                        ],
                        colour,
                        none,
                        layer,
                    );
                }
            }
            Icon::Picker => {
                for y in [-0.65, 0.0, 0.65] {
                    for x in [-0.65, 0.0, 0.65] {
                        list.disc(p(x, y), s * 0.17, colour, layer);
                    }
                }
            }
            Icon::Switch => {
                line(list, &[p(-0.85, -0.4), p(0.85, -0.4)]);
                line(list, &[p(0.45, -0.8), p(0.85, -0.4), p(0.45, 0.0)]);
                line(list, &[p(0.85, 0.4), p(-0.85, 0.4)]);
                line(list, &[p(-0.45, 0.0), p(-0.85, 0.4), p(-0.45, 0.8)]);
            }
            Icon::Axes => {
                line(list, &[p(-0.2, 0.3), p(-0.2, -0.9)]);
                line(list, &[p(-0.2, 0.3), p(0.9, 0.3)]);
                line(list, &[p(-0.2, 0.3), p(-0.85, 0.9)]);
                list.disc(p(-0.2, 0.3), s * 0.16, colour, layer);
            }
            Icon::Sliders => {
                for (y, knob) in [(-0.6, 0.35), (0.0, -0.4), (0.6, 0.1)] {
                    line(list, &[p(-0.9, y), p(0.9, y)]);
                    list.disc(p(knob, y), s * 0.22, colour, layer);
                }
            }
            Icon::Layers => {
                list.polygon(
                    &[p(0.0, -0.85), p(0.9, -0.3), p(0.0, 0.25), p(-0.9, -0.3)],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(-0.9, 0.15), p(0.0, 0.7), p(0.9, 0.15)]);
                line(list, &[p(-0.9, 0.5), p(0.0, 1.0), p(0.9, 0.5)]);
            }
            Icon::Curve => {
                let curve: Vec<Vec2> = (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        p(-0.9 + 1.8 * t, 0.7 * (t * PI * 1.5 + 0.6).cos())
                    })
                    .collect();
                line(list, &curve);
                list.disc(curve[2], s * 0.18, colour, layer);
                list.disc(curve[9], s * 0.18, colour, layer);
            }
            Icon::Cross => {
                line(list, &[p(-0.7, -0.7), p(0.7, 0.7)]);
                line(list, &[p(0.7, -0.7), p(-0.7, 0.7)]);
            }
            Icon::Plus => {
                line(list, &[p(-0.8, 0.0), p(0.8, 0.0)]);
                line(list, &[p(0.0, -0.8), p(0.0, 0.8)]);
            }
            Icon::Minus => line(list, &[p(-0.8, 0.0), p(0.8, 0.0)]),
            Icon::Frame => {
                for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    line(
                        list,
                        &[
                            p(x * 0.85, y * 0.4),
                            p(x * 0.85, y * 0.85),
                            p(x * 0.4, y * 0.85),
                        ],
                    );
                }
                list.disc(at, s * 0.2, colour, layer);
            }
            Icon::Search => {
                line(list, &ring(p(-0.2, -0.2), s * 0.55, 0.0, TAU));
                line(list, &[p(0.22, 0.22), p(0.85, 0.85)]);
            }
            Icon::List => {
                for y in [-0.6, 0.0, 0.6] {
                    list.disc(p(-0.75, y), s * 0.12, colour, layer);
                    line(list, &[p(-0.4, y), p(0.9, y)]);
                }
            }
            Icon::Eye => {
                let lid = |sign: f32| -> Vec<Vec2> {
                    (0..=10)
                        .map(|i| {
                            let t = i as f32 / 10.0;
                            p(-0.95 + 1.9 * t, sign * 0.6 * (t * PI).sin())
                        })
                        .collect()
                };
                line(list, &lid(-1.0));
                line(list, &lid(1.0));
                list.disc(at, s * 0.28, colour, layer);
            }
            Icon::Lock => {
                list.polygon(
                    &[
                        p(-0.65, -0.05),
                        p(0.65, -0.05),
                        p(0.65, 0.85),
                        p(-0.65, 0.85),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(list, &ring(p(0.0, -0.1), s * 0.42, PI, TAU));
            }
            Icon::Unlock => {
                line(
                    list,
                    &[
                        p(-0.65, -0.05),
                        p(0.65, -0.05),
                        p(0.65, 0.85),
                        p(-0.65, 0.85),
                        p(-0.65, -0.05),
                    ],
                );
                line(
                    list,
                    &[
                        p(-0.42, -0.05),
                        p(-0.42, -0.55),
                        p(-0.2, -0.85),
                        p(0.2, -0.85),
                        p(0.42, -0.55),
                    ],
                );
            }
            Icon::Undo => {
                line(list, &[p(-0.35, -0.8), p(-0.8, -0.35), p(-0.35, 0.1)]);
                line(
                    list,
                    &[
                        p(-0.8, -0.35),
                        p(0.25, -0.35),
                        p(0.65, -0.15),
                        p(0.8, 0.2),
                        p(0.65, 0.55),
                        p(0.25, 0.75),
                        p(-0.25, 0.75),
                    ],
                );
            }
            Icon::Nodes => {
                line(
                    list,
                    &[
                        p(-0.9, -0.8),
                        p(-0.2, -0.8),
                        p(-0.2, -0.2),
                        p(-0.9, -0.2),
                        p(-0.9, -0.8),
                    ],
                );
                line(
                    list,
                    &[
                        p(0.2, 0.2),
                        p(0.9, 0.2),
                        p(0.9, 0.8),
                        p(0.2, 0.8),
                        p(0.2, 0.2),
                    ],
                );
                line(
                    list,
                    &[p(-0.2, -0.5), p(0.05, -0.5), p(-0.05, 0.5), p(0.2, 0.5)],
                );
            }
            Icon::Shape => {
                let blob: Vec<Vec2> = (0..=16)
                    .map(|i| {
                        let a = i as f32 / 16.0 * TAU;
                        let r = 0.68 + 0.2 * (a * 3.0).cos();
                        p(r * a.cos(), r * a.sin())
                    })
                    .collect();
                line(list, &blob);
                list.disc(at, s * 0.16, colour, layer);
            }
            Icon::Magnet => {
                line(list, &ring(p(0.0, 0.1), s * 0.6, 0.0, PI));
                line(list, &[p(-0.6, 0.1), p(-0.6, -0.8)]);
                line(list, &[p(0.6, 0.1), p(0.6, -0.8)]);
                line(list, &[p(-0.85, -0.5), p(-0.35, -0.5)]);
                line(list, &[p(0.35, -0.5), p(0.85, -0.5)]);
            }
            Icon::Save => {
                line(list, &[p(0.0, -0.9), p(0.0, 0.3)]);
                line(list, &[p(-0.4, -0.1), p(0.0, 0.3), p(0.4, -0.1)]);
                line(
                    list,
                    &[p(-0.85, 0.3), p(-0.85, 0.85), p(0.85, 0.85), p(0.85, 0.3)],
                );
            }
            Icon::More => {
                for x in [-0.65, 0.0, 0.65] {
                    list.disc(p(x, 0.0), s * 0.18, colour, layer);
                }
            }
            Icon::Bone => {
                list.disc(p(-0.6, 0.6), s * 0.26, colour, layer);
                list.disc(p(0.6, -0.6), s * 0.26, colour, layer);
                line(
                    list,
                    &[
                        p(-0.6, 0.6),
                        p(-0.1, -0.35),
                        p(0.6, -0.6),
                        p(0.35, 0.1),
                        p(-0.6, 0.6),
                    ],
                );
            }
            Icon::Relax => {
                line(
                    list,
                    &[
                        p(-0.85, -0.25),
                        p(-0.55, -0.75),
                        p(-0.25, -0.2),
                        p(0.1, -0.8),
                        p(0.45, -0.25),
                        p(0.85, -0.7),
                    ],
                );
                let wave: Vec<Vec2> = (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        p(-0.85 + 1.7 * t, 0.5 - 0.18 * (t * TAU).sin())
                    })
                    .collect();
                line(list, &wave);
            }
            Icon::Cloth => {
                list.disc(p(-0.7, -0.7), s * 0.16, colour, layer);
                list.disc(p(0.7, -0.7), s * 0.16, colour, layer);
                let sag = |drop: f32, half: f32| -> Vec<Vec2> {
                    (0..=10)
                        .map(|i| {
                            let t = i as f32 / 10.0 * 2.0 - 1.0;
                            p(t * half, -0.7 + drop * (1.0 - t * t))
                        })
                        .collect()
                };
                line(list, &sag(0.45, 0.7));
                line(list, &[p(-0.7, -0.7), p(-0.55, 0.8)]);
                line(list, &[p(0.7, -0.7), p(0.55, 0.8)]);
                let hem: Vec<Vec2> = (0..=8)
                    .map(|i| {
                        let t = i as f32 / 8.0;
                        p(-0.55 + 1.1 * t, 0.8 - 0.12 * (t * TAU * 1.5).sin().abs())
                    })
                    .collect();
                line(list, &hem);
            }
            Icon::Brush => {
                line(list, &[p(0.85, -0.85), p(0.05, -0.05)]);
                list.polygon(
                    &[p(0.2, -0.3), p(0.3, -0.2), p(-0.25, 0.45), p(-0.5, 0.2)],
                    colour,
                    none,
                    layer,
                );
                let stroke: Vec<Vec2> = (0..=8)
                    .map(|i| {
                        let t = i as f32 / 8.0;
                        p(-0.85 + 1.4 * t, 0.78 - 0.14 * (t * PI).sin())
                    })
                    .collect();
                line(list, &stroke);
            }
            Icon::Volume => {
                list.disc(at, s * 0.34, colour, layer);
                for k in 0..8 {
                    let a = k as f32 / 8.0 * TAU;
                    line(list, &ring(at, s * 0.82, a, TAU / 16.0));
                }
            }
            Icon::Grab => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.647, 0.56),
                        p(-0.487, 0.49),
                        p(-0.353, 0.373),
                        p(-0.247, 0.21),
                        p(-0.167, 0.0),
                        p(-0.133, -0.12),
                        p(-0.1, -0.213),
                        p(-0.067, -0.28),
                        p(-0.033, -0.32),
                        p(0.0, -0.333),
                        p(0.033, -0.32),
                        p(0.067, -0.28),
                        p(0.1, -0.213),
                        p(0.133, -0.12),
                        p(0.167, 0.0),
                        p(0.247, 0.21),
                        p(0.353, 0.373),
                        p(0.487, 0.49),
                        p(0.647, 0.56),
                        p(0.833, 0.583),
                    ],
                );
                list.disc(p(0.0, -0.583), s * 0.183, colour, layer);
            }
            Icon::ElasticGrab => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.675, 0.56),
                        p(-0.533, 0.49),
                        p(-0.408, 0.373),
                        p(-0.3, 0.21),
                        p(-0.208, 0.0),
                        p(-0.16, -0.12),
                        p(-0.115, -0.213),
                        p(-0.073, -0.28),
                        p(-0.035, -0.32),
                        p(0.0, -0.333),
                        p(0.035, -0.32),
                        p(0.073, -0.28),
                        p(0.115, -0.213),
                        p(0.16, -0.12),
                        p(0.208, 0.0),
                        p(0.3, 0.21),
                        p(0.408, 0.373),
                        p(0.533, 0.49),
                        p(0.675, 0.56),
                        p(0.833, 0.583),
                    ],
                );
                list.disc(p(0.0, -0.583), s * 0.183, colour, layer);
                line(list, &ring(p(0.0, 0.083), s * 0.708, 2.443, 1.222));
                line(list, &ring(p(0.0, 0.083), s * 0.708, -0.524, 1.222));
            }
            Icon::Thumb => {
                line(list, &[p(-0.833, 0.583), p(0.833, 0.583)]);
                list.polygon(
                    &[
                        p(-0.667, 0.25),
                        p(-0.583, 0.0),
                        p(-0.333, -0.083),
                        p(0.083, -0.083),
                        p(0.167, 0.083),
                        p(0.083, 0.25),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(0.333, 0.083), p(0.75, 0.083)]);
                line(list, &[p(0.542, -0.125), p(0.75, 0.083), p(0.542, 0.292)]);
            }
            Icon::SnakeHook => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.65, 0.563),
                        p(-0.5, 0.503),
                        p(-0.383, 0.403),
                        p(-0.3, 0.263),
                        p(-0.25, 0.083),
                        p(-0.203, -0.16),
                        p(-0.13, -0.357),
                        p(-0.03, -0.507),
                        p(0.097, -0.61),
                        p(0.25, -0.667),
                        p(0.397, -0.653),
                        p(0.503, -0.613),
                        p(0.57, -0.547),
                        p(0.597, -0.453),
                        p(0.583, -0.333),
                        p(0.545, -0.248),
                        p(0.497, -0.193),
                        p(0.438, -0.168),
                        p(0.37, -0.173),
                        p(0.292, -0.208),
                    ],
                );
                line(list, &[p(0.083, 0.583), p(0.833, 0.583)]);
            }
            Icon::Nudge => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.643, 0.573),
                        p(-0.473, 0.543),
                        p(-0.323, 0.493),
                        p(-0.193, 0.423),
                        p(-0.083, 0.333),
                        p(0.017, 0.197),
                        p(0.117, 0.12),
                        p(0.217, 0.103),
                        p(0.317, 0.147),
                        p(0.417, 0.25),
                        p(0.46, 0.37),
                        p(0.523, 0.463),
                        p(0.607, 0.53),
                        p(0.71, 0.57),
                        p(0.833, 0.583),
                    ],
                );
                line(list, &[p(-0.75, -0.25), p(0.0, -0.25)]);
                line(list, &[p(-0.25, -0.5), p(0.0, -0.25), p(-0.25, 0.0)]);
            }
            Icon::Twist => {
                line(list, &ring(p(0.0, 0.0), s * 0.667, -1.047, 3.665));
                line(list, &ring(p(0.0, 0.0), s * 0.333, 2.094, 3.665));
                line(list, &[p(0.542, -0.733), p(0.333, -0.567), p(0.6, -0.433)]);
                list.disc(p(0.0, 0.0), s * 0.125, colour, layer);
            }
            Icon::Resize => {
                line(list, &ring(p(0.0, 0.0), s * 0.333, 0.0, TAU));
                line(list, &[p(0.292, -0.292), p(0.708, -0.708)]);
                line(
                    list,
                    &[p(0.417, -0.708), p(0.708, -0.708), p(0.708, -0.417)],
                );
                line(list, &[p(-0.292, 0.292), p(-0.708, 0.708)]);
                line(
                    list,
                    &[p(-0.417, 0.708), p(-0.708, 0.708), p(-0.708, 0.417)],
                );
            }
            Icon::Draw => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.707, 0.567),
                        p(-0.593, 0.517),
                        p(-0.493, 0.433),
                        p(-0.407, 0.317),
                        p(-0.333, 0.167),
                        p(-0.267, 0.032),
                        p(-0.2, -0.073),
                        p(-0.133, -0.148),
                        p(-0.067, -0.193),
                        p(0.0, -0.208),
                        p(0.067, -0.193),
                        p(0.133, -0.148),
                        p(0.2, -0.073),
                        p(0.267, 0.032),
                        p(0.333, 0.167),
                        p(0.407, 0.317),
                        p(0.493, 0.433),
                        p(0.593, 0.517),
                        p(0.707, 0.567),
                        p(0.833, 0.583),
                    ],
                );
            }
            Icon::Layer => {
                line(
                    list,
                    &[
                        p(-0.833, 0.583),
                        p(-0.458, 0.583),
                        p(-0.458, 0.0),
                        p(0.458, 0.0),
                        p(0.458, 0.583),
                        p(0.833, 0.583),
                    ],
                );
                line(list, &[p(-0.25, -0.333), p(0.25, -0.333)]);
            }
            Icon::Clay => {
                line(list, &[p(-0.833, 0.667), p(0.833, 0.667)]);
                list.polygon(
                    &[
                        p(-0.667, 0.208),
                        p(0.667, 0.208),
                        p(0.667, 0.458),
                        p(-0.667, 0.458),
                    ],
                    colour,
                    none,
                    layer,
                );
                list.polygon(
                    &[
                        p(-0.5, -0.183),
                        p(0.5, -0.183),
                        p(0.5, 0.067),
                        p(-0.5, 0.067),
                    ],
                    colour,
                    none,
                    layer,
                );
                list.polygon(
                    &[
                        p(-0.292, -0.575),
                        p(0.292, -0.575),
                        p(0.292, -0.325),
                        p(-0.292, -0.325),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Inflate => {
                line(
                    list,
                    &[
                        p(-0.833, 0.667),
                        p(-0.74, 0.653),
                        p(-0.66, 0.613),
                        p(-0.593, 0.547),
                        p(-0.54, 0.453),
                        p(-0.5, 0.333),
                        p(-0.427, 0.183),
                        p(-0.34, 0.067),
                        p(-0.24, -0.017),
                        p(-0.127, -0.067),
                        p(0.0, -0.083),
                        p(0.127, -0.067),
                        p(0.24, -0.017),
                        p(0.34, 0.067),
                        p(0.427, 0.183),
                        p(0.5, 0.333),
                        p(0.54, 0.453),
                        p(0.593, 0.547),
                        p(0.66, 0.613),
                        p(0.74, 0.653),
                        p(0.833, 0.667),
                    ],
                );
                line(list, &[p(0.0, -0.333), p(0.0, -0.75)]);
                line(list, &[p(-0.458, -0.167), p(-0.708, -0.5)]);
                line(list, &[p(0.458, -0.167), p(0.708, -0.5)]);
            }
            Icon::Blob => {
                list.disc(p(0.0, 0.0), s * 0.483, colour, layer);
                line(list, &[p(-0.833, 0.667), p(0.833, 0.667)]);
            }
            Icon::Crease => {
                line(
                    list,
                    &[
                        p(-0.833, -0.333),
                        p(-0.647, -0.32),
                        p(-0.487, -0.28),
                        p(-0.353, -0.213),
                        p(-0.247, -0.12),
                        p(-0.167, 0.0),
                        p(-0.12, 0.133),
                        p(-0.08, 0.267),
                        p(-0.047, 0.4),
                        p(-0.02, 0.533),
                        p(0.0, 0.667),
                        p(0.02, 0.533),
                        p(0.047, 0.4),
                        p(0.08, 0.267),
                        p(0.12, 0.133),
                        p(0.167, 0.0),
                        p(0.247, -0.12),
                        p(0.353, -0.213),
                        p(0.487, -0.28),
                        p(0.647, -0.32),
                        p(0.833, -0.333),
                    ],
                );
                list.disc(p(0.0, -0.625), s * 0.133, colour, layer);
            }
            Icon::Pinch => {
                line(list, &[p(-0.833, 0.0), p(-0.292, 0.0)]);
                line(list, &[p(-0.542, -0.25), p(-0.292, 0.0), p(-0.542, 0.25)]);
                line(list, &[p(0.833, 0.0), p(0.292, 0.0)]);
                line(list, &[p(0.542, -0.25), p(0.292, 0.0), p(0.542, 0.25)]);
                line(list, &[p(0.0, -0.708), p(0.0, 0.708)]);
            }
            Icon::Smooth => {
                line(
                    list,
                    &[
                        p(-0.833, -0.25),
                        p(-0.542, -0.708),
                        p(-0.25, -0.25),
                        p(0.083, -0.75),
                        p(0.417, -0.25),
                        p(0.833, -0.667),
                    ],
                );
                line(
                    list,
                    &[
                        p(-0.833, 0.5),
                        p(-0.693, 0.407),
                        p(-0.54, 0.36),
                        p(-0.373, 0.36),
                        p(-0.193, 0.407),
                        p(0.0, 0.5),
                        p(0.193, 0.593),
                        p(0.373, 0.64),
                        p(0.54, 0.64),
                        p(0.693, 0.593),
                        p(0.833, 0.5),
                    ],
                );
            }
            Icon::Flatten => {
                list.polygon(
                    &[
                        p(-0.75, 0.417),
                        p(0.75, 0.417),
                        p(0.75, 0.625),
                        p(-0.75, 0.625),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(-0.417, -0.708), p(-0.417, 0.042)]);
                line(
                    list,
                    &[p(-0.625, -0.167), p(-0.417, 0.042), p(-0.208, -0.167)],
                );
                line(list, &[p(0.417, -0.708), p(0.417, 0.042)]);
                line(list, &[p(0.208, -0.167), p(0.417, 0.042), p(0.625, -0.167)]);
            }
            Icon::Fill => {
                line(
                    list,
                    &[
                        p(-0.833, -0.333),
                        p(-0.417, -0.333),
                        p(0.0, 0.583),
                        p(0.417, -0.333),
                        p(0.833, -0.333),
                    ],
                );
                list.polygon(
                    &[p(-0.233, -0.125), p(0.233, -0.125), p(0.0, 0.375)],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Scrape => {
                line(
                    list,
                    &[
                        p(-0.833, 0.667),
                        p(-0.5, 0.667),
                        p(-0.25, 0.042),
                        p(0.25, 0.042),
                        p(0.5, 0.667),
                        p(0.833, 0.667),
                    ],
                );
                list.polygon(
                    &[
                        p(-0.75, -0.542),
                        p(0.583, -0.542),
                        p(0.75, -0.292),
                        p(-0.583, -0.292),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Points => {
                // A corner of a net, with its dots.
                line(list, &[p(-0.7, -0.45), p(0.05, -0.7), p(0.7, -0.2)]);
                line(list, &[p(-0.7, -0.45), p(-0.35, 0.55), p(0.55, 0.65)]);
                line(list, &[p(0.7, -0.2), p(0.55, 0.65)]);
                for at in [
                    p(-0.7, -0.45),
                    p(0.05, -0.7),
                    p(0.7, -0.2),
                    p(0.55, 0.65),
                    p(-0.35, 0.55),
                ] {
                    list.disc(at, s * 0.2, colour, layer);
                }
            }
            Icon::RelaxPoints => {
                list.disc(p(-0.708, -0.5), s * 0.133, colour, layer);
                list.disc(p(-0.458, -0.5), s * 0.133, colour, layer);
                list.disc(p(0.125, -0.5), s * 0.133, colour, layer);
                list.disc(p(0.708, -0.5), s * 0.133, colour, layer);
                line(list, &[p(0.0, -0.208), p(0.0, 0.167)]);
                line(list, &[p(-0.183, 0.0), p(0.0, 0.183), p(0.183, 0.0)]);
                list.disc(p(-0.708, 0.542), s * 0.133, colour, layer);
                list.disc(p(-0.233, 0.542), s * 0.133, colour, layer);
                list.disc(p(0.233, 0.542), s * 0.133, colour, layer);
                list.disc(p(0.708, 0.542), s * 0.133, colour, layer);
            }
            Icon::Sharpen => {
                line(
                    list,
                    &[
                        p(-0.833, -0.5),
                        p(-0.693, -0.58),
                        p(-0.54, -0.62),
                        p(-0.373, -0.62),
                        p(-0.193, -0.58),
                        p(0.0, -0.5),
                        p(0.193, -0.42),
                        p(0.373, -0.38),
                        p(0.54, -0.38),
                        p(0.693, -0.42),
                        p(0.833, -0.5),
                    ],
                );
                line(
                    list,
                    &[
                        p(-0.833, 0.667),
                        p(-0.542, 0.167),
                        p(-0.25, 0.667),
                        p(0.083, 0.083),
                        p(0.417, 0.667),
                        p(0.833, 0.208),
                    ],
                );
            }
            Icon::EraseShape => {
                list.polygon(
                    &[
                        p(-0.333, 0.208),
                        p(0.208, -0.625),
                        p(0.708, -0.292),
                        p(0.167, 0.542),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(
                    list,
                    &[
                        p(-0.333, 0.208),
                        p(-0.517, 0.483),
                        p(-0.017, 0.8),
                        p(0.167, 0.542),
                    ],
                );
                line(list, &[p(0.292, 0.792), p(0.833, 0.792)]);
            }
            Icon::SmoothShape => {
                line(list, &[p(-0.833, 0.667), p(-0.583, 0.667)]);
                line(list, &[p(-0.292, 0.667), p(-0.083, 0.667)]);
                line(list, &[p(0.167, 0.667), p(0.375, 0.667)]);
                line(list, &[p(0.625, 0.667), p(0.833, 0.667)]);
                line(
                    list,
                    &[
                        p(-0.75, 0.333),
                        p(-0.64, 0.063),
                        p(-0.51, -0.147),
                        p(-0.36, -0.297),
                        p(-0.19, -0.387),
                        p(0.0, -0.417),
                        p(0.19, -0.387),
                        p(0.36, -0.297),
                        p(0.51, -0.147),
                        p(0.64, 0.063),
                        p(0.75, 0.333),
                    ],
                );
            }
            Icon::AmplifyShape => {
                line(list, &[p(-0.833, 0.667), p(0.833, 0.667)]);
                line(
                    list,
                    &[
                        p(-0.583, 0.667),
                        p(-0.507, 0.487),
                        p(-0.41, 0.347),
                        p(-0.293, 0.247),
                        p(-0.157, 0.187),
                        p(0.0, 0.167),
                        p(0.157, 0.187),
                        p(0.293, 0.247),
                        p(0.41, 0.347),
                        p(0.507, 0.487),
                        p(0.583, 0.667),
                    ],
                );
                line(list, &[p(0.0, -0.125), p(0.0, -0.792)]);
                line(list, &[p(-0.25, -0.542), p(0.0, -0.792), p(0.25, -0.542)]);
            }
            Icon::CloneShape => {
                line(list, &ring(p(-0.292, -0.25), s * 0.5, 0.0, TAU));
                list.disc(p(0.292, 0.25), s * 0.483, colour, layer);
            }
            Icon::Mask => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                list.polygon(
                    &[
                        p(0.0, -0.75),
                        p(-0.375, -0.65),
                        p(-0.65, -0.375),
                        p(-0.75, 0.0),
                        p(-0.65, 0.375),
                        p(-0.375, 0.65),
                        p(0.0, 0.75),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Unmask => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &ring(p(0.0, 0.0), s * 0.333, 0.0, TAU));
            }
            Icon::SmoothMask => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                list.polygon(
                    &[
                        p(-0.7, -0.167),
                        p(-0.333, -0.167),
                        p(-0.333, 0.167),
                        p(-0.7, 0.167),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(0.0, -0.5), p(0.0, 0.5)]);
                line(list, &[p(0.375, -0.292), p(0.375, 0.292)]);
            }
            Icon::WeightAdd => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(-0.375, 0.0), p(0.375, 0.0)]);
                line(list, &[p(0.0, -0.375), p(0.0, 0.375)]);
            }
            Icon::WeightTake => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(-0.375, 0.0), p(0.375, 0.0)]);
            }
            Icon::WeightSet => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(-0.375, -0.183), p(0.375, -0.183)]);
                line(list, &[p(-0.375, 0.183), p(0.375, 0.183)]);
            }
            Icon::WeightScale => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(-0.267, -0.267), p(0.267, 0.267)]);
                line(list, &[p(0.267, -0.267), p(-0.267, 0.267)]);
            }
            Icon::WeightAverage => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                list.polygon(
                    &[
                        p(-0.733, 0.083),
                        p(0.733, 0.083),
                        p(0.65, 0.375),
                        p(0.375, 0.65),
                        p(0.0, 0.75),
                        p(-0.375, 0.65),
                        p(-0.65, 0.375),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::WeightRamp => {
                list.disc(p(-0.6, 0.567), s * 0.283, colour, layer);
                list.disc(p(0.017, -0.017), s * 0.2, colour, layer);
                list.disc(p(0.567, -0.533), s * 0.117, colour, layer);
                line(list, &[p(-0.383, 0.733), p(0.767, -0.333)]);
            }
            Icon::Flip => {
                list.polygon(
                    &[p(0.0, -0.833), p(0.583, -0.167), p(-0.583, -0.167)],
                    colour,
                    none,
                    layer,
                );
                line(
                    list,
                    &[
                        p(-0.583, 0.167),
                        p(0.0, 0.833),
                        p(0.583, 0.167),
                        p(-0.583, 0.167),
                    ],
                );
            }
            Icon::Pick => {
                list.disc(p(0.0, 0.0), s * 0.25, colour, layer);
                line(list, &ring(p(0.0, 0.0), s * 0.625, 0.349, 0.873));
                line(list, &ring(p(0.0, 0.0), s * 0.625, 1.92, 0.873));
                line(list, &ring(p(0.0, 0.0), s * 0.625, 3.491, 0.873));
                line(list, &ring(p(0.0, 0.0), s * 0.625, 5.061, 0.873));
                line(list, &[p(0.0, -0.875), p(0.0, -0.625)]);
                line(list, &[p(0.0, 0.625), p(0.0, 0.875)]);
                line(list, &[p(-0.875, 0.0), p(-0.625, 0.0)]);
                line(list, &[p(0.625, 0.0), p(0.875, 0.0)]);
            }
            Icon::Mirror => {
                list.polygon(
                    &[p(-0.208, -0.583), p(-0.208, 0.583), p(-0.833, 0.583)],
                    colour,
                    none,
                    layer,
                );
                line(
                    list,
                    &[
                        p(0.208, -0.583),
                        p(0.208, 0.583),
                        p(0.833, 0.583),
                        p(0.208, -0.583),
                    ],
                );
                line(list, &[p(0.0, -0.833), p(0.0, -0.583)]);
                line(list, &[p(0.0, -0.333), p(0.0, -0.083)]);
                line(list, &[p(0.0, 0.167), p(0.0, 0.417)]);
                line(list, &[p(0.0, 0.667), p(0.0, 0.833)]);
            }
            Icon::Wiggle => {
                list.disc(p(-0.5, 0.5), s * 0.25, colour, layer);
                line(list, &[p(-0.5, 0.5), p(0.25, -0.25)]);
                line(list, &ring(p(-0.5, 0.5), s * 1.292, -1.361, 0.384));
                line(list, &ring(p(-0.5, 0.5), s * 1.292, -0.593, 0.384));
                list.disc(p(0.292, -0.292), s * 0.167, colour, layer);
            }
            Icon::GoToPose => {
                list.disc(p(-0.583, 0.583), s * 0.2, colour, layer);
                line(list, &[p(-0.583, 0.583), p(0.75, 0.583)]);
                line(list, &[p(-0.583, 0.583), p(0.208, -0.542)]);
                line(list, &ring(p(-0.583, 0.583), s * 0.917, -0.873, 0.733));
                line(list, &[p(0.517, 0.083), p(0.308, 0.267), p(0.117, 0.05)]);
            }
            Icon::Neutral => {
                list.disc(p(0.0, -0.583), s * 0.217, colour, layer);
                line(list, &[p(-0.75, -0.083), p(0.75, -0.083)]);
                line(list, &[p(0.0, -0.375), p(0.0, 0.25)]);
                line(list, &[p(-0.375, 0.833), p(0.0, 0.25), p(0.375, 0.833)]);
            }
            Icon::InBetween => {
                list.polygon(
                    &[
                        p(-0.625, -0.333),
                        p(-0.333, 0.0),
                        p(-0.625, 0.333),
                        p(-0.917, 0.0),
                    ],
                    colour,
                    none,
                    layer,
                );
                list.polygon(
                    &[
                        p(0.625, -0.333),
                        p(0.917, 0.0),
                        p(0.625, 0.333),
                        p(0.333, 0.0),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(
                    list,
                    &[
                        p(0.0, -0.375),
                        p(0.333, 0.0),
                        p(0.0, 0.375),
                        p(-0.333, 0.0),
                        p(0.0, -0.375),
                    ],
                );
            }
            Icon::Combine => {
                line(list, &ring(p(-0.292, 0.0), s * 0.542, 0.0, TAU));
                line(list, &ring(p(0.292, 0.0), s * 0.542, 0.0, TAU));
                list.polygon(
                    &[
                        p(0.0, -0.45),
                        p(0.167, -0.233),
                        p(0.242, 0.0),
                        p(0.167, 0.233),
                        p(0.0, 0.45),
                        p(-0.167, 0.233),
                        p(-0.242, 0.0),
                        p(-0.167, -0.233),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::HoldOn => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(-0.208, -0.25), p(0.042, -0.417), p(0.042, 0.417)]);
            }
            Icon::NewShape => {
                line(
                    list,
                    &[
                        p(-0.833, 0.667),
                        p(-0.708, 0.65),
                        p(-0.6, 0.6),
                        p(-0.508, 0.517),
                        p(-0.433, 0.4),
                        p(-0.375, 0.25),
                        p(-0.307, 0.115),
                        p(-0.235, 0.01),
                        p(-0.16, -0.065),
                        p(-0.082, -0.11),
                        p(0.0, -0.125),
                        p(0.082, -0.11),
                        p(0.16, -0.065),
                        p(0.235, 0.01),
                        p(0.307, 0.115),
                        p(0.375, 0.25),
                        p(0.433, 0.4),
                        p(0.508, 0.517),
                        p(0.6, 0.6),
                        p(0.708, 0.65),
                        p(0.833, 0.667),
                    ],
                );
                line(list, &[p(0.458, -0.833), p(0.458, -0.25)]);
                line(list, &[p(0.167, -0.542), p(0.75, -0.542)]);
            }
            Icon::Cut => {
                for x in [-0.45, 0.45] {
                    line(list, &ring(p(x, 0.55), s * 0.26, 0.0, TAU));
                    line(list, &[p(x * 0.62, 0.34), p(-x * 0.9, -0.8)]);
                }
            }
            Icon::Copy => {
                line(
                    list,
                    &[
                        p(-0.417, 0.375),
                        p(-0.75, 0.375),
                        p(-0.75, -0.75),
                        p(0.375, -0.75),
                        p(0.375, -0.417),
                    ],
                );
                line(
                    list,
                    &[
                        p(-0.375, -0.375),
                        p(0.75, -0.375),
                        p(0.75, 0.75),
                        p(-0.375, 0.75),
                        p(-0.375, -0.375),
                    ],
                );
            }
            Icon::PasteAdd => {
                line(
                    list,
                    &[
                        p(-0.75, -0.75),
                        p(0.75, -0.75),
                        p(0.75, 0.75),
                        p(-0.75, 0.75),
                        p(-0.75, -0.75),
                    ],
                );
                line(list, &[p(-0.375, 0.0), p(0.375, 0.0)]);
                line(list, &[p(0.0, -0.375), p(0.0, 0.375)]);
            }
            Icon::PasteOver => {
                line(
                    list,
                    &[
                        p(-0.75, -0.75),
                        p(0.75, -0.75),
                        p(0.75, 0.75),
                        p(-0.75, 0.75),
                        p(-0.75, -0.75),
                    ],
                );
                list.polygon(
                    &[
                        p(-0.417, -0.417),
                        p(0.417, -0.417),
                        p(0.417, 0.417),
                        p(-0.417, 0.417),
                    ],
                    colour,
                    none,
                    layer,
                );
            }
            Icon::Stray => {
                list.disc(p(-0.417, 0.25), s * 0.2, colour, layer);
                list.disc(p(0.042, 0.542), s * 0.2, colour, layer);
                list.disc(p(-0.458, 0.708), s * 0.167, colour, layer);
                list.disc(p(0.0, 0.042), s * 0.15, colour, layer);
                list.disc(p(0.583, -0.583), s * 0.15, colour, layer);
                line(list, &ring(p(0.583, -0.583), s * 0.333, 0.0, TAU));
            }
            Icon::Normalise => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                line(list, &[p(0.0, 0.0), p(0.0, -0.75)]);
                line(list, &[p(0.0, 0.0), p(0.65, 0.375)]);
                line(list, &[p(0.0, 0.0), p(-0.65, 0.375)]);
            }
            Icon::OneJoint => {
                line(list, &ring(p(0.0, 0.0), s * 0.75, 0.0, TAU));
                list.disc(p(0.0, 0.0), s * 0.375, colour, layer);
            }
            Icon::AllJoints => {
                list.disc(p(0.0, -0.417), s * 0.333, colour, layer);
                line(list, &ring(p(-0.458, 0.375), s * 0.333, 0.0, TAU));
                line(list, &ring(p(0.458, 0.375), s * 0.333, 0.0, TAU));
                list.disc(p(0.458, 0.375), s * 0.125, colour, layer);
            }
            Icon::Contours => {
                line(list, &ring(p(0.0, 0.0), s * 0.833, 0.0, TAU));
                line(list, &ring(p(0.0, 0.0), s * 0.517, 0.0, TAU));
                line(list, &ring(p(0.0, 0.0), s * 0.2, 0.0, TAU));
            }
            Icon::OtherHand => {
                list.disc(p(-0.583, 0.0), s * 0.25, colour, layer);
                line(list, &ring(p(0.583, 0.0), s * 0.25, 0.0, TAU));
                line(list, &[p(-0.208, -0.333), p(0.25, -0.333)]);
                line(list, &[p(0.067, -0.517), p(0.25, -0.333), p(0.067, -0.15)]);
                line(list, &[p(0.208, 0.333), p(-0.25, 0.333)]);
                line(list, &[p(-0.067, 0.15), p(-0.25, 0.333), p(-0.067, 0.517)]);
            }
            Icon::Rename => {
                list.polygon(
                    &[
                        p(0.375, -0.792),
                        p(0.792, -0.375),
                        p(-0.25, 0.667),
                        p(-0.667, 0.25),
                    ],
                    colour,
                    none,
                    layer,
                );
                line(list, &[p(-0.7, 0.4), p(-0.792, 0.792), p(-0.4, 0.7)]);
            }
        }
    }
}

/// Points round a circle from `start` over `sweep` radians, clockwise on
/// screen from the +x axis.
fn ring(centre: Vec2, radius: f32, start: f32, sweep: f32) -> Vec<Vec2> {
    let steps = ((sweep.abs() / TAU) * 24.0).ceil().max(4.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = start + sweep * i as f32 / steps as f32;
            Vec2::new(centre.x + radius * a.cos(), centre.y + radius * a.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_get_the_icon_of_their_last_word() {
        assert_eq!(Icon::for_command("gizmo.translate"), Icon::Move);
        assert_eq!(Icon::for_command("gizmo.rotate"), Icon::Rotate);
        assert_eq!(Icon::for_command("graph_editor.toggle"), Icon::Curve);
        assert_eq!(Icon::for_command("toggle"), Icon::Eye);
        assert_eq!(Icon::for_command("graph_editor.delete"), Icon::Cross);
        assert_eq!(Icon::for_command("graph_editor"), Icon::Curve);
        assert_eq!(Icon::for_command("playback.key"), Icon::Key);
        assert_eq!(Icon::for_command("ikfk.switch"), Icon::Switch);
        assert_eq!(Icon::for_command("space_switch.2"), Icon::Switch);
        assert_eq!(Icon::for_command("workspace.rig.rig"), Icon::Tiles);
        assert_eq!(Icon::for_command("more"), Icon::More);
        assert_eq!(Icon::for_command("unheard.of"), Icon::Dot);
    }

    #[test]
    fn every_icon_draws_inside_its_box() {
        let all = [
            Icon::Dot,
            Icon::Move,
            Icon::Rotate,
            Icon::Scale,
            Icon::Select,
            Icon::Key,
            Icon::Play,
            Icon::Stop,
            Icon::Skip,
            Icon::Loop,
            Icon::Clock,
            Icon::Tiles,
            Icon::Picker,
            Icon::Switch,
            Icon::Axes,
            Icon::Sliders,
            Icon::Layers,
            Icon::Curve,
            Icon::Cross,
            Icon::Plus,
            Icon::Minus,
            Icon::Frame,
            Icon::Search,
            Icon::List,
            Icon::Eye,
            Icon::Lock,
            Icon::Nodes,
            Icon::Shape,
            Icon::Magnet,
            Icon::Save,
            Icon::More,
            Icon::Bone,
            Icon::Relax,
            Icon::Cloth,
            Icon::Brush,
            Icon::Volume,
            Icon::Grab,
            Icon::ElasticGrab,
            Icon::Thumb,
            Icon::SnakeHook,
            Icon::Nudge,
            Icon::Twist,
            Icon::Resize,
            Icon::Draw,
            Icon::Layer,
            Icon::Clay,
            Icon::Inflate,
            Icon::Blob,
            Icon::Crease,
            Icon::Pinch,
            Icon::Smooth,
            Icon::Flatten,
            Icon::Fill,
            Icon::Scrape,
            Icon::Points,
            Icon::RelaxPoints,
            Icon::Sharpen,
            Icon::EraseShape,
            Icon::SmoothShape,
            Icon::AmplifyShape,
            Icon::CloneShape,
            Icon::Mask,
            Icon::Unmask,
            Icon::SmoothMask,
            Icon::WeightAdd,
            Icon::WeightTake,
            Icon::WeightSet,
            Icon::WeightScale,
            Icon::WeightAverage,
            Icon::WeightRamp,
            Icon::Flip,
            Icon::Pick,
            Icon::Mirror,
            Icon::Wiggle,
            Icon::GoToPose,
            Icon::Neutral,
            Icon::InBetween,
            Icon::Combine,
            Icon::HoldOn,
            Icon::NewShape,
            Icon::Copy,
            Icon::PasteAdd,
            Icon::PasteOver,
            Icon::Stray,
            Icon::Normalise,
            Icon::OneJoint,
            Icon::AllJoints,
            Icon::Contours,
            Icon::OtherHand,
            Icon::Rename,
            Icon::Undo,
            Icon::Unlock,
            Icon::Cut,
        ];
        for icon in all {
            let mut list = DrawList::default();
            icon.draw(
                &mut list,
                Vec2::new(100.0, 100.0),
                20.0,
                Rgba::new(1.0, 1.0, 1.0, 1.0),
                3,
            );
            assert!(!list.prims.is_empty(), "{icon:?} draws something");
            assert!(list.prims.iter().all(|p| p.layer == 3));
            for xy in list.points.chunks(2) {
                assert!(
                    (xy[0] - 100.0).abs() <= 11.0 && (xy[1] - 100.0).abs() <= 11.0,
                    "{icon:?} at {xy:?}"
                );
            }
        }
    }
}
