//! The app's own UI, changed while it runs.
//!
//! Every panel is drawn into a [`DrawList`] by its tool, and laid out by it.
//! A [`Remodel`] is what is to be different: it is applied to what a tool
//! drew, so a tool knows nothing of it, and gives back a [`Fit`], which maps
//! the pointer the other way. Panels are hidden, moved and sized; a control
//! on one, found by its label, is hidden, moved, renamed and coloured; the
//! marking menu's items and the hotkeys are changed, added and taken away;
//! and the theme's colours are replaced.
//!
//! The assistant's console is left as it is ([`CONSOLE_LAYER`]), so there is
//! always a way back.

use crate::{layers, theme, DrawList, MenuItem, MenuRow};
use ovrig_input::{Action, Gesture, InputMap, KeyChord};
use ovrig_types::draw::PrimKind;
use ovrig_types::{Rect, Rgba, Vec2};
use std::collections::{BTreeMap, BTreeSet};

/// The layer of the assistant's console, which nothing here changes.
pub const CONSOLE_LAYER: u32 = layers::MENU - 1;
/// What the viewport itself shows that can be hidden and moved.
pub const VIEW: [&str; 6] = ["undo", "redo", "orbit", "pan", "dolly", "cube"];
/// The theme's colours by name.
pub const THEME: [&str; 3] = ["accent", "panel", "text"];
/// How small and how large a panel is made.
pub const SCALES: (f32, f32) = (0.5, 3.0);

/// A side of the viewport, or of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Down the left.
    Left,
    /// Down the right.
    Right,
    /// Across the top.
    Top,
    /// Across the bottom.
    Bottom,
}

impl Side {
    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }

    /// The side a word names.
    pub fn named(word: &str) -> Result<Side, String> {
        let word = word.trim().to_lowercase();
        let all = [Side::Left, Side::Right, Side::Top, Side::Bottom];
        let found = all.into_iter().find(|s| s.name() == word);
        found.ok_or_else(|| format!("side is left, right, top or bottom, not {word:?}."))
    }
}

/// What is different about a panel, or about a control on one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    /// It is not there.
    pub hide: bool,
    /// What it says instead.
    pub label: Option<String>,
    /// Its colour.
    pub color: Option<Rgba>,
    /// A panel's top-left in the viewport, 0 to 1; a control's, in pixels
    /// from its panel's.
    pub at: Option<Vec2>,
    /// How many times its own size.
    pub scale: Option<f32>,
    /// The timeline: the side of the window it runs along.
    pub side: Option<Side>,
}

/// What is different about an item of the marking menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuChange {
    /// It is not there.
    pub hide: bool,
    /// What it says instead.
    pub label: Option<String>,
    /// The id of the item whose ring it is on; empty for the wheel.
    pub under: Option<String>,
    /// Its place on the ring, from 0 at the top.
    pub place: Option<usize>,
    /// What it runs: an item that is not the app's own.
    pub command: Option<String>,
}

/// Everything that is different.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remodel {
    /// Panels by their tool's id, and controls as `tool/label`, the label in
    /// lower case.
    pub pieces: BTreeMap<String, Change>,
    /// Menu items by id.
    pub menu: BTreeMap<String, MenuChange>,
    /// Hotkeys, and what they do instead; `None` for nothing.
    pub keys: BTreeMap<KeyChord, Option<Action>>,
    /// The theme's colours, by [`THEME`]'s names.
    pub theme: BTreeMap<&'static str, Rgba>,
}

/// A map of points: `p * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    scale: f32,
    offset: Vec2,
}

impl Shift {
    /// Moves nothing.
    pub const NONE: Shift = Shift {
        scale: 1.0,
        offset: Vec2::new(0.0, 0.0),
    };

    fn sized(from: Vec2, to: Vec2, scale: f32) -> Shift {
        let offset = Vec2::new(to.x - from.x * scale, to.y - from.y * scale);
        Shift { scale, offset }
    }

    /// Where `p` goes.
    pub fn apply(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            p.x * self.scale + self.offset.x,
            p.y * self.scale + self.offset.y,
        )
    }

    fn rect(&self, r: Rect) -> Rect {
        let min = self.apply(r.min);
        Rect::from_xywh(
            min.x,
            min.y,
            r.width() * self.scale,
            r.height() * self.scale,
        )
    }

    fn back(&self) -> Shift {
        let scale = 1.0 / self.scale;
        let offset = Vec2::new(-self.offset.x * scale, -self.offset.y * scale);
        Shift { scale, offset }
    }

    fn then(&self, next: &Shift) -> Shift {
        Shift {
            scale: self.scale * next.scale,
            offset: next.apply(self.offset),
        }
    }

    /// A gesture as it is where the panel was laid out.
    pub fn gesture(&self, gesture: &Gesture) -> Gesture {
        let mut out = gesture.clone();
        match &mut out {
            Gesture::Hover { position, .. }
            | Gesture::Tap { position, .. }
            | Gesture::MenuOpen { position, .. }
            | Gesture::MenuTrack { position }
            | Gesture::MenuRelease { position }
            | Gesture::Scroll { position, .. } => *position = self.apply(*position),
            Gesture::DragBegin { point, .. }
            | Gesture::Drag { point, .. }
            | Gesture::DragEnd { point, .. } => point.position = self.apply(point.position),
            _ => {}
        }
        out
    }
}

/// Where a gesture is, when it is anywhere.
pub fn place_of(gesture: &Gesture) -> Option<Vec2> {
    match gesture {
        Gesture::Hover { position, .. }
        | Gesture::Tap { position, .. }
        | Gesture::MenuOpen { position, .. }
        | Gesture::Scroll { position, .. } => Some(*position),
        Gesture::DragBegin { point, .. }
        | Gesture::Drag { point, .. }
        | Gesture::DragEnd { point, .. } => Some(point.position),
        _ => None,
    }
}

/// What the pointer is on, for the tool whose panel was changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// The tool takes it, mapped so.
    At(Shift),
    /// The place of a control that is not there: nothing takes it.
    Gone,
    /// Where the panel would be had it not been moved: not the tool's.
    Elsewhere,
}

/// How what a tool drew was changed: the way from the screen back to the
/// tool's own layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    hidden: bool,
    /// The tool's own claims, and where its panel went.
    claims: Vec<Rect>,
    panel: Option<Shift>,
    /// Controls: where they are laid out, and where they went.
    controls: Vec<(Rect, Option<Rect>)>,
}

impl Fit {
    /// Whether the tool's drawing is not there at all.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// What a pointer at `at` on the screen reaches.
    pub fn reach(&self, at: Vec2) -> Reach {
        if self.hidden {
            return Reach::Elsewhere;
        }
        let mut shift = Shift::NONE;
        if let Some(panel) = &self.panel {
            let back = panel.back();
            let on = |p: Vec2| self.claims.iter().any(|c| c.contains(p));
            if on(back.apply(at)) {
                shift = back;
            } else if on(at) {
                return Reach::Elsewhere;
            }
        }
        let p = shift.apply(at);
        for (from, to) in &self.controls {
            if let Some(to) = to.filter(|to| to.contains(p)) {
                return Reach::At(shift.then(&Shift::sized(to.min, from.min, 1.0)));
            }
        }
        if self.controls.iter().any(|(from, _)| from.contains(p)) {
            return Reach::Gone;
        }
        Reach::At(shift)
    }

    /// Where on the screen the tool's `p` is; `None` when it is not there.
    pub fn shown(&self, p: Vec2) -> Option<Vec2> {
        if self.hidden {
            return None;
        }
        let mut p = p;
        if let Some((from, to)) = self.controls.iter().find(|(from, _)| from.contains(p)) {
            p = Shift::sized(from.min, (*to)?.min, 1.0).apply(p);
        }
        Some(self.panel.map_or(p, |panel| panel.apply(p)))
    }

    /// Where the tool's panel at `place` went, and its size there.
    pub fn place(&self, place: Rect) -> (Rect, f32) {
        let shift = self.panel.unwrap_or(Shift::NONE);
        (shift.rect(place), shift.scale)
    }
}

fn boxed(kind: PrimKind) -> bool {
    matches!(
        kind,
        PrimKind::Rect | PrimKind::RoundedRect | PrimKind::Disc | PrimKind::GlassRect
    )
}

fn near(a: Rgba, b: Rgba) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() < 0.035;
    close(a.r, b.r) && close(a.g, b.g) && close(a.b, b.b)
}

/// The box a prim is in; a line's and a shape's is around its points.
fn bounds(list: &DrawList, index: usize) -> Rect {
    let prim = &list.prims[index];
    let b = prim.bounds;
    match prim.kind {
        PrimKind::Arc | PrimKind::GlassArc => {
            Rect::from_xywh(b[0] - b[3], b[1] - b[3], b[3] * 2.0, b[3] * 2.0)
        }
        PrimKind::Polyline => {
            let range = prim.first as usize * 2..(prim.first + prim.count) as usize * 2;
            let points = list.points.get(range).unwrap_or_default();
            let mut lo = Vec2::new(f32::MAX, f32::MAX);
            let mut hi = Vec2::new(f32::MIN, f32::MIN);
            for (i, v) in points.iter().enumerate() {
                if i % 2 == 0 {
                    (lo.x, hi.x) = (lo.x.min(*v), hi.x.max(*v));
                } else {
                    (lo.y, hi.y) = (lo.y.min(*v), hi.y.max(*v));
                }
            }
            match points.is_empty() {
                true => Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
                false => Rect::from_xywh(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y),
            }
        }
        _ => Rect::from_xywh(b[0], b[1], b[2], b[3]),
    }
}

fn middle(r: Rect) -> Vec2 {
    Vec2::new((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0)
}

/// The words of a text prim.
pub fn words(list: &DrawList, index: usize) -> &str {
    let prim = &list.prims[index];
    if prim.kind != PrimKind::Text {
        return "";
    }
    let range = prim.first as usize..(prim.first + prim.count) as usize;
    list.text.get(range).unwrap_or_default().trim()
}

fn shift_prim(list: &mut DrawList, index: usize, shift: &Shift) {
    let scale = shift.scale;
    let prim = &mut list.prims[index];
    let at = shift.apply(Vec2::new(prim.bounds[0], prim.bounds[1]));
    if prim.kind != PrimKind::Polyline {
        prim.bounds = [at.x, at.y, prim.bounds[2] * scale, prim.bounds[3] * scale];
    }
    // A ring's start and end are angles.
    if !matches!(prim.kind, PrimKind::Arc | PrimKind::GlassArc) {
        prim.radius_or_width *= scale;
        prim.extra *= scale;
    }
    if matches!(prim.kind, PrimKind::Polyline | PrimKind::Polygon) {
        let range = prim.first as usize * 2..(prim.first + prim.count) as usize * 2;
        if let Some(points) = list.points.get_mut(range) {
            for (i, v) in points.iter_mut().enumerate() {
                let off = if i % 2 == 0 {
                    shift.offset.x
                } else {
                    shift.offset.y
                };
                *v = *v * scale + off;
            }
        }
    }
}

/// Dark on a light colour and light on a dark one.
fn ink(on: Rgba) -> Rgba {
    let light = 0.3 * on.r + 0.59 * on.g + 0.11 * on.b;
    match light > 0.55 {
        true => Rgba::new(0.08, 0.08, 0.1, 1.0),
        false => theme::TEXT,
    }
}

impl Remodel {
    /// Whether nothing is different.
    pub fn is_empty(&self) -> bool {
        *self == Remodel::default()
    }

    /// Whether `piece`, such as `view/undo` or `timeline`, is taken away.
    pub fn hides(&self, piece: &str) -> bool {
        self.pieces.get(piece).is_some_and(|c| c.hide)
    }

    /// Where `piece` goes in `pane`, when it was moved.
    pub fn at(&self, piece: &str, pane: Rect) -> Option<Vec2> {
        let at = self.pieces.get(piece)?.at?;
        Some(Vec2::new(
            pane.min.x + at.x * pane.width(),
            pane.min.y + at.y * pane.height(),
        ))
    }

    fn controls<'a>(&'a self, tool: &'a str) -> impl Iterator<Item = (&'a str, &'a Change)> {
        self.pieces.iter().filter_map(move |(name, change)| {
            let label = name.strip_prefix(tool)?.strip_prefix('/')?;
            Some((label, change))
        })
    }

    /// Changes what `tool` drew, the prims of `list` from `start` on and its
    /// `claims` on the pointer. `origin` is its panel's top-left when it has
    /// no claim to tell.
    pub fn fit(
        &self,
        tool: &str,
        list: &mut DrawList,
        start: usize,
        claims: &mut [Rect],
        pane: Rect,
        origin: Vec2,
    ) -> Fit {
        let change = self.pieces.get(tool);
        let mut fit = Fit::default();
        if change.is_none() && self.controls(tool).next().is_none() {
            return fit;
        }
        fit.claims = claims.to_vec();
        if change.is_some_and(|c| c.hide) {
            fit.hidden = true;
            list.prims.truncate(start);
            return fit;
        }
        let origin = claims.first().map_or(origin, |c| c.min);
        for (label, change) in self.controls(tool) {
            self.fit_control(label, change, list, start, origin, &mut fit);
        }
        let Some(change) = change else {
            return fit;
        };
        let Some(first) = claims.first().copied() else {
            return fit;
        };
        if change.at.is_none() && change.scale.is_none() {
            return fit;
        }
        let scale = change.scale.unwrap_or(1.0).clamp(SCALES.0, SCALES.1);
        let mut to = self.at(tool, pane).unwrap_or(first.min);
        // Never all off the screen: its top-left corner stays in reach.
        let most = |lo: f32, hi: f32, size: f32| (hi - (size * scale).min(hi - lo)).max(lo);
        to.x =
            to.x.clamp(pane.min.x, most(pane.min.x, pane.max.x, first.width()));
        to.y =
            to.y.clamp(pane.min.y, most(pane.min.y, pane.max.y, first.height()));
        let shift = Shift::sized(first.min, to, scale);
        for i in start..list.prims.len() {
            // A gizmo, or a line to what a panel is about, stays there.
            let at = middle(bounds(list, i));
            if fit.claims.iter().any(|c| c.contains(at)) {
                shift_prim(list, i, &shift);
            }
        }
        for claim in claims.iter_mut() {
            *claim = shift.rect(*claim);
        }
        fit.panel = Some(shift);
        fit
    }

    fn fit_control(
        &self,
        label: &str,
        change: &Change,
        list: &mut DrawList,
        start: usize,
        origin: Vec2,
        fit: &mut Fit,
    ) {
        let found: Vec<usize> = (start..list.prims.len())
            .filter(|i| words(list, *i).to_lowercase() == label)
            .collect();
        let mut gone: Vec<usize> = Vec::new();
        for text in found {
            if gone.contains(&text) {
                continue;
            }
            let at = middle(bounds(list, text));
            let layer = list.prims[text].layer;
            // The smallest box under the text is its button.
            let under = (start..text)
                .filter(|i| {
                    let (prim, b) = (&list.prims[*i], bounds(list, *i));
                    boxed(prim.kind)
                        && b.contains(at)
                        && b.height() <= 64.0
                        && b.width() <= 420.0
                        && prim.layer <= layer
                })
                .min_by(|a, b| {
                    let area = |i: &usize| bounds(list, *i).width() * bounds(list, *i).height();
                    area(a).total_cmp(&area(b))
                });
            let mut from = bounds(list, under.unwrap_or(text));
            if under.is_none() {
                from = Rect::from_xywh(
                    from.min.x - 4.0,
                    from.min.y - 4.0,
                    from.width() + 8.0,
                    from.height() + 8.0,
                );
            }
            let parts: Vec<usize> = (under.unwrap_or(text)..list.prims.len())
                .filter(|i| {
                    let b = bounds(list, *i);
                    from.contains(middle(b)) && b.width() <= from.width() + 1.0
                })
                .collect();
            if change.hide {
                gone.extend(&parts);
                fit.controls.push((from, None));
                continue;
            }
            if let Some(color) = change.color {
                match under {
                    Some(under) => {
                        list.prims[under].fill = color;
                        list.prims[text].fill = ink(color);
                    }
                    None => list.prims[text].fill = color,
                }
            }
            if let Some(label) = &change.label {
                rename(list, text, label, under.map(|_| from));
            }
            if let Some(at) = change.at {
                let to = Vec2::new(origin.x + at.x, origin.y + at.y);
                let shift = Shift::sized(from.min, to, 1.0);
                for i in parts {
                    shift_prim(list, i, &shift);
                }
                fit.controls.push((from, Some(shift.rect(from))));
            }
        }
        gone.sort_unstable();
        gone.dedup();
        for i in gone.into_iter().rev() {
            list.prims.remove(i);
        }
    }

    /// Puts the theme's colours in what is drawn, from prim `start` on, but
    /// for the console.
    pub fn paint(&self, list: &mut DrawList, start: usize) {
        if self.theme.is_empty() {
            return;
        }
        let swap = |color: &mut Rgba, to: Rgba| {
            *color = Rgba::new(to.r, to.g, to.b, color.a);
        };
        for prim in list.prims.iter_mut().skip(start) {
            if prim.layer == CONSOLE_LAYER {
                continue;
            }
            if let Some(accent) = self.theme.get("accent") {
                for color in [&mut prim.fill, &mut prim.stroke] {
                    if near(*color, theme::ACTIVE) || near(*color, theme::GLASS_LIT.tint) {
                        swap(color, *accent);
                    }
                }
            }
            if let Some(text) = self.theme.get("text") {
                if near(prim.fill, theme::TEXT) && prim.fill.a > 0.2 {
                    swap(&mut prim.fill, *text);
                }
            }
            if let Some(panel) = self.theme.get("panel") {
                let dark = prim.fill.r.max(prim.fill.g).max(prim.fill.b) < 0.2;
                if dark && prim.fill.a > 0.3 && boxed(prim.kind) {
                    // A strip and a row keep their difference from the panel.
                    let lift = |v: f32, was: f32| (v + was).clamp(0.0, 1.0);
                    prim.fill = Rgba::new(
                        lift(panel.r, prim.fill.r - theme::PANEL.r),
                        lift(panel.g, prim.fill.g - theme::PANEL.g),
                        lift(panel.b, prim.fill.b - theme::PANEL.b),
                        prim.fill.a,
                    );
                }
            }
        }
    }

    /// The marking menu's wheel as changed.
    pub fn menu(&self, mut items: Vec<MenuItem>) -> Vec<MenuItem> {
        fn take(items: &mut Vec<MenuItem>, id: &str) -> Option<MenuItem> {
            if let Some(i) = items.iter().position(|i| i.id == id) {
                return Some(items.remove(i));
            }
            items.iter_mut().find_map(|i| take(&mut i.children, id))
        }
        fn find<'a>(items: &'a mut [MenuItem], id: &str) -> Option<&'a mut MenuItem> {
            for item in items {
                if item.id == id {
                    return Some(item);
                }
                if let Some(found) = find(&mut item.children, id) {
                    return Some(found);
                }
            }
            None
        }
        fn ring_of<'a>(items: &'a mut Vec<MenuItem>, id: &str) -> Option<&'a mut Vec<MenuItem>> {
            if items.iter().any(|i| i.id == id) {
                return Some(items);
            }
            items.iter_mut().find_map(|i| ring_of(&mut i.children, id))
        }
        fn put(ring: &mut Vec<MenuItem>, item: MenuItem, place: Option<usize>) {
            let at = place.unwrap_or(ring.len()).min(ring.len());
            ring.insert(at, item);
        }
        if self.menu.is_empty() {
            return items;
        }
        fn rings_of(items: &[MenuItem], out: &mut BTreeSet<String>) {
            for item in items.iter().filter(|i| !i.children.is_empty()) {
                out.insert(item.id.clone());
                rings_of(&item.children, out);
            }
        }
        let mut rings = BTreeSet::new();
        rings_of(&items, &mut rings);
        // The new ones first, so that others can go under them.
        for (id, change) in &self.menu {
            if let Some(command) = change.command.as_ref().filter(|_| !change.hide) {
                let label = change.label.as_deref().unwrap_or(id);
                let mut item = MenuItem::new(command, label);
                item.id.clone_from(command);
                let under = change.under.as_deref().unwrap_or("");
                match find(&mut items, under) {
                    Some(ring) => put(&mut ring.children, item, change.place),
                    None => put(&mut items, item, change.place),
                }
            }
        }
        for (id, change) in self.menu.iter().filter(|(_, c)| c.command.is_none()) {
            if change.hide {
                take(&mut items, id);
                continue;
            }
            if let (Some(label), Some(item)) = (&change.label, find(&mut items, id)) {
                item.label.clone_from(label);
            }
            let under = change.under.as_deref();
            if under.is_none() && change.place.is_none() {
                continue;
            }
            if under.is_none() {
                if let Some(ring) = ring_of(&mut items, id) {
                    if let Some(item) = take(ring, id) {
                        put(ring, item, change.place);
                    }
                }
                continue;
            }
            let Some(item) = take(&mut items, id) else {
                continue;
            };
            match find(&mut items, under.unwrap_or("")) {
                Some(ring) => put(&mut ring.children, item, change.place),
                None => put(&mut items, item, change.place),
            }
        }
        // A ring with nothing left on it opens nothing.
        fn prune(items: &mut Vec<MenuItem>, rings: &BTreeSet<String>) {
            for item in items.iter_mut() {
                prune(&mut item.children, rings);
            }
            items.retain(|i| !i.children.is_empty() || !rings.contains(&i.id));
        }
        prune(&mut items, &rings);
        if items.is_empty() {
            items.push(MenuItem::new("assistant.toggle", "Assistant"));
        }
        items
    }

    /// The rows under the wheel as changed.
    pub fn rows(&self, mut rows: Vec<MenuRow>) -> Vec<MenuRow> {
        for (id, change) in &self.menu {
            if change.hide {
                rows.retain(|r| r.id != *id);
            }
            for row in rows.iter_mut().filter(|r| r.id == *id) {
                if let Some(label) = &change.label {
                    row.label.clone_from(label);
                }
            }
        }
        rows
    }

    /// The hotkeys as changed.
    pub fn input_map(&self) -> InputMap {
        let mut map = InputMap::default();
        for (chord, action) in &self.keys {
            match action {
                Some(action) => map.bind(chord.clone(), action.clone()),
                None => map.unbind(chord),
            }
        }
        map
    }
}

/// Puts other words in a text prim, in the middle of its button when it has
/// one.
fn rename(list: &mut DrawList, index: usize, label: &str, button: Option<Rect>) {
    let size = list.prims[index].extra;
    let room = button.map_or(f32::MAX, |b| b.width() - 8.0);
    let label = ovrig_types::font::fit(label, room, size);
    let wide = ovrig_types::font::width(&label, size);
    let first = list.text.len() as u32;
    list.text.push_str(&label);
    let prim = &mut list.prims[index];
    (prim.first, prim.count) = (first, label.len() as u32);
    if let Some(button) = button {
        prim.bounds[0] = button.min.x + (button.width() - wide) / 2.0;
    }
    prim.bounds[2] = wide;
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANE: Rect = Rect {
        min: Vec2::new(0.0, 0.0),
        max: Vec2::new(1000.0, 500.0),
    };
    const PANEL: Rect = Rect {
        min: Vec2::new(100.0, 100.0),
        max: Vec2::new(400.0, 300.0),
    };

    /// A gizmo's line, then a panel with two buttons.
    fn drawn() -> DrawList {
        let mut list = DrawList::default();
        let line = [Vec2::new(700.0, 400.0), Vec2::new(720.0, 420.0)];
        list.polyline(&line, 1.0, theme::TEXT, 10);
        list.rect(PANEL, 4.0, theme::PANEL, theme::NONE, 20);
        for (x, label) in [(110.0, "Apply"), (210.0, "Live: off")] {
            let button = Rect::from_xywh(x, 120.0, 80.0, 30.0);
            list.rect(button, 4.0, theme::ACTIVE, theme::NONE, 21);
            let at = Vec2::new(x + 10.0, 128.0);
            list.text(at, 13.0, theme::TEXT, label, 22);
        }
        list
    }

    fn fitted(changes: &[(&str, Change)]) -> (DrawList, Vec<Rect>, Fit) {
        let pieces = changes.iter().map(|(n, c)| (n.to_string(), c.clone()));
        let remodel = Remodel {
            pieces: pieces.collect(),
            ..Remodel::default()
        };
        let (mut list, mut claims) = (drawn(), vec![PANEL]);
        let fit = remodel.fit("file", &mut list, 0, &mut claims, PANE, PANEL.min);
        (list, claims, fit)
    }

    fn says(list: &DrawList) -> Vec<String> {
        let texts = (0..list.prims.len()).map(|i| words(list, i).to_string());
        texts.filter(|t| !t.is_empty()).collect()
    }

    #[test]
    fn nothing_changed_changes_nothing() {
        let (list, claims, fit) = fitted(&[("outliner", Change::default())]);
        assert_eq!((list, claims), (drawn(), vec![PANEL]));
        let at = Vec2::new(120.0, 130.0);
        assert_eq!(fit.reach(at), Reach::At(Shift::NONE));
    }

    #[test]
    fn a_moved_and_sized_panel_is_pressed_where_it_is() {
        let change = Change {
            at: Some(Vec2::new(0.4, 0.2)),
            scale: Some(1.5),
            ..Change::default()
        };
        let (list, claims, fit) = fitted(&[("file", change)]);
        assert_eq!(claims[0], Rect::from_xywh(400.0, 100.0, 450.0, 300.0));
        assert_eq!(list.points, drawn().points, "the gizmo stays");
        // The middle of Apply, as laid out, and where it is now.
        let laid = Vec2::new(150.0, 135.0);
        let at = fit.shown(laid).unwrap();
        assert_eq!(at, Vec2::new(475.0, 152.5));
        let Reach::At(shift) = fit.reach(at) else {
            panic!("the panel takes it");
        };
        assert!(shift.apply(at).distance(laid) < 0.01);
        assert_eq!(fit.reach(laid), Reach::Elsewhere, "where it was is free");
        // Off every panel the tool's gizmo is still reached.
        let off = Vec2::new(950.0, 450.0);
        assert_eq!(fit.reach(off), Reach::At(Shift::NONE));
    }

    #[test]
    fn a_panel_stays_on_the_screen() {
        let change = Change {
            at: Some(Vec2::new(9.0, -3.0)),
            ..Change::default()
        };
        let (_, claims, _) = fitted(&[("file", change)]);
        assert_eq!(claims[0], Rect::from_xywh(700.0, 0.0, 300.0, 200.0));
    }

    #[test]
    fn controls_are_hidden_renamed_coloured_and_moved() {
        let hide = Change {
            hide: true,
            ..Change::default()
        };
        let (list, _, fit) = fitted(&[("file/apply", hide)]);
        assert_eq!(says(&list), ["Live: off"]);
        assert_eq!(list.prims.len(), drawn().prims.len() - 2, "and its box");
        assert_eq!(fit.reach(Vec2::new(120.0, 130.0)), Reach::Gone);

        let blue = Rgba::new(0.1, 0.2, 0.9, 1.0);
        let other = Change {
            label: Some("Go".into()),
            color: Some(blue),
            at: Some(Vec2::new(10.0, 150.0)),
            ..Change::default()
        };
        let (list, _, fit) = fitted(&[("file/apply", other)]);
        assert_eq!(says(&list), ["Go", "Live: off"]);
        assert_eq!(list.prims[2].fill, blue);
        assert_eq!(list.prims[2].bounds[1], 250.0);
        let Reach::At(shift) = fit.reach(Vec2::new(115.0, 260.0)) else {
            panic!("it is pressed where it went");
        };
        assert_eq!(
            shift.apply(Vec2::new(115.0, 260.0)),
            Vec2::new(115.0, 130.0)
        );
        assert_eq!(fit.reach(Vec2::new(115.0, 130.0)), Reach::Gone);
    }

    #[test]
    fn a_hidden_panel_takes_and_shows_nothing() {
        let hide = Change {
            hide: true,
            ..Change::default()
        };
        let (list, _, fit) = fitted(&[("file", hide)]);
        assert!(list.prims.is_empty() && fit.hidden());
        assert_eq!(fit.reach(PANEL.min), Reach::Elsewhere);
        assert_eq!(fit.shown(PANEL.min), None);
    }

    #[test]
    fn the_theme_is_repainted_but_for_the_console() {
        let green = Rgba::new(0.1, 0.8, 0.3, 1.0);
        let mut remodel = Remodel::default();
        remodel.theme.insert("accent", green);
        let mut list = drawn();
        list.rect(PANEL, 0.0, theme::ACTIVE, theme::NONE, CONSOLE_LAYER);
        remodel.paint(&mut list, 0);
        assert_eq!(list.prims[2].fill.g, green.g);
        assert_eq!(list.prims[2].fill.a, theme::ACTIVE.a);
        assert_eq!(list.prims.last().unwrap().fill, theme::ACTIVE);
    }

    #[test]
    fn the_menu_is_changed_and_never_empty() {
        let items = || {
            vec![
                MenuItem::submenu("file", "File", vec![MenuItem::new("file.open", "Open")]),
                MenuItem::new("graph_editor.toggle", "Graph editor"),
            ]
        };
        let mut remodel = Remodel::default();
        let change =
            |label: Option<&str>, under: Option<&str>, place, command: Option<&str>| MenuChange {
                label: label.map(str::to_string),
                under: under.map(str::to_string),
                place,
                command: command.map(str::to_string),
                ..MenuChange::default()
            };
        remodel.menu.insert(
            "graph_editor.toggle".into(),
            change(Some("Curves"), None, Some(0), None),
        );
        remodel.menu.insert(
            "mine".into(),
            change(Some("Key it"), Some("file"), Some(0), Some("playback.key")),
        );
        remodel
            .menu
            .insert("file.open".into(), change(None, Some(""), None, None));
        let menu = remodel.menu(items());
        let top: Vec<&str> = menu.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(top, ["Curves", "File", "Open"]);
        assert_eq!(menu[1].children[0].id, "playback.key");
        for id in ["file", "graph_editor.toggle", "file.open", "mine"] {
            let hide = MenuChange {
                hide: true,
                ..MenuChange::default()
            };
            remodel.menu.insert(id.into(), hide);
        }
        let menu = remodel.menu(items());
        assert_eq!(menu.len(), 1);
        assert_eq!(menu[0].id, "assistant.toggle", "a way back");
    }

    #[test]
    fn hotkeys_are_bound_and_taken_away() {
        let mut remodel = Remodel::default();
        let (k, g) = (KeyChord::plain("k"), KeyChord::plain("g"));
        remodel.keys.insert(k.clone(), Some(Action::SetKey));
        remodel.keys.insert(g.clone(), None);
        let map = remodel.input_map();
        assert_eq!(map.action_for_key(&k), Some(&Action::SetKey));
        assert_eq!(map.action_for_key(&g), None);
    }
}
