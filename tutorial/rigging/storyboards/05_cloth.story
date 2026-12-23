title: Lesson 5: Cloth that hangs, swings and settles
summary: Add a cloth mover after the matrix movers, pin it with the pins subset, and give it gravity for an arm in metres with Z up, so the cords hang still in their starting shape. See the straight rest shape the strips keep and give the tethers some slack. Key a bend of the elbow, see how the cloth's window keeps each frame's swing going, and tune damping while the cords swing and settle. Then switch the round tube cords back on and wrap them to the strips, so they ride on the cloth.
# Lesson 4 left the shoulder, the elbow and the wrist posed in Rig: Rig.
wait 4
rec on
hold 8
say: Welcome back! The cord ends follow the arm now. Today I'm trying a cloth mover, to make the rest of each strip hang and swing, and then I'll tune how it settles.
hold 15
say: First, my tests from last time left the arm bent, so I'll put it back at rest. Those test poses are in the work file, so that's where the reset goes. ^Edits notch, CyborgArm_work.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^In the graph, I select ShoulderCtrl in the outliner, Shift-click ElbowCtrl, and type 0 into avars ry. That sets both at once.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:ShoulderCtrl 8
tap outliner row:ElbowCtrl 8 shift
tap outliner value:ShoulderCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
say: ^Then WristCtrl's avars rx goes back to zero as well.
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
expect value ShoulderCtrl avars:ry 0 0.01
expect value ElbowCtrl avars:ry 0 0.01
expect value WristCtrl avars:rx 0 0.01
say: ^And back to the Rig workspace.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
hold 10
# The cloth mover.
say: The cloth is part of how the arm bends its cords, so ^edits go back to the deform layer first.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: ^Then I right-click a strip, open Add operator, then Simulate, and pick Cloth.
menuon world -0.011,0.060,0.243 14 as:a_cord_strip
tap menu wedge:operators.add
tap menu wedge:operators.family.simulate
tap menu wedge:operators.add.RigExecClothMover
hold 10
say: It goes on after the matrix movers, so the cloth starts from wherever they've carried the ends.
hold 8
say: And whoa, the strips just dropped right out of the shot! Nothing's holding them yet, so they fall.
hold 12
say: This is what the pins subset is for. ^I select pins, and tap Pin on the cloth. Every plugged-in end now holds its strip.
tap subsets row:pins 12
tap subsets pin:CordStrips_cloth 12
hold 12
say: Better, but they still aren't hanging down. They're all yanked off sideways, way too hard. It took me a minute to work out that's gravity.
hold 20
# Gravity: the scene is in metres, Z up.
say: The cloth's settings live in the outliner, so ^I switch to the graph and select CordStrips_cloth.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
say: Here are the cloth's dials: ^gravity, damping, how easily the strips bend, and a few more.
glide outliner value:CordStrips_cloth.inputs:gravity 12
hold 4
glide outliner value:CordStrips_cloth.inputs:damping 10
hold 4
glide outliner value:CordStrips_cloth.inputs:bendCompliance 10
hold 8
say: Out of the box, gravity pulls along Y, in centimetres. This arm is in metres, with Z pointing up, so ^gravity becomes 0, 0, minus 9.81.
tap outliner value:CordStrips_cloth.inputs:gravity
erase 12
typeslow (0, 0, -9.81)
key enter
hold 3
say: ^Back to the Rig workspace.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: There we go. Now they hang straight down, like real cables. And they're sitting exactly where they were before I added the cloth.
hold 20
# The rest shape: ovRig points the cloth at the strips' primvars:rest, where the
# starter keeps each strip laid out flat and straight at its own length.
say: That's because the starter file has the cords already hanging. ^Back in the graph, the cloth's rest shape points at the strips' rest primvar, where the starter keeps every strip laid out flat and straight, at its real length. So the cloth knows how long each strip is, and that a cable on its own wants to lie straight.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
glide outliner value:CordStrips_cloth.rigExec:restShape 12
hold 20
# Tether slack: a tether keeps each point within reach of its strip's nearer
# pinned end. 0.2 leaves these long cords room to swing.
say: One more dial before anything moves: ^tether slack. Tethers are a safety line from each point of a strip back to its nearest pinned end, so a cord can't stretch like a rubber band.
glide outliner value:CordStrips_cloth.rigExec:tetherSlack 12
hold 6
say: It starts at 0.05, which holds the cords on a short leash. These are long, heavy cables that need room to swing, ^so I give it 0.2. Now a strip can stretch a fifth past its length before its tether catches it.
tap outliner value:CordStrips_cloth.rigExec:tetherSlack
erase 8
typeslow 0.2
key enter
hold 3
expect value CordStrips_cloth rigExec:tetherSlack 0.2 0.01
hold 8
say: ^So with the arm still, the cords stay put. Home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 60
hold 12
# Key the elbow so the cords have something to swing from.
say: To see them swing, the arm has to move. These keys are only a test, so ^they go in the work file.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^In the graph, I select ElbowCtrl, and tap the Set Type next to avars ry, so what I type becomes a key.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:ElbowCtrl 14
tap outliner settype:ElbowCtrl.avars:ry 10
hold 6
say: ^Frame 1, a key at 0.
key home
hold 3
tap outliner value:ElbowCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
say: ^Thirty frames on, bend it up to 70,
step 29
tap outliner value:ElbowCtrl.avars:ry
erase 3
typeslow 70
key enter
hold 3
say: ^and thirty frames after that, back down to 0.
step 30
tap outliner value:ElbowCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
# Not recorded: the bend peaks on frame 30 and is back to 0 on 60.
rec off
key home
step 29
expect value ElbowCtrl avars:ry 70 0.01
step 30
expect value ElbowCtrl avars:ry 0 0.01
rec on
hold 8
# Plays: assemble.py slows a cue's steps when its words outlast them, so
# a line said over a play is kept short, or gets a second play, to keep
# the cloth at its recorded speed.
# The window: ovRig gave the cloth the whole shot and a second more,
# 144 frames, so every frame's solve starts before the shot and carries
# on the swing of the frames before it.
say: ^Back to the Rig workspace, home, and play.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 119
hold 8
say: ^Look at that. They swing up with the elbow, trail behind as it comes down,
key home
hold 4
play 119
hold 8
say: ^and ease to a stop on their own.
key home
hold 4
play 119
hold 30
say: I wondered how the cloth keeps the swing going from one frame to the next. ^In the graph, that's the cloth's window frames.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
glide outliner value:CordStrips_cloth.rigExec:windowFrames 12
hold 8
expect value CordStrips_cloth rigExec:windowFrames 144 0.5
say: It's 144: the whole 120 frame shot, plus a second to settle. ovRig set that when I added the cloth, so every frame picks up the swing right where the one before left it.
hold 15
# Damping 0.5: the cords sway on long after the elbow stops.
say: Next, damping, which sets how quickly the swing dies away. It's at 2. The cloth's settings belong in the deform layer, ^so I switch back to it first.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: ^Then I try 0.5.
glide outliner value:CordStrips_cloth.inputs:damping 10
hold 4
tap outliner value:CordStrips_cloth.inputs:damping
erase 3
typeslow 0.5
key enter
hold 3
expect value CordStrips_cloth inputs:damping 0.5 0.01
say: ^Rig workspace, home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 119
hold 8
say: ^Now they keep swaying long after the elbow stops,
key home
hold 4
play 119
hold 8
say: ^more like light string than heavy cables.
key home
hold 4
play 119
hold 20
# Damping 8: calmer, the cords come to rest soon after the elbow.
say: ^Now the other way, damping 8.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
tap outliner value:CordStrips_cloth.inputs:damping
erase 4
typeslow 8
key enter
hold 3
expect value CordStrips_cloth inputs:damping 8 0.01
say: ^Home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 119
hold 8
say: ^Much calmer. They come to rest soon after the elbow does.
key home
hold 4
play 119
hold 20
# Back to 2, in between.
say: For cables this heavy, I like something in between, ^so I go back to 2.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
tap outliner value:CordStrips_cloth.inputs:damping
erase 4
typeslow 2
key enter
hold 3
expect value CordStrips_cloth inputs:damping 2 0.01
say: ^And that's the cloth tuned: the whole shot as its window, tether slack 0.2, and damping 2, so the cords swing, sway a little, and settle.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 119
hold 60
# The round tubes back on, wrapped to the strips.
say: Now for the part I was waiting for: getting the round tubes back. I switched them off in the work file, so that's where they go back on. ^Edits notch, CyborgArm_work,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^then in the graph's outliner, I tick CordTubes.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner check:CordTubes 12
hold 6
say: ^Back in the Rig workspace, there they are. But watch. Home, and play.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 90
hold 8
say: ^The tubes just sit at rest while the strips swing around underneath them.
key home
hold 4
play 110
hold 12
say: I'm done with Subsets for now, ^so I close it to make some room.
tap subsets close 10
hold 6
say: Gluing one mesh onto another is what a Wrap is for. A wrap bends the cords too, ^so my edits go back to the deform layer.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_deform.usda 10
hold 6
expect tool layer_stack target=CyborgArm_deform.usda picker=none
say: ^I right-click a tube. There's no Wrap on its menu yet, because the tubes don't have a wrap mover.
key home
hold 4
menuon world -0.019,0.050,0.254 14 as:a_round_cord
hold 16
say: A Wrap is a mover, like the cloth, ^so I add it the same way: Add operator, Bind, then Wrap.
tap menu wedge:operators.add 10
tap menu wedge:operators.family.bind 10
tap menu wedge:operators.add.RigExecSurfaceBindingMover 10
hold 10
expect tool wrap open=CordTubes mover=yes bound=none
say: Its panel opens straight away. It lists the meshes nearby that the tubes could follow, nearest first. ^CordStrips is the one I want.
tap wrap row:CordStrips 12
hold 8
say: ^Each piece is on, and that matters here. Every separate bit of the tubes follows its own nearest strip, instead of all of them grabbing one.
step: Wrap: leave Each piece follows its nearest piece ticked (it starts ticked)
glide wrap pieces 12
hold 20
say: ^Then Bind.
tap wrap bind 12
hold 10
report
expect tool wrap bound=CordStrips mover=yes
say: And the tubes land right on the strips! Each tube point is tied to a spot on a strip's triangles, so it rides wherever the strip goes.
hold 25
say: The strips just do the work behind the scenes now, so ^the eye button hides them.
tap wrap eye:driver 12
hold 10
say: ^Home, and play. Watch the round cords this time.
key home
hold 4
play 119
hold 12
say: ^They swing and settle just like the strips did, because they're riding on them.
key home
hold 4
play 119
hold 30
say: ^I close Wrap. Now a right-click on a tube does show a Wrap row, since the tubes have their wrap mover, and it says they're on CordStrips.
tap wrap close 10
hold 4
menuon world -0.019,0.050,0.254 14 as:a_round_cord
hold 20
key escape
hold 6
say: And that's the cords done! Next time, I'll put the whole arm through its paces.
hold 30
