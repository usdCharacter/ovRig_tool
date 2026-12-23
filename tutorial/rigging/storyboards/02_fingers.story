title: Lesson 2: Controls for the fingers
summary: Build one finger's chain of three controls and constraints once, as a class called Finger. Inside the wrist control, make each finger and the thumb from it, give each its own rest values and joints, give the class small green rings that every finger takes, give the thumb bigger ones of its own, and curl a fist.
# Lesson 1 left the app in Rig: Rig.
rec on
hold 8
say: Welcome back! My arm bends at the shoulder, the elbow and the wrist. Now I want to rig the fingers.
hold 15
say: The node graph lives in the Rig Graph workspace, so ^I right-click empty space and switch back to it.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
say: There are five fingers, and each one is the same chain of three controls with their constraints. Building that five times by hand sounds slow, and easy to get wrong.
hold 12
say: So I'm trying something from USD called a class. A class is a template: I build one finger once, and then make every finger from it. Each finger gets its own copy that I can pose and tweak on its own, and if I change the class later, every finger picks up the change.
hold 20
# The class, at the top of the rig: never posed itself.
say: The class isn't a real finger, it never moves, so I'll keep it at the top of the rig, out of the arm's chain. ^I tap Rig in the breadcrumbs.
tap noodles crumb:Rig 12
hold 8
say: ^To make a class, it's Tab, then the word Class, and Enter.
glide $CLASS_AT
key tab
typeslow Class
key enter
hold 6
say: It's called Class1 for now. ^I double-click its name and call it Finger.
doubletap noodles title:Class1 12
require tool noodles renaming
hold 6
typeslow Finger
key enter
hold 4
say: ^It's teal, and under its name it says class, so I can tell it apart from real parts of the rig. And in I go.
hold 8
tap noodles node:Finger
menuon noodles node:Finger
tap menu wedge:noodles.enter
hold 6
say: Inside, I build one finger's chain exactly like the arm's, but with plain names, since every finger will share them. ^Tab, Control, Enter, and a double-click to name it ProxCtrl. Prox is short for proximal, the knuckle nearest the hand. I fold it to its name.
glide $FINGER_CTRL
key tab
typeslow Control
key enter
hold 6
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow ProxCtrl
key enter
hold 4
tap noodles caret:ProxCtrl 10
hold 4
say: ^Its constraint, renamed ProxParent, with its inputs folded, and wired to the control.
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow ProxParent
key enter
hold 4
tap noodles fold:ProxParent.inputs 10
hold 4
wire noodles out:ProxParent.rigExec:sources drop:ProxCtrl 30
hold 6
expect tool noodles ProxParent.rigExec:sources>ProxCtrl.(prim)
expect tool noodles seen:ProxParent.rigExec:sources>ProxCtrl.(prim)
say: No joint and no numbers here: those are different for every finger, so each finger gets its own. ^The middle knuckle goes inside this one, just like the elbow went inside the shoulder. Into ProxCtrl,
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
say: ^A control renamed MidCtrl, folded, and a constraint renamed MidParent wired to it.
glide $FINGER_CTRL
key tab
typeslow Control
key enter
hold 6
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow MidCtrl
key enter
hold 4
tap noodles caret:MidCtrl 10
hold 4
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow MidParent
key enter
hold 4
tap noodles fold:MidParent.inputs 10
hold 4
wire noodles out:MidParent.rigExec:sources drop:MidCtrl 30
hold 6
expect tool noodles MidParent.rigExec:sources>MidCtrl.(prim)
expect tool noodles seen:MidParent.rigExec:sources>MidCtrl.(prim)
say: ^And one level deeper for the fingertip: TipCtrl and TipParent, each made and renamed the same way.
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control
key enter
hold 6
doubletap noodles title:Control1 12
require tool noodles renaming
hold 6
typeslow TipCtrl
key enter
hold 4
tap noodles caret:TipCtrl 10
hold 4
glide $NODE_B
key tab
typeslow ParentConstraint
key enter
hold 6
doubletap noodles title:ParentConstraint1 12
require tool noodles renaming
hold 6
typeslow TipParent
key enter
hold 4
tap noodles fold:TipParent.inputs 10
hold 4
wire noodles out:TipParent.rigExec:sources drop:TipCtrl 30
hold 6
expect tool noodles TipParent.rigExec:sources>TipCtrl.(prim)
expect tool noodles seen:TipParent.rigExec:sources>TipCtrl.(prim)
hold 8
# The fingers, made from the class inside the wrist's control.
say: That's my template. The fingers ride along with the hand, so they go inside the wrist control. ^Selecting WristCtrl in the outliner makes the graph jump right to it,
tap outliner row:WristCtrl 14
hold 8
say: ^and in I go.
tap noodles node:WristCtrl
menuon noodles node:WristCtrl
tap menu wedge:noodles.enter
hold 6
say: To make a finger from the class, I press Tab and type the class's name instead of a kind of node. ^Finger, and Enter.
glide $FINGER_1
key tab
typeslow Finger
key enter
hold 6
say: It comes in as Finger1. ^A double-click on its name, and I call it Index.
doubletap noodles title:Finger1 12
require tool noodles renaming
hold 6
typeslow Index
key enter
hold 4
say: The new node is teal like the class, and under its name it says instance of Finger. ^Let's look inside.
hold 10
tap noodles node:Index
menuon noodles node:Index
tap menu wedge:noodles.enter
hold 6
say: Everything I built in the class is already here: the control, its constraint, and the wire between them. These belong to the index finger, so whatever I set in here is for this finger alone.
hold 20
say: ^I click ProxCtrl to select it. From the wrist, the index knuckle rests ^0.029 across, 0.094 along the hand, and turned minus 5 degrees, so the knuckles fan out a little.
tap noodles node:ProxCtrl 10
hold 4
tap outliner value:Index/ProxCtrl.rest:tx
erase 1
typeslow 0.029
key enter
hold 3
tap outliner value:Index/ProxCtrl.rest:tz
erase 1
typeslow 0.094
key enter
hold 3
tap outliner value:Index/ProxCtrl.rest:ry
erase 1
typeslow -5
key enter
hold 3
say: The class can't know which bones a finger moves, so each finger gets its own. ^I bring in Index_Proximal, fold it, and wire the constraint's moves pin to it.
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Proximal
key enter
hold 4
tap noodles caret:Index_Proximal 10
hold 4
wire noodles out:ProxParent.rigExec:moves drop:Index_Proximal 30
hold 6
expect tool noodles ProxParent.rigExec:moves>Index_Proximal.(prim)
expect tool noodles seen:ProxParent.rigExec:moves>Index_Proximal.(prim)
say: ^Into ProxCtrl, for the middle knuckle.
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
say: ^MidCtrl rests 0.042 further along, and its constraint moves Index_Middle.
tap noodles node:MidCtrl 10
hold 4
tap outliner value:Index/ProxCtrl/MidCtrl.rest:tz
erase 1
typeslow 0.042
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Middle
key enter
hold 4
tap noodles caret:Index_Middle 10
hold 4
wire noodles out:MidParent.rigExec:moves drop:Index_Middle 30
hold 6
expect tool noodles MidParent.rigExec:moves>Index_Middle.(prim)
expect tool noodles seen:MidParent.rigExec:moves>Index_Middle.(prim)
say: ^And one more level for the fingertip: TipCtrl rests 0.026 along, and moves Index_Distal.
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:TipCtrl 10
hold 4
tap outliner value:Index/ProxCtrl/MidCtrl/TipCtrl.rest:tz
erase 1
typeslow 0.026
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Distal
key enter
hold 4
tap noodles caret:Index_Distal 10
hold 4
wire noodles out:TipParent.rigExec:moves drop:Index_Distal 30
hold 6
expect tool noodles TipParent.rigExec:moves>Index_Distal.(prim)
expect tool noodles seen:TipParent.rigExec:moves>Index_Distal.(prim)
say: That's the index finger! ^I tap WristCtrl in the breadcrumbs to climb back up to the hand.
tap noodles crumb:WristCtrl 12
hold 8
say: The other fingers work exactly the same way, just with their own numbers and joints, so I'll speed through them. Each one's names and numbers are in the box at the bottom, and in the written steps under the video, so pause whenever you need to.
hold 20
speed 4
say: ^The middle finger,
card: Middle finger, 4x speed: Tab, Finger Middle inside WristCtrl, then the index finger's steps with these numbers | Middle > ProxCtrl ; rest tx 0.0095, tz 0.098 ; ProxParent moves Middle_Proximal | Middle > ProxCtrl > MidCtrl ; rest tz 0.046 ; MidParent moves Middle_Middle | Middle > ... > MidCtrl > TipCtrl ; rest tz 0.03 ; TipParent moves Middle_Distal
glide $FINGER_2
key tab
typeslow Finger
key enter
hold 6
doubletap noodles title:Finger1 12
require tool noodles renaming
hold 6
typeslow Middle
key enter
hold 4
tap noodles node:Middle
menuon noodles node:Middle
tap menu wedge:noodles.enter
hold 6
tap noodles node:ProxCtrl 10
hold 4
tap outliner value:Middle/ProxCtrl.rest:tx
erase 1
typeslow 0.0095
key enter
hold 3
tap outliner value:Middle/ProxCtrl.rest:tz
erase 1
typeslow 0.098
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Proximal
key enter
hold 4
tap noodles caret:Middle_Proximal 10
hold 4
wire noodles out:ProxParent.rigExec:moves drop:Middle_Proximal 30
hold 6
expect tool noodles ProxParent.rigExec:moves>Middle_Proximal.(prim)
expect tool noodles seen:ProxParent.rigExec:moves>Middle_Proximal.(prim)
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:MidCtrl 10
hold 4
tap outliner value:Middle/ProxCtrl/MidCtrl.rest:tz
erase 1
typeslow 0.046
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Middle
key enter
hold 4
tap noodles caret:Middle_Middle 10
hold 4
wire noodles out:MidParent.rigExec:moves drop:Middle_Middle 30
hold 6
expect tool noodles MidParent.rigExec:moves>Middle_Middle.(prim)
expect tool noodles seen:MidParent.rigExec:moves>Middle_Middle.(prim)
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:TipCtrl 10
hold 4
tap outliner value:Middle/ProxCtrl/MidCtrl/TipCtrl.rest:tz
erase 1
typeslow 0.03
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Distal
key enter
hold 4
tap noodles caret:Middle_Distal 10
hold 4
wire noodles out:TipParent.rigExec:moves drop:Middle_Distal 30
hold 6
expect tool noodles TipParent.rigExec:moves>Middle_Distal.(prim)
expect tool noodles seen:TipParent.rigExec:moves>Middle_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^the ring finger,
card: Ring finger, 4x speed: Tab, Finger Ring inside WristCtrl, then the index finger's steps with these numbers | Ring > ProxCtrl ; rest tx -0.0105, tz 0.095, ry 4 ; ProxParent moves Ring_Proximal | Ring > ProxCtrl > MidCtrl ; rest tz 0.043 ; MidParent moves Ring_Middle | Ring > ... > MidCtrl > TipCtrl ; rest tz 0.028 ; TipParent moves Ring_Distal
glide $FINGER_3
key tab
typeslow Finger
key enter
hold 6
doubletap noodles title:Finger1 12
require tool noodles renaming
hold 6
typeslow Ring
key enter
hold 4
tap noodles node:Ring
menuon noodles node:Ring
tap menu wedge:noodles.enter
hold 6
tap noodles node:ProxCtrl 10
hold 4
tap outliner value:Ring/ProxCtrl.rest:tx
erase 1
typeslow -0.0105
key enter
hold 3
tap outliner value:Ring/ProxCtrl.rest:tz
erase 1
typeslow 0.095
key enter
hold 3
tap outliner value:Ring/ProxCtrl.rest:ry
erase 1
typeslow 4
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Proximal
key enter
hold 4
tap noodles caret:Ring_Proximal 10
hold 4
wire noodles out:ProxParent.rigExec:moves drop:Ring_Proximal 30
hold 6
expect tool noodles ProxParent.rigExec:moves>Ring_Proximal.(prim)
expect tool noodles seen:ProxParent.rigExec:moves>Ring_Proximal.(prim)
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:MidCtrl 10
hold 4
tap outliner value:Ring/ProxCtrl/MidCtrl.rest:tz
erase 1
typeslow 0.043
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Middle
key enter
hold 4
tap noodles caret:Ring_Middle 10
hold 4
wire noodles out:MidParent.rigExec:moves drop:Ring_Middle 30
hold 6
expect tool noodles MidParent.rigExec:moves>Ring_Middle.(prim)
expect tool noodles seen:MidParent.rigExec:moves>Ring_Middle.(prim)
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:TipCtrl 10
hold 4
tap outliner value:Ring/ProxCtrl/MidCtrl/TipCtrl.rest:tz
erase 1
typeslow 0.028
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Distal
key enter
hold 4
tap noodles caret:Ring_Distal 10
hold 4
wire noodles out:TipParent.rigExec:moves drop:Ring_Distal 30
hold 6
expect tool noodles TipParent.rigExec:moves>Ring_Distal.(prim)
expect tool noodles seen:TipParent.rigExec:moves>Ring_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^and the pinky.
card: Pinky finger, 4x speed: Tab, Finger Pinky inside WristCtrl, then the index finger's steps with these numbers | Pinky > ProxCtrl ; rest tx -0.0295, tz 0.087, ry 9 ; ProxParent moves Pinky_Proximal | Pinky > ProxCtrl > MidCtrl ; rest tz 0.034 ; MidParent moves Pinky_Middle | Pinky > ... > MidCtrl > TipCtrl ; rest tz 0.021 ; TipParent moves Pinky_Distal
glide $FINGER_4
key tab
typeslow Finger
key enter
hold 6
doubletap noodles title:Finger1 12
require tool noodles renaming
hold 6
typeslow Pinky
key enter
hold 4
tap noodles node:Pinky
menuon noodles node:Pinky
tap menu wedge:noodles.enter
hold 6
tap noodles node:ProxCtrl 10
hold 4
tap outliner value:Pinky/ProxCtrl.rest:tx
erase 1
typeslow -0.0295
key enter
hold 3
tap outliner value:Pinky/ProxCtrl.rest:tz
erase 1
typeslow 0.087
key enter
hold 3
tap outliner value:Pinky/ProxCtrl.rest:ry
erase 1
typeslow 9
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Proximal
key enter
hold 4
tap noodles caret:Pinky_Proximal 10
hold 4
wire noodles out:ProxParent.rigExec:moves drop:Pinky_Proximal 30
hold 6
expect tool noodles ProxParent.rigExec:moves>Pinky_Proximal.(prim)
expect tool noodles seen:ProxParent.rigExec:moves>Pinky_Proximal.(prim)
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:MidCtrl 10
hold 4
tap outliner value:Pinky/ProxCtrl/MidCtrl.rest:tz
erase 1
typeslow 0.034
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Middle
key enter
hold 4
tap noodles caret:Pinky_Middle 10
hold 4
wire noodles out:MidParent.rigExec:moves drop:Pinky_Middle 30
hold 6
expect tool noodles MidParent.rigExec:moves>Pinky_Middle.(prim)
expect tool noodles seen:MidParent.rigExec:moves>Pinky_Middle.(prim)
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:TipCtrl 10
hold 4
tap outliner value:Pinky/ProxCtrl/MidCtrl/TipCtrl.rest:tz
erase 1
typeslow 0.021
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Distal
key enter
hold 4
tap noodles caret:Pinky_Distal 10
hold 4
wire noodles out:TipParent.rigExec:moves drop:Pinky_Distal 30
hold 6
expect tool noodles TipParent.rigExec:moves>Pinky_Distal.(prim)
expect tool noodles seen:TipParent.rigExec:moves>Pinky_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^The thumb is the same chain of three, so it's made from the Finger class too. Its base sits at an angle, so it needs all six rest values.
card: Thumb, 4x speed: Tab, Finger Thumb inside WristCtrl, then the index finger's steps with these numbers | Thumb > ProxCtrl ; rest tx 0.03, ty -0.006, tz 0.022, rx -26.9609, ry 26.1681, rz -72.6498 ; ProxParent moves Thumb_Metacarpal | Thumb > ProxCtrl > MidCtrl ; rest tz 0.04 ; MidParent moves Thumb_Proximal | Thumb > ... > MidCtrl > TipCtrl ; rest tz 0.032 ; TipParent moves Thumb_Distal
glide $FINGER_5
key tab
typeslow Finger
key enter
hold 6
doubletap noodles title:Finger1 12
require tool noodles renaming
hold 6
typeslow Thumb
key enter
hold 4
tap noodles node:Thumb
menuon noodles node:Thumb
tap menu wedge:noodles.enter
hold 6
tap noodles node:ProxCtrl 10
hold 4
tap outliner value:Thumb/ProxCtrl.rest:tx
erase 1
typeslow 0.03
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.rest:ty
erase 1
typeslow -0.006
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.rest:tz
erase 1
typeslow 0.022
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.rest:rx
erase 1
typeslow -26.9609
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.rest:ry
erase 1
typeslow 26.1681
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.rest:rz
erase 1
typeslow -72.6498
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Metacarpal
key enter
hold 4
tap noodles caret:Thumb_Metacarpal 10
hold 4
wire noodles out:ProxParent.rigExec:moves drop:Thumb_Metacarpal 30
hold 6
expect tool noodles ProxParent.rigExec:moves>Thumb_Metacarpal.(prim)
expect tool noodles seen:ProxParent.rigExec:moves>Thumb_Metacarpal.(prim)
tap noodles node:ProxCtrl
menuon noodles node:ProxCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:MidCtrl 10
hold 4
tap outliner value:Thumb/ProxCtrl/MidCtrl.rest:tz
erase 1
typeslow 0.04
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Proximal
key enter
hold 4
tap noodles caret:Thumb_Proximal 10
hold 4
wire noodles out:MidParent.rigExec:moves drop:Thumb_Proximal 30
hold 6
expect tool noodles MidParent.rigExec:moves>Thumb_Proximal.(prim)
expect tool noodles seen:MidParent.rigExec:moves>Thumb_Proximal.(prim)
tap noodles node:MidCtrl
menuon noodles node:MidCtrl
tap menu wedge:noodles.enter
hold 6
tap noodles node:TipCtrl 10
hold 4
tap outliner value:Thumb/ProxCtrl/MidCtrl/TipCtrl.rest:tz
erase 1
typeslow 0.032
key enter
hold 3
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Distal
key enter
hold 4
tap noodles caret:Thumb_Distal 10
hold 4
wire noodles out:TipParent.rigExec:moves drop:Thumb_Distal 30
hold 6
expect tool noodles TipParent.rigExec:moves>Thumb_Distal.(prim)
expect tool noodles seen:TipParent.rigExec:moves>Thumb_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
speed 1
card: off
hold 10
# Rings, set once on the class, for all fifteen finger controls.
say: Five fingers, fifteen controls, and I only built one chain. Now for their rings. Here's where the class really pays off: I set the rings once, on the class, and every finger gets them. ^In the outliner, I select the class's ProxCtrl, then Shift-click its MidCtrl and TipCtrl.
tap outliner row:Finger/ProxCtrl 12
tap outliner row:Finger/ProxCtrl/MidCtrl 8 shift
tap outliner row:Finger/ProxCtrl/MidCtrl/TipCtrl 8 shift
hold 6
say: ^Plane normal Z, so each ring wraps around its finger bone.
tap outliner value:Finger/ProxCtrl.guide:planeNormal
hold 8
tap outliner choice:Z 10
hold 4
expect tool outliner guide:planeNormal="Z"
say: I want the fingers to stand apart from the arm's yellow rings, so ^guide display colour gets 0.4 1 0.4, a bright green.
tap outliner value:Finger/ProxCtrl.guide:displayColor
erase 16
typeslow 0.4 1 0.4
key enter
hold 3
expect tool outliner guide:displayColor=(0.4,1,0.4)
say: ^Scale X and Y, 0.013, just wider than a finger.
tap outliner value:Finger/ProxCtrl.guide:scaleX
erase 1
typeslow 0.013
key enter
hold 3
tap outliner value:Finger/ProxCtrl.guide:scaleY
erase 1
typeslow 0.013
key enter
hold 3
hold 6
say: Each ring should sit in the middle of its bone, where a finger would grab it, and clear of the glowing knuckles. The bones get shorter toward the tip, so the offsets go one at a time. ^ProxCtrl, 0 0 0.02,
tap outliner row:Finger/ProxCtrl 10
hold 4
tap outliner value:Finger/ProxCtrl.guide:offset
erase 16
typeslow 0 0 0.02
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.02)
say: ^MidCtrl, 0.014,
tap outliner row:Finger/ProxCtrl/MidCtrl 10
hold 4
tap outliner value:Finger/ProxCtrl/MidCtrl.guide:offset
erase 16
typeslow 0 0 0.014
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.014)
say: ^and TipCtrl, 0.011.
tap outliner row:Finger/ProxCtrl/MidCtrl/TipCtrl 10
hold 4
tap outliner value:Finger/ProxCtrl/MidCtrl/TipCtrl.guide:offset
erase 16
typeslow 0 0 0.011
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.011)
hold 8
# The thumb's own rings: set on the thumb, they win over the class's.
say: The thumb is chunkier, so its rings should be bigger. And this is the other half of the trick: whatever I set on one finger wins over the class, for that finger only. ^I select the thumb's three controls,
tap outliner row:Thumb/ProxCtrl 10
tap outliner row:Thumb/ProxCtrl/MidCtrl 6 shift
tap outliner row:Thumb/ProxCtrl/MidCtrl/TipCtrl 6 shift
hold 4
say: ^and give them 0.017.
tap outliner value:Thumb/ProxCtrl.guide:scaleX
erase 8
typeslow 0.017
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.guide:scaleY
erase 8
typeslow 0.017
key enter
hold 3
hold 6
say: The thumb's base is its thickest bone, and half buried in the palm. ^So I select it on its own, make its ring 0.024,
tap outliner row:Thumb/ProxCtrl 10
hold 4
tap outliner value:Thumb/ProxCtrl.guide:scaleX
erase 8
typeslow 0.024
key enter
hold 3
tap outliner value:Thumb/ProxCtrl.guide:scaleY
erase 8
typeslow 0.024
key enter
hold 3
say: ^and slide it out to 0 0 0.034, where the palm doesn't cover it.
tap outliner value:Thumb/ProxCtrl.guide:offset
erase 16
typeslow 0 0 0.034
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.034)
hold 8
# A fist: the four fingers curl about their own x.
say: Now let's try a fist. The thumb bends its own way, so ^I select just the twelve finger controls, and leave the thumb out.
tap outliner row:Index/ProxCtrl 10
speed 2
tap outliner row:Index/ProxCtrl/MidCtrl 6 shift
tap outliner row:Index/ProxCtrl/MidCtrl/TipCtrl 6 shift
tap outliner row:Middle/ProxCtrl 6 shift
tap outliner row:Middle/ProxCtrl/MidCtrl 6 shift
tap outliner row:Middle/ProxCtrl/MidCtrl/TipCtrl 6 shift
tap outliner row:Ring/ProxCtrl 6 shift
tap outliner row:Ring/ProxCtrl/MidCtrl 6 shift
tap outliner row:Ring/ProxCtrl/MidCtrl/TipCtrl 6 shift
tap outliner row:Pinky/ProxCtrl 6 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl 6 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl/TipCtrl 6 shift
speed 1
hold 6
say: ^Avars rx is a knuckle's curl. 40 on all twelve at once. I'll undo it right after, so it never stays in the rig layer.
tap outliner value:Index/ProxCtrl.avars:rx
erase 1
typeslow 40
key enter
hold 3
say: ^Switch to the Rig workspace to see it,
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
say: ^and press F to frame the hand.
key f
hold 10
say: From back here, the fingers hide behind each other. ^So I hold Alt and drag to swing round in front of the fingertips,
glide $VIEW_EMPTY 10
caption: Alt + drag: orbit
dragby $VIEW_EMPTY 0.25 0.0633 40 alt
hold 6
say: ^and scroll in for a closer look.
caption: Scroll: zoom
scroll $VIEW_EMPTY 4
hold 4
scroll $VIEW_EMPTY 4
hold 10
say: Look at that, a proper fist! Every knuckle curls, each fingertip follows the knuckle before it, and every bone has a green ring around it, even though I only set them once, on the class. The thumb's are bigger, because I set those on the thumb itself.
hold 40
say: ^Undo opens the hand again.
tap view undo 14
hold 16
say: ^Then I Alt-drag down a little, to look down along the open fingers.
glide $VIEW_EMPTY 10
caption: Alt + drag: orbit
dragby $VIEW_EMPTY 0 0.1055 30 alt
hold 10
say: With a ring in the middle of each bone, I can tell at a glance which one curls which knuckle. And if I ever want to change every finger, I just change the class. Next up is the part I was most curious about: the cords.
hold 40
