title: Lesson 4: Cords that swing with cloth
summary: Add three matrix movers so the plugged-in cord ends follow the shoulder, elbow and wrist controls, weight each one from its subset, add a cloth mover pinned by the pins subset, set its gravity and damping, then key the elbow and watch the cords swing.
# Lesson 3 left the app in Rig: Rig with Subsets open.
rec on
hold 8
say: Welcome back! Last lesson we marked where every cord is plugged in. Now let's make them move.
hold 15
say: This takes two kinds of mover. Matrix movers carry the plugged-in ends along with the arm, and a cloth mover lets the rest of each cord hang and swing.
hold 20
# Matrix mover one: the upper arm.
say: ^Right-click a cord, open Add operator, then Bind, and pick Matrix.
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
say: ovRig jumps to the graph with the new mover selected. ^Right-click it and pick Frame all, so we can see the rig's controls too.
menuon noodles node:CordStrips_matrix
tap menu wedge:noodles.frame
hold 8
say: ^Drag its transform pin onto ShoulderCtrl. This one moves points with the upper arm.
wire noodles out:CordStrips_matrix.rigExec:transform node:ShoulderCtrl
hold 4
hold 6
# Matrix movers two and three: the forearm and the hand.
say: We need two more, for the forearm and the hand. ^Back to the Rig workspace,
menuon noodles node:CordStrips_matrix
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: ^and add a second matrix mover the same way.
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 8
menuon noodles node:CordStrips_matrix2
tap menu wedge:noodles.frame
hold 6
say: ElbowCtrl sits inside the shoulder's control, so ^bring it in as a guest,
glide $GUEST_1
menu $GUEST_1
tap menu wedge:noodles.bring
typeslow ElbowCtrl
key enter
hold 4
say: ^and drag this mover's transform pin onto it.
wire noodles out:CordStrips_matrix2.rigExec:transform node:ElbowCtrl
hold 4
hold 6
say: ^One more for the hand.
menuon noodles node:CordStrips_matrix2
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 8
menuon noodles node:CordStrips_matrix3
tap menu wedge:noodles.frame
hold 6
say: ^Bring in WristCtrl and wire it up.
glide $GUEST_2
menu $GUEST_2
tap menu wedge:noodles.bring
typeslow WristCtrl
key enter
hold 4
wire noodles out:CordStrips_matrix3.rigExec:transform node:WristCtrl
hold 4
hold 10
# The cloth mover.
say: Now the cloth. ^Back in the Rig workspace, right-click a cord, Add operator, Simulate, and Cloth.
menuon noodles node:CordStrips_matrix3
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.simulate
tap menu wedge:operators.add.RigExecClothMover
hold 10
say: It goes on after the matrix movers, so the cloth starts from wherever they've carried the ends.
hold 10
say: And whoa, the cords just dropped right out of the shot! Nothing's holding them up yet, so they fall. We'll fix that right now.
hold 12
# Pins and weights, from the subsets, still open from last time.
say: Subsets is still open from last time. ^Select pins, and tap Pin on the cloth. Every plugged-in end now holds its cord in place.
tap subsets row:pins 12
tap subsets pin:CordStrips_cloth 12
hold 12
say: Now we tell each matrix mover which ends are its own. ^Select upper_arm_ends, and tap Weight with the first one. Those ends now follow the shoulder.
tap subsets row:upper_arm_ends 12
tap subsets weight:CordStrips_matrix 12
hold 8
say: ^Forearm_ends gets the second mover,
tap subsets row:forearm_ends 12
tap subsets weight:CordStrips_matrix2 12
hold 6
say: ^and hand_ends the third.
tap subsets row:hand_ends 12
tap subsets weight:CordStrips_matrix3 12
hold 8
say: The socket ends don't need a mover. The socket never moves.
hold 10
# Gravity and damping: the scene is in metres, Z up.
say: The cloth's settings live in the outliner, so ^switch to the graph and select CordStrips_cloth.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
hold 6
say: Out of the box, gravity points down Y in centimetres. This arm is in metres, with Z up, so ^gravity becomes 0, 0, minus 9.81.
tap outliner value:CordStrips_cloth.inputs:gravity
erase 12
typeslow (0, 0, -9.81)
key enter
hold 3
say: ^And damping goes up to 8, so the cords settle instead of bouncing forever.
tap outliner value:CordStrips_cloth.inputs:damping
erase 1
typeslow 8
key enter
hold 3
hold 8
# Key the elbow, then play.
say: Time to animate. ^Select ElbowCtrl, and tap the Set Type next to avars ry, so what we type becomes a key.
tap outliner row:ElbowCtrl 14
tap outliner settype:ElbowCtrl.avars:ry 10
hold 6
say: ^Frame 1, a key at 0.
tap outliner value:ElbowCtrl.avars:ry
erase 1
typeslow 0
key enter
hold 3
say: ^Thirty frames on, bend it up to 70,
step 29
tap outliner value:ElbowCtrl.avars:ry
erase 1
typeslow 70
key enter
hold 3
say: ^and thirty frames after that, back down to 0.
step 30
tap outliner value:ElbowCtrl.avars:ry
erase 2
typeslow 0
key enter
hold 3
hold 8
say: ^Back to the Rig workspace, home to frame 1, and play.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 6
say: ^Watch the cords. The ends stay plugged in as the arm swings, and the rest of each cable hangs, lags behind, and settles.
play 90
hold 20
say: And that's the whole rig: an arm, a hand, and cables that move like real ones, all built in ovRig. Thanks for watching, and have fun rigging!
hold 40
