//! What a property opens into: a surface to move its value on.
//!
//! Every value type gets the motion it is made of. A number slides along a
//! ruler; a vector is a lane an axis beside a figure that moves them
//! together (a place is carried in the plane of the screen, a rotation is
//! turned as a ball, a scale is stretched); a colour is picked off a wheel;
//! a token is flicked through its choices; a flag is thrown over; the
//! digits in a name are turned; what a relationship names is dragged about
//! or flung off, and a wire is pulled out to add to it; an array is a wave to
//! pull on, each of its elements having the surface of its own type.
//!
//! A pad holds the value while a hand has it and says what became of it
//! ([`Edit`]); it writes nothing itself.

use super::feel::{self, Feel, Scrub};
use super::ink::{self, middle};
use super::sculpt::Sculpt;
use super::wave::{Pull, Wave};
use ovrig_overlay::Spring;
use ovrig_scene::Scene;
use ovrig_types::math::{self, RotationOrder, Vec3};
use ovrig_types::{
    font, Matrix4, PathId, PropertyInfo, Rect, Rgba, ValueForm, ValueInfo, ValueType, Vec2,
    IDENTITY,
};
use ovrig_viewport::ViewState;

/// A lane's height: a finger's.
pub const LANE: f32 = 40.0;
/// A row of a list.
pub const ROW: f32 = 44.0;
/// Pixels between two choices of a drum, and across a strip.
pub(super) const NOTCH: f32 = 34.0;
const STRIP_NOTCH: f32 = 72.0;
/// A figure's side.
pub(super) const FIGURE: f32 = 132.0;
pub(super) const WAVE: f32 = 116.0;
/// How far a row is dragged aside before letting go drops it.
pub const FLING: f32 = 96.0;
/// Pixels to turn a digit by one.
const DIGIT: f32 = 14.0;

/// The surface a value is moved on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    /// A lever thrown one way or the other.
    Lever,
    /// One number on a ruler.
    Tape,
    /// A lane a number.
    Lanes,
    /// A matrix's numbers.
    Cells,
    /// Choices to flick through.
    Drum,
    /// A text, its digits to be turned.
    Words,
    /// Names in order.
    List,
    /// Nothing a hand can move.
    Blank,
}

/// What moves a value's numbers together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    /// A place, carried in the plane of the screen.
    Move,
    /// Angles, turned as a ball.
    Turn(RotationOrder),
    /// A scale, stretched.
    Size,
    /// A direction, aimed.
    Aim,
    /// Two numbers, one across and one up.
    Slide,
    /// A quaternion, turned as a ball.
    Spin,
    /// A matrix: turned as a ball, moved and stretched.
    Frame,
    /// A colour off a wheel.
    Wheel,
}

/// Something on the editor a hand can take hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The editor between everything else: drags scroll it.
    Deck,
    /// Its title, which carries it.
    Title,
    /// Puts it away.
    Close,
    /// Shows the properties nothing authors.
    More,
    /// A closed property, by its place in the list.
    Strip(usize),
    /// Whether a property's edits are keys.
    Dot(usize),
    /// A number.
    Lane(usize),
    /// A flag's lever.
    Lever,
    /// What moves the numbers together.
    Figure,
    /// The ring round a ball, which rolls it.
    Rim,
    /// Carries a matrix.
    Mover,
    /// Stretches a matrix.
    Sizer,
    /// The choices.
    Drum,
    /// A text.
    Words,
    /// A run of digits in it.
    Run(usize),
    /// An array's wave.
    Wave,
    /// Which of it is shown.
    Window,
    /// Which element is chosen.
    Index,
    /// How long the array is.
    Length,
    /// A row of a list.
    Row(usize),
    /// Adds a row.
    Add,
    /// Pulls a wire out.
    Wire,
    /// Whether edits are keys, on the open pad.
    Key,
    /// Takes the edit target's opinion away.
    Reset,
    /// Opens the keyboard.
    Type,
    /// A brush.
    Brush(usize),
    /// How far it reaches, and how firm it is.
    Reach,
}

impl Part {
    /// A part by the name a script gives it.
    pub fn named(name: &str) -> Option<Part> {
        let (word, n) = match name.split_once(':') {
            Some((word, n)) => (word, n.parse::<usize>().ok()),
            None => (name, None),
        };
        Some(match (word, n) {
            ("title", None) => Part::Title,
            ("close", None) => Part::Close,
            ("more", None) => Part::More,
            ("lane", Some(n)) => Part::Lane(n),
            ("lever", None) => Part::Lever,
            ("figure", None) => Part::Figure,
            ("rim", None) => Part::Rim,
            ("mover", None) => Part::Mover,
            ("sizer", None) => Part::Sizer,
            ("drum", None) => Part::Drum,
            ("words", None) => Part::Words,
            ("run", Some(n)) => Part::Run(n),
            ("wave", None) => Part::Wave,
            ("window", None) => Part::Window,
            ("index", None) => Part::Index,
            ("length", None) => Part::Length,
            ("row", Some(n)) => Part::Row(n),
            ("add", None) => Part::Add,
            ("wire", None) => Part::Wire,
            ("key", None) => Part::Key,
            ("reset", None) => Part::Reset,
            ("type", None) => Part::Type,
            ("brush", Some(n)) => Part::Brush(n),
            ("reach", None) => Part::Reach,
            _ => return None,
        })
    }
}

/// What a drag came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The whole value's numbers.
    Numbers(Vec<f64>),
    /// Some elements of an array, and their numbers.
    Elements(Vec<u32>, Vec<f64>),
    /// The text, or every entry's.
    Texts(Vec<String>),
    /// What a relationship or a connection names.
    Links(Vec<PathId>),
}

/// Something a relationship or a connection names.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// It.
    pub path: PathId,
    /// Its name, and its prim's for a property.
    pub name: String,
}

/// Where a hand is, and how it presses.
#[derive(Clone, Copy)]
pub struct Hand<'a> {
    /// Viewport pixels.
    pub at: Vec2,
    /// Pressed hard, or J held: whole steps.
    pub firm: bool,
    /// Seconds.
    pub time: f64,
    /// The view.
    pub view: &'a ViewState,
}

/// Where a value's space is in the world.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// The value's space to the world.
    frame: Matrix4,
    back: Matrix4,
    /// What is carried, in the world.
    anchor: Vec3,
}

#[derive(Debug)]
pub(super) enum Grip {
    /// One number, or all of them together.
    Scrub(Vec<(usize, Scrub)>),
    Lever {
        was: bool,
        from: Vec2,
    },
    Figure {
        part: Part,
        from: Vec2,
        last: Vec2,
        start: Vec<f64>,
        /// Turned so far, in the value's own space.
        turned: Box<Matrix4>,
        place: Box<Place>,
        /// Travel so far, for a slide: slower than the hand when it creeps.
        travel: [f64; 2],
        time: f64,
    },
    Wheel,
    /// A closed colour going round its hues.
    Hue {
        from: Vec2,
        hue: f32,
    },
    Drum {
        from: f32,
        start: Vec2,
        last: Vec2,
        time: f64,
        speed: f32,
        across: bool,
    },
    Digits {
        run: (usize, usize),
        text: String,
        /// Turned as the wheel of a lock is, up for more; a strip's go by
        /// its length instead.
        wheel: bool,
        scrub: Scrub,
    },
    Wave {
        pull: Pull,
        from: Vec2,
        reach: f32,
        /// A pixel's worth of the lane.
        unit: f64,
        /// What the wave is drawn between.
        range: (f64, f64),
    },
    Window {
        from: Vec2,
        window: (f64, f64),
    },
    Index(Scrub),
    Length {
        from: Vec2,
        before: Vec<f64>,
    },
    Row {
        n: usize,
        from: Vec2,
        by: Vec2,
    },
    Wire,
    Reach {
        from: Vec2,
        reach: f32,
        firmness: f32,
    },
}

/// A property opened.
#[derive(Debug)]
pub struct Pad {
    /// The property.
    pub property: PropertyInfo,
    /// Its type.
    pub ty: ValueType,
    /// How its value is laid out.
    pub info: ValueInfo,
    /// The surface.
    pub body: Body,
    /// What moves its numbers together.
    pub figure: Option<Figure>,
    /// The numbers in hand: the value's, or the chosen element's.
    pub numbers: Vec<f64>,
    /// The text, or every entry's.
    pub texts: Vec<String>,
    /// What the text is picked from.
    pub choices: Vec<String>,
    /// What it names.
    pub links: Vec<Link>,
    /// An array's numbers.
    pub wave: Option<Wave>,
    /// The chosen element.
    pub element: usize,
    /// The elements shown, from and to.
    pub(super) window: (f64, f64),
    /// How wide a pull on the wave is, in pixels.
    pub(super) width: f32,
    /// The hue a grey keeps.
    hue: f32,
    pub(super) grip: Option<Grip>,
    pub(super) lever: Spring,
    pub(super) drum: Spring,
    /// The ruler's scale, as the logarithm of pixels to a unit.
    pub(super) scale: Spring,
    /// How each lane is lit.
    pub(super) lit: [Spring; 4],
    /// Rows on their way to their places.
    pub(super) rows: Vec<Spring>,
    /// How far past the end of its range a lane's ruler has been pulled.
    slack: (usize, Spring),
}

/// A value as a hand has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown<'a> {
    /// All of a value that is no array.
    Numbers(&'a [f64]),
    /// An array, and the elements the hand has moved.
    Array {
        /// Every number, with those of the elements in hand or without.
        all: &'a [f64],
        /// The elements.
        moved: Vec<u32>,
        /// Every number of each.
        values: Vec<f64>,
    },
    /// The text, or every entry's.
    Texts(&'a [String]),
}

/// The name past its namespaces: `translate` of `xformOp:translate`.
pub fn leaf(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// What a property opens into, from its type and its name.
pub fn surface_of(name: &str, ty: ValueType, choices: usize) -> (Body, Option<Figure>) {
    let word = name.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| word.contains(w));
    match ty.form {
        ValueForm::Flag => (Body::Lever, None),
        ValueForm::Whole | ValueForm::Real | ValueForm::Time => (Body::Tape, None),
        ValueForm::Point => (Body::Lanes, Some(Figure::Move)),
        ValueForm::Direction => (Body::Lanes, Some(Figure::Aim)),
        ValueForm::Colour => (Body::Lanes, Some(Figure::Wheel)),
        ValueForm::Quaternion => (Body::Lanes, Some(Figure::Spin)),
        ValueForm::Matrix => (Body::Cells, Some(Figure::Frame)),
        ValueForm::Vector if ty.stride == 2 => (Body::Lanes, Some(Figure::Slide)),
        ValueForm::Vector if ty.stride == 3 => {
            let figure = if says(&["rotate"]) {
                // `xformOp:rotateXYZ`, with a suffix or without.
                let order = name
                    .split(':')
                    .find_map(|part| RotationOrder::parse(part.strip_prefix("rotate")?));
                Figure::Turn(order.unwrap_or_default())
            } else if says(&["translate", "pivot", "position", "offset", "center"]) {
                Figure::Move
            } else {
                Figure::Size
            };
            (Body::Lanes, Some(figure))
        }
        ValueForm::Vector => (Body::Lanes, None),
        ValueForm::Token | ValueForm::Text | ValueForm::Asset if ty.array => (Body::List, None),
        ValueForm::Token | ValueForm::Asset if choices > 1 => (Body::Drum, None),
        ValueForm::Token | ValueForm::Text | ValueForm::Asset => (Body::Words, None),
        ValueForm::Other => (Body::Blank, None),
    }
}

/// The numbers a value starts from where the stage has none.
fn nothing(name: &str, ty: ValueType) -> Vec<f64> {
    let mut out = vec![0.0; ty.stride];
    match ty.form {
        ValueForm::Matrix => {
            let side = (ty.stride as f64).sqrt() as usize;
            for i in 0..side {
                out[i * side + i] = 1.0;
            }
        }
        ValueForm::Quaternion => out[0] = 1.0,
        ValueForm::Direction => out[1] = 1.0,
        ValueForm::Vector if name.contains("scale") => out.fill(1.0),
        _ => {}
    }
    out
}

/// A quaternion, real part first, as a rotation.
pub fn quat_matrix(q: &[f64]) -> Matrix4 {
    let l = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if l < 1e-12 {
        return IDENTITY;
    }
    let [w, x, y, z] = [q[0] / l, q[1] / l, q[2] / l, q[3] / l];
    let mut m = IDENTITY;
    // Rows are where the axes go.
    let rows = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    for (i, row) in rows.iter().enumerate() {
        m[i * 4..i * 4 + 3].copy_from_slice(row);
    }
    m
}

/// [`quat_matrix`] the other way, on the side of `near` that is closer.
pub fn matrix_quat(m: &Matrix4, near: &[f64]) -> [f64; 4] {
    let r = |i: usize, j: usize| m[i * 4 + j];
    let trace = r(0, 0) + r(1, 1) + r(2, 2);
    let mut q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            0.25 * s,
            (r(1, 2) - r(2, 1)) / s,
            (r(2, 0) - r(0, 2)) / s,
            (r(0, 1) - r(1, 0)) / s,
        ]
    } else if r(0, 0) > r(1, 1) && r(0, 0) > r(2, 2) {
        let s = (1.0 + r(0, 0) - r(1, 1) - r(2, 2)).sqrt() * 2.0;
        [
            (r(1, 2) - r(2, 1)) / s,
            0.25 * s,
            (r(0, 1) + r(1, 0)) / s,
            (r(2, 0) + r(0, 2)) / s,
        ]
    } else if r(1, 1) > r(2, 2) {
        let s = (1.0 + r(1, 1) - r(0, 0) - r(2, 2)).sqrt() * 2.0;
        [
            (r(2, 0) - r(0, 2)) / s,
            (r(0, 1) + r(1, 0)) / s,
            0.25 * s,
            (r(1, 2) + r(2, 1)) / s,
        ]
    } else {
        let s = (1.0 + r(2, 2) - r(0, 0) - r(1, 1)).sqrt() * 2.0;
        [
            (r(0, 1) - r(1, 0)) / s,
            (r(2, 0) + r(0, 2)) / s,
            (r(1, 2) + r(2, 1)) / s,
            0.25 * s,
        ]
    };
    if near.len() == 4 && q.iter().zip(near).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
        q = q.map(|v| -v);
    }
    q
}

/// The turn a drag of `(dx, dy)` pixels gives a ball of `radius`, in the
/// world: its front goes with the hand.
fn rolled(view: &ViewState, dx: f32, dy: f32, radius: f32) -> Matrix4 {
    let camera = &view.camera.world_from_camera;
    let (right, up) = (math::axis(camera, 0), math::axis(camera, 1));
    let far = dx.hypot(dy);
    if far < 1e-4 {
        return IDENTITY;
    }
    let axis = math::add(
        math::scaled(up, f64::from(dx)),
        math::scaled(right, f64::from(dy)),
    );
    math::axis_rotation(axis, f64::from(far / radius).to_degrees())
}

/// A square matrix's rows and columns as a 4x4's.
pub(super) fn widened(numbers: &[f64]) -> Matrix4 {
    let mut m = IDENTITY;
    let side = (numbers.len() as f64).sqrt() as usize;
    for i in 0..side {
        for j in 0..side {
            m[i * 4 + j] = numbers[i * side + j];
        }
    }
    m
}

fn narrowed(m: &Matrix4, len: usize) -> Vec<f64> {
    let side = (len as f64).sqrt() as usize;
    (0..len).map(|n| m[n / side * 4 + n % side]).collect()
}

/// Rounds off what a ball or a drag across the screen leaves in the last
/// places.
fn neat(v: f64, per: f64) -> f64 {
    (v * per).round() / per
}

/// Rounds off all but six figures of a number, however small it is.
fn brief(v: f64) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    let per = 10f64.powf(5.0 - v.abs().log10().floor());
    (v * per).round() / per
}

impl Pad {
    /// Opens a property. A long array is read whole; [`Pad::glance`] leaves
    /// it be.
    pub fn open(scene: &mut dyn Scene, property: &PropertyInfo) -> Pad {
        let mut pad = Pad::glance(scene, property);
        if pad.ty.array && pad.ty.numeric() {
            pad.read_wave(scene);
        }
        pad
    }

    /// A property's value to move without opening it.
    pub fn glance(scene: &mut dyn Scene, property: &PropertyInfo) -> Pad {
        let ty = ValueType::parse(&property.type_name);
        let info = scene.value_info(property.path).unwrap_or(ValueInfo {
            stride: ty.stride as u32,
            length: 1,
            array: ty.array,
            ..ValueInfo::default()
        });
        let choices = if ty.text() && !ty.array {
            scene.value_choices(property.path)
        } else {
            Vec::new()
        };
        let (mut body, figure) = surface_of(&property.name, ty, choices.len());
        if property.relationship {
            body = Body::List;
        }
        let mut pad = Pad {
            property: property.clone(),
            ty,
            info,
            body,
            figure,
            numbers: nothing(&property.name, ty),
            texts: Vec::new(),
            choices,
            links: Vec::new(),
            wave: None,
            element: 0,
            window: (0.0, 0.0),
            width: 30.0,
            hue: 0.0,
            grip: None,
            lever: Spring::new(0.0).lively(),
            drum: Spring::new(0.0),
            scale: Spring::new(0.0),
            lit: [Spring::new(0.0); 4],
            rows: Vec::new(),
            slack: (0, Spring::new(0.0).lively()),
        };
        pad.read(scene);
        pad.lever.put(pad.lever.to);
        pad.drum.put(pad.drum.to);
        pad.scale.put(pad.scale.to);
        pad
    }

    /// Reads the value again, a hand not being on it.
    pub fn read(&mut self, scene: &mut dyn Scene) {
        if self.grip.is_some() {
            return;
        }
        let path = self.property.path;
        self.links = scene
            .property_links(path)
            .into_iter()
            .map(|path| {
                let text = scene.path_text(path).unwrap_or_default();
                let name = text.rsplit('/').next().unwrap_or(&text).to_string();
                Link { path, name }
            })
            .collect();
        if self.property.relationship {
            return;
        }
        if let Some(info) = scene.value_info(path) {
            self.info = info;
        }
        if self.ty.numeric() && !self.ty.array {
            if let Some(numbers) = scene
                .attribute_value(path)
                .filter(|n| n.len() == self.ty.stride)
            {
                self.numbers = numbers;
            }
        }
        // An array of one shows it, as a mesh's one colour does.
        if self.ty.numeric() && self.ty.array && self.info.length == 1 && self.wave.is_none() {
            if let Some(numbers) = scene.attribute_value(path) {
                self.numbers = numbers;
            }
        }
        if self.ty.text() {
            self.texts = scene.value_texts(path).unwrap_or_default();
            if !self.ty.array {
                self.choices = scene.value_choices(path);
                self.body = surface_of(&self.property.name, self.ty, self.choices.len()).0;
            }
        }
        self.settle();
    }

    /// Reads an array's numbers.
    pub fn read_wave(&mut self, scene: &mut dyn Scene) {
        let numbers = scene
            .attribute_value(self.property.path)
            .unwrap_or_default();
        self.info = scene.value_info(self.property.path).unwrap_or(self.info);
        let before = self.wave.as_ref().map(Wave::len);
        let wave = Wave::new(self.ty.stride, numbers);
        let len = wave.len();
        if before != Some(len) {
            self.window = (0.0, len as f64);
        }
        self.element = self.element.min(len.saturating_sub(1));
        self.wave = Some(wave);
        self.choose(self.element);
        self.settle();
    }

    /// Takes in what a stroke over the mesh moved, an array of its points
    /// being open.
    pub fn follow(&mut self, moved: &[u32], points: &[f32]) {
        if let Some(wave) = &mut self.wave {
            if wave.stride() == 3 && wave.len() * 3 == points.len() {
                wave.take(moved, points);
            }
        }
        self.choose(self.element);
    }

    /// Chooses an element of an array.
    pub fn choose(&mut self, element: usize) {
        if let Some(wave) = &self.wave {
            self.element = element.min(wave.len().saturating_sub(1));
            let numbers = wave.element(self.element);
            if !numbers.is_empty() {
                self.numbers = numbers.to_vec();
            }
        }
    }

    /// Sends everything that moves by itself to where the value is.
    fn settle(&mut self) {
        if self.ty.form == ValueForm::Flag {
            self.lever.aim(if self.numbers.first() >= Some(&0.5) {
                1.0
            } else {
                0.0
            });
        }
        if let Some(n) = self.chosen() {
            self.drum.aim(n as f32);
        }
        if let Some(v) = self.numbers.first() {
            let feel = self.feel(0, *v);
            self.scale.aim((1.0 / feel.rate).max(1e-9).ln() as f32);
        }
        if self.ty.form == ValueForm::Colour {
            let [h, s, _] = self.hsv();
            if s > 1e-4 {
                self.hue = h;
            }
        }
    }

    /// The choice the text is, among the choices.
    fn chosen(&self) -> Option<usize> {
        let now = self.texts.first()?;
        self.choices.iter().position(|c| c == now)
    }

    /// Whether the hand on it moves a number, a figure or a wave: what a
    /// preview has something to show of.
    pub fn moving(&self) -> bool {
        !matches!(
            self.grip,
            None | Some(Grip::Window { .. } | Grip::Index(_) | Grip::Reach { .. } | Grip::Wire)
        )
    }

    /// Whether a wire is being pulled from it.
    pub fn wiring(&self) -> bool {
        matches!(self.grip, Some(Grip::Wire))
    }

    fn feel(&self, lane: usize, value: f64) -> Feel {
        let mut feel = Feel::of(&self.property.name, self.ty, value, &self.info);
        // A matrix's last row is a place and the rest are shares of one.
        if self.ty.form == ValueForm::Matrix && lane < 12 {
            feel.rate = 1.0 / 200.0;
        }
        feel
    }

    /// The number a lane shows: a colour's first is how bright it is.
    pub(super) fn lane_value(&self, lane: usize) -> f64 {
        if self.ty.form == ValueForm::Colour {
            if lane == 0 {
                return f64::from(self.hsv()[2]);
            }
            return self.numbers.get(lane - 1).copied().unwrap_or(0.0);
        }
        self.numbers.get(lane).copied().unwrap_or(0.0)
    }

    /// The number a lane's ruler is at: past the value where a hand pulls
    /// on the end of its range.
    pub(super) fn ruled(&self, lane: usize) -> f64 {
        let (at, slack) = &self.slack;
        let past = if *at == lane { slack.at } else { 0.0 };
        self.lane_value(lane) + f64::from(past)
    }

    fn set_lane(&mut self, lane: usize, value: f64) {
        match self.ty.form {
            ValueForm::Colour if lane == 0 => {
                let [_, s, _] = self.hsv();
                self.set_hsv([self.hue, s, value.max(0.0) as f32]);
            }
            ValueForm::Colour => self.numbers[lane - 1] = value,
            _ => self.numbers[lane] = value,
        }
        if self.ty.form == ValueForm::Quaternion {
            let l = self.numbers.iter().map(|v| v * v).sum::<f64>().sqrt();
            if l > 1e-9 {
                for v in &mut self.numbers {
                    *v = neat(*v / l, 1e6);
                }
            }
        }
    }

    pub(super) fn lane_count(&self) -> usize {
        match self.ty.form {
            ValueForm::Colour => self.numbers.len() + 1,
            _ => self.numbers.len(),
        }
    }

    pub(super) fn lane_look(&self, lane: usize) -> (&'static str, Rgba) {
        let names: &[&str] = match self.ty.form {
            ValueForm::Colour => &["light", "r", "g", "b", "a"],
            ValueForm::Quaternion => &["w", "x", "y", "z"],
            ValueForm::Vector if self.property.type_name.starts_with("texCoord") => {
                &["u", "v", "w"]
            }
            _ => &["x", "y", "z", "w"],
        };
        let colour = match self.ty.form {
            ValueForm::Colour if lane == 0 => ink::TEXT,
            ValueForm::Colour => ink::LANES[(lane - 1).min(3)],
            ValueForm::Quaternion if lane == 0 => ink::LANES[3],
            ValueForm::Quaternion => ink::LANES[(lane - 1).min(3)],
            _ if self.numbers.len() == 1 => ink::TEXT,
            _ => ink::LANES[lane.min(3)],
        };
        (names.get(lane).copied().unwrap_or(""), colour)
    }

    /// A colour's hue, saturation and brightness as a display has them.
    pub(super) fn hsv(&self) -> [f32; 3] {
        let c = |k: usize| ink::display(self.numbers.get(k).copied().unwrap_or(0.0) as f32);
        ink::to_hsv([c(0), c(1), c(2)], self.hue)
    }

    fn set_hsv(&mut self, [h, s, v]: [f32; 3]) {
        let rgb = ink::hsv(h, s, v);
        for (n, c) in self.numbers.iter_mut().zip(rgb) {
            *n = neat(f64::from(ink::linear(c)), 1e4);
        }
    }

    /// A colour as a display shows it, its brightest channel at most 1.
    pub fn swatch(&self) -> Rgba {
        let c = |k: usize| {
            ink::display(self.numbers.get(k).copied().unwrap_or(0.0) as f32).clamp(0.0, 1.0)
        };
        Rgba::new(c(0), c(1), c(2), 1.0)
    }

    /// Whether the array is one that has to stay as long as it is: a mesh's
    /// points and faces go by each other's numbers.
    pub(super) fn fixed_length(&self) -> bool {
        matches!(
            self.property.name.as_str(),
            "points" | "normals" | "velocities" | "accelerations"
        ) || self.property.name.starts_with("faceVertex")
    }

    /// Whether the wave is drawn: an array of one is its one element.
    pub(super) fn waves(&self) -> bool {
        self.wave.as_ref().is_some_and(|w| w.len() != 1)
    }

    fn place(&self, scene: &mut dyn Scene) -> Place {
        let path = scene.path_text(self.property.path).unwrap_or_default();
        let prim = path.split('.').next().unwrap_or("").to_string();
        let mut world = |path: &str| {
            scene
                .path_id(path)
                .ok()
                .and_then(|id| scene.prim_world(id, &[]))
                .unwrap_or(IDENTITY)
        };
        let own = world(&prim);
        let op = self.property.name.starts_with("xformOp:");
        let frame = if op {
            // An op is in its prim's parent's space, or in that of the ops
            // before it, which a drag in the screen's plane passes over.
            match prim.rsplit_once('/') {
                Some((parent, _)) if !parent.is_empty() => world(parent),
                _ => IDENTITY,
            }
        } else {
            own
        };
        let anchor = match self.numbers[..] {
            [x, y, z] if !op => math::transform_point(&frame, [x, y, z]),
            _ => math::translation(&own),
        };
        Place {
            frame,
            back: math::inverse(&frame).unwrap_or(IDENTITY),
            anchor,
        }
    }

    // ---- In the hand ------------------------------------------------------

    /// Takes hold of a part of the pad that `rect` shows. False for one
    /// that is only tapped, or a value something else drives.
    pub fn begin(
        &mut self,
        scene: &mut dyn Scene,
        sculpt: Option<&Sculpt>,
        part: Part,
        rect: Rect,
        hand: &Hand<'_>,
    ) -> bool {
        // What a connection drives is not a hand's to move; its wires are.
        let driven = !self.property.relationship && !self.links.is_empty();
        let looks = matches!(
            part,
            Part::Row(_) | Part::Wire | Part::Window | Part::Index | Part::Reach
        );
        if driven && !looks {
            return false;
        }
        let at = hand.at;
        self.grip = match part {
            Part::Lane(lane) if lane < self.lane_count() => {
                let value = self.lane_value(lane);
                Some(Grip::Scrub(vec![(
                    lane,
                    Scrub::new(self.lane_feel(lane, value), value, at),
                )]))
            }
            Part::Lever => {
                let was = self.numbers.first() >= Some(&0.5);
                Some(Grip::Lever { was, from: at })
            }
            Part::Figure if self.figure == Some(Figure::Wheel) => {
                self.grip = Some(Grip::Wheel);
                self.drag(None, rect, hand);
                return true;
            }
            Part::Figure | Part::Rim | Part::Mover | Part::Sizer => Some(Grip::Figure {
                part,
                from: at,
                last: at,
                start: self.numbers.clone(),
                turned: Box::new(IDENTITY),
                place: Box::new(self.place(scene)),
                travel: [0.0; 2],
                time: hand.time,
            }),
            Part::Drum if !self.choices.is_empty() => {
                self.drum.put(self.drum.at);
                Some(Grip::Drum {
                    from: self.drum.at,
                    start: at,
                    last: at,
                    time: hand.time,
                    speed: 0.0,
                    across: false,
                })
            }
            Part::Run(n) => {
                let text = self.texts.first().cloned().unwrap_or_default();
                let run = feel::runs(&text).get(n).copied();
                run.map(|run| Grip::Digits {
                    run,
                    text,
                    wheel: true,
                    scrub: Scrub::new(digits_feel(), 0.0, Vec2::new(-at.y, at.x)),
                })
            }
            Part::Wave => self.take_wave(rect, at),
            Part::Window => Some(Grip::Window {
                from: at,
                window: self.window,
            }),
            Part::Index => {
                let count = self.wave.as_ref().map_or(0, Wave::len);
                let feel = Feel {
                    rate: (count as f64 / 900.0).max(0.1),
                    whole: true,
                    step: 10.0,
                    low: Some(0.0),
                    high: Some(count.saturating_sub(1) as f64),
                };
                Some(Grip::Index(Scrub::new(feel, self.element as f64, at)))
            }
            Part::Length if !self.fixed_length() => {
                let numbers = self.wave.as_ref().map_or(&[][..], Wave::numbers);
                Some(Grip::Length {
                    from: at,
                    before: numbers.to_vec(),
                })
            }
            Part::Row(n) => {
                self.rows.resize(self.row_count(), Spring::new(0.0));
                Some(Grip::Row {
                    n,
                    from: at,
                    by: Vec2::default(),
                })
            }
            Part::Wire => Some(Grip::Wire),
            Part::Reach => sculpt.map(|s| Grip::Reach {
                from: at,
                reach: s.reach,
                firmness: s.firmness,
            }),
            _ => None,
        };
        self.grip.is_some()
    }

    fn lane_feel(&self, lane: usize, value: f64) -> Feel {
        let mut feel = self.feel(lane, value);
        if self.ty.form == ValueForm::Colour {
            feel.low = Some(0.0);
        }
        feel
    }

    /// Whether it is an array of one number, vector or colour, which is
    /// moved as if it were that alone: a mesh's one display colour is.
    pub fn single(&self) -> bool {
        self.ty.array && self.ty.numeric() && self.info.length == 1
    }

    /// Takes hold of a closed property's value where a hand came down on
    /// its strip: `along` is 0 to 1 across the value, below 0 on the name.
    pub fn begin_strip(&mut self, scene: &mut dyn Scene, along: f32, hand: &Hand<'_>) -> bool {
        let driven = !self.property.relationship && !self.links.is_empty();
        if driven || self.ty.array && !self.single() {
            return false;
        }
        let at = hand.at;
        self.grip = match self.body {
            Body::Lever => {
                let was = self.numbers.first() >= Some(&0.5);
                Some(Grip::Lever { was, from: at })
            }
            Body::Tape => return self.begin(scene, None, Part::Lane(0), Rect::default(), hand),
            Body::Drum => Some(Grip::Drum {
                from: self.drum.at,
                start: at,
                last: at,
                time: hand.time,
                speed: 0.0,
                across: true,
            }),
            Body::Words => {
                // The last run of digits: a name's number, a file's version.
                let text = self.texts.first().cloned().unwrap_or_default();
                feel::runs(&text).last().copied().map(|run| Grip::Digits {
                    run,
                    text,
                    wheel: false,
                    scrub: Scrub::new(digits_feel(), 0.0, at),
                })
            }
            // A closed colour turns through its hues; a ball about the
            // upright.
            Body::Lanes if self.figure == Some(Figure::Wheel) => {
                let [hue, saturation, _] = self.hsv();
                if along < 0.0 || saturation < 0.02 {
                    return self.begin(scene, None, Part::Lane(0), Rect::default(), hand);
                }
                self.hue = hue;
                Some(Grip::Hue { from: at, hue })
            }
            Body::Lanes | Body::Cells
                if matches!(self.figure, Some(Figure::Spin | Figure::Frame)) =>
            {
                return self.begin(scene, None, Part::Figure, Rect::default(), hand)
            }
            Body::Lanes if along >= 0.0 => {
                let lane = ((along * self.numbers.len() as f32) as usize)
                    .min(self.numbers.len().saturating_sub(1));
                return self.begin(scene, None, Part::Lane(lane), Rect::default(), hand);
            }
            // From the name: every number at once.
            Body::Lanes => Some(Grip::Scrub(
                (0..self.numbers.len())
                    .map(|n| {
                        let v = self.numbers[n];
                        (n, Scrub::new(self.lane_feel(n, v), v, at))
                    })
                    .collect(),
            )),
            _ => None,
        };
        self.grip.is_some()
    }

    fn take_wave(&mut self, rect: Rect, at: Vec2) -> Option<Grip> {
        let (from, to) = self.window;
        let wave = self.wave.as_ref().filter(|w| !w.is_empty())?;
        let share = f64::from((at.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let centre = from + share * (to - from) - 0.5;
        let (low, high) = self.wave_range(wave);
        let unit = (high - low) / f64::from(rect.height() - 16.0);
        let value = high - f64::from(at.y - rect.min.y - 8.0) * unit;
        // The lane whose wave is nearest where the hand came down.
        let near = centre.round().max(0.0) as usize;
        let lane = (0..wave.stride())
            .min_by(|a, b| {
                let far = |lane: usize| {
                    let (l, h) = wave.span(lane, near, near + 1).unwrap_or((0.0, 0.0));
                    (value - h).max(l - value).max(0.0)
                };
                far(*a).total_cmp(&far(*b))
            })
            .unwrap_or(0);
        self.element = near.min(wave.len() - 1);
        Some(Grip::Wave {
            pull: Pull::new(
                lane,
                centre.clamp(0.0, wave.len() as f64 - 1.0),
                self.ty.whole,
            ),
            from: at,
            reach: self.width,
            unit,
            range: (low, high),
        })
    }

    /// Follows the hand. `rect` is the part it took hold of.
    pub fn drag(&mut self, sculpt: Option<&mut Sculpt>, rect: Rect, hand: &Hand<'_>) {
        let Some(mut grip) = self.grip.take() else {
            return;
        };
        let at = hand.at;
        match &mut grip {
            Grip::Scrub(scrubs) => {
                for (lane, scrub) in scrubs.iter_mut() {
                    let value = scrub.drag(at, hand.firm);
                    self.set_lane(*lane, value);
                    self.slack.0 = *lane;
                    self.slack.1.put(scrub.past() as f32);
                    self.scale.aim(scrub.pixels().max(1e-9).ln() as f32);
                }
            }
            Grip::Lever { was, from } => {
                let start = if *was { 1.0 } else { 0.0 };
                let t = start + (at.x - from.x) / 56.0;
                self.lever.put(t.clamp(-0.15, 1.15));
                self.numbers = vec![if t >= 0.5 { 1.0 } else { 0.0 }];
            }
            Grip::Hue { from, hue } => {
                let [_, s, v] = self.hsv();
                self.hue = (*hue + (at.x - from.x) / 360.0).rem_euclid(1.0);
                self.set_hsv([self.hue, s, v]);
            }
            Grip::Figure {
                part,
                from,
                last,
                start,
                turned,
                place,
                travel,
                time,
            } => {
                let by = at - *last;
                let far = by.length();
                let dt = (hand.time - *time).max(1.0 / 240.0);
                (*last, *time) = (at, hand.time);
                let all = at - *from;
                let figure = self.figure;
                self.numbers = match (figure, *part) {
                    (Some(Figure::Move), _) | (Some(Figure::Frame), Part::Mover) => {
                        carried(start, all, place, hand)
                    }
                    (Some(Figure::Size), _) | (Some(Figure::Frame), Part::Sizer) => {
                        let by = f64::from(all.x - all.y) * 0.005;
                        let by = if hand.firm {
                            (by.exp() * 10.0).round().max(1.0) / 10.0
                        } else {
                            by.exp()
                        };
                        stretched(start, by, figure == Some(Figure::Frame))
                    }
                    (Some(Figure::Slide), _) => {
                        // Slower than the hand when it creeps, faster when
                        // it runs, as a mouse's pointer is.
                        let speed = f64::from(far) / dt;
                        let gain = (speed / 420.0).clamp(0.2, 1.8);
                        travel[0] += f64::from(by.x) * gain;
                        travel[1] -= f64::from(by.y) * gain;
                        (0..start.len())
                            .map(|k| {
                                let feel = self.feel(k, start[k]);
                                feel.tidy(start[k] + travel[k.min(1)] * feel.rate, 1.0)
                            })
                            .collect()
                    }
                    (_, part) => {
                        let ball = (rect.width() * 0.5).clamp(40.0, 80.0);
                        let world = if part == Part::Rim {
                            let c = middle(rect);
                            let angle = |p: Vec2| (p.y - c.y).atan2(p.x - c.x);
                            let mut swept = angle(at) - angle(at - by);
                            if swept.abs() > std::f32::consts::PI {
                                swept -= swept.signum() * std::f32::consts::TAU;
                            }
                            let toward = math::axis(&hand.view.camera.world_from_camera, 2);
                            math::axis_rotation(toward, f64::from(-swept).to_degrees())
                        } else {
                            rolled(hand.view, by.x, by.y, ball)
                        };
                        // The world's turn in the value's own space.
                        let frame = math::rotation_only(&place.frame);
                        let back = math::inverse(&frame).unwrap_or(IDENTITY);
                        let own = math::mul(&math::mul(&frame, &world), &back);
                        **turned = math::rotation_only(&math::mul(turned, &own));
                        self.turned(start, turned)
                    }
                };
            }
            Grip::Wheel => {
                let c = middle(rect);
                let radius = rect.width() * 0.5;
                let (dx, dy) = (at.x - c.x, c.y - at.y);
                let [_, _, v] = self.hsv();
                let s = (dx.hypot(dy) / radius).min(1.0);
                if s > 0.02 {
                    self.hue = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0);
                }
                // Black has no hue to pick: it lights up as it is picked.
                let v = if v < 0.02 { 0.8 } else { v };
                self.set_hsv([self.hue, s, v]);
            }
            Grip::Drum {
                from,
                start,
                last,
                time,
                speed,
                across,
            } => {
                let (by, step, notch) = if *across {
                    (at.x - start.x, at.x - last.x, STRIP_NOTCH)
                } else {
                    (at.y - start.y, at.y - last.y, NOTCH)
                };
                let dt = (hand.time - *time).max(1.0 / 240.0) as f32;
                *speed += (-step / notch / dt - *speed) * 0.4;
                (*last, *time) = (at, hand.time);
                let most = self.choices.len() as f32 - 1.0;
                let raw = *from - by / notch;
                // It gives a little past either end.
                let eased = if raw < 0.0 {
                    raw * 0.3
                } else if raw > most {
                    most + (raw - most) * 0.3
                } else {
                    raw
                };
                self.drum.put(eased);
                self.pick(eased.round());
            }
            Grip::Digits {
                run,
                text,
                wheel,
                scrub,
            } => {
                // A wheel's length is up, and what is off it to the side.
                let along = if *wheel { Vec2::new(-at.y, at.x) } else { at };
                let by = scrub.drag(along, hand.firm);
                self.texts = vec![feel::turned(text, *run, by as i64)];
            }
            Grip::Wave {
                pull,
                from,
                reach,
                unit,
                ..
            } => {
                if let Some(wave) = &mut self.wave {
                    // Up and down pulls; across takes in more or less.
                    let wide = (*reach + (at.x - from.x) * 0.6).clamp(1.0, 600.0);
                    let per = (self.window.1 - self.window.0) / f64::from(rect.width().max(1.0));
                    let by = -f64::from(at.y - from.y) * *unit;
                    pull.to(wave, f64::from(wide) * per, by);
                    self.width = wide;
                    let numbers = wave.element(self.element);
                    self.numbers = numbers.to_vec();
                }
            }
            Grip::Window { from, window } => {
                let len = self.wave.as_ref().map_or(0, Wave::len) as f64;
                let per = len / f64::from(rect.width().max(1.0));
                // Along moves it, up draws it in.
                let zoom = (f64::from(at.y - from.y) / 90.0).exp();
                let half = (window.1 - window.0) * 0.5 * zoom;
                let centre = (window.0 + window.1) * 0.5 + f64::from(at.x - from.x) * per;
                self.show(centre, half);
            }
            Grip::Index(scrub) => {
                let to = scrub.drag(at, hand.firm);
                self.choose(to.max(0.0) as usize);
                self.reveal();
            }
            Grip::Length { from, before } => {
                let stride = self.ty.stride;
                let had = before.len() / stride;
                let by = ((at.x - from.x) / DIGIT).round() as i64;
                let len = (had as i64 + by).max(0) as usize;
                let mut numbers = before.clone();
                numbers.truncate(len * stride);
                let last = if had > 0 {
                    before[(had - 1) * stride..].to_vec()
                } else {
                    nothing(&self.property.name, self.ty)
                };
                while numbers.len() < len * stride {
                    numbers.extend(&last);
                }
                self.wave = Some(Wave::new(stride, numbers));
                self.window = (0.0, len as f64);
            }
            Grip::Row { n, from, by } => {
                *by = at - *from;
                let (n, by) = (*n, *by);
                let to = self.landing(n, by);
                for k in 0..self.rows.len() {
                    // The rows between make way.
                    let aside = if by.x.abs() > FLING {
                        if k > n {
                            -1.0
                        } else {
                            0.0
                        }
                    } else if k > n && k <= to {
                        -1.0
                    } else if k < n && k >= to {
                        1.0
                    } else {
                        0.0
                    };
                    if k != n {
                        self.rows[k].aim(aside * ROW);
                    }
                }
            }
            Grip::Wire => {}
            Grip::Reach {
                from,
                reach,
                firmness,
            } => {
                if let Some(sculpt) = sculpt {
                    sculpt.reach = (*reach + (at.x - from.x) * 0.8).clamp(6.0, 480.0);
                    sculpt.firmness = (*firmness - (at.y - from.y) / 180.0).clamp(0.0, 0.92);
                }
            }
        }
        self.grip = Some(grip);
    }

    /// A start turned: angles, a direction, a quaternion or a matrix.
    fn turned(&self, start: &[f64], by: &Matrix4) -> Vec<f64> {
        match (self.figure, start) {
            (Some(Figure::Turn(order)), &[x, y, z]) => {
                let now = math::mul(&math::euler_rotation(order, [x, y, z]), by);
                // From where it is, so a turn past half goes on.
                let hint = match self.numbers[..] {
                    [a, b, c] => [a, b, c],
                    _ => [x, y, z],
                };
                math::decompose_euler(&now, order, hint)
                    .map(|v| neat(v, 100.0))
                    .to_vec()
            }
            (Some(Figure::Aim), &[x, y, z]) => math::transform_vector(by, [x, y, z])
                .map(|v| neat(v, 1e5))
                .to_vec(),
            (Some(Figure::Spin), q) if q.len() == 4 => {
                matrix_quat(&math::mul(&quat_matrix(q), by), &self.numbers)
                    .map(|v| neat(v, 1e6))
                    .to_vec()
            }
            (Some(Figure::Frame), m) => {
                let wide = widened(m);
                let mut out = math::mul(&wide, by);
                // About where it is, and not about the origin.
                out[12..15].copy_from_slice(&wide[12..15]);
                narrowed(&out, m.len())
                    .into_iter()
                    .map(|v| neat(v, 1e6))
                    .collect()
            }
            _ => start.to_vec(),
        }
    }

    fn pick(&mut self, n: f32) {
        if let Some(choice) = self.choices.get(n.max(0.0) as usize) {
            self.texts = vec![choice.clone()];
        }
    }

    pub(super) fn row_count(&self) -> usize {
        if self.ty.text() {
            self.texts.len()
        } else {
            self.links.len()
        }
    }

    /// Where a row dragged by `by` would land.
    fn landing(&self, n: usize, by: Vec2) -> usize {
        let to = n as f32 + (by.y / ROW).round();
        to.clamp(0.0, self.row_count().saturating_sub(1) as f32) as usize
    }

    /// Lets go. What changed is the caller's to author; `None` when
    /// nothing did.
    pub fn end(&mut self) -> Option<Edit> {
        let grip = self.grip.take()?;
        self.slack.1.aim(0.0);
        let edit = match grip {
            Grip::Scrub(_) | Grip::Figure { .. } | Grip::Wheel | Grip::Hue { .. } => {
                self.numbers_edit()
            }
            Grip::Lever { was, .. } => {
                let now = self.numbers.first() >= Some(&0.5);
                if now == was {
                    self.settle();
                    return None;
                }
                self.numbers_edit()
            }
            Grip::Drum { from, speed, .. } => {
                // It runs on a little, as far as it was thrown.
                let most = self.choices.len() as f32 - 1.0;
                let to = (self.drum.at + speed * 0.14).round().clamp(0.0, most);
                self.pick(to);
                self.drum.aim(to);
                self.drum.fling(speed.clamp(-20.0, 20.0));
                if to == from.round() {
                    return None;
                }
                Edit::Texts(self.texts.clone())
            }
            Grip::Digits { text, .. } => {
                if self.texts.first() == Some(&text) {
                    return None;
                }
                Edit::Texts(self.texts.clone())
            }
            Grip::Wave { pull, .. } => {
                let (elements, values) = pull.changed(self.wave.as_ref()?);
                if elements.is_empty() {
                    return None;
                }
                Edit::Elements(elements, values)
            }
            Grip::Length { before, .. } => {
                let now = self.wave.as_ref()?.numbers();
                if now == before {
                    return None;
                }
                Edit::Numbers(now.to_vec())
            }
            Grip::Row { n, by, .. } => {
                let count = self.row_count();
                self.rows.clear();
                let to = self.landing(n, by);
                let mut order: Vec<usize> = (0..count).collect();
                let row = order.remove(n);
                if by.x.abs() <= FLING {
                    order.insert(to, row);
                    if to == n {
                        return None;
                    }
                }
                return Some(self.reordered(&order));
            }
            Grip::Window { .. } | Grip::Index(_) | Grip::Wire | Grip::Reach { .. } => return None,
        };
        self.settle();
        Some(edit)
    }

    fn reordered(&mut self, order: &[usize]) -> Edit {
        if self.ty.text() {
            self.texts = order.iter().map(|i| self.texts[*i].clone()).collect();
            Edit::Texts(self.texts.clone())
        } else {
            self.links = order.iter().map(|i| self.links[*i].clone()).collect();
            Edit::Links(self.links.iter().map(|l| l.path).collect())
        }
    }

    /// The numbers in hand as an edit of the value they are of.
    pub fn numbers_edit(&mut self) -> Edit {
        match &mut self.wave {
            Some(wave) if !wave.is_empty() => {
                wave.set(self.element, &self.numbers);
                Edit::Elements(vec![self.element as u32], self.numbers.clone())
            }
            _ => Edit::Numbers(self.numbers.clone()),
        }
    }

    /// Lets go with nothing changed. The caller reads the value again.
    pub fn cancel(&mut self) {
        if let (Some(Grip::Wave { pull, .. }), Some(wave)) = (&mut self.grip, &mut self.wave) {
            pull.cancel(wave);
        }
        self.grip = None;
        self.slack.1.aim(0.0);
        self.rows.clear();
    }

    /// A tap on a part of it: a lever goes over, an element or a choice is
    /// taken. `Some` with an edit when the value changed.
    pub fn tap(&mut self, part: Part, rect: Rect, at: Vec2) -> Option<Edit> {
        if !self.property.relationship && !self.links.is_empty() {
            return None;
        }
        match part {
            Part::Lever => {
                let on = self.numbers.first() >= Some(&0.5);
                self.numbers = vec![if on { 0.0 } else { 1.0 }];
                let edit = self.numbers_edit();
                self.settle();
                Some(edit)
            }
            Part::Drum => {
                let n = self.drum.at.round() + ((at.y - middle(rect).y) / NOTCH).round();
                if n < 0.0 || n as usize >= self.choices.len() || Some(n as usize) == self.chosen()
                {
                    return None;
                }
                self.pick(n);
                self.drum.aim(n);
                Some(Edit::Texts(self.texts.clone()))
            }
            Part::Wave => {
                let share = f64::from((at.x - rect.min.x) / rect.width().max(1.0));
                let (from, to) = self.window;
                self.choose((from + share * (to - from)).max(0.0) as usize);
                None
            }
            _ => None,
        }
    }

    /// Draws the wave in or out about a point of it, as two fingers do.
    pub fn pinch(&mut self, rect: Rect, centre: Vec2, scale: f32, pan: Vec2) {
        let (from, to) = self.window;
        let wide = to - from;
        let share = f64::from((centre.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let under = from + share * wide;
        let new = wide / f64::from(scale.max(0.05));
        let left = under - share * new - f64::from(pan.x / rect.width().max(1.0)) * new;
        self.show(left + new * 0.5, new * 0.5);
    }

    /// Shows `half` elements either side of `centre`, inside the array.
    fn show(&mut self, centre: f64, half: f64) {
        let len = self.wave.as_ref().map_or(0, Wave::len) as f64;
        let wide = (half * 2.0).clamp(len.min(4.0), len.max(1.0));
        let from = (centre - wide * 0.5).clamp(0.0, (len - wide).max(0.0));
        self.window = (from, from + wide);
    }

    /// Brings the chosen element into the window.
    fn reveal(&mut self) {
        let (from, to) = self.window;
        let at = self.element as f64 + 0.5;
        if at < from || at > to {
            self.show(at, (to - from) * 0.5);
        }
    }

    /// The value as a hand has it so far, for the picture; `None` while
    /// nothing of it moves.
    pub fn shown(&self) -> Option<Shown<'_>> {
        if matches!(self.grip, Some(Grip::Drum { .. } | Grip::Digits { .. })) {
            return Some(Shown::Texts(&self.texts));
        }
        if !self.moving() || !self.ty.numeric() {
            return None;
        }
        if !self.ty.array {
            return Some(Shown::Numbers(&self.numbers));
        }
        let (moved, values) = self.moved().unwrap_or_default();
        let all = match &self.wave {
            Some(wave) => wave.numbers(),
            None if self.single() => &self.numbers,
            None => return None,
        };
        Some(Shown::Array { all, moved, values })
    }

    /// The elements an open array's hand has moved so far.
    pub fn moved(&self) -> Option<(Vec<u32>, Vec<f64>)> {
        if !self.ty.array || self.wave.is_none() && !self.single() {
            return None;
        }
        match (&self.grip, &self.wave) {
            (Some(Grip::Wave { pull, .. }), Some(wave)) => Some(pull.changed(wave)),
            (Some(Grip::Scrub(_) | Grip::Figure { .. } | Grip::Wheel | Grip::Hue { .. }), _) => {
                Some((vec![self.element as u32], self.numbers.clone()))
            }
            _ => None,
        }
    }

    /// What to say by the hand: the value, and the gear it is in.
    pub fn say(&self) -> Option<(String, Option<String>, Rgba)> {
        match self.grip.as_ref()? {
            Grip::Scrub(scrubs) => {
                let (lane, scrub) = scrubs.first()?;
                let (_, colour) = self.lane_look(*lane);
                Some((
                    feel::show(scrub.value),
                    feel::gear_name(scrub.gear),
                    if scrubs.len() > 1 { ink::TEXT } else { colour },
                ))
            }
            Grip::Index(scrub) => Some((
                format!("[{}]", self.element),
                feel::gear_name(scrub.gear),
                ink::TEXT,
            )),
            Grip::Digits { .. } | Grip::Drum { across: true, .. } => {
                let text = self.texts.first()?;
                let name = text.rsplit('/').next().unwrap_or(text);
                Some((font::fit(name, 260.0, 20.0), None, ink::TEXT))
            }
            Grip::Length { .. } => {
                let len = self.wave.as_ref()?.len();
                Some((format!("{len} values"), None, ink::TEXT))
            }
            Grip::Figure { .. } if self.numbers.len() <= 3 => {
                let all: Vec<String> = self.numbers.iter().map(|v| feel::show(*v)).collect();
                Some((all.join("  "), None, ink::TEXT))
            }
            Grip::Lever { .. } => {
                let on = self.numbers.first() >= Some(&0.5);
                Some((if on { "on" } else { "off" }.into(), None, ink::TEXT))
            }
            _ => None,
        }
    }

    /// Moves everything that moves by itself on by `dt`. Returns whether
    /// anything still is.
    pub fn step(&mut self, dt: f32) -> bool {
        let lane = match &self.grip {
            Some(Grip::Scrub(s)) if s.len() == 1 => Some(s[0].0),
            _ => None,
        };
        for (n, lit) in self.lit.iter_mut().enumerate() {
            lit.aim(if lane == Some(n) { 1.0 } else { 0.0 });
            lit.step(dt);
        }
        if !matches!(self.grip, Some(Grip::Lever { .. })) {
            self.lever.step(dt);
        }
        if !matches!(self.grip, Some(Grip::Drum { .. })) {
            self.drum.step(dt);
        }
        self.slack.1.step(dt);
        self.scale.step(dt);
        for row in &mut self.rows {
            row.step(dt);
        }
        !(self.lever.still() && self.drum.still() && self.scale.still())
    }
}

/// The feel of a run of digits.
fn digits_feel() -> Feel {
    Feel {
        rate: f64::from(1.0 / DIGIT),
        whole: true,
        step: 10.0,
        low: None,
        high: None,
    }
}

/// A place, or a matrix's last row, carried by `all` pixels in the plane
/// that faces the camera.
fn carried(start: &[f64], all: Vec2, place: &Place, hand: &Hand<'_>) -> Vec<f64> {
    let camera = &hand.view.camera.world_from_camera;
    let mut per = hand.view.units_per_pixel(place.anchor);
    if per < 1e-6 {
        // Behind the camera or in it: as if it were a little in front.
        let ahead = math::scaled(math::axis(camera, 2), -5.0);
        per = hand
            .view
            .units_per_pixel(math::add(math::translation(camera), ahead));
    }
    let world = math::add(
        math::scaled(math::axis(camera, 0), f64::from(all.x) * per),
        math::scaled(math::axis(camera, 1), -f64::from(all.y) * per),
    );
    let by = math::transform_vector(&place.back, world);
    let mut out = start.to_vec();
    let first = if start.len() == 16 { 12 } else { 0 };
    // As fine as a pixel can place it, and no finer.
    let places = 10f64.powf((-per.max(1e-9).log10()).ceil().clamp(0.0, 9.0));
    for k in 0..3 {
        let to = start[first + k] + by[k];
        out[first + k] = if hand.firm {
            to.round()
        } else {
            neat(to, places)
        };
    }
    out
}

/// Every number `by` times what it was; a matrix's axes, its place left.
fn stretched(start: &[f64], by: f64, matrix: bool) -> Vec<f64> {
    let side = (start.len() as f64).sqrt() as usize;
    start
        .iter()
        .enumerate()
        .map(|(n, v)| {
            if matrix && side == 4 && (n / 4 == 3 || n % 4 == 3) {
                *v
            } else {
                brief(v * by)
            }
        })
        .collect()
}
