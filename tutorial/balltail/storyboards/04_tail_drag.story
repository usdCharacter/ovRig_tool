title: Lesson 4: Make the tail drag
summary: Select the four tail controls, set the rotate gizmo to turn each about its own root, and key the tail lagging behind the ball: up as it crouches, down as it launches and rises, up as it falls and lands, then a whip and a settle.
rec on
hold 8
say: Now for my favorite part, the tail.
hold 8
say: ^Right now it just sticks straight out, like a stick glued on.
key home
hold 4
play 48 2
say: A tail is loose, so it should drag behind whatever the ball does. I want to bend all four pieces at once. ^I click the circle at the root,
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1+-0.359,0.770,0 10
expect selected Tail1
select Tail1
hold 4
say: ^then hold Shift and click the other three, working out to the tip.
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+0,0.75,0 8 shift
expect selected Tail1 Tail2
hold 4
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0,0.65,0 8 shift
expect selected Tail1 Tail2 Tail3
hold 4
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+0,0.5,0 8 shift
expect selected Tail1 Tail2 Tail3 Tail4
hold 4
select Tail1 Tail2 Tail3 Tail4
hold 6
say: ^E switches the gizmo to rotate.
key e
hold 6
expect tool gizmo mode=rotate
say: With several controls picked, the gizmo turns them all around their middle, like one stiff piece. I want each piece to bend at its own root, so the tail curls. ^Shift+P steps the pivot from Centre to Lead,
key shift+p
hold 8
say: ^and once more, to Individual.
key shift+p
hold 8
expect tool gizmo mode=rotate pivot=Individual
say: Now the keys. The rule is simple: the tail does the opposite of the ball, a moment later. When the ball goes down, the tail swings up, and when the ball shoots up, the tail gets left behind.
hold 10
say: ^On frame 1 it droops a touch, 3 degrees. I drag counterclockwise on the blue ring, the one facing us, and the tail turns down.
frame 1
hold 3
wire gizmo ring:43.5 ring:46.5 18 via ring:56.5
hold 4
expect value Tail1 avars:rz 3 0.5
expect value Tail4 avars:rz 3 0.5
hold 6
say: ^Frame 9, the ball crouches down, so the tail flicks up.
frame 9
hold 3
wire gizmo ring:48.5 ring:41.5 18 via ring:31.5
hold 4
expect value Tail1 avars:rz -4 0.5
expect value Tail4 avars:rz -4 0.5
say: ^Frame 13, it launches, and the tail starts to lag.
frame 13
hold 3
wire gizmo ring:42 ring:48 18 via ring:58
hold 4
expect value Tail1 avars:rz 2 0.5
expect value Tail4 avars:rz 2 0.5
say: ^Frame 16, it's rising fast, so the tail hangs down behind it.
frame 16
hold 3
wire gizmo ring:39 ring:51 18
hold 4
expect value Tail1 avars:rz 14 0.5
expect value Tail4 avars:rz 14 0.5
say: ^Frame 21, at the top, the tail catches up and straightens out.
frame 21
hold 3
wire gizmo ring:52 ring:38 18
hold 4
expect value Tail1 avars:rz 0 0.5
expect value Tail4 avars:rz 0 0.5
say: ^Frame 25, it's falling, so the tail trails up.
frame 25
hold 3
wire gizmo ring:51 ring:39 18
hold 4
expect value Tail1 avars:rz -12 0.5
expect value Tail4 avars:rz -12 0.5
say: ^Frame 29, it lands, and the tail is still up there.
frame 29
hold 3
wire gizmo ring:46.5 ring:43.5 18 via ring:33.5
hold 4
expect value Tail1 avars:rz -15 0.5
expect value Tail4 avars:rz -15 0.5
say: ^Frame 32, the tail whips down past the middle,
frame 32
hold 3
wire gizmo ring:34.5 ring:55.5 18
hold 4
expect value Tail1 avars:rz 6 0.5
expect value Tail4 avars:rz 6 0.5
say: ^frame 36, it swings back up a little,
frame 36
hold 3
wire gizmo ring:50.5 ring:39.5 18
hold 4
expect value Tail1 avars:rz -5 0.5
expect value Tail4 avars:rz -5 0.5
say: ^and frame 41, it settles.
frame 41
hold 3
wire gizmo ring:41 ring:49 18
hold 4
expect value Tail1 avars:rz 3 0.5
expect value Tail4 avars:rz 3 0.5
hold 8
say: ^Let's see it.
key home
hold 4
play 48
say: It's alive! But it bends all at once, like a stiff paddle. One more trick fixes that.
hold 30
