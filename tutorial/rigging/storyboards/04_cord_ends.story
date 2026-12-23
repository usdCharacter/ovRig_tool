title: Lesson 4: Cord ends that follow the arm
summary: Add a matrix mover for the shoulder, the elbow and the wrist. Wire each one to its control, turn that control in the work file to see what the mover does, then weight it from its subset in the deform layer so only its own cord ends ride along.
# Lesson 3 left the app in Rig: Rig with Subsets open.
rec on
hold 8
say: Welcome back! Last time I marked where every cord plugs in. Now I want those ends to follow the arm.
hold 15
say: That's a job for a matrix mover. As I understand it, it moves points exactly the way a control moves. I'll add one for each part of the arm, and try each one as I go, so I can see what it really does.
hold 20
# Matrix mover one: the upper arm.
say: ^I right-click a strip, open Add operator, then Bind, and pick Matrix.
menuon world -0.011,0.060,0.243 14 as:a_cord_strip
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
say: ovRig jumps to the graph with the new mover selected. ^I Shift-tap ShoulderCtrl in the outliner to select it too, and press F, which frames just what's selected.
tap outliner row:ShoulderCtrl 12 shift
glide $GRAPH_EMPTY 10
key f
hold 8
say: ^I fold the mover's inputs so it's a size I can read,
tap noodles fold:CordStrips_matrix.inputs 10
hold 4
say: ^and its transform pin goes onto ShoulderCtrl. Now this mover should copy whatever the shoulder does.
wire noodles out:CordStrips_matrix.rigExec:transform drop:ShoulderCtrl 30
hold 6
expect tool noodles seen:CordStrips_matrix.rigExec:transform>ShoulderCtrl.(prim)
hold 6
say: Let's test that. A test pose is only for me, so first ^I tap the Edits notch and switch to the work file. That way none of my tests end up in the asset.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^Then I select ShoulderCtrl in the outliner and set avars ry to 30 to raise the shoulder.
tap outliner row:ShoulderCtrl 12
tap outliner value:ShoulderCtrl.avars:ry
erase 2
typeslow 30
key enter
hold 3
expect value ShoulderCtrl avars:ry 30 0.01
say: ^Now over to the Rig workspace to see it.
menuon noodles node:ShoulderCtrl
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
keep points
say: Whoa, okay. The arm lifts, but every single strip comes along with it, even the ones plugged into the socket. ^Their jacks are empty now! So that's lesson one for me: until you weight it, a matrix mover moves every point on the mesh.
glide world 0.145,0.000,0.995 16
hold 30
say: I only want the upper arm's ends. Weights are part of how the arm bends its cords, so they go in the deform layer. ^Edits notch, CyborgArm_deform.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: Subsets is still open, so ^I select upper_arm_ends, and tap Weight with this mover.
tap subsets row:upper_arm_ends 12
tap subsets weight:CordStrips_matrix 12
hold 8
expect points moved 0.05
say: That's more like it. Only the eight ends plugged into the upper arm ride along. ^The rest of each strip stays put, and just stretches to reach them.
glide world -0.011,0.060,0.243 16
hold 30
# Matrix mover two: the forearm. The shoulder stays raised.
say: Next, the forearm. ^I right-click a strip and add another matrix mover the same way.
menuon world -0.011,0.060,0.243 14 as:a_cord_strip
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
say: ^F frames the new mover, and I fold its inputs.
glide $GRAPH_EMPTY 10
key f
hold 6
tap noodles fold:CordStrips_matrix2.inputs 10
hold 4
say: ElbowCtrl lives inside the shoulder's control, so it needs to come in as a guest. ^First I hold Alt and drag to slide the view over, so there's room right beside the mover.
caption: Alt + drag: pan
drag $PAN_SIDE_FROM $PAN_SIDE_TO 16 alt
hold 6
say: ^Then I bring ElbowCtrl in there,
glide $GUEST
menu $GUEST
tap menu wedge:noodles.bring
typeslow ElbowCtrl
key enter
hold 4
say: ^and drag this mover's transform pin onto it.
wire noodles out:CordStrips_matrix2.rigExec:transform drop:ElbowCtrl 30
hold 6
expect tool noodles seen:CordStrips_matrix2.rigExec:transform>ElbowCtrl.(prim)
hold 6
say: ^The test goes in the work file,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^so then I select ElbowCtrl, and bend the elbow to 50.
tap outliner row:ElbowCtrl 12
tap outliner value:ElbowCtrl.avars:ry
erase 2
typeslow 50
key enter
hold 3
expect value ElbowCtrl avars:ry 50 0.01
say: ^Back to the Rig workspace.
menuon noodles node:ElbowCtrl
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: Same thing as before, which I half expected this time. Until it's weighted, the new mover swings the whole mesh with the forearm.
hold 30
say: ^The weights go in the deform layer,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: ^then I select forearm_ends, and tap Weight with the second mover.
tap subsets row:forearm_ends 12
tap subsets weight:CordStrips_matrix2 12
hold 8
say: Now the forearm's seven ends follow the forearm, and the upper arm's ends still follow the upper arm.
hold 30
# Matrix mover three: the hand. The shoulder and the elbow stay posed.
say: ^And one more, for the hand.
menuon world -0.011,0.060,0.243 14 as:a_cord_strip
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
say: ^Frame it, fold its inputs, slide the view over, then bring in WristCtrl beside it and wire it up.
glide $GRAPH_EMPTY 10
key f
hold 6
tap noodles fold:CordStrips_matrix3.inputs 10
hold 4
caption: Alt + drag: pan
drag $PAN_SIDE_FROM $PAN_SIDE_TO 16 alt
hold 6
glide $GUEST
menu $GUEST
tap menu wedge:noodles.bring
typeslow WristCtrl
key enter
hold 4
wire noodles out:CordStrips_matrix3.rigExec:transform drop:WristCtrl 30
hold 6
expect tool noodles seen:CordStrips_matrix3.rigExec:transform>WristCtrl.(prim)
hold 6
say: ^Work file for the test,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^then I select WristCtrl, and bend the wrist: avars rx, 30.
tap outliner row:WristCtrl 12
tap outliner value:WristCtrl.avars:rx
erase 2
typeslow 30
key enter
hold 3
expect value WristCtrl avars:rx 30 0.01
say: ^Into the Rig workspace,
menuon noodles node:WristCtrl
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: and there goes the whole mesh again, riding along with the hand this time.
hold 25
say: ^Deform layer for the weights,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: ^then I select hand_ends, and tap Weight with the third mover.
tap subsets row:hand_ends 12
tap subsets weight:CordStrips_matrix3 12
hold 8
say: And the socket's ends don't need a mover at all, which took me a second to realise. ^The socket never moves.
glide world 0.145,0.000,0.995 16
hold 12
say: So now every plugged-in end rides with its own part of the arm. ^But the rest of each strip is left where it started, stretched out to reach its ends. Making them hang and swing is the cloth mover's job, and that's next time.
glide world -0.011,0.060,0.243 16
hold 40
