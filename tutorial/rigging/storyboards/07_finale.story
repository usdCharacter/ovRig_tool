title: Lesson 7: The cyborg arm in motion
summary: The finished rig at work: a short move keyed on the shoulder, the elbow, the wrist and the fingers, played from two angles while the round cords swing and settle on their strips.
# Lesson 6 left the app in Rig: Rig with nothing selected, Subsets, Wrap
# and Touch groups closed and the strips hidden. Setup, not recorded: key the move in
# the graph. Keys go in by time, so the value a field shows before
# typing is the last key's, held. ElbowCtrl's avars ry has keys from
# lesson 5 (1, 30 and 60), so it keys without its Set Type; tapping
# that would switch it back to the default.
wait 4
key home
hold 4
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.rig.graph
hold 10
select WristCtrl
wait 2
select IndexTipCtrl
wait 2
select MiddleTipCtrl
wait 2
select RingTipCtrl
wait 2
select PinkyTipCtrl
wait 2
tap outliner row:ShoulderCtrl 8
tap outliner settype:ShoulderCtrl.avars:ry 8
hold 6
tap outliner value:ShoulderCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
tap outliner row:WristCtrl 8
tap outliner settype:WristCtrl.avars:rx 8
hold 6
tap outliner value:WristCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
tap outliner row:IndexProxCtrl 8
tap outliner row:IndexMidCtrl 4 shift
tap outliner row:IndexTipCtrl 4 shift
tap outliner row:MiddleProxCtrl 4 shift
tap outliner row:MiddleMidCtrl 4 shift
tap outliner row:MiddleTipCtrl 4 shift
tap outliner row:RingProxCtrl 4 shift
tap outliner row:RingMidCtrl 4 shift
tap outliner row:RingTipCtrl 4 shift
tap outliner row:PinkyProxCtrl 4 shift
tap outliner row:PinkyMidCtrl 4 shift
tap outliner row:PinkyTipCtrl 4 shift
tap outliner settype:IndexProxCtrl.avars:rx 8
hold 6
tap outliner value:IndexProxCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
step 29
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 2
typeslow -25
key enter
hold 3
step 10
tap outliner row:ShoulderCtrl 8
tap outliner value:ShoulderCtrl.avars:ry
erase 2
typeslow 30
key enter
hold 3
step 10
tap outliner row:IndexProxCtrl 8
tap outliner row:IndexMidCtrl 4 shift
tap outliner row:IndexTipCtrl 4 shift
tap outliner row:MiddleProxCtrl 4 shift
tap outliner row:MiddleMidCtrl 4 shift
tap outliner row:MiddleTipCtrl 4 shift
tap outliner row:RingProxCtrl 4 shift
tap outliner row:RingMidCtrl 4 shift
tap outliner row:RingTipCtrl 4 shift
tap outliner row:PinkyProxCtrl 4 shift
tap outliner row:PinkyMidCtrl 4 shift
tap outliner row:PinkyTipCtrl 4 shift
tap outliner value:IndexProxCtrl.avars:rx
erase 2
typeslow 0
key enter
hold 3
step 10
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 4
typeslow 20
key enter
hold 3
step 10
tap outliner row:IndexProxCtrl 8
tap outliner row:IndexMidCtrl 4 shift
tap outliner row:IndexTipCtrl 4 shift
tap outliner row:MiddleProxCtrl 4 shift
tap outliner row:MiddleMidCtrl 4 shift
tap outliner row:MiddleTipCtrl 4 shift
tap outliner row:RingProxCtrl 4 shift
tap outliner row:RingMidCtrl 4 shift
tap outliner row:RingTipCtrl 4 shift
tap outliner row:PinkyProxCtrl 4 shift
tap outliner row:PinkyMidCtrl 4 shift
tap outliner row:PinkyTipCtrl 4 shift
tap outliner value:IndexProxCtrl.avars:rx
erase 2
typeslow 45
key enter
hold 3
step 20
tap outliner row:ShoulderCtrl 8
tap outliner value:ShoulderCtrl.avars:ry
erase 3
typeslow 10
key enter
hold 3
tap outliner row:ElbowCtrl 8
tap outliner value:ElbowCtrl.avars:ry
erase 2
typeslow 45
key enter
hold 3
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 3
typeslow -20
key enter
hold 3
step 10
tap outliner row:IndexProxCtrl 8
tap outliner row:IndexMidCtrl 4 shift
tap outliner row:IndexTipCtrl 4 shift
tap outliner row:MiddleProxCtrl 4 shift
tap outliner row:MiddleMidCtrl 4 shift
tap outliner row:MiddleTipCtrl 4 shift
tap outliner row:RingProxCtrl 4 shift
tap outliner row:RingMidCtrl 4 shift
tap outliner row:RingTipCtrl 4 shift
tap outliner row:PinkyProxCtrl 4 shift
tap outliner row:PinkyMidCtrl 4 shift
tap outliner row:PinkyTipCtrl 4 shift
tap outliner value:IndexProxCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
step 20
tap outliner row:ShoulderCtrl 8
tap outliner value:ShoulderCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
tap outliner row:ElbowCtrl 8
tap outliner value:ElbowCtrl.avars:ry
erase 3
typeslow 0
key enter
hold 3
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 4
typeslow 0
key enter
hold 3
key home
step 39
expect value ShoulderCtrl avars:ry 30 0.01
step 30
expect value MiddleProxCtrl avars:rx 45 0.01
step 20
expect value ElbowCtrl avars:ry 45 0.01
key home
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f quiet
wait 10
rec on
hold 8
say: Welcome to the last lesson! My rig is done, so let's put it to work.
hold 12
say: I keyed a short move on the shoulder, the elbow, the wrist and the fingers, the same way I keyed the elbow in the cloth lesson.
hold 20
say: ^Here it is. Watch the cords.
key home
hold 4
play 119
hold 15
say: ^The arm reaches up, the hand flicks, and the fingers curl and open.
key home
hold 4
play 119
hold 30
say: ^Let's swing round for another angle. Hold Alt and drag.
dragby $VIEW_EMPTY 0.10 0.03 40 alt
hold 8
say: ^From here, watch each cord swing, trail behind, and settle.
key home
hold 4
play 119
hold 15
say: ^Every end stays plugged in the whole way through.
key home
hold 4
play 119
hold 20
say: And that's my cyborg arm, fully rigged in ovRig: controls for the arm and every finger, subsets for the cord ends, matrix movers to carry them, cloth to swing the strips, a wrap so the round cords ride along, and touch groups so an animator can just grab the arm. Not bad for a beginner! Thanks for learning along with me.
hold 40
