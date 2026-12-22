title: Lesson 2: Controls for the fingers
summary: Inside the wrist control, build a chain of three controls for each finger and the thumb, each with its parent constraint and joint, give every finger bone a small green ring around it and curl a fist.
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
say: Last time I learned that a control inside another rides along with it. So the fingers go inside the wrist control. ^Selecting WristCtrl in the outliner makes the graph jump right to it.
tap outliner row:WristCtrl 14
hold 8
say: ^And in I go.
tap noodles node:WristCtrl
menuon noodles node:WristCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
say: I'll start with the index finger. Its first knuckle gets a control called IndexProxCtrl. Prox is short for proximal, which just means the knuckle nearest the hand. ^Tab, Control, IndexProxCtrl, folded to its name.
glide $FINGER_CTRL
key tab
typeslow Control IndexProxCtrl
key enter
hold 4
tap noodles caret:IndexProxCtrl 10
hold 4
say: From the wrist, it rests ^0.029 across, 0.094 along the hand, and turned minus 5 degrees, so the knuckles fan out a little.
tap outliner value:IndexProxCtrl.rest:tx
erase 1
typeslow 0.029
key enter
hold 3
tap outliner value:IndexProxCtrl.rest:tz
erase 1
typeslow 0.094
key enter
hold 3
tap outliner value:IndexProxCtrl.rest:ry
erase 1
typeslow -5
key enter
hold 3
say: ^Its constraint, IndexProxParent, with its inputs folded, wired to the control,
glide $NODE_B
key tab
typeslow ParentConstraint IndexProxParent
key enter
hold 4
tap noodles fold:IndexProxParent.inputs 10
hold 4
wire noodles out:IndexProxParent.rigExec:sources drop:IndexProxCtrl 30
hold 6
expect tool noodles IndexProxParent.rigExec:sources>IndexProxCtrl.(prim)
expect tool noodles seen:IndexProxParent.rigExec:sources>IndexProxCtrl.(prim)
say: ^and the knuckle's joint, Index_Proximal, brought in, folded and wired to moves.
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Proximal
key enter
hold 4
tap noodles caret:Index_Proximal 10
hold 4
wire noodles out:IndexProxParent.rigExec:moves drop:Index_Proximal 30
hold 6
expect tool noodles IndexProxParent.rigExec:moves>Index_Proximal.(prim)
expect tool noodles seen:IndexProxParent.rigExec:moves>Index_Proximal.(prim)
say: The middle knuckle's control goes inside this one, just like the elbow went inside the shoulder. ^Into IndexProxCtrl,
tap noodles node:IndexProxCtrl
menuon noodles node:IndexProxCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
say: ^and make IndexMidCtrl, resting 0.042 further along, with IndexMidParent and the Index_Middle joint.
glide $FINGER_CTRL
key tab
typeslow Control IndexMidCtrl
key enter
hold 4
tap noodles caret:IndexMidCtrl 10
hold 4
tap outliner value:IndexMidCtrl.rest:tz
erase 1
typeslow 0.042
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint IndexMidParent
key enter
hold 4
tap noodles fold:IndexMidParent.inputs 10
hold 4
wire noodles out:IndexMidParent.rigExec:sources drop:IndexMidCtrl 30
hold 6
expect tool noodles IndexMidParent.rigExec:sources>IndexMidCtrl.(prim)
expect tool noodles seen:IndexMidParent.rigExec:sources>IndexMidCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Middle
key enter
hold 4
tap noodles caret:Index_Middle 10
hold 4
wire noodles out:IndexMidParent.rigExec:moves drop:Index_Middle 30
hold 6
expect tool noodles IndexMidParent.rigExec:moves>Index_Middle.(prim)
expect tool noodles seen:IndexMidParent.rigExec:moves>Index_Middle.(prim)
say: ^One more level for the fingertip. IndexTipCtrl, 0.026 along, its constraint, and Index_Distal.
tap noodles node:IndexMidCtrl
menuon noodles node:IndexMidCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control IndexTipCtrl
key enter
hold 4
tap noodles caret:IndexTipCtrl 10
hold 4
tap outliner value:IndexTipCtrl.rest:tz
erase 1
typeslow 0.026
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint IndexTipParent
key enter
hold 4
tap noodles fold:IndexTipParent.inputs 10
hold 4
wire noodles out:IndexTipParent.rigExec:sources drop:IndexTipCtrl 30
hold 6
expect tool noodles IndexTipParent.rigExec:sources>IndexTipCtrl.(prim)
expect tool noodles seen:IndexTipParent.rigExec:sources>IndexTipCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Index_Distal
key enter
hold 4
tap noodles caret:Index_Distal 10
hold 4
wire noodles out:IndexTipParent.rigExec:moves drop:Index_Distal 30
hold 6
expect tool noodles IndexTipParent.rigExec:moves>Index_Distal.(prim)
expect tool noodles seen:IndexTipParent.rigExec:moves>Index_Distal.(prim)
say: That's one whole finger! ^I tap WristCtrl in the breadcrumbs to climb back up to the hand.
tap noodles crumb:WristCtrl 12
hold 8
say: The other fingers work exactly the same way, just with their own numbers, so I'll speed through them. Each finger's names and numbers are in the box at the bottom, and in the written steps under the video, so pause whenever you need to. Before each one, I hold Alt and drag to slide the view up, so the new nodes get a clear spot.
hold 20
speed 4
say: ^The middle finger,
card: Middle finger, 4x speed: the same steps as the index finger, with these names and numbers | MiddleProxCtrl in WristCtrl ; rest tx 0.0095, tz 0.098 ; MiddleProxParent ; joint Middle_Proximal | MiddleMidCtrl in MiddleProxCtrl ; rest tz 0.046 ; MiddleMidParent ; joint Middle_Middle | MiddleTipCtrl in MiddleMidCtrl ; rest tz 0.03 ; MiddleTipParent ; joint Middle_Distal
caption: Alt + drag: pan
drag $PAN_FROM $PAN_TO 12 alt
hold 4
glide $FINGER_CTRL
key tab
typeslow Control MiddleProxCtrl
key enter
hold 4
tap noodles caret:MiddleProxCtrl 10
hold 4
tap outliner value:MiddleProxCtrl.rest:tx
erase 1
typeslow 0.0095
key enter
hold 3
tap outliner value:MiddleProxCtrl.rest:tz
erase 1
typeslow 0.098
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint MiddleProxParent
key enter
hold 4
tap noodles fold:MiddleProxParent.inputs 10
hold 4
wire noodles out:MiddleProxParent.rigExec:sources drop:MiddleProxCtrl 30
hold 6
expect tool noodles MiddleProxParent.rigExec:sources>MiddleProxCtrl.(prim)
expect tool noodles seen:MiddleProxParent.rigExec:sources>MiddleProxCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Proximal
key enter
hold 4
tap noodles caret:Middle_Proximal 10
hold 4
wire noodles out:MiddleProxParent.rigExec:moves drop:Middle_Proximal 30
hold 6
expect tool noodles MiddleProxParent.rigExec:moves>Middle_Proximal.(prim)
expect tool noodles seen:MiddleProxParent.rigExec:moves>Middle_Proximal.(prim)
tap noodles node:MiddleProxCtrl
menuon noodles node:MiddleProxCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control MiddleMidCtrl
key enter
hold 4
tap noodles caret:MiddleMidCtrl 10
hold 4
tap outliner value:MiddleMidCtrl.rest:tz
erase 1
typeslow 0.046
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint MiddleMidParent
key enter
hold 4
tap noodles fold:MiddleMidParent.inputs 10
hold 4
wire noodles out:MiddleMidParent.rigExec:sources drop:MiddleMidCtrl 30
hold 6
expect tool noodles MiddleMidParent.rigExec:sources>MiddleMidCtrl.(prim)
expect tool noodles seen:MiddleMidParent.rigExec:sources>MiddleMidCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Middle
key enter
hold 4
tap noodles caret:Middle_Middle 10
hold 4
wire noodles out:MiddleMidParent.rigExec:moves drop:Middle_Middle 30
hold 6
expect tool noodles MiddleMidParent.rigExec:moves>Middle_Middle.(prim)
expect tool noodles seen:MiddleMidParent.rigExec:moves>Middle_Middle.(prim)
tap noodles node:MiddleMidCtrl
menuon noodles node:MiddleMidCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control MiddleTipCtrl
key enter
hold 4
tap noodles caret:MiddleTipCtrl 10
hold 4
tap outliner value:MiddleTipCtrl.rest:tz
erase 1
typeslow 0.03
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint MiddleTipParent
key enter
hold 4
tap noodles fold:MiddleTipParent.inputs 10
hold 4
wire noodles out:MiddleTipParent.rigExec:sources drop:MiddleTipCtrl 30
hold 6
expect tool noodles MiddleTipParent.rigExec:sources>MiddleTipCtrl.(prim)
expect tool noodles seen:MiddleTipParent.rigExec:sources>MiddleTipCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Middle_Distal
key enter
hold 4
tap noodles caret:Middle_Distal 10
hold 4
wire noodles out:MiddleTipParent.rigExec:moves drop:Middle_Distal 30
hold 6
expect tool noodles MiddleTipParent.rigExec:moves>Middle_Distal.(prim)
expect tool noodles seen:MiddleTipParent.rigExec:moves>Middle_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^the ring finger,
card: Ring finger, 4x speed: the same steps as the index finger, with these names and numbers | RingProxCtrl in WristCtrl ; rest tx -0.0105, tz 0.095, ry 4 ; RingProxParent ; joint Ring_Proximal | RingMidCtrl in RingProxCtrl ; rest tz 0.043 ; RingMidParent ; joint Ring_Middle | RingTipCtrl in RingMidCtrl ; rest tz 0.028 ; RingTipParent ; joint Ring_Distal
caption: Alt + drag: pan
drag $PAN_FROM $PAN_TO 12 alt
hold 4
glide $FINGER_CTRL
key tab
typeslow Control RingProxCtrl
key enter
hold 4
tap noodles caret:RingProxCtrl 10
hold 4
tap outliner value:RingProxCtrl.rest:tx
erase 1
typeslow -0.0105
key enter
hold 3
tap outliner value:RingProxCtrl.rest:tz
erase 1
typeslow 0.095
key enter
hold 3
tap outliner value:RingProxCtrl.rest:ry
erase 1
typeslow 4
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint RingProxParent
key enter
hold 4
tap noodles fold:RingProxParent.inputs 10
hold 4
wire noodles out:RingProxParent.rigExec:sources drop:RingProxCtrl 30
hold 6
expect tool noodles RingProxParent.rigExec:sources>RingProxCtrl.(prim)
expect tool noodles seen:RingProxParent.rigExec:sources>RingProxCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Proximal
key enter
hold 4
tap noodles caret:Ring_Proximal 10
hold 4
wire noodles out:RingProxParent.rigExec:moves drop:Ring_Proximal 30
hold 6
expect tool noodles RingProxParent.rigExec:moves>Ring_Proximal.(prim)
expect tool noodles seen:RingProxParent.rigExec:moves>Ring_Proximal.(prim)
tap noodles node:RingProxCtrl
menuon noodles node:RingProxCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control RingMidCtrl
key enter
hold 4
tap noodles caret:RingMidCtrl 10
hold 4
tap outliner value:RingMidCtrl.rest:tz
erase 1
typeslow 0.043
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint RingMidParent
key enter
hold 4
tap noodles fold:RingMidParent.inputs 10
hold 4
wire noodles out:RingMidParent.rigExec:sources drop:RingMidCtrl 30
hold 6
expect tool noodles RingMidParent.rigExec:sources>RingMidCtrl.(prim)
expect tool noodles seen:RingMidParent.rigExec:sources>RingMidCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Middle
key enter
hold 4
tap noodles caret:Ring_Middle 10
hold 4
wire noodles out:RingMidParent.rigExec:moves drop:Ring_Middle 30
hold 6
expect tool noodles RingMidParent.rigExec:moves>Ring_Middle.(prim)
expect tool noodles seen:RingMidParent.rigExec:moves>Ring_Middle.(prim)
tap noodles node:RingMidCtrl
menuon noodles node:RingMidCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control RingTipCtrl
key enter
hold 4
tap noodles caret:RingTipCtrl 10
hold 4
tap outliner value:RingTipCtrl.rest:tz
erase 1
typeslow 0.028
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint RingTipParent
key enter
hold 4
tap noodles fold:RingTipParent.inputs 10
hold 4
wire noodles out:RingTipParent.rigExec:sources drop:RingTipCtrl 30
hold 6
expect tool noodles RingTipParent.rigExec:sources>RingTipCtrl.(prim)
expect tool noodles seen:RingTipParent.rigExec:sources>RingTipCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Ring_Distal
key enter
hold 4
tap noodles caret:Ring_Distal 10
hold 4
wire noodles out:RingTipParent.rigExec:moves drop:Ring_Distal 30
hold 6
expect tool noodles RingTipParent.rigExec:moves>Ring_Distal.(prim)
expect tool noodles seen:RingTipParent.rigExec:moves>Ring_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^and the pinky.
card: Pinky finger, 4x speed: the same steps as the index finger, with these names and numbers | PinkyProxCtrl in WristCtrl ; rest tx -0.0295, tz 0.087, ry 9 ; PinkyProxParent ; joint Pinky_Proximal | PinkyMidCtrl in PinkyProxCtrl ; rest tz 0.034 ; PinkyMidParent ; joint Pinky_Middle | PinkyTipCtrl in PinkyMidCtrl ; rest tz 0.021 ; PinkyTipParent ; joint Pinky_Distal
caption: Alt + drag: pan
drag $PAN_FROM $PAN_TO 12 alt
hold 4
glide $FINGER_CTRL
key tab
typeslow Control PinkyProxCtrl
key enter
hold 4
tap noodles caret:PinkyProxCtrl 10
hold 4
tap outliner value:PinkyProxCtrl.rest:tx
erase 1
typeslow -0.0295
key enter
hold 3
tap outliner value:PinkyProxCtrl.rest:tz
erase 1
typeslow 0.087
key enter
hold 3
tap outliner value:PinkyProxCtrl.rest:ry
erase 1
typeslow 9
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint PinkyProxParent
key enter
hold 4
tap noodles fold:PinkyProxParent.inputs 10
hold 4
wire noodles out:PinkyProxParent.rigExec:sources drop:PinkyProxCtrl 30
hold 6
expect tool noodles PinkyProxParent.rigExec:sources>PinkyProxCtrl.(prim)
expect tool noodles seen:PinkyProxParent.rigExec:sources>PinkyProxCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Proximal
key enter
hold 4
tap noodles caret:Pinky_Proximal 10
hold 4
wire noodles out:PinkyProxParent.rigExec:moves drop:Pinky_Proximal 30
hold 6
expect tool noodles PinkyProxParent.rigExec:moves>Pinky_Proximal.(prim)
expect tool noodles seen:PinkyProxParent.rigExec:moves>Pinky_Proximal.(prim)
tap noodles node:PinkyProxCtrl
menuon noodles node:PinkyProxCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control PinkyMidCtrl
key enter
hold 4
tap noodles caret:PinkyMidCtrl 10
hold 4
tap outliner value:PinkyMidCtrl.rest:tz
erase 1
typeslow 0.034
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint PinkyMidParent
key enter
hold 4
tap noodles fold:PinkyMidParent.inputs 10
hold 4
wire noodles out:PinkyMidParent.rigExec:sources drop:PinkyMidCtrl 30
hold 6
expect tool noodles PinkyMidParent.rigExec:sources>PinkyMidCtrl.(prim)
expect tool noodles seen:PinkyMidParent.rigExec:sources>PinkyMidCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Middle
key enter
hold 4
tap noodles caret:Pinky_Middle 10
hold 4
wire noodles out:PinkyMidParent.rigExec:moves drop:Pinky_Middle 30
hold 6
expect tool noodles PinkyMidParent.rigExec:moves>Pinky_Middle.(prim)
expect tool noodles seen:PinkyMidParent.rigExec:moves>Pinky_Middle.(prim)
tap noodles node:PinkyMidCtrl
menuon noodles node:PinkyMidCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control PinkyTipCtrl
key enter
hold 4
tap noodles caret:PinkyTipCtrl 10
hold 4
tap outliner value:PinkyTipCtrl.rest:tz
erase 1
typeslow 0.021
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint PinkyTipParent
key enter
hold 4
tap noodles fold:PinkyTipParent.inputs 10
hold 4
wire noodles out:PinkyTipParent.rigExec:sources drop:PinkyTipCtrl 30
hold 6
expect tool noodles PinkyTipParent.rigExec:sources>PinkyTipCtrl.(prim)
expect tool noodles seen:PinkyTipParent.rigExec:sources>PinkyTipCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Pinky_Distal
key enter
hold 4
tap noodles caret:Pinky_Distal 10
hold 4
wire noodles out:PinkyTipParent.rigExec:moves drop:Pinky_Distal 30
hold 6
expect tool noodles PinkyTipParent.rigExec:moves>Pinky_Distal.(prim)
expect tool noodles seen:PinkyTipParent.rigExec:moves>Pinky_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
say: ^The thumb is the same chain of three. Its base sits at an angle, so it needs all six rest values.
card: Thumb, 4x speed: the same steps as the index finger, with these names and numbers | ThumbBaseCtrl in WristCtrl ; rest tx 0.03, ty -0.006, tz 0.022, rx -26.9609, ry 26.1681, rz -72.6498 ; ThumbBaseParent ; joint Thumb_Metacarpal | ThumbMidCtrl in ThumbBaseCtrl ; rest tz 0.04 ; ThumbMidParent ; joint Thumb_Proximal | ThumbTipCtrl in ThumbMidCtrl ; rest tz 0.032 ; ThumbTipParent ; joint Thumb_Distal
caption: Alt + drag: pan
drag $PAN_FROM $PAN_TO 12 alt
hold 4
glide $FINGER_CTRL
key tab
typeslow Control ThumbBaseCtrl
key enter
hold 4
tap noodles caret:ThumbBaseCtrl 10
hold 4
tap outliner value:ThumbBaseCtrl.rest:tx
erase 1
typeslow 0.03
key enter
hold 3
tap outliner value:ThumbBaseCtrl.rest:ty
erase 1
typeslow -0.006
key enter
hold 3
tap outliner value:ThumbBaseCtrl.rest:tz
erase 1
typeslow 0.022
key enter
hold 3
tap outliner value:ThumbBaseCtrl.rest:rx
erase 1
typeslow -26.9609
key enter
hold 3
tap outliner value:ThumbBaseCtrl.rest:ry
erase 1
typeslow 26.1681
key enter
hold 3
tap outliner value:ThumbBaseCtrl.rest:rz
erase 1
typeslow -72.6498
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint ThumbBaseParent
key enter
hold 4
tap noodles fold:ThumbBaseParent.inputs 10
hold 4
wire noodles out:ThumbBaseParent.rigExec:sources drop:ThumbBaseCtrl 30
hold 6
expect tool noodles ThumbBaseParent.rigExec:sources>ThumbBaseCtrl.(prim)
expect tool noodles seen:ThumbBaseParent.rigExec:sources>ThumbBaseCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Metacarpal
key enter
hold 4
tap noodles caret:Thumb_Metacarpal 10
hold 4
wire noodles out:ThumbBaseParent.rigExec:moves drop:Thumb_Metacarpal 30
hold 6
expect tool noodles ThumbBaseParent.rigExec:moves>Thumb_Metacarpal.(prim)
expect tool noodles seen:ThumbBaseParent.rigExec:moves>Thumb_Metacarpal.(prim)
tap noodles node:ThumbBaseCtrl
menuon noodles node:ThumbBaseCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control ThumbMidCtrl
key enter
hold 4
tap noodles caret:ThumbMidCtrl 10
hold 4
tap outliner value:ThumbMidCtrl.rest:tz
erase 1
typeslow 0.04
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint ThumbMidParent
key enter
hold 4
tap noodles fold:ThumbMidParent.inputs 10
hold 4
wire noodles out:ThumbMidParent.rigExec:sources drop:ThumbMidCtrl 30
hold 6
expect tool noodles ThumbMidParent.rigExec:sources>ThumbMidCtrl.(prim)
expect tool noodles seen:ThumbMidParent.rigExec:sources>ThumbMidCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Proximal
key enter
hold 4
tap noodles caret:Thumb_Proximal 10
hold 4
wire noodles out:ThumbMidParent.rigExec:moves drop:Thumb_Proximal 30
hold 6
expect tool noodles ThumbMidParent.rigExec:moves>Thumb_Proximal.(prim)
expect tool noodles seen:ThumbMidParent.rigExec:moves>Thumb_Proximal.(prim)
tap noodles node:ThumbMidCtrl
menuon noodles node:ThumbMidCtrl
tap menu wedge:noodles.node
tap menu wedge:noodles.enter
hold 6
glide $FINGER_CTRL
key tab
typeslow Control ThumbTipCtrl
key enter
hold 4
tap noodles caret:ThumbTipCtrl 10
hold 4
tap outliner value:ThumbTipCtrl.rest:tz
erase 1
typeslow 0.032
key enter
hold 3
glide $NODE_B
key tab
typeslow ParentConstraint ThumbTipParent
key enter
hold 4
tap noodles fold:ThumbTipParent.inputs 10
hold 4
wire noodles out:ThumbTipParent.rigExec:sources drop:ThumbTipCtrl 30
hold 6
expect tool noodles ThumbTipParent.rigExec:sources>ThumbTipCtrl.(prim)
expect tool noodles seen:ThumbTipParent.rigExec:sources>ThumbTipCtrl.(prim)
glide $FINGER_JOINT
menu $FINGER_JOINT
tap menu wedge:noodles.bring
typeslow Thumb_Distal
key enter
hold 4
tap noodles caret:Thumb_Distal 10
hold 4
wire noodles out:ThumbTipParent.rigExec:moves drop:Thumb_Distal 30
hold 6
expect tool noodles ThumbTipParent.rigExec:moves>Thumb_Distal.(prim)
expect tool noodles seen:ThumbTipParent.rigExec:moves>Thumb_Distal.(prim)
tap noodles crumb:WristCtrl 12
hold 8
speed 1
card: off
hold 10
# Rings for all fifteen finger controls: around each bone, green, and in its middle.
say: That's all fifteen. Their circles start out just as big and flat as the arm's did, so they get the same treatment. ^I select IndexProxCtrl, then Shift-tap every other finger control to add it.
tap outliner row:IndexProxCtrl 12
speed 2
tap outliner row:IndexMidCtrl 6 shift
tap outliner row:IndexTipCtrl 6 shift
tap outliner row:MiddleProxCtrl 6 shift
tap outliner row:MiddleMidCtrl 6 shift
tap outliner row:MiddleTipCtrl 6 shift
tap outliner row:RingProxCtrl 6 shift
tap outliner row:RingMidCtrl 6 shift
tap outliner row:RingTipCtrl 6 shift
tap outliner row:PinkyProxCtrl 6 shift
tap outliner row:PinkyMidCtrl 6 shift
tap outliner row:PinkyTipCtrl 6 shift
tap outliner row:ThumbBaseCtrl 6 shift
tap outliner row:ThumbMidCtrl 6 shift
tap outliner row:ThumbTipCtrl 6 shift
speed 1
hold 6
say: ^Plane normal Z, so each ring wraps around its finger bone.
tap outliner value:IndexProxCtrl.guide:planeNormal
hold 8
tap outliner choice:Z 10
hold 4
expect tool outliner guide:planeNormal="Z"
say: I want the fingers to stand apart from the arm's yellow rings, so ^guide display colour gets 0.4 1 0.4, a bright green.
tap outliner value:IndexProxCtrl.guide:displayColor
erase 16
typeslow 0.4 1 0.4
key enter
hold 3
expect tool outliner guide:displayColor=(0.4,1,0.4)
say: ^Scale X and Y, 0.013, just wider than a finger.
tap outliner value:IndexProxCtrl.guide:scaleX
erase 1
typeslow 0.013
key enter
hold 3
tap outliner value:IndexProxCtrl.guide:scaleY
erase 1
typeslow 0.013
key enter
hold 3
hold 6
say: The thumb is chunkier, so ^I select its three controls on their own, and give them 0.017.
tap outliner row:ThumbBaseCtrl 10
tap outliner row:ThumbMidCtrl 6 shift
tap outliner row:ThumbTipCtrl 6 shift
hold 4
tap outliner value:ThumbBaseCtrl.guide:scaleX
erase 1
typeslow 0.017
key enter
hold 3
tap outliner value:ThumbBaseCtrl.guide:scaleY
erase 1
typeslow 0.017
key enter
hold 3
hold 6
say: Last, each ring should sit in the middle of its bone, where a finger would grab it, and clear of the glowing knuckles. The bones get shorter toward the tips, so I do one row of knuckles at a time.
say: ^The first knuckles, offset 0 0 0.02.
tap outliner row:IndexProxCtrl 10
speed 2
tap outliner row:MiddleProxCtrl 6 shift
tap outliner row:RingProxCtrl 6 shift
tap outliner row:PinkyProxCtrl 6 shift
speed 1
hold 4
tap outliner value:IndexProxCtrl.guide:offset
erase 16
typeslow 0 0 0.02
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.02)
say: ^The middle knuckles, 0.014.
tap outliner row:IndexMidCtrl 10
speed 2
tap outliner row:MiddleMidCtrl 6 shift
tap outliner row:RingMidCtrl 6 shift
tap outliner row:PinkyMidCtrl 6 shift
tap outliner row:ThumbMidCtrl 6 shift
speed 1
hold 4
tap outliner value:IndexMidCtrl.guide:offset
erase 16
typeslow 0 0 0.014
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.014)
say: ^And the fingertips, 0.011.
tap outliner row:IndexTipCtrl 10
speed 2
tap outliner row:MiddleTipCtrl 6 shift
tap outliner row:RingTipCtrl 6 shift
tap outliner row:PinkyTipCtrl 6 shift
tap outliner row:ThumbTipCtrl 6 shift
speed 1
hold 4
tap outliner value:IndexTipCtrl.guide:offset
erase 16
typeslow 0 0 0.011
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.011)
hold 8
say: The thumb's base is its thickest bone, and half buried in the palm. ^So I select it on its own, make its ring 0.024,
tap outliner row:ThumbBaseCtrl 10
hold 4
tap outliner value:ThumbBaseCtrl.guide:scaleX
erase 8
typeslow 0.024
key enter
hold 3
tap outliner value:ThumbBaseCtrl.guide:scaleY
erase 8
typeslow 0.024
key enter
hold 3
say: ^and slide it out to 0 0 0.034, where the palm doesn't cover it.
tap outliner value:ThumbBaseCtrl.guide:offset
erase 16
typeslow 0 0 0.034
key enter
hold 3
expect tool outliner guide:offset=(0,0,0.034)
hold 8
# A fist: the four fingers curl about their own x.
say: Now let's try a fist. The thumb bends its own way, so ^I select just the twelve finger controls, and leave the thumb out.
tap outliner row:IndexProxCtrl 10
speed 2
tap outliner row:IndexMidCtrl 6 shift
tap outliner row:IndexTipCtrl 6 shift
tap outliner row:MiddleProxCtrl 6 shift
tap outliner row:MiddleMidCtrl 6 shift
tap outliner row:MiddleTipCtrl 6 shift
tap outliner row:RingProxCtrl 6 shift
tap outliner row:RingMidCtrl 6 shift
tap outliner row:RingTipCtrl 6 shift
tap outliner row:PinkyProxCtrl 6 shift
tap outliner row:PinkyMidCtrl 6 shift
tap outliner row:PinkyTipCtrl 6 shift
speed 1
hold 6
say: ^Avars rx is a knuckle's curl. 40 on all twelve at once.
tap outliner value:IndexProxCtrl.avars:rx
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
say: Look at that, a proper fist! Every knuckle curls, each fingertip follows the knuckle before it, and every bone keeps its little green ring wrapped around it.
hold 40
say: ^Undo opens the hand again.
tap view undo 14
hold 16
say: ^Then I Alt-drag down a little, to look down along the open fingers.
glide $VIEW_EMPTY 10
caption: Alt + drag: orbit
dragby $VIEW_EMPTY 0 0.1055 30 alt
hold 10
say: With a ring in the middle of each bone, I can tell at a glance which one curls which knuckle. Next up is the part I was most curious about: the cords.
hold 40
