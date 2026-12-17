title: Lesson 4: Practice exercise
summary: Open the jump shot and work in three passes: block the cube's hops with a pose every 6 frames, squashing and stretching it with the scale tool, retime the keys on the timeline, then add stretch keys at take-off and before landing.
run: exercise
view: -3 0 -4 17 2 4
range: 0 110
cube: 0 0
# Setup, not recorded: this lesson is its own run of the app, on CubeJumpShot.usda.
wait 40
rec on
hold 10
say: Alright, time to put it all together! Try following along as you watch. The cube's going to do two hops, a slide, and two jumps where it turns to look around.
hold 25
say: We'll work in three passes: first we block out the poses, then we fix the timing, then we polish. ^Turn to the front view,
orbitfront
hold 6
key f
hold 6
say: and ^click the cube to select it.
clickcube
hold 8
say: When the cube tilts, we want it to stretch along its own up, not the world's. So ^press L to switch the gizmo from World to Object.
key l
hold 12
caption: Pass 1: blocking
say: Pass one is blocking. We'll make a pose every 6 frames, starting on frame 0. ^Press S to key the cube right where it stands.
key s
hold 12
say: ^Frame 6 is the crouch before the jump.
frame 6
hold 5
say: ^Press R for the scale tool.
key r
hold 5
say: ^Drag the red handle out to make it wider, and the green handle down to make it shorter. Wider and shorter keeps its volume, so it reads as a squash.
scaleto 1.25 0.65
hold 5
say: ^Key it.
key s
hold 10
say: ^Frame 12, the cube's in the air.
frame 12
hold 5
say: ^Press W and move it up and forward.
key w
moveto 2.5 2.5
hold 5
say: ^Press E and drag the blue ring to lean it forward.
key e
turn -25
hold 5
say: Then ^press R, pull it thinner, and stretch it up.
key r
scaleto 0.85 1.35
hold 5
say: ^Key it.
key s
hold 10
say: On ^frame 18 it's coming back down. Move it forward and down, and lean it back so its feet land first. Key it.
frame 18
hold 5
key w
moveto 4.3 1.2
key e
turn 40
hold 5
key s
hold 10
say: ^Frame 24 is the landing. Put it on the ground, stand it up straight, and squash it flat like jelly. Key it.
frame 24
hold 5
key w
moveto 5 0
key e
turn -15
key r
scaleto 1.3 0.6
hold 5
key s
hold 10
say: The second hop is the same again. ^Frame 30: up, forward and stretched. Key it.
frame 30
hold 5
key w
moveto 7.5 2.5
key e
turn -25
key r
scaleto 0.8 1.4
key s
hold 8
say: ^Frame 36: coming down and leaning back. Key it.
frame 36
hold 5
key w
moveto 9.3 1.2
key e
turn 40
key r
scaleto 0.8 1.45
key s
hold 8
say: ^Frame 42: landed and squashed. Key it.
frame 42
hold 5
key w
moveto 10 0
key e
turn -15
key r
scaleto 1.35 0.55
key s
hold 10
say: On ^frame 48 it slides a little further and springs back to its normal size. Drag both scale handles back until the readout says about 1, and key it.
frame 48
hold 5
key w
moveto 10.5 0
key r
scaleto 1 1
hold 5
key s
hold 10
say: Frame 54 is a pause, so it's the same pose. ^Hold Shift and middle-drag the key on 48 over to 54 to copy it.
slidekey 48 54 copy
hold 12
say: Now the third jump. On ^frame 60 it crouches. Key it.
frame 60
hold 5
scaleto 1.25 0.65
key s
hold 8
say: On ^frame 66 it jumps up and moves forward.
frame 66
hold 5
key w
moveto 11.2 2
say: To turn it so it looks around, ^press E and drag sideways inside the ball, away from the rings. That's the trackball, and it turns the cube around the vertical.
key e
spin 35
hold 5
say: Then ^stretch it, and key it.
key r
scaleto 0.85 1.35
key s
hold 10
say: On ^frame 72 it lands, turned a little further. Turned this far, its scale handles line up on screen, so press L once to switch the gizmo to Parent, squash it, then press L twice to get back to Object. Key it.
frame 72
hold 5
key w
moveto 11.8 0
key e
spin 15
key r
scaleto 1.3 0.6
key s
hold 8
say: On ^frame 78 it springs back to normal size, with the same L trick. Key it.
frame 78
hold 5
scaleto 1 1
key s
hold 8
say: Frame 84 holds that pose, so ^copy 78 to 84.
slidekey 78 84 copy
hold 10
say: The last jump turns it back the other way. ^Crouch on 90, again with the L trick, and key it.
frame 90
hold 5
scaleto 1.25 0.65
key s
hold 8
say: ^Up, turned and stretched on 96. Key it.
frame 96
hold 5
key w
moveto 12.6 2
key e
spin -60
key r
scaleto 0.85 1.35
key s
hold 8
say: ^Land and squash on 102. Key it.
frame 102
hold 5
key w
moveto 13.2 0
key e
spin -20
key r
scaleto 1.3 0.6
key s
hold 8
say: And ^spring back on 108. Key it.
frame 108
hold 5
scaleto 1 1
key s
hold 10
say: ^Back to the start, and let's play the blocking.
key home
hold 5
play 108
hold 15
caption: Pass 2: timing
say: Pass two is timing. Right now everything moves at the same even pace. We want it done by frame 100, so ^drag the end of the range in to 100.
rangeend 100
hold 12
say: Now we slide keys to new frames with the middle mouse button, so the jumps get quicker and the pauses get longer. First jump: ^12 goes to 14, 6 goes to 10, and 18 goes to 17.
slidekey 12 14
hold 3
slidekey 6 10
hold 3
slidekey 18 17
hold 8
say: Then work along to the right: ^24 to 19, 30 to 22, 36 to 25, 42 to 28, and 48 to 32.
slidekey 24 19
hold 3
slidekey 30 22
hold 3
slidekey 36 25
hold 3
slidekey 42 28
hold 3
slidekey 48 32
hold 3
say: The pause key on ^54 goes to 38, so the cube waits a bit longer.
slidekey 54 38
hold 8
say: The third jump: ^60 to 41, 66 to 47, 72 to 51, and 78 to 55.
slidekey 60 41
hold 3
slidekey 66 47
hold 3
slidekey 72 51
hold 3
slidekey 78 55
hold 3
say: And its pause key on ^84 goes to 64.
slidekey 84 64
hold 8
say: The last jump: ^90 to 67, 96 to 72, 102 to 76, and 108 to 82.
slidekey 90 67
hold 3
slidekey 96 72
hold 3
slidekey 102 76
hold 3
slidekey 108 82
hold 8
say: Let's give it a moment of stillness first. ^Shift middle-drag the key on 0 to 8, so nothing moves until frame 8.
slidekey 0 8 copy
hold 8
say: Now ^play it. Already way better, right?
key home
hold 5
play 99
hold 15
caption: Pass 3: polish
say: Pass three is polish. Let's add a stretch right as the cube leaves the ground. ^Copy the crouch key on 10 to 11.
slidekey 10 11 copy
hold 5
say: ^Go to frame 11, stretch the cube thinner and taller, and key it.
frame 11
cubeat 0 0 0 0 1.25 0.65
hold 5
scaleto 0.9 1.25
hold 5
key s
hold 10
say: Same for the next take-off: ^copy 19 to 20, stretch it, and key it.
slidekey 19 20 copy
frame 20
cubeat 5 0 0 0 1.3 0.6
scaleto 0.9 1.25
key s
hold 8
say: Then ^41 to 43.
slidekey 41 43 copy
frame 43
cubeat 10.5 0 0 0 1.25 0.65
scaleto 0.9 1.25
key s
hold 8
say: And ^67 to 69, with the L trick, since it's turned.
slidekey 67 69 copy
frame 69
cubeat 11.8 0 0 50 1.25 0.65
scaleto 0.9 1.25
key s
hold 10
say: The cube also needs a stretch just before it lands. ^Copy the landing key on 51 to 49.
slidekey 51 49 copy
say: On ^frame 49, lift it back up a little, stretch it with the L trick, and key it.
frame 49
cubeat 11.8 0 0 50 1.3 0.6
hold 5
key w
moveto 11.6 0.8
key r
scaleto 0.85 1.35
hold 5
key s
hold 8
say: Same for the last landing: ^copy 76 to 74, lift it, stretch it, and key it.
slidekey 76 74 copy
frame 74
cubeat 13.2 0 0 -30 1.3 0.6
key w
moveto 13 0.8
key r
scaleto 0.85 1.35
key s
hold 10
say: Last thing: let's make the squash on the second landing come a frame sooner. ^Slide the key on 28 to 27.
slidekey 28 27
hold 12
say: ^Press G to see your work as curves,
key g
hold 5
say: and ^A to frame them all. The scale curves dip at every crouch and landing, and peak at every take-off.
key a
hold 40
say: ^Press G again to close it.
key g
hold 8
say: ^Press Home, and let's play the finished jump.
key home
hold 5
play 99
hold 15
say: And that's it! Keyframes, the timeline, the graph editor, and squash and stretch. You just animated a whole little jump sequence. Thanks for watching, and have fun animating!
hold 30
