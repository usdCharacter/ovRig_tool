title: Lesson 6: Touch Pose
summary: Give every control a touch group, the parts of the arm that pick it, in the rig layer: open Touch groups from a part's menu, tap parts in, fill a group with the parts its control moves, fix a part put in the wrong group, then in Animate pick and turn the shoulder and the elbow by tapping the arm itself.
# Lesson 5 left the app in Rig: Rig at the end of a play, with Subsets
# and Wrap closed and the strips hidden. Setup, not recorded: frame 1,
# nothing selected, everything framed.
wait 4
key home
hold 4
glide $VIEW_EMPTY
click $VIEW_EMPTY
key f quiet
wait 10
rec on
hold 8
say: So far I've picked controls from the outliner, or by their little circles. But when I'm animating, I'd much rather just grab the arm itself. That's what Touch Pose is for: tap a part, and you get the control that moves it.
hold 15
say: First, I have to tell ovRig which parts pick which control. Those are called touch groups. They're part of the rig every shot should get, ^so my edits go to the rig layer, CyborgArm_rig.
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_rig.usda 10
hold 6
expect tool layer_stack target=CyborgArm_rig.usda picker=none
say: ^Now I right-click the shoulder's armour plate,
menuon world -0.032,-0.064,1.018 14 as:the_shoulder's_armour_plate
hold 10
say: ^and pick Touch groups.
tap menu row:Touch_groups 10
hold 8
expect tool touch_groups open=yes
say: The panel lists one group for every control in the rig, and they're all empty for now. ^I pick ShoulderCtrl,
tap touch_groups row:ShoulderCtrl 12
hold 6
expect tool touch_groups current=ShoulderCtrl
say: ^then tap parts of the arm to put them in its group. The armour plate,
tap world -0.032,-0.064,1.018 12 as:the_shoulder's_armour_plate
hold 8
say: ^and the plate on the front of the upper arm. Each one lights up as it goes in.
tap world -0.172,-0.063,1.021 10 as:the_upper_arm's_front_plate
hold 10
expect tool touch_groups current=ShoulderCtrl parts=2
say: Tapping every single part would take forever, though. ^Add the parts it moves does it for me. It follows the constraint I wired up in the first lesson, and takes every part that turns with the shoulder, but not the forearm, since the elbow handles that.
tap touch_groups moves 12
hold 20
expect tool touch_groups current=ShoulderCtrl parts=17
say: There's the whole upper arm, seventeen parts. ^Next, ElbowCtrl,
tap touch_groups row:ElbowCtrl 12
hold 4
say: ^and the same button gives it the forearm.
tap touch_groups moves 12
hold 15
expect tool touch_groups current=ElbowCtrl parts=11
say: Now I want to see what happens when I get one wrong. ^With the elbow's group still picked, I tap the shoulder plate.
tap world -0.032,-0.064,1.018 12 as:the_shoulder's_armour_plate
hold 12
expect tool touch_groups current=ElbowCtrl parts=12
say: It moves over to the elbow's group, and the panel tells me it picks ElbowCtrl now, not ShoulderCtrl. So a part only ever picks one control. ^Tap it again, and it's out of the group altogether.
tap world -0.032,-0.064,1.018 8 as:the_shoulder's_armour_plate
hold 12
expect tool touch_groups current=ElbowCtrl parts=11
say: ^To put it back, I pick ShoulderCtrl, ^and tap the plate once more.
tap touch_groups row:ShoulderCtrl 12
hold 4
tap world -0.032,-0.064,1.018 12 as:the_shoulder's_armour_plate
hold 12
expect tool touch_groups current=ShoulderCtrl parts=17
say: The wrist and the fingers have lots of small parts, so ^Every control gives each of the other controls the parts it moves, all in one go.
tap touch_groups every 12
hold 15
expect tool touch_groups groups=18 total=62
say: That's eighteen groups, one for every control. ^Picking WristCtrl in the list lights up its parts, so I can check what a group holds. Yep, that's the hand.
tap touch_groups row:WristCtrl 12
hold 20
expect tool touch_groups current=WristCtrl parts=8
say: Each of these changes is a single step I can undo, like everything else. ^That's the setup done, so I close the panel.
tap touch_groups close 10
hold 6
expect tool touch_groups open=none
say: Now for the fun part: posing by touch. A pose is for a shot, not for the rig, ^so edits go to the work file,
tap layer_stack badge 12
hold 6
expect tool layer_stack picker=open
tap layer_stack pick:CyborgArm_work.usda 10
hold 6
expect tool layer_stack target=CyborgArm_work.usda picker=none
say: ^and Touch Pose lives in the Animate workspace, so I switch over.
glide $VIEW_EMPTY
menu $VIEW_EMPTY
tap menu wedge:workspace
tap menu wedge:workspace.animate
hold 10
say: ^When I move over the shoulder plate, the whole upper arm lights up. That's the group I just made.
step: Move the pointer over the shoulder's armour plate
glide world -0.032,-0.064,1.018 16
hold 15
say: ^One tap, and I've got ShoulderCtrl, no hunting for its circle.
tap world -0.032,-0.064,1.018 6 as:the_shoulder's_armour_plate
hold 8
expect selected ShoulderCtrl
say: Its values pop up right beside it. ^I tap ry and type 30,
tap avar value:ry 12
hold 4
typeslow 30
key enter
hold 6
expect value ShoulderCtrl avars:ry 30 0.01
say: and the whole arm swings from the shoulder. ^Undo puts it back.
hold 10
tap view undo 12
hold 10
say: ^The forearm works the same way. Over it, the forearm lights up,
step: Move the pointer over the forearm
glide world -0.423,-0.035,0.996 16
hold 12
say: ^and a tap gives me ElbowCtrl.
tap world -0.423,-0.035,0.996 6 as:the_forearm
hold 8
expect selected ElbowCtrl
say: ^Ry, 60,
tap avar value:ry 12
hold 4
typeslow 60
key enter
hold 6
expect value ElbowCtrl avars:ry 60 0.01
say: and the elbow bends. ^Undo again.
hold 10
tap view undo 12
hold 10
say: That's Touch Pose: tap the arm, get the control, and pose. Next time, I'll put the whole arm through its paces.
hold 30
rec off
# Not recorded: back to Rig: Rig, nothing selected, for the finale.
workspace rig.rig
wait 4
glide $VIEW_EMPTY
click $VIEW_EMPTY
wait 2
