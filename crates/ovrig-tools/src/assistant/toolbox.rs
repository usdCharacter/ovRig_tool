//! What the assistant can look at and do.
//!
//! Every tool runs on the thread that has the stage, through the same
//! [`Scene`] the other tools use. Looking is always allowed. Changing
//! needs the console's Edits switch. `edit_stage` checks every edit before it
//! makes any; `edit_usda` takes any usda, for what has no command of its own.
//! Each call is one undo step.

use super::json::{obj, Json};
use super::png;
use super::server::Answer;
use crate::hand::Dial;
use crate::ToolContext;
use ovrig_core::{Command, SelectMode, Transaction};
use ovrig_render::raster::Image;
use ovrig_scene::Scene;
use ovrig_types::{ExecKind, LayerText, PathId, PrimInfo, TextLayer};
use ovrig_viewport::Viewport;

/// The most characters of text one answer holds.
const MOST_TEXT: usize = 24_000;
/// The most prims a search looks at.
const MOST_VISITS: usize = 50_000;
/// The most prims a search gives back.
const MOST_FOUND: usize = 200;
/// The most of a layer's text an edit takes, in bytes: it is parsed on the
/// thread that draws.
const MOST_USDA: usize = 4_000_000;
/// The lines of a layer one answer shows, and the most of each.
const USDA_LINES: usize = 160;
const USDA_WIDTH: usize = 240;
/// How wide a picture of the viewport is, at most.
const PICTURE: u32 = 1024;

/// Commands the assistant leaves to the user: a save writes their files.
pub const NEVER_RUN: [&str; 1] = ["file.save"];

/// Whether a command only changes what is shown, so that it may run with
/// Edits off.
pub fn only_shows(id: &str) -> bool {
    let (tool, rest) = id.split_once('.').unwrap_or((id, ""));
    match tool {
        "workspace" | "view" | "picker" | "exec_stack" | "profiler" | "gizmo" | "shape_editor"
        | "weights" => true,
        "playback" => rest != "key",
        "onion_skin" => !rest.starts_with("tangent") && !rest.starts_with("break"),
        "avar" => rest != "reset",
        "anim_layers" => rest == "toggle",
        "deformer_toggles" => rest == "panel",
        "graph_editor" => rest == "toggle" || rest == "dock" || rest.starts_with("frame"),
        "noodles" => ["layout", "frame", "frame_selected", "up", "enter"].contains(&rest),
        "subsets" => !["grow", "shrink"].contains(&rest),
        "file" => ["edit_text", "opinions"].contains(&rest),
        _ => false,
    }
}

/// What a step in the chat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It looked.
    Looked,
    /// It selected something or moved the time.
    Showed,
    /// It changed the stage.
    Changed,
    /// It could not.
    Failed,
}

/// A tool's answer, and the line the chat shows for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    /// What the model is told.
    pub answer: Answer,
    /// What sort of step it was.
    pub kind: Kind,
    /// The step in words.
    pub step: String,
}

pub(super) type Outcome = Result<(Answer, Kind, String), String>;

fn looked(text: String, step: impl Into<String>) -> Outcome {
    let text = if text.len() > MOST_TEXT {
        let end = (0..=MOST_TEXT)
            .rev()
            .find(|i| text.is_char_boundary(*i))
            .unwrap_or(0);
        format!("{}\n(cut here: ask for less)", &text[..end])
    } else {
        text
    };
    Ok((Answer::text(text), Kind::Looked, step.into()))
}

fn field(kind: &str, about: &str) -> Json {
    obj([("type", kind.into()), ("description", about.into())])
}

fn tool(name: &str, about: &str, fields: Vec<(&str, Json)>, required: &[&str]) -> Json {
    let fields = fields.into_iter().map(|(k, v)| (k.into(), v)).collect();
    let required: Vec<Json> = required.iter().map(|r| (*r).into()).collect();
    obj([
        ("name", name.into()),
        ("description", about.into()),
        (
            "inputSchema",
            obj([
                ("type", "object".into()),
                ("properties", Json::Obj(fields)),
                ("required", required.into()),
            ]),
        ),
    ])
}

/// The tools, as MCP describes them.
pub fn describe() -> Json {
    let path = || field("string", "Absolute prim path, such as /Shot/Arm/Rig/Hand");
    let list = |kind: &str| {
        obj([
            ("type", "array".into()),
            ("items", obj([("type", kind.into())])),
        ])
    };
    let op = ["set", "clear", "connect", "define", "remove", "active"];
    let op: Vec<Json> = op
        .into_iter()
        .chain(super::ops::OPS.iter().map(|(name, _)| *name))
        .map(Json::from)
        .collect();
    let edit = obj([
        ("op", obj([("type", "string".into()), ("enum", op.into())])),
        (
            "attribute",
            field(
                "string",
                "set, clear: its whole path, such as /Rig/Hand.avars:tx",
            ),
        ),
        ("values", list("number")),
        (
            "frame",
            field(
                "number",
                "set: the frame to key; without it, the default value",
            ),
        ),
        ("relationship", field("string", "connect: its path")),
        ("targets", list("string")),
        ("path", field("string", "define, remove, active: the prim")),
        ("type", field("string", "define: the prim type")),
        ("active", field("boolean", "active: on or off")),
    ]);
    let edit = obj([
        ("type", "object".into()),
        ("properties", edit),
        ("required", vec!["op".into()].into()),
    ]);
    let edits = obj([("type", "array".into()), ("items", edit)]);
    vec![
        tool(
            "stage_overview",
            "The open stage: workspace, frame and frame range, selection, rigs, layers and which one edits go to, and the root prims. Start here.",
            vec![],
            &[],
        ),
        tool(
            "list_prims",
            "The prims under a prim, as an indented outline.",
            vec![
                ("path", field("string", "Prim to list under; the whole stage without it")),
                ("depth", field("integer", "Levels to list, 1 to 6; 2 without it")),
            ],
            &[],
        ),
        tool(
            "find_prims",
            "Prims whose path holds some text, or whose type name does, or both.",
            vec![
                ("text", field("string", "Text in the prim's path, in any case")),
                ("type", field("string", "Text in the prim's type name, such as RigExecControl")),
            ],
            &[],
        ),
        tool(
            "get_prim",
            "A prim and its properties: type, value now, where the value comes from, connections and targets.",
            vec![
                ("path", path()),
                ("filter", field("string", "Only properties whose name holds this")),
            ],
            &["path"],
        ),
        tool(
            "list_controls",
            "The controls an animator poses, on the whole stage or under a prim.",
            vec![("path", field("string", "Rig or prim to look under"))],
            &[],
        ),
        tool(
            "get_control",
            "A control's avars: value now, unit, range, keys, and whether it can be set. Read it before posing.",
            vec![("path", path())],
            &["path"],
        ),
        tool(
            "rig_stack",
            "What a rig evaluates and in what order: each operation's type, prim and targets, whether it is enabled, and those the compile set aside with the reason.",
            vec![("path", field("string", "The rig; the first one without it"))],
            &[],
        ),
        tool(
            "view_picture",
            "A picture of the scene from the user's camera at the current frame, without the controls, handles and panels drawn over it, to check how something looks.",
            vec![],
            &[],
        ),
        tool(
            "select_prims",
            "Selects prims in the app, to show the user what you mean. An empty list clears the selection.",
            vec![(
                "paths",
                obj([
                    ("type", "array".into()),
                    ("items", obj([("type", "string".into())])),
                ]),
            )],
            &["paths"],
        ),
        tool(
            "set_frame",
            "Moves the timeline to a frame and stops playback.",
            vec![("frame", field("number", "The frame"))],
            &["frame"],
        ),
        tool(
            "set_value",
            "Sets one value on a control or any prim, as one undo step; with a frame it keys it there. Use this to pose a control.",
            vec![
                ("path", field("string", "The control or prim, such as /Shot/Arm/Rig/Hand")),
                ("name", field("string", "The avar or attribute, such as ty")),
                ("value", field("number", "The number")),
                ("frame", field("number", "The frame to key; without it, the default value")),
            ],
            &["path", "name", "value"],
        ),
        tool(
            "edit_stage",
            "Changes many things at once: values, keys, connections, prims, and with the other ops all that the app's tools edit, as one undo step. Nothing is changed if any edit is wrong. Send one of the other ops alone, such as {op: curve}, to be told its fields. For anything else use edit_usda.",
            vec![
                ("label", field("string", "A few words for the undo step, such as Raise the left arm")),
                ("edits", edits),
            ],
            &["label", "edits"],
        ),
        tool(
            "read_usda",
            "The usda text of the layer edits go to, from a prim on, with line numbers.",
            vec![
                ("path", field("string", "The prim to start at; the top of the layer without it")),
                ("layer", field("string", "Another layer, by its name in stage_overview")),
            ],
            &[],
        ),
        tool(
            "edit_usda",
            "Changes the scene by editing a layer's usda text: transforms, strings, materials, references, new prims with everything in them. Replaces old, which must be in the text once, with new. One undo step; text that does not parse changes nothing.",
            vec![
                ("label", field("string", "A few words for the undo step")),
                ("old", field("string", "Text to replace, exactly as in the layer without line numbers; empty to add new at the end of the layer")),
                ("new", field("string", "What to put there")),
                ("layer", field("string", "Another layer, by its name in stage_overview")),
            ],
            &["label", "old", "new"],
        ),
        tool(
            "list_ui",
            "What the user can do in the app right now: workspaces, tools and their state, every command with its place in the menu, hotkeys, and the panels you built. Use it to explain the app or to find a command to run.",
            vec![(
                "filter",
                field("string", "Only lines holding this, such as onion or graph; everything without it"),
            )],
            &[],
        ),
        tool(
            "run_command",
            "Runs one of the app's commands by its id from list_ui: switch workspace, open or close a tool's panel, change a setting, play. Some need a workspace or a selection first.",
            vec![("command", field("string", "The id, such as workspace.rig.graph or graph_editor.toggle"))],
            &["command"],
        ),
        tool(
            "show_panel",
            "Builds the user a small panel of their own over the viewport: controls for values, the camera and the time, buttons that select prims, run commands, edit the stage or work the app's own UI, and fields to pick a prim in the viewport with. Not to copy what the app has, such as its timeline: move that with change_ui. A panel with the same title is replaced, so give all of its items each time.",
            vec![
                ("title", field("string", "Its title")),
                ("side", field("string", "left, right, top or bottom: puts it all along that side of the viewport. Without it the panel floats")),
                ("frame", field("boolean", "false only when the user asks for one without the grip bar and x that every pane has: the user pulls it out and docks it by them")),
                ("items", items()),
            ],
            &["title", "items"],
        ),
        tool(
            "show_gizmo",
            "Puts a handle in the viewport at a prim, which the user drags to drive one of its numbers: a usdRig avar or a USD attribute. It previews live as it is dragged, and letting go is one undo step. A gizmo with the same title is replaced.",
            vec![
                ("title", field("string", "Its name, shown by it")),
                ("path", field("string", "The prim, or selected")),
                ("name", field("string", "What it drives, such as avars:sy or xformOp:translate")),
                ("shape", field("string", "arrow (drag along axis), ring (turn about axis, a degree at a time) or dot (drag up and down). Default arrow")),
                ("axis", field("string", "x, y or z, or -x, -y, -z. Default y. On a vector the arrow drives that component")),
                ("per", field("number", "How much the value changes per unit dragged, or per degree on a ring. Default 1")),
                ("min", field("number", "Least value")),
                ("max", field("number", "Most value")),
                ("at", field("string", "Another prim to put it at")),
                ("color", field("string", "#rrggbb")),
            ],
            &["title", "path", "name"],
        ),
        tool(
            "show_debug",
            "Shows live debug info at a prim in the viewport, made again every frame: values as evaluated now, what a rig publishes, and drawing. close_panel takes it away. One with the same title is replaced.",
            vec![
                ("title", field("string", "Its name")),
                ("path", field("string", "The prim, or selected")),
                ("show", obj([
                    ("type", "array".into()),
                    ("items", obj([("type", "string".into())])),
                    ("description", "Attribute or avar names, and any of: channels, position, speed, axes, box, trail, cache, timing".into()),
                ])),
                ("color", field("string", "#rrggbb")),
            ],
            &["title", "path", "show"],
        ),
        tool(
            "look_ui",
            "What is on the user's screen in the app now: every label with where it is, for use_ui. Look before you press.",
            vec![
                ("filter", field("string", "Only lines holding this")),
                ("picture", field("boolean", "A picture of the window instead, panels and all")),
                ("window", window()),
            ],
            &[],
        ),
        tool(
            "use_ui",
            "Works any control in the app as the user's own hand does: press, drag, scroll or type on panels, the timeline, the marking menu and the viewport, and press hotkeys. Prefer run_command, select_prims and edit_stage where they do it. Says what came of it.",
            hand_fields(),
            &["action"],
        ),
        tool(
            "change_ui",
            "Changes the app's own UI while it runs: takes away, moves, sizes, renames, recolours and adds. What is moved keeps all it does. Without a target says what there is to change. Lasts until the app closes.",
            vec![
                ("target", field("string", "A panel such as outliner, or the title of one you built; a control on it as file/Apply; view/undo; timeline; menu/ID; key/ctrl+d; theme/accent")),
                ("hide", field("boolean", "true takes it away, false puts it back")),
                ("label", field("string", "What it says instead")),
                ("color", field("string", "#rrggbb")),
                ("x", field("number", "Its left edge, 0 to 1 of the window, as look_ui gives them")),
                ("y", field("number", "Its top edge, 0 to 1")),
                ("side", field("string", "left, right, top or bottom, rather than x and y: a panel or the timeline docks there; at left or right the timeline's frames run top to bottom")),
                ("scale", field("number", "How many times its own size, 0.5 to 3")),
                ("under", field("string", "menu: the id of the ring to put it on, or top")),
                ("place", field("integer", "menu: its place on the ring, from 0")),
                ("command", field("string", "key, or a new menu item: the command it runs")),
                ("reset", field("boolean", "Puts the target back as it was, or everything without one")),
                ("filter", field("string", "Without a target: only lines holding this")),
            ],
            &[],
        ),
        tool(
            "set_app",
            "Sets the user's camera or the time: view.yaw, view.pitch, view.distance, view.fov, view.x, view.y, view.z (the point looked at), time.frame, time.start, time.end (what plays). Without a value says what they all are.",
            vec![
                ("name", field("string", "Such as view.yaw")),
                ("value", field("number", "The number")),
            ],
            &[],
        ),
        tool(
            "close_panel",
            "Closes a panel, gizmo or debug readout you built.",
            vec![("title", field("string", "Its title"))],
            &["title"],
        ),
    ]
    .into()
}

fn window() -> Json {
    field(
        "string",
        "A panel in a window of its own: text, opinions, outliner, graph, or built1 to built4 for yours; the main window without it",
    )
}

/// What `use_ui` takes.
fn hand_fields() -> Vec<(&'static str, Json)> {
    let acts = [
        "click",
        "double_click",
        "menu",
        "drag",
        "middle_drag",
        "hover",
        "scroll",
        "type",
        "key",
        "dock",
    ];
    let acts: Vec<Json> = acts.map(Json::from).into();
    vec![
        (
            "action",
            obj([
                ("type", "string".into()),
                ("enum", acts.into()),
                (
                    "description",
                    "menu opens the marking menu there; dock puts a panel, in a window or not, to left, right, top, bottom, top_left, top_right, bottom_left or bottom_right, or home without to".into(),
                ),
            ]),
        ),
        (
            "on",
            field(
                "string",
                "Where: a label on the screen, or a prim's path for its place in the viewport",
            ),
        ),
        ("x", field("number", "Or where, 0 to 1, from look_ui")),
        ("y", field("number", "0 to 1")),
        ("to", field("string", "drag: where to, as on; dock: the slot")),
        ("to_x", field("number", "drag: or where to, 0 to 1")),
        ("to_y", field("number", "0 to 1")),
        ("lines", field("number", "scroll: below 0 is down")),
        (
            "text",
            field("string", "type: the text, into the open field"),
        ),
        ("enter", field("boolean", "type: enter it; true without it")),
        ("key", field("string", "key: such as space, f or ctrl+z")),
        (
            "with",
            field(
                "string",
                "Held meanwhile: shift, ctrl, alt, step or grid, joined with +",
            ),
        ),
        ("window", window()),
    ]
}

/// What `show_panel` takes for the things on a panel.
fn items() -> Json {
    let kinds = ["slider", "switch", "button", "pick", "text"].map(Json::from);
    let path = || {
        let about = "The control or prim; or selected, for the one the user has selected at the time; or pick:LABEL, for the one a pick item holds; or app, for a name of set_app";
        ("path", field("string", about))
    };
    let name = || ("name", field("string", "The avar or attribute, such as ty"));
    let set = obj([path(), name(), ("value", field("number", "The number"))]);
    let set = obj([("type", "object".into()), ("properties", set)]);
    let item = obj([
        (
            "kind",
            obj([("type", "string".into()), ("enum", Vec::from(kinds).into())]),
        ),
        ("label", field("string", "What it says")),
        path(),
        name(),
        ("min", field("number", "slider: its low end; pick a range that suits the size of the scene, not the widest allowed. Leave min and max out with app")),
        ("max", field("number", "slider: its high end")),
        ("vertical", field("boolean", "slider: goes up and down, as suits a panel at the left or right side")),
        (
            "off",
            field("number", "switch: the value when off; 0 without it"),
        ),
        (
            "on",
            field("number", "switch: the value when on; 1 without it"),
        ),
        (
            "command",
            field("string", "button: a command id from list_ui"),
        ),
        (
            "select",
            obj([
                ("type", "array".into()),
                ("items", obj([("type", "string".into())])),
                ("description", "button: the prims it selects in the viewport, each as in path; empty to clear the selection".into()),
            ]),
        ),
        (
            "mode",
            field("string", "select: replace, add, toggle or remove; replace without it"),
        ),
        ("sets", obj([("type", "array".into()), ("items", set)])),
        (
            "edits",
            obj([
                ("type", "array".into()),
                ("items", obj([("type", "object".into())])),
                ("description", "button: edits as edit_stage takes them; a path in them may start with selected or pick:LABEL, such as selected.avars:tx".into()),
            ]),
        ),
        (
            "do",
            obj([
                ("type", "array".into()),
                ("items", obj([("type", "object".into())])),
                ("description", "button: what it does in the app's own UI, one after another, each as use_ui takes it".into()),
            ]),
        ),
    ]);
    let item = obj([
        ("type", "object".into()),
        ("properties", item),
        ("required", vec!["kind".into(), "label".into()].into()),
    ]);
    let about = "Top to bottom. slider and switch have a path and a name; text with a path and a name shows the value. button has one of command, sets: the values it sets, edits, do, or select: the prims it selects, with a command to run after if you like. pick is a field the user presses before clicking a prim in the viewport, which it then holds.";
    obj([
        ("type", "array".into()),
        ("description", about.into()),
        ("items", item),
    ])
}

/// The lines of `text` that hold `filter`, each under its heading.
pub fn sift(text: &str, filter: &str) -> String {
    let filter = filter.trim().to_lowercase();
    if filter.is_empty() {
        return text.to_string();
    }
    let (mut out, mut heading) = (String::new(), None);
    for line in text.lines() {
        if line.ends_with(':') {
            heading = Some(line);
        } else if line.to_lowercase().contains(&filter) {
            if let Some(heading) = heading.take() {
                out += &format!("{heading}\n");
            }
            out += &format!("{line}\n");
        }
    }
    if out.is_empty() {
        out = format!("Nothing holds {filter:?}. Without a filter everything is listed.");
    }
    out
}

/// Runs a tool.
pub fn call(
    ctx: &mut ToolContext<'_>,
    viewport: &mut Viewport,
    may_edit: bool,
    name: &str,
    arguments: &Json,
) -> Done {
    let outcome = match name {
        "stage_overview" => stage_overview(ctx),
        "list_prims" => list_prims(ctx, arguments),
        "find_prims" => find_prims(ctx, arguments),
        "get_prim" => get_prim(ctx, arguments),
        "list_controls" => list_controls(ctx, arguments),
        "get_control" => get_control(ctx, arguments),
        "rig_stack" => rig_stack(ctx, arguments),
        "view_picture" => view_picture(viewport),
        "select_prims" => select_prims(ctx, arguments),
        "set_frame" => set_frame(ctx, arguments),
        "set_app" => set_app(ctx, viewport, arguments),
        "set_value" | "edit_stage" | "edit_usda" if !may_edit => Err(
            "Editing is off. Tell the user what you would change, and that the Edits switch on the console (or /edits on) lets you."
                .into(),
        ),
        "set_value" => set_value(ctx, arguments),
        "edit_stage" => edit_stage(ctx, arguments),
        "read_usda" => read_usda(ctx, arguments),
        "edit_usda" => edit_usda(ctx, arguments),
        other => Err(format!("There is no tool {other}.")),
    };
    match outcome {
        Ok((answer, kind, step)) => Done { answer, kind, step },
        Err(why) => Done {
            step: format!("{}: {why}", name.replace('_', " ")),
            answer: Answer::failed(why),
            kind: Kind::Failed,
        },
    }
}

fn tail(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn text_of(scene: &dyn Scene, id: PathId) -> String {
    scene.path_text(id).unwrap_or_default()
}

fn names(scene: &dyn Scene, ids: &[PathId]) -> String {
    let paths: Vec<String> = ids.iter().map(|id| text_of(scene, *id)).collect();
    paths.join(", ")
}

pub(crate) fn prim_at(scene: &mut dyn Scene, path: &str) -> Result<PrimInfo, String> {
    scene
        .path_id(path)
        .ok()
        .and_then(|id| scene.prim_info(id))
        .ok_or_else(|| format!("There is no prim at {path:?}."))
}

fn prim_named(scene: &mut dyn Scene, arguments: &Json) -> Result<(String, PrimInfo), String> {
    let path = arguments.get("path").str().ok_or("path is missing.")?;
    Ok((path.to_string(), prim_at(scene, path)?))
}

fn line(prim: &PrimInfo) -> String {
    let mut out = format!("{} ({})", prim.name, prim.type_name);
    for (on, word) in [
        (prim.rig, "rig"),
        (!prim.active, "inactive"),
        (prim.instance, "instance"),
        (prim.arcs, "has arcs"),
    ] {
        if on {
            out += &format!(" [{word}]");
        }
    }
    out
}

fn stage_overview(ctx: &mut ToolContext<'_>) -> Outcome {
    let range = ctx.session.range;
    let mut out = format!(
        "Workspace: {}\nFrame: {} of {} to {} at {} fps\n",
        ctx.session.workspace,
        ctx.session.time(),
        range.start,
        range.end,
        range.fps
    );
    let selected = names(ctx.scene, ctx.session.selection.items());
    out += &format!(
        "Selected: {}\n",
        if selected.is_empty() {
            "nothing"
        } else {
            &selected
        }
    );
    let rigs = ctx.scene.rigs();
    out += &format!("Rigs: {}\n", names(ctx.scene, &rigs));
    out += "Layers, strongest first:\n";
    for layer in ctx.scene.layer_tree() {
        out += &format!("{}{}", "  ".repeat(layer.depth as usize + 1), layer.name);
        for (on, word) in [
            (layer.edit_target, "edits go here"),
            (layer.dirty, "unsaved"),
            (layer.muted, "muted"),
            (layer.missing, "missing"),
        ] {
            if on {
                out += &format!(" [{word}]");
            }
        }
        out += "\n";
    }
    out += "Root prims:\n";
    for prim in ctx.scene.prim_children(None) {
        out += &format!("  /{}, {} children\n", line(&prim), prim.children);
    }
    looked(out, "Looked at the stage")
}

fn list_prims(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let depth = arguments.get("depth").num().unwrap_or(2.0).clamp(1.0, 6.0) as usize;
    let root = match arguments.get("path").str() {
        None | Some("" | "/") => None,
        Some(path) => Some(prim_at(ctx.scene, path)?.path),
    };
    let mut out = String::new();
    let mut open: Vec<(PrimInfo, usize)> = Vec::new();
    let children = |scene: &mut dyn Scene, open: &mut Vec<_>, of: Option<PathId>, at: usize| {
        open.extend(scene.prim_children(of).into_iter().rev().map(|p| (p, at)));
    };
    children(ctx.scene, &mut open, root, 0);
    while let Some((prim, at)) = open.pop() {
        out += &format!("{}{}", "  ".repeat(at), line(&prim));
        let deeper = at + 1 < depth;
        if prim.children > 0 && !deeper {
            out += &format!(", {} children", prim.children);
        }
        out += "\n";
        if out.len() > MOST_TEXT {
            break;
        }
        if deeper && prim.children > 0 {
            children(ctx.scene, &mut open, Some(prim.path), at + 1);
        }
    }
    if out.is_empty() {
        out = "It has no children.".into();
    }
    let under = arguments.get("path").str().map_or("the stage", tail);
    looked(out, format!("Listed the prims under {under}"))
}

fn find_prims(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let wanted = |key: &str| arguments.get(key).str().unwrap_or("").to_lowercase();
    let (text, kind) = (wanted("text"), wanted("type"));
    if text.is_empty() && kind.is_empty() {
        return Err("Give text, type or both.".into());
    }
    let mut found = Vec::new();
    let mut visits = 0;
    let mut open = ctx.scene.prim_children(None);
    open.reverse();
    while let Some(prim) = open.pop() {
        visits += 1;
        if visits > MOST_VISITS || found.len() >= MOST_FOUND {
            break;
        }
        let path = text_of(ctx.scene, prim.path);
        if path.to_lowercase().contains(&text) && prim.type_name.to_lowercase().contains(&kind) {
            found.push(format!("{path} ({})", prim.type_name));
        }
        if prim.children > 0 {
            open.extend(ctx.scene.prim_children(Some(prim.path)).into_iter().rev());
        }
    }
    let mut out = match found.len() {
        0 => "None found.".to_string(),
        _ => found.join("\n"),
    };
    if !open.is_empty() {
        out += "\n(there may be more: narrow the search)";
    }
    let words = format!("{text} {kind}");
    looked(
        out,
        format!("Searched for {}: {} found", words.trim(), found.len()),
    )
}

fn get_prim(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let (path, prim) = prim_named(ctx.scene, arguments)?;
    let filter = arguments.get("filter").str().unwrap_or("").to_lowercase();
    let mut out = format!("{path}: {}, {} children\n", line(&prim), prim.children);
    for property in ctx.scene.properties(prim.path) {
        if !property.name.to_lowercase().contains(&filter) {
            continue;
        }
        out += &format!("{} {}", property.type_name, property.name);
        if !property.value.is_empty() {
            out += &format!(" = {}", property.value);
        }
        let source = property.source.label();
        if !source.is_empty() {
            out += &format!(" [{source}]");
        }
        if property.links > 0 {
            let links = ctx.scene.property_links(property.path);
            out += &format!(" -> {}", names(ctx.scene, &links));
        }
        out += "\n";
    }
    looked(out, format!("Read {}", prim.name))
}

fn list_controls(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let scope = match arguments.get("path").str() {
        None | Some("" | "/") => PathId::INVALID,
        Some(path) => prim_at(ctx.scene, path)?.path,
    };
    let controls = ctx.scene.controls(scope);
    let mut out = String::new();
    for control in &controls {
        out += &text_of(ctx.scene, *control);
        if !ctx.scene.control_drawn(*control) {
            out += " (a helper, not drawn)";
        }
        out += "\n";
    }
    if controls.is_empty() {
        out = "There are no controls there.".into();
    }
    looked(out, format!("Listed {} controls", controls.len()))
}

fn get_control(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let (path, prim) = prim_named(ctx.scene, arguments)?;
    let channels = ctx.scene.channels(prim.path);
    if channels.is_empty() {
        return Err(format!("{path} has no avars; get_prim reads any prim."));
    }
    let mut out = format!("{path}: {}\n", line(&prim));
    for channel in &channels {
        let source = ctx.scene.avar_source(channel.attribute);
        let value = ctx
            .scene
            .attribute_value(source)
            .and_then(|v| v.first().copied())
            .unwrap_or(channel.fallback);
        out += &format!("{} = {value}", channel.name);
        if !channel.unit.is_empty() {
            out += &format!(" {}", channel.unit);
        }
        if channel.limited {
            out += &format!(", {} to {}", channel.minimum, channel.maximum);
        }
        if channel.driven {
            out += ", driven by the rig: cannot be posed";
        } else if !channel.editable {
            out += ", not a number to set";
        }
        if channel.animated {
            let keys = ctx.scene.curve_keys(source);
            let shown: Vec<String> = keys
                .iter()
                .take(40)
                .map(|k| format!("{}: {}", k.time, k.value))
                .collect();
            out += &format!(", {} keys {{{}}}", keys.len(), shown.join(", "));
        }
        out += "\n";
    }
    looked(out, format!("Read the control {}", prim.name))
}

fn rig_stack(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let rig = match arguments.get("path").str() {
        Some(path) => prim_at(ctx.scene, path)?.path,
        None => *ctx
            .scene
            .rigs()
            .first()
            .ok_or("There is no rig on the stage.")?,
    };
    let path = text_of(ctx.scene, rig);
    let stack = ctx.scene.exec_stack(rig);
    if stack.is_empty() {
        return Err(format!(
            "{path} evaluates nothing, or is no rig. The rigs are: {}",
            names(ctx.scene, &ctx.scene.rigs())
        ));
    }
    let mut out = format!("{path}, {} operations\n", stack.len());
    for op in &stack {
        out += &match (op.kind, op.ordinal) {
            (ExecKind::Skipped, _) => "set aside".to_string(),
            (ExecKind::Solver, _) => "solver".to_string(),
            (_, Some(slot)) => format!("{slot}"),
            (_, None) => "-".to_string(),
        };
        out += &format!(" {} {}", op.type_name, text_of(ctx.scene, op.prim));
        if !op.targets.is_empty() {
            out += &format!(" -> {}", names(ctx.scene, &op.targets));
        }
        if !op.enabled {
            out += " [disabled]";
        }
        if !op.reason.is_empty() {
            out += &format!(" [{}]", op.reason);
        }
        out += "\n";
    }
    looked(out, format!("Read the stack of {}", tail(&path)))
}

fn view_picture(viewport: &mut Viewport) -> Outcome {
    let mut image = Image::default();
    viewport
        .read_scene(&mut image)
        .map_err(|e| format!("The viewport cannot be pictured: {e}"))?;
    Ok((
        pictured(&image),
        Kind::Looked,
        "Looked at the viewport".into(),
    ))
}

/// An answer that is a picture.
pub(super) fn pictured(image: &Image) -> Answer {
    let data = png::base64(&png::encode(&png::shrink(image, PICTURE)));
    let picture = obj([
        ("type", "image".into()),
        ("data", data.into()),
        ("mimeType", "image/png".into()),
    ]);
    Answer {
        content: vec![picture],
        failed: false,
    }
}

fn select_prims(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let mut prims = Vec::new();
    for path in arguments.get("paths").items() {
        let path = path.str().ok_or("paths holds prim paths.")?;
        prims.push(prim_at(ctx.scene, path)?);
    }
    let ids: Vec<PathId> = prims.iter().map(|p| p.path).collect();
    ctx.session.selection.apply(SelectMode::Replace, &ids);
    let step = match prims.as_slice() {
        [] => "Cleared the selection".to_string(),
        [one] => format!("Selected {}", one.name),
        many => format!("Selected {} prims", many.len()),
    };
    Ok((Answer::text("Selected."), Kind::Showed, step))
}

fn set_frame(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let frame = arguments.get("frame").num().ok_or("frame is missing.")?;
    ctx.session.playing = false;
    ctx.session.set_time(frame);
    let now = ctx.session.time();
    Ok((
        Answer::text(format!("The timeline is at frame {now}.")),
        Kind::Showed,
        format!("Went to frame {now}"),
    ))
}

fn set_app(ctx: &mut ToolContext<'_>, viewport: &mut Viewport, arguments: &Json) -> Outcome {
    let name = arguments.get("name").str().filter(|n| !n.is_empty());
    let value = arguments.get("value");
    let value = value.num().or_else(|| value.str()?.trim().parse().ok());
    let step = match (name, value) {
        (Some(name), Some(value)) => {
            Dial::named(name)?.set(value, ctx.session, viewport);
            Some(format!("Set {name} to {value}"))
        }
        (Some(name), None) => {
            Dial::named(name)?;
            None
        }
        (None, Some(_)) => return Err("name is missing, such as view.yaw.".into()),
        (None, None) => None,
    };
    let all = Dial::ALL.map(|(n, dial)| format!("{n} = {:.4}", dial.get(ctx.session, viewport)));
    let text = all.join("\n");
    match step {
        Some(step) => Ok((Answer::text(text), Kind::Showed, step)),
        None => looked(text, "Looked at the camera and the time"),
    }
}

/// The attribute a `set` writes, once it is sure the write would show.
pub(super) fn settable(scene: &mut dyn Scene, path: &str, count: usize) -> Result<PathId, String> {
    let (prim_path, name) = path
        .split_once('.')
        .ok_or_else(|| format!("{path:?} is no attribute path, such as /Rig/Hand.avars:tx."))?;
    let prim = prim_at(scene, prim_path)?.path;
    // ty is as good as avars:ty, when one channel alone ends so.
    let end = |name: &str| name.rsplit(':').next().unwrap_or(name).to_string();
    let channels = scene.channels(prim);
    let short: Vec<_> = channels
        .iter()
        .filter(|c| end(&c.name) == end(name))
        .collect();
    let channel = match (channels.iter().find(|c| c.name == name), short.as_slice()) {
        (Some(exact), _) => Some(exact.clone()),
        (None, [one]) => Some((*one).clone()),
        _ => None,
    };
    if let Some(channel) = channel {
        if channel.driven {
            return Err(format!(
                "{path} is driven by the rig, so setting it shows nothing. Pose the control that drives it."
            ));
        }
        if !channel.editable || count != 1 {
            return Err(format!("{path} takes one number."));
        }
        return Ok(scene.avar_source(channel.attribute));
    }
    let property = scene
        .properties(prim)
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("{prim_path} has no attribute {name}."))?;
    if property.relationship {
        return Err(format!("{path} is a relationship: use op connect."));
    }
    if property.links > 0 {
        return Err(format!(
            "{path} is connected, so its own value does not show. Set what it is connected to."
        ));
    }
    let holds = match property.components {
        0 => scene.attribute_value(property.path).map_or(0, |v| v.len()),
        n => n as usize,
    };
    match holds {
        0 => Err(format!(
            "{path} is a {}, which holds no number to set.",
            property.type_name
        )),
        n if n != count => Err(format!("{path} takes {n} numbers, not {count}.")),
        _ => Ok(property.path),
    }
}

/// The numbers a set gives. Small models write one number, a number in
/// quotes or `value` where a list is asked for; what is meant is plain.
pub(super) fn numbers(edit: &Json) -> Option<Vec<f64>> {
    let number = |v: &Json| {
        v.num()
            .or_else(|| v.str()?.trim().parse().ok())
            .filter(|n: &f64| n.is_finite())
    };
    let given = ["values", "value"]
        .iter()
        .map(|key| edit.get(key))
        .find(|v| !v.is_null())?;
    if let Some(one) = number(given) {
        return Some(vec![one]);
    }
    let listed = given.str().and_then(|text| Json::parse(text).ok());
    let all: Option<Vec<f64>> = listed
        .as_ref()
        .unwrap_or(given)
        .items()
        .iter()
        .map(number)
        .collect();
    all.filter(|v| !v.is_empty())
}

/// The command an edit asks for, once it is sure it makes sense.
pub(super) fn command(
    scene: &mut dyn Scene,
    edit: &Json,
    notes: &mut Vec<String>,
) -> Result<Command, String> {
    let word = |key: &str| {
        edit.get(key)
            .str()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("{key} is missing."))
    };
    // An edit with an attribute and numbers says what it is.
    let op = match edit.get("op").str().unwrap_or_default() {
        "" if numbers(edit).is_some() => "set",
        op => op,
    };
    match op {
        "set" => {
            let path = word("attribute")?;
            let values = numbers(edit)
                .ok_or("values is missing: a list of numbers, such as [3] or [0, 1, 0].")?;
            let attribute = settable(scene, path, values.len())?;
            let time = edit.get("frame").num();
            if time.is_none() && !scene.curve_keys(attribute).is_empty() {
                notes.push(format!(
                    "{path} has keys, which hide the default value just set: set it with a frame to see it."
                ));
            }
            Ok(Command::SetValues {
                attribute,
                time: time.unwrap_or(f64::NAN),
                values,
            })
        }
        "clear" => {
            let path = word("attribute")?;
            let (prim, name) = path
                .split_once('.')
                .ok_or("attribute is a path such as /Rig/Hand.avars:tx.")?;
            let prim = prim_at(scene, prim)?.path;
            let known = scene.properties(prim).into_iter().find(|p| p.name == name);
            let attribute = known.ok_or_else(|| format!("There is no attribute {path}."))?;
            Ok(Command::Clear {
                attribute: scene.avar_source(attribute.path),
            })
        }
        "connect" => {
            let path = word("relationship")?;
            let (prim, _) = path
                .split_once('.')
                .ok_or("relationship is a path such as /Rig/Aim.rigExec:targets.")?;
            prim_at(scene, prim)?;
            let mut targets = Vec::new();
            for target in edit.get("targets").items() {
                let target = target.str().ok_or("targets holds paths.")?;
                prim_at(scene, target.split('.').next().unwrap_or(target))?;
                targets.push(scene.path_id(target).map_err(|e| e.to_string())?);
            }
            Ok(Command::SetTargets {
                relationship: scene.path_id(path).map_err(|e| e.to_string())?,
                targets,
            })
        }
        "define" => {
            let (path, type_name) = (word("path")?, word("type")?);
            if prim_at(scene, path).is_ok() {
                return Err(format!("There is a prim at {path} already."));
            }
            if !scene.prim_types().iter().any(|t| t == type_name) {
                return Err(format!("There is no prim type {type_name}."));
            }
            Ok(Command::DefinePrim {
                path: path.into(),
                type_name: type_name.into(),
            })
        }
        "remove" => Ok(Command::RemovePrim {
            prim: prim_at(scene, word("path")?)?.path,
        }),
        "active" => Ok(Command::SetActive {
            prim: prim_at(scene, word("path")?)?.path,
            active: edit.get("active").bool().ok_or("active is missing.")?,
        }),
        other => super::ops::read(scene, other, edit),
    }
}

fn set_value(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let word = |key: &str| {
        let word = arguments.get(key).str().filter(|w| !w.is_empty());
        word.ok_or_else(|| format!("Nothing was changed. {key} is missing."))
    };
    let (path, name) = (word("path")?, word("name")?);
    let value = numbers(arguments).ok_or("Nothing was changed. value is a number.")?;
    // The path may have the attribute on it already, or the name the path.
    let prim = path.split('.').next().unwrap_or(path);
    let attribute = name.rsplit('.').next().unwrap_or(name);
    let frame = arguments.get("frame");
    let frame = frame.num().or_else(|| frame.str()?.trim().parse().ok());
    let shown: Vec<String> = value.iter().map(f64::to_string).collect();
    let mut label = format!("Set {} {attribute} to {}", tail(prim), shown.join(", "));
    let mut edit = vec![
        ("op".to_string(), Json::from("set")),
        (
            "attribute".to_string(),
            format!("{prim}.{attribute}").into(),
        ),
        (
            "values".to_string(),
            value.into_iter().map(Json::Num).collect::<Vec<_>>().into(),
        ),
    ];
    if let Some(frame) = frame {
        label += &format!(" at {frame}");
        edit.push(("frame".to_string(), Json::Num(frame)));
    }
    let edits: Json = vec![Json::Obj(edit)].into();
    edit_stage(ctx, &obj([("label", label.into()), ("edits", edits)]))
}

pub(super) fn edit_stage(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let label = arguments.get("label").str().unwrap_or("Assistant").trim();
    let label: String = label.chars().take(60).collect();
    let edits = arguments.get("edits").items();
    if edits.is_empty() {
        return Err("edits is an empty list.".into());
    }
    let mut notes = Vec::new();
    let mut commands = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        commands.push(
            command(ctx.scene, edit, &mut notes)
                .map_err(|why| format!("Nothing was changed. Edit {}: {why}", i + 1))?,
        );
    }
    let label = format!("Assistant: {label}");
    ctx.scene
        .apply(&Transaction {
            label: label.clone(),
            commands,
        })
        .map_err(|e| format!("Nothing was changed. {e}"))?;
    ctx.session.history.record(label.clone());
    let edits = match edits.len() {
        1 => "1 edit".to_string(),
        n => format!("{n} edits"),
    };
    let target = ctx.scene.layer_tree().into_iter().find(|l| l.edit_target);
    let layer = target.map_or(String::new(), |l| format!(" in {}", l.name));
    let mut said = format!("Done: {edits}{layer}, one undo step.");
    for note in notes {
        said += &format!("\n{note}");
    }
    let step = label.trim_start_matches("Assistant: ");
    Ok((
        Answer::text(said),
        Kind::Changed,
        format!("{step} ({edits}{layer})"),
    ))
}

/// The layer a call names, or the one edits go to.
fn text_layer(scene: &mut dyn Scene, named: &Json) -> Result<TextLayer, String> {
    let layers = scene.text_layers();
    let named = named.str().filter(|n| !n.is_empty());
    let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
    let names = names.join(", ");
    layers
        .into_iter()
        .find(|l| match named {
            Some(name) => l.name == name || l.identifier == name,
            None => l.edit_target,
        })
        .ok_or_else(|| format!("There is no such layer. There are: {names}"))
}

fn usda(scene: &mut dyn Scene, layer: &TextLayer, at: Option<&str>) -> Result<LayerText, String> {
    let read = scene
        .layer_text(&layer.identifier, at)
        .map_err(|e| e.message)?;
    if read.text.len() > MOST_USDA {
        return Err(format!(
            "{} is too large to work on as text. Use get_prim and edit_stage.",
            layer.name
        ));
    }
    Ok(read)
}

fn read_usda(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let layer = text_layer(ctx.scene, arguments.get("layer"))?;
    let path = arguments.get("path").str().filter(|p| !p.is_empty());
    let read = usda(ctx.scene, &layer, path)?;
    let mut out = format!("{}:\n", layer.name);
    let from = match (path, read.located) {
        (Some(path), None) => {
            out += &format!("({path} is not in this layer: this is its top)\n");
            0
        }
        (_, located) => located.map_or(0, |(line, _)| line.saturating_sub(1) as usize),
    };
    for (i, line) in read.text.lines().enumerate().skip(from).take(USDA_LINES) {
        // Mesh arrays are one line each, and no use to read.
        let shown: String = line.chars().take(USDA_WIDTH).collect();
        let cut = if shown.len() < line.len() {
            " ...(long line cut)"
        } else {
            ""
        };
        out += &format!("{}: {shown}{cut}\n", i + 1);
    }
    let rest = read.text.lines().count().saturating_sub(from + USDA_LINES);
    if rest > 0 {
        out += &format!("({rest} more lines: give a path further down)\n");
    }
    looked(out, format!("Read the text of {}", layer.name))
}

fn edit_usda(ctx: &mut ToolContext<'_>, arguments: &Json) -> Outcome {
    let layer = text_layer(ctx.scene, arguments.get("layer"))?;
    if !layer.writable {
        return Err(format!("{} cannot be edited.", layer.name));
    }
    let old = arguments.get("old").str().unwrap_or_default();
    let new = arguments.get("new").str().ok_or("new is missing.")?;
    let label = arguments.get("label").str().unwrap_or("Edit").trim();
    let label: String = label.chars().take(60).collect();
    let text = usda(ctx.scene, &layer, None)?.text;
    let text = match text.matches(old).count() {
        _ if old.is_empty() => format!("{}\n\n{new}\n", text.trim_end()),
        1 => text.replacen(old, new, 1),
        0 => return Err("Nothing was changed. old is not in the layer: copy it from read_usda, without the line numbers.".into()),
        n => return Err(format!("Nothing was changed. old is in the layer {n} times: give more of the lines around it.")),
    };
    let label = format!("Assistant: {label}");
    let changed = ctx
        .scene
        .apply_layer_text(&layer.identifier, &text, &label)
        .map_err(|e| {
            let line = text.lines().nth(e.line.saturating_sub(1) as usize);
            match line.filter(|_| e.line > 0) {
                Some(line) => {
                    let line: String = line.chars().take(USDA_WIDTH).collect();
                    let (at, why) = (e.line, &e.message);
                    format!("Nothing was changed. Line {at} does not parse: {why}\n{line}")
                }
                None => format!("Nothing was changed. {}", e.message),
            }
        })?;
    ctx.scene.settle();
    if changed == 0 {
        return Err("Nothing was changed: the text means what it did before.".into());
    }
    ctx.session.history.record(label.clone());
    let step = label.trim_start_matches("Assistant: ");
    Ok((
        Answer::text(format!("Done in {}, one undo step.", layer.name)),
        Kind::Changed,
        format!("{step} (in {})", layer.name),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovrig_core::Session;
    use ovrig_render::NullRenderer;
    use ovrig_scene::NullScene;

    struct Bench {
        scene: NullScene,
        session: Session,
        viewport: Viewport,
    }

    impl Bench {
        fn new() -> Bench {
            let scene = NullScene::new();
            let session = Session::new(scene.time_range());
            let viewport = Viewport::new(Box::new(NullRenderer::new(800, 450)), 800, 450);
            Bench {
                scene,
                session,
                viewport,
            }
        }

        fn call(&mut self, may_edit: bool, name: &str, arguments: &str) -> (String, Kind) {
            let view = self.viewport.view().clone();
            let mut ctx = ToolContext {
                session: &mut self.session,
                scene: &mut self.scene,
                view: &view,
            };
            let arguments = Json::parse(arguments).unwrap();
            let done = call(&mut ctx, &mut self.viewport, may_edit, name, &arguments);
            assert_eq!(done.answer.failed, done.kind == Kind::Failed);
            let text = done.answer.content[0].get("text").str().unwrap_or("");
            (text.to_string(), done.kind)
        }

        fn control(&mut self) -> String {
            let first = self.scene.controls(PathId::INVALID)[0];
            self.scene.path_text(first).unwrap()
        }
    }

    #[test]
    fn looking_says_what_is_there() {
        let mut bench = Bench::new();
        let control = bench.control();
        let (said, _) = bench.call(false, "stage_overview", "{}");
        assert!(said.contains("edits go here"), "{said}");
        let (said, _) = bench.call(false, "list_controls", "{}");
        assert!(said.contains(&control), "{said}");
        let (said, _) = bench.call(false, "find_prims", r#"{"type":"rigexeccontrol"}"#);
        assert!(said.contains(&control), "{said}");
        let path = format!(r#"{{"path":"{control}"}}"#);
        let (said, _) = bench.call(false, "get_control", &path);
        assert!(said.contains("avars:tx = "), "{said}");
        for (tool, arguments) in [("get_prim", path.as_str()), ("list_prims", "{}")] {
            assert_eq!(bench.call(false, tool, arguments).1, Kind::Looked, "{tool}");
        }
        let (_, kind) = bench.call(false, "get_prim", r#"{"path":"/Not/There"}"#);
        assert_eq!(kind, Kind::Failed);
    }

    #[test]
    fn edits_need_the_switch_and_are_one_undo_step() {
        let mut bench = Bench::new();
        let control = bench.control();
        let edits = format!(
            r#"{{"label":"Nudge","edits":[
                {{"op":"set","attribute":"{control}.avars:tx","values":[3],"frame":5}},
                {{"op":"set","attribute":"{control}.avars:ty","values":[4],"frame":5}}]}}"#
        );
        let (said, kind) = bench.call(false, "edit_stage", &edits);
        assert_eq!(kind, Kind::Failed);
        assert!(said.contains("Editing is off"));
        assert_eq!(bench.session.history.undo_depth(), 0);

        let (said, kind) = bench.call(true, "edit_stage", &edits);
        assert_eq!(kind, Kind::Changed, "{said}");
        assert_eq!(bench.session.history.undo_depth(), 1);
        assert_eq!(bench.session.history.undo(), Some("Assistant: Nudge"));
        let tx = bench.scene.path_id(&format!("{control}.avars:tx")).unwrap();
        assert!(bench.scene.curve_keys(tx).iter().any(|k| k.value == 3.0));
    }

    #[test]
    fn numbers_are_taken_as_a_small_model_writes_them() {
        for (given, want) in [
            (r#"{"values":[3]}"#, Some(vec![3.0])),
            (r#"{"values":3}"#, Some(vec![3.0])),
            (r#"{"value":"3"}"#, Some(vec![3.0])),
            (r#"{"values":"[1, 2]"}"#, Some(vec![1.0, 2.0])),
            (r#"{"values":["1","2"]}"#, Some(vec![1.0, 2.0])),
            (r#"{"values":[]}"#, None),
            (r#"{"values":["up"]}"#, None),
            (r#"{"values":"nan"}"#, None),
            ("{}", None),
        ] {
            assert_eq!(numbers(&Json::parse(given).unwrap()), want, "{given}");
        }
    }

    #[test]
    fn one_value_is_set_by_its_short_name() {
        let mut bench = Bench::new();
        let control = bench.control();
        for (n, name) in ["tx", "avars:tx", "avar:tx"].iter().enumerate() {
            let set = format!(
                r#"{{"path":"{control}","name":"{name}","value":{},"frame":"5"}}"#,
                n + 1
            );
            assert_eq!(bench.call(false, "set_value", &set).1, Kind::Failed);
            let (said, kind) = bench.call(true, "set_value", &set);
            assert_eq!(kind, Kind::Changed, "{said}");
            let tx = bench.scene.path_id(&format!("{control}.avars:tx")).unwrap();
            let keys = bench.scene.curve_keys(tx);
            assert!(keys.iter().any(|k| k.value == (n + 1) as f64), "{name}");
        }
        assert_eq!(bench.session.history.undo_depth(), 3);
        let wrong = format!(r#"{{"path":"{control}","name":"nope","value":1}}"#);
        assert_eq!(bench.call(true, "set_value", &wrong).1, Kind::Failed);
    }

    #[test]
    fn one_wrong_edit_changes_nothing() {
        let mut bench = Bench::new();
        let control = bench.control();
        let before = bench.scene.authored();
        for wrong in [
            r#"{"op":"set","attribute":"/Not/There.x","values":[1]}"#,
            r#"{"op":"define","path":"/New","type":"NoSuchType"}"#,
            r#"{"op":"set","attribute":"nonsense","values":[1]}"#,
            r#"{"op":"explode"}"#,
        ] {
            let edits = format!(
                r#"{{"label":"x","edits":[{{"op":"set","attribute":"{control}.avars:tx","values":[3]}},{wrong}]}}"#
            );
            let (said, kind) = bench.call(true, "edit_stage", &edits);
            assert_eq!(kind, Kind::Failed);
            assert!(said.starts_with("Nothing was changed. Edit 2"), "{said}");
        }
        assert_eq!(bench.scene.authored(), before);
        assert_eq!(bench.session.history.undo_depth(), 0);
    }

    #[test]
    fn usda_is_read_and_edited_as_one_undo_step() {
        let mut bench = Bench::new();
        let control = bench.control();
        let set = format!(
            r#"{{"label":"a","edits":[{{"op":"set","attribute":"{control}.avars:tx","values":[3]}}]}}"#
        );
        assert_eq!(bench.call(true, "edit_stage", &set).1, Kind::Changed);
        bench.session.history.clear();
        let layers = bench.scene.text_layers();
        let texts = layers.into_iter().map(|layer| {
            let text = bench.scene.layer_text(&layer.identifier, None).unwrap();
            (layer, text)
        });
        let (layer, text) = texts
            .into_iter()
            .find(|(_, text)| text.text.contains(" = "))
            .unwrap();
        let (said, kind) = bench.call(false, "read_usda", "{}");
        assert_eq!(kind, Kind::Looked, "{said}");
        assert!(said.contains("1: #usda 1.0"), "{said}");
        let edit = |old: &str, new: &str| {
            obj([
                ("label", "x".into()),
                ("old", old.into()),
                ("new", new.into()),
                ("layer", layer.name.clone().into()),
            ])
            .to_string()
        };
        let line = text.text.lines().find(|l| l.contains(" = ")).unwrap();
        let (kept, _) = line.rsplit_once("= ").unwrap();
        let change = edit(line, &format!("{kept}= 7.5"));
        assert_eq!(bench.call(false, "edit_usda", &change).1, Kind::Failed);
        for wrong in [edit("not in it", "x"), edit("\n", "x")] {
            assert_eq!(bench.call(true, "edit_usda", &wrong).1, Kind::Failed);
        }
        assert_eq!(bench.session.history.undo_depth(), 0);
        let (said, kind) = bench.call(true, "edit_usda", &change);
        assert_eq!(kind, Kind::Changed, "{said}");
        assert_eq!(bench.session.history.undo_depth(), 1);
        let after = bench.scene.layer_text(&layer.identifier, None).unwrap();
        assert!(after.text.contains("= 7.5"), "{}", after.text);
    }

    #[test]
    fn every_op_is_read_and_says_what_it_takes() {
        let mut bench = Bench::new();
        let control = bench.control();
        for (op, takes) in super::super::ops::OPS {
            let edit = format!(r#"{{"label":"x","edits":[{{"op":"{op}"}}]}}"#);
            let (said, kind) = bench.call(true, "edit_stage", &edit);
            assert_eq!(kind, Kind::Failed, "{op}");
            assert!(said.contains(takes), "{op}: {said}");
        }
        let mut read = |text: &str| {
            let edit = Json::parse(&text.replace("CTRL", &control)).unwrap();
            command(&mut bench.scene, &edit, &mut Vec::new()).unwrap()
        };
        assert!(matches!(
            read(
                r#"{"op":"curve","attribute":"CTRL.avars:tx","edit":"move","times":[1,5],"dt":2}"#
            ),
            Command::EditCurve { .. }
        ));
        assert!(matches!(
            read(r#"{"op":"curve","attribute":"CTRL.avars:tx","edit":"replace","keys":[[9,1],[1,0]]}"#),
            Command::EditCurve { edit: ovrig_types::CurveEdit::Replace { keys, .. }, .. } if keys[0].time == 1.0
        ));
        assert!(matches!(
            read(r#"{"op":"add_arc","path":"CTRL","kind":"reference","asset":"a.usda"}"#),
            Command::AddArc { arc, .. } if arc.scale == 1.0 && arc.asset == "a.usda"
        ));
        assert!(matches!(
            read(r#"{"op":"weight","path":"CTRL","edit":"values","points":[[3,0.5]]}"#),
            Command::Weight {
                edit: ovrig_types::WeightEdit::Sparse { .. },
                ..
            }
        ));
        assert!(matches!(
            read(r#"{"op":"subset","mesh":"CTRL","name":"a","edit":"create","values":[1,2]}"#),
            Command::Subset { .. }
        ));
        assert_eq!(
            read(r#"{"op":"time_range","start":1,"end":"48"}"#),
            Command::SetTimeRange {
                start: 1.0,
                end: 48.0
            }
        );
    }

    #[test]
    fn the_camera_and_the_time_are_set_and_said() {
        let mut bench = Bench::new();
        let (said, kind) = bench.call(false, "set_app", r#"{"name":"view.yaw","value":"90"}"#);
        assert_eq!(kind, Kind::Showed);
        assert!(said.contains("view.yaw = 90.0000"), "{said}");
        assert_eq!(bench.viewport.camera.yaw, 90.0);
        assert_eq!(bench.call(false, "set_app", "{}").1, Kind::Looked);
        let (_, kind) = bench.call(false, "set_app", r#"{"name":"view.roll","value":1}"#);
        assert_eq!(kind, Kind::Failed);
    }

    #[test]
    fn showing_selects_and_moves_the_time() {
        let mut bench = Bench::new();
        let control = bench.control();
        bench.call(
            false,
            "select_prims",
            &format!(r#"{{"paths":["{control}"]}}"#),
        );
        let lead = bench.session.selection.lead().unwrap();
        assert_eq!(bench.scene.path_text(lead).unwrap(), control);
        bench.session.playing = true;
        bench.call(false, "set_frame", r#"{"frame":7}"#);
        assert_eq!(bench.session.time(), 7.0);
        assert!(!bench.session.playing);
    }

    #[test]
    fn every_tool_described_can_be_called() {
        let mut bench = Bench::new();
        for tool in describe().items() {
            let name = tool.get("name").str().unwrap();
            if super::super::ANSWERS.contains(&name) {
                continue;
            }
            let (said, _) = bench.call(true, name, "{}");
            assert!(!said.contains("There is no tool"), "{name}");
        }
    }
}
