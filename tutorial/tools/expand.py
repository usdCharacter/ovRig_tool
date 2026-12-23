#!/usr/bin/env python3
"""Turns the lesson storyboards into one ovRig --script run that saves a frame
after every recorded step, plus the cursor/caption track and narration cues
that assemble.py needs.

    python3 tools/expand.py --calib calib.txt --frames D:/ovrig_frames \
        --out build storyboards/*.story

Writes build/course.script, build/track.json and build/narration.json.

Each recorded frame's record also says what the step on screen is, in
words (`step`: "Outliner: ShoulderCtrl > rest:tx = -0.046", "Right-click >
Add operator > Bind > Matrix", "Drag ElbowParent's sources pin onto
ElbowCtrl"), whether the pointer is doing something there (`act`: a press,
a drag, typing, a marking menu) and whether the frame is sped up or
played (`speed`, `still`). assemble.py --steps draws the step, and --zoom
moves in on what the pointer does.

Storyboard lines are ovRig script commands (see crates/ovrig-app/src/
script.rs) plus these directives:

    title: / summary:              lesson metadata for the page
    say: TEXT                      a narration cue at the next recorded frame;
                                   a ^ before a word starts the steps after
                                   the cue as that word is spoken (^ at the
                                   start: with the first word)
    caption: TEXT                  an on-screen caption for about two seconds
    card: LINE | LINE ...          a box of lines (a value sheet) on every
                                   frame from here until `card: off`; the
                                   first line is its heading
    step: TEXT                     the words for the step on screen from
                                   here, in place of the ones made up from
                                   the taps (taps on the scene and drags of
                                   a value keep them up)
    rec on | rec off               save frames from here, or stop
    hold N                         N recorded frames with no input
    dragby P DX DY [N] [mods]      a drag from point P by DX, DY (fractions)
    step N                         N frames forward with the right arrow, no caption
    tap|menuon world P ... as:NAME the scene's part under P, named in the
                                   step's words (_ for a space)
    speed N                        from here every Nth recorded frame is
                                   saved, so the video runs N times as fast,
                                   with "Nx speed" on screen; speed 1 ends it
    play N                         shows "Space" and steps N frames: playback
                                   runs on the wall clock, which saving every
                                   frame would make uneven, so it is stepped

    run: NAME                      the lessons after this go into build/NAME.script
                                   (one run of the app per starter shot)
    view: X0 Y0 Z0 X1 Y1 Z1        the shot's bounding box; with the front view
                                   (orbitfront) it places the cube on screen
    range: START END               the shot's frame range, for frame/slidekey
    cube: X Y                      where the cube's pivot, the middle of its
                                   base, is now (world units); upright, scale 1
    cubeat X Y RZ [RY W H]         the cube's pivot, Z turn, Y turn, width
                                   (sx) and height (sy) on the current
                                   frame, when a later pass comes back to it

Cube and timeline commands, worked out from view:, range: and calib.txt:

    orbitfront                     Alt-drag that turns the default camera
                                   (yaw 30, pitch 15) to a straight front view
    clickcube                      clicks the cube control's wire and selects it
    hovercube                      points at the cube control's wire
    scrub A B [N]                  drags along the ruler from frame A to B
    moveto X Y                     drags the move gizmo's centre box so the
                                   cube's pivot goes to X, Y (press W first)
    turn D                         drags round the rotate gizmo's blue Z ring D
                                   degrees, counterclockwise on screen (press E
                                   first)
    spin D                         drags across the rotate gizmo's ball, clear of
                                   its rings, so the trackball turns the cube D
                                   degrees about the vertical (press E first)
    scaleto W H                    drags the scale gizmo's red X handle, then
                                   its green Y handle, so the cube's width (sx)
                                   becomes W and its height (sy) H (press R
                                   first); key l, the gizmo's orientation, is
                                   tracked, so the handles are found along the
                                   cube's own axes in Object orientation
    frame N                        clicks frame N on the timeline's ruler
    slidekey A B [copy]            middle-drags the key mark at frame A to B
                                   (copy holds Shift, so it copies)
    rangeend N                     drags the playback range's end to frame N
    glide TARGET [N]               moves the pointer, no button down, to TARGET
                                   over N frames (default 14), so the video
                                   points at what the narration names. TARGET
                                   is X Y or $NAME, cube (the control's wire),
                                   pivot, ruler F, key F (frame F's key
                                   mark), range F, or gebar auto|spline|
                                   linear|flat|step (the graph editor's
                                   tangent buttons, 54 px apart, from
                                   GE_LINEAR)

$NAME stands for a point from the calibration file (NAME = x y); a single
number is read the same way (NAME = x).

Commands on things a panel names (Tool::target): the app finds them, so
nothing here has to know where they are. A frame they record is marked
"app" in track.json and gets its cursor from the run's log (the pointer a
`save` line prints): run tools/pointer_track.py on the log before
assemble.py.

    glide TOOL WHAT [N]            hovers to it over N frames (default 14),
                                   eased as glide is: `glide noodles
                                   node:ElbowCtrl`, `glide outliner
                                   value:ElbowCtrl.rest:tz`
    tap TOOL WHAT [N] [shift|ctrl] comes to it over N frames (default 8, 0
                                   for none), then presses and lets go,
                                   with those keys held: `tap outliner
                                   row:ElbowCtrl shift` adds the row to
                                   the selection
    doubletap TOOL WHAT [N]        comes to it over N frames (default 8),
                                   then double clicks, both clicks in one
                                   step: `doubletap noodles title:Control1`
                                   opens the rename box over that node's
                                   name, the old name selected
    menuon TOOL WHAT [N]           comes to it over N frames (default 14)
                                   and opens the marking menu on it, pinned:
                                   `menuon world -0.3,0,1` on a mesh
    wire TOOL FROM TO [N]          glides to FROM, presses, drags to TO over
                                   N frames (default 18) and lets go: a wire
                                   in the node graph, `wire noodles
                                   out:ElbowParent.rigExec:moves node:Elbow`
    typeslow TEXT                  types TEXT a couple of letters a frame,
                                   spaces and all, without Enter
    erase N                        presses Backspace N times, a frame each,
                                   under one "Backspace" caption: a tapped
                                   value opens with its old text, which
                                   goes before the new is typed

A glide to X Y after one of these goes there from wherever the app has
the pointer. TOOL is at (a point: `at X,Y`), world (a point of the scene
where the camera shows it: `world X,Y,Z`, or a control's path), file,
composition_arcs, layer_opinions, layer_stack, menu, noodles, outliner, subsets, view, weights or wrap. hoverto, dragto, presson,
releaseon, pull, write, until and require pass through as they are, but
for a $NAME word, which becomes its numbers from the calibration file
(`pull subsets field:radius $RADIUS_DX 0`). Checks (expect, keep, probe,
report, value) run with no frame saved for them, as they move nothing.
"""
import math
import argparse
import json
import os
import re
import sys

FPS_NOTE = "frames are shown at 30 per second by assemble.py"
CAPTION_FRAMES = 45
STEP_FRAMES = 150      # how long a step's words stay up, at most, unless replaced
# The marking menu's wedges, by id, as the app labels them.
WEDGES = {
    "more": "More", "workspace": "Workspace", "workspace.animate": "Animate",
    "workspace.rig.rig": "Rig: Rig", "workspace.rig.graph": "Rig: Graph",
    "workspace.rig.prim_layer": "Rig: Prim and Layer",
    "noodles.bring": "Bring in", "noodles.create": "Create node", "noodles.node": "Node",
    "noodles.enter": "Enter", "noodles.collapse": "Collapse", "noodles.frame": "Frame all",
    "noodles.view": "View", "noodles.layout": "Layout", "noodles.rename": "Rename",
    "operators.add": "Add operator", "operators.family.bind": "Bind",
    "operators.family.simulate": "Simulate", "operators.family.relax": "Relax",
    "operators.family.shape": "Shape",
    "operators.add.RigExecMatrixMover": "Matrix", "operators.add.RigExecClothMover": "Cloth",
    "operators.add.RigExecSurfaceBindingMover": "Wrap",
    "layer_stack": "Layers", "layer_stack.new": "New layer",
    "composition_arcs": "Arcs", "composition_arcs.add": "Add",
    "composition_arcs.add.0": "Add reference", "outliner.add_transform": "Add transform",
    "file": "File", "file.save": "Save", "file.new": "New scene",
}
# What the panels' buttons are called on screen, by target.
PANEL_WORDS = {
    ("subsets", "through"): "Subsets: Through", ("subsets", "grow"): "Subsets: Grow",
    ("subsets", "shrink"): "Subsets: Shrink", ("subsets", "close"): "Subsets: close",
    ("subsets", "rename"): "Subsets: Rename", ("touch_groups", "every"): "Touch groups: Every control",
    ("touch_groups", "close"): "Touch groups: close", ("wrap", "close"): "Wrap: close",
    ("wrap", "bind"): "Wrap: Bind", ("view", "undo"): "Undo",
    ("file", "name"): "New scene: click the name box",
}
KEY_LABELS = {
    "space": "Space", "home": "Home", "end": "End", "right": "Right arrow",
    "left": "Left arrow", ",": ", (previous key)", ".": ". (next key)",
    "escape": "Esc", "delete": "Delete", "ctrl+z": "Ctrl+Z",
    "ctrl+shift+z": "Ctrl+Shift+Z", "s": "S (set key)", "w": "W (move)",
    "e": "E (rotate)", "r": "R (scale)", "f": "F (frame)", "g": "G (graph editor)",
    "a": "A (frame all)", "t": "T (next tangent type)", "b": "B (break / unify)",
    "i": "I (insert key)", "l": "L (gizmo orientation)",
}
MODS = {"shift", "ctrl", "alt", "middle"}
# Tools whose panels name things for a script (Tool::target), and `at`.
TARGET_TOOLS = {"at", "avar", "composition_arcs", "file", "layer_opinions", "layer_stack", "menu", "noodles",
                "outliner", "touch_groups", "wrap", "subsets", "view", "weights", "world"}
# The cursor when the app, not this file, knows where the pointer is.
APP = "app"
KEY_LABELS.update({"tab": "Tab", "enter": "Enter", "backspace": "Backspace"})
# The step a key is, in words, where the key is the whole step.
KEY_STEPS = {"home": "Home: frame 1", "f": "F: frame the selection, or everything",
             "ctrl+z": "Ctrl+Z: undo", "escape": "Esc: close the menu",
             "space": "Space: play or stop"}

# Layout numbers read from the ovRig source; calib.txt can override any of
# them once they have been measured on the real window.
DEFAULTS = {
    "VIEW_W": 1600.0,      # viewport pixels across (the window's width)
    "VIEW_H": 804.0,       # viewport pixels down: 900 less the 96 px timeline
    "FOV": 35.0,           # OrbitCamera's vertical field of view, degrees
    "ORBIT_RATE": 0.3,     # degrees of yaw or pitch per pixel of Alt-drag
    "TL_X0": 0.0075,       # the ruler's first frame: the 12 px EDGE inset
    "TL_X1": 0.9925,       # the ruler's last frame
    "RULER_Y": 1.0137,     # middle of the 22 px ruler under the viewport
    "LANE_Y": 1.0373,      # middle of the first 16 px key lane
    "RANGE_Y": 1.1095,     # middle of the 16 px range bar at the bottom
    "VIEW_RING": 96.0,     # rotate gizmo's view ring radius, px (1.2 x 80)
    "WIRE": 1.15,          # the cube control's wire box, half-size in units
    "GIZMO": 80.0,         # gizmo handle length and ball radius, px
        "TOLERANCE": 8.0,      # how near a handle or ring a press must be, px
    "TAP_SLOP": 6.0,       # a pointer that moves less than this is a click
}
ORIENTATIONS = ["World", "Object", "Parent"]


def load_calib(path):
    points = {}
    if not path or not os.path.exists(path):
        return points
    for line in open(path, encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        m = re.match(r"([A-Za-z_][A-Za-z0-9_]*)\s*=\s*([-\d.]+)(?:\s+([-\d.]+))?$", line)
        if not m:
            sys.exit(f"calib: cannot read '{line}'")
        if m.group(3) is None:
            points[m.group(1)] = float(m.group(2))
        else:
            points[m.group(1)] = (float(m.group(2)), float(m.group(3)))
    return points


class Course:
    def __init__(self, frames_dir, points):
        self.frames_dir = frames_dir.rstrip("/\\")
        self.points = points
        self.lines = []          # the ovRig script
        self.track = {}          # segment -> list of frame records
        self.lessons = []        # metadata and cues, in order
        self.missing = set()
        self.seg = None
        self.rec = False
        self.speed, self.sped = 1, 0
        self.cursor = None
        self.down = False
        self.mods = []
        self.caption = None
        self.caption_left = 0
        # The step on screen in words (see describe), how many more
        # recorded frames it stays, and what a typed text goes into.
        self.step, self.step_left = None, 0
        self.step_at, self.step_by_hand = 0, False
        self.cmd_n = 0           # storyboard commands run so far
        self.frame = None        # the current frame, where the steps show it
        self.chain = []          # the marking menu's wedges so far
        self.field = None        # what the next typed text goes into
        self.many = 1            # how many controls that text goes into
        self.picked = []         # the outliner's selection, by name
        self.hidden = set()      # prims unticked in the outliner
        self.keyed = set()       # (prim, property) whose Set Type reads key
        self.acting = False      # typing: the pointer's spot is where it shows
        self.playing = False
        self.card = None         # the card on screen: its index in the lesson's cards
        self.pending_cues = []
        self.runs = {}
        self.run_name = None
        self.use_run("course")
        self.view = None
        self.frames = None
        self.cube = None         # the cube's pose: see set_cube
        self.orient = {}         # gizmo orientation per run of the app
        self.range_end = None

    def use_run(self, name):
        self.run_name = name
        self.lines = self.runs.setdefault(name, [])

    def num(self, name):
        v = self.points.get(name, DEFAULTS.get(name))
        if v is None:
            self.missing.add(name)
            return 0.0
        return v[0] if isinstance(v, tuple) else v

    # -- the front view and the timeline -----------------------------
    def to_screen(self, x, y):
        """Viewport fractions of a point in the z = 0 plane, seen from the
        front after ovRig framed the shot's box (frame_points_within)."""
        if not self.view:
            raise ValueError("view: is needed before cube commands")
        lo, hi = self.view[:3], self.view[3:]
        c = [(a + b) / 2 for a, b in zip(lo, hi)]
        r = max(0.5, math.dist(lo, hi) / 2)
        half = math.radians(self.num("FOV")) / 2
        dist = r * 1.25 / math.sin(half)
        w, h = self.num("VIEW_W"), self.num("VIEW_H")
        focal = (h / 2) / math.tan(half)
        ppu = focal / (dist - (0 - c[2]))
        px = w / 2 + (x - c[0]) * ppu
        py = h / 2 - (y - c[1]) * ppu
        fx, fy = self.points.get("CUBE_FIX", (0.0, 0.0))
        return px / w + fx, py / h + fy

    def set_cube(self, x, y, rz=0.0, ry=0.0, w=1.0, h=1.0):
        """The cube's pivot (the middle of its base), its Z and Y turns in
        degrees, its width (sx) and its height (sy)."""
        self.cube = {"x": x, "y": y, "rz": rz, "ry": ry, "w": w, "h": h}

    def up(self):
        """The cube's own up in the front view, world units, y up."""
        a = math.radians(self.cube["rz"])
        return -math.sin(a), math.cos(a)

    def centre(self):
        """The middle of the body: one unit times the height up from the
        pivot, along the cube's own up."""
        ux, uy = self.up()
        h = self.cube["h"]
        return self.cube["x"] + ux * h, self.cube["y"] + uy * h

    def wire_point(self):
        """A point on the wire box's right side, level with its middle."""
        c = self.cube
        cx, cy = self.centre()
        b = math.radians(c["ry"])
        half = self.num("WIRE") * c["w"] * (abs(math.cos(b)) + abs(math.sin(b))) * 0.97
        a = math.radians(c["rz"])
        return cx + half * math.cos(a), cy + half * math.sin(a)

    def pivot_screen(self):
        return self.to_screen(self.cube["x"], self.cube["y"])

    def orientation(self):
        return self.orient.get(self.run_name, "World")

    def pixels(self, dx, dy):
        return dx / self.num("VIEW_W"), dy / self.num("VIEW_H")

    def frame_x(self, n):
        if not self.frames:
            raise ValueError("range: is needed before frame commands")
        start, end = self.frames
        x0, x1 = self.num("TL_X0"), self.num("TL_X1")
        return x0 + (n - start) / max(1.0, end - start) * (x1 - x0)
    # -- helpers ------------------------------------------------------
    def point(self, word):
        if word.startswith("$"):
            name = word[1:]
            if name not in self.points:
                self.missing.add(name)
                return (0.5, 0.5)
            return self.points[name]
        return None

    def substitute(self, words):
        """The line with each $NAME word as its calibrated numbers."""
        out = []
        for word in words:
            point = self.point(word)
            if point is None:
                out.append(word)
            else:
                out.extend(f"{v:.4f}" for v in (point if isinstance(point, tuple) else (point,)))
        return " ".join(out)

    def numbers(self, words, count):
        """Reads `count` numbers, letting a $POINT stand for two."""
        out, rest = [], list(words)
        while len(out) < count:
            if not rest:
                raise ValueError("not enough numbers")
            w = rest.pop(0)
            p = self.point(w)
            if p is not None:
                out.extend(p)
            else:
                out.append(float(w))
        return out[:count], rest

    def emit(self, line, recorded=True):
        """One step of the app, then a saved frame when recording."""
        self.lines.append(line)
        skipped = False
        if self.rec and recorded and self.speed > 1:
            # Sped up: the steps all run, and every speed-th one is saved.
            self.sped += 1
            skipped = self.sped % self.speed != 0
        if not (self.rec and recorded) or skipped:
            if self.caption_left > 0:
                self.caption_left -= 1
            # Unrecorded setup, and a sped-up step that isn't saved, keep
            # the pace of a recorded step, whose save takes a frame of its
            # own: a tap one frame after the step before can find the
            # outliner not yet drawn anew. (A sped-up value tap right after
            # a Set Type once missed its field this way, and the Backspaces
            # meant for the field went to the outliner instead.)
            if not self.rec or skipped:
                self.lines.append("wait 1")
            return
        frames = self.track[self.seg]
        name = f"{self.frames_dir}/{self.seg}/f{len(frames):05d}.ppm"
        self.lines.append(f"save {name}")
        record = {
            "file": f"{self.seg}/f{len(frames):05d}.ppm",
            "cursor": None if self.cursor == APP else self.cursor,
            "down": self.down,
            "mods": list(self.mods),
            "caption": self.caption if self.caption_left > 0 else None,
        }
        if self.cursor == APP:
            record["app"] = True
        if self.pending_cues:
            record["cues"] = self.pending_cues
            self.pending_cues = []
            # A new line of narration: the step before it is done, unless
            # the command saving this frame is the one that set the step.
            if self.step_at != self.cmd_n:
                self.step_left = 0
        if self.speed > 1:
            record["speed"] = self.speed
        if self.speed > 1 or self.playing:
            # Sped-up and playing frames show no step (assemble.py); the
            # course page still lists it.
            record["still"] = True
        if self.step_left > 0 and self.step:
            record["step"] = self.step
        if self.down or self.acting:
            record["act"] = True
        if self.card is not None:
            record["card"] = self.card
        frames.append(record)
        if self.caption_left > 0:
            self.caption_left -= 1
        if self.step_left > 0:
            self.step_left -= 1

    def also(self):
        """The words for a value typed into many selected controls at once."""
        return {1: "", 2: " (both selected)"}.get(self.many, f" (all {self.many} selected)")

    def set_caption(self, text):
        self.caption, self.caption_left = text, CAPTION_FRAMES

    def set_step(self, text, by_hand=False):
        """The words for what the next frames do. A storyboard's own `step:`
        words (by_hand) stay through the drags they describe, and count from
        the command after them."""
        self.step, self.step_left = text, STEP_FRAMES
        self.step_at = self.cmd_n + 1 if by_hand else self.cmd_n
        self.step_by_hand = by_hand

    @staticmethod
    def describe(tool, what, mods=()):
        """A tap's target in the words on screen: `outliner row:ElbowCtrl`
        is "Outliner: ElbowCtrl"."""
        kind, _, name = what.partition(":")
        obj, _, attr = name.partition(".")
        held = "".join(f"{m.capitalize()}+" for m in mods)
        if (tool, kind) in PANEL_WORDS:
            return PANEL_WORDS[(tool, kind)]
        if tool == "outliner":
            # A row named by its parents (Index/ProxCtrl, where every
            # finger's control is ProxCtrl) is found by opening them.
            name, obj = name.replace("/", " > "), obj.replace("/", " > ")
            return {"row": f"Outliner: {held}click {name}",
                    "value": f"Outliner: {obj} > {attr}",
                    "settype": f"Outliner: {obj} > {attr} > Set Type",
                    "choice": f"Pick {name}",
                    "check": f"Outliner: tick {name}"}.get(kind)
        if tool == "noodles":
            return {"node": f"Click the {name} node",
                    "title": f"Double-click {name}'s name to rename it",
                    "fold": f"Fold {obj}'s {attr}",
                    "caret": f"Fold {name} to its name (its title's arrow)",
                    "crumb": f"Breadcrumbs: {name}"}.get(kind)
        if tool == "subsets":
            return {"row": f"Subsets: {name}", "add": f"Subsets: Add {name} subset",
                    "weight": f"Subsets: Weight with {name}", "pin": f"Subsets: Pin on {name}",
                    "eye": f"Subsets: show or hide {name}"}.get(kind)
        if tool == "touch_groups":
            return {"row": f"Touch groups: {name}",
                    "moves": f"Touch groups: Add the parts it moves"}.get(kind)
        if tool == "wrap":
            return {"row": f"Wrap: {name}", "eye": f"Wrap: show or hide {name}",
                    "pieces": "Wrap: the pieces"}.get(kind)
        if tool == "layer_stack":
            # A row in the layer tree makes that layer the edit target; a
            # name dropped under the Edits notch does the same anywhere. The
            # tap that drops the list is no step of its own: the pick says it.
            return {"row": f"Layers: click {name}",
                    "pick": f"Click the Edits notch, top right > {name}"}.get(kind)
        if tool == "menu" and kind == "row":
            return name
        if tool == "avar":
            return f"Avar HUD > {name}" if not attr else f"Avar HUD > {obj} > {attr}"
        return None

    def tapped(self, tool, what, mods=(), named=None):
        """Words for a tap: a wedge adds to the marking menu's path, a
        field remembers what the typing after it goes into, a tap on the
        scene keeps the step up (the cord ends tapped into a subset)."""
        kind, _, name = what.partition(":")
        if tool == "menu":
            label = WEDGES.get(name, name) if kind == "wedge" else name.replace("_", " ")
            self.chain.append(label)
            self.set_step(" > ".join(self.chain))
            # A wedge that opens a box to type in: Bring in, New layer, and
            # Add reference (whose file is typed first).
            self.field = " > ".join(self.chain) if label in ("Bring in", "New layer", "Add reference") else None
            return
        self.chain = []
        if tool == "world":
            if named:
                self.set_step(f"Tap {named}")
            elif self.step:
                self.step_left = STEP_FRAMES
            return
        words = self.describe(tool, what, mods)
        obj = name.partition(".")[0]
        many = len(self.picked) if obj in self.picked else 1
        also = {1: "", 2: " (both selected)"}.get(many, f" (all {many} selected)")
        if tool == "outliner" and kind == "row":
            if "shift" in mods:
                self.picked += [] if name in self.picked else [name]
            elif "ctrl" in mods:
                self.picked = [n for n in self.picked if n != name] + ([] if name in self.picked else [name])
            else:
                self.picked = [name]
        elif tool == "noodles" and kind in ("node", "title"):
            self.picked = [name]
        elif tool == "outliner" and kind == "check":
            # A tick shows a prim, an untick hides it.
            shown = name in self.hidden
            self.hidden ^= {name}
            words = f"Outliner: {'tick' if shown else 'untick'} {name} to {'show' if shown else 'hide'} it"
        elif tool == "outliner" and kind == "settype":
            # Set Type switches between key and default: say which it reads.
            key = (obj, name.partition(".")[2])
            self.keyed ^= {key}
            words = f"{words}, so it reads {'key' if key in self.keyed else 'default'}{also}"
        if tool == "outliner" and kind == "choice" and self.field:
            # A word picked from under a tapped value: that value's words.
            words = f"{self.field} = {name}{self.also()}"
        self.field, self.many = None, 1
        if tool == "outliner" and kind == "value":
            self.field, self.many = words, many
        elif tool == "subsets" and kind == "add":
            self.field = f"{words}, named"
        elif tool == "avar":
            self.field = words
        elif tool == "file" and kind == "name":
            self.field = "Type"
        elif tool == "noodles" and kind == "title":
            self.field = f"Rename {name}"
        if words:
            self.set_step(words)

    @staticmethod
    def fmt(x, y):
        return f"{x:.4f} {y:.4f}"

    # -- the gizmo's handles -------------------------------------------
    def rings(self):
        """The rotate gizmo's axis rings in the front view, as ellipses
        about the pivot: (half-width, half-height) in px. A ring seen edge
        on is a line, half-width or half-height 0."""
        size = self.num("GIZMO")
        b = math.radians(self.cube["ry"]) if self.orientation() == "Object" else 0.0
        return [(size * abs(math.sin(b)), size),   # X ring
                (size, 0.0),                       # Y ring, edge on
                (size * abs(math.cos(b)), size)]   # Z ring

    @staticmethod
    def ellipse_distance(p, a, b):
        best = float("inf")
        for i in range(720):
            t = math.radians(i / 2)
            best = min(best, math.dist(p, (a * math.cos(t), b * math.sin(t))))
        return best

    def spin_start(self):
        """A press point in px from the pivot, inside the ball and well
        clear of every ring and of the view ring."""
        tol = self.num("TOLERANCE")
        size = self.num("GIZMO")
        best, where = -1.0, None
        for dx in range(-50, 51, 5):
            for dy in range(-60, -14, 5):
                p = (dx, dy)
                if math.hypot(*p) > size * 0.8:
                    continue
                clear = min(self.ellipse_distance(p, a, b) for a, b in self.rings())
                if clear > best:
                    best, where = clear, p
        if best < tol * 2:
            raise ValueError("no clear place on the trackball")
        return where

    def handle_dir(self, axis=1):
        """A scale gizmo handle on screen, px per px, y down: axis 0 is X,
        1 is Y. Seen from the front, a turned cube's X handle under Object
        orientation is foreshortened by its Y turn."""
        if self.orientation() != "Object":
            # World, or Parent: the cube's parent is the unturned root.
            return (1.0, 0.0) if axis == 0 else (0.0, -1.0)
        ux, uy = self.up()
        if axis == 1:
            return ux, -uy
        b = math.cos(math.radians(self.cube["ry"]))
        return uy * b, ux * b

    def scale_to(self, w, h):
        """The X handle scales sx and the Y handle scales sy, each by the
        cursor's distance from the pivot over its distance at the press
        (gizmo.rs). Both presses sit 60 px out along their handle, so a few
        pixels of error in the pivot barely change the factor; the centre
        box is only 10 px each way and a press near the pivot makes the
        factor too coarse to hit a width. sz is left alone: it can't be
        seen from the front."""
        px, py = self.pivot_screen()
        c = self.cube
        reach = 0.75 * self.num("GIZMO")
        # Turned about Y under Object orientation, the X handle and the
        # blue Z handle lie along one line on screen. The HiveMind probe
        # (Dec 12) found that for a positive Y turn they point the same way
        # and the Z handle, in front, takes the press. So press X past the
        # Z handle's end where X is long enough; where it isn't (turns past
        # about 40 degrees), press L once for Parent (the root's axes: X runs
        # across the screen, Z at the camera), scale, and press L twice to
        # come back to Object.
        switched = False
        x_reach = reach
        if self.orientation() == "Object" and abs(w / c["w"] - 1) > 0.005:
            b = math.radians(c["ry"])
            x_len = self.num("GIZMO") * abs(math.cos(b))
            z_len = self.num("GIZMO") * abs(math.sin(b))
            clear = z_len + self.num("TOLERANCE") + 2
            if math.sin(b) > 0 and reach * abs(math.cos(b)) < clear:
                if clear <= x_len - 3:
                    x_reach = clear / abs(math.cos(b))
                else:
                    self.run("key l")
                    switched = True
        for axis, key, target in ((0, "w", w), (1, "h", h)):
            f = target / c[key]
            if abs(f - 1) <= 0.005:
                continue
            hx, hy = self.handle_dir(axis)
            if math.hypot(hx, hy) < 0.3:
                raise ValueError("the X handle points at the camera; scale before the turn")
            r = x_reach if axis == 0 else reach
            dx1, dy1 = self.pixels(hx * r, hy * r)
            dx2, dy2 = self.pixels(hx * r * f, hy * r * f)
            if abs(r * (f - 1)) * math.hypot(hx, hy) < self.num("TAP_SLOP") + 2:
                # A move under the 6 px tap slop is a click, not a drag
                # (ovrig-input), so go 10 px out first and come back: the
                # factor depends only on where the cursor ends.
                o = 10.0 if f >= 1 else -10.0
                n = math.hypot(hx, hy)
                ox, oy = self.pixels(hx / n * o, hy / n * o)
                self.pointer("press", px + dx1, py + dy1, [])
                for i in range(1, 7):
                    t = i / 6
                    self.pointer("move", px + dx1 + ox * t, py + dy1 + oy * t, [])
                ex, ey = px + dx1 + ox, py + dy1 + oy
                for i in range(1, 7):
                    t = i / 6
                    self.pointer("move", ex + (px + dx2 - ex) * t, ey + (py + dy2 - ey) * t, [])
                self.pointer("release", px + dx2, py + dy2, [])
                self.emit("wait 1")
            else:
                self.drag(px + dx1, py + dy1, px + dx2, py + dy2, 16, [])
            c[key] = target
        if switched:
            self.run("key l")
            self.run("key l")

    def glide_target(self, words):
        kind = words[0]
        rest = words[1:]
        if kind == "cube":
            x, y = self.to_screen(*self.wire_point())
        elif kind == "pivot":
            x, y = self.pivot_screen()
        elif kind in ("ruler", "key", "range"):
            row = {"ruler": "RULER_Y", "key": "LANE_Y", "range": "RANGE_Y"}[kind]
            x, y = self.frame_x(float(rest.pop(0))), self.num(row)
        elif kind == "gebar":
            order = ["auto", "spline", "linear", "flat", "step"]
            lx, ly = self.points["GE_LINEAR"]
            dx, _ = self.pixels(54.0 * (order.index(rest.pop(0)) - 2), 0)
            x, y = lx + dx, ly
        else:
            (x, y), rest = self.numbers(words, 2)
        count = int(rest[0]) if rest and rest[0].isdigit() else 14
        return x, y, count

    # -- things the app finds ------------------------------------------
    @staticmethod
    def shares(count, eased=True):
        """Each frame's share of what is left of the way: a pointer that
        goes its share each frame follows the eased (or straight) path from
        wherever it started, which only the app knows."""
        out, done = [], 0.0
        for i in range(1, count + 1):
            t = i / count
            if eased:
                t = t * t * (3 - 2 * t)
            out.append(1.0 if i == count else (t - done) / (1.0 - done))
            done = t
        return out

    def toward(self, step, tool, what, count, eased=True):
        for by in self.shares(count, eased):
            self.cursor = APP
            self.emit(f"{step} {tool} {what} {by:.4f}")

    def tap_on(self, tool, what):
        self.cursor, self.mods, self.down = APP, [], True
        self.emit(f"presson {tool} {what}")
        self.emit(f"releaseon {tool} {what}")
        self.down = False

    def type_slowly(self, text):
        """`write` keeps no space at either end, so a space goes in the
        middle of a chunk."""
        text = text.strip()
        i = 0
        while i < len(text):
            j = min(i + 2, len(text))
            while j < len(text) and (text[j - 1] == " " or text[j] == " "):
                j += 1
            self.emit(f"write {text[i:j]}")
            i = j

    # -- commands ------------------------------------------------------
    def pointer(self, phase, x, y, mods):
        self.cursor = [x, y]
        self.mods = mods
        if phase == "press":
            self.down = True
        word = " ".join(mods)
        self.emit(f"{phase} {self.fmt(x, y)} {word}".rstrip())
        if phase == "release":
            self.down = False

    def drag(self, x1, y1, x2, y2, count, mods):
        self.pointer("press", x1, y1, mods)
        for i in range(1, count + 1):
            t = i / count
            self.pointer("move", x1 + (x2 - x1) * t, y1 + (y2 - y1) * t, mods)
        self.pointer("release", x2, y2, mods)
        self.emit("wait 1")

    def run(self, line):
        words = line.split()
        head = words[0]
        self.cmd_n += 1
        if head in ("wait", "hold"):
            n = int(words[1])
            for _ in range(n):
                self.emit("wait 1", recorded=(head == "hold" or self.rec))
        elif head == "rec":
            self.rec = words[1] == "on"
            self.caption_left = 0
            # Steps taken off camera are not on screen.
            self.step_left = 0
        elif head == "click":
            (x, y), rest = self.numbers(words[1:], 2)
            mods = [w for w in rest if w in MODS]
            if words[1] in ("$VIEW_EMPTY", "$GRAPH_EMPTY"):
                self.set_step("Click empty space: nothing selected")
                self.picked = []
            self.pointer("press", x, y, mods)
            self.pointer("release", x, y, mods)
            self.emit("wait 1")
        elif head in ("press", "move", "release"):
            (x, y), rest = self.numbers(words[1:], 2)
            self.pointer(head, x, y, [w for w in rest if w in MODS])
        elif head == "hover":
            (x, y), _ = self.numbers(words[1:], 2)
            self.cursor = [x, y]
            self.emit(f"hover {self.fmt(x, y)}")
        elif head in ("drag", "dragby"):
            if head == "drag":
                (x1, y1, x2, y2), rest = self.numbers(words[1:], 4)
            else:
                (x1, y1, dx, dy), rest = self.numbers(words[1:], 4)
                x2, y2 = x1 + dx, y1 + dy
            count = 12
            if rest and rest[0].isdigit():
                count = int(rest.pop(0))
            if "alt" in rest:
                said = self.caption if self.caption_left > 0 and "drag" in (self.caption or "").lower() else None
                self.set_step(said or "Alt + drag: turn the view")
            self.drag(x1, y1, x2, y2, count, [w for w in rest if w in MODS])
        elif head == "menu":
            nums, _ = self.numbers(words[1:], 2 if len(words) <= 3 else 4)
            self.cursor = nums[-2:]
            self.set_caption("Right-click: marking menu")
            self.chain = ["Right-click empty space"]
            self.set_step(self.chain[0])
            self.down = True
            self.emit("menu " + " ".join(f"{n:.4f}" for n in nums))
            self.down = False
        elif head == "scroll":
            (x, y, n), _ = self.numbers(words[1:], 3)
            self.set_step("Mouse wheel: zoom")
            self.cursor = [x, y]
            self.emit(f"scroll {self.fmt(x, y)} {n:g}")
        elif head == "key":
            chord = words[1]
            quiet = len(words) > 2 and words[2] == "quiet"
            if not quiet:
                self.set_caption(KEY_LABELS.get(chord, chord.upper()))
            if chord == "tab":
                # Tab opens the new-node field at the pointer.
                self.field = "Tab, type"
                self.set_step("Tab: a new node, where the pointer is")
                self.acting = True
            elif chord in KEY_STEPS and not quiet:
                self.set_step(KEY_STEPS[chord])
            if chord == "home":
                self.frame = 1
            self.emit(f"key {chord}")
            self.emit("wait 1")
            self.acting = False
            if chord == "l":
                now = ORIENTATIONS.index(self.orientation())
                self.orient[self.run_name] = ORIENTATIONS[(now + 1) % 3]
        elif head == "step":
            n = int(words[1])
            if self.frame is not None:
                self.frame += n
                self.set_step(f"Right arrow {n} times: frame {self.frame}")
            else:
                self.set_step(f"Right arrow {n} times")
            for _ in range(n):
                self.emit("key right")
        elif head == "play":
            self.set_step("Space: play")
            if self.frame is not None:
                self.frame += int(words[1])
            self.set_caption("Space (play)")
            self.playing = True
            for _ in range(int(words[1])):
                self.emit("key right")
            self.playing = False
            self.set_caption("Space (stop)")
            self.emit("wait 1")
        elif head == "orbitfront":
            # OrbitCamera.orbit: yaw -= dx * rate, pitch += dy * rate.
            rate = self.num("ORBIT_RATE")
            dx, dy = self.pixels(30.0 / rate, -15.0 / rate)
            x, y = self.points.get("ORBIT", (0.25, 0.75))
            self.drag(x, y, x + dx, y + dy, 40, ["alt"])
        elif head == "clickcube":
            # The wire box's right edge at the cube's height, then a select
            # by name so a click that lands on the mesh still picks the control.
            x, y = self.to_screen(*self.wire_point())
            self.pointer("press", x, y, [])
            self.pointer("release", x, y, [])
            self.emit("select Cube")
            self.emit("wait 1")
        elif head == "hovercube":
            x, y = self.to_screen(*self.wire_point())
            self.cursor = [x, y]
            self.emit(f"hover {self.fmt(x, y)}")
        elif head == "scrub":
            a, b = float(words[1]), float(words[2])
            count = int(words[3]) if len(words) > 3 else 40
            y = self.num("RULER_Y")
            self.drag(self.frame_x(a), y, self.frame_x(b), y, count, [])
        elif head == "moveto":
            tx, ty = float(words[1]), float(words[2])
            x1, y1 = self.pivot_screen()
            x2, y2 = self.to_screen(tx, ty)
            steps = max(12, int(math.dist((x1, y1), (x2, y2)) * 120))
            self.drag(x1, y1, x2, y2, steps, [])
            self.cube["x"], self.cube["y"] = tx, ty
        elif head == "turn":
            # The blue Z ring, seen face on from the front: a circle of the
            # gizmo's size. Dragging round it turns about Z alone; the view
            # ring turns about the line to the eye, which tilts a cube that
            # sits off the middle of the view.
            deg = float(words[1])
            cx, cy = self.pivot_screen()
            ax, ay = self.rings()[2]
            def on_ring(a):
                dx, dy = self.pixels(ax * math.cos(math.radians(a)),
                                     -ay * math.sin(math.radians(a)))
                return cx + dx, cy + dy
            start = 60.0
            steps = max(12, int(abs(deg) / 3))
            self.pointer("press", *on_ring(start), [])
            for i in range(1, steps + 1):
                self.pointer("move", *on_ring(start + deg * i / steps), [])
            self.pointer("release", *on_ring(start + deg), [])
            self.emit("wait 1")
            self.cube["rz"] += deg
        elif head == "spin":
            # A press inside the ball and clear of every ring is the free
            # trackball; a sideways drag turns about the screen's vertical,
            # travel / (2 x radius) x 180 degrees (gizmo.rs).
            deg = float(words[1])
            px, py = self.pivot_screen()
            sx, sy = self.spin_start()
            travel = deg / 180.0 * 2.0 * self.num("GIZMO")
            dx, dy = self.pixels(sx, sy)
            ex, _ = self.pixels(sx + travel, sy)
            steps = max(12, int(abs(travel) / 3))
            self.drag(px + dx, py + dy, px + ex, py + dy, steps, [])
            self.cube["ry"] += deg
        elif head == "scaleto":
            self.scale_to(float(words[1]), float(words[2]))
        elif head == "frame":
            n = float(words[1])
            x = self.frame_x(n)
            self.set_caption(f"Frame {n:g}")
            self.pointer("press", x, self.num("RULER_Y"), [])
            self.pointer("release", x, self.num("RULER_Y"), [])
            self.emit("wait 1")
        elif head == "slidekey":
            a, b = float(words[1]), float(words[2])
            mods = ["middle"] + (["shift"] if "copy" in words[3:] else [])
            y = self.num("LANE_Y")
            self.drag(self.frame_x(a), y, self.frame_x(b), y, 20, mods)
        elif head == "rangeend":
            n = float(words[1])
            y = self.num("RANGE_Y")
            end = self.range_end if self.range_end is not None else self.frames[1]
            self.drag(self.frame_x(end), y, self.frame_x(n), y, 30, [])
            self.range_end = n
        elif head == "glide" and len(words) > 2 and words[1] in TARGET_TOOLS:
            count = int(words[3]) if len(words) > 3 else 14
            self.toward("hoverto", words[1], words[2], count)
        elif head == "glide" and self.cursor == APP:
            x, y, count = self.glide_target(words[1:])
            self.toward("hoverto", "at", f"{x:.4f},{y:.4f}", count)
            self.cursor = [x, y]
        elif head == "tap":
            # A hand comes to the thing before it presses: N frames (8 by
            # default, 0 for none) from wherever the pointer is.
            extra = words[3:]
            mods = [w for w in extra if w in ("shift", "ctrl", "alt")]
            named = next((w[3:].replace("_", " ") for w in extra if w.startswith("as:")), None)
            numbers = [w for w in extra if w not in mods and not w.startswith("as:")]
            count = int(numbers[0]) if numbers else 8
            if count and self.cursor is not None:
                self.toward("hoverto", words[1], words[2], count)
            self.tapped(words[1], words[2], mods, named)
            if mods:
                # Keys held: the app's tap takes them in one step.
                self.cursor, self.mods, self.down = APP, mods, True
                self.emit(f"tap {words[1]} {words[2]} {' '.join(mods)}")
                self.down, self.mods = False, []
            else:
                self.tap_on(words[1], words[2])
            self.emit("wait 1")
        elif head == "doubletap":
            # A double click: the hand comes to the thing, then both clicks
            # land in one step, as the app takes a double tap.
            count = int(words[3]) if len(words) > 3 else 8
            if count and self.cursor is not None:
                self.toward("hoverto", words[1], words[2], count)
            self.tapped(words[1], words[2])
            self.set_caption("Double-click")
            self.cursor, self.mods, self.down = APP, [], True
            self.emit(f"doubletap {words[1]} {words[2]}")
            self.down = False
            self.emit("wait 1")
        elif head == "menuon":
            tool, what = words[1], words[2]
            named = next((w[3:].replace("_", " ") for w in words[3:] if w.startswith("as:")), None)
            numbers = [w for w in words[3:] if not w.startswith("as:")]
            count = int(numbers[0]) if numbers else 14
            if count:
                self.toward("hoverto", tool, what, count)
            self.set_caption("Right-click: marking menu")
            on = self.describe(tool, what)
            if tool == "noodles" and what.startswith("node:"):
                on = f"the {what.split(':', 1)[1]} node"
            elif tool == "world":
                on = named or "the mesh"
            self.chain = [f"Right-click {on}" if on else "Right-click"]
            self.set_step(self.chain[0])
            self.cursor, self.mods, self.down = APP, [], True
            self.emit(f"menuon {tool} {what}")
            self.down = False
        elif head == "speed":
            self.speed, self.sped = max(1, int(words[1])), 0
            if self.speed > 1:
                self.caption, self.caption_left = f"{self.speed}x speed", 10 ** 9
            else:
                self.caption_left = 0
        elif head == "wire":
            tool, start, end = words[1], words[2], words[3]
            count = int(words[4]) if len(words) > 4 else 18
            self.chain = []
            a, b = start.partition(":")[2], end.partition(":")[2]
            if tool == "noodles":
                node, _, pin = a.partition(".")
                pin = pin.rpartition(":")[2]
                self.set_step(f"Drag {node}'s {pin} pin onto {b}")
            elif tool == "subsets":
                self.set_step(f"Subsets: drag {a} onto {b}")
            self.toward("hoverto", tool, start, 14)
            self.down, self.mods = True, []
            self.emit(f"presson {tool} {start}")
            self.toward("dragto", tool, end, count)
            self.emit(f"releaseon {tool} {end}")
            self.down = False
            self.emit("wait 1")
        elif head == "typeslow":
            text = line.split(None, 1)[1]
            if self.field == "Tab, type":
                self.set_step(f"Tab, type {text}, Enter")
            elif self.field == "Type":
                self.set_step(f"Type {text}, Enter")
            elif self.field and self.field.startswith("Rename "):
                # The old name is selected in the box: typing replaces it.
                self.set_step(f"Double-click {self.field[7:]}'s name, type {text}, Enter")
            elif self.field and " > " in self.field and self.field.startswith("Right-click"):
                self.set_step(f"{self.field}: {text}, Enter")
            elif self.field:
                self.set_step(f"{self.field} = {text}{self.also()}" if " > " in self.field
                              else f"{self.field} {text}")
            else:
                self.set_step(f"Type {text}")
            self.acting = True
            self.type_slowly(text)
            self.acting = False
        elif head == "erase":
            self.set_caption(KEY_LABELS["backspace"])
            self.acting = True
            for _ in range(int(words[1])):
                self.emit("key backspace")
            self.acting = False
        elif head in ("hoverto", "dragto", "presson", "releaseon", "pull"):
            self.cursor = APP
            if head == "pull" and len(words) > 2 and words[2].startswith("field:"):
                if not self.step_by_hand:
                    self.set_step(f"{words[1].capitalize()}: drag {words[2][6:].capitalize()} to the right")
                else:
                    self.step_left = STEP_FRAMES
            self.down = head in ("pull", "dragto", "presson")
            self.emit(self.substitute(words))
            self.down = False
        elif head in ("write", "until", "require"):
            self.emit(line)
        elif head == "glide":
            x, y, count = self.glide_target(words[1:])
            x0, y0 = self.cursor if self.cursor else (0.5, 0.5)
            for i in range(1, count + 1):
                t = i / count
                t = t * t * (3 - 2 * t)   # ease in and out, like a hand
                self.cursor = [x0 + (x - x0) * t, y0 + (y - y0) * t]
                self.emit(f"hover {self.fmt(*self.cursor)}")
        elif head == "cubeat":
            self.set_cube(*[float(w) for w in words[1:7]])
        elif head in ("command", "select", "workspace", "type", "resize"):
            if head == "select":
                self.picked = words[1:2]
            self.emit(line)
        elif head in ("report", "probe", "value", "expect", "keep"):
            self.emit(line, recorded=False)
        else:
            raise ValueError(f"unknown storyboard command '{head}'")

    def lesson(self, path):
        self.seg = os.path.splitext(os.path.basename(path))[0]
        self.track[self.seg] = []
        self.rec = False
        self.cursor = None
        self.speed, self.sped = 1, 0
        self.card, self.step, self.step_left, self.chain, self.field = None, None, 0, [], None
        self.step_by_hand, self.frame = False, None
        meta = {"id": self.seg, "cues": []}
        header_done = False
        for raw in open(path, encoding="utf-8"):
            line = raw.strip()
            if not line or line.startswith("#"):
                continue
            m = re.match(r"(title|summary|say|caption|card|step|run|view|range|cube):\s*(.*)$", line)
            if m:
                kind, text = m.groups()
                if kind == "run":
                    self.use_run(text.strip())
                    meta["run"] = text.strip()
                elif kind == "view":
                    self.view = [float(v) for v in text.split()]
                elif kind == "range":
                    self.frames = [float(v) for v in text.split()]
                    self.range_end = None
                elif kind == "cube":
                    x, y = [float(v) for v in text.split()][:2]
                    self.set_cube(x, y)
                elif kind == "say":
                    cue = {"id": f"{self.seg}_{len(meta['cues']):02d}"}
                    if "^" in text:
                        # ^ marks the word the steps start on.
                        before = len(text[:text.index("^")].split())
                        text = " ".join(text.replace("^", " ").split())
                        cue["at"] = round(before / max(1, len(text.split())), 3)
                    cue["text"] = text
                    meta["cues"].append(cue)
                    self.pending_cues.append(cue["id"])
                elif kind == "caption":
                    self.set_caption(text)
                elif kind == "step":
                    self.set_step(text.strip(), by_hand=True)
                elif kind == "card":
                    if text.strip() in ("", "off"):
                        self.card = None
                    else:
                        meta.setdefault("cards", []).append([t.strip() for t in text.split("|")])
                        self.card = len(meta["cards"]) - 1
                else:
                    meta[kind] = text
                continue
            if not header_done:
                self.lines.append(f"# ---- {self.seg}")
                header_done = True
            try:
                self.run(line)
            except (ValueError, TypeError) as e:
                sys.exit(f"{path}: {line}: {e}")
        if self.pending_cues:
            self.emit("wait 1")
        self.lessons.append(meta)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--calib", default="calib.txt")
    ap.add_argument("--frames", required=True, help="where the app saves frames")
    ap.add_argument("--out", default="build")
    ap.add_argument("stories", nargs="+")
    a = ap.parse_args()
    course = Course(a.frames, load_calib(a.calib))
    for path in sorted(a.stories):
        course.lesson(path)
    os.makedirs(a.out, exist_ok=True)
    lines = 0
    for name, run in course.runs.items():
        if not run:
            continue
        with open(os.path.join(a.out, f"{name}.script"), "w", encoding="utf-8") as f:
            f.write("# Generated by tools/expand.py; run with --size 1600x900.\n")
            f.write("\n".join(run) + "\n")
        lines += len(run)
        print(f"build/{name}.script: {len(run)} steps")
    with open(os.path.join(a.out, "track.json"), "w", encoding="utf-8") as f:
        json.dump(course.track, f)
    with open(os.path.join(a.out, "narration.json"), "w", encoding="utf-8") as f:
        json.dump(course.lessons, f, indent=1)
    frames = sum(len(v) for v in course.track.values())
    cues = sum(len(l["cues"]) for l in course.lessons)
    print(f"{lines} script lines, {frames} frames, {cues} narration cues")
    for seg in course.track:
        dirs = os.path.join(a.frames, seg)
        print(f"  frames for {seg} go to {dirs} (make it before the run)")
    if course.missing:
        print("calibration points still missing: " + ", ".join(sorted(course.missing)))
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
