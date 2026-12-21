title: Lesson 3: Squash, stretch and a lean
summary: Select the squash control and key its sx and sy in the avar panel: a crouch before take-off, stretched as it leaves and falls, squashed on each landing and round at the top of each hop. Then select the ball and key its rz, so it rocks forward and back as it skids to a stop, and play.
rec on
hold 8
say: Welcome back! The timing's good now, but the ball is stiff as a rock. A rubber ball squashes when it lands and stretches when it moves fast.
hold 12
say: That's the little diamond's job. ^I click it to select the squash control.
tap world /Shot/BallTail/Rig/Controls/Ball/Squash+0.18,2.6,0 10
expect selected Squash
select Squash
hold 4
hold 4
say: Its avars ^sx and sy are the ball's width and height, and 1 is its normal shape.
glide avar row:sx 12
glide avar row:sy 8
hold 8
say: First, a crouch before the jump, so we feel it push off. ^On frame 10, sx 1.25 and sy 0.72, wider and shorter.
frame 10
hold 3
tap avar value:sx 10
typeslow 1.25
key enter
hold 3
expect value Squash avars:sx 1.25 0.001
tap avar value:sy 10
typeslow 0.72
key enter
hold 3
expect value Squash avars:sy 0.72 0.001
hold 6
say: Wider and shorter keeps about the same volume, so it looks squishy and not smaller. ^Frame 5 gets 1 and 1, so it sits round until then.
frame 5
hold 3
tap avar value:sx 10
typeslow 1
key enter
hold 3
expect value Squash avars:sx 1 0.001
tap avar value:sy 10
typeslow 1
key enter
hold 3
expect value Squash avars:sy 1 0.001
hold 6
say: ^On frame 13 it leaves the ground, stretched tall, 0.82 and 1.3.
frame 13
hold 3
tap avar value:sx 10
typeslow 0.82
key enter
hold 3
expect value Squash avars:sx 0.82 0.001
tap avar value:sy 10
typeslow 1.3
key enter
hold 3
expect value Squash avars:sy 1.3 0.001
say: ^Frame 19, round near the top, where it's slowest.
frame 19
hold 3
tap avar value:sx 10
typeslow 1
key enter
hold 3
expect value Squash avars:sx 1 0.001
tap avar value:sy 10
typeslow 1
key enter
hold 3
expect value Squash avars:sy 1 0.001
say: ^Frame 27, falling fast, so it stretches,
frame 27
hold 3
tap avar value:sx 10
typeslow 0.85
key enter
hold 3
expect value Squash avars:sx 0.85 0.001
tap avar value:sy 10
typeslow 1.22
key enter
hold 3
expect value Squash avars:sy 1.22 0.001
say: ^frame 29, it hits and squashes flat,
frame 29
hold 3
tap avar value:sx 10
typeslow 1.3
key enter
hold 3
expect value Squash avars:sx 1.3 0.001
tap avar value:sy 10
typeslow 0.68
key enter
hold 3
expect value Squash avars:sy 0.68 0.001
say: ^frame 31, it springs off, stretched,
frame 31
hold 3
tap avar value:sx 10
typeslow 0.9
key enter
hold 3
expect value Squash avars:sx 0.9 0.001
tap avar value:sy 10
typeslow 1.15
key enter
hold 3
expect value Squash avars:sy 1.15 0.001
say: ^frame 34, round at the top of the little hop,
frame 34
hold 3
tap avar value:sx 10
typeslow 1
key enter
hold 3
expect value Squash avars:sx 1 0.001
tap avar value:sy 10
typeslow 1
key enter
hold 3
expect value Squash avars:sy 1 0.001
say: ^frame 38, stretched a little on the way down,
frame 38
hold 3
tap avar value:sx 10
typeslow 0.92
key enter
hold 3
expect value Squash avars:sx 0.92 0.001
tap avar value:sy 10
typeslow 1.08
key enter
hold 3
expect value Squash avars:sy 1.08 0.001
say: ^frame 39, a big squash on the landing,
frame 39
hold 3
tap avar value:sx 10
typeslow 1.25
key enter
hold 3
expect value Squash avars:sx 1.25 0.001
tap avar value:sy 10
typeslow 0.72
key enter
hold 3
expect value Squash avars:sy 0.72 0.001
say: ^and frame 45, round again as it stops.
frame 45
hold 3
tap avar value:sx 10
typeslow 1
key enter
hold 3
expect value Squash avars:sx 1 0.001
tap avar value:sy 10
typeslow 1
key enter
hold 3
expect value Squash avars:sy 1 0.001
hold 8
say: One more thing for the body. When something skids to a stop, its own weight tips it forward. ^I click the big circle to select the ball again.
tap world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0 10
expect selected Ball
select Ball
hold 4
say: ^Its rz tilts it around its base, and minus tips it forward, the way it's going.
glide avar row:rz 12
hold 8
say: ^Frame 39, it lands upright, 0,
frame 39
hold 3
tap avar value:rz 10
typeslow 0
key enter
hold 3
expect value Ball avars:rz 0 0.001
say: ^frame 43, it rocks forward, minus 12,
frame 43
hold 3
tap avar value:rz 10
typeslow -12
key enter
hold 3
expect value Ball avars:rz -12 0.001
say: ^frame 47, it rocks back past upright, 4,
frame 47
hold 3
tap avar value:rz 10
typeslow 4
key enter
hold 3
expect value Ball avars:rz 4 0.001
say: ^and frame 51, it settles at 0.
frame 51
hold 3
tap avar value:rz 10
typeslow 0
key enter
hold 3
expect value Ball avars:rz 0 0.001
hold 8
say: ^Let's watch.
key home
hold 4
play 69
say: Now it crouches, pushes off, splats on each landing and rocks to a stop. It feels like rubber.
hold 30
