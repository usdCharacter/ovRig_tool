title: Lesson 3: Subsets for the cord ends
summary: Switch off the round tube cords while the strips are worked on, open Subsets on the cord strips, make a point subset for the cord ends plugged into the socket, the upper arm, the forearm and the hand, with Through on to reach ends inside their jacks, then pour all four into one pins subset.
# Lesson 2 left the app in Rig: Rig, framed on the hand.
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
say: For now the tubes just get in the way. ^Over in the graph's outliner, I untick CordTubes to switch them off for a while.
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
say: ^Back to the Rig workspace.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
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
menuon world -0.011,0.060,0.243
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
say: ^Then I drag the radius out a few centimetres, so one tap grabs the last few rows of a strip's end.
glide subsets field:radius 12
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
pull subsets field:radius $RADIUS_STEP 4
hold 6
say: Now ^I tap each end plugged into the shoulder socket. There are nine of them.
tap world 0.155,0.000,0.987 6
tap world 0.152,-0.043,0.974 6
tap world 0.155,-0.042,1.008 6
tap world 0.143,0.015,0.961 6
tap world 0.149,-0.018,0.945 6
tap world 0.150,0.048,1.010 6
tap world 0.151,-0.035,1.029 6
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
tap world -0.214,0.101,0.960 6
tap world -0.154,-0.091,0.934 6
tap world -0.214,0.051,0.920 6
tap world -0.254,0.088,1.041 6
tap world -0.144,-0.117,0.997 6
tap world -0.273,0.029,0.902 6
tap world -0.213,0.043,1.075 6
tap world -0.184,-0.109,0.963 6
tap subsets grow 10
tap subsets shrink 10
hold 10
say: ^Then forearm_ends, seven of them around the forearm,
tap subsets add:point 12
typeslow forearm_ends
key enter
hold 4
tap world -0.451,0.050,0.931 6
tap world -0.497,0.074,1.035 6
tap world -0.469,0.060,0.926 6
tap world -0.477,-0.026,1.091 6
tap world -0.567,0.000,0.914 6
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
tap world -0.604,0.060,0.986 6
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
