title: Lesson 4: Make the tail drag and follow through
summary: Select the four tail controls, set the rotate gizmo to turn each about its own root, and key the tail doing what the ball did a moment before: wound up in the crouch, dragged down as the ball rises, trailing up as it falls, and on the stop it keeps going, flips over the ball's back, flops down and settles.
# Not recorded: lessons 4 and 5 key the tail with the gizmo and the
# graph editor, not the avar panel, and the panel got in the way of
# the tail: beside the ball, still selected from lesson 3, it flips
# left over the tail at the end of the skid, and beside Tail2 to Tail4
# it sits over the ball. So it is hidden for both lessons (the gizmo
# shows each turn's degrees as it is dragged), and the ball is let
# go, so the lesson opens on the whole ball and tail.
command avar.toggle
select
expect selected
rec on
hold 8
say: Now for my favorite part, the tail.
hold 8
say: ^Right now it just sticks straight out, like a stick glued on.
key home
hold 4
play 69
say: A tail is loose, so it should drag behind whatever the ball does. I want to bend all four pieces at once. ^I click the circle at the root,
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1+-0.779,0.450,0 10
expect selected Tail1
select Tail1
hold 4
say: ^then hold Shift and click the other three, working out to the tip.
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+0.515,0.857,0 8 shift
expect selected Tail1 Tail2
hold 4
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0.918,1.311,0 8 shift
expect selected Tail1 Tail2 Tail3
hold 4
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+-1.040,0.937,0 8 shift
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
say: Now the keys. The tail never leads. It's loose, so it does what the ball did a moment ago. When the ball shoots up, the tail gets left behind, and when the ball stops, the tail keeps on going. And I'm not being shy with it. Big, loose swings are what make a tail feel alive.
hold 10
say: ^On frame 1 it perks up a touch. I drag clockwise on the blue ring, the one facing us, and the tail lifts, minus 2 degrees. Counterclockwise would turn it down.
frame 1
hold 3
wire gizmo ring:46 ring:44 18 via ring:34
hold 4
expect value Tail1 avars:rz -2 0.5
expect value Tail4 avars:rz -2 0.5
hold 6
say: ^Frame 10, the ball crouches, and the tail winds up, ready to go.
frame 10
hold 3
wire gizmo ring:48 ring:42 18 via ring:32
hold 4
expect value Tail1 avars:rz -8 0.5
expect value Tail4 avars:rz -8 0.5
say: ^Frame 13, the take-off. The tail's only just starting down. It's so long that if it swung down while the ball's still on the floor, it would dig right in.
frame 13
hold 3
wire gizmo ring:42.5 ring:47.5 18 via ring:57.5
hold 4
expect value Tail1 avars:rz -3 0.5
expect value Tail4 avars:rz -3 0.5
say: ^Frame 17, the ball's shooting up, so the tail gets left behind, swinging down.
frame 17
hold 3
wire gizmo ring:37.5 ring:52.5 18
hold 4
expect value Tail1 avars:rz 12 0.5
expect value Tail4 avars:rz 12 0.5
say: ^Frame 21, at the top, it catches up and straightens out.
frame 21
hold 3
wire gizmo ring:51 ring:39 18
hold 4
expect value Tail1 avars:rz 0 0.5
expect value Tail4 avars:rz 0 0.5
say: ^Frame 25, the ball's falling, so the tail trails up high.
frame 25
hold 3
wire gizmo ring:52 ring:38 18
hold 4
expect value Tail1 avars:rz -14 0.5
expect value Tail4 avars:rz -14 0.5
say: ^Frame 29, the bounce, and it's still up there,
frame 29
hold 3
wire gizmo ring:43 ring:47 18 via ring:57
hold 4
expect value Tail1 avars:rz -10 0.5
expect value Tail4 avars:rz -10 0.5
say: ^frame 31, the ball springs up, so the tail whips down,
frame 31
hold 3
wire gizmo ring:38 ring:52 18
hold 4
expect value Tail1 avars:rz 4 0.5
expect value Tail4 avars:rz 4 0.5
say: ^frame 34, it catches up again at the top,
frame 34
hold 3
wire gizmo ring:47 ring:43 18 via ring:33
hold 4
expect value Tail1 avars:rz 0 0.5
expect value Tail4 avars:rz 0 0.5
say: ^frame 37, it trails up as the ball drops,
frame 37
hold 3
wire gizmo ring:50 ring:40 18
hold 4
expect value Tail1 avars:rz -10 0.5
expect value Tail4 avars:rz -10 0.5
say: ^and frame 39, the landing.
frame 39
hold 3
wire gizmo ring:47 ring:43 18 via ring:33
hold 4
expect value Tail1 avars:rz -14 0.5
expect value Tail4 avars:rz -14 0.5
say: Now the fun part. The ball stops, but the tail doesn't. ^Frame 41, it keeps on going, up and forward,
frame 41
hold 3
wire gizmo ring:49 ring:41 18
hold 4
expect value Tail1 avars:rz -22 0.5
expect value Tail4 avars:rz -22 0.5
say: ^frame 44, it flips right up over the ball's back,
frame 44
hold 3
wire gizmo ring:51 ring:39 18
hold 4
expect value Tail1 avars:rz -34 0.5
expect value Tail4 avars:rz -34 0.5
say: ^frame 48, it starts to fall,
frame 48
hold 3
wire gizmo ring:34 ring:56 18
hold 4
expect value Tail1 avars:rz -12 0.5
expect value Tail4 avars:rz -12 0.5
say: ^frame 51, it flops down,
frame 51
hold 3
wire gizmo ring:39 ring:51 18
hold 4
expect value Tail1 avars:rz 0 0.5
expect value Tail4 avars:rz 0 0.5
say: ^frame 55, it bounces back up a little,
frame 55
hold 3
wire gizmo ring:48 ring:42 18 via ring:32
hold 4
expect value Tail1 avars:rz -6 0.5
expect value Tail4 avars:rz -6 0.5
say: ^and frame 62, it settles.
frame 62
hold 3
wire gizmo ring:42 ring:48 18 via ring:58
hold 4
expect value Tail1 avars:rz 0 0.5
expect value Tail4 avars:rz 0 0.5
hold 8
# Not recorded: the tail is let go for the playback, so no gizmo
# sits on it, and picked up again after, for lesson 5's Q.
rec off
select
expect selected
rec on
say: ^Let's see it.
key home
hold 4
play 69
say: It's alive! It drags through the hops and flips over when the ball stops. But it bends all at once, like a stiff paddle. One more trick fixes that.
key home
play 69 4
rec off
select Tail1 Tail2 Tail3 Tail4
expect selected Tail1 Tail2 Tail3 Tail4
