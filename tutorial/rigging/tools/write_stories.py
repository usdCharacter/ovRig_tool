#!/usr/bin/env python3
"""Writes the four rigging storyboards into DIR:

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

# ---------------------------------------------------------------- lesson 4
s = Story()
s.add("title: Lesson 4: Cords that swing with cloth",
      "summary: Add three matrix movers so the plugged-in cord ends follow the shoulder, elbow and wrist controls, weight each one from its subset, add a cloth mover pinned by the pins subset, set its gravity and damping, then key the elbow and watch the cords swing.",
      "# Lesson 3 left the app in Rig: Rig with Subsets open.",
      "rec on",
      "hold 8")
s.say("Welcome back! Last lesson we marked where every cord is plugged in. Now let's make them move.")
s.add("hold 15")
s.say("This takes two kinds of mover. Matrix movers carry the plugged-in ends along with the arm, and a cloth mover lets the rest of each cord hang and swing.")
s.add("hold 20")
s.add("# Matrix mover one: the upper arm.")
s.say("^Right-click a cord, open Add operator, then Bind, and pick Matrix.")
s.add(f"menuon {LOW}", "tap menu wedge:operators.add", "tap menu wedge:operators.family.bind",
      "tap menu wedge:operators.add.RigExecMatrixMover", "hold 10")
s.say("ovRig jumps to the graph with the new mover selected. ^Right-click it and pick Frame all, so we can see the rig's controls too.")
s.add("menuon noodles node:CordStrips_matrix", "tap menu wedge:noodles.frame", "hold 8")
s.say("^Drag its transform pin onto ShoulderCtrl. This one moves points with the upper arm.")
s.wire("CordStrips_matrix", "transform", "ShoulderCtrl")
s.add("hold 6")
s.add("# Matrix movers two and three: the forearm and the hand.")
s.say("We need two more, for the forearm and the hand. ^Back to the Rig workspace,")
s.workspace("noodles node:CordStrips_matrix", "rig.rig")
s.say("^and add a second matrix mover the same way.")
s.add(f"menuon {LOW}", "tap menu wedge:operators.add", "tap menu wedge:operators.family.bind",
      "tap menu wedge:operators.add.RigExecMatrixMover", "hold 8")
s.add("menuon noodles node:CordStrips_matrix2", "tap menu wedge:noodles.frame", "hold 6")
s.say("ElbowCtrl sits inside the shoulder's control, so ^bring it in as a guest,")
s.bring("GUEST_1", "ElbowCtrl")
s.say("^and drag this mover's transform pin onto it.")
s.wire("CordStrips_matrix2", "transform", "ElbowCtrl")
s.add("hold 6")
s.say("^One more for the hand.")
s.workspace("noodles node:CordStrips_matrix2", "rig.rig")
s.add(f"menuon {LOW}", "tap menu wedge:operators.add", "tap menu wedge:operators.family.bind",
      "tap menu wedge:operators.add.RigExecMatrixMover", "hold 8")
s.add("menuon noodles node:CordStrips_matrix3", "tap menu wedge:noodles.frame", "hold 6")
s.say("^Bring in WristCtrl and wire it up.")
s.bring("GUEST_2", "WristCtrl")
s.wire("CordStrips_matrix3", "transform", "WristCtrl")
s.add("hold 10")
s.add("# The cloth mover.")
s.say("Now the cloth. ^Back in the Rig workspace, right-click a cord, Add operator, Simulate, and Cloth.")
s.workspace("noodles node:CordStrips_matrix3", "rig.rig")
s.add(f"menuon {LOW}", "tap menu wedge:operators.add", "tap menu wedge:operators.family.simulate",
      "tap menu wedge:operators.add.RigExecClothMover", "hold 10")
s.say("It goes on after the matrix movers, so the cloth starts from wherever they've carried the ends.")
s.add("hold 10")
s.say("And whoa, the cords just dropped right out of the shot! Nothing's holding them up yet, so they fall. We'll fix that right now.")
s.add("hold 12")
s.add("# Pins and weights, from the subsets, still open from last time.")
s.say("Subsets is still open from last time. ^Select pins, and tap Pin on the cloth. Every plugged-in end now holds its cord in place.")
s.add("tap subsets row:pins 12", "tap subsets pin:CordStrips_cloth 12", "hold 12")
s.say("Now we tell each matrix mover which ends are its own. ^Select upper_arm_ends, and tap Weight with the first one. Those ends now follow the shoulder.")
s.add("tap subsets row:upper_arm_ends 12", "tap subsets weight:CordStrips_matrix 12", "hold 8")
s.say("^Forearm_ends gets the second mover,")
s.add("tap subsets row:forearm_ends 12", "tap subsets weight:CordStrips_matrix2 12", "hold 6")
s.say("^and hand_ends the third.")
s.add("tap subsets row:hand_ends 12", "tap subsets weight:CordStrips_matrix3 12", "hold 8")
s.say("The socket ends don't need a mover. The socket never moves.")
s.add("hold 10")
s.add("# Gravity and damping: the scene is in metres, Z up.")
s.say("The cloth's settings live in the outliner, so ^switch to the graph and select CordStrips_cloth.")
s.workspace("$VIEW_EMPTY", "rig.graph", more=False)
s.add("tap outliner row:CordStrips_cloth 14", "hold 6")
s.say("Out of the box, gravity points down Y in centimetres. This arm is in metres, with Z up, so ^gravity becomes 0, 0, minus 9.81.")
s.value("CordStrips_cloth", "inputs:gravity", "(0, 0, -9.81)", old=12)
s.say("^And damping goes up to 8, so the cords settle instead of bouncing forever.")
s.value("CordStrips_cloth", "inputs:damping", "8")
s.add("hold 8")
s.add("# Key the elbow, then play.")
s.say("Time to animate. ^Select ElbowCtrl, and tap the Set Type next to avars ry, so what we type becomes a key.")
s.add("tap outliner row:ElbowCtrl 14",
      "tap outliner settype:ElbowCtrl.avars:ry 10", "hold 6")
s.say("^Frame 1, a key at 0.")
s.value("ElbowCtrl", "avars:ry", "0")
s.say("^Thirty frames on, bend it up to 70,")
s.add("step 29")
s.value("ElbowCtrl", "avars:ry", "70")
s.say("^and thirty frames after that, back down to 0.")
s.add("step 30")
s.value("ElbowCtrl", "avars:ry", "0", old=2)
s.add("hold 8")
s.say("^Back to the Rig workspace, home to frame 1, and play.")
s.workspace("$GRAPH_EMPTY", "rig.rig")
s.add("key home", "hold 6")
s.say("^Watch the cords. The ends stay plugged in as the arm swings, and the rest of each cable hangs, lags behind, and settles.")
s.add("play 90", "hold 20")
s.say("And that's the whole rig: an arm, a hand, and cables that move like real ones, all built in ovRig. Thanks for watching, and have fun rigging!")
s.add("hold 40")
s.write("04_cords.story")
print("wrote 4 storyboards")
