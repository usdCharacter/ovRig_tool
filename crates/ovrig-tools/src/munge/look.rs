//! How a pad is drawn, and where on it each thing a hand can take is.

use super::feel;
use super::ink::{self, faded, inset, middle, mixed, Ink};
use super::pad::{leaf, Body, Figure, Grip, Pad, Part, FIGURE, FLING, LANE, NOTCH, ROW, WAVE};
use super::sculpt::{Brush, Sculpt};
use super::wave::Wave;
use ovrig_types::math::{self, RotationOrder};
use ovrig_types::{font, Matrix4, Rect, Rgba, ValueForm, Vec2, IDENTITY};

/// The foot of a pad: what is tapped and not moved.
const FOOT: f32 = 46.0;
const GAP: f32 = 8.0;

/// The parts drawn, each where it is: the last drawn is on top.
pub type Parts = Vec<(Part, Rect)>;

/// What a pad is drawn with beside its own state.
pub struct Scenery<'a> {
    /// The camera, for what is seen from it.
    pub camera: &'a Matrix4,
    /// The mesh in hand, where the pad is of its points.
    pub sculpt: Option<&'a Sculpt>,
    /// Whether edits are keys.
    pub keys: bool,
    /// The value's space in the world, turned only.
    pub frame: Matrix4,
    /// Where the list is seen: a pad taller than that runs off its end.
    pub view: Rect,
}

fn row_of(rect: Rect, top: f32, tall: f32) -> Rect {
    Rect::from_xywh(rect.min.x, top, rect.width(), tall)
}

/// What a body's figure is called on it.
fn caption(figure: Figure) -> &'static str {
    match figure {
        Figure::Move => "carry",
        Figure::Turn(_) | Figure::Spin | Figure::Frame => "turn",
        Figure::Size => "stretch",
        Figure::Aim => "aim",
        Figure::Slide => "slide",
        Figure::Wheel => "",
    }
}

impl Pad {
    /// How tall it is open.
    pub fn height(&self, sculpt: bool) -> f32 {
        let mut tall = FOOT;
        if self.waves() {
            tall += WAVE + 26.0 + LANE + GAP * 2.0;
        }
        if sculpt {
            tall += FIGURE + GAP;
        }
        if !self.waves() || self.wave.as_ref().is_some_and(|w| !w.is_empty()) {
            tall += self.body_height() + GAP;
        }
        tall + GAP
    }

    fn body_height(&self) -> f32 {
        let lanes = self.lane_count() as f32 * LANE;
        match self.body {
            Body::Lever => 58.0,
            Body::Tape => 72.0,
            Body::Lanes if self.figure.is_some() => lanes.max(FIGURE),
            Body::Lanes => lanes,
            Body::Cells => FIGURE + LANE + GAP,
            Body::Drum if self.ty.form == ValueForm::Asset => NOTCH * 5.0 + LANE,
            Body::Drum => NOTCH * 5.0,
            Body::Words => 60.0,
            Body::List => self.row_count().max(1) as f32 * ROW,
            Body::Blank => 40.0,
        }
    }

    /// Draws it in `rect` and says where its parts are.
    pub fn draw(&self, ink: &mut Ink<'_>, rect: Rect, around: &Scenery<'_>, parts: &mut Parts) {
        let mut top = rect.min.y;
        // What does not fit in the list goes, before it is half off it.
        let seen = |at: Rect| {
            let over = at.max.y.min(around.view.max.y) - at.min.y.max(around.view.min.y);
            ((over / at.height() - 0.75) / 0.25).clamp(0.0, 1.0)
        };
        let mut lit =
            |ink: &mut Ink<'_>, at: Rect, draw: &mut dyn FnMut(&mut Ink<'_>, Rect, &mut Parts)| {
                let light = seen(at);
                if light > 0.01 {
                    draw(&mut ink.over(0, light), at, parts);
                }
            };
        if let Some(sculpt) = around.sculpt {
            lit(ink, row_of(rect, top, FIGURE), &mut |ink, at, parts| {
                self.draw_brushes(ink, at, sculpt, parts);
            });
            top += FIGURE + GAP;
        }
        if self.waves() {
            if let Some(wave) = &self.wave {
                lit(ink, row_of(rect, top, WAVE), &mut |ink, at, parts| {
                    self.draw_wave(ink, at, wave, parts);
                });
                top += WAVE + 4.0;
                lit(ink, row_of(rect, top, 22.0), &mut |ink, at, parts| {
                    self.draw_window(ink, at, wave, parts);
                });
                top += 22.0 + GAP;
                lit(ink, row_of(rect, top, LANE), &mut |ink, at, parts| {
                    self.draw_index(ink, at, wave, parts);
                });
                top += LANE + GAP;
            }
        }
        if !self.waves() || self.wave.as_ref().is_some_and(|w| !w.is_empty()) {
            let body = row_of(rect, top, self.body_height());
            lit(ink, body, &mut |ink, at, parts| {
                self.draw_body(ink, at, around, parts);
            });
            top = body.max.y + GAP;
        }
        lit(
            ink,
            row_of(rect, top, FOOT - 10.0),
            &mut |ink, at, parts| {
                self.draw_foot(ink, at, around, parts);
            },
        );
    }

    fn draw_body(&self, ink: &mut Ink<'_>, rect: Rect, around: &Scenery<'_>, parts: &mut Parts) {
        match self.body {
            Body::Lever => {
                ink.rect(rect, 10.0, ink::WELL, ink::NONE);
                ink.over(1, 1.0).lever(
                    Rect::from_xywh(rect.min.x, rect.min.y, rect.width(), rect.height()),
                    self.lever.at,
                );
                parts.push((Part::Lever, rect));
            }
            Body::Tape => {
                let pixels = f64::from(self.scale.at).exp();
                ink.ruler(
                    rect,
                    self.ruled(0),
                    pixels,
                    (self.info.low, self.info.high),
                    ink::TEXT,
                );
                parts.push((Part::Lane(0), rect));
            }
            Body::Lanes => {
                let lanes = if self.figure.is_some() {
                    let figure = Rect::from_xywh(rect.min.x, rect.min.y, FIGURE, FIGURE);
                    self.draw_figure(ink, figure, around, parts);
                    Rect::from_xywh(
                        figure.max.x + GAP,
                        rect.min.y,
                        rect.max.x - figure.max.x - GAP,
                        rect.height(),
                    )
                } else {
                    rect
                };
                for n in 0..self.lane_count() {
                    let lane = row_of(lanes, lanes.min.y + n as f32 * LANE, LANE - 4.0);
                    self.draw_lane(ink, lane, n);
                    parts.push((Part::Lane(n), lane));
                }
            }
            Body::Cells => self.draw_cells(ink, rect, around, parts),
            Body::Drum => self.draw_drum(ink, rect, parts),
            Body::Words => {
                let text = self.texts.first().map_or("", String::as_str);
                self.draw_words(ink, rect, text, parts);
            }
            Body::List => self.draw_list(ink, rect, parts),
            Body::Blank => ink.text(
                Vec2::new(rect.min.x + 10.0, rect.min.y + 12.0),
                13.0,
                ink::DIM,
                "This type holds nothing to edit",
            ),
        }
    }

    fn draw_lane(&self, ink: &mut Ink<'_>, lane: Rect, n: usize) {
        let (name, colour) = self.lane_look(n);
        let lit = self.lit[n.min(3)].at;
        ink.rect(
            lane,
            9.0,
            mixed(ink::STRIP, faded(colour, 0.2), lit),
            faded(colour, 0.7 * lit),
        );
        let value = self.lane_value(n);
        // While it moves, its own ruler shows behind it.
        if lit > 0.02 {
            let pixels = f64::from(self.scale.at).exp();
            ink.over(0, lit * 0.6).ruler(
                lane,
                self.ruled(n),
                pixels,
                (None, None),
                faded(colour, 0.7),
            );
        }
        let mut top = ink.over(2, 1.0);
        top.rect(
            Rect::from_xywh(
                lane.min.x + 5.0,
                lane.min.y + 9.0,
                3.0,
                lane.height() - 18.0,
            ),
            1.5,
            colour,
            ink::NONE,
        );
        top.text(
            Vec2::new(lane.min.x + 15.0, lane.min.y + 10.0),
            13.0,
            faded(ink::DIM, 1.0 - lit),
            name,
        );
        let size = 16.0 + 2.0 * lit;
        top.text_to(
            Vec2::new(lane.max.x - 12.0, middle(lane).y - size * 0.55),
            size,
            ink::TEXT,
            &feel::show(value),
        );
    }

    fn draw_figure(&self, ink: &mut Ink<'_>, rect: Rect, around: &Scenery<'_>, parts: &mut Parts) {
        let Some(figure) = self.figure else {
            return;
        };
        let c = middle(rect);
        let radius = rect.width() * 0.5 - 14.0;
        let held = matches!(self.grip, Some(Grip::Figure { .. } | Grip::Wheel));
        ink.rect(
            rect,
            14.0,
            ink::WELL,
            faded(ink::ACTIVE, if held { 0.8 } else { 0.0 }),
        );
        let turned = |order: RotationOrder| match self.numbers[..] {
            [x, y, z] => math::euler_rotation(order, [x, y, z]),
            _ => IDENTITY,
        };
        let mut top = ink.over(1, 1.0);
        match figure {
            Figure::Wheel => {
                let [h, s, v] = self.hsv();
                let round = rect.width() * 0.5 - 6.0;
                top.wheel(c, round, v.clamp(0.35, 1.0));
                let a = h * std::f32::consts::TAU;
                let at = Vec2::new(c.x + a.cos() * s * round, c.y - a.sin() * s * round);
                let mut pick = top.over(1, 1.0);
                pick.disc(at, 11.0, Rgba::new(0.0, 0.0, 0.0, 0.45));
                pick.disc(at, 9.5, Rgba::new(1.0, 1.0, 1.0, 1.0));
                pick.over(1, 1.0).disc(at, 7.0, self.swatch());
                parts.push((Part::Figure, inset(rect, 6.0)));
                return;
            }
            Figure::Turn(_) | Figure::Spin | Figure::Aim | Figure::Frame => {
                let (own, arrow) = match figure {
                    Figure::Turn(order) => (turned(order), None),
                    Figure::Spin => (super::pad::quat_matrix(&self.numbers), None),
                    Figure::Aim => match self.numbers[..] {
                        [x, y, z] => (
                            IDENTITY,
                            Some(math::transform_vector(&around.frame, [x, y, z])),
                        ),
                        _ => (IDENTITY, None),
                    },
                    _ => (super::pad::widened(&self.numbers), None),
                };
                let world = math::mul(&own, &around.frame);
                // The ring rolls it, the ball turns it.
                top.circle(c, radius + 7.0, 5.0, Rgba::new(1.0, 1.0, 1.0, 0.1));
                parts.push((Part::Rim, rect));
                parts.push((Part::Figure, inset(rect, 20.0)));
                top.over(1, 1.0)
                    .ball(c, radius, &world, around.camera, arrow);
            }
            Figure::Move => {
                parts.push((Part::Figure, rect));
                let drift = self.drift(26.0);
                let at = c + drift;
                let ring = Rgba::new(1.0, 1.0, 1.0, 0.16);
                top.circle(c, 30.0, 1.5, ring);
                for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0f32)] {
                    let tip = Vec2::new(c.x + dx * 50.0, c.y + dy * 50.0);
                    let side = Vec2::new(-dy * 6.0, dx * 6.0);
                    let back = Vec2::new(c.x + dx * 42.0, c.y + dy * 42.0);
                    top.shape(
                        &[tip, back + side, back - side],
                        faded(ink::TEXT, if held { 0.7 } else { 0.35 }),
                    );
                }
                top.over(1, 1.0).disc(at, 17.0, faded(ink::ACTIVE, 0.95));
                top.over(2, 1.0).disc(
                    at + Vec2::new(-4.0, -5.0),
                    5.0,
                    Rgba::new(1.0, 1.0, 1.0, 0.35),
                );
            }
            Figure::Size => {
                parts.push((Part::Figure, rect));
                let by = match &self.grip {
                    Some(Grip::Figure { from, last, .. }) => {
                        ((last.x - from.x) - (last.y - from.y)) * 0.004
                    }
                    _ => 0.0,
                }
                .exp()
                .clamp(0.4, 1.6);
                for (n, light) in [(1.0, 0.16), (0.68, 0.3)] {
                    let half = radius * 0.78 * n;
                    top.rect(
                        Rect::from_xywh(c.x - half, c.y - half, half * 2.0, half * 2.0),
                        9.0,
                        ink::NONE,
                        faded(ink::TEXT, light),
                    );
                }
                let half = 17.0 * by;
                top.over(1, 1.0).rect(
                    Rect::from_xywh(c.x - half, c.y - half, half * 2.0, half * 2.0),
                    6.0,
                    faded(ink::ACTIVE, 0.95),
                    ink::NONE,
                );
                top.line(
                    &[
                        Vec2::new(c.x + half + 5.0, c.y - half - 5.0),
                        Vec2::new(c.x + radius * 0.72, c.y - radius * 0.72),
                    ],
                    2.0,
                    faded(ink::ACTIVE, 0.8),
                );
            }
            Figure::Slide => {
                parts.push((Part::Figure, rect));
                for n in 1..4 {
                    let x = rect.min.x + rect.width() * n as f32 / 4.0;
                    let y = rect.min.y + rect.height() * n as f32 / 4.0;
                    let line = Rgba::new(1.0, 1.0, 1.0, 0.08);
                    top.line(
                        &[
                            Vec2::new(x, rect.min.y + 6.0),
                            Vec2::new(x, rect.max.y - 6.0),
                        ],
                        1.0,
                        line,
                    );
                    top.line(
                        &[
                            Vec2::new(rect.min.x + 6.0, y),
                            Vec2::new(rect.max.x - 6.0, y),
                        ],
                        1.0,
                        line,
                    );
                }
                let at = c + self.drift(40.0);
                top.line(
                    &[
                        Vec2::new(rect.min.x + 6.0, at.y),
                        Vec2::new(rect.max.x - 6.0, at.y),
                    ],
                    1.5,
                    faded(ink::LANES[1], 0.7),
                );
                top.line(
                    &[
                        Vec2::new(at.x, rect.min.y + 6.0),
                        Vec2::new(at.x, rect.max.y - 6.0),
                    ],
                    1.5,
                    faded(ink::LANES[0], 0.7),
                );
                top.over(1, 1.0).disc(at, 12.0, faded(ink::ACTIVE, 0.95));
            }
        }
        let says = caption(figure);
        if !held {
            ink.over(4, 1.0).text(
                Vec2::new(rect.min.x + 7.0, rect.max.y - 16.0),
                11.0,
                faded(ink::DIM, 0.9),
                says,
            );
        }
    }

    /// How far a figure's puck has gone with the hand, held to `most`.
    fn drift(&self, most: f32) -> Vec2 {
        match &self.grip {
            Some(Grip::Figure { from, last, .. }) => {
                let by = *last - *from;
                let far = by.length();
                if far < 1e-3 {
                    return Vec2::default();
                }
                // Less and less the farther it is.
                let go = most * (1.0 - (-far / 90.0).exp());
                Vec2::new(by.x / far * go, by.y / far * go)
            }
            _ => Vec2::default(),
        }
    }

    fn draw_cells(&self, ink: &mut Ink<'_>, rect: Rect, around: &Scenery<'_>, parts: &mut Parts) {
        let figure = Rect::from_xywh(rect.min.x, rect.min.y, FIGURE, FIGURE);
        self.draw_figure(ink, figure, around, parts);
        let side = (self.numbers.len() as f64).sqrt().max(1.0) as usize;
        let left = figure.max.x + GAP;
        let (wide, tall) = (
            (rect.max.x - left) / side as f32,
            FIGURE / side.max(3) as f32,
        );
        for n in 0..self.numbers.len() {
            let (row, column) = (n / side, n % side);
            let cell = Rect::from_xywh(
                left + column as f32 * wide,
                rect.min.y + row as f32 * tall,
                wide - 3.0,
                tall - 3.0,
            );
            let lit = matches!(&self.grip, Some(Grip::Scrub(s)) if s.iter().any(|(l, _)| *l == n));
            let colour = ink::LANES[row.min(3)];
            ink.rect(
                cell,
                6.0,
                if lit { faded(colour, 0.3) } else { ink::STRIP },
                if lit { colour } else { ink::NONE },
            );
            let text = font::fit(&feel::show(self.numbers[n]), wide - 8.0, 12.0);
            ink.over(1, 1.0).text_in(
                cell,
                12.0,
                if lit {
                    ink::TEXT
                } else {
                    mixed(ink::DIM, colour, 0.45)
                },
                &text,
            );
            parts.push((Part::Lane(n), cell));
        }
        let top = rect.min.y + FIGURE + GAP;
        let half = (rect.width() - GAP) * 0.5;
        let handles: &[(Part, &str)] = if side == 4 {
            &[(Part::Mover, "Carry"), (Part::Sizer, "Stretch")]
        } else {
            &[(Part::Sizer, "Stretch")]
        };
        let wide = if handles.len() == 1 {
            rect.width()
        } else {
            half
        };
        for (k, (part, word)) in handles.iter().enumerate() {
            let pill = Rect::from_xywh(rect.min.x + k as f32 * (half + GAP), top, wide, LANE - 4.0);
            let lit = matches!(&self.grip, Some(Grip::Figure { part: held, .. }) if held == part);
            ink.pill(pill, word, if lit { 1.0 } else { 0.0 });
            parts.push((*part, pill));
        }
    }

    fn draw_drum(&self, ink: &mut Ink<'_>, rect: Rect, parts: &mut Parts) {
        let drum = Rect::from_xywh(rect.min.x, rect.min.y, rect.width(), NOTCH * 5.0);
        ink.rect(drum, 12.0, ink::WELL, ink::NONE);
        let c = middle(drum);
        let bar = Rect::from_xywh(
            drum.min.x + 5.0,
            c.y - NOTCH * 0.5,
            drum.width() - 10.0,
            NOTCH,
        );
        ink.over(1, 1.0)
            .rect(bar, 9.0, faded(ink::ACTIVE, 0.22), faded(ink::ACTIVE, 0.75));
        parts.push((Part::Drum, drum));
        let first = (self.drum.at - 3.0).floor().max(0.0) as usize;
        for n in first..(first + 7).min(self.choices.len()) {
            let off = n as f32 - self.drum.at;
            // Round a drum: closer together and fainter toward its edges.
            let turn = (off / 3.2).clamp(-1.0, 1.0) * std::f32::consts::FRAC_PI_2;
            let y = c.y + turn.sin() * drum.height() * 0.5;
            let light = turn.cos().powf(1.3);
            if light < 0.06 || y < drum.min.y + 9.0 || y > drum.max.y - 9.0 {
                continue;
            }
            let near = (1.0 - off.abs()).clamp(0.0, 1.0);
            let size = 13.5 + 3.5 * near;
            let name = self.choices[n].rsplit('/').next().unwrap_or("");
            let name = if name.is_empty() { "(none)" } else { name };
            let name = font::fit(name, drum.width() - 40.0, size);
            let at = Vec2::new(c.x - font::width(&name, size) * 0.5, y - size * 0.55);
            ink.over(2, light)
                .text(at, size, mixed(ink::DIM, ink::TEXT, near), &name);
        }
        if self.ty.form == ValueForm::Asset {
            let line = row_of(rect, drum.max.y + 4.0, LANE - 4.0);
            let text = self.texts.first().map_or("", String::as_str);
            self.draw_words(ink, line, text, parts);
        }
    }

    /// A text with its digits underlined: those a hand can turn.
    fn draw_words(&self, ink: &mut Ink<'_>, rect: Rect, text: &str, parts: &mut Parts) {
        ink.rect(rect, 10.0, ink::WELL, ink::NONE);
        parts.push((Part::Words, rect));
        let mut size = if rect.height() > 50.0 { 19.0 } else { 14.0 };
        let room = rect.width() - 24.0;
        while size > 11.0 && font::width(text, size) > room {
            size -= 1.0;
        }
        if text.is_empty() {
            let at = Vec2::new(rect.min.x + 12.0, middle(rect).y - 7.0);
            ink.over(1, 1.0).text(at, 14.0, ink::FAINT, "Tap to write");
            return;
        }
        // Too long still: its end says more than its start.
        let chars: Vec<char> = text.chars().collect();
        let mut skip = 0;
        while skip < chars.len()
            && font::width(&chars[skip..].iter().collect::<String>(), size) > room
        {
            skip += 1;
        }
        let shown: String = chars[skip..].iter().collect();
        let wide = font::width(&shown, size);
        let left = if rect.height() > 50.0 {
            middle(rect).x - wide * 0.5
        } else {
            rect.min.x + 12.0
        };
        let top = middle(rect).y - size * 0.55;
        let mut over = ink.over(1, 1.0);
        over.text(Vec2::new(left, top), size, ink::TEXT, &shown);
        let held = match &self.grip {
            Some(Grip::Digits { run, .. }) => Some(run.0),
            _ => None,
        };
        for (n, (from, to)) in feel::runs(text).into_iter().enumerate() {
            if from < skip {
                continue;
            }
            let before: String = chars[skip..from].iter().collect();
            let digits: String = chars[from..to].iter().collect();
            let x = left + font::width(&before, size);
            let w = font::width(&digits, size);
            let lit = held == Some(from);
            let line = Rect::from_xywh(x, top + size + 3.0, w, if lit { 3.0 } else { 2.0 });
            over.rect(
                line,
                1.0,
                faded(ink::ACTIVE, if lit { 1.0 } else { 0.65 }),
                ink::NONE,
            );
            if lit {
                over.text(Vec2::new(x, top), size, ink::ACTIVE, &digits);
            }
            // A finger is wider than a digit.
            let wide = (w + 16.0).max(34.0);
            let zone = Rect::from_xywh(x + w * 0.5 - wide * 0.5, rect.min.y, wide, rect.height());
            parts.push((Part::Run(n), zone));
        }
    }

    fn draw_list(&self, ink: &mut Ink<'_>, rect: Rect, parts: &mut Parts) {
        let count = self.row_count();
        if count == 0 {
            ink.rect(inset(rect, 2.0), 10.0, ink::WELL, ink::NONE);
            let says = if self.ty.text() {
                "Nothing in it yet"
            } else {
                "Pull a wire to what it names"
            };
            ink.over(1, 1.0).text_in(rect, 13.0, ink::FAINT, says);
            return;
        }
        for n in 0..count {
            let name = if self.ty.text() {
                self.texts[n].as_str()
            } else {
                self.links[n].name.as_str()
            };
            let mut row = row_of(rect, rect.min.y + n as f32 * ROW, ROW - 5.0);
            let (mut light, mut going, mut lifted) = (1.0f32, 0.0f32, false);
            match &self.grip {
                Some(Grip::Row { n: held, by, .. }) if *held == n => {
                    lifted = true;
                    going = ((by.x.abs() - 20.0) / (FLING - 20.0)).clamp(0.0, 1.0);
                    light = 1.0 - 0.45 * going;
                    row = Rect::from_xywh(
                        row.min.x + by.x,
                        row.min.y + if going > 0.9 { by.y * 0.3 } else { by.y },
                        row.width(),
                        row.height(),
                    );
                }
                _ => {
                    let by = self.rows.get(n).map_or(0.0, |s| s.at);
                    row = Rect::from_xywh(row.min.x, row.min.y + by, row.width(), row.height());
                }
            }
            let mut pen = ink.over(if lifted { 3 } else { 0 }, light);
            if lifted {
                pen.rect(
                    Rect::from_xywh(row.min.x, row.min.y + 5.0, row.width(), row.height()),
                    11.0,
                    Rgba::new(0.0, 0.0, 0.0, 0.35),
                    ink::NONE,
                );
            }
            let fill = if lifted {
                mixed(
                    Rgba::new(0.2, 0.215, 0.25, 1.0),
                    faded(ink::GOING, 0.9),
                    going,
                )
            } else {
                ink::STRIP
            };
            pen.rect(row, 11.0, fill, ink::NONE);
            let mut over = pen.over(1, 1.0);
            // Where a thumb goes.
            for k in 0..3 {
                for j in 0..2 {
                    over.disc(
                        Vec2::new(
                            row.min.x + 13.0 + j as f32 * 6.0,
                            middle(row).y - 6.0 + k as f32 * 6.0,
                        ),
                        1.5,
                        ink::FAINT,
                    );
                }
            }
            let shown = font::fit(name, row.width() - 90.0, 15.0);
            over.text(
                Vec2::new(row.min.x + 32.0, middle(row).y - 8.0),
                15.0,
                if self.ty.text() {
                    ink::TEXT
                } else {
                    ink::DRIVEN
                },
                if shown.is_empty() { "(empty)" } else { &shown },
            );
            if going > 0.0 {
                let says = if going >= 1.0 {
                    "let go to drop it"
                } else {
                    "off to drop it"
                };
                over.text_to(
                    Vec2::new(row.max.x - 12.0, middle(row).y - 7.0),
                    12.0,
                    faded(ink::TEXT, going),
                    says,
                );
            }
            parts.push((Part::Row(n), row));
        }
    }

    /// The least and most the wave is drawn between: a little over what
    /// the window holds, and held still while a hand pulls on it.
    pub(super) fn wave_range(&self, wave: &Wave) -> (f64, f64) {
        if let Some(Grip::Wave { range, .. }) = &self.grip {
            return *range;
        }
        let (from, to) = (self.window.0 as usize, self.window.1.ceil() as usize);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for lane in 0..wave.stride() {
            if let Some((l, h)) = wave.span(lane, from, to) {
                (low, high) = (low.min(l), high.max(h));
            }
        }
        if !low.is_finite() || !high.is_finite() {
            return (0.0, 1.0);
        }
        // A flat wave has a unit about it to be pulled into.
        let room = ((high - low) * 0.18).max(if high - low < 1e-9 {
            high.abs().max(1.0) * 0.5
        } else {
            0.0
        });
        (low - room, high + room)
    }

    fn draw_wave(&self, ink: &mut Ink<'_>, rect: Rect, wave: &Wave, parts: &mut Parts) {
        let held = matches!(self.grip, Some(Grip::Wave { .. }));
        ink.rect(
            rect,
            12.0,
            ink::WELL,
            faded(ink::ACTIVE, if held { 0.7 } else { 0.0 }),
        );
        if wave.is_empty() {
            ink.over(1, 1.0)
                .text_in(rect, 13.0, ink::FAINT, "Empty: draw its end out");
            return;
        }
        parts.push((Part::Wave, rect));
        let (low, high) = self.wave_range(wave);
        let (from, to) = self.window;
        let inner = inset(rect, 8.0);
        let y = |v: f64| {
            let t = (high - v) / (high - low).max(1e-12);
            // What is pulled past the top goes on, faintly held in.
            inner.min.y + (t.clamp(-0.04, 1.04) as f32) * inner.height()
        };
        if low < 0.0 && high > 0.0 {
            ink.over(1, 1.0).line(
                &[
                    Vec2::new(rect.min.x + 6.0, y(0.0)),
                    Vec2::new(rect.max.x - 6.0, y(0.0)),
                ],
                1.0,
                Rgba::new(1.0, 1.0, 1.0, 0.12),
            );
        }
        let columns = (rect.width() / 2.0) as usize;
        let per = (to - from) / columns as f64;
        let many = wave.stride() > 4;
        for lane in 0..wave.stride() {
            let colour = match self.ty.form {
                _ if many => faded(ink::LANES[(lane / 4).min(3)], 0.5),
                ValueForm::Colour => ink::LANES[lane.min(3)],
                ValueForm::Quaternion => ink::LANES[(lane + 3) % 4],
                _ if wave.stride() == 1 => ink::ACTIVE,
                _ => ink::LANES[lane.min(3)],
            };
            if per >= 1.0 {
                // The least and most under each column, as one shape.
                let (mut above, mut below) = (Vec::new(), Vec::new());
                for c in 0..=columns {
                    let a = from + c as f64 * per;
                    if a >= wave.len() as f64 {
                        break;
                    }
                    let (l, h) = wave
                        .span(
                            lane,
                            a as usize,
                            ((a + per).ceil() as usize).max(a as usize + 1),
                        )
                        .unwrap_or((0.0, 0.0));
                    let x = rect.min.x + c as f32 * 2.0;
                    above.push(Vec2::new(x, y(h) - 0.8));
                    below.push(Vec2::new(x, y(l) + 0.8));
                }
                let line = above.clone();
                above.extend(below.into_iter().rev());
                ink.over(1, 1.0).shape(&above, faded(colour, 0.42));
                ink.over(2, 1.0).line(&line, 1.0, faded(colour, 0.8));
            } else {
                let wide = 1.0 / per as f32 * 2.0;
                let mut line = Vec::new();
                for i in from as usize..(to.ceil() as usize).min(wave.len()) {
                    let x = rect.min.x + ((i as f64 + 0.5 - from) / per) as f32 * 2.0;
                    line.push(Vec2::new(
                        x.clamp(rect.min.x + 2.0, rect.max.x - 2.0),
                        y(wave.element(i)[lane]),
                    ));
                }
                ink.over(1, 1.0).line(&line, 1.6, faded(colour, 0.85));
                if wide > 9.0 {
                    for p in &line {
                        ink.over(2, 1.0).disc(*p, 2.6, colour);
                    }
                }
            }
        }
        let x = |i: f64| rect.min.x + ((i - from) / (to - from).max(1e-9)) as f32 * rect.width();
        let chosen = x(self.element as f64 + 0.5);
        if chosen >= rect.min.x && chosen <= rect.max.x {
            ink.over(3, 1.0).rect(
                Rect::from_xywh(chosen - 0.75, rect.min.y + 4.0, 1.5, rect.height() - 8.0),
                0.75,
                faded(ink::TEXT, 0.55),
                ink::NONE,
            );
        }
        if let Some(Grip::Wave { from: down, .. }) = &self.grip {
            // What the hand takes in.
            let wide = self.width.min(rect.width());
            let l = (down.x - wide).max(rect.min.x);
            let r = (down.x + wide).min(rect.max.x);
            ink.over(1, 1.0).rect(
                Rect::from_xywh(l, rect.min.y + 3.0, r - l, rect.height() - 6.0),
                8.0,
                faded(ink::ACTIVE, 0.13),
                ink::NONE,
            );
        }
    }

    fn draw_window(&self, ink: &mut Ink<'_>, rect: Rect, wave: &Wave, parts: &mut Parts) {
        if wave.is_empty() {
            return;
        }
        let bar = Rect::from_xywh(rect.min.x, rect.min.y + 7.0, rect.width(), 8.0);
        ink.rect(bar, 4.0, ink::WELL, ink::NONE);
        let len = wave.len() as f64;
        let l = bar.min.x + (self.window.0 / len) as f32 * bar.width();
        let r = bar.min.x + (self.window.1 / len) as f32 * bar.width();
        let held = matches!(self.grip, Some(Grip::Window { .. }));
        ink.over(1, 1.0).rect(
            Rect::from_xywh(l, bar.min.y, (r - l).max(8.0), bar.height()),
            4.0,
            if held {
                ink::ACTIVE
            } else {
                Rgba::new(1.0, 1.0, 1.0, 0.3)
            },
            ink::NONE,
        );
        parts.push((Part::Window, rect));
    }

    fn draw_index(&self, ink: &mut Ink<'_>, rect: Rect, wave: &Wave, parts: &mut Parts) {
        let end = 92.0;
        let index = Rect::from_xywh(rect.min.x, rect.min.y, rect.width() - end - GAP, LANE - 4.0);
        let length = Rect::from_xywh(rect.max.x - end, rect.min.y, end, LANE - 4.0);
        if !wave.is_empty() {
            let held = matches!(self.grip, Some(Grip::Index(_)));
            ink.rect(
                index,
                9.0,
                ink::STRIP,
                faded(ink::ACTIVE, if held { 0.8 } else { 0.0 }),
            );
            let pixels = 1.0 / (wave.len() as f64 / 900.0).max(0.1);
            if held {
                ink.over(0, 0.6).ruler(
                    index,
                    self.element as f64,
                    pixels,
                    (Some(0.0), Some(wave.len() as f64 - 1.0)),
                    ink::DIM,
                );
            }
            let mut over = ink.over(2, 1.0);
            over.text(
                Vec2::new(index.min.x + 12.0, index.min.y + 10.0),
                13.0,
                ink::DIM,
                "element",
            );
            over.text_to(
                Vec2::new(index.max.x - 12.0, index.min.y + 9.0),
                16.0,
                ink::TEXT,
                &self.element.to_string(),
            );
            parts.push((Part::Index, index));
        }
        let fixed = self.fixed_length();
        ink.rect(
            length,
            9.0,
            if fixed { ink::NONE } else { ink::STRIP },
            ink::NONE,
        );
        let count = short(wave.len());
        let mut over = ink.over(1, 1.0);
        if fixed {
            over.text_in(length, 13.0, ink::FAINT, &format!("of {count}"));
        } else {
            over.text_in(
                Rect::from_xywh(
                    length.min.x,
                    length.min.y,
                    length.width() - 18.0,
                    length.height(),
                ),
                14.0,
                ink::TEXT,
                &format!("of {count}"),
            );
            // An end to draw out.
            let x = length.max.x - 14.0;
            for k in 0..2 {
                over.rect(
                    Rect::from_xywh(
                        x + k as f32 * 4.0,
                        length.min.y + 10.0,
                        2.0,
                        length.height() - 20.0,
                    ),
                    1.0,
                    ink::ACTIVE,
                    ink::NONE,
                );
            }
            parts.push((Part::Length, length));
        }
    }

    fn draw_brushes(&self, ink: &mut Ink<'_>, rect: Rect, sculpt: &Sculpt, parts: &mut Parts) {
        let puck = Rect::from_xywh(rect.min.x, rect.min.y, FIGURE, FIGURE);
        let held = matches!(self.grip, Some(Grip::Reach { .. }));
        ink.rect(
            puck,
            14.0,
            ink::WELL,
            faded(ink::ACTIVE, if held { 0.8 } else { 0.0 }),
        );
        let c = middle(puck);
        // As wide as it is on the mesh until that is wider than the well.
        let size = 54.0 * (1.0 - (-sculpt.reach / 90.0).exp()) + 4.0;
        let mut top = ink.over(1, 1.0);
        for n in 0..7 {
            let t = n as f32 / 7.0;
            let r = size * (1.0 - t * (1.0 - sculpt.firmness));
            top.disc(c, r, faded(ink::ACTIVE, 0.13));
        }
        top.over(1, 1.0)
            .circle(c, size, 1.5, faded(ink::ACTIVE, 0.95));
        top.over(1, 1.0).circle(
            c,
            (size * sculpt.firmness).max(2.0),
            1.0,
            faded(ink::TEXT, 0.6),
        );
        if !held {
            let says = "size + softness";
            let wide = font::width(says, 10.5);
            top.over(1, 1.0).text(
                Vec2::new(c.x - wide * 0.5, puck.max.y - 14.0),
                10.5,
                ink::DIM,
                says,
            );
        }
        parts.push((Part::Reach, puck));
        let left = puck.max.x + GAP;
        let (wide, tall) = ((rect.max.x - left - GAP) * 0.5, 40.0);
        for (n, brush) in Brush::ALL.iter().enumerate() {
            let pill = Rect::from_xywh(
                left + (n % 2) as f32 * (wide + GAP),
                rect.min.y + (n / 2) as f32 * (tall + GAP),
                wide,
                tall,
            );
            ink.pill(
                pill,
                brush.label(),
                if sculpt.brush == *brush { 1.0 } else { 0.0 },
            );
            parts.push((Part::Brush(n), pill));
        }
        let says = if sculpt.deformed() {
            "Draw on the mesh. The rig moves it;"
        } else {
            "Draw on the mesh to move it."
        };
        let then = if sculpt.deformed() {
            "its rest points are what is written."
        } else {
            "The eraser smooths."
        };
        let y = rect.min.y + 2.0 * (tall + GAP) + 3.0;
        ink.over(1, 1.0)
            .text(Vec2::new(left, y), 11.5, ink::DIM, says);
        ink.over(1, 1.0)
            .text(Vec2::new(left, y + 15.0), 11.5, ink::DIM, then);
    }

    fn draw_foot(&self, ink: &mut Ink<'_>, rect: Rect, around: &Scenery<'_>, parts: &mut Parts) {
        let mut x = rect.min.x;
        let mut pill = |ink: &mut Ink<'_>, part: Part, word: &str, lit: f32| {
            let wide = font::width(word, 13.0) + 26.0;
            let at = Rect::from_xywh(x, rect.min.y, wide, rect.height());
            ink.pill(at, word, lit);
            parts.push((part, at));
            x += wide + 6.0;
        };
        if !self.property.relationship && self.body != Body::Blank {
            let word = if around.keys { "Key" } else { "Default" };
            pill(ink, Part::Key, word, if around.keys { 1.0 } else { 0.0 });
            if self.body == Body::List {
                pill(ink, Part::Add, "Add", 0.0);
            } else {
                pill(ink, Part::Type, "Type", 0.0);
            }
        }
        if self.property.authored {
            pill(ink, Part::Reset, "Reset", 0.0);
        }
        // The socket a wire is pulled from.
        let word = match (self.property.relationship, self.links.first()) {
            (true, _) => "Pull a wire".to_string(),
            (false, Some(link)) => font::fit(&link.name, 90.0, 13.0),
            (false, None) => "Wire".to_string(),
        };
        let wide = font::width(&word, 13.0) + 40.0;
        let at = Rect::from_xywh(rect.max.x - wide, rect.min.y, wide, rect.height());
        let lit = if self.wiring() { 1.0 } else { 0.0 };
        ink.rect(
            at,
            rect.height() * 0.5,
            mixed(faded(ink::DRIVEN, 0.14), faded(ink::DRIVEN, 0.5), lit),
            ink::NONE,
        );
        let mut over = ink.over(1, 1.0);
        over.text(
            Vec2::new(at.min.x + 13.0, middle(at).y - 7.0),
            13.0,
            ink::DRIVEN,
            &word,
        );
        let socket = Vec2::new(at.max.x - 15.0, middle(at).y);
        over.disc(socket, 7.0, ink::DRIVEN);
        over.over(1, 1.0).disc(socket, 3.2, ink::FILL);
        parts.push((Part::Wire, at));
    }

    /// How much of `most` pixels a closed property's value takes.
    pub fn glance_width(&self, most: f32) -> f32 {
        let text = |text: &str| font::width(text, 15.0);
        let driven = !self.property.relationship && !self.links.is_empty();
        let wide = if driven || self.body == Body::List && !self.ty.text() {
            text(self.links.first().map_or("", |l| l.name.as_str())) + 30.0
        } else if self.ty.array && self.ty.numeric() && !self.single() {
            110.0
        } else {
            match self.body {
                Body::Lever => 58.0,
                Body::Tape => text(&feel::show(self.lane_value(0))).max(48.0),
                Body::Lanes if self.figure == Some(Figure::Wheel) => 96.0,
                Body::Lanes if self.figure == Some(Figure::Spin) => 44.0,
                Body::Cells => 44.0,
                Body::Drum if self.grip.is_none() => {
                    let chosen = self.texts.first().map_or("", String::as_str);
                    text(chosen.rsplit('/').next().unwrap_or("")) + 26.0
                }
                _ => most,
            }
        };
        wide.min(most)
    }

    /// Draws the value of a closed property across `rect`.
    pub fn draw_glance(&self, ink: &mut Ink<'_>, rect: Rect) {
        let c = middle(rect);
        let driven = !self.property.relationship && !self.links.is_empty();
        let quiet = if driven {
            ink::DRIVEN
        } else if self.property.authored {
            ink::TEXT
        } else {
            mixed(ink::DIM, ink::TEXT, 0.3)
        };
        let line = |ink: &mut Ink<'_>, text: &str, colour: Rgba| {
            let text = font::fit(text, rect.width() - 6.0, 15.0);
            ink.text_to(Vec2::new(rect.max.x - 2.0, c.y - 8.5), 15.0, colour, &text);
        };
        if driven {
            let name = self.links.first().map_or("", |l| l.name.as_str());
            return line(ink, name, ink::DRIVEN);
        }
        if self.ty.array && !self.single() {
            let word = format!("{} values", short(self.info.length as usize));
            if self.ty.text() && !self.texts.is_empty() {
                return line(ink, &self.texts.join(", "), quiet);
            }
            // A little wave says it opens into one.
            let wide = font::width(&word, 15.0);
            let x = rect.max.x - wide - 34.0;
            let ripple: Vec<Vec2> = (0..=12)
                .map(|n| {
                    let t = n as f32 / 12.0;
                    Vec2::new(x + t * 22.0, c.y - (t * std::f32::consts::TAU).sin() * 5.0)
                })
                .collect();
            ink.line(&ripple, 1.8, faded(ink::ACTIVE, 0.8));
            return line(ink, &word, quiet);
        }
        match self.body {
            Body::Lever => {
                let at = Rect::from_xywh(rect.max.x - 54.0, c.y - 13.0, 54.0, 26.0);
                ink.lever(at, self.lever.at);
            }
            Body::Tape => line(ink, &feel::show(self.lane_value(0)), quiet),
            Body::Lanes if self.figure == Some(Figure::Wheel) => self.draw_swatch(ink, rect),
            Body::Lanes if self.figure != Some(Figure::Spin) => {
                let wide = rect.width() / self.numbers.len().max(1) as f32;
                for (n, v) in self.numbers.iter().enumerate() {
                    let (_, colour) = self.lane_look(n);
                    let cell = Rect::from_xywh(
                        rect.min.x + n as f32 * wide,
                        rect.min.y,
                        wide - 4.0,
                        rect.height(),
                    );
                    let lit = self.lit[n.min(3)].at;
                    let size = 14.0 + 2.0 * lit;
                    let text = font::fit(&feel::show(*v), wide - 6.0, size);
                    ink.text_to(Vec2::new(cell.max.x, c.y - size * 0.6), size, quiet, &text);
                    ink.rect(
                        Rect::from_xywh(
                            cell.min.x + 4.0,
                            cell.max.y - 8.0,
                            cell.width() - 4.0,
                            2.0 + lit,
                        ),
                        1.0,
                        faded(colour, 0.55 + 0.45 * lit),
                        ink::NONE,
                    );
                }
            }
            Body::Lanes | Body::Cells => {
                let own = if self.figure == Some(Figure::Spin) {
                    super::pad::quat_matrix(&self.numbers)
                } else {
                    super::pad::widened(&self.numbers)
                };
                let r = 17.0;
                let at = Vec2::new(rect.max.x - r - 2.0, c.y);
                ink.ball(at, r, &own, &IDENTITY, None);
            }
            Body::Drum if !self.choices.is_empty() => {
                // The choice, the others going by as it is flicked through.
                let first = (self.drum.at - 1.0).floor().max(0.0) as usize;
                let mut left = rect.max.x;
                for n in first..(first + 4).min(self.choices.len()) {
                    let off = n as f32 - self.drum.at;
                    let fade = if off < 0.0 { 1.0 } else { 1.4 };
                    let light = (1.0 - off.abs() * fade).clamp(0.0, 1.0);
                    if light < 0.05 {
                        continue;
                    }
                    let name = self.choices[n].rsplit('/').next().unwrap_or("");
                    let name = if name.is_empty() { "(none)" } else { name };
                    let name = font::fit(name, rect.width() - 24.0, 15.0);
                    let x = rect.max.x - 2.0 + off * 72.0 - font::width(&name, 15.0);
                    left = left.min(x);
                    ink.over(0, light * light)
                        .text(Vec2::new(x, c.y - 8.5), 15.0, quiet, &name);
                }
                // There is more either way.
                let x = (left - 14.0).max(rect.min.x + 4.0);
                for (side, more) in [
                    (-1.0, self.drum.at > 0.5),
                    (1.0, self.drum.at < self.choices.len() as f32 - 1.5),
                ] {
                    let y = c.y + side * 4.5;
                    let chevron = [
                        Vec2::new(x - 4.0, y),
                        Vec2::new(x, y + side * 4.0),
                        Vec2::new(x + 4.0, y),
                    ];
                    let light = if more { 0.8 } else { 0.25 };
                    ink.line(&chevron, 1.6, faded(ink::ACTIVE, light));
                }
            }
            Body::Drum | Body::Words => {
                let text = self.texts.first().map_or("", String::as_str);
                let name = if self.ty.form == ValueForm::Asset {
                    text.rsplit('/').next().unwrap_or(text)
                } else {
                    text
                };
                if name.is_empty() {
                    line(ink, "empty", ink::FAINT);
                } else {
                    line(ink, name, quiet);
                }
            }
            Body::List => {
                let word = match self.links.as_slice() {
                    [] => "nothing yet".to_string(),
                    [one] => one.name.clone(),
                    [one, rest @ ..] => format!("{} +{}", one.name, rest.len()),
                };
                line(
                    ink,
                    &word,
                    if self.links.is_empty() {
                        ink::FAINT
                    } else {
                        ink::DRIVEN
                    },
                );
            }
            Body::Blank => line(ink, "-", ink::FAINT),
        }
    }

    fn draw_swatch(&self, ink: &mut Ink<'_>, rect: Rect) {
        let c = middle(rect);
        let held = matches!(self.grip, Some(Grip::Hue { .. } | Grip::Scrub(_)));
        let wide = if held { rect.width() } else { 92.0 };
        let at = Rect::from_xywh(rect.max.x - wide, c.y - 13.0, wide, 26.0);
        ink.rect(at, 13.0, self.swatch(), Rgba::new(1.0, 1.0, 1.0, 0.25));
    }

    /// The name as a strip shows it: the last word, and what is before it.
    pub fn names(&self) -> (&str, &str) {
        let name = self.property.name.as_str();
        let last = leaf(name);
        (last, name[..name.len() - last.len()].trim_end_matches(':'))
    }
}

/// A count in as few letters as say it.
pub fn short(n: usize) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}
