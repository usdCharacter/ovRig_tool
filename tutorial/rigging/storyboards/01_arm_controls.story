title: Lesson 1: Controls for the arm
summary: See the arm's layers and add a rig layer to its asset, so the rig is kept in a file of its own. Then step into the cyborg arm in the node graph, make a rig root, and build a control and a parent constraint for the shoulder, the elbow and the wrist, each driving its joint, turn each control into a ring that wraps the part it moves, and give the elbow a test bend.
run: rig
# The app opens in Rig: Graph on a scratch copy of starter/CyborgArm_work.usda,
# the work file: its one sublayer is the asset, CyborgArm.usda, which gathers
# CyborgArm_geo.usda. The edit target starts on the work file.
# Setup, not recorded: let the arm load.
wait 40
rec on
hold 10
say: Hey! I'm pretty new to rigging, and I'm learning ovRig as I go. So come along while I rig this cyborg arm, using nothing but ovRig's own tools.
hold 20
say: First, a quick look around. ^On the left is the node graph. From what I've figured out so far, that's where a rig gets built, one node at a time.
glide 0.27 0.45 16
hold 6
say: ^And on the right is the outliner. It lists everything in the scene, and it's where I'll type in my numbers.
glide outliner row:CyborgArm 16
hold 8
# Layers: one file for each kind of work, gathered by the asset.
say: Before I build anything, here's a habit that pros swear by. Keep each kind of work in its own file, called a layer, and gather the layers together in one asset file. ^To see this arm's layers, I switch to the Rig: Prim and Layer workspace.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.prim_layer
hold 10
say: ^At the top is CyborgArm_work. That's my work file, the file ovRig opened, and it's just for me.
glide layer_stack row:CyborgArm_work.usda 14
hold 6
say: ^Inside it is CyborgArm, the asset. It has no parts of its own. It just gathers the arm's layers, and it's the file a shot will bring in.
glide layer_stack row:CyborgArm.usda 12
hold 6
say: ^And inside that, CyborgArm_geo holds the arm's geometry. I won't change that one at all.
glide layer_stack row:CyborgArm_geo.usda 12
hold 8
say: The highlighted layer is the edit target. Every change I make gets written into that file, and right now, it's the work file.
hold 12
expect tool layer_stack target=CyborgArm_work.usda
say: Controls are part of the rig, and every shot that uses this arm should get them. So they belong in the asset, in a layer of their own. ^I tap CyborgArm to make the asset the edit target,
tap layer_stack row:CyborgArm.usda 12
hold 6
expect tool layer_stack target=CyborgArm.usda
say: ^then right-click empty space, open Layers, and pick New layer. I'll call it CyborgArm_rig.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:layer_stack
tap menu wedge:layer_stack.new
hold 8
expect tool layer_stack form=open
typeslow CyborgArm_rig
key enter
hold 10
expect tool layer_stack target=CyborgArm_rig.usda form=none
say: ^It goes inside the asset, on top of the geometry, and it's the edit target now. So everything I build next is saved in CyborgArm_rig.
glide layer_stack row:CyborgArm_rig.usda 12
hold 10
say: So here's my rule for this whole course. If it's part of the rig that every shot should get, it goes in one of the asset's layers. If I'm only testing, or animating one shot, it goes in the work file.
hold 20
say: ^Back to the graph.
glide $LAYER_EMPTY
menu $LAYER_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
say: ^Up in the corner, the Edits notch always shows which layer my changes go to. A tap on it lists the layers, so I can switch from any workspace.
glide layer_stack badge 14
hold 12
expect tool layer_stack target=CyborgArm_rig.usda
say: Right now the graph shows the top of the scene, and the whole arm is just one node. To look inside, ^I select it, right-click, and pick Enter.
tap noodles node:CyborgArm
menuon noodles node:CyborgArm
tap menu wedge:noodles.enter
hold 6
hold 6
say: Inside are the arm's parts: the socket with its chain of joints, the stand, and the cords. ^Up here, the breadcrumbs show where I am. Tapping one climbs back out, which is great when I get lost.
glide noodles crumb:CyborgArm 16
hold 15
# The rig root.
say: Every rig starts with a root. I think of it as a folder that holds all the controls. ^To make a node, I point at an empty spot, press Tab, type the kind of node, Root, and press Enter.
glide $NODE_D
key tab
typeslow Root
key enter
hold 6
say: It comes in called Root1. ^To rename it, I double-click its name, type Rig over it, and press Enter.
doubletap noodles title:Root1 12
require tool noodles renaming
hold 6
typeslow Rig
key enter
hold 4
hold 6
say: There's my root. ^I'll step inside it too.
tap noodles node:Rig
menuon noodles node:Rig
tap menu wedge:noodles.enter
hold 6
hold 6
say: Before I add anything, ^I scroll in two notches. Bigger nodes mean I can actually read every name and pin as I wire things up.
glide $ZOOM_AT 12
caption: Scroll: zoom
scroll $ZOOM_AT 1
hold 4
scroll $ZOOM_AT 1
hold 10
# The shoulder.
say: Now the shoulder. A control is the handle an animator grabs to pose a joint. ^Same move as before: Tab, Control, Enter.
glide $NODE_A
key tab
typeslow Control
key enter
hold 6
say: ^Then a double-click on Control1's name, and I call it ShoulderCtrl.
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow ShoulderCtrl
key enter
hold 4
hold 4
say: Controls come with a lot of rows I won't need today. ^So I tap the little arrow on its title, and it folds right down to just its name.
tap noodles caret:ShoulderCtrl 10
hold 4
say: A new control sits at the origin until you tell it where to rest. ^And look, the outliner already lists its properties right under it.
glide outliner value:ShoulderCtrl.rest:tx 12
hold 8
say: Rest values are where a control sits when nothing's posed, and these put it right on the shoulder joint. ^Rest tx is minus 0.046,
tap outliner value:ShoulderCtrl.rest:tx
erase 1
typeslow -0.046
key enter
hold 3
say: ^rest tz is 1, one metre up,
tap outliner value:ShoulderCtrl.rest:tz
erase 1
typeslow 1
key enter
hold 3
say: ^and rest ry is minus 90, which turns it to point down the arm.
tap outliner value:ShoulderCtrl.rest:ry
erase 1
typeslow -90
key enter
hold 3
hold 8
say: This surprised me at first: a control on its own doesn't move anything. To make the joint follow it, you add a parent constraint. ^Tab, ParentConstraint, Enter,
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
say: ^and a double-click on its name to call it ShoulderParent.
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow ShoulderParent
key enter
hold 4
say: Its inputs group is long, and I won't touch it here. ^A tap on the inputs header folds that group away.
tap noodles fold:ShoulderParent.inputs 10
hold 4
say: ^Now I drag from its sources pin onto the control. Now the constraint copies whatever the control does.
wire noodles out:ShoulderParent.rigExec:sources drop:ShoulderCtrl 30
hold 6
expect tool noodles ShoulderParent.rigExec:sources>ShoulderCtrl.(prim)
expect tool noodles seen:ShoulderParent.rigExec:sources>ShoulderCtrl.(prim)
hold 4
say: Next, it needs a joint to move. The joint lives over in the arm's chain, so ^I right-click an empty spot, pick Bring in, and type Shoulder.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Shoulder
key enter
hold 4
say: That brings the shoulder joint in as a guest, so I can wire to it from here. ^I fold it down to its name too,
tap noodles caret:Shoulder 10
hold 4
say: ^and then the constraint's moves pin goes onto it.
wire noodles out:ShoulderParent.rigExec:moves drop:Shoulder 30
hold 6
expect tool noodles ShoulderParent.rigExec:moves>Shoulder.(prim)
expect tool noodles seen:ShoulderParent.rigExec:moves>Shoulder.(prim)
hold 12
# The elbow, inside the shoulder's control.
say: Here's the trick for a chain: the elbow's control goes inside the shoulder's, so it rides along whenever the shoulder turns. ^So I step into ShoulderCtrl.
tap noodles node:ShoulderCtrl
menuon noodles node:ShoulderCtrl
tap menu wedge:noodles.enter
hold 6
say: ^Tab, Control, Enter, a double-click to name it ElbowCtrl, and I fold it to its name.
glide $NODE_A
key tab
typeslow Control
key enter
hold 6
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow ElbowCtrl
key enter
hold 4
tap noodles caret:ElbowCtrl 10
hold 4
say: Because it's inside, its rest values are measured from the shoulder's control. So all it needs is ^rest tz of 0.3, the length of the upper arm.
tap outliner value:ElbowCtrl.rest:tz
erase 1
typeslow 0.3
key enter
hold 3
say: ^Then its constraint: Tab, ParentConstraint, renamed to ElbowParent, with its inputs folded and wired to the control,
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow ElbowParent
key enter
hold 4
tap noodles fold:ElbowParent.inputs 10
hold 4
wire noodles out:ElbowParent.rigExec:sources drop:ElbowCtrl 30
hold 6
expect tool noodles ElbowParent.rigExec:sources>ElbowCtrl.(prim)
expect tool noodles seen:ElbowParent.rigExec:sources>ElbowCtrl.(prim)
say: ^and the elbow joint, brought in, folded, and wired to the moves pin.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Elbow
key enter
hold 4
tap noodles caret:Elbow 10
hold 4
wire noodles out:ElbowParent.rigExec:moves drop:Elbow 30
hold 6
expect tool noodles ElbowParent.rigExec:moves>Elbow.(prim)
expect tool noodles seen:ElbowParent.rigExec:moves>Elbow.(prim)
hold 10
# The wrist, inside the elbow's control.
say: Same again for the wrist, one level deeper. I'm starting to get the hang of this. ^Into ElbowCtrl,
tap noodles node:ElbowCtrl
menuon noodles node:ElbowCtrl
tap menu wedge:noodles.enter
hold 6
say: ^and a new control, double-clicked and named WristCtrl, folded to its name.
glide $NODE_A
key tab
typeslow Control
key enter
hold 6
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow WristCtrl
key enter
hold 4
tap noodles caret:WristCtrl 10
hold 4
say: ^Rest tz is 0.258, the forearm's length,
tap outliner value:WristCtrl.rest:tz
erase 1
typeslow 0.258
key enter
hold 3
say: ^and rest rz is minus 90, a quarter roll so it lines up with the hand.
tap outliner value:WristCtrl.rest:rz
erase 1
typeslow -90
key enter
hold 3
say: ^A new parent constraint, renamed WristParent, inputs folded, wired to the control,
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow WristParent
key enter
hold 4
tap noodles fold:WristParent.inputs 10
hold 4
wire noodles out:WristParent.rigExec:sources drop:WristCtrl 30
hold 6
expect tool noodles WristParent.rigExec:sources>WristCtrl.(prim)
expect tool noodles seen:WristParent.rigExec:sources>WristCtrl.(prim)
say: ^and the wrist joint, brought in, folded and wired up.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Wrist
key enter
hold 4
tap noodles caret:Wrist 10
hold 4
wire noodles out:WristParent.rigExec:moves drop:Wrist 30
hold 6
expect tool noodles WristParent.rigExec:moves>Wrist.(prim)
expect tool noodles seen:WristParent.rigExec:moves>Wrist.(prim)
hold 12
# Rings an animator can read: what each control looks like, fixed with its guide settings.
say: Before I bend anything, I want to see what these controls actually look like. ^I select ShoulderCtrl in the outliner, then Shift-tap ElbowCtrl and WristCtrl to add them.
tap outliner row:ShoulderCtrl 12
tap outliner row:ElbowCtrl 8 shift
tap outliner row:WristCtrl 8 shift
hold 6
say: ^Then I switch to the Rig workspace, where the arm is,
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: ^and press F to frame the three of them.
key f
hold 10
say: Hmm. That's not what a pro rig looks like. Each control is a huge circle, two metres across, and it lies flat along the arm instead of wrapping around it. An animator couldn't tell which one moves what.
hold 40
say: A control's look is set by its guide settings in the outliner. ^So, back to the Rig Graph workspace.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
say: All three are still selected, and here's a handy tip: whatever I set now goes to every one of them. ^First, guide plane normal. That's the axis that pokes through the middle of the circle. Tapping it lists the choices.
tap outliner value:ShoulderCtrl.guide:planeNormal 12
hold 20
say: X, Y or Z. Z is the axis that runs down the bone, so ^Z makes the ring wrap around the arm.
tap outliner choice:Z 10
hold 6
expect tool outliner guide:planeNormal="Z"
say: The shape stays a circle. A ring is what animators expect on something that turns, like a shoulder or an elbow. ^Next, guide offset slides the ring along the bone. 0 0 0.05 moves it five centimetres down, off the joint and onto the part it turns.
tap outliner value:ShoulderCtrl.guide:offset
erase 16
typeslow 0 0 0.05
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.05)
say: The sizes are different for each one, so I set those one at a time. ^ShoulderCtrl first. Guide scale X and Y, 0.105, just wider than the upper arm.
tap outliner row:ShoulderCtrl 10
hold 4
tap outliner value:ShoulderCtrl.guide:scaleX
erase 1
typeslow 0.105
key enter
hold 3
tap outliner value:ShoulderCtrl.guide:scaleY
erase 1
typeslow 0.105
key enter
hold 3
say: ^ElbowCtrl gets 0.08, to fit around the forearm.
tap outliner row:ElbowCtrl 10
hold 4
tap outliner value:ElbowCtrl.guide:scaleX
erase 1
typeslow 0.08
key enter
hold 3
tap outliner value:ElbowCtrl.guide:scaleY
erase 1
typeslow 0.08
key enter
hold 3
say: ^And WristCtrl gets 0.065 across and 0.045 up, a flat oval, because the hand is flat. Scale Z doesn't matter for a flat ring, so I leave it alone.
tap outliner row:WristCtrl 10
hold 4
tap outliner value:WristCtrl.guide:scaleX
erase 1
typeslow 0.065
key enter
hold 3
tap outliner value:WristCtrl.guide:scaleY
erase 1
typeslow 0.045
key enter
hold 3
hold 8
# A test bend, then a look at the rings posed and at rest.
say: Now the moment of truth. Avars are the values an animator actually keys. This is only a quick test that I'll undo straight away, so I don't bother switching layers. ^I select ElbowCtrl and type 45 into avars ry, the elbow's bend.
tap outliner row:ElbowCtrl 12
tap outliner value:ElbowCtrl.avars:ry
erase 1
typeslow 45
key enter
hold 3
say: ^Back to the Rig workspace to see it.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: It works! The forearm lifts at the elbow, the hand comes along for the ride, and their rings ride along with them.
hold 40
say: ^Undo puts it back to rest. And now it reads like a real rig: a ring around the upper arm turns the shoulder, one around the forearm turns the elbow, and the flat one around the hand turns the wrist. You can tell what each one moves just by looking.
tap view undo 14
hold 40
say: Next time, I'll give that hand some fingers.
hold 20
