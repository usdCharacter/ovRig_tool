title: Lesson 4: Cord ends that follow the arm
summary: Add a matrix mover for the shoulder, the elbow and the wrist. Wire each one to its control, turn that control to see what the mover does, then weight it from its subset so only its own cord ends ride along.
# Lesson 3 left the app in Rig: Rig with Subsets open.
rec on
hold 8
say: Welcome back! Last time we marked where every cord plugs in. Now let's make those ends follow the arm.
hold 15
say: That's the job of a matrix mover. It takes the points you give it and moves them exactly the way a control moves. We'll add one for each part of the arm, and try each one out as we go.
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
say: ^Drag its transform pin onto ShoulderCtrl. Now this mover copies whatever the shoulder does.
wire noodles out:CordStrips_matrix.rigExec:transform node:ShoulderCtrl
hold 4
hold 6
say: Let's try it out. ^Select ShoulderCtrl in the outliner, and set avars ry to 30 to raise the shoulder.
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
say: The arm lifts, and look, every single cord comes along with it, even the ones plugged into the socket. ^Their jacks are empty now! Until we weight it, a matrix mover moves every point on the mesh.
glide world 0.155,0.000,0.987 16
hold 30
say: We only want the upper arm's ends. Subsets is still open, so ^select upper_arm_ends, and tap Weight with this mover.
tap subsets row:upper_arm_ends 12
tap subsets weight:CordStrips_matrix 12
hold 8
expect points moved 0.05
say: That's more like it. Only the eight ends plugged into the upper arm ride along with it. ^The rest of each cord stays where it was, and just stretches to reach them.
glide world -0.008,0.061,0.348 16
hold 30
# Matrix mover two: the forearm. The shoulder stays raised.
say: Next up, the forearm. ^Right-click a cord and add another matrix mover the same way.
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
menuon noodles node:CordStrips_matrix2
tap menu wedge:noodles.frame
hold 8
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
say: ^Select ElbowCtrl, and bend the elbow to 50.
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
say: Same story as before. Until it's weighted, the new mover swings the whole mesh along with the forearm.
hold 30
say: ^Select forearm_ends, and tap Weight with the second mover.
tap subsets row:forearm_ends 12
tap subsets weight:CordStrips_matrix2 12
hold 8
say: Now the forearm's seven ends follow the forearm, and the upper arm's ends still follow the upper arm.
hold 30
# Matrix mover three: the hand. The shoulder and the elbow stay posed.
say: ^And one more, for the hand.
menuon world -0.008,0.061,0.348
tap menu wedge:operators.add
tap menu wedge:operators.family.bind
tap menu wedge:operators.add.RigExecMatrixMover
hold 10
menuon noodles node:CordStrips_matrix3
tap menu wedge:noodles.frame
hold 8
say: ^Bring in WristCtrl and wire it up.
glide $GUEST_2
menu $GUEST_2
tap menu wedge:noodles.bring
typeslow WristCtrl
key enter
hold 4
wire noodles out:CordStrips_matrix3.rigExec:transform node:WristCtrl
hold 4
hold 6
say: ^Select WristCtrl, and bend the wrist: avars rx, 30.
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
say: ^Select hand_ends, and tap Weight with the third mover.
tap subsets row:hand_ends 12
tap subsets weight:CordStrips_matrix3 12
hold 8
say: And the socket's ends don't need a mover at all. ^The socket never moves.
glide world 0.155,0.000,0.987 16
hold 12
say: So now every plugged-in end rides with its own part of the arm. ^But the rest of each cord is left hanging where it started, stretched out to reach its ends. Making the cords hang and swing is the cloth mover's job, and that's next time.
glide world -0.008,0.061,0.348 16
hold 40
