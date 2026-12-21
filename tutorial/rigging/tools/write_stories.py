#!/usr/bin/env python3
"""Writes the six rigging storyboards into DIR:

    python tutorial/rigging/tools/write_stories.py tutorial/rigging/storyboards

The lessons repeat the same few moves for every joint (make a control, type
its rest values, make its constraint, bring in the joint and wire them), so
they are written from here rather than by hand. Edit the narration or the
steps here and run it again; the .story files it writes are what
expand.py reads. The cord-end points are on the starter's CordStrips mesh,
two rows in from each plugged-in end, in world metres."""
import os
import sys

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)

LOW = "world -0.008,0.061,0.348"   # the Core cord's lowest point

SOCKET = ["0.155,0.000,0.987", "0.152,-0.043,0.974", "0.152,-0.046,1.010",
          "0.149,0.026,0.949", "0.149,-0.018,0.945", "0.150,0.048,1.010",
          "0.151,-0.035,1.029", "0.153,0.027,1.032", "0.152,0.043,0.978"]
UPPER = ["-0.214,0.101,0.960", "-0.154,-0.091,0.934", "-0.214,0.051,0.920",
         "-0.266,0.081,1.046", "-0.144,-0.117,0.997", "-0.274,0.021,0.901",
         "-0.213,0.043,1.075", "-0.184,-0.109,0.963"]
FORE = ["-0.451,0.050,0.931", "-0.502,0.075,1.035", "-0.466,0.063,0.929",
        "-0.477,-0.026,1.091", "-0.567,0.000,0.914", "-0.514,0.002,0.913",
        "-0.574,0.057,1.001"]
HAND = ["-0.602,0.079,1.001", "-0.641,-0.021,1.067"]


class Story:
    def __init__(self):
        self.lines = []

    def add(self, *lines):
        self.lines.extend(lines)

    def say(self, text):
        self.lines.append(f"say: {text}")

    def enter(self, node):
        self.add(f"tap noodles node:{node}",
                 f"menuon noodles node:{node}",
                 "tap menu wedge:noodles.node",
                 "tap menu wedge:noodles.enter",
                 "hold 6")

    def make(self, spot, kind, name):
        self.add(f"glide ${spot}", "key tab", f"typeslow {kind} {name}", "key enter", "hold 4")

    def value(self, prim, prop, new, old=1):
        self.add(f"tap outliner value:{prim}.{prop}", f"erase {old}",
                 f"typeslow {new}", "key enter", "hold 3")

    def bring(self, spot, joint):
        self.add(f"glide ${spot}", f"menu ${spot}", "tap menu wedge:noodles.bring",
                 f"typeslow {joint}", "key enter", "hold 4")

    def wire(self, src, pin, dst):
        self.add(f"wire noodles out:{src}.rigExec:{pin} node:{dst}", "hold 4")

    def workspace(self, where, ws, more=True):
        # where: a $SPOT, or `noodles node:NAME` for a menu on a node. In
        # the graph with a node selected the ring is full (its Node wedge
        # makes eight), so Workspace, the menu's last item, is under More.
        if where.startswith("$"):
            self.add(f"glide {where}", f"menu {where}")
        else:
            self.add(f"menuon {where}")
        if more:
            self.add("tap menu wedge:more")
        self.add("tap menu wedge:workspace", f"tap menu wedge:workspace.{ws}", "hold 10")

    def write(self, name):
        with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
            f.write("\n".join(self.lines) + "\n")


# ---------------------------------------------------------------- lesson 1
s = Story()
s.add("title: Lesson 1: Controls for the arm",
      "summary: Step into the cyborg arm in the node graph, make a rig root, then build a control and a parent constraint for the shoulder, the elbow and the wrist, each driving its joint, shrink the controls' circles and give the elbow a test bend.",
      "run: rig",
      "# The app opens in Rig: Graph on a scratch copy of starter/CyborgArm_start.usda.",
      "# Setup, not recorded: let the arm load.",
      "wait 40",
      "rec on",
      "hold 10")
s.say("Hey, and welcome! Today we're rigging this cyborg arm in ovRig, and we're building every bit of it with ovRig's own tools.")
s.add("hold 20")
s.say("^On the left is the node graph. That's where the rig gets built, one node at a time.")
s.add("glide 0.27 0.45 16", "hold 6")
s.say("And ^over on the right is the outliner. It lists everything in the scene, and it's where we'll type in our numbers.")
s.add("glide outliner row:CyborgArm 16", "hold 8")
s.say("Right now the graph shows the top of the scene, and the whole arm is one node. ^Select it, right-click, and pick Node, then Enter, to step inside.")
s.enter("CyborgArm")
s.add("hold 6")
s.say("Inside are the arm's parts: the socket with its chain of joints, the stand, and the cords. ^Up here, the breadcrumbs show where we are. Tap one any time to climb back out.")
s.add("glide noodles crumb:CyborgArm 16", "hold 15")
s.add("# The rig root.")
s.say("Every rig starts with a root, a node that holds all of its controls. ^Point at an empty spot, press Tab, and type what kind of node you want and its name. Root, then Rig.")
s.make("NODE_D", "Root", "Rig")
s.add("hold 6")
s.say("There's our root. ^Let's step inside it too.")
s.enter("Rig")
s.add("hold 6")
s.add("# The shoulder.")
s.say("Now the shoulder's control. ^Same move. Tab, then Control, and we'll call it ShoulderCtrl.")
s.make("NODE_A", "Control", "ShoulderCtrl")
s.add("hold 4")
s.say("A new control sits at the origin until we tell it where to rest. ^And look, the outliner already lists its properties right under it.")
s.add("glide outliner value:ShoulderCtrl.rest:tx 12", "hold 8")
s.say("The rest values put it right on the shoulder joint. ^Rest tx is minus 0.046,")
s.value("ShoulderCtrl", "rest:tx", "-0.046")
s.say("^rest tz is 1, one metre up,")
s.value("ShoulderCtrl", "rest:tz", "1")
s.say("^and rest ry is minus 90, which turns it to point down the arm.")
s.value("ShoulderCtrl", "rest:ry", "-90")
s.add("hold 8")
s.say("A control on its own doesn't move anything. To make the joint follow it, we add a parent constraint. ^Tab, ParentConstraint, and name it ShoulderParent.")
s.make("NODE_B", "ParentConstraint", "ShoulderParent")
s.say("^Drag from its sources pin onto the control. Now the constraint copies whatever the control does.")
s.wire("ShoulderParent", "sources", "ShoulderCtrl")
s.add("hold 4")
s.say("Next it needs the joint to move. The joint lives over in the arm's chain, so ^right-click an empty spot, pick Bring in, and type Shoulder.")
s.bring("NODE_C", "Shoulder")
s.say("That's the shoulder joint, brought in as a guest so we can wire to it from here. ^Drag the constraint's moves pin onto it.")
s.wire("ShoulderParent", "moves", "Shoulder")
s.add("hold 12")
s.add("# The elbow, inside the shoulder's control.")
s.say("The elbow's control goes inside the shoulder's, so it rides along whenever the shoulder turns. ^Step into ShoulderCtrl.")
s.enter("ShoulderCtrl")
s.say("^Tab, Control, ElbowCtrl.")
s.make("NODE_A", "Control", "ElbowCtrl")
s.add("hold 4")
s.say("Its rest values are measured from the shoulder's control now, so all it needs is ^rest tz of 0.3, the length of the upper arm.")
s.value("ElbowCtrl", "rest:tz", "0.3")
s.say("^Then its constraint, ElbowParent, wired to the control,")
s.make("NODE_B", "ParentConstraint", "ElbowParent")
s.wire("ElbowParent", "sources", "ElbowCtrl")
s.say("^and the elbow joint, brought in and wired to the moves pin.")
s.bring("NODE_C", "Elbow")
s.wire("ElbowParent", "moves", "Elbow")
s.add("hold 10")
s.add("# The wrist, inside the elbow's control.")
s.say("Same again for the wrist, one level deeper. ^Into ElbowCtrl,")
s.enter("ElbowCtrl")
s.say("^and make WristCtrl.")
s.make("NODE_A", "Control", "WristCtrl")
s.add("hold 4")
s.say("^Rest tz is 0.258, the forearm's length,")
s.value("WristCtrl", "rest:tz", "0.258")
s.say("^and rest rz is minus 90, a quarter roll so it lines up with the hand.")
s.value("WristCtrl", "rest:rz", "-90")
s.say("^WristParent, wired to the control,")
s.make("NODE_B", "ParentConstraint", "WristParent")
s.wire("WristParent", "sources", "WristCtrl")
s.say("^and the wrist joint, brought in and wired up.")
s.bring("NODE_C", "Wrist")
s.wire("WristParent", "moves", "Wrist")
s.add("hold 12")
s.add("# Smaller circles: the guide is a circle of radius 1, a metre across the arm.")
s.say("A control's circle starts out a metre across, which is way too big for this arm. ^Select ShoulderCtrl in the outliner, then Shift-tap ElbowCtrl and WristCtrl to add them.")
s.add("tap outliner row:ShoulderCtrl 12", "tap outliner row:ElbowCtrl 8 shift", "tap outliner row:WristCtrl 8 shift", "hold 6")
s.say("With all three selected, a value we type goes to every one of them. ^Set guide scale X, Y and Z to 0.08.")
for axis in "XYZ":
    s.value("ShoulderCtrl", f"guide:scale{axis}", "0.08")
s.add("hold 8")
s.add("# A test bend.")
s.say("Let's see if it works. ^Select ElbowCtrl and type 45 into avars ry, the elbow's bend.")
s.add("tap outliner row:ElbowCtrl 12")
s.value("ElbowCtrl", "avars:ry", "45")
s.say("To see the arm itself, ^right-click empty space in the graph, and under More, switch to the Rig workspace.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("There it is. The forearm lifts at the elbow, and the hand comes along for the ride.")
s.add("hold 40")
s.say("^Undo puts it back to rest. Next time, we give that hand some fingers.")
s.add("tap view undo 14", "hold 30")
s.write("01_arm_controls.story")

# ---------------------------------------------------------------- lesson 2
FINGERS = [
    # (name, joints, control names, proximal rest values, mid tz, tip tz)
    ("Index", ("Index_Proximal", "Index_Middle", "Index_Distal"),
     ("IndexProxCtrl", "IndexMidCtrl", "IndexTipCtrl"),
     [("rest:tx", "0.029"), ("rest:tz", "0.094"), ("rest:ry", "-5")], "0.042", "0.026"),
    ("Middle", ("Middle_Proximal", "Middle_Middle", "Middle_Distal"),
     ("MiddleProxCtrl", "MiddleMidCtrl", "MiddleTipCtrl"),
     [("rest:tx", "0.0095"), ("rest:tz", "0.098")], "0.046", "0.03"),
    ("Ring", ("Ring_Proximal", "Ring_Middle", "Ring_Distal"),
     ("RingProxCtrl", "RingMidCtrl", "RingTipCtrl"),
     [("rest:tx", "-0.0105"), ("rest:tz", "0.095"), ("rest:ry", "4")], "0.043", "0.028"),
    ("Pinky", ("Pinky_Proximal", "Pinky_Middle", "Pinky_Distal"),
     ("PinkyProxCtrl", "PinkyMidCtrl", "PinkyTipCtrl"),
     [("rest:tx", "-0.0295"), ("rest:tz", "0.087"), ("rest:ry", "9")], "0.034", "0.021"),
    ("Thumb", ("Thumb_Metacarpal", "Thumb_Proximal", "Thumb_Distal"),
     ("ThumbBaseCtrl", "ThumbMidCtrl", "ThumbTipCtrl"),
     [("rest:tx", "0.03"), ("rest:ty", "-0.006"), ("rest:tz", "0.022"),
      ("rest:rx", "-26.9609"), ("rest:ry", "26.1681"), ("rest:rz", "-72.6498")], "0.04", "0.032"),
]


def parent_name(ctrl):
    return ctrl.replace("Ctrl", "Parent")


def finger(s, row, spec, talk):
    """One finger's chain. talk: narrate every step (the index finger)."""
    name, joints, ctrls, prox, mid, tip = spec
    a, b, c = f"F{row}_A", f"F{row}_B", f"F{row}_C"
    if talk:
        s.say(f"Let's start with the index finger. Its first knuckle gets a control called IndexProxCtrl, Prox for proximal. ^Tab, Control, IndexProxCtrl.")
    s.make(a, "Control", ctrls[0])
    s.add("hold 3")
    if talk:
        s.say("From the wrist, it rests ^0.029 across, 0.094 along the hand, and turned minus 5 degrees, so the knuckles fan out a little.")
    for prop, v in prox:
        s.value(ctrls[0], prop, v)
    if talk:
        s.say("^Its constraint, IndexProxParent, wired to the control,")
    s.make(b, "ParentConstraint", parent_name(ctrls[0]))
    s.wire(parent_name(ctrls[0]), "sources", ctrls[0])
    if talk:
        s.say("^and the knuckle's joint, Index_Proximal, brought in and wired to moves.")
    s.bring(c, joints[0])
    s.wire(parent_name(ctrls[0]), "moves", joints[0])
    for level, (ctrl, joint, tz) in enumerate(((ctrls[1], joints[1], mid), (ctrls[2], joints[2], tip))):
        if talk and level == 0:
            s.say("The middle knuckle's control goes inside this one, just like the elbow went inside the shoulder. ^Step into IndexProxCtrl,")
        if talk and level == 1:
            s.say("^One more level for the fingertip. IndexTipCtrl, 0.026 along, its constraint, and Index_Distal.")
        s.enter(ctrls[level])
        if talk and level == 0:
            s.say("^and make IndexMidCtrl, resting 0.042 further along, with IndexMidParent and the Index_Middle joint.")
        s.make("NODE_A", "Control", ctrl)
        s.add("hold 3")
        s.value(ctrl, "rest:tz", tz)
        s.make("NODE_B", "ParentConstraint", parent_name(ctrl))
        s.wire(parent_name(ctrl), "sources", ctrl)
        s.bring("NODE_C", joint)
        s.wire(parent_name(ctrl), "moves", joint)
    if talk:
        s.say("That's one whole finger. ^Tap WristCtrl in the breadcrumbs to climb back up to the hand.")
    s.add("tap noodles crumb:WristCtrl 12", "hold 8")


s = Story()
s.add("title: Lesson 2: Controls for the fingers",
      "summary: Inside the wrist control, build a chain of three controls for each finger and the thumb, each with its parent constraint and joint, shrink their circles and curl a fist.",
      "# Lesson 1 left the app in Rig: Rig.",
      "rec on",
      "hold 8")
s.say("Welcome back! The arm bends at the shoulder, the elbow and the wrist. Now let's rig the fingers.")
s.add("hold 15")
s.say("The node graph lives in the Rig Graph workspace, so ^right-click empty space and switch back to it.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.say("The finger controls go inside the wrist control, so they move with the hand. ^Find WristCtrl in the outliner and select it. The graph jumps to it.")
s.add("tap outliner row:WristCtrl 14", "hold 8")
s.say("^Now step inside it.")
s.enter("WristCtrl")
finger(s, 1, FINGERS[0], True)
s.say("The other fingers work exactly the same way, just with their own numbers, so let's speed through them.")
s.add("hold 20", "speed 6")
s.say("^The middle finger,")
finger(s, 2, FINGERS[1], False)
s.say("^the ring finger,")
finger(s, 3, FINGERS[2], False)
s.say("^and the pinky.")
finger(s, 4, FINGERS[3], False)
s.say("^The thumb is the same chain of three, ThumbBaseCtrl, ThumbMidCtrl and ThumbTipCtrl. Its base sits at an angle, so it takes all six rest values.")
finger(s, 5, FINGERS[4], False)
s.add("speed 1", "hold 10")
s.add("# Smaller circles for all fifteen finger controls.")
s.say("That's all fifteen. Their circles need shrinking too, so ^select IndexProxCtrl, then Shift-tap every other finger control to add it.")
s.add("tap outliner row:IndexProxCtrl 12")
s.add("speed 2")
first = True
for spec in FINGERS:
    for ctrl in spec[2]:
        if ctrl == "IndexProxCtrl":
            continue
        s.add(f"tap outliner row:{ctrl} 6 shift")
s.add("speed 1", "hold 6")
s.say("^Guide scale X, Y and Z, 0.015 each.")
for axis in "XYZ":
    s.value("IndexProxCtrl", f"guide:scale{axis}", "0.015")
s.add("hold 8")
s.add("# A fist: the four fingers curl about their own x.")
s.say("Now for a fist. The thumb bends its own way, so ^Ctrl-tap its three controls to take them out of the selection.")
s.add("tap outliner row:ThumbBaseCtrl 10 ctrl", "tap outliner row:ThumbMidCtrl 6 ctrl", "tap outliner row:ThumbTipCtrl 6 ctrl", "hold 6")
s.say("^Avars rx is a knuckle's curl. 40 on all twelve at once.")
s.value("IndexProxCtrl", "avars:rx", "40")
s.say("^Switch to the Rig workspace to see it,")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("^and press F to frame the hand.")
s.add("key f", "hold 10")
s.say("Look at that, a proper fist! Every knuckle curls, and each fingertip follows the knuckle before it.")
s.add("hold 40")
s.say("^Undo opens the hand again. Next up, getting those cords ready for cloth.")
s.add("tap view undo 14", "hold 30")
s.write("02_fingers.story")

# ---------------------------------------------------------------- lesson 3
s = Story()
s.add("title: Lesson 3: Subsets for the cord ends",
      "summary: Open Subsets on the cord strips, make a point subset for the cord ends plugged into the socket, the upper arm, the forearm and the hand, with Through on to reach ends inside their jacks, then pour all four into one pins subset.",
      "# Lesson 2 left the app in Rig: Rig, framed on the hand.",
      "rec on",
      "hold 8")
s.say("Welcome back! The arm and the hand are rigged. Now it's the cords' turn.")
s.add("hold 15")
s.say("^Tap empty space to clear the selection, and press F to frame the whole arm again.")
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f", "hold 10")
s.say("Each of these hanging cords is a thin ribbon, a cloth strip, all in one mesh called CordStrips. ^In the next lesson a cloth mover will make them swing.")
s.add(f"glide {LOW} 16", "hold 10")
s.say("But first, ovRig needs to know which points are plugged in, the ends that sit in a jack. We mark those with geom subsets, named groups of points on a mesh. ^Right-click a cord and open Subsets.")
s.add(f"menuon {LOW}", "tap menu row:Subsets 10", "hold 10")
s.say("The subsets already here are the cords' materials. ^Tap Add point subset and call it socket_ends.")
s.add("tap subsets add:point 12", "typeslow socket_ends", "key enter", "hold 6")
s.say("A lot of these ends are tucked inside their jacks, behind the arm's shell. ^Turn on Through, so a tap reaches the nearest cord point even when something's in front of it.")
s.add("tap subsets through 12", "hold 6")
s.say("^Then drag the radius out a few centimetres, so one tap takes the last few rows of a cord's end.")
s.add("glide subsets field:radius 12")
for _ in range(6):
    s.add("pull subsets field:radius $RADIUS_STEP 4")
s.add("hold 6")
s.say("Now ^tap each cord end plugged into the shoulder socket. There are nine of them.")
for p in SOCKET:
    s.add(f"tap world {p} 6")
s.add("hold 12")
s.say("Next, ^a subset called upper_arm_ends, for the eight ends plugged into the upper arm.")
s.add("tap subsets add:point 12", "typeslow upper_arm_ends", "key enter", "hold 4")
for p in UPPER:
    s.add(f"tap world {p} 6")
s.add("hold 10")
s.say("^Then forearm_ends, seven of them around the forearm,")
s.add("tap subsets add:point 12", "typeslow forearm_ends", "key enter", "hold 4")
for p in FORE:
    s.add(f"tap world {p} 6")
s.add("hold 8")
s.say("^and hand_ends, just the two at the back of the hand.")
s.add("tap subsets add:point 12", "typeslow hand_ends", "key enter", "hold 4")
for p in HAND:
    s.add(f"tap world {p} 6")
s.add("hold 12")
s.say("The cloth wants one subset of every point it should hold still, so ^add one more, called pins.")
s.add("tap subsets add:point 12", "typeslow pins", "key enter", "hold 6")
s.say("Dragging one subset onto another pours its points in. ^Drag each of the four onto pins.")
for name in ("socket_ends", "upper_arm_ends", "forearm_ends", "hand_ends"):
    s.add(f"wire subsets row:{name} row:pins 14", "hold 4")
s.add("hold 10")
s.say("And that's every plugged-in end, all in one place. Next time, we make these cords move.")
s.add("hold 30")
s.write("03_subsets.story")

# ---------------------------------------------------------------- lessons 4 to 6
# The movers are tried as they go on: a control is turned in the outliner
# (Rig: Graph), and what the mover does is seen in Rig: Rig, which has the
# viewport but no outliner. The workspace ring opens on a node by name, so
# a switch from the graph opens it on a node that is in view.
FINGER_CTRLS = [c for spec in FINGERS[:4] for c in spec[2]]   # the twelve that curl


def add_mover(s, family, op):
    s.add(f"menuon {LOW}", "tap menu wedge:operators.add",
          f"tap menu wedge:operators.family.{family}",
          f"tap menu wedge:operators.add.{op}", "hold 10")


def frame_all(s, node):
    s.add(f"menuon noodles node:{node}", "tap menu wedge:noodles.frame", "hold 8")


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
      "summary: Add a matrix mover for the shoulder, the elbow and the wrist. Wire each one to its control, turn that control to see what the mover does, then weight it from its subset so only its own cord ends ride along.",
      "# Lesson 3 left the app in Rig: Rig with Subsets open.",
      "rec on",
      "hold 8")
s.say("Welcome back! Last time we marked where every cord plugs in. Now let's make those ends follow the arm.")
s.add("hold 15")
s.say("That's the job of a matrix mover. It takes the points you give it and moves them exactly the way a control moves. We'll add one for each part of the arm, and try each one out as we go.")
s.add("hold 20")
s.add("# Matrix mover one: the upper arm.")
s.say("^Right-click a cord, open Add operator, then Bind, and pick Matrix.")
add_mover(s, "bind", "RigExecMatrixMover")
s.say("ovRig jumps to the graph with the new mover selected. ^Right-click it and pick Frame all, so we can see the rig's controls too.")
frame_all(s, "CordStrips_matrix")
s.say("^Drag its transform pin onto ShoulderCtrl. Now this mover copies whatever the shoulder does.")
s.wire("CordStrips_matrix", "transform", "ShoulderCtrl")
s.add("hold 6")
s.say("Let's try it out. ^Select ShoulderCtrl in the outliner, and set avars ry to 30 to raise the shoulder.")
pick(s, "ShoulderCtrl")
s.value("ShoulderCtrl", "avars:ry", "30", old=2)
s.add("expect value ShoulderCtrl avars:ry 30 0.01")
s.say("^Now over to the Rig workspace to see it.")
to_rig(s, "ShoulderCtrl")
s.add("keep points")
s.say("The arm lifts, and look, every single cord comes along with it, even the ones plugged into the socket. ^Their jacks are empty now! Until we weight it, a matrix mover moves every point on the mesh.")
s.add(f"glide world {SOCKET[0]} 16", "hold 30")
s.say("We only want the upper arm's ends. Subsets is still open, so ^select upper_arm_ends, and tap Weight with this mover.")
s.add("tap subsets row:upper_arm_ends 12", "tap subsets weight:CordStrips_matrix 12", "hold 8")
s.add("expect points moved 0.05")
s.say("That's more like it. Only the eight ends plugged into the upper arm ride along with it. ^The rest of each cord stays where it was, and just stretches to reach them.")
s.add(f"glide {LOW} 16", "hold 30")
s.add("# Matrix mover two: the forearm. The shoulder stays raised.")
s.say("Next up, the forearm. ^Right-click a cord and add another matrix mover the same way.")
add_mover(s, "bind", "RigExecMatrixMover")
frame_all(s, "CordStrips_matrix2")
s.say("ElbowCtrl sits inside the shoulder's control, so ^bring it in as a guest,")
s.bring("GUEST_1", "ElbowCtrl")
s.say("^and drag this mover's transform pin onto it.")
s.wire("CordStrips_matrix2", "transform", "ElbowCtrl")
s.add("hold 6")
s.say("^Select ElbowCtrl, and bend the elbow to 50.")
pick(s, "ElbowCtrl")
s.value("ElbowCtrl", "avars:ry", "50", old=2)
s.add("expect value ElbowCtrl avars:ry 50 0.01")
s.say("^Back to the Rig workspace.")
to_rig(s, "ElbowCtrl")
s.say("Same story as before. Until it's weighted, the new mover swings the whole mesh along with the forearm.")
s.add("hold 30")
s.say("^Select forearm_ends, and tap Weight with the second mover.")
s.add("tap subsets row:forearm_ends 12", "tap subsets weight:CordStrips_matrix2 12", "hold 8")
s.say("Now the forearm's seven ends follow the forearm, and the upper arm's ends still follow the upper arm.")
s.add("hold 30")
s.add("# Matrix mover three: the hand. The shoulder and the elbow stay posed.")
s.say("^And one more, for the hand.")
add_mover(s, "bind", "RigExecMatrixMover")
frame_all(s, "CordStrips_matrix3")
s.say("^Bring in WristCtrl and wire it up.")
s.bring("GUEST_2", "WristCtrl")
s.wire("CordStrips_matrix3", "transform", "WristCtrl")
s.add("hold 6")
s.say("^Select WristCtrl, and bend the wrist: avars rx, 30.")
pick(s, "WristCtrl")
s.value("WristCtrl", "avars:rx", "30", old=2)
s.add("expect value WristCtrl avars:rx 30 0.01")
s.say("^Into the Rig workspace,")
to_rig(s, "WristCtrl")
s.say("and there goes the whole mesh again, riding along with the hand this time.")
s.add("hold 25")
s.say("^Select hand_ends, and tap Weight with the third mover.")
s.add("tap subsets row:hand_ends 12", "tap subsets weight:CordStrips_matrix3 12", "hold 8")
s.say("And the socket's ends don't need a mover at all. ^The socket never moves.")
s.add(f"glide world {SOCKET[0]} 16", "hold 12")
s.say("So now every plugged-in end rides with its own part of the arm. ^But the rest of each cord is left hanging where it started, stretched out to reach its ends. Making the cords hang and swing is the cloth mover's job, and that's next time.")
s.add(f"glide {LOW} 16", "hold 40")
s.write("04_cord_ends.story")

# ---------------------------------------------------------------- lesson 5
s = Story()
s.add("title: Lesson 5: Cloth that hangs, swings and settles",
      "summary: Add a cloth mover after the matrix movers, pin it with the pins subset, give it gravity for an arm in metres with Z up, key a bend of the elbow, then tune damping and bend compliance while the cords swing and settle.",
      "# Lesson 4 left the shoulder, the elbow and the wrist posed in Rig: Rig.",
      "# Setup, not recorded: put them back at rest. With both selected, one",
      "# value goes to the shoulder's and the elbow's avars ry.",
      "wait 4")
to_graph(s)
pick(s, "ShoulderCtrl", 8)
s.add("tap outliner row:ElbowCtrl 8 shift")
s.value("ShoulderCtrl", "avars:ry", "0", old=3)
pick(s, "WristCtrl", 8)
s.value("WristCtrl", "avars:rx", "0", old=3)
s.add("expect value ShoulderCtrl avars:ry 0 0.01",
      "expect value ElbowCtrl avars:ry 0 0.01",
      "expect value WristCtrl avars:rx 0 0.01")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.add("wait 10",
      "rec on",
      "hold 8")
s.say("Welcome back! The cord ends follow the arm now. This time, a cloth mover makes the rest of each cord hang and swing, and we'll tune how it settles.")
s.add("hold 15")
s.add("# The cloth mover.")
s.say("^Right-click a cord, open Add operator, then Simulate, and pick Cloth.")
add_mover(s, "simulate", "RigExecClothMover")
s.say("It goes on after the matrix movers, so the cloth starts from wherever they've carried the ends.")
s.add("hold 8")
s.say("And whoa, the cords just dropped right out of the shot! Nothing's holding them yet, so they fall.")
s.add("hold 12")
s.say("Subsets is still open. ^Select pins, and tap Pin on the cloth. Every plugged-in end now holds its cord.")
s.add("tap subsets row:pins 12", "tap subsets pin:CordStrips_cloth 12", "hold 12")
s.say("Better, but they still aren't hanging down. They're all yanked off the same way, way too hard. That's gravity.")
s.add("hold 20")
s.add("# Gravity: the scene is in metres, Z up.")
s.say("The cloth's settings live in the outliner, so ^switch to the graph and select CordStrips_cloth.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.say("Here are the cloth's dials: ^gravity, damping, how easily the cords bend, and a few more.")
s.add("glide outliner value:CordStrips_cloth.inputs:gravity 12", "hold 4",
      "glide outliner value:CordStrips_cloth.inputs:damping 10", "hold 4",
      "glide outliner value:CordStrips_cloth.inputs:bendCompliance 10", "hold 8")
s.say("Out of the box, gravity pulls along Y, in centimetres. This arm is in metres, with Z pointing up, so ^gravity becomes 0, 0, minus 9.81.")
s.value("CordStrips_cloth", "inputs:gravity", "(0, 0, -9.81)", old=12)
s.say("^Back to the Rig workspace.")
to_rig(s, "CordStrips_cloth")
s.say("There we go. Now the cords hang straight down, like real cables.")
s.add("hold 30")
s.add("# Key the elbow so the cords have something to swing from.")
s.say("To see them swing, the arm has to move. ^In the graph, select ElbowCtrl, and tap the Set Type next to avars ry, so what we type becomes a key.")
to_graph(s)
pick(s, "ElbowCtrl", 14)
s.add("tap outliner settype:ElbowCtrl.avars:ry 10", "hold 6")
s.say("^Frame 1, a key at 0.")
s.value("ElbowCtrl", "avars:ry", "0", old=3)
s.say("^Thirty frames on, bend it up to 70,")
s.add("step 29")
s.value("ElbowCtrl", "avars:ry", "70", old=3)
s.say("^and thirty frames after that, back down to 0.")
s.add("step 30")
s.value("ElbowCtrl", "avars:ry", "0", old=3)
s.add("hold 8")
s.add("# Plays: assemble.py slows a cue's steps when its words outlast them, so")
s.add("# a line said over a play is kept short, or gets a second play, to keep")
s.add("# the cloth at its recorded speed.")
s.add("# Damping 2, its default: the swing outlasts the 16-frame window.")
s.say("^Back to the Rig workspace. Damping is still at its default, 2.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.say("^Home, and play.")
play(s, 90, 8)
s.say("^Watch it again. They're still swinging when the arm stops, then suddenly snap still.")
play(s, 119, 40)
s.say("^That's the window. Each frame is worked out from the sixteen before it, so a swing older than that gets dropped.")
play(s, 110, 8)
play(s, 110, 8)
s.add("# Damping 30: far too much.")
s.say("More damping drains the swing faster. Let's try way too much first. ^In the graph, select the cloth, and set damping to 30.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.value("CordStrips_cloth", "inputs:damping", "30", old=3)
s.add("expect value CordStrips_cloth inputs:damping 30 0.01")
s.say("^Back to Rig, home, and play.")
to_rig(s, "CordStrips_cloth")
play(s, 90, 8)
s.say("^Now they barely swing at all, like they're moving through honey.")
play(s, 110, 20)
s.add("# Damping 8: settles inside the window.")
s.say("The sweet spot is in between. ^Damping 8.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.value("CordStrips_cloth", "inputs:damping", "8", old=3)
s.add("expect value CordStrips_cloth inputs:damping 8 0.01")
s.say("^Home, and play. Keep an eye on the cords after the arm stops.")
to_rig(s, "CordStrips_cloth")
play(s, 110, 8)
s.say("^That's the one. They swing with the elbow, trail behind as it drops, then come to rest well inside the window.")
play(s, 110, 8)
play(s, 110, 12)
s.add("# Bend compliance: softer, then undo.")
s.say("One more dial. Bend compliance sets how easily a cord bends. ^Back in the graph, raise it from 0.001 to 0.05.")
to_graph(s)
pick(s, "CordStrips_cloth", 14)
s.value("CordStrips_cloth", "inputs:bendCompliance", "0.05", old=7)
s.say("^Rig workspace, home, and play.")
to_rig(s, "CordStrips_cloth")
play(s, 90, 8)
s.say("^Softer cords curl and flop around a lot more as they swing.")
play(s, 110, 20)
s.say("Great for loose wires, but these are chunky cables. ^So undo puts the stiffness back.")
s.add("tap view undo 14", "hold 10")
s.add("expect value CordStrips_cloth inputs:bendCompliance 0.001 0.0001")
s.say("^And that's the cloth tuned. Damping is your main dial for how it settles.")
play(s, 119, 60)
s.say("Next time, we put the whole arm through its paces.")
s.add("hold 30")
s.write("05_cloth.story")

# ---------------------------------------------------------------- lesson 6
s = Story()
s.add("title: Lesson 6: The cyborg arm in motion",
      "summary: The finished rig at work: a short move keyed on the shoulder, the elbow, the wrist and the fingers, played from two angles while the cords swing and settle.",
      "# Lesson 5 left the app in Rig: Rig on frame 111, the cloth selected and",
      "# Subsets open. Setup, not recorded: close Subsets and key the move in",
      "# the graph. Keys go in by time, so the value a field shows before",
      "# typing is the last key's, held. ElbowCtrl's avars ry has keys from",
      "# lesson 5 (1, 30 and 60), so it keys without its Set Type; tapping",
      "# that would switch it back to the default.",
      "wait 4",
      "tap subsets close 8",
      "key home",
      "hold 4")
to_graph(s)
# Frame 1: switch the shoulder, the wrist and the fingers to keys, and key 0.
pick(s, "ShoulderCtrl", 8)
s.add("tap outliner settype:ShoulderCtrl.avars:ry 8", "hold 6")
s.value("ShoulderCtrl", "avars:ry", "0", old=3)
pick(s, "WristCtrl", 8)
s.add("tap outliner settype:WristCtrl.avars:rx 8", "hold 6")
s.value("WristCtrl", "avars:rx", "0", old=3)
pick_fingers(s)
s.add(f"tap outliner settype:{FINGER_CTRLS[0]}.avars:rx 8", "hold 6")
s.value(FINGER_CTRLS[0], "avars:rx", "0", old=3)
# (frame, control or "fingers", property, value, characters shown before)
MOVE = [
    (30, "WristCtrl", "avars:rx", "-25", 2),
    (40, "ShoulderCtrl", "avars:ry", "30", 2),
    (50, "fingers", "avars:rx", "0", 2),
    (60, "WristCtrl", "avars:rx", "20", 4),
    (70, "fingers", "avars:rx", "45", 2),
    (90, "ShoulderCtrl", "avars:ry", "10", 3),
    (90, "ElbowCtrl", "avars:ry", "45", 2),
    (90, "WristCtrl", "avars:rx", "-20", 3),
    (100, "fingers", "avars:rx", "0", 3),
    (120, "ShoulderCtrl", "avars:ry", "0", 3),
    (120, "ElbowCtrl", "avars:ry", "0", 3),
    (120, "WristCtrl", "avars:rx", "0", 4),
]
now = 1
for frame, who, prop, v, old in MOVE:
    if frame > now:
        s.add(f"step {frame - now}")
        now = frame
    if who == "fingers":
        pick_fingers(s)
        s.value(FINGER_CTRLS[0], prop, v, old=old)
    else:
        pick(s, who, 8)
        s.value(who, prop, v, old=old)
# Check the keys, at frames between them.
s.add("key home", "step 39",
      "expect value ShoulderCtrl avars:ry 30 0.01",
      "step 30",
      "expect value MiddleProxCtrl avars:rx 45 0.01",
      "step 20",
      "expect value ElbowCtrl avars:ry 45 0.01",
      "key home")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.add("glide $VIEW_EMPTY", "click $VIEW_EMPTY", "key f quiet", "wait 10",
      "rec on",
      "hold 8")
s.say("Welcome to the last lesson! The rig is done, so let's put it to work.")
s.add("hold 12")
s.say("I've keyed a short move on the shoulder, the elbow, the wrist and the fingers, the same way we keyed the elbow last time.")
s.add("hold 20")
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
s.say("And that's the cyborg arm, fully rigged in ovRig: controls for the arm and every finger, subsets for the cord ends, matrix movers to carry them, and cloth to bring the cords to life. Thanks for watching, and have fun rigging!")
s.add("hold 40")
s.write("06_finale.story")
print("wrote 6 storyboards")
