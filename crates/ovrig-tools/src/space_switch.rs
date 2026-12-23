//! Space match and switch.
//!
//! A `RigExecSpaceSwitch` re-expresses its control's avars in the space its
//! selector picks, so switching mid-pose would move the control. The rig
//! does the matching: every evaluation it publishes, on the control,
//! `spaces:matchValues`, the translate and rotate values that keep the
//! control where it is in each space. A switch authors the new space value
//! and that space's row on the channels a switch may write, as one undo
//! step: keyed at the current frame in the animate workspace, rest values in
//! the rig workspaces. A keyed switch changes the frames from there to its
//! next key and no others: the frame before and that key hold what they
//! showed. Scale is never written.
//!
//! The marking menu on a control with spaces offers a "Space" ring, one
//! item per space with the current one marked. The chip beside the lead
//! control names its space and the rigExec space its mover evaluates in.
//!
//! Replaces: spaceMatch.

use crate::{switch_keys, Tool, ToolContext, ToolInfo};
use ovrig_core::{Session, Transaction};
use ovrig_overlay::{Anchor, Hud, MenuItem};
use ovrig_scene::Scene;
use ovrig_types::{Error, PathId, Result, SpaceSwitch, Status, Vec2};
use ovrig_viewport::Viewport;

/// The tool's catalogue entry.
pub const INFO: ToolInfo = ToolInfo {
    id: "space_switch",
    name: "Space match and switch",
    workspaces: &["animate"],
    surface: "Space ring in the marking menu, and a space chip on a control",
    milestone: 3,
    replaces: "spaceMatch",
};

/// The marking menu command prefix: `space_switch.<space index>`.
const COMMAND: &str = "space_switch.";

/// The tool.
pub fn tool() -> Box<dyn Tool> {
    Box::new(Spaces::default())
}

/// The rigExec space a prim's mover evaluates in, if it is a mover.
/// `Some(PathId::INVALID)` means rig space.
pub fn space_of(scene: &dyn Scene, prim: PathId) -> Option<PathId> {
    scene
        .rigs()
        .into_iter()
        .flat_map(|rig| scene.movers(rig))
        .find(|m| m.prim == prim)
        .map(|m| m.space)
}

/// The switch placing a control with more than one space to pick from.
pub fn switch_for(switches: &[SpaceSwitch], control: PathId) -> Option<&SpaceSwitch> {
    switches
        .iter()
        .find(|s| s.control == control && s.labels.len() > 1)
}

/// How near a whole number a selector has to be for its control to count
/// as in that space outright.
const SETTLED: f64 = 1e-4;

/// The selector's value now. One with no value reads as the first space,
/// as the rig evaluates it.
fn selector(scene: &dyn Scene, switch: &SpaceSwitch) -> f64 {
    scene
        .attribute_value(switch.active)
        .and_then(|v| v.first().copied())
        .unwrap_or(0.0)
}

/// The space the control is in now, or `None` when its selector reads no
/// labelled space or is at a blend between two, which is in neither: both
/// are then left to switch to.
pub fn current_space(scene: &dyn Scene, switch: &SpaceSwitch) -> Option<usize> {
    let value = selector(scene, switch);
    let space = switch.space_index(value)?;
    ((value - space as f64).abs() < SETTLED).then_some(space)
}

/// What the chip calls the control's space: its name, or how far along a
/// blend to the next it is ("50% to cart").
fn space_text(scene: &dyn Scene, switch: &SpaceSwitch) -> String {
    if let Some(space) = current_space(scene, switch) {
        return switch.labels[space].clone();
    }
    let value = selector(scene, switch);
    let blend = (value.is_finite() && value > 0.0).then(|| {
        let to = switch.labels.get(value.floor() as usize + 1)?;
        Some(format!("{:.0}% to {to}", value.fract() * 100.0))
    });
    blend.flatten().unwrap_or_else(|| "blended".to_string())
}

/// The values that put the control in `space` without moving it: the
/// selector value, then that space's published row on every channel a
/// switch may write.
pub fn plan(
    scene: &mut dyn Scene,
    switch: &SpaceSwitch,
    space: usize,
) -> Result<Vec<(PathId, f64)>> {
    let control = scene.path_text(switch.control)?;
    let name = control.rsplit('/').next().unwrap_or("control").to_string();
    let missing = || {
        Error::new(
            Status::NotFound,
            format!("{name} publishes no match for space {space}"),
        )
    };
    if space >= switch.labels.len() {
        return Err(missing());
    }
    let property = scene.path_id(&format!("{control}.{}", SpaceSwitch::MATCH_VALUES))?;
    let values = scene.published_values(property).ok_or_else(missing)?;
    let start = space * SpaceSwitch::STRIDE;
    let row = values
        .get(start..start + SpaceSwitch::STRIDE)
        .filter(|row| row.iter().all(|v| v.is_finite()))
        .ok_or_else(missing)?;
    let mut out = vec![(switch.active, space as f64)];
    out.extend(
        switch
            .channels
            .iter()
            .zip(row)
            .filter(|(id, _)| id.is_valid())
            .map(|(id, v)| (*id, *v)),
    );
    Ok(out)
}

/// The undo label: "Switch hand_ctl to chest".
pub fn label(scene: &dyn Scene, switch: &SpaceSwitch, space: usize) -> String {
    let control = scene.path_text(switch.control).unwrap_or_default();
    let name = control.rsplit('/').next().unwrap_or("control");
    let space = switch.labels.get(space).map_or("space", |l| l.as_str());
    format!("Switch {name} to {space}")
}

/// Switches the control to `space`, matched, as one undo step. Keys the
/// current frame in the animate workspace, held to the switch's next key,
/// the frames before and after left as they were, and authors rest values in
/// the rig workspaces. Nothing is
/// authored when the rig published no match.
pub fn switch_space(
    scene: &mut dyn Scene,
    session: &mut Session,
    switch: &SpaceSwitch,
    space: usize,
) -> Result<()> {
    let values = plan(scene, switch, space)?;
    let switched = switch_keys::Switched {
        switch: switch.active,
        values,
    };
    let commands = switch_keys::commands(scene, session, &[switched]);
    let label = label(scene, switch, space);
    scene.apply(&Transaction {
        label: label.clone(),
        commands,
    })?;
    session.history.record(label);
    Ok(())
}

/// The tool. The marking menu sees only the session, so each draw reads
/// what the menu needs: the stage's switches when its structure changes,
/// and the lead control's current space every time.
#[derive(Default)]
struct Spaces {
    switches: Vec<SpaceSwitch>,
    epoch: Option<u64>,
    lead: Option<(PathId, Option<usize>)>,
}

impl Spaces {
    fn refresh(&mut self, scene: &mut dyn Scene, session: &Session) {
        if self.epoch != Some(session.structure_epoch) {
            self.epoch = Some(session.structure_epoch);
            self.switches = scene.space_switches();
        }
        self.lead = session.selection.lead().and_then(|lead| {
            let switch = switch_for(&self.switches, lead)?;
            Some((lead, current_space(scene, switch)))
        });
    }
}

impl Tool for Spaces {
    fn info(&self) -> &ToolInfo {
        &INFO
    }

    fn menu_items(&self, session: &Session) -> Vec<MenuItem> {
        let Some(lead) = session.selection.lead() else {
            return Vec::new();
        };
        let Some(switch) = switch_for(&self.switches, lead) else {
            return Vec::new();
        };
        // A press that opens the menu on a control also selects it, before
        // anything has drawn: the spaces are known, only not which it is in.
        let current = self
            .lead
            .filter(|(read, _)| *read == lead)
            .and_then(|(_, current)| current);
        let items = switch
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let text = if current == Some(i) {
                    format!("{label} (current)")
                } else {
                    label.clone()
                };
                MenuItem::new(&format!("{COMMAND}{i}"), &text)
            })
            .collect();
        vec![MenuItem::submenu("space_switch", "Space", items)]
    }

    fn on_command(&mut self, ctx: &mut ToolContext<'_>, command: &str) -> Result<bool> {
        let Some(space) = command
            .strip_prefix(COMMAND)
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return Ok(false);
        };
        self.refresh(ctx.scene, ctx.session);
        let Some(lead) = ctx.session.selection.lead() else {
            return Ok(true);
        };
        let Some(switch) = switch_for(&self.switches, lead).cloned() else {
            return Ok(true);
        };
        if current_space(&*ctx.scene, &switch) != Some(space) {
            switch_space(ctx.scene, ctx.session, &switch, space)?;
        }
        self.refresh(ctx.scene, ctx.session);
        Ok(true)
    }

    fn draw(&mut self, ctx: &mut ToolContext<'_>, viewport: &mut Viewport) -> Result<()> {
        self.refresh(ctx.scene, ctx.session);
        let Some(lead) = ctx.session.selection.lead() else {
            return Ok(());
        };
        let mut rows = Vec::new();
        if let Some(switch) = switch_for(&self.switches, lead) {
            rows.push(("space".to_string(), space_text(ctx.scene, switch)));
        }
        if let Some(space) = space_of(ctx.scene, lead) {
            let label = if space.is_valid() {
                ctx.scene.path_text(space)?
            } else {
                "rig".to_string()
            };
            rows.push((
                "rig space".to_string(),
                label.rsplit('/').next().unwrap_or(&label).to_string(),
            ));
        }
        if rows.is_empty() {
            return Ok(());
        }
        let name = ctx.scene.path_text(lead)?;
        let chip = Hud {
            title: name.rsplit('/').next().unwrap_or(&name).to_string(),
            rows,
            // The screen position of the control arrives with the pick
            // results in milestone 3; until then the chip sits top-left.
            anchor: Anchor::Beside(Vec2::new(
                viewport.rect.min.x + 24.0,
                viewport.rect.min.y + 48.0,
            )),
        };
        // What is behind the chip is not tapped through it, and the avar
        // HUD keeps off it.
        viewport.claims.push(chip.rect(viewport.rect));
        viewport.huds.push(chip);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::SelectMode;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;

    fn draw(tool: &mut Box<dyn Tool>, scene: &mut NullScene, session: &mut Session) -> Viewport {
        let mut viewport = Viewport::new(Box::new(NullRenderer::new(640, 360)), 640, 360);
        tool.draw(
            &mut ToolContext {
                session,
                scene,
                view: &Default::default(),
            },
            &mut viewport,
        )
        .unwrap();
        viewport
    }

    fn command(tool: &mut Box<dyn Tool>, scene: &mut NullScene, session: &mut Session, id: &str) {
        let handled = tool
            .on_command(
                &mut ToolContext {
                    session,
                    scene,
                    view: &Default::default(),
                },
                id,
            )
            .unwrap();
        assert!(handled, "{id}");
    }

    fn select_hand(scene: &mut NullScene) -> Session {
        let mut session = Session::new(scene.time_range());
        let hand = scene.path_id("/Rig/Arm_L/hand_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[hand]);
        session
    }

    #[test]
    fn chip_names_the_controls_space_and_rigexec_space() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let mut tool = tool();
        let viewport = draw(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.huds.len(), 1);
        assert_eq!(viewport.huds[0].title, "hand_ctl");
        assert_eq!(
            viewport.huds[0].rows,
            vec![
                ("space".to_string(), "world".to_string()),
                ("rig space".to_string(), "Clavicle_L".to_string()),
            ]
        );
    }

    #[test]
    fn the_space_ring_lists_the_spaces_with_the_current_one_marked() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let mut tool = tool();
        assert!(
            tool.menu_items(&session).is_empty(),
            "nothing before a draw"
        );
        draw(&mut tool, &mut scene, &mut session);
        let items = tool.menu_items(&session);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Space");
        let labels: Vec<&str> = items[0].children.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["world (current)", "clavicle", "chest"]);
        assert_eq!(items[0].children[2].id, "space_switch.2");

        // A control with no spaces gets no ring.
        let spine = scene.path_id("/Rig/Spine_ctl").unwrap();
        session.selection.apply(SelectMode::Replace, &[spine]);
        draw(&mut tool, &mut scene, &mut session);
        assert!(tool.menu_items(&session).is_empty());

        // The press that selects a control opens its menu before a draw:
        // the ring is there, with no space marked.
        let session = select_hand(&mut scene);
        let items = tool.menu_items(&session);
        let labels: Vec<&str> = items[0].children.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["world", "clavicle", "chest"]);
    }

    #[test]
    fn a_switch_authors_the_published_row_as_one_undo_step() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let switch = scene.space_switches().remove(0);
        let rows = scene
            .path_id("/Rig/Arm_L/hand_ctl.spaces:matchValues")
            .unwrap();
        let published: Vec<f64> = (0..18).map(|i| f64::from(i) * 0.5).collect();
        scene.publish(rows, published.clone());
        let t = session.time();
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        command(&mut tool, &mut scene, &mut session, "space_switch.2");

        assert_eq!(scene.value(switch.active, t), Some(&[2.0][..]));
        for (channel, value) in switch.channels.iter().zip(&published[12..18]) {
            assert_eq!(scene.value(*channel, t), Some(&[*value][..]));
        }
        assert_eq!(current_space(&scene, &switch), Some(2));
        assert_eq!(session.history.undo(), Some("Switch hand_ctl to chest"));

        // One undo takes it all back.
        scene.undo().unwrap();
        assert_eq!(current_space(&scene, &switch), Some(0));
        assert_eq!(scene.value(switch.channels[0], t), None);
    }

    #[test]
    fn a_blend_is_in_neither_of_its_spaces_and_can_land_on_either() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let switch = scene.space_switches().remove(0);
        let t = session.time();
        scene
            .apply(&Transaction {
                label: "Blend".into(),
                commands: vec![ovrig_core::Command::SetValues {
                    attribute: switch.active,
                    time: t,
                    values: vec![1.5],
                }],
            })
            .unwrap();
        let mut tool = tool();
        let viewport = draw(&mut tool, &mut scene, &mut session);
        assert_eq!(viewport.huds[0].rows[0].1, "50% to chest");
        let items = tool.menu_items(&session);
        assert!(items[0]
            .children
            .iter()
            .all(|i| !i.label.contains("current")));
        command(&mut tool, &mut scene, &mut session, "space_switch.2");
        assert_eq!(scene.value(switch.active, t), Some(&[2.0][..]));
        assert_eq!(current_space(&scene, &switch), Some(2));
    }

    #[test]
    fn a_later_switch_leaves_the_frames_before_it_in_their_space() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let switch = scene.space_switches().remove(0);
        session.set_time(session.range.start + 10.0);
        let t = session.time();
        scene.set_time(t).unwrap();
        // The key before goes on the active animation layer's curve.
        let layers = scene.anim_layers();
        let curve =
            crate::graph_editor::GraphEditor::layer_curve(&mut scene, &layers, switch.active)
                .flatten()
                .unwrap()
                .0;
        scene
            .apply(&Transaction {
                label: "Rest".into(),
                commands: vec![ovrig_core::Command::SetValues {
                    attribute: curve,
                    time: f64::NAN,
                    values: vec![0.0],
                }],
            })
            .unwrap();
        switch_space(&mut scene, &mut session, &switch, 2).unwrap();
        assert_eq!(scene.value(switch.active, t), Some(&[2.0][..]));
        assert_eq!(scene.value(curve, t - 1.0), Some(&[0.0][..]));
        // One undo takes both keys back.
        scene.undo().unwrap();
        assert_eq!(scene.value(switch.active, t), None);
        assert_eq!(scene.value(curve, t - 1.0), None);
    }

    #[test]
    fn picking_the_current_space_changes_nothing() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let mut tool = tool();
        draw(&mut tool, &mut scene, &mut session);
        command(&mut tool, &mut scene, &mut session, "space_switch.0");
        assert_eq!(session.history.undo_depth(), 0);
    }

    #[test]
    fn a_switch_in_a_rig_workspace_authors_rest_values() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        session.workspace = "rig.rig";
        let switch = scene.space_switches().remove(0);
        switch_space(&mut scene, &mut session, &switch, 2).unwrap();
        assert_eq!(scene.value(switch.active, f64::NAN), Some(&[2.0][..]));
        assert_eq!(session.history.undo(), Some("Switch hand_ctl to chest"));
    }

    #[test]
    fn a_missing_match_authors_nothing() {
        let mut scene = NullScene::new();
        let mut session = select_hand(&mut scene);
        let switch = scene.space_switches().remove(0);
        let rows = scene
            .path_id("/Rig/Arm_L/hand_ctl.spaces:matchValues")
            .unwrap();
        scene.publish(rows, vec![0.0; 6]);
        let err = switch_space(&mut scene, &mut session, &switch, 2).unwrap_err();
        assert_eq!(err.status, Status::NotFound);
        assert_eq!(current_space(&scene, &switch), Some(0));
        assert_eq!(session.history.undo_depth(), 0);
    }
}
