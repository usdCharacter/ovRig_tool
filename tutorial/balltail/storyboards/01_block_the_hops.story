title: Lesson 1: Block out the hops
summary: Turn to a front view, select the ball's control and key where it goes in the avar panel: tx and ty for a take-off on frame 13, a big hop that lands on 29 and bounces straight into a small one, a landing on 39 and a skid to a stop on 45, then play it.
run: balltail
range: 1 70
# The app opens in the Animate workspace on a scratch copy of starter/BallTailShot.usda.
# Setup, not recorded: let the shot load.
wait 40
rec on
hold 10
say: Hey! Today I'm animating a classic: a bouncy red ball with a big, swooping tail, in ovRig. I'm still pretty new to ovRig, so I'm learning it as I go. By the end, this ball will hop across the floor and skid to a stop, and its tail will flip right over its back.
hold 20
say: First, a straight front view. ^I hold Alt and drag to turn the camera,
orbitfront
hold 4
say: ^press F to frame the whole scene,
key f
hold 4
say: ^and scroll in a touch.
scroll 0.5 0.45 2
hold 10
say: The ball has three kinds of handles. ^The big circle around it moves the whole ball,
glide world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0 16
hold 6
say: ^the little diamond on top squashes and stretches it,
glide world /Shot/BallTail/Rig/Controls/Ball/Squash+0.18,2.6,0 16
hold 6
say: ^and the four circles along the tail bend it, one piece each.
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1+-0.148,0.837,0 14
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+-0.296,0.634,0 8
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0.156,0.886,0 8
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+-0.850,0.000,0 8
hold 8
say: Let's start with the ball itself. ^I click the big circle to select it.
tap world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0 10
expect selected Ball
select Ball
hold 4
hold 4
say: These rows next to it are its avars, the values an animator keys. ^tx slides the ball sideways,
glide avar row:tx 14
hold 6
say: ^and ty is its height.
glide avar row:ty 10
hold 10
say: Here's the plan. It waits, takes off on frame 13 and lands near the middle on 29. Then it bounces straight into a smaller hop, lands on 39 and skids to a stop on 45. ^First, the take-off spot. On frame 13, I tap tx, type minus 3 and press Enter, so it starts over on the left,
frame 13
hold 3
tap avar value:tx 10
typeslow -3
key enter
hold 3
expect value Ball avars:tx -3 0.001
say: ^and ty 0, on the ground. Typing a value sets a key right there, on the current frame.
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
hold 4
say: ^Frame 21, the top of the big hop: ty 3.5.
frame 21
hold 3
tap avar value:ty 10
typeslow 3.5
key enter
hold 3
expect value Ball avars:ty 3.5 0.001
hold 4
say: ^Frame 29, it lands near the middle: tx 0.5,
frame 29
hold 3
tap avar value:tx 10
typeslow 0.5
key enter
hold 3
expect value Ball avars:tx 0.5 0.001
say: ^ty 0.
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
hold 4
say: ^Frame 34, the top of the little hop: ty 1.4.
frame 34
hold 3
tap avar value:ty 10
typeslow 1.4
key enter
hold 3
expect value Ball avars:ty 1.4 0.001
hold 4
say: ^Frame 39, it lands again: tx 2.4,
frame 39
hold 3
tap avar value:tx 10
typeslow 2.4
key enter
hold 3
expect value Ball avars:tx 2.4 0.001
say: ^ty 0.
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
hold 4
say: ^And frame 45, where it skids to a stop: tx 2.9.
frame 45
hold 3
tap avar value:tx 10
typeslow 2.9
key enter
hold 3
expect value Ball avars:tx 2.9 0.001
hold 4
hold 4
say: Let's watch. ^Home goes to the start, and play.
key home
hold 4
play 69
say: It gets there, but it's mushy. It floats off the ground, it eases into every landing like it's on the moon, and it speeds up and slows down in the air. Let's fix that next.
hold 40
