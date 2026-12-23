//! A property under a hand, shown before it is written.
//!
//! Every editor that drags a value goes through here, so every value a hand
//! moves reaches the picture the same way: the rig that reads it has it as
//! an override and answers with a pose, and the renderer is handed the value
//! itself, a transform as the places of what it moves. The stage has none of
//! it until the hand lets go and the edit is left for the scene to take.

use crate::ToolContext;
use ovrig_core::{LiveValue, Session};
use ovrig_scene::Scene;
use ovrig_types::math;
use ovrig_types::{Matrix4, PathId, PropertyInfo, Result, Status};
use std::sync::Arc;

/// What an editor holds ahead of the stage.
#[derive(Debug, Default)]
pub struct Ahead {
    /// The prims a transform op in hand moves.
    carried: Option<Carried>,
    /// The attributes held, each with its prim and whether anything drawn
    /// reads it.
    held: Vec<(PathId, PathId, bool)>,
    /// An array in hand and the elements last moved in it.
    array: Option<(PathId, Arc<Vec<f64>>, Vec<u32>)>,
    stamp: u64,
}

/// What moves with a prim, and where it was before the hand came down.
#[derive(Debug)]
struct Carried {
    attribute: PathId,
    prim: PathId,
    /// From the world to the prim, as it was; `None` for a prim scaled to
    /// nothing, whose every place is asked of the scene.
    back: Option<Matrix4>,
    prims: Vec<(PathId, Matrix4)>,
}

/// A backend without interactive overrides still commits on release, and one
/// that cannot hold this value over the rig shows it in the picture all the
/// same.
pub(crate) fn tolerate(result: Result<()>) -> Result<()> {
    match result {
        Err(e) if matches!(e.status, Status::Unavailable | Status::InvalidArgument) => Ok(()),
        other => other,
    }
}

impl Ahead {
    /// Shows a value of numbers as a hand has it.
    pub fn numbers(
        &mut self,
        ctx: &mut ToolContext<'_>,
        property: &PropertyInfo,
        numbers: &[f64],
    ) -> Result<()> {
        let held = [(property.path, numbers.to_vec())];
        if property.name.starts_with("xformOp:") {
            self.carry(ctx.scene, ctx.session, property.path, &held);
        } else {
            let numbers = Arc::new(numbers.to_vec());
            self.hold(ctx.scene, ctx.session, property, numbers, Vec::new());
        }
        tolerate(ctx.scene.set_overrides(&held))
    }

    /// Shows a token, a text or an asset path as a hand has it. No rig
    /// reads one while it is dragged.
    pub fn texts(&mut self, ctx: &mut ToolContext<'_>, property: &PropertyInfo, texts: &[String]) {
        self.hold(
            ctx.scene,
            ctx.session,
            property,
            Arc::default(),
            texts.to_vec(),
        );
    }

    /// Shows an array as a hand has it: `all` of its numbers, with those of
    /// the elements in `moved` at `values`.
    pub fn array(
        &mut self,
        ctx: &mut ToolContext<'_>,
        property: &PropertyInfo,
        all: &[f64],
        moved: Vec<u32>,
        values: &[f64],
    ) {
        let stride = (values.len() / moved.len().max(1)).max(1);
        let same = self
            .array
            .take()
            .filter(|(attribute, kept, _)| *attribute == property.path && kept.len() == all.len());
        let (mut numbers, before) = match same {
            Some((_, kept, before)) => (kept, before),
            None => (Arc::new(all.to_vec()), Vec::new()),
        };
        // The session's copy goes first, so this one changes in place: only
        // what moves is copied, however long the array is.
        ctx.session
            .live
            .values
            .retain(|value| value.attribute != property.path);
        let to = Arc::make_mut(&mut numbers);
        let span = |i: u32| i as usize * stride..(i as usize + 1) * stride;
        for i in before {
            if let (Some(to), Some(from)) = (to.get_mut(span(i)), all.get(span(i))) {
                to.copy_from_slice(from);
            }
        }
        for (i, from) in moved.iter().zip(values.chunks(stride)) {
            if let Some(to) = to.get_mut(span(*i)).filter(|to| to.len() == from.len()) {
                to.copy_from_slice(from);
            }
        }
        self.hold(
            ctx.scene,
            ctx.session,
            property,
            numbers.clone(),
            Vec::new(),
        );
        self.array = Some((property.path, numbers, moved));
    }

    /// Whether the picture may change with a property: a rig's own values
    /// show in its pose, and what only an editor reads in nothing.
    fn drawn(
        &mut self,
        scene: &mut dyn Scene,
        property: &PropertyInfo,
    ) -> Option<(PathId, PathId, bool)> {
        if let Some(known) = self.held.iter().find(|(id, _, _)| *id == property.path) {
            return Some(*known);
        }
        let path = scene.path_text(property.path).ok()?;
        let prim = scene.path_id(path.split('.').next()?).ok()?;
        let of = scene.prim_info(prim).map(|info| info.type_name);
        let drawn = ovrig_viewport::draws(of.as_deref().unwrap_or(""), &property.name);
        self.held.push((property.path, prim, drawn));
        self.held.last().copied()
    }

    fn hold(
        &mut self,
        scene: &mut dyn Scene,
        session: &mut Session,
        property: &PropertyInfo,
        numbers: Arc<Vec<f64>>,
        texts: Vec<String>,
    ) {
        let Some((attribute, prim, true)) = self.drawn(scene, property) else {
            return;
        };
        let values = &mut session.live.values;
        let at = values.iter().position(|v| v.attribute == attribute);
        if at.is_some_and(|n| values[n].numbers == numbers && values[n].texts == texts) {
            return;
        }
        self.stamp += 1;
        let value = LiveValue {
            prim,
            attribute,
            name: property.name.clone(),
            type_name: property.type_name.clone(),
            numbers,
            texts,
            stamp: self.stamp,
        };
        match at {
            Some(n) => values[n] = value,
            None => values.push(value),
        }
    }

    /// Holds what is under a prim where a transform op in hand puts it. What
    /// that is and where it was is read once a drag, however much it is, so
    /// a sample of the hand costs the scene one question.
    fn carry(
        &mut self,
        scene: &mut dyn Scene,
        session: &mut Session,
        attribute: PathId,
        held: &[(PathId, Vec<f64>)],
    ) {
        let known = self
            .carried
            .as_ref()
            .is_some_and(|c| c.attribute == attribute);
        if !known {
            let Some(prim) = scene
                .path_text(attribute)
                .ok()
                .and_then(|path| scene.path_id(path.split('.').next()?).ok())
            else {
                return;
            };
            let prims = scene
                .placed_prims(prim)
                .into_iter()
                .filter_map(|p| Some((p, scene.prim_world(p, &[])?)))
                .collect();
            self.carried = Some(Carried {
                attribute,
                prim,
                back: scene.prim_world(prim, &[]).as_ref().and_then(math::inverse),
                prims,
            });
        }
        let Some(carried) = &self.carried else {
            return;
        };
        if carried.prims.is_empty() {
            return;
        }
        let by = carried.back.and_then(|back| {
            let now = scene.prim_world(carried.prim, held)?;
            Some(math::mul(&back, &now))
        });
        session.live.worlds = carried
            .prims
            .iter()
            .filter_map(|(prim, was)| {
                let now = match &by {
                    Some(by) => math::mul(was, by),
                    None => scene.prim_world(*prim, held)?,
                };
                Some((*prim, now))
            })
            .collect();
    }

    /// Whether anything is held.
    pub fn holds(&self) -> bool {
        self.carried.is_some() || !self.held.is_empty()
    }

    /// Lets go of what is held here: the stage has it by now, or never will.
    pub fn release(&mut self, session: &mut Session) {
        if self.carried.take().is_some() {
            session.live.worlds.clear();
        }
        session
            .live
            .values
            .retain(|v| !self.held.iter().any(|(id, _, _)| *id == v.attribute));
        self.held.clear();
        self.array = None;
    }

    /// Puts the picture back to the stage: nothing came of the drag.
    pub fn cancel(&mut self, ctx: &mut ToolContext<'_>) -> Result<()> {
        self.release(ctx.session);
        tolerate(ctx.scene.set_overrides(&[]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_scene::NullScene;
    use ovrig_types::{MeshTopology, ValueSource};
    use ovrig_viewport::ViewState;

    fn property(scene: &mut NullScene, path: &str, type_name: &str) -> PropertyInfo {
        PropertyInfo {
            path: scene.path_id(path).unwrap(),
            name: path.split_once('.').unwrap().1.into(),
            type_name: type_name.into(),
            value: String::new(),
            source: ValueSource::Default,
            relationship: false,
            custom: false,
            authored: true,
            links: 0,
            components: 1,
        }
    }

    struct Bench {
        scene: NullScene,
        session: Session,
        view: ViewState,
        leaf: PathId,
    }

    fn bench() -> Bench {
        let mut scene = NullScene::new();
        let triangle = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let topology = MeshTopology {
            counts: vec![3],
            indices: vec![0, 1, 2],
        };
        let leaf = scene.add_solid("/Set/Leaf", &triangle, topology);
        scene.declare_numbers("/Set/Leaf.xformOp:translate", "double3", vec![0.0; 3]);
        scene.declare_numbers("/Set/Leaf.primvars:wide", "float", vec![1.0]);
        let session = Session::new(scene.time_range());
        Bench {
            scene,
            session,
            view: ViewState::default(),
            leaf,
        }
    }

    impl Bench {
        fn ctx(&mut self) -> ToolContext<'_> {
            ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &self.view,
            }
        }
    }

    #[test]
    fn a_value_goes_to_the_picture_and_nothing_to_the_stage() {
        let mut b = bench();
        let writes = b.scene.authored();
        let wide = property(&mut b.scene, "/Set/Leaf.primvars:wide", "float");
        let mut ahead = Ahead::default();
        ahead.numbers(&mut b.ctx(), &wide, &[4.0]).unwrap();
        let held = &b.session.live.values[0];
        assert_eq!((held.prim, &held.numbers[..]), (b.leaf, &[4.0][..]));
        let stamp = held.stamp;
        // A hand that rests sends nothing; one that moves takes its place.
        ahead.numbers(&mut b.ctx(), &wide, &[4.0]).unwrap();
        assert_eq!(b.session.live.values[0].stamp, stamp);
        ahead.numbers(&mut b.ctx(), &wide, &[5.0]).unwrap();
        assert_eq!(b.session.live.values.len(), 1);
        assert_ne!(b.session.live.values[0].stamp, stamp);
        assert_eq!(b.scene.authored(), writes);
        assert!(b.session.outbox.is_empty());
        ahead.cancel(&mut b.ctx()).unwrap();
        assert!(b.session.live.values.is_empty() && !ahead.holds());
    }

    #[test]
    fn a_rigs_own_value_shows_in_its_pose_alone() {
        let mut b = bench();
        let tx = property(&mut b.scene, "/Rig/Arm_L/hand_ctl.avars:tx", "double");
        let mut ahead = Ahead::default();
        ahead.numbers(&mut b.ctx(), &tx, &[2.0]).unwrap();
        assert!(b.session.live.values.is_empty());
        assert_eq!(b.scene.attribute_value(tx.path), Some(vec![2.0]));
    }

    #[test]
    fn a_transform_carries_what_is_under_it() {
        let mut b = bench();
        let place = property(&mut b.scene, "/Set/Leaf.xformOp:translate", "double3");
        let mut ahead = Ahead::default();
        for x in [1.0, 2.0] {
            ahead.numbers(&mut b.ctx(), &place, &[x, 0.0, 0.0]).unwrap();
            assert_eq!(
                b.session.live.worlds,
                [(b.leaf, math::translate([x, 0.0, 0.0]))]
            );
        }
        assert!(b.session.live.values.is_empty(), "a place, not a value");
        ahead.release(&mut b.session);
        assert!(b.session.live.worlds.is_empty());
    }

    #[test]
    fn one_editor_lets_go_of_its_own_only() {
        let mut b = bench();
        let wide = property(&mut b.scene, "/Set/Leaf.primvars:wide", "float");
        let (mut one, mut other) = (Ahead::default(), Ahead::default());
        one.numbers(&mut b.ctx(), &wide, &[4.0]).unwrap();
        other.release(&mut b.session);
        assert_eq!(b.session.live.values.len(), 1);
    }

    #[test]
    fn an_array_follows_the_elements_that_moved_and_moved_back() {
        let mut b = bench();
        b.scene
            .declare_numbers("/Set/Leaf.primvars:warm", "float[]", vec![0.0; 6]);
        let warm = property(&mut b.scene, "/Set/Leaf.primvars:warm", "float[]");
        let mut ahead = Ahead::default();
        let still = vec![0.0; 6];
        ahead.array(&mut b.ctx(), &warm, &still, vec![1, 2], &[1.0, 2.0]);
        let now = |b: &Bench| b.session.live.values[0].numbers.to_vec();
        assert_eq!(now(&b), [0.0, 1.0, 2.0, 0.0, 0.0, 0.0]);
        ahead.array(&mut b.ctx(), &warm, &still, vec![2, 4], &[3.0, 7.0]);
        assert_eq!(now(&b), [0.0, 0.0, 3.0, 0.0, 7.0, 0.0], "1 is back");
        assert_eq!(b.session.live.values.len(), 1);
    }
}
