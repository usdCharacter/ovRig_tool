//! What the panels a hand works in are drawn with: shapes that fade
//! together, a ruler that slides under a mark, a ball that turns, a colour
//! wheel.

use crate::{theme, Icon};
use ovrig_types::draw::{DrawList, Glass, Prim, PrimKind};
use ovrig_types::math::{self, Vec3};
use ovrig_types::{font, Matrix4, Rect, Rgba, Vec2};
use std::f32::consts::{PI, TAU};

/// Behind everything.
pub const FILL: Rgba = Rgba::new(0.098, 0.105, 0.12, 0.985);
/// A strip at rest.
pub const STRIP: Rgba = Rgba::new(1.0, 1.0, 1.0, 0.05);
/// A well a figure or a ruler sits in.
pub const WELL: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.28);
/// What is said quietly.
pub const DIM: Rgba = Rgba::new(0.58, 0.6, 0.66, 1.0);
/// What is said quietly over the scene: lighter than [`DIM`], to read at
/// arm's length over bright skin.
pub const SOFT: Rgba = Rgba::new(0.78, 0.8, 0.84, 1.0);
/// The dark body behind words and icons on glass, so they read over bright
/// skin.
pub const BODY: Rgba = Rgba::new(0.05, 0.06, 0.08, 1.0);
/// What is hardly said.
pub const FAINT: Rgba = Rgba::new(0.58, 0.6, 0.66, 0.45);
/// A keyed value.
pub const KEYED: Rgba = Rgba::new(0.45, 0.85, 0.45, 1.0);
/// A value something else drives.
pub const DRIVEN: Rgba = Rgba::new(0.45, 0.68, 0.98, 1.0);
/// What is about to go.
pub const GOING: Rgba = Rgba::new(0.98, 0.42, 0.38, 1.0);
/// The accent.
pub const ACTIVE: Rgba = theme::ACTIVE;
/// Text.
pub const TEXT: Rgba = theme::TEXT;
/// Nothing.
pub const NONE: Rgba = theme::NONE;

/// The lanes of a vector: x, y, z and w.
pub const LANES: [Rgba; 4] = [
    Rgba::new(0.97, 0.45, 0.43, 1.0),
    Rgba::new(0.5, 0.86, 0.49, 1.0),
    Rgba::new(0.47, 0.64, 1.0, 1.0),
    Rgba::new(0.85, 0.78, 0.6, 1.0),
];

/// A colour with its opacity scaled.
pub fn faded(colour: Rgba, by: f32) -> Rgba {
    Rgba::new(colour.r, colour.g, colour.b, colour.a * by.clamp(0.0, 1.0))
}

/// One colour `t` of the way to another.
pub fn mixed(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

/// The middle of a rectangle.
pub fn middle(r: Rect) -> Vec2 {
    Vec2::new((r.min.x + r.max.x) * 0.5, (r.min.y + r.max.y) * 0.5)
}

/// A rectangle with this much taken off every side, or added to it.
pub fn inset(r: Rect, by: f32) -> Rect {
    Rect::from_xywh(
        r.min.x + by,
        r.min.y + by,
        (r.width() - 2.0 * by).max(0.0),
        (r.height() - 2.0 * by).max(0.0),
    )
}

/// How wide the plate under a word is ([`Ink::plate`]).
pub fn plate_width(text: &str, size: f32) -> f32 {
    font::width(text, size) + 18.0
}

/// A pen that draws at one opacity, on one layer.
pub struct Ink<'a> {
    /// What it draws into.
    pub list: &'a mut DrawList,
    /// How solid everything it draws is.
    pub alpha: f32,
    /// The layer.
    pub layer: u32,
}

impl Ink<'_> {
    /// The same pen, `up` layers higher and fainter by `alpha`.
    pub fn over(&mut self, up: u32, alpha: f32) -> Ink<'_> {
        Ink {
            list: &mut *self.list,
            alpha: self.alpha * alpha.clamp(0.0, 1.0),
            layer: self.layer + up,
        }
    }

    /// A rectangle, rounded.
    pub fn rect(&mut self, rect: Rect, radius: f32, fill: Rgba, stroke: Rgba) {
        if self.alpha > 0.01 {
            self.list.rect(
                rect,
                radius,
                faded(fill, self.alpha),
                faded(stroke, self.alpha),
                self.layer,
            );
        }
    }

    /// A disc.
    pub fn disc(&mut self, centre: Vec2, radius: f32, fill: Rgba) {
        if self.alpha > 0.01 {
            self.list
                .disc(centre, radius, faded(fill, self.alpha), self.layer);
        }
    }

    /// Joined lines.
    pub fn line(&mut self, points: &[Vec2], width: f32, colour: Rgba) {
        if self.alpha > 0.01 && points.len() > 1 {
            self.list
                .polyline(points, width, faded(colour, self.alpha), self.layer);
        }
    }

    /// A filled outline.
    pub fn shape(&mut self, points: &[Vec2], fill: Rgba) {
        if self.alpha > 0.01 {
            self.list
                .polygon(points, faded(fill, self.alpha), NONE, self.layer);
        }
    }

    /// Joined lines through points as they come, with nothing kept.
    pub fn path(&mut self, points: impl IntoIterator<Item = Vec2>, width: f32, colour: Rgba) {
        if self.alpha <= 0.01 {
            return;
        }
        let (first, count, _) = self.lay(points);
        if count > 1 {
            self.list.prims.push(Prim {
                kind: PrimKind::Polyline,
                bounds: [0.0; 4],
                radius_or_width: width,
                extra: 0.0,
                fill: NONE,
                stroke: faded(colour, self.alpha),
                first,
                count,
                layer: self.layer,
            });
        }
    }

    /// A filled outline through points as they come.
    pub fn fill(&mut self, points: impl IntoIterator<Item = Vec2>, fill: Rgba) {
        if self.alpha <= 0.01 {
            return;
        }
        let (first, count, to) = self.lay(points);
        if count > 2 {
            self.outline(first as usize, count as usize, to, fill);
        }
    }

    /// A line laid as one shape, so where its pieces meet a see-through
    /// colour is no darker. One that ends where it began is a loop.
    pub fn ribbon(&mut self, points: impl IntoIterator<Item = Vec2>, width: f32, colour: Rgba) {
        if self.alpha <= 0.01 {
            return;
        }
        let (first, count, _) = self.lay(points);
        let (first, count) = (first as usize, count as usize);
        if count > 1 {
            // Out along one side and back along the other, from the line
            // just laid, which then makes way for them.
            let start = first * 2;
            let at = |list: &DrawList, n: usize| {
                Vec2::new(list.points[start + 2 * n], list.points[start + 2 * n + 1])
            };
            let last = count - 1;
            let ends = at(self.list, 0).distance(at(self.list, last));
            let looped = count > 3 && ends < 0.01;
            for step in 0..count * 2 {
                let (n, side) = if step < count {
                    (step, 0.5)
                } else {
                    (2 * count - 1 - step, -0.5)
                };
                let before = match n {
                    0 if looped => last - 1,
                    0 => 0,
                    _ => n - 1,
                };
                let after = match n {
                    _ if n < last => n + 1,
                    _ if looped => 1,
                    _ => last,
                };
                let way = at(self.list, after) - at(self.list, before);
                let by = side * width / way.length().max(1e-6);
                let p = at(self.list, n);
                self.list
                    .points
                    .extend([p.x - way.y * by, p.y + way.x * by]);
            }
            self.list.points.drain(start..start + 2 * count);
            let (mut lo, mut hi) = (at(self.list, 0), at(self.list, 0));
            for n in 1..count * 2 {
                let p = at(self.list, n);
                lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
                hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
            }
            self.outline(first, count * 2, [lo.x, lo.y, hi.x, hi.y], colour);
        }
    }

    /// Fills what points already in the list go round.
    fn outline(&mut self, first: usize, count: usize, [x0, y0, x1, y1]: [f32; 4], fill: Rgba) {
        self.list.prims.push(Prim {
            kind: PrimKind::Polygon,
            bounds: [x0, y0, x1 - x0, y1 - y0],
            radius_or_width: 1.0,
            extra: 0.0,
            fill: faded(fill, self.alpha),
            stroke: NONE,
            first: first as u32,
            count: count as u32,
            layer: self.layer,
        });
    }

    /// Adds points to the list: where they start, how many, and the box
    /// they fill.
    fn lay(&mut self, points: impl IntoIterator<Item = Vec2>) -> (u32, u32, [f32; 4]) {
        let first = self.list.points.len() / 2;
        let mut to = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in points {
            self.list.points.extend([p.x, p.y]);
            to = [
                to[0].min(p.x),
                to[1].min(p.y),
                to[2].max(p.x),
                to[3].max(p.y),
            ];
        }
        let count = self.list.points.len() / 2 - first;
        (first as u32, count as u32, to)
    }

    /// A segment of a ring between two angles, 0 being to the right and
    /// going clockwise.
    fn segment(&mut self, centre: Vec2, radii: (f32, f32), from: f32, to: f32, colour: Rgba) {
        self.list.prims.push(Prim {
            kind: PrimKind::Arc,
            bounds: [centre.x, centre.y, radii.0.max(0.0), radii.1],
            radius_or_width: from,
            extra: to,
            fill: faded(colour, self.alpha),
            stroke: NONE,
            first: 0,
            count: 0,
            layer: self.layer,
        });
    }

    /// A whole ring, `width` across its line.
    pub fn ring(&mut self, centre: Vec2, radius: f32, width: f32, colour: Rgba) {
        if self.alpha > 0.01 && radius > 0.0 {
            let half = width * 0.5;
            self.segment(centre, (radius - half, radius + half), 0.0, TAU, colour);
        }
    }

    /// `part` of a ring, 0 to 1, clockwise from the top with round ends.
    pub fn sweep(&mut self, centre: Vec2, radius: f32, width: f32, part: f32, colour: Rgba) {
        let part = part.clamp(0.0, 1.0);
        if part > 0.995 {
            self.ring(centre, radius, width, colour);
        } else if part > 0.0 {
            let from = -PI * 0.5;
            self.arc(centre, radius, width, (from, from + part * TAU), colour);
        }
    }

    /// The part of a ring between two angles, with round ends.
    pub fn arc(&mut self, centre: Vec2, radius: f32, width: f32, ends: (f32, f32), colour: Rgba) {
        if self.alpha <= 0.01 {
            return;
        }
        let half = width * 0.5;
        let (from, to) = ends;
        self.segment(centre, (radius - half, radius + half), from, to, colour);
        // Half a disc on each end, so nothing is drawn twice.
        for (at, turn) in [(from, -PI), (to, 0.0)] {
            let (s, c) = at.sin_cos();
            let end = Vec2::new(centre.x + c * radius, centre.y + s * radius);
            self.segment(end, (0.0, half), at + turn, at + turn + PI, colour);
        }
    }

    /// A pane of glass, fading with the pen: its lens, frost and light go
    /// together.
    pub fn glass(&mut self, rect: Rect, radius: f32, glass: &Glass) {
        if self.alpha > 0.02 {
            let by = self.alpha.min(1.0);
            let glass = Glass {
                tint: faded(glass.tint, by),
                rim: faded(glass.rim, by),
                depth: glass.depth * by,
                frost: glass.frost * by,
                ..*glass
            };
            self.list.glass_rect(rect, radius, &glass, self.layer);
        }
    }

    /// A pill of glass dark enough inside to read words on over bright
    /// skin.
    pub fn dark_glass(&mut self, rect: Rect, radius: f32) {
        self.glass(rect, radius, &theme::GLASS_PILL);
        self.rect(inset(rect, 1.0), radius - 1.0, faded(BODY, 0.7), NONE);
    }

    /// A pill of glass lit with the accent, dark enough to read words on.
    pub fn lit_glass(&mut self, rect: Rect, radius: f32) {
        self.glass(rect, radius, &theme::GLASS_LIT);
        let inside = inset(rect, 1.5);
        self.rect(inside, radius - 1.5, faded(BODY, 0.78), NONE);
        self.rect(inside, radius - 1.5, faded(ACTIVE, 0.3), NONE);
    }

    /// A bead of glass lit with the accent.
    pub fn lit_bead(&mut self, centre: Vec2, radius: f32) {
        let across = radius * 2.0;
        let rect = Rect::from_xywh(centre.x - radius, centre.y - radius, across, across);
        self.lit_glass(rect, radius);
    }

    /// A bead of glass.
    pub fn bead(&mut self, centre: Vec2, radius: f32, glass: &Glass) {
        let across = radius * 2.0;
        let rect = Rect::from_xywh(centre.x - radius, centre.y - radius, across, across);
        self.glass(rect, radius, glass);
    }

    /// An icon.
    pub fn icon(&mut self, icon: Icon, at: Vec2, size: f32, colour: Rgba) {
        if self.alpha > 0.01 && size > 1.0 {
            icon.draw(self.list, at, size, faded(colour, self.alpha), self.layer);
        }
    }

    /// An icon with a halo behind it, to read over clear glass.
    pub fn icon_haloed(&mut self, icon: Icon, at: Vec2, size: f32, colour: Rgba) {
        self.icon(icon, Vec2::new(at.x + 1.0, at.y + 1.5), size, theme::HALO);
        self.icon(icon, at, size, colour);
    }

    /// Text by the middle of its left edge.
    pub fn text_at(&mut self, at: Vec2, size: f32, colour: Rgba, text: &str) {
        self.text(Vec2::new(at.x, at.y - size * 0.48), size, colour, text);
    }

    /// Text about a point.
    pub fn text_about(&mut self, at: Vec2, size: f32, colour: Rgba, text: &str) {
        let x = at.x - font::width(text, size) * 0.5;
        self.text_at(Vec2::new(x, at.y), size, colour, text);
    }

    /// A word on a plate of glass about a point, as the wheel's labels are.
    pub fn plate(&mut self, at: Vec2, size: f32, colour: Rgba, text: &str) {
        let wide = plate_width(text, size);
        let rect = Rect::from_xywh(at.x - wide * 0.5, at.y - 10.0, wide, 20.0);
        self.dark_glass(rect, 10.0);
        self.text_about(Vec2::new(at.x + 1.0, at.y + 1.0), size, theme::HALO, text);
        self.text_about(at, size, colour, text);
    }

    /// A circle drawn as a line.
    pub fn circle(&mut self, centre: Vec2, radius: f32, width: f32, colour: Rgba) {
        let points: Vec<Vec2> = (0..=40)
            .map(|n| {
                let (s, c) = (n as f32 / 40.0 * TAU).sin_cos();
                Vec2::new(centre.x + c * radius, centre.y + s * radius)
            })
            .collect();
        self.line(&points, width, colour);
    }

    /// Text from its top left.
    pub fn text(&mut self, at: Vec2, size: f32, colour: Rgba, text: &str) {
        if self.alpha > 0.01 && !text.is_empty() {
            self.list
                .text(at, size, faded(colour, self.alpha), text, self.layer);
        }
    }

    /// Text that ends at `at.x`.
    pub fn text_to(&mut self, at: Vec2, size: f32, colour: Rgba, text: &str) {
        let x = at.x - font::width(text, size);
        self.text(Vec2::new(x, at.y), size, colour, text);
    }

    /// Text in the middle of a rectangle.
    pub fn text_in(&mut self, rect: Rect, size: f32, colour: Rgba, text: &str) {
        let c = middle(rect);
        let x = c.x - font::width(text, size) * 0.5;
        self.text(Vec2::new(x, c.y - size * 0.52), size, colour, text);
    }

    /// A pill with a word in it.
    pub fn pill(&mut self, rect: Rect, word: &str, lit: f32) {
        let fill = mixed(Rgba::new(1.0, 1.0, 1.0, 0.07), faded(ACTIVE, 0.9), lit);
        self.rect(rect, rect.height() * 0.5, fill, NONE);
        let ink = mixed(TEXT, Rgba::new(0.09, 0.07, 0.04, 1.0), lit);
        self.over(1, 1.0).text_in(rect, 13.0, ink, word);
    }

    /// A ruler sliding under a mark at its middle: `value` is under the
    /// mark and a unit is `pixels` long. What is past `low` or `high` is
    /// hatched out. Ticks thin toward the ends, and as the ruler changes
    /// scale the ones between fade in and out.
    pub fn ruler(
        &mut self,
        rect: Rect,
        value: f64,
        pixels: f64,
        ends: (Option<f64>, Option<f64>),
        colour: Rgba,
    ) {
        self.rect(rect, 10.0, WELL, NONE);
        let centre = middle(rect).x;
        let half = rect.width() * 0.5;
        let x = |v: f64| centre + ((v - value) * pixels) as f32;
        for (end, below) in [(ends.0, true), (ends.1, false)] {
            let Some(end) = end else { continue };
            let edge = x(end).clamp(rect.min.x, rect.max.x);
            let past = if below {
                Rect::from_xywh(rect.min.x, rect.min.y, edge - rect.min.x, rect.height())
            } else {
                Rect::from_xywh(edge, rect.min.y, rect.max.x - edge, rect.height())
            };
            if past.width() > 0.5 {
                self.rect(past, 0.0, faded(GOING, 0.16), NONE);
                self.rect(
                    Rect::from_xywh(edge - 0.75, rect.min.y + 3.0, 1.5, rect.height() - 6.0),
                    0.0,
                    faded(GOING, 0.8),
                    NONE,
                );
            }
        }
        // The least of 1, 2, 5 times a power of ten that is 64 pixels.
        let least = 64.0 / pixels.max(1e-12);
        let power = 10f64.powf(least.log10().floor());
        let major = [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .map(|m| m * power)
            .find(|m| *m >= least)
            .unwrap_or(10.0 * power);
        let minor = major
            / if (major / power).round() == 2.0 {
                4.0
            } else {
                5.0
            };
        let reach = f64::from(half) / pixels;
        let first = ((value - reach) / minor).ceil() as i64;
        let last = ((value + reach) / minor).floor() as i64;
        let per = (major / minor).round() as i64;
        let crowd = ((minor * pixels) as f32 / 9.0).clamp(0.25, 1.0);
        for n in first..=last.min(first + 400) {
            let at = x(n as f64 * minor);
            let edge = 1.0 - ((at - centre).abs() / half).powi(3);
            if edge <= 0.02 {
                continue;
            }
            let whole = n % per == 0;
            let tall = rect.height() * if whole { 0.42 } else { 0.22 };
            let ink = if whole {
                faded(colour, edge * 0.95)
            } else {
                faded(colour, edge * 0.5 * crowd)
            };
            self.rect(
                Rect::from_xywh(at - 0.75, rect.max.y - tall - 3.0, 1.5, tall),
                0.75,
                ink,
                NONE,
            );
            if whole && rect.height() >= 40.0 {
                let name = crate::feel::show(n as f64 * minor);
                let wide = font::width(&name, 11.0);
                if at - wide * 0.5 > rect.min.x + 4.0 && at + wide * 0.5 < rect.max.x - 4.0 {
                    let top = rect.min.y + 6.0;
                    self.text(
                        Vec2::new(at - wide * 0.5, top),
                        11.0,
                        faded(DIM, edge),
                        &name,
                    );
                }
            }
        }
        let mark = self.over(1, 1.0);
        let mut mark = mark;
        mark.rect(
            Rect::from_xywh(centre - 1.25, rect.min.y + 2.0, 2.5, rect.height() - 4.0),
            1.25,
            ACTIVE,
            NONE,
        );
    }

    /// A lever `t` of the way over, in the middle of `rect`.
    pub fn lever(&mut self, rect: Rect, t: f32) {
        let tall = rect.height().min(34.0);
        let wide = (tall * 1.95).min(rect.width());
        let c = middle(rect);
        let track = Rect::from_xywh(c.x - wide * 0.5, c.y - tall * 0.5, wide, tall);
        self.rect(
            track,
            tall * 0.5,
            mixed(Rgba::new(1.0, 1.0, 1.0, 0.12), ACTIVE, t),
            NONE,
        );
        let knob = tall * 0.5 - 3.0;
        // A knob squashes a little as it goes.
        let run = wide - tall;
        let x = track.min.x + tall * 0.5 + run * t.clamp(-0.12, 1.12);
        let stretch = 1.0 + 0.22 * (1.0 - (2.0 * t.clamp(0.0, 1.0) - 1.0).abs());
        let body = Rect::from_xywh(
            x - knob * stretch,
            c.y - knob,
            knob * 2.0 * stretch,
            knob * 2.0,
        );
        self.over(1, 1.0)
            .rect(body, knob, Rgba::new(0.97, 0.97, 0.98, 1.0), NONE);
    }

    /// A ball turned by `world` (an object's axes in the world), seen from
    /// `camera`. `arrow` shows one direction in place of the three axes.
    pub fn ball(
        &mut self,
        centre: Vec2,
        radius: f32,
        world: &Matrix4,
        camera: &Matrix4,
        arrow: Option<Vec3>,
    ) {
        self.disc(centre, radius, Rgba::new(0.17, 0.185, 0.225, 1.0));
        for (n, (size, light)) in [(0.82, 0.03), (0.6, 0.035), (0.36, 0.04)]
            .into_iter()
            .enumerate()
        {
            let up = radius * (0.1 + 0.07 * n as f32);
            self.disc(
                Vec2::new(centre.x - up, centre.y - up),
                radius * size,
                Rgba::new(1.0, 1.0, 1.0, light),
            );
        }
        let eye = [
            math::axis(camera, 0),
            math::axis(camera, 1),
            math::axis(camera, 2),
        ];
        let seen = |d: Vec3| -> (Vec2, f32) {
            let v = eye.map(|e| math::dot(d, e) as f32);
            (
                Vec2::new(centre.x + v[0] * radius, centre.y - v[1] * radius),
                v[2],
            )
        };
        let axes = [0, 1, 2].map(|i| math::normalize(math::axis(world, i)));
        for i in 0..3 {
            let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
            let ring: Vec<(Vec2, f32)> = (0..=48)
                .map(|n| {
                    let (s, c) = (f64::from(n) / 48.0 * std::f64::consts::TAU).sin_cos();
                    seen(math::add(math::scaled(u, c), math::scaled(v, s)))
                })
                .collect();
            for front in [false, true] {
                let mut run: Vec<Vec2> = Vec::new();
                for (at, depth) in &ring {
                    if (*depth >= 0.0) == front {
                        run.push(*at);
                    } else if !run.is_empty() {
                        self.arc_run(&std::mem::take(&mut run), front, LANES[i]);
                    }
                }
                self.arc_run(&run, front, LANES[i]);
            }
        }
        let tip = |ink: &mut Ink<'_>, d: Vec3, colour: Rgba, size: f32| {
            let (at, depth) = seen(d);
            let light = if depth >= 0.0 { 1.0 } else { 0.35 };
            ink.line(&[centre, at], 2.5, faded(colour, light));
            ink.over(u32::from(depth >= 0.0), 1.0).disc(
                at,
                size * (1.0 + 0.25 * depth),
                faded(colour, light),
            );
        };
        match arrow {
            Some(d) => tip(self, math::normalize(d), ACTIVE, 7.0),
            None => {
                for i in 0..3 {
                    tip(self, axes[i], LANES[i], 5.0);
                }
            }
        }
    }

    fn arc_run(&mut self, points: &[Vec2], front: bool, colour: Rgba) {
        let light = if front { 0.7 } else { 0.18 };
        self.line(points, 1.4, faded(colour, light));
    }

    /// The hues round a disc and paler toward its middle, all at one
    /// brightness, as a display shows them.
    pub fn wheel(&mut self, centre: Vec2, radius: f32, value: f32) {
        const HUES: usize = 48;
        const RINGS: usize = 7;
        // From the rim in, each ring a whole disc over the last, and each
        // wedge a hair wider than its share: no seams.
        for ring in 0..RINGS {
            let part = 1.0 - ring as f32 / RINGS as f32;
            let r = radius * part;
            for h in 0..HUES {
                let hue = h as f32 / HUES as f32;
                let from = (hue - 0.002) * TAU;
                let to = (hue + 1.0 / HUES as f32 + 0.012) * TAU;
                let sat = (part - 0.5 / RINGS as f32).clamp(0.0, 1.0);
                let [red, green, blue] = hsv(hue + 0.5 / HUES as f32, sat, value.clamp(0.0, 1.0));
                let at = |a: f32| Vec2::new(centre.x + a.cos() * r, centre.y - a.sin() * r);
                self.shape(
                    &[centre, at(from), at((from + to) * 0.5), at(to)],
                    Rgba::new(red, green, blue, 1.0),
                );
            }
        }
        self.circle(centre, radius, 1.5, Rgba::new(0.0, 0.0, 0.0, 0.35));
    }
}

/// Hue, saturation and brightness, each 0 to 1, as red, green and blue.
pub fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|k| k + v - c)
}

/// Red, green and blue as hue, saturation and brightness. Grey has the hue
/// it is given.
pub fn to_hsv([r, g, b]: [f32; 3], grey: f32) -> [f32; 3] {
    let high = r.max(g).max(b);
    let c = high - r.min(g).min(b);
    if high <= 1e-6 || c <= 1e-6 {
        return [grey, 0.0, high.max(0.0)];
    }
    let h = if high == r {
        ((g - b) / c).rem_euclid(6.0)
    } else if high == g {
        (b - r) / c + 2.0
    } else {
        (r - g) / c + 4.0
    };
    [h / 6.0, c / high, high]
}

/// A linear channel as a display shows it. Past 1 it keeps growing, so a
/// colour brighter than white is still one.
pub fn display(linear: f32) -> f32 {
    if linear <= 0.003_130_8 {
        linear.max(0.0) * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// [`display`] the other way.
pub fn linear(display: f32) -> f32 {
    if display <= 0.040_45 {
        display.max(0.0) / 12.92
    } else {
        ((display + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_go_round_and_come_back() {
        for rgb in [[0.8, 0.2, 0.1], [0.1, 0.9, 0.4], [0.3, 0.2, 1.7], [0.5; 3]] {
            let [h, s, v] = to_hsv(rgb, 0.25);
            let back = hsv(h, s, v);
            assert!((0..3).all(|k| (back[k] - rgb[k]).abs() < 1e-5), "{rgb:?}");
        }
        assert_eq!(
            to_hsv([0.0; 3], 0.4),
            [0.4, 0.0, 0.0],
            "black keeps its hue"
        );
        for v in [0.0, 0.002, 0.18, 1.0, 4.0] {
            assert!((linear(display(v)) - v).abs() < 1e-4 * v.max(1.0));
        }
    }

    #[test]
    fn a_swept_ring_has_its_ends_past_its_part_and_a_faded_pen_draws_nothing() {
        let mut list = DrawList::default();
        let mut pen = Ink {
            list: &mut list,
            alpha: 1.0,
            layer: 4,
        };
        let c = Vec2::new(50.0, 50.0);
        pen.sweep(c, 20.0, 4.0, 0.25, TEXT);
        pen.sweep(c, 20.0, 4.0, 0.0, TEXT);
        pen.sweep(c, 20.0, 4.0, 1.0, TEXT);
        pen.over(0, 0.0).plate(c, 13.0, TEXT, "nothing");
        assert_eq!(list.prims.len(), 3 + 1);
        // From the top to the right, an end on each.
        let ends: Vec<[f32; 2]> = list.prims[1..3]
            .iter()
            .map(|p| [p.bounds[0].round(), p.bounds[1].round()])
            .collect();
        assert_eq!(ends, [[50.0, 30.0], [70.0, 50.0]]);
    }

    #[test]
    fn a_ribbon_is_one_shape_as_wide_as_asked_and_a_loop_has_no_ends() {
        let mut list = DrawList::default();
        let mut pen = Ink {
            list: &mut list,
            alpha: 1.0,
            layer: 0,
        };
        pen.path([Vec2::new(0.0, 0.0), Vec2::new(9.0, 9.0)], 1.0, TEXT);
        let flat = [0.0, 10.0, 20.0].map(|x| Vec2::new(x, 5.0));
        pen.ribbon(flat, 4.0, TEXT);
        let square = [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0), (0.0, 0.0)];
        pen.ribbon(square.map(|(x, y)| Vec2::new(x, y)), 2.0, TEXT);
        pen.ribbon([Vec2::new(1.0, 1.0)], 2.0, TEXT);
        let line = list.prims[1];
        assert_eq!(
            (line.kind, line.first, line.count),
            (PrimKind::Polygon, 2, 6)
        );
        assert_eq!(line.bounds, [0.0, 3.0, 20.0, 4.0]);
        let ring = list.prims[2];
        assert_eq!((ring.first, ring.count), (8, 10));
        let end = |n: usize| &list.points[2 * (8 + n)..2 * (8 + n) + 2];
        assert_eq!((end(0), end(5)), (end(4), end(9)), "its ends meet");
    }

    #[test]
    fn a_ruler_draws_a_few_dozen_ticks_at_any_scale() {
        for pixels in [1e-6, 0.02, 1.0, 37.0, 900.0, 1e7] {
            let mut list = DrawList::default();
            Ink {
                list: &mut list,
                alpha: 1.0,
                layer: 0,
            }
            .ruler(
                Rect::from_xywh(0.0, 0.0, 340.0, 56.0),
                12.5,
                pixels,
                (Some(0.0), None),
                TEXT,
            );
            let n = list.prims.len();
            assert!((8..120).contains(&n), "{pixels}: {n}");
        }
    }
}
