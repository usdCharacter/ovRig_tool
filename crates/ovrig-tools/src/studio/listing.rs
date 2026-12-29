//! What the list says: the joints of the skin in hand or the shapes of its
//! mesh, those that act where the hand last was, all of them, those in hand
//! or those that are locked or hidden.
//!
//! The rows are made again only when what they go by has changed. While a
//! slide goes down them they stay where they are and only their marks
//! change, which asks nothing of the scene.

use super::many::Take;
use super::*;
use crate::control_wires::pose_stamp;
use ovrig_overlay::studio::{Held, ListEvent, ListRow, ListState, Switch};
use ovrig_overlay::{theme, Filter};
use ovrig_types::FiringShape;
use ovrig_viewport::ViewState;

/// The filters, in the order they are shown.
const JOINTS: [&str; 4] = ["Here", "All", "In hand", "Locked"];
const SHAPES: [&str; 4] = ["Here", "All", "In hand", "Hidden"];
/// And as a command has them.
const WORDS: [&str; 4] = ["here", "all", "chosen", "locked"];
const HERE: usize = 0;
const ALL: usize = 1;
const CHOSEN: usize = 2;

/// The key of a group's row: over any a prim has.
const GROUP: u64 = 1 << 40;
/// The groups of shapes that no interpolator drives.
const COMBOS: u64 = GROUP - 1;
const LOOSE: u64 = GROUP - 2;
/// So many shapes are shown with no group folded.
const FEW: usize = 12;

/// What the rows were made for.
#[derive(Clone, Debug, PartialEq)]
struct For {
    joints: bool,
    of: PathId,
    filter: usize,
    find: Filter,
    /// The structure, the place the hand last was, the weights there and
    /// what is folded or hidden.
    stamps: [u64; 4],
    /// What is in hand or locked.
    marks: u64,
}

/// The rows of the list, and what they are made from.
#[derive(Debug, Default)]
pub(super) struct Listing {
    pub(super) filter: usize,
    pub(super) find: Option<TextField>,
    /// The keyboard is that field's.
    pub(super) typing: bool,
    pub(super) rows: Vec<ListRow>,
    count: (usize, usize),
    made: Option<For>,
    /// The rows are where they would be if made afresh.
    settled: bool,
    /// The shapes there are, and the group each is in.
    shapes: Vec<(PathId, u64)>,
    /// The shapes as the scene last gave them.
    kept: Option<Vec<Shape>>,
    /// Which shapes are on where the hand last was, and what that was read
    /// at.
    fired: Option<([u64; 5], Vec<FiringShape>)>,
    /// What the bars were last read at.
    weighed: Option<(u64, u64)>,
    /// The points under the brush where the hand last was.
    near: Vec<u32>,
    near_stamp: u64,
    pub(super) marks: u64,
    /// The groups, folded or not.
    folds: Vec<(u64, bool)>,
    /// Shapes that are held off only to look, and what holds their weight.
    pub(super) hidden: Vec<(PathId, PathId)>,
    /// The scene does not hold those yet: the rows stay for that long.
    pub(super) unpinned: bool,
    /// The row last taken, that a range goes from.
    anchor: Option<u64>,
    /// How long making the rows last took, in milliseconds.
    took: f32,
}

impl Listing {
    /// What the card is told.
    pub(super) fn state(&self, joints: bool) -> ListState<'_> {
        ListState {
            title: if joints { "Joints" } else { "Shapes" },
            count: self.count,
            filters: if joints { &JOINTS } else { &SHAPES },
            filter: self.filter,
            find: self.find.as_ref().map(|find| (find, self.typing)),
            rows: &self.rows,
            empty: match (self.filter, joints) {
                _ if self.made.is_none() => "A moment",
                _ if self.find.is_some() => "Nothing has that in its name",
                (HERE, true) => "No joint moves the skin here",
                (HERE, false) => "No shape is on here",
                (ALL, _) => "The mesh has none",
                (CHOSEN, _) => "Nothing is in hand",
                (_, true) => "None is locked",
                _ => "None is hidden",
            },
        }
    }

    /// The points where the hand last was.
    pub(super) fn here(&self) -> &[u32] {
        &self.near
    }

    /// The points a hand was on: that is here now.
    pub(super) fn touched(&mut self, points: Vec<u32>) {
        if !points.is_empty() {
            self.near = points;
            self.near_stamp += 1;
        }
    }

    /// Weights are held at others than before: which are on is read again.
    pub(super) fn repinned(&mut self) {
        (self.fired, self.weighed) = (None, None);
    }

    /// Whether a shape is held off.
    pub(super) fn hides(&self, shape: PathId) -> bool {
        self.hidden.iter().any(|(prim, _)| *prim == shape)
    }

    /// Takes the rows of what is in hand away, ahead of the stage.
    pub(super) fn drop_held(&mut self) {
        self.rows.retain(|row| row.held != Held::Yes);
        self.count = (0, self.count.1.saturating_sub(self.count.0));
        self.made = None;
    }

    /// Another mesh, or none: nothing of the one before is here or hidden.
    pub(super) fn elsewhere(&mut self) {
        *self = Listing {
            filter: self.filter,
            near_stamp: self.near_stamp + 1,
            ..Listing::default()
        };
    }

    /// Whether a name is one that is looked for, or its path is.
    fn finds(&self, name: &str, path: &str) -> bool {
        let find = self.find.as_ref().map(TextField::filter);
        find.is_none_or(|find| find.keeps(name, path))
    }

    /// Whether something is looked for.
    fn seeks(&self) -> bool {
        let find = self.find.as_ref().map(TextField::filter);
        find.is_some_and(|find| !find.is_empty())
    }

    /// What is looked for is looked for in all there are.
    fn shown(&self) -> usize {
        if self.seeks() {
            ALL
        } else {
            self.filter
        }
    }

    fn joint_rows(&mut self, paint: &Paint, still: bool) {
        self.count = (paint.names.len(), paint.joints.len());
        let mark = |row: &mut ListRow| {
            let joint = row.key as usize;
            row.held = held(usize::from(paint.holds(joint)), 1);
            row.leads = paint.joint == joint;
            row.switch = paint.joints.get(joint).map(|j| Switch::Lock(j.locked));
        };
        if still {
            return self.rows.iter_mut().for_each(mark);
        }
        let mut shares = vec![(0.0f32, false); paint.joints.len()];
        for share in paint.shares(&self.near) {
            if let Some(to) = shares.get_mut(share.influence as usize) {
                *to = (share.mean, share.points > 0);
            }
        }
        let filter = self.shown();
        let mut order: Vec<usize> = match filter {
            CHOSEN => paint.hand().collect(),
            _ => (0..paint.joints.len()).collect(),
        };
        order.retain(|j| match filter {
            HERE => shares[*j].1,
            ALL | CHOSEN => self.finds(paint.joints[*j].name(), &paint.joints[*j].path),
            _ => paint.joints[*j].locked,
        });
        if filter == HERE {
            order.sort_by(|a, b| shares[*b].0.total_cmp(&shares[*a].0));
        }
        self.rows.clear();
        self.rows.extend(order.into_iter().map(|joint| {
            let it = &paint.joints[joint];
            let mut row = plain(joint as u64, it.name(), it.hue, shares[joint].0);
            mark(&mut row);
            row
        }));
    }

    /// The shapes that are on where the hand last was, read once for each
    /// place and pose: it takes the offsets of all of them.
    fn firing(&mut self, ctx: &mut ToolContext<'_>, mesh: PathId) -> Vec<FiringShape> {
        let now = [
            mesh.0,
            self.near_stamp,
            ctx.session.structure_epoch,
            ctx.scene.authored(),
            pose_stamp(ctx.view),
        ];
        match &self.fired {
            Some((at, on)) if *at == now => on.clone(),
            _ => {
                let on = ctx.scene.firing(mesh, &self.near);
                self.fired = Some((now, on.clone()));
                on
            }
        }
    }

    fn shape_rows(
        &mut self,
        ctx: &mut ToolContext<'_>,
        sculpt: &Sculpt,
        (still, again): (bool, bool),
    ) {
        self.count.0 = sculpt.names.len();
        let lead = sculpt.of.as_ref().map(|of| of.shape.prim);
        if still {
            for row in &mut self.rows {
                let prim = PathId(row.key);
                if row.group.is_some() {
                    let mine = self.shapes.iter().filter(|(_, key)| *key == row.key);
                    let on = mine.clone().filter(|(prim, _)| sculpt.holds(*prim));
                    row.held = held(on.count(), mine.count());
                    continue;
                }
                row.held = held(usize::from(sculpt.holds(prim)), 1);
                row.leads = Some(prim) == lead;
                row.switch = Some(Switch::Eye(!self.hidden.iter().any(|(p, _)| *p == prim)));
            }
            return;
        }
        // Typing what to find reads nothing: the shapes are as they were.
        let shapes = match self.kept.take_if(|_| again) {
            Some(shapes) => shapes,
            None => shapes_of(ctx, sculpt.mesh),
        };
        self.count.1 = shapes.len();
        self.shapes = shapes.iter().map(|s| (s.prim, group_of(s))).collect();
        let filter = self.shown();
        let fired = match filter {
            HERE => self.firing(ctx, sculpt.mesh),
            _ => Vec::new(),
        };
        let row = |shape: &Shape, inside: bool| {
            let mut row = plain(shape.prim.0, &shape.name, theme::ACTIVE, shape.weight);
            row.held = held(usize::from(sculpt.holds(shape.prim)), 1);
            row.leads = Some(shape.prim) == lead;
            row.switch = Some(Switch::Eye(!self.hides(shape.prim)));
            row.inside = inside;
            row
        };
        let named = |prim: PathId| shapes.iter().find(|s| s.prim == prim);
        let flat: Option<Vec<&Shape>> = match filter {
            // Those that move the skin here, the one that does most first.
            HERE => {
                let mut on = fired;
                on.retain(|on| on.weight > 0.004 || self.hides(on.shape));
                on.sort_by(|a, b| b.offset.total_cmp(&a.offset));
                // One held off moves nothing, and is here to be shown again.
                let off = self.hidden.iter().map(|(prim, _)| *prim);
                let off = off.filter(|prim| on.iter().all(|on| on.shape != *prim));
                let all = on.iter().map(|on| on.shape).chain(off);
                Some(all.filter_map(named).collect())
            }
            CHOSEN => Some(sculpt.prims().into_iter().filter_map(named).collect()),
            ALL => None,
            _ => Some(shapes.iter().filter(|s| self.hides(s.prim)).collect()),
        };
        if let Some(flat) = flat {
            self.rows = flat.into_iter().map(|shape| row(shape, false)).collect();
            self.kept = Some(shapes);
            return;
        }
        let mut groups: Vec<(u64, Vec<&Shape>)> = Vec::new();
        for (shape, (_, key)) in shapes.iter().zip(&self.shapes) {
            match groups.iter_mut().find(|(k, _)| k == key) {
                Some((_, all)) => all.push(shape),
                None => groups.push((*key, vec![shape])),
            }
        }
        // Those that go by a pose, then the combos, and the rest last.
        groups.sort_by_key(|(key, _)| match *key {
            COMBOS => 1,
            LOOSE => 2,
            _ => 0,
        });
        let seeks = self.seeks();
        let mut rows = Vec::with_capacity(self.rows.len());
        let mut folds = Vec::new();
        for (key, mut all) in groups {
            let (name, path) = match key {
                COMBOS => ("Combos".to_string(), String::new()),
                LOOSE => ("No pose".to_string(), String::new()),
                _ => {
                    let path = ctx.scene.path_text(PathId(key - GROUP)).unwrap_or_default();
                    (leaf(&path).to_string(), path)
                }
            };
            if seeks {
                // A group stays for what is found in it, all of it when it
                // is the group that is found.
                if !self.finds(&name, &path) {
                    all.retain(|s| self.finds(&s.name, &format!("{path}/{}", s.name)));
                }
                if all.is_empty() {
                    continue;
                }
            }
            let on = all.iter().filter(|s| sculpt.holds(s.prim)).count();
            // As a group first is it stays, until a hand folds it.
            let known = self.folds.iter().find(|(k, _)| *k == key);
            let folded = known.map_or(on == 0 && shapes.len() > FEW, |(_, folded)| *folded);
            let folded = folded && !seeks;
            folds.push((key, folded));
            let mut head = plain(key, &name, theme::ACTIVE, 0.0);
            head.held = held(on, all.len());
            head.group = Some((folded, all.len()));
            rows.push(head);
            if !folded {
                rows.extend(all.iter().map(|shape| row(shape, true)));
            }
        }
        self.rows = rows;
        if !seeks {
            self.folds = folds;
        }
        self.kept = Some(shapes);
    }
}

/// A row with nothing said of it yet.
fn plain(key: u64, name: &str, hue: Rgba, share: f32) -> ListRow {
    ListRow {
        key,
        name: name.to_string(),
        hue,
        held: Held::No,
        leads: false,
        share,
        kind: String::new(),
        marked: false,
        switch: None,
        group: None,
        inside: false,
    }
}

fn held(on: usize, of: usize) -> Held {
    match on {
        0 => Held::No,
        n if n == of => Held::Yes,
        _ => Held::Some,
    }
}

/// The group a shape is shown in: what its pose is one of.
fn group_of(shape: &Shape) -> u64 {
    match shape.interpolator {
        Some(interpolator) => GROUP + interpolator.0,
        None if shape.combined.is_empty() => LOOSE,
        None => COMBOS,
    }
}

/// A number that is another when any of these is.
fn mixed(all: impl Iterator<Item = u64>) -> u64 {
    all.fold(0xcbf2_9ce4_8422_2325, |hash, n| {
        (hash ^ n).wrapping_mul(0x0100_0000_01b3)
    })
}

impl Studio {
    /// Opens the list, or closes it.
    pub(super) fn show_list(&mut self, ctx: &mut ToolContext<'_>, on: bool) {
        (self.listing.find, self.listing.typing) = (None, false);
        if !on {
            return self.card.close();
        }
        self.card.open(self.by.unwrap_or(PointerDevice::Touch));
        self.bead.hush();
        self.refresh_list(ctx);
        self.reveal_lead();
        // Where nothing is here, all of them are what there is to see.
        if self.listing.rows.is_empty() && self.listing.made.is_some() {
            self.listing.filter = ALL;
            self.refresh_list(ctx);
            self.reveal_lead();
        }
    }

    /// Scrolls the list to what leads.
    fn reveal_lead(&mut self) {
        match &self.work {
            Some(Work::Weights(paint)) => self.card.reveal(paint.joint as u64),
            Some(Work::Sculpt(sculpt)) => {
                if let Some(of) = &sculpt.of {
                    self.card.reveal(of.shape.prim.0);
                }
            }
            None => {}
        }
    }

    /// Where the strip is, which the list stands over.
    pub(super) fn strip_place(&self, stage: &Stage) -> Option<Rect> {
        let work = self.work.as_ref()?;
        let state = work.strip((false, false), false, View::One, &self.road);
        Some(strip::places(stage, &state.subject).strip)
    }

    /// Marks where the brush is as where the hand last was.
    pub(super) fn been(&mut self, view: &ViewState) {
        let size = self.hold.size;
        if let Some(work) = &mut self.work {
            self.listing.touched(work.pen_mut().reaches(view, size));
        }
    }

    /// Makes the rows again if anything they go by has changed.
    pub(super) fn refresh_list(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(work) = self.work.as_ref().filter(|_| self.card.is_open()) else {
            return;
        };
        let (joints, of, marks, turns) = match work {
            Work::Weights(paint) => {
                let locked = |(n, j): (usize, &paint::Joint)| j.locked.then_some(!(n as u64));
                let locks = paint.joints.iter().enumerate().filter_map(locked);
                let marks = mixed(paint.hand().map(|j| j as u64).chain(locks));
                (
                    true,
                    paint.mover,
                    marks,
                    paint.turns * 2 + u64::from(paint.ready()),
                )
            }
            Work::Sculpt(sculpt) => {
                let marks = mixed(sculpt.shapes().map(|of| of.shape.prim.0));
                (false, sculpt.mesh, marks, 0)
            }
        };
        let listing = &mut self.listing;
        let now = For {
            joints,
            of,
            filter: listing.filter,
            find: (listing.find.as_ref()).map_or(Filter::default(), |f| f.filter().clone()),
            stamps: [
                ctx.session.structure_epoch,
                listing.near_stamp,
                turns,
                listing.marks,
            ],
            marks,
        };
        let sweeps = self.card.sweeps();
        // An edit has the scene: what shapes there are is read after it.
        let away = !joints && (ctx.session.landing || listing.unpinned);
        if listing.made.as_ref() == Some(&now) && (listing.settled || sweeps || away) {
            if !joints && !away {
                self.weigh_rows(ctx);
            }
            return;
        }
        let same = listing.made.as_ref().is_some_and(|made| {
            made.of == of && made.filter == now.filter && made.find == now.find
        });
        if away && !same {
            return;
        }
        let still = away || (sweeps && same);
        // Nothing but what is looked for is another.
        let posed = Some((ctx.scene.authored(), pose_stamp(ctx.view)));
        let again = listing.weighed == posed
            && listing.made.as_ref().is_some_and(|made| {
                let find = now.find.clone();
                For {
                    find,
                    ..made.clone()
                } == now
            });
        let began = std::time::Instant::now();
        match work {
            Work::Weights(paint) => listing.joint_rows(paint, still),
            Work::Sculpt(sculpt) => listing.shape_rows(ctx, sculpt, (still, again)),
        }
        listing.made = Some(now);
        listing.settled = !still;
        listing.took = began.elapsed().as_secs_f32() * 1000.0;
    }

    /// Puts how much of each shape is on in the rows there are, once for
    /// each pose.
    fn weigh_rows(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(mesh) = self.sculpt().map(|s| s.mesh) else {
            return;
        };
        if self.listing.shown() == HERE && self.road.moving() {
            // Which are on is read once the rig stands.
            return;
        }
        let now = (ctx.scene.authored(), pose_stamp(ctx.view));
        if self.listing.weighed.replace(now) == Some(now) {
            return;
        }
        if self.listing.shown() == HERE {
            // Which are on here goes by the pose too.
            self.listing.made = None;
            return self.refresh_list(ctx);
        }
        let shapes = shapes_of(ctx, mesh);
        for row in self.listing.rows.iter_mut().filter(|r| r.group.is_none()) {
            if let Some(shape) = shapes.iter().find(|s| s.prim.0 == row.key) {
                row.share = shape.weight;
            }
        }
        self.listing.kept = Some(shapes);
    }

    /// The shapes a row stands for: its own, or those of a group.
    fn shapes_in(&self, key: u64) -> Vec<PathId> {
        if key < LOOSE {
            return vec![PathId(key)];
        }
        let mine = self.listing.shapes.iter().filter(|(_, k)| *k == key);
        mine.map(|(prim, _)| *prim).collect()
    }

    /// Takes rows by their keys.
    fn take_rows(&mut self, ctx: &mut ToolContext<'_>, keys: &[u64], take: Take) {
        self.leave();
        self.drop_drag(ctx);
        if self.paint().is_some() {
            let joints: Vec<usize> = keys.iter().map(|key| *key as usize).collect();
            return self.take_joints(ctx, &joints, take);
        }
        let shapes: Vec<PathId> = keys.iter().flat_map(|key| self.shapes_in(*key)).collect();
        self.take_shapes(ctx, &shapes, take);
    }

    /// Whether any of a row is in hand.
    fn row_held(&self, key: u64) -> bool {
        let row = self.listing.rows.iter().find(|row| row.key == key);
        row.is_some_and(|row| row.held != Held::No)
    }

    /// Takes a row alone; with a key held it too, or all from the last one
    /// to it.
    fn click(&mut self, ctx: &mut ToolContext<'_>, key: u64) {
        let keys = ctx.session.modifiers;
        let rows = &self.listing.rows;
        let place = |key: u64| rows.iter().position(|row| row.key == key);
        let range = self.listing.anchor.and_then(place).zip(place(key));
        if let Some((from, to)) = range.filter(|_| keys.shift) {
            let between = rows[from.min(to)..=from.max(to)].iter();
            let single = between.filter(|row| row.group.is_none());
            let mut keys: Vec<u64> = single.map(|row| row.key).collect();
            // The one that was clicked leads.
            if to > from {
                keys.reverse();
            }
            return self.take_rows(ctx, &keys, Take::Only);
        }
        let take = if keys.ctrl { Take::Toggle } else { Take::Only };
        self.take_rows(ctx, &[key], take);
        self.listing.anchor = Some(key);
    }

    /// Turns a row's switch, and with one in hand those of all that are.
    fn turn_switch(&mut self, ctx: &mut ToolContext<'_>, key: u64, on: bool) {
        let all = self.row_held(key);
        match &self.work {
            Some(Work::Weights(_)) if all => self.lock_hand(on),
            Some(Work::Weights(_)) => self.lock(key as usize, on),
            Some(Work::Sculpt(sculpt)) => {
                let shapes = if all {
                    sculpt.prims()
                } else {
                    self.shapes_in(key)
                };
                self.hide(ctx, &shapes, !on);
            }
            None => {}
        }
    }

    /// Holds shapes off, to see the mesh without them, or shows them again.
    /// Nothing is written.
    pub(super) fn hide(&mut self, ctx: &mut ToolContext<'_>, shapes: &[PathId], hide: bool) {
        let Some(mesh) = self.sculpt().map(|s| s.mesh) else {
            return;
        };
        self.listing
            .hidden
            .retain(|(prim, _)| !shapes.contains(prim));
        if hide {
            let all = shapes_of(ctx, mesh);
            let these = all.iter().filter(|s| shapes.contains(&s.prim));
            let these = these.map(|s| (s.prim, s.weight_attr));
            self.listing.hidden.extend(these);
        }
        self.listing.marks += 1;
    }

    /// Takes the first row that is looked for, as Enter does.
    pub(super) fn take_first(&mut self, ctx: &mut ToolContext<'_>) {
        self.refresh_list(ctx);
        let first = self.listing.rows.iter().find(|row| row.group.is_none());
        if let Some(key) = first.map(|row| row.key) {
            self.take_rows(ctx, &[key], Take::Only);
            self.listing.anchor = Some(key);
        }
        self.refresh_list(ctx);
    }

    /// Does what a hand asked of the list.
    pub(super) fn list_did(&mut self, ctx: &mut ToolContext<'_>, event: ListEvent) {
        match event {
            ListEvent::Filter(n) => {
                self.listing.filter = n;
                self.card.to_top();
                self.reveal_lead();
            }
            ListEvent::Find(on) => {
                self.listing.typing = on;
                if !on {
                    self.listing.find = None;
                } else if self.listing.find.is_none() {
                    self.listing.find = Some(TextField::for_filter("Find by name"));
                    self.card.to_top();
                }
            }
            ListEvent::Only(key) => self.click(ctx, key),
            ListEvent::Take(key, on) => {
                let take = if on { Take::Add } else { Take::Drop };
                self.take_rows(ctx, &[key], take);
                self.listing.anchor = Some(key);
            }
            ListEvent::Switch(key, on) => self.turn_switch(ctx, key, on),
            ListEvent::Fold(key) => {
                if let Some(fold) = self.listing.folds.iter_mut().find(|(k, _)| *k == key) {
                    fold.1 = !fold.1;
                    self.listing.marks += 1;
                }
            }
            ListEvent::Act(key) => {
                self.act_on(ctx, key);
                self.shape_wheel = self.touched.last().map(|t| t.at);
            }
        }
        // The next contact in this frame finds the rows as they now are.
        self.refresh_list(ctx);
    }

    /// Has a row in hand to be acted on, if it is not among what is.
    pub(super) fn act_on(&mut self, ctx: &mut ToolContext<'_>, key: u64) {
        if !self.row_held(key) {
            self.take_rows(ctx, &[key], Take::Only);
        }
    }

    /// Runs `list` and its kin: `list on` and `list.filter here`.
    pub(super) fn lists(
        &mut self,
        ctx: &mut ToolContext<'_>,
        name: &str,
        word: &str,
    ) -> Result<bool> {
        match name {
            "list" => {
                let on = on_off(word, self.card.is_open())?;
                self.show_list(ctx, on);
            }
            "list.filter" => {
                let word = if word == "hidden" { "locked" } else { word };
                let Some(filter) = WORDS.iter().position(|w| *w == word) else {
                    let why = "here, all, chosen, locked or hidden";
                    return Err(Error::new(Status::InvalidArgument, why));
                };
                self.list_did(ctx, ListEvent::Filter(filter));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The list in words: how each row stands before its name.
    pub(super) fn describe_list(&self) -> String {
        let hidden = self.listing.hidden.len();
        if !self.card.is_open() {
            return format!("list=closed hidden={hidden}");
        }
        let row = |row: &ListRow| {
            let held = match (row.held, row.leads) {
                (_, true) => "*",
                (Held::Yes, _) => "+",
                (Held::Some, _) => "~",
                _ => "",
            };
            let off = match row.switch {
                Some(Switch::Lock(true)) => "!",
                Some(Switch::Eye(false)) => "-",
                _ => "",
            };
            format!("{held}{off}{}", row.name)
        };
        let first: Vec<String> = self.listing.rows.iter().take(8).map(row).collect();
        format!(
            "list={} hidden={hidden} rows={} list_ms={:.2} listed=[{}]",
            WORDS[self.listing.filter.min(3)],
            self.listing.rows.len(),
            self.listing.took,
            first.join(" ")
        )
    }
}
