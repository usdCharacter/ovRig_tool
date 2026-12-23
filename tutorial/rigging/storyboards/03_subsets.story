title: Lesson 3: Subsets for the cord ends
summary: Switch off the round tube cords in the work file while the strips are worked on, add a deform layer to the asset for everything that bends the cords, open Subsets on the cord strips, make a point subset for the cord ends plugged into the socket, the upper arm, the forearm and the hand, with Through on to reach ends inside their jacks, then pour all four into one pins subset.
# Lesson 2 left the app in Rig: Rig, close on the open hand, turned to
# look down the fingers. Setup, not recorded: its two Alt-drags
# reversed and its eight lines of zoom scrolled back out (a wheel line
# dollies by 1.1, so -4 undoes 4), back to the camera's first angle
# (yaw 30, pitch 15) and distance, which the points on the arm in the
# lessons after this are measured from.
dragby 0.1500 0.2055 0 -0.1055 30 alt
dragby 0.4000 0.1633 -0.25 -0.0633 40 alt
scroll $VIEW_EMPTY -4
scroll $VIEW_EMPTY -4
wait 2
rec on
hold 8
say: Welcome back! The arm and the hand are rigged. Now for the cords, and honestly, I had a lot to learn here.
hold 15
say: ^I tap empty space to clear the selection, and press F to frame the whole arm.
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f
hold 10
# Two meshes per cord: CordTubes, the round cords seen in the end, and
# CordStrips, a flat ribbon inside each tube for the cloth to simulate.
say: Here's something I didn't get at first. Each cord is really two pieces. ^There's the round tube you see, and tucked inside it, a flat ribbon called a strip.
glide world -0.019,0.050,0.254 16
hold 10
say: Simulating thick round tubes would be slow, so the cloth works on the simple strips. At the end, the tubes get glued back on top of them.
hold 15
say: For now the tubes just get in the way, so I'll switch them off for a while. That's only for me while I work, not something a shot should get, so it goes in the work file. ^I tap the Edits notch, and pick CyborgArm_work.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^Then, over in the graph's outliner, I untick CordTubes.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
select CordTubes
glide outliner row:CordTubes 12
hold 4
tap outliner check:CordTubes 10
hold 6
# The deform layer: subsets, movers, weights, cloth and wrap.
say: The next few lessons are all about how the arm bends its cords: subsets, movers, weights and cloth. Every shot needs those too, but they're a different job from the controls, so they get a layer of their own in the asset. ^I clear the selection and switch to Rig: Prim and Layer.
glide $GRAPH_EMPTY
click $GRAPH_EMPTY
hold 4
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.prim_layer
hold 10
say: ^I tap the asset, CyborgArm, to make it the edit target, and add a new layer inside it called CyborgArm_deform.
tap layer_stack row:CyborgArm.usda 12
hold 6
expect tool layer_stack target=CyborgArm.usda
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:layer_stack
tap menu wedge:layer_stack.new
hold 8
expect tool layer_stack form=open
typeslow CyborgArm_deform
key enter
hold 10
expect tool layer_stack target=CyborgArm_deform.usda form=none
say: ^Now the asset gathers three layers: deform on top, then the rig, then the geometry. And deform is the edit target.
glide layer_stack row:CyborgArm_deform.usda 12
hold 6
glide layer_stack row:CyborgArm_rig.usda 8
hold 4
glide layer_stack row:CyborgArm_geo.usda 8
hold 10
say: ^Back to the Rig workspace.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f
hold 8
say: And there are the strips, all in one mesh called CordStrips. ^Later on, a cloth mover will make them swing.
glide world -0.011,0.060,0.243 16
hold 10
say: But first, ovRig needs to know which points are plugged in, the ends that sit in a jack. You mark those with geom subsets, which turned out to be just named groups of points on a mesh. ^I right-click a strip and open Subsets.
menuon world -0.011,0.060,0.243 14 as:a_cord_strip
tap menu row:Subsets 10
hold 10
say: The subsets already here are the strips' materials. ^I tap Add point subset and call it socket_ends.
tap subsets add:point 12
typeslow socket_ends
key enter
hold 6
say: A lot of these ends are tucked inside their jacks, behind the arm's shell, so at first I couldn't tap them. ^Turning on Through fixes that. A tap reaches the nearest strip point even when something's in front of it.
tap subsets through 12
hold 6
say: ^Then I drag the radius out to 0.044, a few centimetres, so one tap grabs the last few rows of a strip's end.
step: Subsets: drag Radius to the right, to 0.044
glide subsets field:radius 12
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
hold 6
say: Now ^I tap each end plugged into the shoulder socket. There are nine of them.
step: Tap each strip end plugged into the shoulder socket (9 ends)
tap world 0.145,0.000,0.995 6
tap world 0.152,-0.043,0.974 6
tap world 0.155,-0.044,1.006 6
tap world 0.128,0.014,0.967 6
tap world 0.144,-0.018,0.953 6
tap world 0.149,0.042,1.011 6
tap world 0.151,-0.037,1.027 6
tap world 0.153,0.027,1.032 6
tap world 0.142,0.047,0.989 6
hold 12
say: Up close, the brush can leave the odd point out right at a cord's tip. ^So I tap Grow, which adds a ring of points around the subset, ^then Shrink, which takes a ring away again. The ends come back the same size, with those gaps filled in.
tap subsets grow 10
hold 8
tap subsets shrink 10
hold 12
say: Next, ^a subset called upper_arm_ends, for the eight ends plugged into the upper arm. Every new subset gets the same Grow and Shrink once its ends are in.
tap subsets add:point 12
typeslow upper_arm_ends
key enter
hold 4
step: Tap each strip end plugged into the upper arm (8 ends)
tap world -0.200,0.088,0.984 6
tap world -0.155,-0.090,0.933 6
tap world -0.218,0.051,0.911 6
tap world -0.262,0.084,1.044 6
tap world -0.144,-0.117,0.997 6
tap world -0.273,0.027,0.912 6
tap world -0.216,0.041,1.073 6
tap world -0.184,-0.109,0.963 6
tap subsets grow 10
tap subsets shrink 10
hold 10
say: ^Then forearm_ends, seven of them around the forearm,
tap subsets add:point 12
typeslow forearm_ends
key enter
hold 4
step: Tap each strip end plugged into the forearm (7 ends)
tap world -0.450,0.050,0.929 6
tap world -0.494,0.065,1.037 6
tap world -0.468,0.064,0.920 6
tap world -0.478,-0.024,1.092 6
tap world -0.567,0.000,0.912 6
tap world -0.514,0.002,0.913 6
tap world -0.574,0.057,1.001 6
tap subsets grow 10
tap subsets shrink 10
hold 8
say: ^and hand_ends, just the two at the back of the hand.
tap subsets add:point 12
typeslow hand_ends
key enter
hold 4
step: Tap the 2 strip ends at the back of the hand
tap world -0.598,0.105,1.003 6
tap world -0.641,-0.021,1.067 6
tap subsets grow 10
tap subsets shrink 10
hold 12
say: The cloth wants a single subset of every point it should hold still, so ^I add one more, called pins.
tap subsets add:point 12
typeslow pins
key enter
hold 6
say: Neat trick: dragging one subset onto another pours its points in. ^So each of the four goes onto pins.
wire subsets row:socket_ends row:pins 14
hold 4
wire subsets row:upper_arm_ends row:pins 14
hold 4
wire subsets row:forearm_ends row:pins 14
hold 4
wire subsets row:hand_ends row:pins 14
hold 4
hold 10
say: And that's every plugged-in end, all in one place. Next time, I'll get these strips moving.
hold 30
