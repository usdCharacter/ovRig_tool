title: Lesson 1: Controls for the arm
summary: Step into the cyborg arm in the node graph, make a rig root, then build a control and a parent constraint for the shoulder, the elbow and the wrist, each driving its joint, shrink the controls' circles and give the elbow a test bend.
run: rig
# The app opens in Rig: Graph on a scratch copy of starter/CyborgArm_start.usda.
# Setup, not recorded: let the arm load.
wait 40
rec on
hold 10
say: Hey, and welcome! Today we're rigging this cyborg arm in ovRig, and we're building every bit of it with ovRig's own tools.
hold 20
say: ^On the left is the node graph. That's where the rig gets built, one node at a time.
glide 0.27 0.45 16
hold 6
say: And ^over on the right is the outliner. It lists everything in the scene, and it's where we'll type in our numbers.
glide outliner row:CyborgArm 16
hold 8
say: Right now the graph shows the top of the scene, and the whole arm is one node. ^Select it, right-click, and pick Node, then Enter, to step inside.
tap noodles node:CyborgArm
menuon noodles node:CyborgArm
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
hold 6
say: Inside are the arm's parts: the socket with its chain of joints, the stand, and the cords. ^Up here, the breadcrumbs show where we are. Tap one any time to climb back out.
glide noodles crumb:CyborgArm 16
hold 15
# The rig root.
say: Every rig starts with a root, a node that holds all of its controls. ^Point at an empty spot, press Tab, and type what kind of node you want and its name. Root, then Rig.
glide $NODE_D
key tab
typeslow Root Rig
key enter
hold 4
hold 6
say: There's our root. ^Let's step inside it too.
tap noodles node:Rig
menuon noodles node:Rig
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
hold 6
# The shoulder.
say: Now the shoulder's control. ^Same move. Tab, then Control, and we'll call it ShoulderCtrl.
glide $NODE_A
key tab
typeslow Control ShoulderCtrl
key enter
hold 4
hold 4
say: A new control sits at the origin until we tell it where to rest. ^Tap this little toggle in the outliner to see its properties.
tap outliner attrs:ShoulderCtrl 12
hold 8
say: The rest values put it right on the shoulder joint. ^Rest tx is minus 0.046,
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
say: A control on its own doesn't move anything. To make the joint follow it, we add a parent constraint. ^Tab, ParentConstraint, and name it ShoulderParent.
glide $NODE_B
key tab
typeslow ParentConstraint ShoulderParent
key enter
hold 4
say: ^Drag from its sources pin onto the control. Now the constraint copies whatever the control does.
wire noodles out:ShoulderParent.rigExec:sources node:ShoulderCtrl
hold 4
hold 4
say: Next it needs the joint to move. The joint lives over in the arm's chain, so ^right-click an empty spot, pick Bring in, and type Shoulder.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Shoulder
key enter
hold 4
say: That's the shoulder joint, brought in as a guest so we can wire to it from here. ^Drag the constraint's moves pin onto it.
wire noodles out:ShoulderParent.rigExec:moves node:Shoulder
hold 4
hold 12
# The elbow, inside the shoulder's control.
say: The elbow's control goes inside the shoulder's, so it rides along whenever the shoulder turns. ^Step into ShoulderCtrl.
tap noodles node:ShoulderCtrl
menuon noodles node:ShoulderCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
say: ^Tab, Control, ElbowCtrl.
glide $NODE_A
key tab
typeslow Control ElbowCtrl
key enter
hold 4
tap outliner attrs:ElbowCtrl 12
hold 4
say: Its rest values are measured from the shoulder's control now, so all it needs is ^rest tz of 0.3, the length of the upper arm.
tap outliner value:ElbowCtrl.rest:tz
erase 1
typeslow 0.3
key enter
hold 3
say: ^Then its constraint, ElbowParent, wired to the control,
glide $NODE_B
key tab
typeslow ParentConstraint ElbowParent
key enter
hold 4
wire noodles out:ElbowParent.rigExec:sources node:ElbowCtrl
hold 4
say: ^and the elbow joint, brought in and wired to the moves pin.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Elbow
key enter
hold 4
wire noodles out:ElbowParent.rigExec:moves node:Elbow
hold 4
hold 10
# The wrist, inside the elbow's control.
say: Same again for the wrist, one level deeper. ^Into ElbowCtrl,
tap noodles node:ElbowCtrl
menuon noodles node:ElbowCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
say: ^and make WristCtrl.
glide $NODE_A
key tab
typeslow Control WristCtrl
key enter
hold 4
tap outliner attrs:WristCtrl 12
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
say: ^WristParent, wired to the control,
glide $NODE_B
key tab
typeslow ParentConstraint WristParent
key enter
hold 4
wire noodles out:WristParent.rigExec:sources node:WristCtrl
hold 4
say: ^and the wrist joint, brought in and wired up.
glide $NODE_C
menu $NODE_C
tap menu wedge:noodles.bring
typeslow Wrist
key enter
hold 4
wire noodles out:WristParent.rigExec:moves node:Wrist
hold 4
hold 12
# Smaller circles: the guide is a circle of radius 1, a metre across the arm.
say: A control's circle starts out a metre across, which is way too big for this arm. ^Select ShoulderCtrl in the outliner, then Shift-tap ElbowCtrl and WristCtrl to add them.
tap outliner row:ShoulderCtrl 12
tap outliner row:ElbowCtrl 8 shift
tap outliner row:WristCtrl 8 shift
hold 6
say: With all three selected, a value we type goes to every one of them. ^Set guide scale X, Y and Z to 0.08.
tap outliner value:ShoulderCtrl.guide:scaleX
erase 1
typeslow 0.08
key enter
hold 3
tap outliner value:ShoulderCtrl.guide:scaleY
erase 1
typeslow 0.08
key enter
hold 3
tap outliner value:ShoulderCtrl.guide:scaleZ
erase 1
typeslow 0.08
key enter
hold 3
hold 8
# A test bend.
say: Let's see if it works. ^Select ElbowCtrl and type 45 into avars ry, the elbow's bend.
tap outliner row:ElbowCtrl 12
tap outliner value:ElbowCtrl.avars:ry
erase 1
typeslow 45
key enter
hold 3
say: To see the arm itself, ^right-click empty space in the graph and switch to the Rig workspace.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: There it is. The forearm lifts at the elbow, and the hand comes along for the ride.
hold 40
say: ^Undo puts it back to rest. Next time, we give that hand some fingers.
tap view undo 14
hold 30
