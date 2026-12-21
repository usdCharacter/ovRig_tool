title: Lesson 1: Block out the hop
summary: Turn to a front view, select the ball's control and key its height in the avar panel: on the ground on frames 1 and 13, 3.5 up on frame 21 and back down on 29, then play the hop.
run: balltail
range: 1 49
# The app opens in the Animate workspace on a scratch copy of starter/BallTailShot.usda.
# Setup, not recorded: let the shot load.
wait 40
rec on
hold 10
say: Hey! Today I'm animating a ball with a big fluffy tail in ovRig. I'm still pretty new to ovRig, so I'm learning it as I go. By the end, this ball will crouch, hop and land, and its tail will whip along behind it.
hold 20
say: First, a straight front view. ^I hold Alt and drag to turn the camera,
orbitfront
hold 4
say: ^press F to frame the whole scene,
key f
hold 4
say: ^and scroll in a little.
scroll 0.5 0.4 4
hold 10
say: The ball has three kinds of handles. ^The big circle around it moves the whole ball,
glide world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0 16
hold 6
say: ^the little diamond on top squashes and stretches it,
glide world /Shot/BallTail/Rig/Controls/Ball/Squash+0.18,2.6,0 16
hold 6
say: ^and the four circles along the tail bend it, one piece each.
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1+-0.359,0.770,0 14
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+0,0.75,0 8
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0,0.65,0 8
glide world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+0,0.5,0 8
hold 8
say: Let's start with the hop. ^I click the big circle to select the ball.
tap world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0 10
expect selected Ball
select Ball
hold 4
hold 4
say: These rows next to it are its avars, the values an animator keys. ^ty is the ball's height.
glide avar row:ty 14
hold 10
say: The plan: it sits still, takes off on frame 13, is at the top on frame 21 and lands on frame 29. ^So I go to frame 21,
frame 21
hold 3
say: ^tap ty's value, type 3.5 and press Enter.
tap avar value:ty 10
typeslow 3.5
key enter
hold 3
expect value Ball avars:ty 3.5 0.001
hold 6
say: Typing a value sets a key right there, on the current frame. Now the ground. ^Frame 1, ty 0,
frame 1
hold 3
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
say: ^frame 13, 0 again, so it waits on the ground until then,
frame 13
hold 3
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
say: ^and frame 29, back down to 0.
frame 29
hold 3
tap avar value:ty 10
typeslow 0
key enter
hold 3
expect value Ball avars:ty 0 0.001
hold 8
say: Let's watch it. ^Home goes to the start, and play.
key home
hold 4
play 48
say: It hops, but it floats. It drifts up off the ground, and it slows down before it lands, like it's on the moon. Let's fix that next.
hold 40
