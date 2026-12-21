title: Lesson 3: Squash and stretch
summary: Select the squash control and key its sx and sy in the avar panel: a crouch on frame 9, stretched at take-off on 13, round near the top on 19, stretched as it falls on 27, squashed on the landing on 29, a small rebound on 32 and round again on 35, then play.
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
say: First, a crouch before the jump, so we feel it push off. ^On frame 9, sx 1.2 and sy 0.75, wider and shorter.
frame 9
hold 3
tap avar value:sx 10
typeslow 1.2
key enter
hold 3
expect value Squash avars:sx 1.2 0.001
tap avar value:sy 10
typeslow 0.75
key enter
hold 3
expect value Squash avars:sy 0.75 0.001
hold 6
say: Wider and shorter keeps about the same volume, so it looks squishy and not smaller. ^Frame 1 gets 1 and 1, so it starts out round.
frame 1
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
say: ^On frame 13, as it leaves the ground, it stretches up, 0.85 and 1.3.
frame 13
hold 3
tap avar value:sx 10
typeslow 0.85
key enter
hold 3
expect value Squash avars:sx 0.85 0.001
tap avar value:sy 10
typeslow 1.3
key enter
hold 3
expect value Squash avars:sy 1.3 0.001
say: ^Frame 19, round again near the top, where it's slowest.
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
typeslow 1.25
key enter
hold 3
expect value Squash avars:sy 1.25 0.001
say: ^frame 29, it hits the ground and squashes flat,
frame 29
hold 3
tap avar value:sx 10
typeslow 1.3
key enter
hold 3
expect value Squash avars:sx 1.3 0.001
tap avar value:sy 10
typeslow 0.65
key enter
hold 3
expect value Squash avars:sy 0.65 0.001
say: ^frame 32, a little bounce back,
frame 32
hold 3
tap avar value:sx 10
typeslow 0.92
key enter
hold 3
expect value Squash avars:sx 0.92 0.001
tap avar value:sy 10
typeslow 1.1
key enter
hold 3
expect value Squash avars:sy 1.1 0.001
say: ^and frame 35, round again.
frame 35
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
say: ^Let's watch.
key home
hold 4
play 48
say: Now it crouches, pushes off, and splats when it lands. It feels like rubber.
hold 30
