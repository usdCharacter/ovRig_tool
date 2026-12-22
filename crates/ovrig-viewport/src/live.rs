//! Geometry that is ahead of the stage, and edits that reach a renderer
//! without a reload.
//!
//! While a hand moves a mesh's points or a transform, the tool holds the
//! result on the session ([`Session::live`]) and authors nothing. Each frame
//! the viewport hands the renderer what changed since the last: a mesh's
//! points in its own space, or where a mesh now is. When the hand lets go
//! the renderer is given what the stage says, which is the same picture
//! after a commit and the old one after a cancel.
//!
//! The same calls carry an authored edit of points or of a transform op to a
//! renderer that reads the stage with a USD of its own (ovrtx), and undo of
//! one: such a renderer is told of nothing but a change of structure, and a
//! reload flattens the whole stage.
//!
//! A renderer with no stage at all ([`Renderer::takes_solids`]) is handed
//! every drawn mesh the same way.

use ovrig_core::{Live, Session};
use ovrig_render::{Renderer, Solid};
use ovrig_scene::Scene;
use ovrig_types::math::{self, Vec3};
use ovrig_types::{Change, ChangeKind, Matrix4, PathId, Result, IDENTITY};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A drawn mesh as a renderer without a stage has it.
#[derive(Clone, Debug)]
struct Kept {
    mesh: PathId,
    /// Where the stage has it, points in the world.
    solid: Solid,
    world: Matrix4,
}

/// What was last handed over.
#[derive(Debug, Default)]
pub(crate) struct LiveScene {
    points: Option<(PathId, u64)>,
    worlds: Vec<(PathId, Matrix4)>,
    colour: Option<(PathId, [f32; 3])>,
    kept: Vec<Kept>,
    /// The writes and the time the kept meshes were read for.
    read: Option<(u64, u64)>,
}

/// The mesh edits that need no reload: an attribute's path as the prim it is
/// on, and whether it places the prim or shapes it.
fn followed(path: &str) -> Option<(&str, bool)> {
    let (prim, name) = path.split_once('.')?;
    match name {
        "points" => Some((prim, false)),
        "xformOpOrder" => Some((prim, true)),
        _ if name.starts_with("xformOp:") => Some((prim, true)),
        _ => None,
    }
}

/// Whether a change is one [`LiveScene::follow`] carries to a renderer that
/// reads its own stage. An attribute's first opinion in a layer is a change
/// of structure to USD, but not to what is drawn.
pub(crate) fn follows(scene: &dyn Scene, change: &Change) -> bool {
    change.kind != ChangeKind::Layers
        && scene
            .path_text(change.prim)
            .is_ok_and(|path| followed(&path).is_some())
}

impl LiveScene {
    fn bind(
        scene: &dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        mesh: PathId,
    ) -> Result<()> {
        if bound.insert(mesh) {
            let path = scene.path_text(mesh)?;
            renderer.bind_paths(&[(mesh, path)])?;
        }
        Ok(())
    }

    /// Hands the renderer what the session holds ahead of the stage, and
    /// what the stage has once it is let go. `fresh` says a new pose came
    /// this frame, which moves a rig's meshes.
    pub(crate) fn update(
        &mut self,
        scene: &mut dyn Scene,
        session: &Session,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        fresh: bool,
    ) {
        let done = if renderer.takes_solids() {
            self.solids(scene, &session.live, renderer, fresh)
        } else {
            self.writes(scene, &session.live, renderer, bound)
        };
        if let Err(error) = done {
            eprintln!("ovrig: the renderer did not take an edit under way: {error}");
        }
    }

    fn writes(
        &mut self,
        scene: &mut dyn Scene,
        live: &Live,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
    ) -> Result<()> {
        let now = live.points.as_ref().map(|p| (p.mesh, p.stamp));
        if now != self.points {
            let before = std::mem::replace(&mut self.points, now);
            if let Some((mesh, _)) = before.filter(|(m, _)| Some(*m) != now.map(|n| n.0)) {
                self.settle(scene, renderer, bound, mesh, false)?;
            }
            if let Some(held) = &live.points {
                Self::bind(scene, renderer, bound, held.mesh)?;
                renderer.write_points(&[(held.mesh, held.points.as_slice())])?;
            }
        }
        if live.worlds != self.worlds {
            let before = std::mem::replace(&mut self.worlds, live.worlds.clone());
            for (mesh, _) in &before {
                if !live.worlds.iter().any(|(m, _)| m == mesh) {
                    self.settle(scene, renderer, bound, *mesh, true)?;
                }
            }
            for (mesh, _) in &live.worlds {
                Self::bind(scene, renderer, bound, *mesh)?;
            }
            if !live.worlds.is_empty() {
                renderer.write_xforms(&live.worlds)?;
            }
        }
        Ok(())
    }

    /// Gives the renderer a mesh as the stage has it. A rig's mesh is left
    /// to its poses.
    fn settle(
        &mut self,
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        mesh: PathId,
        placed: bool,
    ) -> Result<()> {
        Self::bind(scene, renderer, bound, mesh)?;
        if placed {
            if let Some(world) = scene.prim_world(mesh, &[]) {
                renderer.write_xforms(&[(mesh, world)])?;
            }
            return Ok(());
        }
        let path = scene.path_text(mesh)?;
        let points = scene.path_id(&format!("{path}.points"))?;
        if let Some(xyz) = scene.value_triples(points) {
            renderer.write_points(&[(mesh, xyz.as_slice())])?;
        }
        Ok(())
    }

    /// Carries authored edits of points and transform ops to a renderer
    /// that reads its own stage. `posed` are the meshes a rig moves, which
    /// come with the poses.
    pub(crate) fn follow(
        &mut self,
        scene: &mut dyn Scene,
        renderer: &mut dyn Renderer,
        bound: &mut HashSet<PathId>,
        changes: &[Change],
        posed: &HashMap<PathId, Vec<f32>>,
    ) {
        let mut shaped: BTreeSet<String> = BTreeSet::new();
        let mut placed: BTreeSet<String> = BTreeSet::new();
        for change in changes.iter().filter(|c| c.kind != ChangeKind::Layers) {
            let Ok(path) = scene.path_text(change.prim) else {
                continue;
            };
            match followed(&path) {
                Some((prim, true)) => placed.insert(prim.to_string()),
                Some((prim, false)) => shaped.insert(prim.to_string()),
                None => continue,
            };
        }
        if shaped.is_empty() && placed.is_empty() {
            return;
        }
        for mesh in scene.drawn_meshes() {
            let Ok(path) = scene.path_text(mesh) else {
                continue;
            };
            let under = placed.iter().any(|prim| {
                path.strip_prefix(prim.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            });
            let reshaped = shaped.contains(&path) && !posed.contains_key(&mesh);
            for (due, place) in [(under, true), (reshaped, false)] {
                if due {
                    if let Err(error) = self.settle(scene, renderer, bound, mesh, place) {
                        eprintln!("ovrig: the renderer did not take an edit of {path}: {error}");
                    }
                }
            }
        }
    }

    /// Reads the drawn meshes when the stage, the time or the pose moved,
    /// and hands them over with what is held ahead of them.
    fn solids(
        &mut self,
        scene: &mut dyn Scene,
        live: &Live,
        renderer: &mut dyn Renderer,
        fresh: bool,
    ) -> Result<()> {
        let now = (scene.authored(), 0);
        let read = fresh || self.read != Some(now);
        if read {
            self.read = Some(now);
            self.read_meshes(scene);
        }
        let points = live.points.as_ref().map(|p| (p.mesh, p.stamp));
        if !read
            && points == self.points
            && live.worlds == self.worlds
            && live.colour == self.colour
        {
            return Ok(());
        }
        self.points = points;
        self.worlds.clone_from(&live.worlds);
        self.colour = live.colour;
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
                if let Some((_, colour)) = live.colour.filter(|(m, _)| *m == kept.mesh) {
                    solid.colours = Arc::new(vec![colour]);
                }
                solid
            })
            .collect();
        renderer.set_solids(&shown)
    }

    fn read_meshes(&mut self, scene: &mut dyn Scene) {
        let before = std::mem::take(&mut self.kept);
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
                .map(|c| {
                    c.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| [c[0], c[1], c[2]])
                        .collect()
                })
                .filter(|c: &Vec<[f32; 3]>| c.len() == 1 || c.len() * 3 == points.len())
                .unwrap_or_default();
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
                },
                world: scene.prim_world(mesh, &[]).unwrap_or(IDENTITY),
            });
        }
    }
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
    use ovrig_core::{Command, LivePoints, Transaction};
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;
    use ovrig_types::MeshTopology;

    /// The null renderer with a stage of its own, as ovrtx has.
    #[derive(Default)]
    struct OwnStage {
        points: Vec<(PathId, Vec<f32>)>,
        worlds: Vec<(PathId, Matrix4)>,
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
        fn reads_own_stage(&self) -> bool {
            true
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
            live.update(&mut scene, session, renderer, &mut bound, false);
        };
        step(&session, &mut renderer);
        assert!(renderer.points.is_empty(), "nothing held, nothing written");
        let mut pulled = TRIANGLE.to_vec();
        pulled[1] = 0.5;
        session.live.points = Some(LivePoints {
            mesh,
            points: pulled.clone(),
            stamp: 1,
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
        let none = HashMap::new();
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
        assert!(changes.iter().all(|c| follows(&scene, c)));
        live.follow(&mut scene, &mut renderer, &mut bound, &changes, &none);
        assert_eq!(renderer.points, vec![(mesh, vec![2.0; 9])]);
        let changes = apply(&mut scene, place, vec![0.0, 3.0, 0.0]);
        live.follow(&mut scene, &mut renderer, &mut bound, &changes, &none);
        assert_eq!(
            renderer.worlds,
            vec![(mesh, math::translate([0.0, 3.0, 0.0]))]
        );
        // A rig's mesh comes with its poses.
        let posed = HashMap::from([(mesh, vec![0.0; 9])]);
        let changes = apply(&mut scene, points, vec![1.0; 9]);
        live.follow(&mut scene, &mut renderer, &mut bound, &changes, &posed);
        assert_eq!(renderer.points.len(), 1);
        // Anything else is not carried.
        let other = scene.path_id("/Set/Leaf.primvars:st").unwrap();
        let change = Change {
            kind: ChangeKind::Structure,
            prim: other,
        };
        assert!(!follows(&scene, &change));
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
        live.update(&mut scene, &session, &mut takes.0, &mut bound, true);
        takes.1 = live.kept.iter().map(|k| k.solid.clone()).collect();
        takes.2 += 1;
        assert_eq!(*takes.1[0].points, TRIANGLE.to_vec());
        assert_eq!(*takes.1[0].triangles, vec![[0, 1, 2]]);
        // A transform under way moves the copy and leaves what was read.
        session.live.worlds = vec![(mesh, math::translate([0.0, 0.0, 7.0]))];
        live.update(&mut scene, &session, &mut takes.0, &mut bound, false);
        assert_eq!(live.worlds, session.live.worlds);
        assert_eq!(*live.kept[0].solid.points, TRIANGLE.to_vec());
    }

    #[test]
    fn faces_of_any_size_are_fans() {
        assert_eq!(
            triangles(&[3, 4, 2], &[0, 1, 2, 2, 1, 3, 4, 5, 6]),
            vec![[0, 1, 2], [2, 1, 3], [2, 3, 4]]
        );
        assert!(triangles(&[4], &[0, 1]).is_empty());
    }
}
