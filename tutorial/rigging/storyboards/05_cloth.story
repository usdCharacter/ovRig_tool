title: Lesson 5: Cloth that hangs, swings and settles
summary: Add a cloth mover after the matrix movers, pin it with the pins subset, give it gravity for an arm in metres with Z up, key a bend of the elbow, then tune damping and bend compliance while the cords swing and settle. Then switch the round tube cords back on and wrap them to the strips, so they ride on the cloth.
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
menuon world -0.008,0.061,0.348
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
say: There we go. Now they hang straight down, like real cables.
hold 30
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
hold 8
# Plays: assemble.py slows a cue's steps when its words outlast them, so
# a line said over a play is kept short, or gets a second play, to keep
# the cloth at its recorded speed.
# Damping 2, its default: the swing outlasts the 16-frame window.
say: ^Back to the Rig workspace. Damping is still at its default, 2.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: ^Home, and play.
key home
hold 4
play 90
hold 8
say: ^Wait, watch that again. They're still swinging when the arm stops, then suddenly snap still.
key home
hold 4
play 119
hold 40
say: ^Here's what's going on. Each frame is worked out from the sixteen before it, so a swing older than that gets dropped.
key home
hold 4
play 110
hold 8
key home
hold 4
play 110
hold 8
# Damping 30: far too much.
say: More damping should drain the swing faster. I'll try way too much first, just to see. ^In the graph, I select the cloth, and set damping to 30.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
tap outliner value:CordStrips_cloth.inputs:damping
erase 3
typeslow 30
key enter
hold 3
expect value CordStrips_cloth inputs:damping 30 0.01
say: ^Back to Rig, home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 90
hold 8
say: ^Now they barely swing at all, like they're moving through honey.
key home
hold 4
play 110
hold 20
# Damping 8: settles inside the window.
say: So the sweet spot is somewhere in between. ^Damping 8.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
tap outliner value:CordStrips_cloth.inputs:damping
erase 3
typeslow 8
key enter
hold 3
expect value CordStrips_cloth inputs:damping 8 0.01
say: ^Home, and play. I'm watching the strips after the arm stops.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 110
hold 8
say: ^That's the one. They swing with the elbow, trail behind as it drops, then come to rest well inside the window.
key home
hold 4
play 110
hold 8
key home
hold 4
play 110
hold 12
# Bend compliance: softer, then undo.
say: One more dial I wanted to understand. Bend compliance sets how easily a strip bends. ^Back in the graph, I raise it from 0.001 to 0.05.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
tap outliner row:CordStrips_cloth 14
tap outliner value:CordStrips_cloth.inputs:bendCompliance
erase 7
typeslow 0.05
key enter
hold 3
say: ^Rig workspace, home, and play.
menuon noodles node:CordStrips_cloth
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
key home
hold 4
play 90
hold 8
say: ^Softer strips curl a little more as they swing. It's subtle on cables this heavy, but watch the thin ones.
key home
hold 4
play 110
hold 20
say: Great for loose wires, but these are chunky cables. ^So undo puts the stiffness back.
tap view undo 14
hold 10
expect value CordStrips_cloth inputs:bendCompliance 0.001 0.0001
say: ^And that's the cloth tuned. Damping turned out to be the main dial for how it settles.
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
menuon world 0.000,0.044,0.357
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
