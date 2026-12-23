title: Lesson 8: One arm, used twice
summary: Save the rig's layers, start a new shot, and reference the arm's asset into it twice. Move one copy to the right, and move and flip the other with a scale of -1 in X to make a left arm from the same files, geometry and all. Then pose each arm on its own with Touch Pose, and see that the shot's poses never touch the asset.
# Lesson 7 left the app in Rig: Rig at frame 1 with nothing selected,
# the edit target on the work file. Setup, not recorded: let it settle.
wait 4
key home
hold 4
rec on
hold 8
say: Welcome back! My arm is rigged, but a rig only earns its keep once it's in a shot. Today I'll bring it into a new shot twice: once as a right arm, and once, flipped, as a left arm. Same files for both.
hold 15
# Save every layer changed in lessons 1 to 7.
say: First, save. ^I right-click empty space, open File, and pick Save. That writes every layer I changed: the work file, the asset, and its rig and deform layers.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:file
tap menu wedge:file.save
hold 10
require tool file dirty=0
hold 8
# A new, empty shot beside the arm's files.
say: ^Now File, New scene. It makes a new, empty scene file right beside the arm's files. ^I name it Arms_shot, and press Enter.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:file
tap menu wedge:file.new
hold 10
tap file name 12
typeslow Arms_shot
key enter
wait 20
require tool file doc=Arms_shot.usda
hold 10
say: An empty shot. ^I'll build it in the graph.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
say: Each arm needs a spot to live in, and a plain transform does the job. ^Tab, Xform, Enter,
glide $NODE_D
key tab
typeslow Xform
key enter
hold 6
say: ^and Xform1 gets a double-click and the name RightArm.
doubletap noodles title:Xform1 12
require tool noodles renaming
hold 6
typeslow RightArm
key enter
hold 4
say: ^Again for the other arm: Tab, Xform, Enter, and I rename it LeftArm.
glide $NODE_C
key tab
typeslow Xform
key enter
hold 6
doubletap noodles title:Xform1 12
require tool noodles renaming
hold 6
typeslow LeftArm
key enter
hold 4
hold 8
# A reference to the asset under each Xform.
say: Now the key step. A reference pulls a whole file in under a prim, and the file stays its own file. Adding one is in Rig: Prim and Layer, ^so I clear the selection and switch over.
glide $GRAPH_EMPTY
click $GRAPH_EMPTY
hold 4
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.prim_layer
hold 10
say: ^In the outliner, I select RightArm.
tap outliner row:RightArm 12
hold 6
say: ^Then I right-click empty space, open Arcs, then Add, and pick Add reference.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:composition_arcs
tap menu wedge:composition_arcs.add
tap menu wedge:composition_arcs.add.0
hold 8
expect tool composition_arcs form=open step=asset
say: It asks three things. ^First the file: ./CyborgArm.usda, the asset, sitting next to this shot.
typeslow ./CyborgArm.usda
key enter
hold 6
expect tool composition_arcs step=target
say: ^Next, which prim in it. Left empty, I get the file's default prim, the whole arm. ^And no time offset, so Enter once more.
step: Enter, Enter: no prim named, so the file's default prim, and no time offset
key enter
hold 6
expect tool composition_arcs step=offset
key enter
hold 12
expect tool composition_arcs arcs=1 arc=reference:./CyborgArm.usda form=none
say: And there's the whole arm, under RightArm. Here's the payoff from all those layers: the reference brings the asset, and with it the geometry, the rig and the deform layers. My work file isn't part of the asset, so none of my test poses or keys come along.
hold 20
say: ^LeftArm gets the very same reference.
tap outliner row:LeftArm 12
hold 6
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:composition_arcs
tap menu wedge:composition_arcs.add
tap menu wedge:composition_arcs.add.0
hold 8
expect tool composition_arcs form=open step=asset
typeslow ./CyborgArm.usda
key enter
hold 6
expect tool composition_arcs step=target
step: Enter, Enter: no prim named, so the file's default prim, and no time offset
key enter
hold 6
expect tool composition_arcs step=offset
key enter
hold 12
expect tool composition_arcs arcs=1 arc=reference:./CyborgArm.usda form=none
hold 8
# Place the two copies: the right moved -0.7 in X, the left moved +0.7 and flipped.
say: Right now both arms sit on top of each other, at the middle. To move one, a prim needs a transform. ^With LeftArm selected, I right-click empty space and pick Add transform. That gives it a translate, a rotate and a scale.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:outliner.add_transform
hold 8
say: ^Translate 0.7 in X moves it to the right of the middle. Then here's the trick: ^scale minus 1, 1, 1. A scale of minus 1 flips it across X, so it becomes a mirror image of itself. That's my left arm.
tap outliner value:LeftArm.xformOp:translate
erase 20
typeslow 0.7 0 0
key enter
hold 3
tap outliner value:LeftArm.xformOp:scale
erase 20
typeslow -1 1 1
key enter
hold 3
expect value /LeftArm xformOp:scale -1 0.001
say: I flip X only. If I flipped Z instead, the arm would hang upside down, and so would gravity for its cords.
hold 12
say: ^Then RightArm: select it, Add transform, and translate minus 0.7, to the left of the middle. No flip for this one.
tap outliner row:RightArm 12
hold 6
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:outliner.add_transform
hold 8
tap outliner value:RightArm.xformOp:translate
erase 20
typeslow -0.7 0 0
key enter
hold 3
hold 6
# The elbow's control on the right arm is where the asset's was, moved -0.7 in X,
# and the left arm's is its mirror image, a finger tip included.
expect at RightArm/Rig/ShoulderCtrl/ElbowCtrl -1.046 0 1 0.005
expect mirror RightArm/Rig/ShoulderCtrl/ElbowCtrl LeftArm/Rig/ShoulderCtrl/ElbowCtrl 0.002
expect mirror RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl/Index/ProxCtrl/MidCtrl/TipCtrl LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl/Index/ProxCtrl/MidCtrl/TipCtrl 0.002
say: ^Let's have a look in the Rig workspace.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: ^I tap empty space and press F to frame them both.
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f
hold 12
say: There they are! A right arm and a left arm, and they're mirror images, right down to the cords and the stand. And the flipped one isn't drawn inside out. Its surfaces still face outwards, just like the right arm's.
hold 30
# Pose each arm on its own with Touch Pose. The touch groups came with the asset.
say: Now, are these two separate rigs, or one? Let's find out with Touch Pose. A pose in this shot is for this shot only, and this shot's file is the only layer here, so that's where it goes. ^Over to the Animate workspace.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.animate
hold 10
expect tool layer_stack target=Arms_shot.usda
say: ^Over the right arm's forearm, the right forearm lights up. The touch groups came along in the rig layer.
step: Move the pointer over the right arm's forearm
glide world -1.123,-0.035,0.996 16
hold 10
say: ^A tap, and ry 60.
tap world -1.123,-0.035,0.996 6 as:the_right_arm's_forearm
hold 8
keep LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl
keep RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl
tap avar value:ry 12
hold 4
typeslow 60
key enter
hold 6
expect value RightArm/Rig/ShoulderCtrl/ElbowCtrl avars:ry 60 0.01
expect value LeftArm/Rig/ShoulderCtrl/ElbowCtrl avars:ry 0 0.01
expect moved RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl 0.05
expect same LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl 0.0005
say: The right elbow bends, and the left arm doesn't budge. So each copy is a whole rig of its own.
hold 15
say: Now the left forearm. But look where the right elbow's values popped up: right on top of the left arm. ^So first I tap empty space, and the values go away.
step: Tap empty space to clear the selection, so the values stop covering the other arm
glide $VIEW_EMPTY 12
click $VIEW_EMPTY
hold 6
expect selected
say: ^Now the left forearm is clear. A tap, and the same ry 60.
glide world 1.123,-0.035,0.996 12
hold 4
tap world 1.123,-0.035,0.996 6 as:the_left_arm's_forearm
hold 8
tap avar value:ry 12
hold 4
typeslow 60
key enter
hold 6
expect value LeftArm/Rig/ShoulderCtrl/ElbowCtrl avars:ry 60 0.01
expect mirror RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl 0.002
say: The same number gives the mirror image: both forearms lift up and in, like a real pair of arms. That's what an animator wants from a left arm.
hold 20
say: ^The shoulders work the same way. Empty space first, to clear the left elbow's values,
glide $VIEW_EMPTY 12
click $VIEW_EMPTY
hold 6
expect selected
say: ^then the right shoulder, ry 30,
glide world -0.732,-0.064,1.018 12
hold 4
tap world -0.732,-0.064,1.018 6 as:the_right_arm's_shoulder_plate
hold 8
tap avar value:ry 12
hold 4
typeslow 30
key enter
hold 6
expect value RightArm/Rig/ShoulderCtrl avars:ry 30 0.01
expect value LeftArm/Rig/ShoulderCtrl avars:ry 0 0.01
say: ^empty space again,
glide $VIEW_EMPTY 12
click $VIEW_EMPTY
hold 6
expect selected
say: ^and then the left shoulder, ry 30.
glide world 0.732,-0.064,1.018 12
hold 4
tap world 0.732,-0.064,1.018 6 as:the_left_arm's_shoulder_plate
hold 8
tap avar value:ry 12
hold 4
typeslow 30
key enter
hold 6
expect value LeftArm/Rig/ShoulderCtrl avars:ry 30 0.01
expect mirror RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl 0.002
expect mirror RightArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl/Index/ProxCtrl/MidCtrl/TipCtrl LeftArm/Rig/ShoulderCtrl/ElbowCtrl/WristCtrl/Index/ProxCtrl/MidCtrl/TipCtrl 0.002
say: Two arms, one pose, mirrored.
hold 20
# The poses are in the shot's file; the asset's layers are untouched.
say: Last, ^I save the shot. File, Save.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:file
tap menu wedge:file.save
hold 10
require tool file dirty=0
say: ^The Edits notch says Arms_shot. Every pose went into the shot's own file, and the arm's files stay exactly as I saved them. Any other shot can reference the same arm, as many times as it likes.
glide layer_stack badge 14
hold 20
say: And that's the whole course: a cyborg arm rigged from scratch in ovRig, with controls, finger classes, cord subsets, movers, cloth, a wrap and touch groups, kept in tidy layers so it drops into any shot as a right arm or a left one. Not bad for a beginner! Thanks for learning along with me.
hold 40
rec off
