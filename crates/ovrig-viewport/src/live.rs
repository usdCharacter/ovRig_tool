//! What is ahead of the stage, and edits that reach a renderer without a
//! reload.
//!
//! While a hand moves a mesh's points, a transform or any other value, the
//! tool holds the result on the session ([`Session::live`]) and authors
//! nothing. Each frame the viewport hands the renderer what changed since the
//! last: a mesh's points in its own space, where a prim now is, an
//! attribute's value. When the hand lets go the renderer is given what the
//! stage says, which is the same picture after a commit and the old one after
//! a cancel.
//!
//! The same calls carry an authored edit of a property to a renderer that
//! reads the stage with a USD of its own (ovrtx), and undo of one: such a
//! renderer is told of nothing but a change of structure, and a reload
//! flattens the whole stage. A value the renderer cannot take that way does
//! come with a reload.
//!
//! A renderer with no stage at all ([`Renderer::takes_solids`]) is handed
//! every drawn mesh the same way, the one a weight field is over
//! ([`Session::heat`]) in the field's colours.

use crate::pictures::Pictures;
use crate::Posed;
use ovrig_core::{Heat, Live, LivePoints, LiveValue, Session};
use ovrig_render::{Eye, Map, Paint, Renderer, Skin, Solid, ValueWrite};
use ovrig_scene::Scene;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{
    Change, ChangeKind, EyeShape, MapSource, Material, Matrix4, PathId, PosePacket, Primvar,
    Result, IDENTITY,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A drawn mesh as a renderer without a stage has it.
#[derive(Clone, Debug)]
struct Kept {
    mesh: PathId,
    /// Where the stage has it, points in the world, in the colours of its
    /// materials.
    solid: Solid,
    world: Matrix4,
    bound: Bound,
}

/// What the materials bound to a mesh say, for its skin.
#[derive(Clone, Debug, Default)]
struct Bound {
    materials: Vec<Material>,
    /// The material of each face, or none if one has them all.
    faces: Arc<Vec<u32>>,
    /// Its texture coordinates may be others at another time.
    st_varies: bool,
}

impl Bound {
    /// The mesh's coordinates the pictures are read by. A mesh is given one
    /// set: a material's inputs share it, and so do its parts' in all but
    /// rare cases.
    fn st(&self) -> Option<&str> {
        let map = self.materials.iter().flat_map(maps).flatten().next();
        map.map(|map| map.st.as_str())
    }

    /// Whether they may be others at another time.
    fn varies(&self) -> bool {
        self.st_varies || self.materials.iter().any(|m| m.varies)
    }
}

/// What was last handed over.
#[derive(Debug, Default)]
pub(crate) struct LiveScene {
    points: Option<(PathId, u64)>,
    worlds: Vec<(PathId, Matrix4)>,
    /// The attributes held over the stage, without their numbers.
    values: Vec<LiveValue>,
    kept: Vec<Kept>,
    /// The field the kept meshes were last handed over with.
    heat: Option<(PathId, u64)>,
    /// The writes and the time the kept meshes were read for.
    read: Option<(u64, u64)>,
    /// A material or what one is bound to has changed since.
    rebound: bool,
    /// The time the kept meshes' materials were read for.
    looked: f64,
    /// Whether they were last handed over in their materials' colours.
    materials: bool,
    /// What the rigs last said of the eyes on their meshes.
    gazes: HashMap<PathId, Gaze>,
    /// The materials' pictures, read as they are first asked for.
    pictures: Pictures,
}

/// Where a rig has an eye, and what it does to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Gaze {
    /// The eye's own space in the world: `eyeProjector`, zero for a rig that
    /// has none, which leaves the eye to the mesh's own place.
    world: [f32; 16],
    /// `eyeDials`, eight of them, 0 for as the material is: the pupil's width
    /// and height, the iris's, where the pupil is in the iris, and the size
    /// of the pupil and of the iris.
    dials: [f32; 8],
}

impl Gaze {
    /// The eye a mesh placed at `mesh` is drawn as.
    fn eye(&self, shape: &EyeShape, mesh: &Matrix4) -> Option<Eye> {
        let rigged = self.world[..3].iter().any(|v| *v != 0.0);
        let world: Matrix4 = match rigged {
            true => self.world.map(f64::from),
            false => *mesh,
        };
        let back = math::inverse(&world)?;
        let [pw, ph, iw, ih, px, py, pupil, iris] = self.dials;
        let sized = |size: [f32; 2], by: [f32; 2], all: f32| {
            [0, 1].map(|k| size[k] * (1.0 + by[k]) * (1.0 + all))
        };
        Some(Eye {
            from_world: [0, 1, 2].map(|k| [0, 4, 8, 12].map(|row| back[row + k] as f32)),
            iris: sized(shape.iris, [iw, ih], iris),
            pupil: sized(shape.pupil, [pw, ph], pupil),
            pupil_at: [px, py],
        })
    }
}

/// What an edit of a property does to what is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edited {
    /// Moves a prim's points.
    Points,
    /// Places the prim and what is under it.
    Place,
    /// Sets one attribute.
    Value,
}

/// A property edit's path as the prim it is on, the property and what it
/// does; `None` for an edit of a prim itself. What only a tool or a person
/// reads (a node's place on a graph) draws nothing.
fn edited(path: &str) -> Option<(&str, &str, Edited)> {
    let (prim, name) = path.split_once('.')?;
    let what = match name {
        "points" => Edited::Points,
        "xformOpOrder" => Edited::Place,
        _ if name.starts_with("xformOp:") => Edited::Place,
        _ => Edited::Value,
    };
    Some((prim, name, what))
}

/// Whether nothing drawn reads a property of this name.
fn undrawn(name: &str) -> bool {
    ["ui:", "userProperties:", "avars:", "rigExec:", "guide:"]
        .iter()
        .any(|space| name.starts_with(space))
}

/// Whether the renderer may draw a prim of this type by a property of this
/// name. What a rig is made of is drawn by nothing: it shows in the poses.
pub fn draws(type_name: &str, property: &str) -> bool {
    !type_name.starts_with("RigExec") && !undrawn(property)
}

/// Whether a renderer with a stage of its own has to be handed the whole of
/// it again for a change: prims came or went, or the layers changed. An
/// attribute's first opinion in a layer is a change of structure to USD, but
/// not to what is drawn: [`LiveScene::follow`] carries it.
pub fn reshapes(scene: &dyn Scene, change: &Change) -> bool {
    match change.kind {
        ChangeKind::Layers => true,
        ChangeKind::Structure => scene
            .path_text(change.prim)
            .map_or(true, |path| edited(&path).is_none()),
        _ => false,
    }
}

/// Whether a change may give a mesh other materials, or a material another
/// look. A rig's prims and a blend shape's have none.
fn rebinds(scene: &mut dyn Scene, change: &Change) -> bool {
    let of = |scene: &mut dyn Scene, prim: &str| {
        let id = scene.path_id(prim).ok()?;
        let info = scene.prim_info(id);
        info.map(|info| info.type_name)
    };
    match change.kind {
        ChangeKind::Layers => return true,
        ChangeKind::Rig => return false,
        ChangeKind::Values | ChangeKind::Structure => {}
    }
    let Ok(path) = scene.path_text(change.prim) else {
        return change.kind == ChangeKind::Structure;
    };
    let Some((prim, name)) = path.split_once('.') else {
        return change.kind == ChangeKind::Structure
            && !of(scene, &path).is_some_and(|ty| ty.starts_with("RigExec") || ty == "BlendShape");
    };
    let starts = |spaces: &[&str]| spaces.iter().any(|space| name.starts_with(space));
    if starts(&["material:binding", "collection:"]) {
        return true;
    }
    match name {
        "indices" | "elementType" | "familyName" => {
            of(scene, prim).is_none_or(|ty| ty == "GeomSubset")
        }
        // A rig's operators have inputs too.
        _ if starts(&["inputs:", "outputs:", "info:", "colorSpace:"]) => of(scene, prim)
            .is_none_or(|ty| ["Material", "Shader", "NodeGraph"].contains(&ty.as_str())),
        _ => false,
    }
}

/// The field to draw on a mesh in place of its own colours. One of a colour
/// a face has no such picture.
fn field(session: &Session) -> Option<&Heat> {
    (session.heat.as_ref()).filter(|heat| heat.workspace == session.workspace && !heat.per_face)
}

impl LiveScene {
    fn bind(
        scene: &dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        prim: PathId,
    ) -> Result<()> {
        if bound.insert(prim) {
            let path = scene.path_text(prim)?;
            renderer.bind_paths(&[(prim, path)])?;
        }
        Ok(())
    }

    /// Hands the renderer what the session holds ahead of the stage, and
    /// what the stage has once it is let go. `fresh` says a new pose came
    /// this frame, which moves a rig's meshes; `posed` are those meshes as
    /// their rigs have them.
    pub(crate) fn update(
        &mut self,
        scene: &mut dyn Scene,
        session: &Session,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        posed: &Posed,
        fresh: bool,
    ) {
        let live = &session.live;
        let solids = renderer.takes_solids();
        let values = self.hold_values(scene, live, renderer, bound);
        let shapes = if solids {
            let changed = matches!(values, Ok(true));
            self.solids(scene, session, renderer, fresh, changed)
        } else {
            self.writes(scene, live, renderer, bound, posed)
        };
        if let Err(error) = values.and(shapes) {
            eprintln!("ovrig: the renderer did not take an edit under way: {error}");
        }
    }

    /// The values held over the stage. Returns whether any changed.
    fn hold_values(
        &mut self,
        scene: &mut dyn Scene,
        live: &Live,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
    ) -> Result<bool> {
        let same = |a: &LiveValue, b: &LiveValue| a.attribute == b.attribute && a.stamp == b.stamp;
        if live.values.len() == self.values.len()
            && live
                .values
                .iter()
                .zip(&self.values)
                .all(|(a, b)| same(a, b))
        {
            return Ok(false);
        }
        let now = live
            .values
            .iter()
            .map(|value| LiveValue {
                // What is kept is to tell it by, not to show again.
                numbers: Arc::default(),
                texts: Vec::new(),
                ..value.clone()
            })
            .collect();
        let before = std::mem::replace(&mut self.values, now);
        let fresh: Vec<&LiveValue> = live
            .values
            .iter()
            .filter(|value| !before.iter().any(|old| same(old, value)))
            .collect();
        for value in &fresh {
            Self::bind(scene, renderer, bound, value.prim)?;
        }
        if !fresh.is_empty() {
            let writes: Vec<ValueWrite<'_>> = fresh.iter().map(|value| written(value)).collect();
            renderer.write_values(&writes)?;
        }
        let gone: Vec<&LiveValue> = before
            .iter()
            .filter(|old| !live.values.iter().any(|v| v.attribute == old.attribute))
            .collect();
        if renderer.reads_own_stage() {
            for value in gone {
                Self::show_value(scene, renderer, value.clone())?;
            }
        } else if !gone.is_empty() {
            let let_go: Vec<(PathId, &str)> =
                gone.iter().map(|v| (v.prim, v.name.as_str())).collect();
            renderer.release_values(&let_go)?;
        }
        Ok(true)
    }

    /// Writes an attribute as the stage has it. Returns whether the renderer
    /// shows it.
    fn show_value(
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        value: LiveValue,
    ) -> Result<bool> {
        let texts = scene.value_texts(value.attribute).unwrap_or_default();
        let numbers = if texts.is_empty() {
            scene.attribute_value(value.attribute)
        } else {
            None
        };
        if texts.is_empty() && numbers.is_none() {
            return Ok(false);
        }
        let value = LiveValue {
            numbers: Arc::new(numbers.unwrap_or_default()),
            texts,
            ..value
        };
        let shown = renderer.write_values(&[written(&value)])?;
        Ok(shown.first() == Some(&true))
    }

    fn writes(
        &mut self,
        scene: &mut dyn Scene,
        live: &Live,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        posed: &Posed,
    ) -> Result<()> {
        let now = live.points.as_ref().map(|p| (p.mesh, p.stamp));
        if now != self.points {
            let before = std::mem::replace(&mut self.points, now);
            if let Some((mesh, _)) = before.filter(|(m, _)| Some(*m) != now.map(|n| n.0)) {
                Self::settle(scene, renderer, bound, mesh, posed)?;
            }
            if let Some(held) = &live.points {
                Self::bind(scene, renderer, bound, held.mesh)?;
                Self::carry(renderer, held, before)?;
            }
        }
        if live.worlds != self.worlds {
            let before = std::mem::replace(&mut self.worlds, live.worlds.clone());
            for (prim, _) in &before {
                if !live.worlds.iter().any(|(p, _)| p == prim) {
                    Self::replace(scene, renderer, bound, *prim)?;
                }
            }
            for (prim, _) in &live.worlds {
                Self::bind(scene, renderer, bound, *prim)?;
            }
            if !live.worlds.is_empty() {
                renderer.write_xforms(&live.worlds)?;
            }
        }
        Ok(())
    }

    /// Hands over the points a hand has, or the ones it has moved since
    /// `before`, the mesh and the stamp last handed over.
    fn carry(
        renderer: &mut dyn Renderer,
        held: &LivePoints,
        before: Option<(PathId, u64)>,
    ) -> Result<()> {
        let seen = before.filter(|(mesh, _)| *mesh == held.mesh);
        match seen.and_then(|(_, stamp)| held.touched.since(stamp, held.stamp)) {
            Some(moved) => renderer.write_points_at(held.mesh, &held.points, moved),
            None => renderer.write_points(&[(held.mesh, held.points.as_slice())]),
        }
    }

    /// Moves the points a hand has moved since the last frame in a renderer
    /// that is handed its meshes, if nothing else about those has changed.
    /// Returns whether it did.
    fn bend(&mut self, live: &Live, renderer: &mut dyn Renderer) -> Result<bool> {
        let (Some(held), Some((mesh, stamp))) = (&live.points, self.points) else {
            return Ok(false);
        };
        let Some(moved) = held
            .touched
            .since(stamp, held.stamp)
            .filter(|_| mesh == held.mesh)
        else {
            return Ok(false);
        };
        // A mesh that is itself being placed is somewhere else.
        let placed = live.worlds.iter().any(|(prim, _)| *prim == mesh);
        let Some(index) = self.kept.iter().position(|k| k.mesh == mesh && !placed) else {
            return Ok(false);
        };
        let world = self.kept[index].world;
        let to: Vec<[f32; 3]> = moved
            .iter()
            .map(|i| {
                let at = *i as usize * 3;
                let p = [held.points[at], held.points[at + 1], held.points[at + 2]];
                math::transform_point(&world, p.map(f64::from)).map(|v| v as f32)
            })
            .collect();
        let bent = renderer.bend_solid(index, moved, &to)?;
        if bent {
            self.points = Some((mesh, held.stamp));
        }
        Ok(bent)
    }

    /// Colours the points whose field has changed since the last frame in a
    /// renderer that is handed its meshes, if it is still over the same mesh.
    /// Returns whether it did.
    fn tint(&mut self, heat: Option<&Heat>, renderer: &mut dyn Renderer) -> Result<bool> {
        let (Some(heat), Some((mesh, stamp))) = (heat, self.heat) else {
            return Ok(false);
        };
        let index = self.kept.iter().position(|k| k.mesh == mesh);
        let (Some(index), Some(changed)) = (
            index.filter(|_| mesh == heat.mesh),
            heat.touched.since(stamp, heat.stamp),
        ) else {
            return Ok(false);
        };
        let colours = heat.colors.as_chunks::<3>().0;
        let to: Option<Vec<[f32; 3]>> = changed
            .iter()
            .map(|i| colours.get(*i as usize).copied())
            .collect();
        let tinted = match to {
            Some(to) => renderer.tint_solid(index, changed, &to)?,
            None => false,
        };
        if tinted {
            self.heat = Some((mesh, heat.stamp));
        }
        Ok(tinted)
    }

    /// What of [`LiveScene::update`] needs no scene: more points moved or
    /// coloured on a mesh the renderer already has from a hand. Anything
    /// else waits for the scene to be back.
    pub(crate) fn still(&mut self, session: &Session, renderer: &mut dyn Renderer) -> Result<()> {
        let live = &session.live;
        let handed = renderer.takes_solids() && self.read.is_some();
        let pictured = handed && self.repaint();
        if handed && (pictured || session.materials != self.materials) {
            return self.hand_over(session, renderer);
        }
        if renderer.takes_solids() {
            self.tint(field(session), renderer)?;
        }
        let Some(held) = &live.points else {
            return Ok(());
        };
        let before = self.points;
        if before.map(|(mesh, _)| mesh) != Some(held.mesh)
            || before.map(|b| b.1) == Some(held.stamp)
        {
            return Ok(());
        }
        if renderer.takes_solids() {
            return self.bend(live, renderer).map(|_| ());
        }
        Self::carry(renderer, held, before)?;
        self.points = Some((held.mesh, held.stamp));
        Ok(())
    }

    /// Gives the renderer a prim's points as the stage has them, or as its
    /// rig does.
    fn settle(
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        prim: PathId,
        posed: &Posed,
    ) -> Result<()> {
        Self::bind(scene, renderer, bound, prim)?;
        if let Some(points) = posed.get(&prim) {
            return renderer.write_points(&[(prim, points.as_slice())]);
        }
        let path = scene.path_text(prim)?;
        let points = scene.path_id(&format!("{path}.points"))?;
        if let Some(xyz) = scene.value_triples(points) {
            renderer.write_points(&[(prim, xyz.as_slice())])?;
        }
        Ok(())
    }

    /// Puts a prim where the stage has it.
    fn replace(
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        prim: PathId,
    ) -> Result<()> {
        Self::bind(scene, renderer, bound, prim)?;
        if let Some(world) = scene.prim_world(prim, &[]) {
            renderer.write_xforms(&[(prim, world)])?;
        }
        Ok(())
    }

    /// Carries authored edits of properties to a renderer: all of them to
    /// one that reads a stage of its own, and to one that shares the app's
    /// the points and places it was handed before, which stand over what it
    /// reads. `posed` are the meshes a rig moves, which come with the poses.
    /// Returns whether the renderer has to be handed the stage for the rest.
    pub(crate) fn follow(
        &mut self,
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        changes: &[Change],
        posed: &Posed,
    ) -> bool {
        let mut shaped: BTreeSet<String> = BTreeSet::new();
        let mut placed: BTreeSet<String> = BTreeSet::new();
        let mut valued: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for change in changes.iter().filter(|c| c.kind != ChangeKind::Layers) {
            let Ok(path) = scene.path_text(change.prim) else {
                continue;
            };
            match edited(&path) {
                Some((prim, _, Edited::Place)) => {
                    placed.insert(prim.to_string());
                }
                Some((prim, _, Edited::Points)) => {
                    shaped.insert(prim.to_string());
                }
                Some((prim, name, Edited::Value)) => {
                    valued
                        .entry(prim.to_string())
                        .or_default()
                        .insert(name.to_string());
                }
                _ => {}
            };
        }
        let mut done = || -> Result<bool> {
            let mut moved: BTreeSet<PathId> = BTreeSet::new();
            for prim in &placed {
                let prim = scene.path_id(prim)?;
                moved.extend(scene.placed_prims(prim));
            }
            for prim in moved {
                Self::replace(scene, renderer, bound, prim)?;
            }
            for prim in &shaped {
                let prim = scene.path_id(prim)?;
                if !posed.contains_key(&prim) {
                    Self::settle(scene, renderer, bound, prim, posed)?;
                }
            }
            if !renderer.reads_own_stage() {
                return Ok(false);
            }
            let mut left = false;
            for (path, names) in &valued {
                let prim = scene.path_id(path)?;
                let Some(info) = scene.prim_info(prim) else {
                    continue;
                };
                let names: Vec<&String> = names
                    .iter()
                    .filter(|name| draws(&info.type_name, name))
                    .collect();
                if names.is_empty() {
                    continue;
                }
                Self::bind(scene, renderer, bound, prim)?;
                let properties = scene.properties(prim);
                for name in names {
                    // A relationship, or an attribute an edit took away.
                    let Some(property) = properties
                        .iter()
                        .find(|p| p.name == *name && !p.relationship)
                    else {
                        left = true;
                        continue;
                    };
                    let value = LiveValue {
                        prim,
                        attribute: property.path,
                        name: name.clone(),
                        type_name: property.type_name.clone(),
                        numbers: Arc::default(),
                        texts: Vec::new(),
                        stamp: 0,
                    };
                    left |= !Self::show_value(scene, renderer, value)?;
                }
            }
            Ok(left)
        };
        done().unwrap_or_else(|error| {
            eprintln!("ovrig: the renderer did not take an edit: {error}");
            false
        })
    }

    /// Reads the drawn meshes when the stage, the time or the pose moved,
    /// and hands them over with what is held ahead of them.
    fn solids(
        &mut self,
        scene: &mut dyn Scene,
        session: &Session,
        renderer: &mut dyn Renderer,
        fresh: bool,
        valued: bool,
    ) -> Result<()> {
        let (live, heat) = (&session.live, field(session));
        let now = (scene.authored(), 0);
        let read = fresh || self.rebound || self.read != Some(now);
        if read {
            self.read = Some(now);
            self.read_meshes(scene, session.time());
        }
        let pictured = self.repaint();
        let points = live.points.as_ref().map(|p| (p.mesh, p.stamp));
        let hot = heat.map(|h| (h.mesh, h.stamp));
        if !read
            && !valued
            && !pictured
            && session.materials == self.materials
            && live.worlds == self.worlds
            && (points == self.points || self.bend(live, renderer)?)
            && (hot == self.heat || self.tint(heat, renderer)?)
        {
            return Ok(());
        }
        self.hand_over(session, renderer)
    }

    /// Notes what a pose says of the eyes. Returns whether that is news.
    pub(crate) fn gaze(&mut self, primvars: &[Primvar]) -> bool {
        let mut other = false;
        for primvar in primvars {
            let gaze = match primvar.name.as_str() {
                "eyeProjector" | "eyeDials" => self.gazes.entry(primvar.prim).or_default(),
                _ => continue,
            };
            let before = *gaze;
            match (primvar.name.as_str(), &primvar.values[..]) {
                ("eyeProjector", values) if values.len() == 16 => {
                    gaze.world.copy_from_slice(values);
                }
                ("eyeDials", [first @ .., _, _, _, _, _, _, _, _]) if first.len() == 8 => {
                    gaze.dials.copy_from_slice(first);
                }
                _ => {}
            }
            other |= *gaze != before;
        }
        other
    }

    /// Moves the kept meshes to a pose the scene made while it is still
    /// away, for a renderer that is handed them.
    pub(crate) fn posed(
        &mut self,
        pose: &PosePacket,
        session: &Session,
        renderer: &mut dyn Renderer,
    ) -> Result<()> {
        if !renderer.takes_solids() {
            return Ok(());
        }
        let mut other = self.gaze(&pose.primvars);
        for kept in &mut self.kept {
            let world = pose.xforms.iter().find(|(id, _)| *id == kept.mesh);
            let world = world.map_or(kept.world, |(_, world)| *world);
            let Some((_, points)) = pose.points.iter().find(|(id, _)| *id == kept.mesh) else {
                continue;
            };
            let points = moved(points, &world);
            // Points of another number come with faces only the scene has.
            if points.len() == kept.solid.points.len() && *kept.solid.points != points {
                kept.solid.points = Arc::new(points);
                kept.world = world;
                other = true;
            }
        }
        match other {
            true => self.hand_over(session, renderer),
            false => Ok(()),
        }
    }

    /// Hands the kept meshes over with what is held ahead of them.
    fn hand_over(&mut self, session: &Session, renderer: &mut dyn Renderer) -> Result<()> {
        let (live, heat) = (&session.live, field(session));
        self.heat = heat.map(|h| (h.mesh, h.stamp));
        self.points = live.points.as_ref().map(|p| (p.mesh, p.stamp));
        self.worlds.clone_from(&live.worlds);
        self.materials = session.materials;
        let shown: Vec<Solid> = self
            .kept
            .iter()
            .map(|kept| {
                let mut solid = kept.solid.clone();
                if let Some(held) = live.points.as_ref().filter(|p| p.mesh == kept.mesh) {
                    solid.points = Arc::new(moved(&held.points, &kept.world));
                }
                if let Some((_, world)) = live.worlds.iter().find(|(m, _)| *m == kept.mesh) {
                    if let Some(back) = math::inverse(&kept.world) {
                        solid.points = Arc::new(moved(&solid.points, &math::mul(&back, world)));
                    }
                }
                let colour = live
                    .values
                    .iter()
                    .find(|v| v.prim == kept.mesh && v.name == "primvars:displayColor");
                if let Some(colour) = colour {
                    solid.colours = Arc::new(colours(&colour.numbers, &solid.points));
                }
                if let Some(heat) =
                    heat.filter(|h| h.mesh == kept.mesh && h.colors.len() == solid.points.len())
                {
                    solid.colours = Arc::new(heat.colors.as_chunks::<3>().0.to_vec());
                    solid.skin = None;
                }
                if !session.materials {
                    solid.skin = None;
                }
                if let Some(skin) = &mut solid.skin {
                    hold(skin, &kept.bound.materials, &live.values);
                    let shape = kept.bound.materials.iter().find_map(|m| m.eye);
                    let gaze = self.gazes.get(&kept.mesh).copied().unwrap_or_default();
                    let world = live.worlds.iter().find(|(m, _)| *m == kept.mesh);
                    let world = world.map_or(&kept.world, |(_, world)| world);
                    solid.eye = shape.and_then(|shape| gaze.eye(&shape, world));
                }
                solid
            })
            .collect();
        renderer.set_solids(&shown)
    }

    /// Notes edits that the meshes' materials are to be read again for.
    pub(crate) fn rebind(&mut self, scene: &mut dyn Scene, changes: &[Change]) {
        self.rebound |=
            (changes.iter()).any(|change| rebinds(scene, change) || self.lays_out(scene, change));
    }

    /// Whether a change may give a mesh other texture coordinates.
    fn lays_out(&self, scene: &dyn Scene, change: &Change) -> bool {
        let Ok(path) = scene.path_text(change.prim) else {
            return false;
        };
        let name = path.split_once(".primvars:").map(|(_, name)| name);
        let name = name.map(|name| name.strip_suffix(":indices").unwrap_or(name));
        name.is_some() && self.kept.iter().any(|kept| kept.bound.st() == name)
    }

    /// Puts the pictures that have been read since the last frame on the kept
    /// meshes. Returns whether any have.
    fn repaint(&mut self) -> bool {
        if !self.pictures.arrived() {
            return false;
        }
        for kept in &mut self.kept {
            let Some(skin) = &mut kept.solid.skin else {
                continue;
            };
            let paints = paints(&kept.bound.materials, &self.pictures);
            if skin.materials != paints {
                Arc::make_mut(skin).materials = paints;
            }
        }
        true
    }

    /// Reads the drawn meshes. Their materials are read once, and again when
    /// one has changed or the time has and theirs may go by it.
    fn read_meshes(&mut self, scene: &mut dyn Scene, time: f64) {
        let before = std::mem::take(&mut self.kept);
        let rebound = std::mem::take(&mut self.rebound);
        let later = std::mem::replace(&mut self.looked, time) != time;
        for mesh in scene.drawn_meshes() {
            let Ok(path) = scene.path_text(mesh) else {
                continue;
            };
            let points: Vec<f32> = scene.mesh_points(mesh).into_iter().flatten().collect();
            if points.is_empty() {
                continue;
            }
            let old = before.iter().find(|k| k.mesh == mesh);
            // The faces are a mesh's own for as long as it has as many
            // points: an edit of its topology adds or drops some.
            let triangles = match old.filter(|k| k.solid.points.len() == points.len()) {
                Some(kept) => kept.solid.triangles.clone(),
                None => match scene.mesh_topology(mesh) {
                    Some(topology) => Arc::new(triangles(&topology.counts, &topology.indices)),
                    None => continue,
                },
            };
            let colours = scene
                .path_id(&format!("{path}.primvars:displayColor"))
                .ok()
                .and_then(|id| scene.value_triples(id))
                .map(|c| colours(&c, &points))
                .unwrap_or_default();
            let same = old.filter(|k| {
                !rebound
                    && Arc::ptr_eq(&k.solid.triangles, &triangles)
                    && !(later && k.bound.varies())
            });
            let (bound, skin) = match same {
                Some(k) => (k.bound.clone(), k.solid.skin.clone()),
                None => {
                    let old =
                        old.map(|k| (k, !rebound && Arc::ptr_eq(&k.solid.triangles, &triangles)));
                    skin(scene, mesh, triangles.len(), old, &mut self.pictures)
                }
            };
            // The same points stay the same allocation, so the renderer
            // keeps their normals.
            let points = match old.filter(|k| *k.solid.points == points) {
                Some(kept) => kept.solid.points.clone(),
                None => Arc::new(points),
            };
            self.kept.push(Kept {
                mesh,
                solid: Solid {
                    points,
                    triangles,
                    colours: Arc::new(colours),
                    skin,
                    eye: None,
                },
                world: scene.prim_world(mesh, &[]).unwrap_or(IDENTITY),
                bound,
            });
        }
    }
}

/// What is bound to a mesh, and what is drawn of it on its triangles. What
/// has not changed since `old` stays the same allocation, for the renderer to
/// see that it has it. With `old` comes whether only the time has moved: a
/// keyed colour costs no frame of play the mesh's faces and coordinates.
fn skin(
    scene: &mut dyn Scene,
    mesh: PathId,
    triangles: usize,
    old: Option<(&Kept, bool)>,
    pictures: &mut Pictures,
) -> (Bound, Option<Arc<Skin>>) {
    let read = scene.mesh_materials(mesh);
    if read.materials.is_empty() {
        return Default::default();
    }
    for map in read.materials.iter().flat_map(maps).flatten() {
        pictures.ask(scene, &map.picture);
    }
    let mut bound = Bound {
        materials: read.materials,
        faces: Arc::new(read.faces),
        st_varies: false,
    };
    let materials = paints(&bound.materials, pictures);
    if let Some((
        Kept {
            bound: was, solid, ..
        },
        true,
    )) = old
    {
        let same = !was.st_varies && was.faces == bound.faces && was.st() == bound.st();
        if let Some(skin) = solid.skin.as_ref().filter(|_| same) {
            bound.faces = was.faces.clone();
            let skin = match skin.materials == materials {
                true => skin.clone(),
                false => Arc::new(Skin {
                    materials,
                    of: skin.of.clone(),
                    st: skin.st.clone(),
                }),
            };
            return (bound, Some(skin));
        }
    }
    let corners;
    (corners, bound.st_varies) =
        (bound.st()).map_or_else(Default::default, |name| scene.mesh_st(mesh, name));
    let mut of: Vec<u32> = Vec::new();
    let mut counts = Vec::new();
    if !bound.faces.is_empty() || !corners.is_empty() {
        counts = scene.mesh_topology(mesh).map_or(Vec::new(), |t| t.counts);
    }
    let st = on_triangles(&counts, &corners);
    if !bound.faces.is_empty() {
        of.reserve(triangles);
        for (count, material) in counts.iter().zip(&*bound.faces) {
            let fan = (*count as usize).saturating_sub(2);
            of.extend(std::iter::repeat_n(*material, fan));
        }
    }
    let old = old.and_then(|(kept, _)| kept.solid.skin.as_ref());
    let skin = match old.filter(|old| *old.of == of) {
        Some(old) if old.materials == materials && *old.st == st => old.clone(),
        same => Arc::new(Skin {
            materials,
            of: same.map_or_else(|| Arc::new(of), |old| old.of.clone()),
            st: Arc::new(st),
        }),
    };
    (bound, Some(skin))
}

/// The pictures a material's inputs come from.
fn maps(material: &Material) -> [Option<&MapSource>; 4] {
    [
        material.colour_map.as_ref(),
        material.opacity_map.as_ref(),
        material.roughness_map.as_ref(),
        material.metallic_map.as_ref(),
    ]
}

/// What is drawn of some materials, with the pictures that have been read.
fn paints(materials: &[Material], pictures: &Pictures) -> Vec<Paint> {
    let first = materials.iter().flat_map(maps).flatten().next();
    let paint = |material: &Material| {
        let [colour_map, opacity_map, roughness_map, metallic_map] = maps(material).map(|how| {
            let how = how.filter(|how| first.is_some_and(|first| first.st == how.st))?;
            Some(Map {
                picture: pictures.get(&how.picture)?,
                how: how.clone(),
            })
        });
        Paint {
            colour: material.colour,
            opacity: material.opacity,
            eye: material.eye.is_some(),
            threshold: material.threshold,
            roughness: material.roughness,
            metallic: material.metallic,
            colour_map,
            opacity_map,
            roughness_map,
            metallic_map,
        }
    };
    materials.iter().map(paint).collect()
}

/// The coordinates at the corners of a mesh's triangles ([`triangles`]), from
/// those at the corners of its faces. None when they are too few.
fn on_triangles(counts: &[u32], corners: &[[f32; 2]]) -> Vec<[[f32; 2]; 3]> {
    let mut out = Vec::with_capacity(corners.len());
    let mut at = 0;
    for count in counts {
        let count = *count as usize;
        let Some(face) = corners.get(at..at + count) else {
            return Vec::new();
        };
        out.extend((2..count).map(|k| [face[0], face[k - 1], face[k]]));
        at += count;
    }
    out
}

/// Puts the colours and opacities held over the stage in place of the
/// materials' own.
fn hold(skin: &mut Arc<Skin>, materials: &[Material], held: &[LiveValue]) {
    for value in held.iter().filter(|value| value.attribute.is_valid()) {
        for (i, material) in materials.iter().enumerate() {
            match value.numbers[..] {
                [r, g, b, ..] if material.colour_from == value.attribute => {
                    let colour = [r, g, b].map(|v| v as f32);
                    Arc::make_mut(skin).materials[i].colour = Some(colour);
                }
                [opacity] if material.opacity_from == value.attribute => {
                    Arc::make_mut(skin).materials[i].opacity = opacity as f32;
                }
                _ => {}
            }
        }
    }
}

fn written(value: &LiveValue) -> ValueWrite<'_> {
    ValueWrite {
        prim: value.prim,
        name: &value.name,
        type_name: &value.type_name,
        numbers: &value.numbers,
        texts: &value.texts,
    }
}

/// A display colour's numbers as the solids are drawn with them: one for
/// all, or one a point. None when they are of anything else.
fn colours<T: Copy + Into<f64>>(numbers: &[T], points: &[f32]) -> Vec<[f32; 3]> {
    if numbers.len() != 3 && numbers.len() != points.len() {
        return Vec::new();
    }
    numbers
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| c.map(|v| v.into() as f32))
        .collect()
}

fn moved(points: &[f32], by: &Matrix4) -> Vec<f32> {
    let mut out = points.to_vec();
    if *by != IDENTITY {
        for p in out.as_chunks_mut::<3>().0.iter_mut() {
            let at: Vec3 = [p[0], p[1], p[2]].map(f64::from);
            for (v, to) in p.iter_mut().zip(math::transform_point(by, at)) {
                *v = to as f32;
            }
        }
    }
    out
}

/// A mesh's faces as fans of triangles.
fn triangles(counts: &[u32], indices: &[u32]) -> Vec<[u32; 3]> {
    let mut out = Vec::with_capacity(indices.len());
    let mut at = 0;
    for &count in counts {
        let count = count as usize;
        if let Some(face) = indices.get(at..at + count) {
            for k in 2..count {
                out.push([face[0], face[k - 1], face[k]]);
            }
        }
        at += count;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::{Command, Transaction};
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::{MeshMaterials, MeshTopology, Picture, PictureFile};

    /// The null renderer with a stage of its own, as ovrtx has.
    #[derive(Default)]
    struct OwnStage {
        points: Vec<(PathId, Vec<f32>)>,
        worlds: Vec<(PathId, Matrix4)>,
        values: Vec<(String, Vec<f64>, Vec<String>)>,
        /// It reads the app's stage, as Metal does, and not one of its own.
        shares: bool,
        let_go: Vec<String>,
        null: NullRenderer,
    }

    impl Renderer for OwnStage {
        fn backend(&self) -> ovrig_render::Backend {
            self.null.backend()
        }
        fn resize(&mut self, w: u32, h: u32) -> Result<()> {
            self.null.resize(w, h)
        }
        fn set_mode(&mut self, mode: ovrig_render::Mode) -> Result<()> {
            self.null.set_mode(mode)
        }
        fn set_camera(&mut self, camera: &ovrig_types::Camera) -> Result<()> {
            self.null.set_camera(camera)
        }
        fn bind_paths(&mut self, paths: &[(PathId, String)]) -> Result<()> {
            self.null.bind_paths(paths)
        }
        fn publish_pose(&mut self, packet: &ovrig_types::PosePacket) -> Result<()> {
            self.null.publish_pose(packet)
        }
        fn published_generation(&self) -> Option<ovrig_types::Generation> {
            self.null.published_generation()
        }
        fn write_points(&mut self, points: &[(PathId, &[f32])]) -> Result<()> {
            self.points
                .extend(points.iter().map(|(id, p)| (*id, p.to_vec())));
            Ok(())
        }
        fn write_xforms(&mut self, xforms: &[(PathId, Matrix4)]) -> Result<()> {
            self.worlds.extend(xforms.iter().copied());
            Ok(())
        }
        fn write_values(&mut self, values: &[ValueWrite<'_>]) -> Result<Vec<bool>> {
            Ok(values
                .iter()
                .map(|v| {
                    self.values
                        .push((v.name.into(), v.numbers.to_vec(), v.texts.to_vec()));
                    v.type_name != "asset"
                })
                .collect())
        }
        fn release_values(&mut self, values: &[(PathId, &str)]) -> Result<()> {
            self.let_go
                .extend(values.iter().map(|(_, n)| n.to_string()));
            Ok(())
        }
        fn reads_own_stage(&self) -> bool {
            !self.shares
        }
        fn notify_edits(&mut self, _: &[String], _: bool) -> Result<()> {
            Ok(())
        }
        fn set_overlay(&mut self, _: &ovrig_overlay::DrawList) -> Result<()> {
            Ok(())
        }
        fn set_selection(&mut self, _: u32, _: &[String]) -> Result<()> {
            Ok(())
        }
        fn enqueue_pick(
            &mut self,
            a: ovrig_types::Vec2,
            b: ovrig_types::Vec2,
        ) -> Result<ovrig_render::PickTicket> {
            self.null.enqueue_pick(a, b)
        }
        fn fetch_pick(
            &mut self,
            ticket: ovrig_render::PickTicket,
        ) -> Result<Vec<ovrig_render::PickHit>> {
            self.null.fetch_pick(ticket)
        }
        fn frame(&mut self) -> Result<()> {
            self.null.frame()
        }
    }

    const TRIANGLE: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

    fn scene() -> (NullScene, PathId, PathId, PathId) {
        let mut scene = NullScene::new();
        let topology = MeshTopology {
            counts: vec![3],
            indices: vec![0, 1, 2],
        };
        let mesh = scene.add_solid("/Set/Leaf", &TRIANGLE, topology);
        let place = scene.declare_numbers("/Set/Leaf.xformOp:translate", "double3", vec![0.0; 3]);
        let points = scene.path_id("/Set/Leaf.points").unwrap();
        (scene, mesh, points, place)
    }

    #[test]
    fn a_stroke_is_written_as_it_moves_and_the_stage_comes_back_when_it_ends() {
        let (mut scene, mesh, _, _) = scene();
        let mut session = Session::new(scene.time_range());
        let mut renderer = OwnStage::default();
        let mut bound = HashSet::new();
        let mut live = LiveScene::default();
        let mut step = |session: &Session, renderer: &mut OwnStage| {
            live.update(
                &mut scene,
                session,
                renderer,
                &mut bound,
                &Posed::new(),
                false,
            );
        };
        step(&session, &mut renderer);
        assert!(renderer.points.is_empty(), "nothing held, nothing written");
        let mut pulled = TRIANGLE.to_vec();
        pulled[1] = 0.5;
        session.live.points = Some(LivePoints {
            mesh,
            points: pulled.clone(),
            stamp: 1,
            touched: Default::default(),
        });
        step(&session, &mut renderer);
        step(&session, &mut renderer);
        assert_eq!(renderer.points, vec![(mesh, pulled)], "once a stamp");
        session.live.points = None;
        step(&session, &mut renderer);
        assert_eq!(renderer.points[1], (mesh, TRIANGLE.to_vec()));
    }

    #[test]
    fn an_edit_of_points_or_an_op_and_its_undo_reach_a_renderer_with_its_own_stage() {
        let (mut scene, mesh, points, place) = scene();
        let mut renderer = OwnStage::default();
        let mut bound = HashSet::new();
        let mut live = LiveScene::default();
        let none = Posed::new();
        let apply = |scene: &mut NullScene, attribute, values| {
            let _ = scene.poll_changes();
            scene
                .apply(&Transaction {
                    label: "Edit".into(),
                    commands: vec![Command::SetValues {
                        attribute,
                        time: f64::NAN,
                        values,
                    }],
                })
                .unwrap();
            scene.poll_changes()
        };
        let changes = apply(&mut scene, points, vec![2.0; 9]);
        assert!(!changes.iter().any(|c| reshapes(&scene, c)));
        assert!(!live.follow(&mut scene, &mut renderer, &mut bound, &changes, &none));
        assert_eq!(renderer.points, vec![(mesh, vec![2.0; 9])]);
        let changes = apply(&mut scene, place, vec![0.0, 3.0, 0.0]);
        live.follow(&mut scene, &mut renderer, &mut bound, &changes, &none);
        assert_eq!(
            renderer.worlds,
            vec![(mesh, math::translate([0.0, 3.0, 0.0]))]
        );
        // A rig's mesh comes with its poses.
        let posed = Posed::from([(mesh, Arc::new(vec![0.0; 9]))]);
        let changes = apply(&mut scene, points, vec![1.0; 9]);
        live.follow(&mut scene, &mut renderer, &mut bound, &changes, &posed);
        assert_eq!(renderer.points.len(), 1);
        // A prim that comes or goes is the stage's to say.
        let change = Change {
            kind: ChangeKind::Structure,
            prim: mesh,
        };
        assert!(reshapes(&scene, &change));
    }

    fn held(scene: &mut NullScene, path: &str, ty: &str, numbers: &[f64], stamp: u64) -> LiveValue {
        let (prim, name) = path.split_once('.').unwrap();
        LiveValue {
            prim: scene.path_id(prim).unwrap(),
            attribute: scene.path_id(path).unwrap(),
            name: name.into(),
            type_name: ty.into(),
            numbers: Arc::new(numbers.to_vec()),
            texts: Vec::new(),
            stamp,
        }
    }

    #[test]
    fn a_value_in_hand_is_written_once_a_change_and_the_stages_when_let_go() {
        for shares in [false, true] {
            let (mut scene, _, _, _) = scene();
            scene.declare_numbers("/Set/Leaf.doubleSided", "bool", vec![0.0]);
            let mut session = Session::new(scene.time_range());
            let mut renderer = OwnStage {
                shares,
                ..OwnStage::default()
            };
            let mut bound = HashSet::new();
            let mut live = LiveScene::default();
            let none = Posed::new();
            let mut step = |scene: &mut NullScene, session: &Session, to: &mut OwnStage| {
                live.update(scene, session, to, &mut bound, &none, false);
            };
            let writes = scene.authored();
            let path = "/Set/Leaf.doubleSided";
            session.live.values = vec![held(&mut scene, path, "bool", &[1.0], 1)];
            step(&mut scene, &session, &mut renderer);
            step(&mut scene, &session, &mut renderer);
            assert_eq!(
                renderer.values,
                [("doubleSided".into(), vec![1.0], vec![])],
                "once a stamp"
            );
            session.live.values[0].stamp = 2;
            step(&mut scene, &session, &mut renderer);
            assert_eq!(renderer.values.len(), 2, "again when it moves");
            session.live.values.clear();
            step(&mut scene, &session, &mut renderer);
            if shares {
                assert_eq!(renderer.values.len(), 2);
                assert_eq!(renderer.let_go, ["doubleSided"], "the stage shows through");
            } else {
                assert_eq!(renderer.values[2].1, [0.0], "what the stage has");
                assert!(renderer.let_go.is_empty());
            }
            assert_eq!(scene.authored(), writes, "nothing is authored");
        }
    }

    #[test]
    fn an_authored_value_reaches_a_renderer_with_its_own_stage_without_a_reload() {
        let (mut scene, _, _, _) = scene();
        let wide = scene.declare_numbers("/Set/Leaf.primvars:wide", "float", vec![1.0]);
        scene.declare_numbers("/Set/Leaf.ui:order", "float", vec![1.0]);
        let mut renderer = OwnStage::default();
        let mut bound = HashSet::new();
        let mut live = LiveScene::default();
        let none = Posed::new();
        let mut change = |scene: &mut NullScene, renderer: &mut OwnStage, path: &str| {
            let change = Change {
                // As a first opinion in the edit target comes.
                kind: ChangeKind::Structure,
                prim: scene.path_id(path).unwrap(),
            };
            assert!(!reshapes(scene, &change), "{path}");
            live.follow(scene, renderer, &mut bound, &[change], &none)
        };
        scene
            .apply(&Transaction {
                label: "Edit".into(),
                commands: vec![Command::SetValues {
                    attribute: wide,
                    time: f64::NAN,
                    values: vec![6.0],
                }],
            })
            .unwrap();
        assert!(!change(
            &mut scene,
            &mut renderer,
            "/Set/Leaf.primvars:wide"
        ));
        assert_eq!(
            renderer.values,
            [("primvars:wide".into(), vec![6.0], vec![])]
        );
        // What nothing draws goes nowhere: a graph's layout, a rig's avar.
        assert!(!change(&mut scene, &mut renderer, "/Set/Leaf.ui:order"));
        assert!(!change(
            &mut scene,
            &mut renderer,
            "/Rig/Arm_L/hand_ctl.avars:tx"
        ));
        assert_eq!(renderer.values.len(), 1);
        // A relationship is no value: the stage has to come.
        assert!(change(
            &mut scene,
            &mut renderer,
            "/Set/Leaf.material:binding"
        ));
        // One that shares the stage has read it.
        renderer.shares = true;
        assert!(!change(
            &mut scene,
            &mut renderer,
            "/Set/Leaf.primvars:wide"
        ));
        assert_eq!(renderer.values.len(), 1);
    }

    #[test]
    fn a_rigs_mesh_goes_back_to_its_pose_when_a_stroke_lets_go() {
        let (mut scene, mesh, _, _) = scene();
        let mut session = Session::new(scene.time_range());
        let mut renderer = OwnStage::default();
        let mut bound = HashSet::new();
        let mut live = LiveScene::default();
        let posed = Posed::from([(mesh, Arc::new(vec![5.0; 9]))]);
        session.live.points = Some(LivePoints {
            mesh,
            points: vec![6.0; 9],
            stamp: 1,
            touched: Default::default(),
        });
        live.update(
            &mut scene,
            &session,
            &mut renderer,
            &mut bound,
            &posed,
            false,
        );
        session.live.points = None;
        live.update(
            &mut scene,
            &session,
            &mut renderer,
            &mut bound,
            &posed,
            false,
        );
        assert_eq!(renderer.points[1], (mesh, vec![5.0; 9]), "not its rest");
    }

    #[test]
    fn a_renderer_without_a_stage_gets_the_meshes_with_what_is_held_over_them() {
        #[derive(Default)]
        struct Takes(NullRenderer, Vec<Solid>, usize);
        let (mut scene, mesh, _, _) = scene();
        let mut session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut takes = Takes::default();
        let none = Posed::new();
        live.update(&mut scene, &session, &mut takes.0, &mut bound, &none, true);
        takes.1 = live.kept.iter().map(|k| k.solid.clone()).collect();
        takes.2 += 1;
        assert_eq!(*takes.1[0].points, TRIANGLE.to_vec());
        assert_eq!(*takes.1[0].triangles, vec![[0, 1, 2]]);
        // A transform under way moves the copy and leaves what was read.
        session.live.worlds = vec![(mesh, math::translate([0.0, 0.0, 7.0]))];
        live.update(&mut scene, &session, &mut takes.0, &mut bound, &none, false);
        assert_eq!(live.worlds, session.live.worlds);
        assert_eq!(*live.kept[0].solid.points, TRIANGLE.to_vec());
    }

    #[test]
    fn a_pose_made_while_the_scene_is_away_moves_the_meshes_handed_over() {
        let (mut scene, mesh, _, _) = scene();
        let session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        let drawn = |null: &NullRenderer| null.solids.meshes().next().unwrap().points.to_vec();
        let mut pose = PosePacket {
            points: vec![(mesh, vec![2.0; 9])],
            ..PosePacket::default()
        };
        live.posed(&pose, &session, &mut null).unwrap();
        assert_eq!(drawn(&null), vec![2.0; 9]);
        // The same again is nothing to draw.
        let changes = null.solids.changes();
        live.posed(&pose, &session, &mut null).unwrap();
        assert_eq!(null.solids.changes(), changes);
        // Where the pose has the mesh, not where it stood.
        pose.xforms = vec![(mesh, math::translate([0.0, 0.0, 7.0]))];
        live.posed(&pose, &session, &mut null).unwrap();
        assert_eq!(drawn(&null)[..3], [2.0, 2.0, 9.0]);
        // Points its faces are not of wait for the scene.
        pose.points[0].1 = vec![4.0; 12];
        live.posed(&pose, &session, &mut null).unwrap();
        assert_eq!(drawn(&null).len(), 9);
    }

    #[test]
    fn a_field_colours_the_mesh_it_is_over_with_the_scene_or_without() {
        let (mut scene, mesh, _, _) = scene();
        let mut session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        let shown = |null: &NullRenderer| null.solids.meshes().next().unwrap().colours.to_vec();
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        let own = shown(&null);
        session.heat = Some(Heat {
            mesh,
            colors: vec![0.25; 9],
            per_face: false,
            stamp: 1,
            touched: Default::default(),
            workspace: session.workspace,
        });
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!(shown(&null), [[0.25; 3]; 3]);
        // A stroke that says what it changed hands over that alone.
        let paint = |stamp: u64, session: &mut Session| {
            let heat = session.heat.as_mut().unwrap();
            heat.colors[3..6].fill(stamp as f32);
            heat.stamp = stamp;
            heat.touched.note(stamp - 1, stamp, &[1]);
        };
        paint(2, &mut session);
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!((shown(&null)[1], null.partial), ([2.0; 3], 1));
        paint(3, &mut session);
        live.still(&session, &mut null).unwrap();
        assert_eq!((shown(&null)[1], null.partial), ([3.0; 3], 2));
        // Another workspace has the mesh's own back, and so has no field.
        let heat = session.heat.clone();
        for kept in [None, heat] {
            session.heat = kept.map(|heat| Heat {
                workspace: "elsewhere",
                ..heat
            });
            live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
            assert_eq!(shown(&null), own);
        }
    }

    #[test]
    fn a_mesh_has_its_materials_colours_and_they_are_read_when_one_changes() {
        let mut scene = NullScene::new();
        let mesh = scene.add_solid(
            "/Set/Pair",
            &[0.0; 18],
            MeshTopology {
                counts: vec![4, 3],
                indices: vec![0, 1, 2, 3, 3, 4, 5],
            },
        );
        let colour = "/Looks/Red/Surface.inputs:diffuseColor";
        let red = scene.declare_numbers(colour, "color3f", vec![1.0, 0.0, 0.0]);
        let material = |colour, colour_from, opacity| Material {
            colour,
            colour_from,
            opacity,
            ..Material::default()
        };
        scene.bind_materials(
            mesh,
            MeshMaterials {
                materials: vec![
                    material(None, red, 1.0),
                    material(None, PathId::INVALID, 0.5),
                ],
                faces: vec![1, 0],
            },
        );
        let mut session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        let shown = |null: &NullRenderer| null.solids.meshes().next().unwrap().skin.clone();
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        let first = shown(&null).unwrap();
        assert_eq!(*first.of, [1, 1, 0], "a quad is two triangles");
        let colours = |skin: &Skin| skin.materials.iter().map(|p| p.colour).collect::<Vec<_>>();
        assert_eq!(colours(&first), [Some([1.0, 0.0, 0.0]), None]);
        assert_eq!(first.materials[1].opacity, 0.5);

        // Neither a pose nor another edit reads them again.
        scene.bind_materials(mesh, MeshMaterials::default());
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        assert!(Arc::ptr_eq(&first, &shown(&null).unwrap()));

        // A colour in hand shows before it is written, and is let go of.
        session.live.values = vec![held(&mut scene, colour, "color3f", &[0.0, 1.0, 0.0], 1)];
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        let green = shown(&null).unwrap();
        assert_eq!(colours(&green)[0], Some([0.0, 1.0, 0.0]));
        assert!(Arc::ptr_eq(&green.of, &first.of), "the faces are the same");
        session.live.values.clear();
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert!(Arc::ptr_eq(&first, &shown(&null).unwrap()));

        // The switch, with the scene or without.
        session.materials = false;
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!(shown(&null), None);
        session.materials = true;
        live.still(&session, &mut null).unwrap();
        assert!(Arc::ptr_eq(&first, &shown(&null).unwrap()));

        // A field over the mesh is in its own colours.
        session.heat = Some(Heat {
            mesh,
            colors: vec![0.25; 18],
            per_face: false,
            stamp: 1,
            touched: Default::default(),
            workspace: session.workspace,
        });
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!(shown(&null), None);
        session.heat = None;

        // An edit of the binding does.
        let change = Change {
            kind: ChangeKind::Structure,
            prim: scene.path_id("/Set/Pair.material:binding").unwrap(),
        };
        live.rebind(&mut scene, &[change]);
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!(shown(&null), None, "nothing is bound any more");
    }

    #[test]
    fn a_picture_is_read_away_from_the_frame_and_drawn_when_it_is_there() {
        let mut scene = NullScene::new();
        let topology = MeshTopology {
            counts: vec![4, 3],
            indices: vec![0, 1, 2, 3, 3, 4, 5],
        };
        let mesh = scene.add_solid("/Set/Card", &[0.0; 18], topology);
        let st: Vec<[f32; 2]> = (0..7).map(|i| [i as f32, 0.0]).collect();
        scene.place_texture(mesh, "st", st);
        let file = |name: &str| PictureFile {
            file: name.into(),
            space: 0,
        };
        let one = Picture::new(1, 1, vec![[255, 0, 0, 255]], true, 8).unwrap();
        scene.add_picture(file("card.png"), one.clone());
        let map = |name: &str, st: &str| {
            Some(MapSource {
                picture: file(name),
                st: st.into(),
                ..MapSource::default()
            })
        };
        let materials = MeshMaterials {
            materials: vec![Material {
                colour: Some([0.5; 3]),
                colour_map: map("card.png", "st"),
                opacity_map: map("gone.png", "st"),
                roughness_map: map("card.png", "other"),
                ..Material::default()
            }],
            faces: Vec::new(),
        };
        scene.bind_materials(mesh, materials);
        let session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        let shown = |null: &NullRenderer| null.solids.meshes().next().unwrap().skin.clone();
        let first = shown(&null).unwrap();
        assert_eq!(first.st.len(), 3);
        assert_eq!(first.st[1], [[0.0, 0.0], [2.0, 0.0], [3.0, 0.0]]);
        assert_eq!(
            first.materials[0].colour,
            Some([0.5; 3]),
            "until it is read"
        );
        // The scene may be away by the time it is.
        let mut there = first.clone();
        for _ in 0..500 {
            live.still(&session, &mut null).unwrap();
            there = shown(&null).unwrap();
            if there.materials[0].colour_map.is_some() && !live.pictures.waits() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let paint = &there.materials[0];
        assert_eq!(*paint.colour_map.as_ref().unwrap().picture, one);
        assert!(paint.opacity_map.is_none(), "one that is not there");
        assert!(paint.roughness_map.is_none(), "one by other coordinates");
        assert!(Arc::ptr_eq(&there.st, &first.st));
        // It is not read again, by a pose or an edit of a material.
        live.rebound = true;
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        assert!(Arc::ptr_eq(&there, &shown(&null).unwrap()));
        assert!(!live.pictures.waits());
    }

    #[test]
    fn an_eye_looks_where_its_rig_says_and_nothing_is_read_again_for_it() {
        let (mut scene, mesh, _, _) = scene();
        let shape = EyeShape {
            iris: [0.5, 0.4],
            pupil: [0.2, 0.2],
        };
        let material = Material {
            eye: Some(shape),
            ..Material::default()
        };
        scene.bind_materials(
            mesh,
            MeshMaterials {
                materials: vec![material],
                faces: Vec::new(),
            },
        );
        let mut session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        let eye = |null: &NullRenderer| null.solids.meshes().find_map(|solid| solid.eye);
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        let own = eye(&null).expect("without a rig it is on the mesh as that is placed");
        assert_eq!((own.iris, own.pupil), (shape.iris, shape.pupil));
        scene.bind_materials(mesh, MeshMaterials::default());

        // The scene is away and sends a pose: twice the size, 3 to the right.
        let primvar = |name: &str, values: Vec<f32>| Primvar {
            prim: mesh,
            name: name.into(),
            components: 4,
            values,
        };
        let mut frame = vec![0.0f32; 16];
        (frame[0], frame[5], frame[10], frame[15]) = (2.0, 2.0, 2.0, 1.0);
        frame[12] = 3.0;
        let mut dials = vec![0.0f32; 16];
        (dials[3], dials[4], dials[6]) = (1.0, 0.1, 0.5);
        let pose = PosePacket {
            primvars: vec![
                primvar("eyeProjector", frame),
                primvar("eyeDials", dials),
                primvar("other", vec![1.0; 16]),
            ],
            ..PosePacket::default()
        };
        live.posed(&pose, &session, &mut null).unwrap();
        let turned = eye(&null).unwrap();
        assert_eq!(turned.from_world[0], [0.5, 0.0, 0.0, -1.5]);
        assert_eq!(turned.iris, [0.5, 0.8], "a dial is a share on top");
        assert_eq!(turned.pupil, [0.2 * 1.5; 2]);
        assert_eq!(turned.pupil_at, [0.1, 0.0]);
        assert!(!live.gaze(&pose.primvars), "the same again is no news");
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        assert_eq!(eye(&null), Some(turned));

        // The switch takes it away with the rest.
        session.materials = false;
        live.still(&session, &mut null).unwrap();
        assert_eq!(eye(&null), None);
    }

    #[test]
    fn a_material_that_varies_is_read_again_at_another_time() {
        let (mut scene, mesh, _, _) = scene();
        let colour = "/Looks/Red/Surface.inputs:diffuseColor";
        let from = scene.declare_numbers(colour, "color3f", vec![1.0, 0.0, 0.0]);
        let mut session = Session::new(scene.time_range());
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        for varies in [false, true] {
            let material = Material {
                colour: Some([0.5; 3]),
                varies,
                ..Material::default()
            };
            let bind = |scene: &mut NullScene, material| {
                let materials = MeshMaterials {
                    materials: vec![material],
                    faces: Vec::new(),
                };
                scene.bind_materials(mesh, materials);
            };
            bind(&mut scene, material.clone());
            let mut live = LiveScene::default();
            let mut bound = HashSet::new();
            live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
            let later = Material {
                colour_from: from,
                ..material
            };
            bind(&mut scene, later);
            let time = session.time();
            session.set_time(time + 1.0);
            live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
            let red = live.kept.iter().find(|k| k.mesh == mesh).unwrap();
            let red = red.solid.skin.as_ref().unwrap().materials[0].colour;
            assert_eq!(red == Some([1.0, 0.0, 0.0]), varies);
        }
    }

    #[test]
    fn a_keyed_material_has_no_faces_or_coordinates_read_again_for_it() {
        let mut scene = NullScene::new();
        let topology = MeshTopology {
            counts: vec![3, 3],
            indices: vec![0, 1, 2, 3, 4, 5],
        };
        let mesh = scene.add_solid("/Set/Card", &[0.0; 18], topology);
        let map = MapSource {
            picture: PictureFile {
                file: "none.png".into(),
                space: 0,
            },
            st: "st".into(),
            ..MapSource::default()
        };
        let bind = |scene: &mut NullScene, opacity, faces: [u32; 2], at: f32| {
            let keyed = Material {
                opacity,
                varies: true,
                colour_map: Some(map.clone()),
                ..Material::default()
            };
            let materials = MeshMaterials {
                materials: vec![keyed, Material::default()],
                faces: faces.to_vec(),
            };
            scene.bind_materials(mesh, materials);
            scene.place_texture(mesh, "st", vec![[at, 0.0]; 6]);
        };
        let mut session = Session::new(scene.time_range());
        let mut null = NullRenderer::new(8, 8);
        let (mut live, mut bound) = (LiveScene::default(), HashSet::new());
        let mut at = |scene: &mut NullScene, live: &mut LiveScene, time| {
            session.set_time(time);
            let none = Posed::new();
            live.update(scene, &session, &mut null, &mut bound, &none, true);
            let kept = live.kept.iter().find(|k| k.mesh == mesh).unwrap();
            kept.solid.skin.clone().unwrap()
        };
        bind(&mut scene, 1.0, [0, 1], 0.0);
        let first = at(&mut scene, &mut live, 1.0);
        bind(&mut scene, 0.5, [0, 1], 7.0);
        let later = at(&mut scene, &mut live, 2.0);
        assert_eq!(later.materials[0].opacity, 0.5);
        assert!(Arc::ptr_eq(&later.st, &first.st) && Arc::ptr_eq(&later.of, &first.of));

        // Keyed faces are others at another time.
        bind(&mut scene, 0.5, [1, 0], 7.0);
        assert_eq!(*at(&mut scene, &mut live, 3.0).of, [1, 0]);
        // An edit of the coordinates has all of it read.
        bind(&mut scene, 0.5, [1, 0], 9.0);
        for (name, read) in [("other", 7.0), ("st:indices", 9.0)] {
            let name = format!("/Set/Card.primvars:{name}");
            let prim = scene.declare_numbers(&name, "int[]", vec![0.0]);
            let kind = ChangeKind::Values;
            live.rebind(&mut scene, &[Change { kind, prim }]);
            assert_eq!(at(&mut scene, &mut live, 3.0).st[0][0], [read, 0.0]);
        }
    }

    /// Colours, faces and coordinates that are keyed, each on a mesh of its
    /// own and all on one, against a stage read whole for every frame.
    #[cfg(feature = "native-scene")]
    #[test]
    fn keyed_materials_look_as_if_all_was_read_for_every_frame() {
        let dir = std::env::temp_dir().join(format!("ovrig_keyed_look_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Coordinates are read for a picture that is there, if not for its
        // sake: this one is none.
        std::fs::write(dir.join("card.png"), "no picture").unwrap();
        let file = dir.join("look.usda");
        let text = include_str!("keyed_look.usda");
        std::fs::write(&file, text).unwrap();
        let layer = file.to_string_lossy().replace('\\', "/");
        let mut scene = ovrig_scene::NativeScene::open(&layer).unwrap();
        let mut session = Session::new(scene.time_range());
        let mut null = NullRenderer::new(8, 8);
        let (mut live, mut seen) = (LiveScene::default(), Vec::new());
        let mut go = |scene: &mut ovrig_scene::NativeScene, live: &mut LiveScene, what: &str| {
            seen.clear();
            let changes = scene.poll_changes();
            live.rebind(scene, &changes);
            for time in [1.0, 2.0, 3.0, 3.5, 2.0, 5.0, 1.0] {
                session.set_time(time);
                scene.set_time(time).unwrap();
                let mut whole = LiveScene::default();
                let mut look = |live: &mut LiveScene| {
                    let mut bound = HashSet::new();
                    live.update(scene, &session, &mut null, &mut bound, &Posed::new(), true);
                    let of = |k: &Kept| (k.mesh, k.bound.materials.clone(), k.solid.skin.clone());
                    live.kept.iter().map(of).collect::<Vec<_>>()
                };
                let (kept, read) = (look(live), look(&mut whole));
                assert_eq!(kept.len(), 5, "{what}");
                assert!(kept == read, "{what}, at {time}: {kept:?} is not {read:?}");
                seen.push(kept);
            }
            seen.clone()
        };
        let first = go(&mut scene, &mut live, "as it was opened");
        for mesh in 0..4 {
            assert!(first[0][mesh] != first[2][mesh], "{mesh} is keyed");
        }
        assert!(first[0][4] == first[2][4], "the last is not");
        let there =
            |(_, _, skin): &(_, _, Option<Arc<Skin>>)| !skin.as_ref().unwrap().st.is_empty();
        assert!(first[0].iter().all(there), "all have coordinates");

        let edits = [
            ("(9, 0)", "(7, 5)"),
            (
                "inputs:opacity.timeSamples = { 1: 1",
                "inputs:opacity.timeSamples = { 1: 0.7",
            ),
            (
                "indices.timeSamples = { 1: [0]",
                "indices.timeSamples = { 1: [1]",
            ),
        ];
        let mut now = text.to_string();
        let mut before = first.clone();
        for (from, to) in edits {
            assert!(now.contains(from), "{from}");
            now = now.replace(from, to);
            scene.apply_layer_text(&layer, &now, "edit").unwrap();
            let edited = go(&mut scene, &mut live, to);
            assert!(edited != before, "{to}");
            scene.undo().unwrap();
            assert!(go(&mut scene, &mut live, "undone") == before, "{to}");
            scene.redo().unwrap();
            assert!(go(&mut scene, &mut live, "redone") == edited, "{to}");
            before = edited;
        }
        // The file is another by now, and is read again.
        std::fs::write(&file, text.replace("(9, 0)", "(4, 4)")).unwrap();
        scene.revert_layers(false).unwrap();
        assert!(go(&mut scene, &mut live, "from the disk") != first);
        drop(scene);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_has_no_say_in_a_material_does_not_have_them_read() {
        let (mut scene, _, _, _) = scene();
        let mut asks = |path: &str, kind| {
            let prim = scene.path_id(path).unwrap();
            rebinds(&mut scene, &Change { kind, prim })
        };
        let (value, structure) = (ChangeKind::Values, ChangeKind::Structure);
        for path in [
            "/Set/Leaf.material:binding",
            "/Set/Leaf.material:binding:preview",
            "/Set/Leaf.collection:some:includes",
            "/Looks/Red/Surface.inputs:diffuseColor",
        ] {
            assert!(asks(path, value) && asks(path, structure), "{path}");
        }
        assert!(asks("/Set/Leaf", structure) && asks("/Set/Leaf", ChangeKind::Layers));
        for path in [
            "/Set/Leaf.points",
            "/Set/Leaf.xformOp:translate",
            "/Set/Leaf",
        ] {
            assert!(!asks(path, value), "{path}");
        }
        // A rig's operator has inputs of its own.
        assert!(!asks("/Rig/Arm_L/hand_ctl.inputs:enabled", value));
        assert!(!asks("/Rig/Arm_L/hand_ctl", structure));
        assert!(!asks("/Set/Leaf", ChangeKind::Rig));
    }

    #[test]
    fn faces_of_any_size_are_fans() {
        assert_eq!(
            triangles(&[3, 4, 2], &[0, 1, 2, 2, 1, 3, 4, 5, 6]),
            vec![[0, 1, 2], [2, 1, 3], [2, 3, 4]]
        );
        assert!(triangles(&[4], &[0, 1]).is_empty());
    }

    #[test]
    fn a_hand_that_says_what_it_moved_moves_that_much_with_the_scene_or_without() {
        let (mut scene, mesh, _, _) = scene();
        let mut session = Session::new(scene.time_range());
        let mut live = LiveScene::default();
        let mut bound = HashSet::new();
        let mut null = NullRenderer::new(8, 8);
        let none = Posed::new();
        let mut held = LivePoints {
            mesh,
            points: TRIANGLE.to_vec(),
            stamp: 1,
            touched: Default::default(),
        };
        session.live.points = Some(held.clone());
        live.still(&session, &mut null).unwrap();
        assert_eq!(live.points, None, "a mesh it has not been handed waits");
        live.update(&mut scene, &session, &mut null, &mut bound, &none, true);
        assert_eq!((live.points, null.partial), (Some((mesh, 1)), 0));
        let mut lift = |stamp: u64, session: &mut Session| {
            held.points[4] += 1.0;
            held.stamp = stamp;
            held.touched.note(stamp - 1, stamp, &[1]);
            session.live.points = Some(held.clone());
        };
        lift(2, &mut session);
        live.update(&mut scene, &session, &mut null, &mut bound, &none, false);
        assert_eq!((live.points, null.partial), (Some((mesh, 2)), 1));
        lift(3, &mut session);
        live.still(&session, &mut null).unwrap();
        assert_eq!((live.points, null.partial), (Some((mesh, 3)), 2));
        // A renderer with a stage of its own has the whole by default.
        let mut own = OwnStage::default();
        live.still(&session, &mut own).unwrap();
        assert!(own.points.is_empty(), "it has these already");
        lift(4, &mut session);
        live.still(&session, &mut own).unwrap();
        assert_eq!(own.points[0].1[4], TRIANGLE[4] + 3.0);
    }
}
