title: Lesson 7: The cyborg arm in motion
summary: The finished rig at work: key a short move on the shoulder, the wrist and the fingers, the same way as the elbow in lesson 5 (sped up, with every key in a box), then play it from two angles while the round cords swing and settle on their strips.
# Lesson 6 left the app in Rig: Rig with nothing selected, Subsets, Wrap
# and Touch groups closed and the strips hidden. Setup, not recorded:
# the graph, with every control's row open. Keys go in by time, so the
# value a field shows before typing is the last key's, held. ElbowCtrl's
# avars ry has keys from lesson 5 (1, 30 and 60), so it keys without its
# Set Type; tapping that would switch it back to the default.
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
select Index/ProxCtrl/MidCtrl/TipCtrl
wait 2
select Middle/ProxCtrl/MidCtrl/TipCtrl
wait 2
select Ring/ProxCtrl/MidCtrl/TipCtrl
wait 2
select Pinky/ProxCtrl/MidCtrl/TipCtrl
wait 2
glide $GRAPH_EMPTY
click $GRAPH_EMPTY
wait 4
rec on
hold 8
say: Welcome to the last lesson! My rig is done, so let's put it to work. I'm in the graph workspace, with the outliner open down to each finger.
step: Right-click empty space > Workspace > Rig: Graph, and open the outliner's rows down to each finger
hold 12
say: Keys for a move like this belong to a shot, not to the rig, so they go in the work file. ^The Edits notch shows that's where my edits are going already.
glide layer_stack badge 14
hold 10
expect tool layer_stack target=CyborgArm_work.usda
say: First, a short move to show it off. I key it the same way I keyed the elbow in the cloth lesson: select a control, go to a frame, and type a value. The elbow already has its bend from then. It's a lot of keys, so I'll speed this part up. Every key is in the box at the bottom, and in the written steps under the video, so pause whenever you need to.
hold 20
speed 4
card: The move, 4x speed: at frame 1, tap each Set Type so it reads key, then type 0 | Frame 1 ; ShoulderCtrl ry 0 ; WristCtrl rx 0 ; 12 finger controls rx 0 | Frame 30 ; WristCtrl rx 25 ; (ElbowCtrl ry 70, from lesson 5) | Frame 40 ; ShoulderCtrl ry 30
say: ^Frame 1: the shoulder, the wrist, and all twelve finger controls at once each get Set Type, then a zero.
key home
hold 4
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
tap outliner row:Index/ProxCtrl 8
tap outliner row:Index/ProxCtrl/MidCtrl 4 shift
tap outliner row:Index/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Middle/ProxCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Ring/ProxCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Pinky/ProxCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner settype:Index/ProxCtrl.avars:rx 8
hold 6
tap outliner value:Index/ProxCtrl.avars:rx
erase 3
typeslow 0
key enter
hold 3
say: ^At 30 the wrist dips, and at 40 the shoulder lifts.
step 29
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 2
typeslow 25
key enter
hold 3
step 10
tap outliner row:ShoulderCtrl 8
tap outliner value:ShoulderCtrl.avars:ry
erase 2
typeslow 30
key enter
hold 3
card: The move, 4x speed: Right arrow to the frame, select the control, type the value | Frame 50 ; 12 finger controls rx 0 | Frame 60 ; WristCtrl rx -20 ; (ElbowCtrl ry 0, from lesson 5) | Frame 70 ; 12 finger controls rx 45
say: ^Then the fingers open at 50, the wrist lifts at 60, and the fingers curl at 70.
step 10
tap outliner row:Index/ProxCtrl 8
tap outliner row:Index/ProxCtrl/MidCtrl 4 shift
tap outliner row:Index/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Middle/ProxCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Ring/ProxCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Pinky/ProxCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner value:Index/ProxCtrl.avars:rx
erase 2
typeslow 0
key enter
hold 3
step 10
tap outliner row:WristCtrl 8
tap outliner value:WristCtrl.avars:rx
erase 3
typeslow -20
key enter
hold 3
step 10
tap outliner row:Index/ProxCtrl 8
tap outliner row:Index/ProxCtrl/MidCtrl 4 shift
tap outliner row:Index/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Middle/ProxCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Ring/ProxCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Pinky/ProxCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner value:Index/ProxCtrl.avars:rx
erase 2
typeslow 45
key enter
hold 3
card: The move, 4x speed: Right arrow to the frame, select the control, type the value | Frame 90 ; ShoulderCtrl ry 10 ; ElbowCtrl ry 45 ; WristCtrl rx 20 | Frame 100 ; 12 finger controls rx 0 | Frame 120 ; ShoulderCtrl ry 0 ; ElbowCtrl ry 0 ; WristCtrl rx 0
say: ^At 90 the arm reaches up, at 100 the fingers open again, and at 120 everything comes back to zero.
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
erase 4
typeslow 20
key enter
hold 3
step 10
tap outliner row:Index/ProxCtrl 8
tap outliner row:Index/ProxCtrl/MidCtrl 4 shift
tap outliner row:Index/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Middle/ProxCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl 4 shift
tap outliner row:Middle/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Ring/ProxCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl 4 shift
tap outliner row:Ring/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner row:Pinky/ProxCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl 4 shift
tap outliner row:Pinky/ProxCtrl/MidCtrl/TipCtrl 4 shift
tap outliner value:Index/ProxCtrl.avars:rx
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
erase 3
typeslow 0
key enter
hold 3
hold 8
speed 1
card: off
say: ^That's every key. Back to the Rig workspace to watch it.
glide $GRAPH_EMPTY
menu $GRAPH_EMPTY
tap menu wedge:more
tap menu wedge:workspace
tap menu wedge:workspace.rig.rig
hold 10
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f quiet
hold 10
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
say: And that's my cyborg arm, fully rigged in ovRig: controls for the arm and every finger, subsets for the cord ends, matrix movers to carry them, cloth to swing the strips, a wrap so the round cords ride along, and touch groups so an animator can just grab the arm. Not bad for a beginner! Next time, I'll use it in a shot, twice: once as a right arm, and once, flipped, as a left arm.
hold 40
rec off
# Not recorded: check the keys, at frames between them.
key home
step 39
expect value ShoulderCtrl avars:ry 30 0.01
step 30
expect value Middle/ProxCtrl avars:rx 45 0.01
step 20
expect value ElbowCtrl avars:ry 45 0.01
key home
