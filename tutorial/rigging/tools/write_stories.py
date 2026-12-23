#!/usr/bin/env python3
"""Writes the eight rigging storyboards into DIR:

    python tutorial/rigging/tools/write_stories.py tutorial/rigging/storyboards

The lessons repeat the same few moves for every joint (make a control, type
its rest values, make its constraint, bring in the joint and wire them), so
they are written from here rather than by hand. Edit the narration or the
steps here and run it again; the .story files it writes are what
expand.py reads. The cord-end points are on the starter's CordStrips mesh,
two rows in from each plugged-in end, in world metres. The narrator is a
rigger new to ovRig, learning it as the lessons go.

The arm is split into layers, and each lesson writes into the right one:
the work file (CyborgArm_work.usda, the file ovRig opens) takes test poses,
keys and things switched off for a while; the asset (CyborgArm.usda) gathers
the geometry layer it starts with and the rig and deform layers the lessons
add, so the last lesson can reference the asset into a shot twice and mirror
one copy into a left arm."""
import os
import sys

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)

LOW = "world -0.011,0.060,0.243"   # the Core cord's lowest point, on its strip as it hangs
TUBE_LOW = "world -0.019,0.050,0.254"   # the Core cord's tube as it hangs, the upper half
# of its front: lower down, the strip's front edge pokes out and takes the tap

# Lesson 2's two Alt-drags that turn the camera onto the hand, as fractions
# of the 1600x790 viewport from calib.txt's VIEW_EMPTY. A drag of DX, DY
# turns the camera by -480 * DX degrees of yaw and 237 * DY of pitch.
VIEW_EMPTY_AT = (0.15, 0.10)
ORBIT_FIST = "0.25 0.0633"   # yaw 30 to -90 and pitch 15 to 30: the fingertips' side
ORBIT_OPEN = "0 0.1055"      # pitch 30 to 55: down along the open fingers


def back(orbit):
    """The drag that undoes `dragby $VIEW_EMPTY ORBIT`: from where it let go,
    the same distance the other way."""
    dx, dy = (float(v) for v in orbit.split())
    x, y = VIEW_EMPTY_AT
    return f"{x + dx:.4f} {y + dy:.4f} {-dx or 0:g} {-dy or 0:g}"


def made_name(kind):
    """What the graph names a node made with no name (noodles.rs create):
    its type without RigExec, or Class, or the class it is made from, and
    the first number free. Each lesson renames a node as soon as it is made,
    so 1 is always free."""
    return f"{kind}1"


# Lesson 3's tap spots, one for each cord end; taps.py checks that each lands on its end.
from taps import FORE, HAND, SOCKET, UPPER  # noqa: E402


class Story:
    def __init__(self):
        self.lines = []

    def add(self, *lines):
        self.lines.extend(lines)

    def say(self, text):
        self.lines.append(f"say: {text}")

    def enter(self, node):
        # With a node selected, Enter is a wedge on the menu's first ring.
        self.add(f"tap noodles node:{node}",
                 f"menuon noodles node:{node}",
                 "tap menu wedge:noodles.enter",
                 "hold 6")

    def make(self, spot, kind, name, rename=None):
        """Makes a node as a person does: Tab at the spot, the kind of node,
        Enter. It comes in named for its kind and a number (Control1), so a
        double-click on its name opens the rename box over it, the old name
        selected; the name typed replaces it, and Enter renames it.
        rename: narration for the double-click, said once the node is there."""
        auto = made_name(kind)
        self.add(f"glide ${spot}", "key tab", f"typeslow {kind}", "key enter", "hold 6")
        if rename:
            self.say(rename)
        self.add(f"doubletap noodles title:{auto} 12",
                 "require tool noodles renaming", "hold 6",
                 f"typeslow {name}", "key enter", "hold 4")

    def value(self, prim, prop, new, old=1):
        # old: how many characters the field opens with, to erase. Too many
        # is harmless (a Backspace at the start does nothing); too few
        # leaves text that will not parse.
        self.add(f"tap outliner value:{prim}.{prop}", f"erase {old}",
                 f"typeslow {new}", "key enter", "hold 3")

    def choose(self, prim, prop, word):
        # A token's value opens empty, the words its schema allows listed
        # under it; a tap on one sets it, on every selected prim.
        self.add(f"tap outliner value:{prim}.{prop}", "hold 8",
                 f"tap outliner choice:{word} 10", "hold 4")

    def bring(self, spot, joint):
        self.add(f"glide ${spot}", f"menu ${spot}", "tap menu wedge:noodles.bring",
                 f"typeslow {joint}", "key enter", "hold 4")

    def wire(self, src, pin, dst, check=True):
        # check: stop the run here if the wire wasn't made, rather than
        # lessons later when a control moves nothing (a drag let go over
        # the minimap once dropped the thumb's base joint this way).
        # seen: the graph says the drag was watchable from start to end:
        # both nodes whole on screen, at 100% or closer, the view still,
        # and the wire clear of the pane's edges, the minimap and other
        # nodes, and no word of either node's title under the pointer
        # (its arrow, or the ring a held button draws) where the drag is
        # let go or halfway there. A run that fails it stops here, before
        # anything is recorded past it.
        # drop: lets go on the target's title bar at the spot the graph
        # picks for that, clear of both titles' words.
        self.add(f"wire noodles out:{src}.rigExec:{pin} drop:{dst} 30", "hold 6")
        if check:
            self.add(f"expect tool noodles {src}.rigExec:{pin}>{dst}.(prim)")
        self.add(f"expect tool noodles seen:{src}.rigExec:{pin}>{dst}.(prim)")

    def collapse(self, node):
        # The caret on a node's title folds it to just its name.
        self.add(f"tap noodles caret:{node} 10", "hold 4")

    def fold(self, node, group="inputs"):
        # A tap on a group's header folds that group.
        self.add(f"tap noodles fold:{node}.{group} 10", "hold 4")

    def workspace(self, where, ws, more=True):
        # where: a $SPOT, or `noodles node:NAME` for a menu on a node. In
        # the graph with a node selected the ring has more than eight items
        # (its Enter and Node wedges), so Workspace, the menu's last item, is
        # under More.
        if where.startswith("$"):
            self.add(f"glide {where}", f"menu {where}")
        else:
            self.add(f"menuon {where}")
        if more:
            self.add("tap menu wedge:more")
        self.add("tap menu wedge:workspace", f"tap menu wedge:workspace.{ws}", "hold 10")

    def edits_to(self, layer):
        # The Edits notch, top right of the pane in every workspace but Rig:
        # Prim and Layer, shows the edit target; a tap drops the layers under
        # it, and a tap on one makes it the edit target and closes the list.
        self.add("tap layer_stack badge 12", "hold 6",
                 "expect tool layer_stack picker=open",
                 f"tap layer_stack pick:{layer} 10", "hold 6",
                 f"expect tool layer_stack target={layer} picker=none")

    def new_layer(self, name):
        # In Rig: Prim and Layer: a new layer inside the edit target, on top
        # (strongest); it becomes the edit target.
        self.add("glide $LAYER_EMPTY", "menu $LAYER_EMPTY", "tap menu wedge:layer_stack",
                 "tap menu wedge:layer_stack.new", "hold 8",
                 "expect tool layer_stack form=open",
                 f"typeslow {name}", "key enter", "hold 10",
                 f"expect tool layer_stack target={name}.usda form=none")

    def write(self, name):
        with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
            f.write("\n".join(self.lines) + "\n")


# The arm's layers. ovRig opens the work file; the asset gathers the others.
WORK = "CyborgArm_work.usda"     # test poses, keys, tubes off for a while
ASSET = "CyborgArm.usda"         # gathers the layers below; what a shot references
GEO = "CyborgArm_geo.usda"       # the geometry, as the course starts
RIG = "CyborgArm_rig.usda"       # lesson 1 adds it: controls, joints, wires, touch groups
DEFORM = "CyborgArm_deform.usda"   # lesson 3 adds it: subsets, movers, weights, cloth, wrap


# ---------------------------------------------------------------- lesson 1
s = Story()
s.add("title: Lesson 1: Controls for the arm",
      "summary: See the arm's layers and add a rig layer to its asset, so the rig is kept in a file of its own. Then step into the cyborg arm in the node graph, make a rig root, and build a control and a parent constraint for the shoulder, the elbow and the wrist, each driving its joint, turn each control into a ring that wraps the part it moves, and give the elbow a test bend.",
      "run: rig",
      "# The app opens in Rig: Graph on a scratch copy of starter/CyborgArm_work.usda,",
      "# the work file: its one sublayer is the asset, CyborgArm.usda, which gathers",
      "# CyborgArm_geo.usda. The edit target starts on the work file.",
      "# Setup, not recorded: let the arm load.",
      "wait 40",
      "rec on",
      "hold 10")
s.say("Hey! I'm pretty new to rigging, and I'm learning ovRig as I go. So come along while I rig this cyborg arm, using nothing but ovRig's own tools.")
s.add("hold 20")
s.say("First, a quick look around. ^On the left is the node graph. From what I've figured out so far, that's where a rig gets built, one node at a time.")
s.add("glide 0.27 0.45 16", "hold 6")
s.say("^And on the right is the outliner. It lists everything in the scene, and it's where I'll type in my numbers.")
s.add("glide outliner row:CyborgArm 16", "hold 8")
s.add("# Layers: one file for each kind of work, gathered by the asset.")
s.say("Before I build anything, here's a habit that pros swear by. Keep each kind of work in its own file, called a layer, and gather the layers together in one asset file. ^To see this arm's layers, I switch to the Rig: Prim and Layer workspace.")
s.workspace("$GRAPH_EMPTY", "rig.prim_layer", more=False)
s.say("^At the top is CyborgArm_work. That's my work file, the file ovRig opened, and it's just for me.")
s.add(f"glide layer_stack row:{WORK} 14", "hold 6")
s.say("^Inside it is CyborgArm, the asset. It has no parts of its own. It just gathers the arm's layers, and it's the file a shot will bring in.")
s.add(f"glide layer_stack row:{ASSET} 12", "hold 6")
s.say("^And inside that, CyborgArm_geo holds the arm's geometry. I won't change that one at all.")
s.add(f"glide layer_stack row:{GEO} 12", "hold 8")
s.say("The highlighted layer is the edit target. Every change I make gets written into that file, and right now, it's the work file.")
s.add("hold 12", f"expect tool layer_stack target={WORK}")
s.say("Controls are part of the rig, and every shot that uses this arm should get them. So they belong in the asset, in a layer of their own. ^I tap CyborgArm to make the asset the edit target,")
s.add(f"tap layer_stack row:{ASSET} 12", "hold 6", f"expect tool layer_stack target={ASSET}")
s.say("^then right-click empty space, open Layers, and pick New layer. I'll call it CyborgArm_rig.")
s.new_layer("CyborgArm_rig")
s.say("^It goes inside the asset, on top of the geometry, and it's the edit target now. So everything I build next is saved in CyborgArm_rig.")
s.add(f"glide layer_stack row:{RIG} 12", "hold 10")
s.say("So here's my rule for this whole course. If it's part of the rig that every shot should get, it goes in one of the asset's layers. If I'm only testing, or animating one shot, it goes in the work file.")
s.add("hold 20")
s.say("^Back to the graph.")
s.workspace("$LAYER_EMPTY", "rig.graph", more=False)
s.say("^Up in the corner, the Edits notch always shows which layer my changes go to. A tap on it lists the layers, so I can switch from any workspace.")
s.add("glide layer_stack badge 14", "hold 12", f"expect tool layer_stack target={RIG}")
s.say("Right now the graph shows the top of the scene, and the whole arm is just one node. To look inside, ^I select it, right-click, and pick Enter.")
s.enter("CyborgArm")
s.add("hold 6")
s.say("Inside are the arm's parts: the socket with its chain of joints, the stand, and the cords. ^Up here, the breadcrumbs show where I am. Tapping one climbs back out, which is great when I get lost.")
s.add("glide noodles crumb:CyborgArm 16", "hold 15")
s.add("# The rig root.")
s.say("Every rig starts with a root. I think of it as a folder that holds all the controls. ^To make a node, I point at an empty spot, press Tab, type the kind of node, Root, and press Enter.")
s.make("NODE_D", "Root", "Rig",
       "It comes in called Root1. ^To rename it, I double-click its name, type Rig over it, and press Enter.")
s.add("hold 6")
s.say("There's my root. ^I'll step inside it too.")
s.enter("Rig")
s.add("hold 6")
s.say("Before I add anything, ^I scroll in two notches. Bigger nodes mean I can actually read every name and pin as I wire things up.")
s.add("glide $ZOOM_AT 12", "caption: Scroll: zoom", "scroll $ZOOM_AT 1", "hold 4", "scroll $ZOOM_AT 1", "hold 10")
s.add("# The shoulder.")
s.say("Now the shoulder. A control is the handle an animator grabs to pose a joint. ^Same move as before: Tab, Control, Enter.")
s.make("NODE_A", "Control", "ShoulderCtrl",
       "^Then a double-click on Control1's name, and I call it ShoulderCtrl.")
s.add("hold 4")
s.say("Controls come with a lot of rows I won't need today. ^So I tap the little arrow on its title, and it folds right down to just its name.")
s.collapse("ShoulderCtrl")
s.say("A new control sits at the origin until you tell it where to rest. ^And look, the outliner already lists its properties right under it.")
s.add("glide outliner value:ShoulderCtrl.rest:tx 12", "hold 8")
s.say("Rest values are where a control sits when nothing's posed, and these put it right on the shoulder joint. ^Rest tx is minus 0.046,")
s.value("ShoulderCtrl", "rest:tx", "-0.046")
s.say("^rest tz is 1, one metre up,")
s.value("ShoulderCtrl", "rest:tz", "1")
s.say("^and rest ry is minus 90, which turns it to point down the arm.")
s.value("ShoulderCtrl", "rest:ry", "-90")
s.add("hold 8")
s.say("This surprised me at first: a control on its own doesn't move anything. To make the joint follow it, you add a parent constraint. ^Tab, ParentConstraint, Enter,")
s.make("NODE_B", "ParentConstraint", "ShoulderParent",
       "^and a double-click on its name to call it ShoulderParent.")
s.say("Its inputs group is long, and I won't touch it here. ^A tap on the inputs header folds that group away.")
s.fold("ShoulderParent")
s.say("^Now I drag from its sources pin onto the control. Now the constraint copies whatever the control does.")
s.wire("ShoulderParent", "sources", "ShoulderCtrl")
s.add("hold 4")
s.say("Next, it needs a joint to move. The joint lives over in the arm's chain, so ^I right-click an empty spot, pick Bring in, and type Shoulder.")
s.bring("NODE_C", "Shoulder")
s.say("That brings the shoulder joint in as a guest, so I can wire to it from here. ^I fold it down to its name too,")
s.collapse("Shoulder")
s.say("^and then the constraint's moves pin goes onto it.")
s.wire("ShoulderParent", "moves", "Shoulder")
s.add("hold 12")
s.add("# The elbow, inside the shoulder's control.")
s.say("Here's the trick for a chain: the elbow's control goes inside the shoulder's, so it rides along whenever the shoulder turns. ^So I step into ShoulderCtrl.")
s.enter("ShoulderCtrl")
s.say("^Tab, Control, Enter, a double-click to name it ElbowCtrl, and I fold it to its name.")
s.make("NODE_A", "Control", "ElbowCtrl")
s.collapse("ElbowCtrl")
s.say("Because it's inside, its rest values are measured from the shoulder's control. So all it needs is ^rest tz of 0.3, the length of the upper arm.")
s.value("ElbowCtrl", "rest:tz", "0.3")
s.say("^Then its constraint: Tab, ParentConstraint, renamed to ElbowParent, with its inputs folded and wired to the control,")
s.make("NODE_B", "ParentConstraint", "ElbowParent")
s.fold("ElbowParent")
s.wire("ElbowParent", "sources", "ElbowCtrl")
s.say("^and the elbow joint, brought in, folded, and wired to the moves pin.")
s.bring("NODE_C", "Elbow")
s.collapse("Elbow")
s.wire("ElbowParent", "moves", "Elbow")
s.add("hold 10")
s.add("# The wrist, inside the elbow's control.")
s.say("Same again for the wrist, one level deeper. I'm starting to get the hang of this. ^Into ElbowCtrl,")
s.enter("ElbowCtrl")
s.say("^and a new control, double-clicked and named WristCtrl, folded to its name.")
s.make("NODE_A", "Control", "WristCtrl")
s.collapse("WristCtrl")
s.say("^Rest tz is 0.258, the forearm's length,")
s.value("WristCtrl", "rest:tz", "0.258")
s.say("^and rest rz is minus 90, a quarter roll so it lines up with the hand.")
s.value("WristCtrl", "rest:rz", "-90")
s.say("^A new parent constraint, renamed WristParent, inputs folded, wired to the control,")
s.make("NODE_B", "ParentConstraint", "WristParent")
s.fold("WristParent")
s.wire("WristParent", "sources", "WristCtrl")
s.say("^and the wrist joint, brought in, folded and wired up.")
s.bring("NODE_C", "Wrist")
s.collapse("Wrist")
s.wire("WristParent", "moves", "Wrist")
s.add("hold 12")
s.add("# Rings an animator can read: what each control looks like, fixed with its guide settings.")
s.say("Before I bend anything, I want to see what these controls actually look like. ^I select ShoulderCtrl in the outliner, then Shift-tap ElbowCtrl and WristCtrl to add them.")
s.add("tap outliner row:ShoulderCtrl 12", "tap outliner row:ElbowCtrl 8 shift", "tap outliner row:WristCtrl 8 shift", "hold 6")
s.say("^Then I switch to the Rig workspace, where the arm is,")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("^and press F to frame the three of them.")
s.add("key f", "hold 10")
s.say("Hmm. That's not what a pro rig looks like. Each control is a huge circle, two metres across, and it lies flat along the arm instead of wrapping around it. An animator couldn't tell which one moves what.")
s.add("hold 40")
s.say("A control's look is set by its guide settings in the outliner. ^So, back to the Rig Graph workspace.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.say("All three are still selected, and here's a handy tip: whatever I set now goes to every one of them. ^First, guide plane normal. That's the axis that pokes through the middle of the circle. Tapping it lists the choices.")
s.add("tap outliner value:ShoulderCtrl.guide:planeNormal 12", "hold 20")
s.say("X, Y or Z. Z is the axis that runs down the bone, so ^Z makes the ring wrap around the arm.")
s.add("tap outliner choice:Z 10", "hold 6")
s.add('expect tool outliner guide:planeNormal="Z"')
s.say("The shape stays a circle. A ring is what animators expect on something that turns, like a shoulder or an elbow. ^Next, guide offset slides the ring along the bone. 0 0 0.05 moves it five centimetres down, off the joint and onto the part it turns.")
s.value("ShoulderCtrl", "guide:offset", "0 0 0.05", old=16)
s.add("expect tool outliner guide:offset=(0,0,0.05)")
s.say("The sizes are different for each one, so I set those one at a time. ^ShoulderCtrl first. Guide scale X and Y, 0.105, just wider than the upper arm.")
s.add("tap outliner row:ShoulderCtrl 10", "hold 4")
for axis in "XY":
    s.value("ShoulderCtrl", f"guide:scale{axis}", "0.105")
s.say("^ElbowCtrl gets 0.08, to fit around the forearm.")
s.add("tap outliner row:ElbowCtrl 10", "hold 4")
for axis in "XY":
    s.value("ElbowCtrl", f"guide:scale{axis}", "0.08")
s.say("^And WristCtrl gets 0.065 across and 0.045 up, a flat oval, because the hand is flat. Scale Z doesn't matter for a flat ring, so I leave it alone.")
s.add("tap outliner row:WristCtrl 10", "hold 4")
s.value("WristCtrl", "guide:scaleX", "0.065")
s.value("WristCtrl", "guide:scaleY", "0.045")
s.add("hold 8")
s.add("# A test bend, then a look at the rings posed and at rest.")
s.say("Now the moment of truth. Avars are the values an animator actually keys. This is only a quick test that I'll undo straight away, so I don't bother switching layers. ^I select ElbowCtrl and type 45 into avars ry, the elbow's bend.")
s.add("tap outliner row:ElbowCtrl 12")
s.value("ElbowCtrl", "avars:ry", "45")
s.say("^Back to the Rig workspace to see it.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("It works! The forearm lifts at the elbow, the hand comes along for the ride, and their rings ride along with them.")
s.add("hold 40")
s.say("^Undo puts it back to rest. And now it reads like a real rig: a ring around the upper arm turns the shoulder, one around the forearm turns the elbow, and the flat one around the hand turns the wrist. You can tell what each one moves just by looking.")
s.add("tap view undo 14", "hold 40")
s.say("Next time, I'll give that hand some fingers.")
s.add("hold 20")
s.write("01_arm_controls.story")

# ---------------------------------------------------------------- lesson 2
# One finger's chain is built once, as a class (a template prim: it is never
# posed itself), and each finger is a prim made from it, an inherit: it holds
# its own copy of everything in the class, with the class's wires pointing at
# its own controls, and keeps whatever is set on it, so each finger has its
# own rest values, joints, keys and rings. A change to the class reaches every
# finger that hasn't set that value itself.
CLASS = "Finger"
FINGERS = [
    # (name, joints, proximal rest values, mid tz, tip tz)
    ("Index", ("Index_Proximal", "Index_Middle", "Index_Distal"),
     [("rest:tx", "0.029"), ("rest:tz", "0.094"), ("rest:ry", "-5")], "0.042", "0.026"),
    ("Middle", ("Middle_Proximal", "Middle_Middle", "Middle_Distal"),
     [("rest:tx", "0.0095"), ("rest:tz", "0.098")], "0.046", "0.03"),
    ("Ring", ("Ring_Proximal", "Ring_Middle", "Ring_Distal"),
     [("rest:tx", "-0.0105"), ("rest:tz", "0.095"), ("rest:ry", "4")], "0.043", "0.028"),
    ("Pinky", ("Pinky_Proximal", "Pinky_Middle", "Pinky_Distal"),
     [("rest:tx", "-0.0295"), ("rest:tz", "0.087"), ("rest:ry", "9")], "0.034", "0.021"),
    ("Thumb", ("Thumb_Metacarpal", "Thumb_Proximal", "Thumb_Distal"),
     [("rest:tx", "0.03"), ("rest:ty", "-0.006"), ("rest:tz", "0.022"),
      ("rest:rx", "-26.9609"), ("rest:ry", "26.1681"), ("rest:rz", "-72.6498")], "0.04", "0.032"),
]
# The class's chain: each control inside the one before, as the arm's are.
LINKS = ("ProxCtrl", "MidCtrl", "TipCtrl")
INSIDE = ("ProxCtrl", "ProxCtrl/MidCtrl", "ProxCtrl/MidCtrl/TipCtrl")


def ctrls_of(finger):
    """A finger's three controls, as scripts and the outliner name them: by
    the finger, since every finger's are called the same."""
    return [f"{finger}/{inside}" for inside in INSIDE]


def parent_name(ctrl):
    return ctrl.replace("Ctrl", "Parent")


SPED = 4  # how much faster the fingers after the index play


def finger_card(spec):
    """The box of a sped-up finger's names and numbers, under the picture
    while it is made: a row per control, its rest values and its joint
    (cells split by ;, see assemble.py)."""
    name, joints, prox, mid, tip = spec
    what = "Thumb" if name == "Thumb" else f"{name} finger"
    lines = [f"{what}, {SPED}x speed: Tab, {CLASS} {name} inside WristCtrl, then the index finger's steps with these numbers"]
    values = ", ".join(f"{prop.split(':')[1]} {v}" for prop, v in prox)
    lines.append(f"{name} > ProxCtrl ; rest {values} ; ProxParent moves {joints[0]}")
    lines.append(f"{name} > ProxCtrl > MidCtrl ; rest tz {mid} ; MidParent moves {joints[1]}")
    lines.append(f"{name} > ... > MidCtrl > TipCtrl ; rest tz {tip} ; TipParent moves {joints[2]}")
    return "card: " + " | ".join(lines)


def finger(s, n, spec, talk):
    """One finger made from the class, given its numbers and its joints.
    talk: narrate every step (the index finger)."""
    name, joints, prox, mid, tip = spec
    ctrls = ctrls_of(name)
    if not talk:
        s.add(finger_card(spec))
    if talk:
        s.say(f"To make a finger from the class, I press Tab and type the class's name instead of a kind of node. ^{CLASS}, and Enter.")
    s.make(f"FINGER_{n}", CLASS, name,
           f"It comes in as {CLASS}1. ^A double-click on its name, and I call it {name}." if talk else None)
    if talk:
        s.say(f"The new node is teal like the class, and under its name it says instance of {CLASS}. ^Let's look inside.")
        s.add("hold 10")
    s.enter(name)
    if talk:
        s.say("Everything I built in the class is already here: the control, its constraint, and the wire between them. These belong to the index finger, so whatever I set in here is for this finger alone.")
        s.add("hold 20")
        s.say("^I click ProxCtrl to select it. From the wrist, the index knuckle rests ^0.029 across, 0.094 along the hand, and turned minus 5 degrees, so the knuckles fan out a little.")
    s.add("tap noodles node:ProxCtrl 10", "hold 4")
    for prop, v in prox:
        s.value(ctrls[0], prop, v)
    if talk:
        s.say(f"The class can't know which bones a finger moves, so each finger gets its own. ^I bring in {joints[0]}, fold it, and wire the constraint's moves pin to it.")
    s.bring("FINGER_JOINT", joints[0])
    s.collapse(joints[0])
    s.wire("ProxParent", "moves", joints[0])
    for level, (joint, tz) in enumerate(((joints[1], mid), (joints[2], tip))):
        ctrl = LINKS[level + 1]
        if talk and level == 0:
            s.say("^Into ProxCtrl, for the middle knuckle.")
        if talk and level == 1:
            s.say(f"^And one more level for the fingertip: TipCtrl rests {tip} along, and moves {joints[2]}.")
        s.enter(LINKS[level])
        if talk and level == 0:
            s.say(f"^MidCtrl rests {mid} further along, and its constraint moves {joints[1]}.")
        s.add(f"tap noodles node:{ctrl} 10", "hold 4")
        s.value(ctrls[level + 1], "rest:tz", tz)
        s.bring("FINGER_JOINT", joint)
        s.collapse(joint)
        s.wire(parent_name(ctrl), "moves", joint)
    if talk:
        s.say("That's the index finger! ^I tap WristCtrl in the breadcrumbs to climb back up to the hand.")
    s.add("tap noodles crumb:WristCtrl 12", "hold 8")


s = Story()
s.add("title: Lesson 2: Controls for the fingers",
      f"summary: Build one finger's chain of three controls and constraints once, as a class called {CLASS}. Inside the wrist control, make each finger and the thumb from it, give each its own rest values and joints, give the class small green rings that every finger takes, give the thumb bigger ones of its own, and curl a fist.",
      "# Lesson 1 left the app in Rig: Rig.",
      "rec on",
      "hold 8")
s.say("Welcome back! My arm bends at the shoulder, the elbow and the wrist. Now I want to rig the fingers.")
s.add("hold 15")
s.say("The node graph lives in the Rig Graph workspace, so ^I right-click empty space and switch back to it.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.say("There are five fingers, and each one is the same chain of three controls with their constraints. Building that five times by hand sounds slow, and easy to get wrong.")
s.add("hold 12")
s.say(f"So I'm trying something from USD called a class. A class is a template: I build one finger once, and then make every finger from it. Each finger gets its own copy that I can pose and tweak on its own, and if I change the class later, every finger picks up the change.")
s.add("hold 20")
s.add("# The class, at the top of the rig: never posed itself.")
s.say("The class isn't a real finger, it never moves, so I'll keep it at the top of the rig, out of the arm's chain. ^I tap Rig in the breadcrumbs.")
s.add("tap noodles crumb:Rig 12", "hold 8")
s.say(f"^To make a class, it's Tab, then the word Class, and Enter.")
s.make("CLASS_AT", "Class", CLASS,
       f"It's called Class1 for now. ^I double-click its name and call it {CLASS}.")
s.say("^It's teal, and under its name it says class, so I can tell it apart from real parts of the rig. And in I go.")
s.add("hold 8")
s.enter(CLASS)
s.say("Inside, I build one finger's chain exactly like the arm's, but with plain names, since every finger will share them. ^Tab, Control, Enter, and a double-click to name it ProxCtrl. Prox is short for proximal, the knuckle nearest the hand. I fold it to its name.")
s.make("FINGER_CTRL", "Control", "ProxCtrl")
s.collapse("ProxCtrl")
s.say("^Its constraint, renamed ProxParent, with its inputs folded, and wired to the control.")
s.make("NODE_B", "ParentConstraint", "ProxParent")
s.fold("ProxParent")
s.wire("ProxParent", "sources", "ProxCtrl")
s.say("No joint and no numbers here: those are different for every finger, so each finger gets its own. ^The middle knuckle goes inside this one, just like the elbow went inside the shoulder. Into ProxCtrl,")
s.enter("ProxCtrl")
s.say("^A control renamed MidCtrl, folded, and a constraint renamed MidParent wired to it.")
s.make("FINGER_CTRL", "Control", "MidCtrl")
s.collapse("MidCtrl")
s.make("NODE_B", "ParentConstraint", "MidParent")
s.fold("MidParent")
s.wire("MidParent", "sources", "MidCtrl")
s.say("^And one level deeper for the fingertip: TipCtrl and TipParent, each made and renamed the same way.")
s.enter("MidCtrl")
s.make("FINGER_CTRL", "Control", "TipCtrl")
s.collapse("TipCtrl")
s.make("NODE_B", "ParentConstraint", "TipParent")
s.fold("TipParent")
s.wire("TipParent", "sources", "TipCtrl")
s.add("hold 8")
s.add("# The fingers, made from the class inside the wrist's control.")
s.say("That's my template. The fingers ride along with the hand, so they go inside the wrist control. ^Selecting WristCtrl in the outliner makes the graph jump right to it,")
s.add("tap outliner row:WristCtrl 14", "hold 8")
s.say("^and in I go.")
s.enter("WristCtrl")
finger(s, 1, FINGERS[0], True)
s.say("The other fingers work exactly the same way, just with their own numbers and joints, so I'll speed through them. Each one's names and numbers are in the box at the bottom, and in the written steps under the video, so pause whenever you need to.")
s.add("hold 20", f"speed {SPED}")
s.say("^The middle finger,")
finger(s, 2, FINGERS[1], False)
s.say("^the ring finger,")
finger(s, 3, FINGERS[2], False)
s.say("^and the pinky.")
finger(s, 4, FINGERS[3], False)
s.say(f"^The thumb is the same chain of three, so it's made from the {CLASS} class too. Its base sits at an angle, so it needs all six rest values.")
finger(s, 5, FINGERS[4], False)
s.add("speed 1", "card: off", "hold 10")
s.add("# Rings, set once on the class, for all fifteen finger controls.")
s.say("Five fingers, fifteen controls, and I only built one chain. Now for their rings. Here's where the class really pays off: I set the rings once, on the class, and every finger gets them. ^In the outliner, I select the class's ProxCtrl, then Shift-click its MidCtrl and TipCtrl.")
class_ctrls = ctrls_of(CLASS)
s.add(f"tap outliner row:{class_ctrls[0]} 12", f"tap outliner row:{class_ctrls[1]} 8 shift",
      f"tap outliner row:{class_ctrls[2]} 8 shift", "hold 6")
s.say("^Plane normal Z, so each ring wraps around its finger bone.")
s.choose(class_ctrls[0], "guide:planeNormal", "Z")
s.add('expect tool outliner guide:planeNormal="Z"')
s.say("I want the fingers to stand apart from the arm's yellow rings, so ^guide display colour gets 0.4 1 0.4, a bright green.")
s.value(class_ctrls[0], "guide:displayColor", "0.4 1 0.4", old=16)
s.add("expect tool outliner guide:displayColor=(0.4,1,0.4)")
s.say("^Scale X and Y, 0.013, just wider than a finger.")
for axis in "XY":
    s.value(class_ctrls[0], f"guide:scale{axis}", "0.013")
s.add("hold 6")
s.say("Each ring should sit in the middle of its bone, where a finger would grab it, and clear of the glowing knuckles. The bones get shorter toward the tip, so the offsets go one at a time. ^ProxCtrl, 0 0 0.02,")
for ctrl, along, talk in ((class_ctrls[0], "0.02", None),
                          (class_ctrls[1], "0.014", "^MidCtrl, 0.014,"),
                          (class_ctrls[2], "0.011", "^and TipCtrl, 0.011.")):
    if talk:
        s.say(talk)
    s.add(f"tap outliner row:{ctrl} 10", "hold 4")
    s.value(ctrl, "guide:offset", f"0 0 {along}", old=16)
    s.add(f"expect tool outliner guide:offset=(0,0,{along})")
s.add("hold 8")
s.add("# The thumb's own rings: set on the thumb, they win over the class's.")
thumb = ctrls_of("Thumb")
s.say("The thumb is chunkier, so its rings should be bigger. And this is the other half of the trick: whatever I set on one finger wins over the class, for that finger only. ^I select the thumb's three controls,")
s.add(f"tap outliner row:{thumb[0]} 10", f"tap outliner row:{thumb[1]} 6 shift",
      f"tap outliner row:{thumb[2]} 6 shift", "hold 4")
s.say("^and give them 0.017.")
for axis in "XY":
    s.value(thumb[0], f"guide:scale{axis}", "0.017", old=8)
s.add("hold 6")
# The thumb's base: its link is the thickest (0.014 by 0.0145 from the bone,
# its plate 0.0155 by 0.0145), so a 0.017 ring cut through its corners, and
# the palm covers the bone's first half from the views below. 0.024 clears
# the link and the plate, and 0.034 along (of 0.038) is past the palm.
s.say("The thumb's base is its thickest bone, and half buried in the palm. ^So I select it on its own, make its ring 0.024,")
s.add(f"tap outliner row:{thumb[0]} 10", "hold 4")
for axis in "XY":
    s.value(thumb[0], f"guide:scale{axis}", "0.024", old=8)
s.say("^and slide it out to 0 0 0.034, where the palm doesn't cover it.")
s.value(thumb[0], "guide:offset", "0 0 0.034", old=16)
s.add("expect tool outliner guide:offset=(0,0,0.034)")
s.add("hold 8")
s.add("# A fist: the four fingers curl about their own x.")
s.say("Now let's try a fist. The thumb bends its own way, so ^I select just the twelve finger controls, and leave the thumb out.")
twelve = [c for spec in FINGERS[:4] for c in ctrls_of(spec[0])]
s.add(f"tap outliner row:{twelve[0]} 10")
s.add("speed 2")
for ctrl in twelve[1:]:
    s.add(f"tap outliner row:{ctrl} 6 shift")
s.add("speed 1", "hold 6")
s.say("^Avars rx is a knuckle's curl. 40 on all twelve at once. I'll undo it right after, so it never stays in the rig layer.")
s.value(twelve[0], "avars:rx", "40")
s.say("^Switch to the Rig workspace to see it,")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("^and press F to frame the hand.")
s.add("key f", "hold 10")
# F keeps the camera's angle (yaw 30, pitch 15), which looks along the row
# of fingers: their rings hide behind the index finger's. Two Alt-drags turn
# it (OrbitCamera.orbit: yaw -= dx * 0.3, pitch += dy * 0.3, in points of
# the 1600x790 viewport). The first goes round to the fingertips and up a
# little (yaw -90, pitch 30), where a fist shows its rings in rows: the
# knuckles, the middles, the tips, and the thumb's three beside them. The
# second tips the open hand's view down along the fingers (pitch 55), where
# each finger's three rings stand apart. Lesson 3 turns the camera back in
# its setup, with the same two drags reversed (ORBIT_FIST, ORBIT_OPEN).
s.say("From back here, the fingers hide behind each other. ^So I hold Alt and drag to swing round in front of the fingertips,")
s.add("glide $VIEW_EMPTY 10", "caption: Alt + drag: orbit", f"dragby $VIEW_EMPTY {ORBIT_FIST} 40 alt", "hold 6")
s.say("^and scroll in for a closer look.")
s.add("caption: Scroll: zoom", "scroll $VIEW_EMPTY 4", "hold 4", "scroll $VIEW_EMPTY 4", "hold 10")
s.say("Look at that, a proper fist! Every knuckle curls, each fingertip follows the knuckle before it, and every bone has a green ring around it, even though I only set them once, on the class. The thumb's are bigger, because I set those on the thumb itself.")
s.add("hold 40")
s.say("^Undo opens the hand again.")
s.add("tap view undo 14", "hold 16")
s.say("^Then I Alt-drag down a little, to look down along the open fingers.")
s.add("glide $VIEW_EMPTY 10", "caption: Alt + drag: orbit", f"dragby $VIEW_EMPTY {ORBIT_OPEN} 30 alt", "hold 10")
s.say("With a ring in the middle of each bone, I can tell at a glance which one curls which knuckle. And if I ever want to change every finger, I just change the class. Next up is the part I was most curious about: the cords.")
s.add("hold 40")
s.write("02_fingers.story")

# ---------------------------------------------------------------- lesson 3
s = Story()
s.add("title: Lesson 3: Subsets for the cord ends",
      "summary: Switch off the round tube cords in the work file while the strips are worked on, add a deform layer to the asset for everything that bends the cords, open Subsets on the cord strips, make a point subset for the cord ends plugged into the socket, the upper arm, the forearm and the hand, with Through on to reach ends inside their jacks, then pour all four into one pins subset.",
      "# Lesson 2 left the app in Rig: Rig, close on the open hand, turned to",
      "# look down the fingers. Setup, not recorded: its two Alt-drags",
      "# reversed and its eight lines of zoom scrolled back out (a wheel line",
      "# dollies by 1.1, so -4 undoes 4), back to the camera's first angle",
      "# (yaw 30, pitch 15) and distance, which the points on the arm in the",
      "# lessons after this are measured from.",
      f"dragby {back(ORBIT_OPEN)} 30 alt",
      f"dragby {back(ORBIT_FIST)} 40 alt",
      "scroll $VIEW_EMPTY -4",
      "scroll $VIEW_EMPTY -4",
      "wait 2",
      "rec on",
      "hold 8")
s.say("Welcome back! The arm and the hand are rigged. Now for the cords, and honestly, I had a lot to learn here.")
s.add("hold 15")
s.say("^I tap empty space to clear the selection, and press F to frame the whole arm.")
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f", "hold 10")
s.add("# Two meshes per cord: CordTubes, the round cords seen in the end, and")
s.add("# CordStrips, a flat ribbon inside each tube for the cloth to simulate.")
s.say("Here's something I didn't get at first. Each cord is really two pieces. ^There's the round tube you see, and tucked inside it, a flat ribbon called a strip.")
s.add(f"glide {TUBE_LOW} 16", "hold 10")
s.say("Simulating thick round tubes would be slow, so the cloth works on the simple strips. At the end, the tubes get glued back on top of them.")
s.add("hold 15")
s.say("For now the tubes just get in the way, so I'll switch them off for a while. That's only for me while I work, not something a shot should get, so it goes in the work file. ^I tap the Edits notch, and pick CyborgArm_work.")
s.edits_to(WORK)
s.say("^Then, over in the graph's outliner, I untick CordTubes.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.add("select CordTubes", "glide outliner row:CordTubes 12", "hold 4",
      "tap outliner check:CordTubes 10", "hold 6")
s.add("# The deform layer: subsets, movers, weights, cloth and wrap.")
s.say("The next few lessons are all about how the arm bends its cords: subsets, movers, weights and cloth. Every shot needs those too, but they're a different job from the controls, so they get a layer of their own in the asset. ^I clear the selection and switch to Rig: Prim and Layer.")
s.add("glide $GRAPH_EMPTY", "click $GRAPH_EMPTY", "hold 4")
s.workspace("$GRAPH_EMPTY", "rig.prim_layer", more=False)   # nothing selected
s.say("^I tap the asset, CyborgArm, to make it the edit target, and add a new layer inside it called CyborgArm_deform.")
s.add(f"tap layer_stack row:{ASSET} 12", "hold 6", f"expect tool layer_stack target={ASSET}")
s.new_layer("CyborgArm_deform")
s.say("^Now the asset gathers three layers: deform on top, then the rig, then the geometry. And deform is the edit target.")
s.add(f"glide layer_stack row:{DEFORM} 12", "hold 6", f"glide layer_stack row:{RIG} 8", "hold 4",
      f"glide layer_stack row:{GEO} 8", "hold 10")
s.say("^Back to the Rig workspace.")
s.workspace("$LAYER_EMPTY", "rig.rig", more=False)
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f", "hold 8")
s.say("And there are the strips, all in one mesh called CordStrips. ^Later on, a cloth mover will make them swing.")
s.add(f"glide {LOW} 16", "hold 10")
s.say("But first, ovRig needs to know which points are plugged in, the ends that sit in a jack. You mark those with geom subsets, which turned out to be just named groups of points on a mesh. ^I right-click a strip and open Subsets.")
s.add(f"menuon {LOW} 14 as:a_cord_strip", "tap menu row:Subsets 10", "hold 10")
s.say("The subsets already here are the strips' materials. ^I tap Add point subset and call it socket_ends.")
s.add("tap subsets add:point 12", "typeslow socket_ends", "key enter", "hold 6")
s.say("A lot of these ends are tucked inside their jacks, behind the arm's shell, so at first I couldn't tap them. ^Turning on Through fixes that. A tap reaches the nearest strip point even when something's in front of it.")
s.add("tap subsets through 12", "hold 6")
s.say("^Then I drag the radius out to 0.044, a few centimetres, so one tap grabs the last few rows of a strip's end.")
s.add("step: Subsets: drag Radius to the right, to 0.044", "glide subsets field:radius 12")
for _ in range(6):
    s.add("pull subsets field:radius $RADIUS_STEP 4")
s.add("hold 6")
s.say("Now ^I tap each end plugged into the shoulder socket. There are nine of them.")
s.add("step: Tap each strip end plugged into the shoulder socket (9 ends)")
for p in SOCKET:
    s.add(f"tap world {p} 6")
s.add("hold 12")
s.say("Up close, the brush can leave the odd point out right at a cord's tip. ^So I tap Grow, which adds a ring of points around the subset, ^then Shrink, which takes a ring away again. The ends come back the same size, with those gaps filled in.")
s.add("tap subsets grow 10", "hold 8")
s.add("tap subsets shrink 10", "hold 12")
s.say("Next, ^a subset called upper_arm_ends, for the eight ends plugged into the upper arm. Every new subset gets the same Grow and Shrink once its ends are in.")
s.add("tap subsets add:point 12", "typeslow upper_arm_ends", "key enter", "hold 4")
s.add("step: Tap each strip end plugged into the upper arm (8 ends)")
for p in UPPER:
    s.add(f"tap world {p} 6")
s.add("tap subsets grow 10", "tap subsets shrink 10", "hold 10")
s.say("^Then forearm_ends, seven of them around the forearm,")
s.add("tap subsets add:point 12", "typeslow forearm_ends", "key enter", "hold 4")
s.add("step: Tap each strip end plugged into the forearm (7 ends)")
for p in FORE:
    s.add(f"tap world {p} 6")
s.add("tap subsets grow 10", "tap subsets shrink 10", "hold 8")
s.say("^and hand_ends, just the two at the back of the hand.")
s.add("tap subsets add:point 12", "typeslow hand_ends", "key enter", "hold 4")
s.add("step: Tap the 2 strip ends at the back of the hand")
for p in HAND:
    s.add(f"tap world {p} 6")
s.add("tap subsets grow 10", "tap subsets shrink 10", "hold 12")
s.say("The cloth wants a single subset of every point it should hold still, so ^I add one more, called pins.")
s.add("tap subsets add:point 12", "typeslow pins", "key enter", "hold 6")
s.say("Neat trick: dragging one subset onto another pours its points in. ^So each of the four goes onto pins.")
for name in ("socket_ends", "upper_arm_ends", "forearm_ends", "hand_ends"):
    s.add(f"wire subsets row:{name} row:pins 14", "hold 4")
s.add("hold 10")
s.say("And that's every plugged-in end, all in one place. Next time, I'll get these strips moving.")
s.add("hold 30")
s.write("03_subsets.story")

# ---------------------------------------------------------------- lessons 4 to 7
# The movers are tried as they go on: a control is turned in the outliner
# (Rig: Graph), and what the mover does is seen in Rig: Rig, which has the
# viewport but no outliner. The workspace ring opens on a node by name, so
# a switch from the graph opens it on a node that is in view.
FINGER_CTRLS = [c for spec in FINGERS[:4] for c in ctrls_of(spec[0])]   # the twelve that curl


def add_mover(s, family, op):
    s.add(f"menuon {LOW} 14 as:a_cord_strip", "tap menu wedge:operators.add",
          f"tap menu wedge:operators.family.{family}",
          f"tap menu wedge:operators.add.{op}", "hold 10")


def to_graph(s):
    # From the viewport's empty sky: the ring has no Node wedge there.
    s.workspace("$VIEW_EMPTY", "rig.graph", more=False)


def to_rig(s, node):
    s.workspace(f"noodles node:{node}", "rig.rig")


def pick(s, ctrl, glide=12):
    s.add(f"tap outliner row:{ctrl} {glide}")


def pick_fingers(s, glide=8):
    s.add(f"tap outliner row:{FINGER_CTRLS[0]} {glide}")
    for ctrl in FINGER_CTRLS[1:]:
        s.add(f"tap outliner row:{ctrl} 4 shift")


def play(s, frames, after=10):
    s.add("key home", "hold 4", f"play {frames}", f"hold {after}")


# ---------------------------------------------------------------- lesson 4
s = Story()
s.add("title: Lesson 4: Cord ends that follow the arm",
      "summary: Add a matrix mover for the shoulder, the elbow and the wrist. Wire each one to its control, turn that control in the work file to see what the mover does, then weight it from its subset in the deform layer so only its own cord ends ride along.",
      "# Lesson 3 left the app in Rig: Rig with Subsets open.",
      "rec on",
      "hold 8")
s.say("Welcome back! Last time I marked where every cord plugs in. Now I want those ends to follow the arm.")
s.add("hold 15")
s.say("That's a job for a matrix mover. As I understand it, it moves points exactly the way a control moves. I'll add one for each part of the arm, and try each one as I go, so I can see what it really does.")
s.add("hold 20")
s.add("# Matrix mover one: the upper arm.")
s.say("^I right-click a strip, open Add operator, then Bind, and pick Matrix.")
add_mover(s, "bind", "RigExecMatrixMover")
s.say("ovRig jumps to the graph with the new mover selected. ^I Shift-tap ShoulderCtrl in the outliner to select it too, and press F, which frames just what's selected.")
s.add("tap outliner row:ShoulderCtrl 12 shift", "glide $GRAPH_EMPTY 10", "key f", "hold 8")
s.say("^I fold the mover's inputs so it's a size I can read,")
s.fold("CordStrips_matrix")
s.say("^and its transform pin goes onto ShoulderCtrl. Now this mover should copy whatever the shoulder does.")
s.wire("CordStrips_matrix", "transform", "ShoulderCtrl", check=False)
s.add("hold 6")
s.say("Let's test that. A test pose is only for me, so first ^I tap the Edits notch and switch to the work file. That way none of my tests end up in the asset.")
s.edits_to(WORK)
s.say("^Then I select ShoulderCtrl in the outliner and set avars ry to 30 to raise the shoulder.")
pick(s, "ShoulderCtrl")
s.value("ShoulderCtrl", "avars:ry", "30", old=2)
s.add("expect value ShoulderCtrl avars:ry 30 0.01")
s.say("^Now over to the Rig workspace to see it.")
to_rig(s, "ShoulderCtrl")
s.add("keep points")
s.say("Whoa, okay. The arm lifts, but every single strip comes along with it, even the ones plugged into the socket. ^Their jacks are empty now! So that's lesson one for me: until you weight it, a matrix mover moves every point on the mesh.")
s.add(f"glide world {SOCKET[0]} 16", "hold 30")
s.say("I only want the upper arm's ends. Weights are part of how the arm bends its cords, so they go in the deform layer. ^Edits notch, CyborgArm_deform.")
s.edits_to(DEFORM)
s.say("Subsets is still open, so ^I select upper_arm_ends, and tap Weight with this mover.")
s.add("tap subsets row:upper_arm_ends 12", "tap subsets weight:CordStrips_matrix 12", "hold 8")
s.add("expect points moved 0.05")
s.say("That's more like it. Only the eight ends plugged into the upper arm ride along. ^The rest of each strip stays put, and just stretches to reach them.")
s.add(f"glide {LOW} 16", "hold 30")
s.add("# Matrix mover two: the forearm. The shoulder stays raised.")
s.say("Next, the forearm. ^I right-click a strip and add another matrix mover the same way.")
add_mover(s, "bind", "RigExecMatrixMover")
s.say("^F frames the new mover, and I fold its inputs.")
s.add("glide $GRAPH_EMPTY 10", "key f", "hold 6")
s.fold("CordStrips_matrix2")
s.say("ElbowCtrl lives inside the shoulder's control, so it needs to come in as a guest. ^First I hold Alt and drag to slide the view over, so there's room right beside the mover.")
s.add("caption: Alt + drag: pan", "drag $PAN_SIDE_FROM $PAN_SIDE_TO 16 alt", "hold 6")
s.say("^Then I bring ElbowCtrl in there,")
s.bring("GUEST", "ElbowCtrl")
s.say("^and drag this mover's transform pin onto it.")
s.wire("CordStrips_matrix2", "transform", "ElbowCtrl", check=False)
s.add("hold 6")
s.say("^The test goes in the work file,")
s.edits_to(WORK)
s.say("^so then I select ElbowCtrl, and bend the elbow to 50.")
pick(s, "ElbowCtrl")
s.value("ElbowCtrl", "avars:ry", "50", old=2)
s.add("expect value ElbowCtrl avars:ry 50 0.01")
s.say("^Back to the Rig workspace.")
to_rig(s, "ElbowCtrl")
s.say("Same thing as before, which I half expected this time. Until it's weighted, the new mover swings the whole mesh with the forearm.")
s.add("hold 30")
s.say("^The weights go in the deform layer,")
s.edits_to(DEFORM)
s.say("^then I select forearm_ends, and tap Weight with the second mover.")
s.add("tap subsets row:forearm_ends 12", "tap subsets weight:CordStrips_matrix2 12", "hold 8")
s.say("Now the forearm's seven ends follow the forearm, and the upper arm's ends still follow the upper arm.")
s.add("hold 30")
s.add("# Matrix mover three: the hand. The shoulder and the elbow stay posed.")
s.say("^And one more, for the hand.")
add_mover(s, "bind", "RigExecMatrixMover")
s.say("^Frame it, fold its inputs, slide the view over, then bring in WristCtrl beside it and wire it up.")
s.add("glide $GRAPH_EMPTY 10", "key f", "hold 6")
s.fold("CordStrips_matrix3")
s.add("caption: Alt + drag: pan", "drag $PAN_SIDE_FROM $PAN_SIDE_TO 16 alt", "hold 6")
s.bring("GUEST", "WristCtrl")
s.wire("CordStrips_matrix3", "transform", "WristCtrl", check=False)
s.add("hold 6")
s.say("^Work file for the test,")
s.edits_to(WORK)
s.say("^then I select WristCtrl, and bend the wrist: avars rx, 30.")
pick(s, "WristCtrl")
s.value("WristCtrl", "avars:rx", "30", old=2)
s.add("expect value WristCtrl avars:rx 30 0.01")
s.say("^Into the Rig workspace,")
to_rig(s, "WristCtrl")
s.say("and there goes the whole mesh again, riding along with the hand this time.")
s.add("hold 25")
s.say("^Deform layer for the weights,")
s.edits_to(DEFORM)
s.say("^then I select hand_ends, and tap Weight with the third mover.")
s.add("tap subsets row:hand_ends 12", "tap subsets weight:CordStrips_matrix3 12", "hold 8")
s.say("And the socket's ends don't need a mover at all, which took me a second to realise. ^The socket never moves.")
s.add(f"glide world {SOCKET[0]} 16", "hold 12")
s.say("So now every plugged-in end rides with its own part of the arm. ^But the rest of each strip is left where it started, stretched out to reach its ends. Making them hang and swing is the cloth mover's job, and that's next time.")
s.add(f"glide {LOW} 16", "hold 40")
s.write("04_cord_ends.story")

# ---------------------------------------------------------------- lesson 5
s = Story()
s.add("title: Lesson 5: Cloth that hangs, swings and settles",
      "summary: Add a cloth mover after the matrix movers, pin it with the pins subset, and give it gravity for an arm in metres with Z up, so the cords hang still in their starting shape. See the straight rest shape the strips keep and give the tethers some slack. Key a bend of the elbow, see how the cloth's window keeps each frame's swing going, and tune damping while the cords swing and settle. Then switch the round tube cords back on and wrap them to the strips, so they ride on the cloth.",
      "# Lesson 4 left the shoulder, the elbow and the wrist posed in Rig: Rig.",
      "wait 4",
      "rec on",
      "hold 8")
s.say("Welcome back! The cord ends follow the arm now. Today I'm trying a cloth mover, to make the rest of each strip hang and swing, and then I'll tune how it settles.")
s.add("hold 15")
# Lesson 4's tests left the arm posed: put it back at rest, on camera, so
# a viewer following along starts from the same arm. With both selected,
# one value goes to the shoulder's and the elbow's avars ry.
s.say("First, my tests from last time left the arm bent, so I'll put it back at rest. Those test poses are in the work file, so that's where the reset goes. ^Edits notch, CyborgArm_work.")
s.edits_to(WORK)
s.say("^In the graph, I select ShoulderCtrl in the outliner, Shift-click ElbowCtrl, and type 0 into avars ry. That sets both at once.")
to_graph(s)
pick(s, "ShoulderCtrl", 8)
s.add("tap outliner row:ElbowCtrl 8 shift")
s.value("ShoulderCtrl", "avars:ry", "0", old=3)
s.say("^Then WristCtrl's avars rx goes back to zero as well.")
pick(s, "WristCtrl", 8)
s.value("WristCtrl", "avars:rx", "0", old=3)
s.add("expect value ShoulderCtrl avars:ry 0 0.01",
      "expect value ElbowCtrl avars:ry 0 0.01",
      "expect value WristCtrl avars:rx 0 0.01")
s.say("^And back to the Rig workspace.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.add("hold 10")
s.add("# The cloth mover.")
s.say("The cloth is part of how the arm bends its cords, so ^edits go back to the deform layer first.")
s.edits_to(DEFORM)
s.say("^Then I right-click a strip, open Add operator, then Simulate, and pick Cloth.")
add_mover(s, "simulate", "RigExecClothMover")
s.say("It goes on after the matrix movers, so the cloth starts from wherever they've carried the ends.")
s.add("hold 8")
s.say("And whoa, the strips just dropped right out of the shot! Nothing's holding them yet, so they fall.")
s.add("hold 12")
s.say("This is what the pins subset is for. ^I select pins, and tap Pin on the cloth. Every plugged-in end now holds its strip.")
s.add("tap subsets row:pins 12", "tap subsets pin:CordStrips_cloth 12", "hold 12")
s.say("Better, but they still aren't hanging down. They're all yanked off sideways, way too hard. It took me a minute to work out that's gravity.")
s.add("hold 20")
s.add("# Gravity: the scene is in metres, Z up.")
s.say("The cloth's settings live in the outliner, so ^I switch to the graph and select CordStrips_cloth.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.say("Here are the cloth's dials: ^gravity, damping, how easily the strips bend, and a few more.")
s.add("glide outliner value:CordStrips_cloth.inputs:gravity 12", "hold 4",
      "glide outliner value:CordStrips_cloth.inputs:damping 10", "hold 4",
      "glide outliner value:CordStrips_cloth.inputs:bendCompliance 10", "hold 8")
s.say("Out of the box, gravity pulls along Y, in centimetres. This arm is in metres, with Z pointing up, so ^gravity becomes 0, 0, minus 9.81.")
s.value("CordStrips_cloth", "inputs:gravity", "(0, 0, -9.81)", old=12)
s.say("^Back to the Rig workspace.")
to_rig(s, "CordStrips_cloth")
s.say("There we go. Now they hang straight down, like real cables. And they're sitting exactly where they were before I added the cloth.")
s.add("hold 20")
s.add("# The rest shape: ovRig points the cloth at the strips' primvars:rest, where the")
s.add("# starter keeps each strip laid out flat and straight at its own length.")
s.say("That's because the starter file has the cords already hanging. ^Back in the graph, the cloth's rest shape points at the strips' rest primvar, where the starter keeps every strip laid out flat and straight, at its real length. So the cloth knows how long each strip is, and that a cable on its own wants to lie straight.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.add("glide outliner value:CordStrips_cloth.rigExec:restShape 12", "hold 20")
s.add("# Tether slack: a tether keeps each point within reach of its strip's nearer")
s.add("# pinned end. 0.2 leaves these long cords room to swing.")
s.say("One more dial before anything moves: ^tether slack. Tethers are a safety line from each point of a strip back to its nearest pinned end, so a cord can't stretch like a rubber band.")
s.add("glide outliner value:CordStrips_cloth.rigExec:tetherSlack 12", "hold 6")
s.say("It starts at 0.05, which holds the cords on a short leash. These are long, heavy cables that need room to swing, ^so I give it 0.2. Now a strip can stretch a fifth past its length before its tether catches it.")
s.value("CordStrips_cloth", "rigExec:tetherSlack", "0.2", old=8)
s.add("expect value CordStrips_cloth rigExec:tetherSlack 0.2 0.01", "hold 8")
s.say("^So with the arm still, the cords stay put. Home, and play.")
to_rig(s, "CordStrips_cloth")
play(s, 60, 12)
s.add("# Key the elbow so the cords have something to swing from.")
s.say("To see them swing, the arm has to move. These keys are only a test, so ^they go in the work file.")
s.edits_to(WORK)
s.say("^In the graph, I select ElbowCtrl, and tap the Set Type next to avars ry, so what I type becomes a key.")
to_graph(s)
pick(s, "ElbowCtrl", 14)
s.add("tap outliner settype:ElbowCtrl.avars:ry 10", "hold 6")
s.say("^Frame 1, a key at 0.")
# The still play left the playhead past frame 60: Home first, so the keys
# land on 1, 30 and 60 as the lines say.
s.add("key home", "hold 3")
s.value("ElbowCtrl", "avars:ry", "0", old=3)
s.say("^Thirty frames on, bend it up to 70,")
s.add("step 29")
s.value("ElbowCtrl", "avars:ry", "70", old=3)
s.say("^and thirty frames after that, back down to 0.")
s.add("step 30")
s.value("ElbowCtrl", "avars:ry", "0", old=3)
s.add("# Not recorded: the bend peaks on frame 30 and is back to 0 on 60.",
      "rec off", "key home", "step 29", "expect value ElbowCtrl avars:ry 70 0.01",
      "step 30", "expect value ElbowCtrl avars:ry 0 0.01", "rec on")
s.add("hold 8")
s.add("# Plays: assemble.py slows a cue's steps when its words outlast them, so")
s.add("# a line said over a play is kept short, or gets a second play, to keep")
s.add("# the cloth at its recorded speed.")
s.add("# The window: ovRig gave the cloth the whole shot and a second more,")
s.add("# 144 frames, so every frame's solve starts before the shot and carries")
s.add("# on the swing of the frames before it.")
s.say("^Back to the Rig workspace, home, and play.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
play(s, 119, 8)
s.say("^Look at that. They swing up with the elbow, trail behind as it comes down,")
play(s, 119, 8)
s.say("^and ease to a stop on their own.")
play(s, 119, 30)
s.say("I wondered how the cloth keeps the swing going from one frame to the next. ^In the graph, that's the cloth's window frames.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.add("glide outliner value:CordStrips_cloth.rigExec:windowFrames 12", "hold 8")
s.add("expect value CordStrips_cloth rigExec:windowFrames 144 0.5")
s.say("It's 144: the whole 120 frame shot, plus a second to settle. ovRig set that when I added the cloth, so every frame picks up the swing right where the one before left it.")
s.add("hold 15")
s.add("# Damping 0.5: the cords sway on long after the elbow stops.")
s.say("Next, damping, which sets how quickly the swing dies away. It's at 2. The cloth's settings belong in the deform layer, ^so I switch back to it first.")
s.edits_to(DEFORM)
s.say("^Then I try 0.5.")
s.add("glide outliner value:CordStrips_cloth.inputs:damping 10", "hold 4")
s.value("CordStrips_cloth", "inputs:damping", "0.5", old=3)
s.add("expect value CordStrips_cloth inputs:damping 0.5 0.01")
s.say("^Rig workspace, home, and play.")
to_rig(s, "CordStrips_cloth")
play(s, 119, 8)
s.say("^Now they keep swaying long after the elbow stops,")
play(s, 119, 8)
s.say("^more like light string than heavy cables.")
play(s, 119, 20)
s.add("# Damping 8: calmer, the cords come to rest soon after the elbow.")
s.say("^Now the other way, damping 8.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.value("CordStrips_cloth", "inputs:damping", "8", old=4)
s.add("expect value CordStrips_cloth inputs:damping 8 0.01")
s.say("^Home, and play.")
to_rig(s, "CordStrips_cloth")
play(s, 119, 8)
s.say("^Much calmer. They come to rest soon after the elbow does.")
play(s, 119, 20)
s.add("# Back to 2, in between.")
s.say("For cables this heavy, I like something in between, ^so I go back to 2.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.value("CordStrips_cloth", "inputs:damping", "2", old=4)
s.add("expect value CordStrips_cloth inputs:damping 2 0.01")
s.say("^And that's the cloth tuned: the whole shot as its window, tether slack 0.2, and damping 2, so the cords swing, sway a little, and settle.")
to_rig(s, "CordStrips_cloth")
play(s, 119, 60)
s.add("# The round tubes back on, wrapped to the strips.")
s.say("Now for the part I was waiting for: getting the round tubes back. I switched them off in the work file, so that's where they go back on. ^Edits notch, CyborgArm_work,")
s.edits_to(WORK)
s.say("^then in the graph's outliner, I tick CordTubes.")
to_graph(s)
s.add("tap outliner check:CordTubes 12", "hold 6")
s.say("^Back in the Rig workspace, there they are. But watch. Home, and play.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
play(s, 90, 8)
s.say("^The tubes just sit at rest while the strips swing around underneath them.")
play(s, 110, 12)
s.say("I'm done with Subsets for now, ^so I close it to make some room.")
s.add("tap subsets close 10", "hold 6")
s.say("Gluing one mesh onto another is what a Wrap is for. A wrap bends the cords too, ^so my edits go back to the deform layer.")
s.edits_to(DEFORM)
s.say("^I right-click a tube. There's no Wrap on its menu yet, because the tubes don't have a wrap mover.")
s.add("key home", "hold 4", f"menuon {TUBE_LOW} 14 as:a_round_cord", "hold 16")
s.say("A Wrap is a mover, like the cloth, ^so I add it the same way: Add operator, Bind, then Wrap.")
s.add("tap menu wedge:operators.add 10", "tap menu wedge:operators.family.bind 10",
      "tap menu wedge:operators.add.RigExecSurfaceBindingMover 10", "hold 10",
      "expect tool wrap open=CordTubes mover=yes bound=none")
s.say("Its panel opens straight away. It lists the meshes nearby that the tubes could follow, nearest first. ^CordStrips is the one I want.")
s.add("tap wrap row:CordStrips 12", "hold 8")
s.say("^Each piece is on, and that matters here. Every separate bit of the tubes follows its own nearest strip, instead of all of them grabbing one.")
s.add("step: Wrap: leave Each piece follows its nearest piece ticked (it starts ticked)",
      "glide wrap pieces 12", "hold 20")
s.say("^Then Bind.")
s.add("tap wrap bind 12", "hold 10", "report", "expect tool wrap bound=CordStrips mover=yes")
s.say("And the tubes land right on the strips! Each tube point is tied to a spot on a strip's triangles, so it rides wherever the strip goes.")
s.add("hold 25")
s.say("The strips just do the work behind the scenes now, so ^the eye button hides them.")
s.add("tap wrap eye:driver 12", "hold 10")
s.say("^Home, and play. Watch the round cords this time.")
play(s, 119, 12)
s.say("^They swing and settle just like the strips did, because they're riding on them.")
play(s, 119, 30)
s.say("^I close Wrap. Now a right-click on a tube does show a Wrap row, since the tubes have their wrap mover, and it says they're on CordStrips.")
s.add("tap wrap close 10", "hold 4", f"menuon {TUBE_LOW} 14 as:a_round_cord", "hold 20", "key escape", "hold 6")
s.say("And that's the cords done! Next time, I'll put the whole arm through its paces.")
s.add("hold 30")
s.write("05_cloth.story")

# ---------------------------------------------------------------- lesson 6
# Touch Pose: touch groups made in Rig: Rig, then used in Animate. The tap
# spots are on the default camera after F with the strips hidden, at frame
# 1, where the cords hang as in the starter; each lands on its part for
# windows 600 to 1080 pixels tall, a nudged camera and taps 3 pixels off
# (the Animate taps 6), with nothing in front, tubes included. The two
# Rig: Rig spots are also at least 10 pixels from every control's circle,
# since a tap within 6 of one picks that control before Touch groups sees
# it (the forearm's is 4 from the elbow's circle, which picks the same
# control). In Rig: Rig the Touch groups panel takes x 352 to 664 of the
# pane and both spots there are right of it. In Animate the Avar HUD opens
# right of the lead control, so the shoulder goes first and the forearm,
# left of it, second.
PAULDRON = "world -0.032,-0.064,1.018"   # Shoulder_Pauldron
FRONT_PLATE = "world -0.172,-0.063,1.021"   # UpperArm_FrontPlate
FOREARM = "world -0.423,-0.035,0.996"   # Forearm_Muscle
s = Story()
s.add("title: Lesson 6: Touch Pose",
      "summary: Give every control a touch group, the parts of the arm that pick it, in the rig layer: open Touch groups from a part's menu, tap parts in, fill a group with the parts its control moves, fix a part put in the wrong group, then in Animate pick and turn the shoulder and the elbow by tapping the arm itself.",
      "# Lesson 5 left the app in Rig: Rig at the end of a play, with Subsets",
      "# and Wrap closed and the strips hidden. Setup, not recorded: frame 1,",
      "# nothing selected, everything framed.",
      "wait 4",
      "key home",
      "hold 4",
      "glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f quiet", "wait 10",
      "rec on",
      "hold 8")
s.say("So far I've picked controls from the outliner, or by their little circles. But when I'm animating, I'd much rather just grab the arm itself. That's what Touch Pose is for: tap a part, and you get the control that moves it.")
s.add("hold 15")
s.say("First, I have to tell ovRig which parts pick which control. Those are called touch groups. They're part of the rig every shot should get, ^so my edits go to the rig layer, CyborgArm_rig.")
s.edits_to(RIG)
s.say("^Now I right-click the shoulder's armour plate,")
s.add(f"menuon {PAULDRON} 14 as:the_shoulder's_armour_plate", "hold 10")
s.say("^and pick Touch groups.")
s.add("tap menu row:Touch_groups 10", "hold 8", "expect tool touch_groups open=yes")
s.say("The panel lists one group for every control in the rig, and they're all empty for now. ^I pick ShoulderCtrl,")
s.add("tap touch_groups row:ShoulderCtrl 12", "hold 6", "expect tool touch_groups current=ShoulderCtrl")
s.say("^then tap parts of the arm to put them in its group. The armour plate,")
s.add(f"tap {PAULDRON} 12 as:the_shoulder's_armour_plate", "hold 8")
s.say("^and the plate on the front of the upper arm. Each one lights up as it goes in.")
s.add(f"tap {FRONT_PLATE} 10 as:the_upper_arm's_front_plate", "hold 10",
      "expect tool touch_groups current=ShoulderCtrl parts=2")
s.say("Tapping every single part would take forever, though. ^Add the parts it moves does it for me. It follows the constraint I wired up in the first lesson, and takes every part that turns with the shoulder, but not the forearm, since the elbow handles that.")
s.add("tap touch_groups moves 12", "hold 20",
      "expect tool touch_groups current=ShoulderCtrl parts=17")
s.say("There's the whole upper arm, seventeen parts. ^Next, ElbowCtrl,")
s.add("tap touch_groups row:ElbowCtrl 12", "hold 4")
s.say("^and the same button gives it the forearm.")
s.add("tap touch_groups moves 12", "hold 15",
      "expect tool touch_groups current=ElbowCtrl parts=11")
s.say("Now I want to see what happens when I get one wrong. ^With the elbow's group still picked, I tap the shoulder plate.")
s.add(f"tap {PAULDRON} 12 as:the_shoulder's_armour_plate", "hold 12",
      "expect tool touch_groups current=ElbowCtrl parts=12")
s.say("It moves over to the elbow's group, and the panel tells me it picks ElbowCtrl now, not ShoulderCtrl. So a part only ever picks one control. ^Tap it again, and it's out of the group altogether.")
s.add(f"tap {PAULDRON} 8 as:the_shoulder's_armour_plate", "hold 12",
      "expect tool touch_groups current=ElbowCtrl parts=11")
s.say("^To put it back, I pick ShoulderCtrl, ^and tap the plate once more.")
s.add("tap touch_groups row:ShoulderCtrl 12", "hold 4", f"tap {PAULDRON} 12 as:the_shoulder's_armour_plate", "hold 12",
      "expect tool touch_groups current=ShoulderCtrl parts=17")
s.say("The wrist and the fingers have lots of small parts, so ^Every control gives each of the other controls the parts it moves, all in one go.")
s.add("tap touch_groups every 12", "hold 15",
      "expect tool touch_groups groups=18 total=62")
s.say("That's eighteen groups, one for every control. ^Picking WristCtrl in the list lights up its parts, so I can check what a group holds. Yep, that's the hand.")
s.add("tap touch_groups row:WristCtrl 12", "hold 20",
      "expect tool touch_groups current=WristCtrl parts=8")
s.say("Each of these changes is a single step I can undo, like everything else. ^That's the setup done, so I close the panel.")
s.add("tap touch_groups close 10", "hold 6", "expect tool touch_groups open=none")
s.say("Now for the fun part: posing by touch. A pose is for a shot, not for the rig, ^so edits go to the work file,")
s.edits_to(WORK)
s.say("^and Touch Pose lives in the Animate workspace, so I switch over.")
s.workspace("$VIEW_EMPTY", "animate", more=False)
s.say("^When I move over the shoulder plate, the whole upper arm lights up. That's the group I just made.")
s.add("step: Move the pointer over the shoulder's armour plate", f"glide {PAULDRON} 16", "hold 15")
s.say("^One tap, and I've got ShoulderCtrl, no hunting for its circle.")
s.add(f"tap {PAULDRON} 6 as:the_shoulder's_armour_plate", "hold 8", "expect selected ShoulderCtrl")
s.say("Its values pop up right beside it. ^I tap ry and type 30,")
s.add("tap avar value:ry 12", "hold 4", "typeslow 30", "key enter", "hold 6",
      "expect value ShoulderCtrl avars:ry 30 0.01")
s.say("and the whole arm swings from the shoulder. ^Undo puts it back.")
s.add("hold 10", "tap view undo 12", "hold 10")
s.say("^The forearm works the same way. Over it, the forearm lights up,")
s.add("step: Move the pointer over the forearm", f"glide {FOREARM} 16", "hold 12")
s.say("^and a tap gives me ElbowCtrl.")
s.add(f"tap {FOREARM} 6 as:the_forearm", "hold 8", "expect selected ElbowCtrl")
s.say("^Ry, 60,")
s.add("tap avar value:ry 12", "hold 4", "typeslow 60", "key enter", "hold 6",
      "expect value ElbowCtrl avars:ry 60 0.01")
s.say("and the elbow bends. ^Undo again.")
s.add("hold 10", "tap view undo 12", "hold 10")
s.say("That's Touch Pose: tap the arm, get the control, and pose. Next time, I'll put the whole arm through its paces.")
s.add("hold 30",
      "rec off",
      "# Not recorded: back to Rig: Rig, nothing selected, for the finale.",
      "workspace rig.rig",
      "wait 4",
      "glide $VIEW_EMPTY", "click $VIEW_EMPTY", "wait 2")
s.write("06_touch_pose.story")

# ---------------------------------------------------------------- lesson 7
s = Story()
s.add("title: Lesson 7: The cyborg arm in motion",
      "summary: The finished rig at work: key a short move on the shoulder, the wrist and the fingers, the same way as the elbow in lesson 5 (sped up, with every key in a box), then play it from two angles while the round cords swing and settle on their strips.",
      "# Lesson 6 left the app in Rig: Rig with nothing selected, Subsets, Wrap",
      "# and Touch groups closed and the strips hidden. Setup, not recorded:",
      "# the graph, with every control's row open. Keys go in by time, so the",
      "# value a field shows before typing is the last key's, held. ElbowCtrl's",
      "# avars ry has keys from lesson 5 (1, 30 and 60), so it keys without its",
      "# Set Type; tapping that would switch it back to the default.",
      "wait 4",
      "key home",
      "hold 4")
to_graph(s)
# The first run found the outliner closed on ShoulderCtrl here, with no rows
# for the controls under it. Selecting a control opens the outliner down to
# it, so select the wrist and each finger's tip to open every control's row.
for ctrl in ["WristCtrl"] + [ctrls_of(spec[0])[-1] for spec in FINGERS[:4]]:
    s.add(f"select {ctrl}", "wait 2")
s.add("glide $GRAPH_EMPTY", "click $GRAPH_EMPTY", "wait 4",
      "rec on",
      "hold 8")
s.say("Welcome to the last lesson! My rig is done, so let's put it to work. I'm in the graph workspace, with the outliner open down to each finger.")
s.add("step: Right-click empty space > Workspace > Rig: Graph, and open the outliner's rows down to each finger",
      "hold 12")
s.say("Keys for a move like this belong to a shot, not to the rig, so they go in the work file. ^The Edits notch shows that's where my edits are going already.")
s.add("glide layer_stack badge 14", "hold 10", f"expect tool layer_stack target={WORK}")
# (frame, control or "fingers", property, value, characters shown before)
# The wrist dips the hand first (rx 25), then lifts it (rx -20). The other
# way round, lifting first while the elbow and the shoulder come up, folds
# the free part of WristFiber over near the hand and it flicks back on
# frames 33 to 55 (0.95 mm wobble against the 0.5 mm check).
MOVE = [
    (30, "WristCtrl", "avars:rx", "25", 2),
    (40, "ShoulderCtrl", "avars:ry", "30", 2),
    (50, "fingers", "avars:rx", "0", 2),
    (60, "WristCtrl", "avars:rx", "-20", 3),
    (70, "fingers", "avars:rx", "45", 2),
    (90, "ShoulderCtrl", "avars:ry", "10", 3),
    (90, "ElbowCtrl", "avars:ry", "45", 2),
    (90, "WristCtrl", "avars:rx", "20", 4),
    (100, "fingers", "avars:rx", "0", 3),
    (120, "ShoulderCtrl", "avars:ry", "0", 3),
    (120, "ElbowCtrl", "avars:ry", "0", 3),
    (120, "WristCtrl", "avars:rx", "0", 3),
]
FINGERS_WORDS = "12 finger controls"   # Index to Pinky, three each
ELBOW_KEPT = {30: "ElbowCtrl ry 70, from lesson 5", 60: "ElbowCtrl ry 0, from lesson 5"}


def move_row(frame):
    """A frame's keys as a row of the box: the frame, then each key."""
    cells = [f"Frame {frame}"]
    for f, who, prop, v, _ in MOVE:
        if f == frame:
            name = FINGERS_WORDS if who == "fingers" else who
            cells.append(f"{name} {prop.split(':')[1]} {v}")
    if frame in ELBOW_KEPT:
        cells.append(f"({ELBOW_KEPT[frame]})")
    return " ; ".join(cells)


FIRST = (f"Frame 1 ; ShoulderCtrl ry 0 ; WristCtrl rx 0 ; {FINGERS_WORDS} rx 0")
MOVE_CARDS = [
    [f"The move, {SPED}x speed: at frame 1, tap each Set Type so it reads key, then type 0",
     FIRST, move_row(30), move_row(40)],
    [f"The move, {SPED}x speed: Right arrow to the frame, select the control, type the value",
     move_row(50), move_row(60), move_row(70)],
    [f"The move, {SPED}x speed: Right arrow to the frame, select the control, type the value",
     move_row(90), move_row(100), move_row(120)],
]
s.say("First, a short move to show it off. I key it the same way I keyed the elbow in the cloth lesson: select a control, go to a frame, and type a value. The elbow already has its bend from then. It's a lot of keys, so I'll speed this part up. Every key is in the box at the bottom, and in the written steps under the video, so pause whenever you need to.")
s.add("hold 20", f"speed {SPED}", "card: " + " | ".join(MOVE_CARDS[0]))
# Frame 1: switch the shoulder, the wrist and the fingers to keys, and key 0.
s.say("^Frame 1: the shoulder, the wrist, and all twelve finger controls at once each get Set Type, then a zero.")
s.add("key home", "hold 4")
pick(s, "ShoulderCtrl", 8)
s.add("tap outliner settype:ShoulderCtrl.avars:ry 8", "hold 6")
s.value("ShoulderCtrl", "avars:ry", "0", old=3)
pick(s, "WristCtrl", 8)
s.add("tap outliner settype:WristCtrl.avars:rx 8", "hold 6")
s.value("WristCtrl", "avars:rx", "0", old=3)
pick_fingers(s)
s.add(f"tap outliner settype:{FINGER_CTRLS[0]}.avars:rx 8", "hold 6")
s.value(FINGER_CTRLS[0], "avars:rx", "0", old=3)
TALK = {30: "^At 30 the wrist dips, and at 40 the shoulder lifts.",
        50: "^Then the fingers open at 50, the wrist lifts at 60, and the fingers curl at 70.",
        90: "^At 90 the arm reaches up, at 100 the fingers open again, and at 120 everything comes back to zero."}
CARD_AT = {50: 1, 90: 2}
now = 1
for frame, who, prop, v, old in MOVE:
    if frame > now:
        if frame in CARD_AT:
            s.add("card: " + " | ".join(MOVE_CARDS[CARD_AT[frame]]))
        if frame in TALK:
            s.say(TALK[frame])
        s.add(f"step {frame - now}")
        now = frame
    if who == "fingers":
        pick_fingers(s)
        s.value(FINGER_CTRLS[0], prop, v, old=old)
    else:
        pick(s, who, 8)
        s.value(who, prop, v, old=old)
s.add("hold 8", "speed 1", "card: off")
s.say("^That's every key. Back to the Rig workspace to watch it.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f quiet", "hold 10")
s.say("^Here it is. Watch the cords.")
play(s, 119, 15)
s.say("^The arm reaches up, the hand flicks, and the fingers curl and open.")
play(s, 119, 30)
s.say("^Let's swing round for another angle. Hold Alt and drag.")
s.add("dragby $VIEW_EMPTY 0.10 0.03 40 alt", "hold 8")
s.say("^From here, watch each cord swing, trail behind, and settle.")
play(s, 119, 15)
s.say("^Every end stays plugged in the whole way through.")
play(s, 119, 20)
s.say("And that's my cyborg arm, fully rigged in ovRig: controls for the arm and every finger, subsets for the cord ends, matrix movers to carry them, cloth to swing the strips, a wrap so the round cords ride along, and touch groups so an animator can just grab the arm. Not bad for a beginner! Next time, I'll use it in a shot, twice: once as a right arm, and once, flipped, as a left arm.")
s.add("hold 40",
      "rec off",
      "# Not recorded: check the keys, at frames between them.",
      "key home", "step 39",
      "expect value ShoulderCtrl avars:ry 30 0.01",
      "step 30",
      "expect value Middle/ProxCtrl avars:rx 45 0.01",
      "step 20",
      "expect value ElbowCtrl avars:ry 45 0.01",
      "key home")
s.write("07_finale.story")

# ---------------------------------------------------------------- lesson 8
# The asset in a shot, twice. Lesson 7 left the rig's layers and the work
# file unsaved. File > Save writes every changed layer; File > New scene
# makes Arms_shot.usda beside them and opens it. Two Xforms get a reference
# to ./CyborgArm.usda each (its default prim, CyborgArm), so each holds the
# whole asset: geometry, rig and deform layers, and none of the work file.
# The rig evaluates in the asset's own space, so LeftArm's scale of -1 in X
# makes every world matrix the right arm's with X negated: the same avar
# values pose the two arms as mirror images. Flipping X keeps Z up, so the
# cloth's gravity still pulls down.
ARM_X = 0.7   # each arm's translate from the middle; the arm spans x -0.80 to 0.64 in its own space


def arm_spot(spot, side):
    """A lesson 6 touch spot (world x,y,z on the asset at the origin) on the
    right arm (moved -ARM_X) or the left (flipped in X, then moved +ARM_X)."""
    x, y, z = (float(v) for v in spot.split()[1].split(","))
    x = x - ARM_X if side == "R" else ARM_X - x
    return f"world {x:.3f},{y:.3f},{z:.3f}"


def arm_path(side, ctrl):
    """A control in one of the two arms, as checks name it by path."""
    arm = "RightArm" if side == "R" else "LeftArm"
    return f"{arm}/Rig/ShoulderCtrl/{ctrl}" if ctrl != "ShoulderCtrl" else f"{arm}/Rig/ShoulderCtrl"


ELBOW = "ElbowCtrl"
WRIST = "ElbowCtrl/WristCtrl"
TIP = "ElbowCtrl/WristCtrl/Index/ProxCtrl/MidCtrl/TipCtrl"   # a Finger instance, in each copy


def reference_arm(s, arm, talk):
    """In Rig: Prim and Layer: select ARM and give it a reference to the asset."""
    s.add(f"tap outliner row:{arm} 12", "hold 6")
    if talk:
        s.say("^Then I right-click empty space, open Arcs, then Add, and pick Add reference.")
    s.add("glide $LAYER_EMPTY", "menu $LAYER_EMPTY", "tap menu wedge:composition_arcs",
          "tap menu wedge:composition_arcs.add", "tap menu wedge:composition_arcs.add.0", "hold 8",
          "expect tool composition_arcs form=open step=asset")
    if talk:
        s.say(f"It asks three things. ^First the file: ./{ASSET}, the asset, sitting next to this shot.")
    s.add(f"typeslow ./{ASSET}", "key enter", "hold 6", "expect tool composition_arcs step=target")
    if talk:
        s.say("^Next, which prim in it. Left empty, I get the file's default prim, the whole arm. ^And no time offset, so Enter once more.")
    s.add("step: Enter, Enter: no prim named, so the file's default prim, and no time offset",
          "key enter", "hold 6", "expect tool composition_arcs step=offset", "key enter", "hold 12",
          f"expect tool composition_arcs arcs=1 arc=reference:./{ASSET} form=none")


def add_transform(s):
    s.add("glide $LAYER_EMPTY", "menu $LAYER_EMPTY", "tap menu wedge:outliner.add_transform", "hold 8")


s = Story()
s.add("title: Lesson 8: One arm, used twice",
      f"summary: Save the rig's layers, start a new shot, and reference the arm's asset into it twice. Move one copy to the right, and move and flip the other with a scale of -1 in X to make a left arm from the same files, geometry and all. Then pose each arm on its own with Touch Pose, and see that the shot's poses never touch the asset.",
      "# Lesson 7 left the app in Rig: Rig at frame 1 with nothing selected,",
      "# the edit target on the work file. Setup, not recorded: let it settle.",
      "wait 4",
      "key home",
      "hold 4",
      "rec on",
      "hold 8")
s.say("Welcome back! My arm is rigged, but a rig only earns its keep once it's in a shot. Today I'll bring it into a new shot twice: once as a right arm, and once, flipped, as a left arm. Same files for both.")
s.add("hold 15")
s.add("# Save every layer changed in lessons 1 to 7.")
s.say("First, save. ^I right-click empty space, open File, and pick Save. That writes every layer I changed: the work file, the asset, and its rig and deform layers.")
s.add("glide $VIEW_EMPTY", "menu $VIEW_EMPTY", "tap menu wedge:file", "tap menu wedge:file.save", "hold 10",
      "require tool file dirty=0", "hold 8")
s.add("# A new, empty shot beside the arm's files.")
s.say("^Now File, New scene. It makes a new, empty scene file right beside the arm's files. ^I name it Arms_shot, and press Enter.")
s.add("glide $VIEW_EMPTY", "menu $VIEW_EMPTY", "tap menu wedge:file", "tap menu wedge:file.new", "hold 10",
      "tap file name 12", "typeslow Arms_shot", "key enter", "wait 20",
      "require tool file doc=Arms_shot.usda", "hold 10")
s.say("An empty shot. ^I'll build it in the graph.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.say("Each arm needs a spot to live in, and a plain transform does the job. ^Tab, Xform, Enter,")
s.make("NODE_D", "Xform", "RightArm",
       "^and Xform1 gets a double-click and the name RightArm.")
s.say("^Again for the other arm: Tab, Xform, Enter, and I rename it LeftArm.")
s.make("NODE_C", "Xform", "LeftArm")
s.add("hold 8")
s.add("# A reference to the asset under each Xform.")
s.say("Now the key step. A reference pulls a whole file in under a prim, and the file stays its own file. Adding one is in Rig: Prim and Layer, ^so I clear the selection and switch over.")
s.add("glide $GRAPH_EMPTY", "click $GRAPH_EMPTY", "hold 4")
s.workspace("$GRAPH_EMPTY", "rig.prim_layer", more=False)   # nothing selected
s.say("^In the outliner, I select RightArm.")
reference_arm(s, "RightArm", talk=True)
s.say("And there's the whole arm, under RightArm. Here's the payoff from all those layers: the reference brings the asset, and with it the geometry, the rig and the deform layers. My work file isn't part of the asset, so none of my test poses or keys come along.")
s.add("hold 20")
s.say("^LeftArm gets the very same reference.")
reference_arm(s, "LeftArm", talk=False)
s.add("hold 8")
s.add("# Place the two copies: the right moved -0.7 in X, the left moved +0.7 and flipped.")
s.say("Right now both arms sit on top of each other, at the middle. To move one, a prim needs a transform. ^With LeftArm selected, I right-click empty space and pick Add transform. That gives it a translate, a rotate and a scale.")
add_transform(s)
s.say("^Translate 0.7 in X moves it to the right of the middle. Then here's the trick: ^scale minus 1, 1, 1. A scale of minus 1 flips it across X, so it becomes a mirror image of itself. That's my left arm.")
s.value("LeftArm", "xformOp:translate", "0.7 0 0", old=20)
s.value("LeftArm", "xformOp:scale", "-1 1 1", old=20)
s.add("expect value /LeftArm xformOp:scale -1 0.001")
s.say("I flip X only. If I flipped Z instead, the arm would hang upside down, and so would gravity for its cords.")
s.add("hold 12")
s.say("^Then RightArm: select it, Add transform, and translate minus 0.7, to the left of the middle. No flip for this one.")
s.add("tap outliner row:RightArm 12", "hold 6")
add_transform(s)
s.value("RightArm", "xformOp:translate", "-0.7 0 0", old=20)
s.add("hold 6",
      "# The elbow's control on the right arm is where the asset's was, moved -0.7 in X,",
      "# and the left arm's is its mirror image, a finger tip included.",
      f"expect at {arm_path('R', ELBOW)} -1.046 0 1 0.005",
      f"expect mirror {arm_path('R', ELBOW)} {arm_path('L', ELBOW)} 0.002",
      f"expect mirror {arm_path('R', TIP)} {arm_path('L', TIP)} 0.002")
s.say("^Let's have a look in the Rig workspace.")
s.workspace("$LAYER_EMPTY", "rig.rig", more=False)
s.say("^I tap empty space and press F to frame them both.")
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f", "hold 12")
s.say("There they are! A right arm and a left arm, and they're mirror images, right down to the cords and the stand. And the flipped one isn't drawn inside out. Its surfaces still face outwards, just like the right arm's.")
s.add("hold 30")
s.add("# Pose each arm on its own with Touch Pose. The touch groups came with the asset.")
s.say("Now, are these two separate rigs, or one? Let's find out with Touch Pose. A pose in this shot is for this shot only, and this shot's file is the only layer here, so that's where it goes. ^Over to the Animate workspace.")
s.workspace("$VIEW_EMPTY", "animate", more=False)
s.add("expect tool layer_stack target=Arms_shot.usda")
s.say("^Over the right arm's forearm, the right forearm lights up. The touch groups came along in the rig layer.")
s.add("step: Move the pointer over the right arm's forearm", f"glide {arm_spot(FOREARM, 'R')} 16", "hold 10")
s.say("^A tap, and ry 60.")
s.add(f"tap {arm_spot(FOREARM, 'R')} 6 as:the_right_arm's_forearm", "hold 8",
      f"keep {arm_path('L', WRIST)}", f"keep {arm_path('R', WRIST)}",
      "tap avar value:ry 12", "hold 4", "typeslow 60", "key enter", "hold 6",
      f"expect value {arm_path('R', ELBOW)} avars:ry 60 0.01",
      f"expect value {arm_path('L', ELBOW)} avars:ry 0 0.01",
      f"expect moved {arm_path('R', WRIST)} 0.05",
      f"expect same {arm_path('L', WRIST)} 0.0005")
s.say("The right elbow bends, and the left arm doesn't budge. So each copy is a whole rig of its own.")
s.add("hold 15")
# The values panel opens beside the lead control, and with both arms framed
# the right elbow's sits over the left arm, so a tap on empty space clears
# the selection and puts it away before each tap on the other arm.
s.say("Now the left forearm. But look where the right elbow's values popped up: right on top of the left arm. ^So first I tap empty space, and the values go away.")
s.add("step: Tap empty space to clear the selection, so the values stop covering the other arm",
      "glide $VIEW_EMPTY 12", "click $VIEW_EMPTY", "hold 6", "expect selected")
s.say("^Now the left forearm is clear. A tap, and the same ry 60.")
s.add(f"glide {arm_spot(FOREARM, 'L')} 12", "hold 4",
      f"tap {arm_spot(FOREARM, 'L')} 6 as:the_left_arm's_forearm", "hold 8",
      "tap avar value:ry 12", "hold 4", "typeslow 60", "key enter", "hold 6",
      f"expect value {arm_path('L', ELBOW)} avars:ry 60 0.01",
      f"expect mirror {arm_path('R', WRIST)} {arm_path('L', WRIST)} 0.002")
s.say("The same number gives the mirror image: both forearms lift up and in, like a real pair of arms. That's what an animator wants from a left arm.")
s.add("hold 20")
s.say("^The shoulders work the same way. Empty space first, to clear the left elbow's values,")
s.add("glide $VIEW_EMPTY 12", "click $VIEW_EMPTY", "hold 6", "expect selected")
s.say("^then the right shoulder, ry 30,")
s.add(f"glide {arm_spot(PAULDRON, 'R')} 12", "hold 4",
      f"tap {arm_spot(PAULDRON, 'R')} 6 as:the_right_arm's_shoulder_plate", "hold 8",
      "tap avar value:ry 12", "hold 4", "typeslow 30", "key enter", "hold 6",
      f"expect value {arm_path('R', 'ShoulderCtrl')} avars:ry 30 0.01",
      f"expect value {arm_path('L', 'ShoulderCtrl')} avars:ry 0 0.01")
s.say("^empty space again,")
s.add("glide $VIEW_EMPTY 12", "click $VIEW_EMPTY", "hold 6", "expect selected")
s.say("^and then the left shoulder, ry 30.")
s.add(f"glide {arm_spot(PAULDRON, 'L')} 12", "hold 4",
      f"tap {arm_spot(PAULDRON, 'L')} 6 as:the_left_arm's_shoulder_plate", "hold 8",
      "tap avar value:ry 12", "hold 4", "typeslow 30", "key enter", "hold 6",
      f"expect value {arm_path('L', 'ShoulderCtrl')} avars:ry 30 0.01",
      f"expect mirror {arm_path('R', WRIST)} {arm_path('L', WRIST)} 0.002",
      f"expect mirror {arm_path('R', TIP)} {arm_path('L', TIP)} 0.002")
s.say("Two arms, one pose, mirrored.")
s.add("hold 20")
s.add("# The poses are in the shot's file; the asset's layers are untouched.")
s.say("Last, ^I save the shot. File, Save.")
s.add("glide $VIEW_EMPTY", "menu $VIEW_EMPTY", "tap menu wedge:file", "tap menu wedge:file.save", "hold 10",
      "require tool file dirty=0")
s.say("^The Edits notch says Arms_shot. Every pose went into the shot's own file, and the arm's files stay exactly as I saved them. Any other shot can reference the same arm, as many times as it likes.")
s.add("glide layer_stack badge 14", "hold 20")
s.say("And that's the whole course: a cyborg arm rigged from scratch in ovRig, with controls, finger classes, cord subsets, movers, cloth, a wrap and touch groups, kept in tidy layers so it drops into any shot as a right arm or a left one. Not bad for a beginner! Thanks for learning along with me.")
s.add("hold 40",
      "rec off")
s.write("08_two_arms.story")
print("wrote 8 storyboards")
