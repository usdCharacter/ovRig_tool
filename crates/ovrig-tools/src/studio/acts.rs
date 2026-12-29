//! What is done to all that is in hand at once: the wheel and rows of
//! joints and of shapes, and the edits they send, each one step to undo.
//!
//! An edit that not all of them can take does the rest and says which were
//! left out. What takes something away is a row and never a flick; it asks
//! nothing, and the notice that says what it did has a button to undo it.

use super::*;
use ovrig_core::Step;
use ovrig_types::{ShapeSample, SkinClip, SkinEdit};

/// Weights below this are tiny.
const LITTLE: f32 = 0.01;
/// A joint beside those in hand has more than this where they have some.
const BESIDE: f32 = 0.02;
/// One press of Smooth: how much of the way, and how many times over.
const EVENS: (f32, u32) = (0.5, 4);
/// The most a row makes offsets longer.
pub(super) const LONGEST: f32 = 2.0;
/// The longest a combo of many is named by their names.
const COMBO: usize = 48;

/// What is said of a shape that a new one beside it has on far more or less
/// than it was, where the rig is in other poses.
fn thrown_off(name: &str) -> String {
    format!(
        "The new shape throws {name} off in some other poses. \
         Undo it, and pose further from {name} first"
    )
}

/// An edit of shapes or of a skin on its way to the stage.
#[derive(Clone, Debug, Default)]
pub(super) struct Making {
    /// The mesh whose new shapes are taken in hand when they are there.
    pub(super) take: Option<PathId>,
    /// Its transaction's label.
    pub(super) label: String,
    /// What is said once it is there.
    pub(super) said: Option<Said>,
    /// The shape it gives another name, which is another prim.
    pub(super) renames: Option<PathId>,
    /// What was in hand when it was asked for.
    before: Option<Last>,
    /// The shapes it copies.
    pub(super) copied: Vec<PathId>,
    /// The shapes, or the skin mover, that it changes.
    pub(super) alters: Vec<PathId>,
    /// Those it removes.
    pub(super) removes: Vec<PathId>,
    /// The last step there was when it was asked for.
    pub(super) since: u64,
    /// Which of all the steps asked for it is.
    pub(super) step: u64,
    /// It is of a skin.
    skin: bool,
    /// It was undone before it was there.
    pub(super) taken_back: bool,
    /// The tool that had the mesh when it was asked for.
    pub(super) panel: &'static str,
    /// Whether the user has since gone to something else, or put the brush
    /// away: it is then not taken in hand.
    pub(super) left: bool,
}

/// Shapes that are to be turned off or removed in the next frame.
#[derive(Clone, Debug)]
pub(super) struct TurnsOff {
    label: String,
    edit: ShapeEdit,
    said: Said,
    /// A frame has said so.
    told: bool,
}

/// What an edit says once it has landed.
#[derive(Clone, Debug, Default)]
pub(super) struct Said {
    /// "Cleared".
    did: String,
    /// Said after it and the name of one: "to brow_r".
    with: String,
    /// " on 214 points", where it was not for all of them.
    on: String,
    /// Those it was for: a prim or a joint's place, and the name.
    of: Vec<(u64, String)>,
    /// Those it was not, and why, in words.
    not: Vec<String>,
}

impl Said {
    fn new(did: &str, of: Vec<(u64, String)>) -> Said {
        Said {
            did: did.into(),
            of,
            ..Said::default()
        }
    }

    /// The words, with what became of each that the scene has an answer for.
    fn words(&self, noun: &str, refused: &[(u64, String)]) -> String {
        let why = |key: &u64| {
            let found = refused
                .iter()
                .find(|(of, why)| of == key && !why.is_empty());
            found.map(|(_, why)| why)
        };
        let mut done: Vec<&str> = Vec::new();
        for (key, name) in &self.of {
            if why(key).is_none() && !done.contains(&name.as_str()) {
                done.push(name);
            }
        }
        // One of whose samples some took it has taken it.
        let mut not = self.not.clone();
        for (key, name) in &self.of {
            if let Some(why) = why(key).filter(|_| !done.contains(&name.as_str())) {
                not.push(format!("{name}: {why}"));
            }
        }
        let mut said = match done.as_slice() {
            [one] => format!("{} {one}{}", self.did, self.with),
            some => format!("{} {} {noun}", self.did, some.len()),
        };
        said += &self.on;
        if let Some(first) = not.first() {
            said += &format!("; {first}");
        }
        if not.len() > 1 {
            said += &format!(", and {} more were left out", not.len() - 1);
        }
        said
    }
}

/// Copied weights or offsets, and of what.
#[derive(Clone, Debug, Default)]
pub(super) struct Copied {
    shapes: Vec<(String, Arc<ShapeDeltas>)>,
    skin: Option<(String, Arc<SkinClip>)>,
}

/// "3 shapes", or the name of the only one.
fn called(names: &[String], noun: &str) -> String {
    match names {
        [one] => one.clone(),
        some => format!("{} {noun}", some.len()),
    }
}

fn no(why: impl Into<String>) -> Error {
    Error::new(Status::InvalidArgument, why)
}

/// What is mirrored onto what.
struct Mirrored {
    samples: Vec<(PathId, Option<PathId>)>,
    of: Vec<(u64, String)>,
    /// The only one's other side.
    onto: String,
    not: Vec<String>,
    /// The shapes that change.
    alters: Vec<PathId>,
}

/// Finds each shape's partner by its name. Of two that are each other's only
/// the first goes to the other.
fn partners(hand: &[OfShape], shapes: &[Shape]) -> Mirrored {
    let mut found = Mirrored {
        samples: Vec::new(),
        of: Vec::new(),
        onto: String::new(),
        not: Vec::new(),
        alters: Vec::new(),
    };
    for of in hand {
        let shape = &of.shape;
        if found.alters.contains(&shape.prim) {
            continue;
        }
        let Some(onto) = other_side(&shape.name) else {
            found.not.push(format!("{} has no other side", shape.name));
            continue;
        };
        let Some(other) = shapes.iter().find(|s| s.name == onto) else {
            found.not.push(format!("There is no {onto} to mirror to"));
            continue;
        };
        let to = |sample: &ShapeSample| {
            let near = |s: &&ShapeSample| (s.activation - sample.activation).abs() < 1e-3;
            other
                .samples
                .iter()
                .find(near)
                .map(|to| (sample.prim, Some(to.prim)))
        };
        let samples: Vec<_> = shape.samples.iter().filter_map(to).collect();
        if samples.len() < shape.samples.len() {
            found
                .not
                .push(format!("{onto} has not the same in-betweens"));
            continue;
        }
        let name = |(sample, _): &(PathId, _)| (sample.0, shape.name.clone());
        found.of.extend(samples.iter().map(name));
        found.samples.extend(samples);
        found.alters.push(other.prim);
        found.onto = onto;
    }
    found
}

impl Studio {
    /// Whether the brush is on several.
    pub(super) fn several(&self) -> bool {
        self.names().len() > 1
    }

    // Edits on their way.

    /// Sends an edit of shapes to the stage as one step.
    pub(super) fn make(
        &mut self,
        ctx: &mut ToolContext<'_>,
        label: String,
        edits: Vec<ShapeEdit>,
        take: Option<PathId>,
    ) {
        // Seconds, for some: what is drawn meanwhile is held for the shape.
        let wait = match edits.first() {
            Some(ShapeEdit::InBetween { .. }) => "Making the in-between...".to_string(),
            _ if take.is_some() => "Making the shape...".to_string(),
            _ => format!("{label}..."),
        };
        let making = Making {
            alters: match (self.sculpt(), take) {
                (Some(sculpt), None) => sculpt.prims(),
                _ => Vec::new(),
            },
            take,
            label,
            before: self.in_hand(),
            ..Making::default()
        };
        self.send(ctx, making, edits.into_iter().map(Command::Shape), &wait);
    }

    /// The same, with something to say and undo once it is there.
    fn make_said(&mut self, ctx: &mut ToolContext<'_>, label: String, edit: ShapeEdit, said: Said) {
        self.do_off(ctx);
        // The mesh is seen without them before that is written.
        let off = matches!(
            edit,
            ShapeEdit::Remove { .. } | ShapeEdit::Turn { on: false, .. }
        );
        if off {
            // That takes the rig a frame or two, which the answer to the
            // press does not wait for.
            self.drop_drag(ctx);
            self.promise(said.clone(), "shapes");
            self.off = Some(TurnsOff {
                label,
                edit,
                said,
                told: false,
            });
            return;
        }
        self.make(ctx, label, vec![edit], None);
        self.promise(said, "shapes");
    }

    /// Shows the pose without the shapes that are to go, once a frame has
    /// said that they are, and sends the edit.
    pub(super) fn step_off(&mut self, ctx: &mut ToolContext<'_>) {
        match &mut self.off {
            Some(off) if !off.told => off.told = true,
            Some(_) => self.do_off(ctx),
            None => {}
        }
    }

    /// The same at once: what is asked for next comes after it.
    pub(super) fn do_off(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(off) = self.off.take() else {
            return;
        };
        let held = self.show_off(ctx);
        let removes = match &off.edit {
            ShapeEdit::Remove { prims } => prims.clone(),
            _ => Vec::new(),
        };
        self.make(ctx, off.label, vec![off.edit], None);
        if let Some(making) = &mut self.making {
            making.removes = removes;
        }
        if let Some(commit) = ctx.session.outbox.last_mut().filter(|_| held) {
            commit.release = true;
        }
        self.promise(off.said, "shapes");
    }

    /// Shows the pose without the shapes in hand. Returns whether the scene
    /// holds something for it that is to go with the edit.
    fn show_off(&mut self, ctx: &mut ToolContext<'_>) -> bool {
        let Some(Work::Sculpt(sculpt)) = &mut self.work else {
            return false;
        };
        let shapes: Vec<_> = sculpt
            .shapes()
            .map(|of| (of.shape.prim, of.shape.weight_attr))
            .collect();
        let held = !ctx.session.unsettled() && self.pin.off(ctx, &shapes).is_ok();
        let live = ctx.session.live.points.as_ref();
        if !held || live.is_some_and(|live| live.mesh == sculpt.mesh) {
            // Strokes not there yet are in front of what the scene has.
            sculpt.stretch(ctx.session, 0.0, &Arc::default());
        }
        held
    }

    /// Says at once what an edit does, and lets it be undone. Once it is on
    /// the stage it says what of it could not be.
    fn promise(&mut self, said: Said, noun: &str) {
        self.notice.did(&said.words(noun, &[]));
        (self.undo_from, self.relock) = (None, None);
        if let Some(making) = &mut self.making {
            making.said = Some(said);
        }
    }

    fn send(
        &mut self,
        ctx: &mut ToolContext<'_>,
        making: Making,
        commands: impl Iterator<Item = Command>,
        wait: &str,
    ) {
        self.drop_drag(ctx);
        self.notice.wait(wait);
        self.refused = false;
        ctx.session.refused = None;
        let transaction = Transaction {
            label: making.label.clone(),
            commands: commands.collect(),
        };
        self.making = Some(Making {
            panel: ctx.session.mesh_panel,
            since: ctx.session.history.recorded(),
            step: ctx.session.asked().all() + 1,
            ..making
        });
        ctx.session.commit(transaction, false);
    }

    /// Whether what is drawn waits for an edit on its way: it is for what
    /// that makes, or on something that it changes.
    pub(super) fn waits(&self) -> bool {
        let making = self.making.as_ref();
        self.off.is_some()
            || making.is_some_and(|making| {
                let changes = match &self.work {
                    Some(Work::Sculpt(sculpt)) => sculpt.shapes().any(|of| {
                        let prim = of.shape.prim;
                        making.alters.contains(&prim) || making.renames == Some(prim)
                    }),
                    Some(Work::Weights(paint)) => making.alters.contains(&paint.mover),
                    None => false,
                };
                !making.left || changes
            })
    }

    /// The edit is on the stage, or was refused.
    pub(super) fn made(&mut self, ctx: &mut ToolContext<'_>, making: &Making) {
        let shapes = ctx.scene.shape_result().unwrap_or_default();
        let skin = ctx.scene.skin_result().unwrap_or_default();
        let reason = if making.skin {
            &skin.reason
        } else {
            &shapes.reason
        };
        let other = ctx.session.mesh_panel;
        let left = making.left
            || ctx.session.workspace != WORKSPACE
            || !["", INFO.id, making.panel].contains(&other);
        if !left {
            self.notice.clear();
        }
        let refused = ctx.session.refused.take();
        if let Some((_, why)) = refused.filter(|(label, _)| *label == making.label) {
            self.unstretch(ctx);
            // The scene says it for people where it can.
            let why = if reason.is_empty() { &why } else { reason };
            if left {
                // Not the business of what is in hand now.
                ctx.session.said = Some(why.clone());
                return;
            }
            self.unmade = self.clock.unwrap_or_default();
            return self.refuse(why);
        }
        self.renamed
            .extend(making.renames.zip(shapes.prim).map(|(a, b)| [a, b]));
        let several = match making.take {
            Some(_) => ovrig_scene::made_shapes(ctx.scene),
            None => Vec::new(),
        };
        self.note_shifts(ctx, making, several.clone());
        if let Some(mesh) = making.take.filter(|_| !left) {
            // Some may have been taken back already.
            let there = shapes_of(ctx, mesh);
            let mut new = several.clone();
            new.retain(|prim| there.iter().any(|s| s.prim == *prim));
            let undone = new.is_empty() && making.taken_back;
            // A new name is told of above, and is the same shape.
            if making.renames.is_none() && (undone || !new.is_empty()) {
                self.note_handed(Handed {
                    mesh,
                    new: several,
                    before: making.before.clone(),
                    copied: making.copied.clone(),
                    undone,
                });
            }
            if !new.is_empty() {
                if making.renames.is_some() {
                    self.hold_named(ctx, mesh, &new);
                } else {
                    self.hold_shapes(ctx, mesh, &new);
                    self.hold_copies(ctx, &making.copied);
                }
                if self.hold.kind.task() != Task::Sculpt {
                    self.hold.take(Kind::Grab);
                }
            }
        }
        if let Some(pose) = shapes
            .most_changed
            .filter(|_| !making.skin && !making.taken_back && shapes.largest_change > CHANGED)
        {
            let path = ctx.scene.path_text(pose).unwrap_or_default();
            let name = leaf(&path);
            self.notice.did(&thrown_off(name));
            self.undo_from = Some(ctx.session.history.undo_depth());
            self.relock = None;
            return;
        }
        let said = making.said.as_ref().filter(|_| !left && !making.taken_back);
        let Some(said) = said else {
            return;
        };
        let words = if making.skin {
            let of = |i: &ovrig_types::SkinItem| (u64::from(i.influence), i.reason.clone());
            let refused: Vec<_> = skin.items.iter().map(of).collect();
            let mut words = said.words("joints", &refused);
            if !skin.unreached.is_empty() {
                let left = skin.unreached.len();
                words += &format!("; {left} points have nothing else to go to and stay");
            }
            words
        } else {
            let refused: Vec<_> = (shapes.items.iter())
                .map(|i| (i.of.0, i.reason.clone()))
                .collect();
            let mut words = said.words("shapes", &refused);
            let alone: usize = shapes.items.iter().map(|i| i.unmatched.len()).sum();
            if alone > 0 {
                words += &format!(": {alone} points have no other side");
            }
            words
        };
        self.notice.did(&words);
        self.undo_from = Some(ctx.session.history.undo_depth());
        self.relock = None;
    }

    /// Says that an undo or a redo was asked for in the frame that it is,
    /// however long it takes.
    pub(super) fn say_turning(&mut self, ctx: &ToolContext<'_>) {
        let asked = ctx.session.asked();
        let turns = asked.undos + asked.redos;
        let more = turns > std::mem::replace(&mut self.turns, turns);
        if !more || ctx.session.workspace != WORKSPACE {
            return;
        }
        if let Some((step, label)) = ctx.session.turning() {
            let what = if *step == Step::Redo { "Redo" } else { "Undo" };
            if let Some(making) = self.making.as_mut().filter(|_| *step == Step::Undo) {
                // It has nothing left to say once it is there.
                making.taken_back = true;
            }
            let named = label.map_or(what.to_string(), |label| format!("{what}: {label}"));
            self.notice.tell_again(&named);
        }
    }

    /// Shows what an undo or a redo comes to in the frame that it is asked
    /// for, where the mesh was seen at that step.
    pub(super) fn foresee(&mut self, ctx: &mut ToolContext<'_>) {
        self.foresee_skin(ctx);
        let before = self.before();
        let Some(Work::Sculpt(sculpt)) = self.work.as_mut().filter(|_| !before) else {
            self.recall = Recall::default();
            return;
        };
        let asked = ctx.session.asked();
        if ctx.session.unsettled() {
            if self.recall.ahead(asked).is_some() {
                sculpt.foresee(ctx.session, self.recall.values());
            }
            return;
        }
        let pinned = self.pin.held();
        // A hand on a control has the mesh elsewhere, and leaves a step.
        let held = ctx.scene.overriding() && pinned.is_empty();
        let at = (sculpt.mesh, ctx.session.time().to_bits(), pinned);
        if held {
            self.recall.doubt();
        }
        let points = sculpt.as_staged().filter(|_| !held);
        let depth = ctx.session.history.undo_depth();
        self.recall.settled(at, depth, asked, points);
    }

    /// The same for a skin: its weights, and the mesh as they pose it.
    fn foresee_skin(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(Work::Weights(paint)) = &mut self.work else {
            self.skin_recall = SkinRecall::default();
            return;
        };
        let recall = &mut self.skin_recall;
        let asked = ctx.session.asked();
        if ctx.session.unsettled() {
            if paint.pen.stroking() {
                return;
            }
            if let Some((weights, points)) = recall.ahead(asked) {
                let table = (recall.table.wide(), recall.table.values());
                paint.foresee(ctx, table, &weights);
                paint.pose(ctx.session, recall.posed.values(), &points);
            }
            return;
        }
        let rest = (
            asked,
            ctx.session.history.undo_depth(),
            ctx.scene.authored(),
            ctx.session.structure_epoch,
            ctx.session.time().to_bits(),
            ctx.scene.overriding(),
        );
        let points = ctx.view.points.get(&paint.mesh).map(|p| p.as_slice());
        let table = |least| paint.as_staged(least);
        let of = (paint.mover, paint.mesh);
        recall.settled(of, rest, ctx.scene.compiling(), table, points);
    }

    /// Takes back what the notice says was done.
    pub(super) fn undo_act(&mut self, ctx: &mut ToolContext<'_>) {
        self.do_off(ctx);
        if let Some(before) = self.relock.take() {
            // Locks are the hand's own and no step of the stage's.
            for (joint, locked) in before.into_iter().enumerate() {
                self.lock(joint, locked);
            }
            return;
        }
        if let Some(making) = &mut self.making {
            making.taken_back = true;
        }
        // What was taken away, brush and all, is in hand again.
        self.back = !self.open();
        ctx.session.undo();
    }

    // Shapes.

    /// A shape that is on as far as others all are.
    pub(super) fn combine(
        &mut self,
        ctx: &mut ToolContext<'_>,
        mesh: PathId,
        of: &[PathId],
    ) -> Result<()> {
        let shapes = shapes_of(ctx, mesh);
        let name = |prim: &PathId| {
            let shape = shapes.iter().find(|s| s.prim == *prim);
            shape.map(|s| s.name.clone())
        };
        let names: Option<Vec<String>> = of.iter().map(name).collect();
        let names = names.ok_or_else(|| Error::new(Status::NotFound, "no such shapes"))?;
        let (label, whole) = match names.as_slice() {
            [a, b] => (format!("Combine {a} and {b}"), format!("{a}_{b}")),
            some => (format!("Combine {} shapes", some.len()), some.join("_")),
        };
        let name = if names.len() > 2 && whole.len() > COMBO {
            format!("{}_and_{}_more", names[0], names.len() - 1)
        } else {
            whole
        };
        let edits = vec![ShapeEdit::Create {
            mesh,
            name: unused(&shapes, &name),
            shapes: of.to_vec(),
            minimum: false,
        }];
        self.make(ctx, label, edits, Some(mesh));
        Ok(())
    }

    /// Runs one of the edits of the shapes in hand.
    pub(super) fn edit_shape(
        &mut self,
        ctx: &mut ToolContext<'_>,
        edit: &str,
        word: &str,
    ) -> Result<bool> {
        let Some(Work::Sculpt(sculpt)) = &self.work else {
            return Err(no(NO_SHAPE));
        };
        let mesh = sculpt.mesh;
        let hand: Vec<OfShape> = sculpt.shapes().cloned().collect();
        let Some(lead) = hand.first().map(|of| of.shape.clone()) else {
            return Err(no(NO_SHAPE));
        };
        let several = hand.len() > 1;
        let all = called(&sculpt.names, "shapes");
        let prims = sculpt.prims();
        // What clears, scales and pastes is for the points taken.
        let points = sculpt.points.taken.clone();
        let on = sculpt.points.said();
        // The sample a stroke goes into, of each.
        let into: Vec<(PathId, String)> = (hand.iter())
            .filter_map(|of| Some((OfShape::into(of)?.prim, of.shape.name.clone())))
            .collect();
        // And every one of them.
        let every: Vec<(PathId, String)> = (hand.iter())
            .flat_map(|of| (of.shape.samples.iter()).map(|s| (s.prim, of.shape.name.clone())))
            .collect();
        let keys = |of: &[(PathId, String)]| -> Vec<(u64, String)> {
            of.iter()
                .map(|(prim, name)| (prim.0, name.clone()))
                .collect()
        };
        let ids = |of: &[(PathId, String)]| of.iter().map(|(prim, _)| *prim).collect();
        let shapes_said = || -> Vec<(u64, String)> {
            let of = hand.iter().map(|of| &of.shape);
            of.map(|s| (s.prim.0, s.name.clone())).collect()
        };
        match edit {
            "inbetween" | "rename" if several => {
                let what = match edit {
                    "rename" => "A new name is for one shape",
                    _ => "An in-between goes into one shape",
                };
                return Err(no(format!("{what}: take only {}", lead.name)));
            }
            "inbetween" => {
                let Some(activation) = self.road.new_sample() else {
                    return Err(no(format!(
                        "{} is at {:.2}: an in-between goes where it is partly on and has no sample",
                        lead.name, lead.weight
                    )));
                };
                let edit = ShapeEdit::InBetween {
                    shape: lead.prim,
                    activation,
                };
                let label = format!("In-between of {} at {activation:.2}", lead.name);
                self.make(ctx, label, vec![edit], None);
            }
            "combine" if several => self.combine(ctx, mesh, &prims)?,
            "combine" => {
                let on = on_here(ctx, mesh, None);
                let Some(other) = on.iter().find(|on| on.shape != lead.prim) else {
                    return Err(no(
                        "Combining takes a second shape: take another too, or have one on in this pose",
                    ));
                };
                if lead.weight < sculpt::LEAST {
                    return Err(no(format!("{} is not on in this pose", lead.name)));
                }
                self.combine(ctx, mesh, &[lead.prim, other.shape])?;
            }
            "mirror" => {
                let shapes = shapes_of(ctx, mesh);
                let found = partners(&hand, &shapes);
                if found.samples.is_empty() {
                    let why = found.not.first().cloned().unwrap_or_default();
                    return Err(no(if several {
                        format!("None of these has another side: {why}")
                    } else if other_side(&lead.name).is_none() {
                        format!("The name {} has no side to mirror to", lead.name)
                    } else {
                        why
                    }));
                }
                let one = found.alters.len() == 1 && found.not.is_empty();
                let label = if one {
                    format!("Mirror {} to {}", lead.name, found.onto)
                } else {
                    format!("Mirror {} shapes", found.alters.len())
                };
                let mut said = Said::new("Mirrored", found.of);
                said.with = format!(" to {}", found.onto);
                said.not = found.not;
                let edit = ShapeEdit::Mirror {
                    samples: found.samples,
                    axis: 0,
                    flip: true,
                    from_positive: false,
                };
                self.make_said(ctx, label, edit, said);
                if let Some(making) = &mut self.making {
                    making.alters.extend(found.alters);
                }
            }
            "rename" => {
                if word.is_empty() {
                    self.naming = Some(TextField::new("Name of the shape", &lead.name));
                    return Ok(true);
                }
                let label = format!("Rename {} to {word}", lead.name);
                let (shape, name) = (lead.prim, word.to_string());
                let edit = ShapeEdit::Rename { shape, name };
                self.make(ctx, label, vec![edit], Some(mesh));
                if let Some(making) = &mut self.making {
                    making.renames = Some(lead.prim);
                }
            }
            "duplicate" => {
                let there = shapes_of(ctx, mesh);
                let copy = |of: &OfShape| {
                    let name = unused(&there, &format!("{}_copy", of.shape.name));
                    (of.shape.prim, name)
                };
                let mut shapes: Vec<(PathId, String)> = hand.iter().map(copy).collect();
                if let ([one], false) = (shapes.as_mut_slice(), word.is_empty()) {
                    one.1 = word.to_string();
                }
                let label = format!("Duplicate {all}");
                self.make(
                    ctx,
                    label,
                    vec![ShapeEdit::Duplicate { shapes }],
                    Some(mesh),
                );
                if let Some(making) = &mut self.making {
                    making.copied = hand.iter().map(|of| of.shape.prim).collect();
                }
            }
            "copy" => {
                let deltas = |(sample, name): &(PathId, String)| {
                    let deltas = ctx.scene.shape_deltas(*sample)?;
                    Some((name.clone(), Arc::new(deltas)))
                };
                let copied: Vec<_> = into.iter().filter_map(deltas).collect();
                if copied.is_empty() {
                    return Err(no(format!("{all} has nothing to copy")));
                }
                self.notice.tell(&format!("Copied {all}"));
                self.copied.shapes = copied;
            }
            "paste_add" | "paste_over" => {
                let copied = self.copied.shapes.clone();
                let samples: Vec<_> = match copied.as_slice() {
                    [] => return Err(no("Nothing is copied yet")),
                    // One goes to all of them, and several each to its own.
                    [(_, one)] => into.iter().map(|(to, _)| (*to, one.clone())).collect(),
                    some if some.len() == into.len() => {
                        let each = into.iter().zip(some);
                        each.map(|((to, _), (_, from))| (*to, from.clone()))
                            .collect()
                    }
                    some => {
                        return Err(no(format!(
                            "{} were copied and {} in hand: take as many, or copy one",
                            some.len(),
                            into.len()
                        )))
                    }
                };
                let names: Vec<String> = copied.iter().map(|(name, _)| name.clone()).collect();
                let from = called(&names, "shapes");
                let add = edit == "paste_add";
                let how = if add { "Add" } else { "Paste" };
                let label = format!("{how} {from} to {all}{on}");
                let did = if add { "Added to" } else { "Pasted over" };
                let mut said = Said::new(did, keys(&into));
                said.on = on;
                let edit = ShapeEdit::Paste {
                    samples,
                    add,
                    points,
                };
                self.make_said(ctx, label, edit, said);
            }
            "prune" => {
                let label = format!("Drop tiny offsets of {all}");
                let said = Said::new("Dropped the tiny offsets of", keys(&every));
                let edit = ShapeEdit::Prune {
                    samples: ids(&every),
                    tolerance: TINY,
                };
                self.make_said(ctx, label, edit, said);
            }
            "clear" => {
                let mut said = Said::new("Cleared", keys(&every));
                let samples = ids(&every);
                let label = format!("Clear {all}{on}");
                said.on = on;
                self.make_said(ctx, label, ShapeEdit::Clear { samples, points }, said);
            }
            "scale" => match word {
                "" | "on" => {
                    self.scaling = Some(1.0);
                    let how = "Slide the ruler: 0 is without them, 2 is twice as long";
                    self.notice.tell(how);
                }
                "off" => self.unstretch(ctx),
                word => {
                    let factor = number(word)?.clamp(0.0, 10.0);
                    let label = format!("Scale {all} by {factor:.2}{on}");
                    let mut said = Said::new("Scaled", keys(&into));
                    said.with = format!(" by {factor:.2}");
                    said.on = on;
                    let samples = ids(&into);
                    let edit = ShapeEdit::Scale {
                        samples,
                        factor,
                        points,
                    };
                    self.make_said(ctx, label, edit, said);
                }
            },
            "on" | "off" => {
                let on = edit == "on";
                let (how, did) = if on {
                    ("Turn on", "Turned on")
                } else {
                    ("Turn off", "Turned off")
                };
                let said = Said::new(did, shapes_said());
                let edit = ShapeEdit::Turn { shapes: prims, on };
                self.make_said(ctx, format!("{how} {all}"), edit, said);
            }
            "delete" => {
                let said = Said::new("Deleted", shapes_said());
                let edit = ShapeEdit::Remove { prims };
                self.make_said(ctx, format!("Delete {all}"), edit, said);
                self.listing.drop_held();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Shows the offsets as long as the ruler has them, once a frame.
    pub(super) fn stretch(&mut self, ctx: &mut ToolContext<'_>) {
        let Some(factor) = self.scaling else { return };
        let Some(Work::Sculpt(sculpt)) = &mut self.work else {
            self.scaling = None;
            return;
        };
        let points = sculpt.points.taken.clone();
        if ctx.session.unsettled() {
            return;
        }
        if sculpt.shows(factor, &points) {
            // For when a hand comes to the ruler.
            sculpt.measure();
        } else {
            sculpt.stretch(ctx.session, factor, &points);
        }
    }

    /// Puts the offsets back as they are and the ruler away.
    pub(super) fn unstretch(&mut self, ctx: &mut ToolContext<'_>) {
        self.scaling = None;
        if let Some(sculpt) = self.sculpt_mut().filter(|s| s.stretched != 1.0) {
            sculpt.stretch(ctx.session, 1.0, &Arc::default());
        }
    }

    // Joints.

    /// Sends an edit of what the joints in hand have as one step.
    fn edit_skin(
        &mut self,
        ctx: &mut ToolContext<'_>,
        (how, did): (&str, &str),
        with: String,
        edit: SkinEdit,
    ) -> Result<()> {
        let paint = self.paint().ok_or_else(|| no("No joint is in hand"))?;
        let hand: Vec<usize> = paint.hand().collect();
        let locked: Vec<u32> = (0..paint.joints.len())
            .filter(|j| paint.joints[*j].locked)
            .map(|j| j as u32)
            .collect();
        if hand.iter().all(|j| paint.joints[*j].locked) {
            let what = match self.several() {
                true => "All of these are locked: unlock some first".to_string(),
                false => format!("{} is locked: unlock it first", paint.called()),
            };
            return Err(no(what));
        }
        let names = |j: &usize| (*j as u64, paint.joints[*j].name().to_string());
        let mut said = Said::new(did, hand.iter().map(names).collect());
        said.with = with;
        let label = format!("{how} {}", paint.called());
        let mover = paint.mover;
        let making = Making {
            label: label.clone(),
            alters: vec![mover],
            skin: true,
            ..Making::default()
        };
        let command = Command::Skin {
            mover,
            influences: hand.iter().map(|j| *j as u32).collect(),
            locked,
            edit,
        };
        self.send(ctx, making, std::iter::once(command), "");
        self.promise(said, "joints");
        Ok(())
    }

    /// Has these joints free and all others locked, or the other way round.
    fn lock_all_but(&mut self, free: &[usize], locked: bool) {
        let all = self.paint().map_or(0, |p| p.joints.len());
        for joint in 0..all {
            self.lock(joint, free.contains(&joint) != locked);
        }
    }

    /// Says what became of the locks, and lets them be as they were.
    fn locked(&mut self, before: Vec<bool>, say: &str) {
        self.notice.did(say);
        (self.undo_from, self.relock) = (None, Some(before));
    }

    /// Runs one of the acts on the joints in hand.
    pub(super) fn act_joints(&mut self, ctx: &mut ToolContext<'_>, act: &str) -> Result<bool> {
        let Some(paint) = self.paint() else {
            return Err(no("No joint is in hand"));
        };
        let hand: Vec<usize> = paint.hand().collect();
        let all = paint.joints.len();
        let called = paint.called();
        let before: Vec<bool> = paint.joints.iter().map(|j| j.locked).collect();
        let others = |n: usize| match n {
            1 => "the other one".to_string(),
            n => format!("the other {n}"),
        };
        match act {
            "lock" | "unlock" => {
                self.lock_hand(act == "lock");
                let did = if act == "lock" { "Locked" } else { "Unlocked" };
                self.locked(before, &format!("{did} {called}"));
            }
            "lock_others" => {
                self.lock_all_but(&hand, true);
                let say = format!("Locked {}: only {called} is free", others(all - hand.len()));
                let say = if hand.len() > 1 {
                    say.replace(" is free", " are free")
                } else {
                    say
                };
                self.locked(before, &say);
            }
            "unlock_others" => {
                for joint in (0..all).filter(|j| !hand.contains(j)) {
                    self.lock(joint, false);
                }
                let say = format!("Unlocked {}", others(all - hand.len()));
                self.locked(before, &say);
            }
            "unlock_all" => {
                self.lock_all_but(&[], false);
                self.locked(before, "Every joint is unlocked");
            }
            "unlock_here" | "unlock_near" => {
                let mut free: Vec<usize> = if act == "unlock_here" {
                    let here = paint.shares(self.listing.here());
                    let on = here.iter().filter(|share| share.points > 0);
                    on.map(|share| share.influence as usize).collect()
                } else {
                    let set: Vec<u32> = hand.iter().map(|j| *j as u32).collect();
                    let near = paint.beside(&set, BESIDE);
                    near.iter().map(|share| share.influence as usize).collect()
                };
                if free.is_empty() {
                    return Err(no("The skin is not ready yet: try again in a moment"));
                }
                if act == "unlock_near" {
                    free.extend(&hand);
                }
                self.lock_all_but(&free, true);
                let say = match act {
                    "unlock_here" => {
                        format!("Only the {} that move the skin here are free", free.len())
                    }
                    _ => format!(
                        "Only {called} and the {} beside are free",
                        free.len() - hand.len()
                    ),
                };
                self.locked(before, &say);
            }
            "select" => {
                let prims: Vec<PathId> = hand.iter().map(|j| paint.joints[*j].prim).collect();
                ctx.session.selection.apply(SelectMode::Replace, &prims);
                self.notice.tell(&format!("Selected {called}"));
            }
            "show" => {
                self.view = if self.view == View::One {
                    View::All
                } else {
                    View::One
                };
            }
            "copy" => {
                let mover = paint.mover;
                let set: Vec<u32> = hand.iter().map(|j| *j as u32).collect();
                let clip = ctx.scene.skin_clip(mover, &set);
                let Some(clip) = clip else {
                    return Err(no(format!("{called} has no weights to copy")));
                };
                self.copied.skin = Some((called.clone(), Arc::new(clip)));
                self.notice.tell(&format!("Copied the weights of {called}"));
            }
            "paste" => {
                let Some((from, clip)) = self.copied.skin.clone() else {
                    return Err(no("No weights are copied yet"));
                };
                let how = format!("Paste {from} on");
                let did = ("Pasted over", String::new());
                self.edit_skin(ctx, (&how, did.0), did.1, SkinEdit::Paste { clip })?;
            }
            "mirror" => {
                // Of one in the middle, the side that is seen on the lead.
                let lead = paint.joint().map(|j| j.prim);
                let at = lead.and_then(|prim| wiggle::place(ctx, prim));
                let edit = SkinEdit::Mirror {
                    axis: 0,
                    from_positive: at.is_none_or(|at| at[0] >= 0.0),
                };
                let with = " to the other side".to_string();
                self.edit_skin(ctx, ("Mirror", "Mirrored"), with, edit)?;
            }
            "smooth" => {
                let (strength, iterations) = EVENS;
                let edit = SkinEdit::Smooth {
                    strength,
                    iterations,
                };
                self.edit_skin(ctx, ("Smooth", "Smoothed"), String::new(), edit)?;
            }
            "prune" => {
                let edit = SkinEdit::Prune { tolerance: LITTLE };
                let how = ("Drop tiny weights of", "Dropped the tiny weights of");
                self.edit_skin(ctx, how, String::new(), edit)?;
            }
            "remove" => {
                let how = ("Remove from the skin", "Removed");
                let with = " from the skin".to_string();
                self.edit_skin(ctx, how, with, SkinEdit::Remove)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    // The wheels.

    /// The wheel of the joints in hand.
    pub(super) fn joint_content(&self) -> MenuContent {
        let Some(paint) = self.paint() else {
            return MenuContent::default();
        };
        let can = |id: &str, label: &str, icon: Icon| {
            MenuItem::new(&format!("studio.joints.{id}"), label).with_icon(icon)
        };
        let row = |id: &str, label: &str, icon: Icon| {
            MenuRow::new(&format!("studio.joints.{id}"), label).with_icon(icon)
        };
        let lock = match paint.locks() == paint.names.len() {
            true => can("unlock", "Unlock", Icon::Unlock),
            false => can("lock", "Lock", Icon::Lock),
        };
        let show = match (self.view, self.several()) {
            (View::One, _) => can("show", "All joints", Icon::AllJoints),
            (_, true) => can("show", "Only these", Icon::OneJoint),
            _ => can("show", "Only this", Icon::OneJoint),
        };
        let brush = MenuItem::submenu("studio.brush", "Paint", Studio::weights_wheel());
        let items = vec![
            can("unlock_others", "Unlock others", Icon::Unlock),
            show,
            brush.with_icon(Icon::Brush),
            can("unlock_here", "Only here", Icon::Pick),
            can("lock_others", "Lock others", Icon::Lock),
            can("unlock_near", "Neighbours", Icon::Unlock),
            lock,
            can("select", "Select", Icon::Select),
        ];
        let mut rows = vec![
            MenuRow::header(&paint.called()),
            row("mirror", "Mirror to the other side", Icon::Mirror),
            row("smooth", "Smooth", Icon::Smooth),
            row("prune", "Drop tiny weights", Icon::EraseShape),
            row("copy", "Copy weights", Icon::Copy),
        ];
        if let Some((from, _)) = &self.copied.skin {
            let label = format!("Paste the weights of {from}");
            rows.push(row("paste", &label, Icon::PasteOver));
        }
        rows.extend([
            row("unlock_all", "Unlock all", Icon::Unlock),
            row("remove", "Remove from the skin", Icon::Cross).red(),
        ]);
        MenuContent { items, rows }
    }

    /// The wheel of the shapes in hand.
    pub(super) fn shape_content(&self) -> MenuContent {
        let can = |id: &str, label: &str, icon: Icon, no: Option<String>| {
            let item = MenuItem::new(&format!("studio.shape.{id}"), label).with_icon(icon);
            match no {
                Some(why) => item.refusing(&why),
                None => item,
            }
        };
        let row = |id: &str, label: &str, icon: Icon| {
            MenuRow::new(&format!("studio.shape.{id}"), label).with_icon(icon)
        };
        let several = self.several();
        let held = self.sculpt().is_some_and(|s| s.held);
        let hold = if held { "Let go" } else { "Hold on" };
        let shape = self.shape().map(|of| &of.shape);
        let driven = shape.is_some_and(|shape| shape.driver.is_some());
        let no_way = || match (driven, &self.road.no) {
            (false, _) => Some("No pose drives this shape".to_string()),
            (_, Some(why)) => Some(format!("Its pose cannot be gone to: {why}")),
            _ => None,
        };
        let sides = self.names().iter().filter_map(|name| other_side(name));
        let sides: Vec<String> = sides.collect();
        let mirror = match (sides.as_slice(), self.names().len()) {
            ([], _) => "Mirror to the other side".into(),
            ([onto], 1) => format!("Mirror to {onto}"),
            (some, n) if some.len() == n => "Mirror all".into(),
            (some, n) => format!("Mirror {} of {n}", some.len()),
        };
        let no_side = sides.is_empty().then(|| {
            let whose = if several {
                "None of the names"
            } else {
                "Its name"
            };
            format!(
                "{whose} has {} side to mirror to",
                if several { "a" } else { "no" }
            )
        });
        let no_sample = match (several, self.road.new_sample()) {
            (true, _) => Some("An in-between goes into one shape".into()),
            (_, None) => Some("The shape has a sample here, or is not on".into()),
            _ => None,
        };
        let on = self.on_points();
        let paste = format!("Paste add{on}");
        let no_copy = || {
            let none = self.copied.shapes.is_empty();
            none.then(|| "Nothing is copied yet".into())
        };
        let combine = if several { "Combine all" } else { "Combine" };
        let items = vec![
            can("go", "Go to pose", Icon::GoToPose, no_way()),
            can("inbetween", "In-between here", Icon::InBetween, no_sample),
            can("paste_add", &paste, Icon::PasteAdd, no_copy()),
            can("mirror", &mirror, Icon::Mirror, no_side),
            can("neutral", "Neutral", Icon::Neutral, no_way()),
            MenuItem::new("studio.shape.hold", hold)
                .with_icon(Icon::HoldOn)
                .staying(),
            can("copy", "Copy", Icon::Copy, None),
            can("combine", combine, Icon::Combine, None),
        ];
        let off = self
            .sculpt()
            .is_some_and(|s| s.shapes().all(|of| !of.shape.on));
        let mut rows = vec![match off {
            true => row("on", "Turn on", Icon::Eye),
            false => row("off", "Turn off", Icon::Eye),
        }];
        rows.extend([
            row("scale", &format!("Scale offsets{on}"), Icon::Scale),
            row("prune", "Drop tiny offsets", Icon::EraseShape),
            row(
                "paste_over",
                &format!("Paste in place{on}"),
                Icon::PasteOver,
            ),
            row("duplicate", "Duplicate", Icon::Copy),
        ]);
        if !several {
            rows.push(row("rename", "Rename", Icon::Rename));
            rows.push(row("new", "New shape at this pose", Icon::NewShape));
        }
        rows.extend([
            row("clear", &format!("Clear offsets{on}"), Icon::EraseShape).red(),
            row("delete", "Delete", Icon::Cross).red(),
        ]);
        MenuContent { items, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_done_is_said_with_what_was_left_out() {
        let of = |names: &[&str]| -> Vec<(u64, String)> {
            let each = names.iter().enumerate();
            each.map(|(n, name)| (n as u64, name.to_string())).collect()
        };
        let one = Said {
            with: " to b_r".into(),
            ..Said::new("Mirrored", of(&["b_l"]))
        };
        assert_eq!(one.words("shapes", &[]), "Mirrored b_l to b_r");
        let mut some = Said::new("Mirrored", of(&["a", "b", "c", "c"]));
        assert_eq!(some.words("shapes", &[]), "Mirrored 3 shapes");
        let refused = [(1, "it is locked".to_string()), (2, String::new())];
        let said = some.words("shapes", &refused);
        assert_eq!(said, "Mirrored 2 shapes; b: it is locked");
        some.not = vec!["up has no other side".into()];
        let said = some.words("shapes", &refused);
        assert_eq!(
            said,
            "Mirrored 2 shapes; up has no other side, and 1 more were left out"
        );
    }
}
