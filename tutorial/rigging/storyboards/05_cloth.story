title: Lesson 5: Cloth that hangs, swings and settles
summary: Add a cloth mover after the matrix movers, pin it with the pins subset, and give it gravity for an arm in metres with Z up, so the cords hang still in their starting shape. Key a bend of the elbow, then lengthen the cloth's window to the whole shot and tune damping while the cords swing and settle. Then switch the round tube cords back on and wrap them to the strips, so they ride on the cloth.
# Lesson 4 left the shoulder, the elbow and the wrist posed in Rig: Rig.
# Setup, not recorded: put them back at rest. With both selected, one
# value goes to the shoulder's and the elbow's avars ry.
wait 4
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
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
expect value ShoulderCtrl avars:ry 0 0.01
expect value ElbowCtrl avars:ry 0 0.01
expect value WristCtrl avars:rx 0 0.01
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
wait 10
rec on
hold 8
say: Welcome back! The cord ends follow the arm now. Today I'm trying a cloth mover, to make the rest of each strip hang and swing, and then I'll tune how it settles.
hold 15
# The cloth mover.
say: ^I right-click a strip, open Add operator, then Simulate, and pick Cloth.
menuon world -0.037,0.035,0.317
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
# The rest shape: ovRig points the cloth at the strips' primvars:rest.
say: That's because the starter file has the cords already hanging, and it keeps their modelled shape too. ^Back in the graph, the cloth's rest shape points at it, so the cloth knows how long each strip really is.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
glide outliner value:CordStrips_cloth.rigExec:restShape 12
hold 20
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
say: To see them swing, the arm has to move. ^In the graph, I select ElbowCtrl, and tap the Set Type next to avars ry, so what I type becomes a key.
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
# Window 16, the default: the swing pops while the elbow moves and
# snaps back to rest soon after it stops.
say: ^Back to the Rig workspace, home, and play.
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
say: ^Hmm, that's not right. Watch them jump while the elbow moves,
key home
hold 4
play 90
hold 8
say: ^and then snap back into place soon after it stops.
key home
hold 4
play 119
hold 30
# Window frames: 120, the whole shot.
say: Here's what's going on. The cloth works out each frame by replaying only the sixteen frames before it, so it keeps forgetting how it was already moving. ^In the graph, that's the cloth's window frames.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
glide outliner value:CordStrips_cloth.rigExec:windowFrames 12
hold 8
say: I'll give it the whole shot. ^Window frames 120.
tap outliner value:CordStrips_cloth.rigExec:windowFrames
erase 3
typeslow 120
key enter
hold 3
expect value CordStrips_cloth rigExec:windowFrames 120 0.5
say: ^Back to Rig, home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 119
hold 8
say: ^Now that's smooth. They swing up with the elbow, trail behind as it comes down,
key home
hold 4
play 119
hold 8
say: ^and ease to a stop on their own.
key home
hold 4
play 119
hold 30
# Damping 0.5: the cords sway on long after the elbow stops.
say: Next, damping, which sets how quickly the swing dies away. It's at 2. ^In the graph, I try 0.5.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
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
say: ^And that's the cloth tuned: the whole shot as its window, and damping 2, so the cords swing, sway a little, and settle.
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
say: Now for the part I was waiting for: getting the round tubes back. ^In the graph's outliner, I tick CordTubes to switch them on again.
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
say: Gluing one mesh onto another is what Wrap is for. ^I right-click a tube and pick Wrap.
key home
hold 4
menuon world -0.032,0.018,0.332
tap menu row:Wrap 10
hold 10
say: The panel lists the meshes nearby that the tubes could follow, nearest first. ^CordStrips is the one I want.
tap wrap row:CordStrips 12
hold 8
say: ^Each piece is on, and that matters here. Every separate bit of the tubes follows its own nearest strip, instead of all of them grabbing one.
glide wrap pieces 12
hold 20
say: ^Then Bind.
tap wrap bind 12
hold 10
report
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
say: ^I close Wrap. And that's the cords done! Next time, I'll put the whole arm through its paces.
tap wrap close 10
hold 30
