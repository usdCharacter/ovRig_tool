title: Lesson 5: Overlap
summary: In the graph editor, slide the second tail piece's keys 2 frames later, the third's 4 and the tip's 6 with the Frame field, so every swing rolls from the root to the tip, then play the whole shot.
rec on
hold 8
say: Here's the secret to a tail that looks alive. A real tail doesn't bend all at once. The root moves first, and each piece follows a moment later, like a wave rolling down to the tip. That's called overlap.
hold 10
say: So I'll slide each piece's keys a little later: 2 frames for the second piece, 4 for the third and 6 for the tip. ^Q puts the gizmo away, so a click just selects.
key q
hold 6
say: ^I click the second circle, so it's the only one selected,
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+0.515,0.857,0 10
expect selected Tail2
select Tail2
hold 4
say: ^G opens the graph editor, and A fits its curve.
key g
hold 4
key a
hold 6
say: ^I drag a box around all its keys to select them,
wire graph_editor plot:0.01,0.03 plot:0.99,0.97 20
hold 4
say: ^then tap the Frame field. It's for the first selected key, now on frame 1.
tap graph_editor field:frame 10
hold 4
say: ^I type 3, and Enter. All its keys move 2 frames later, together.
typeslow 3
key enter
hold 8
say: ^G closes the graph editor.
key g
hold 6
say: Same again for the third piece. ^Click it, G, A, box the keys, and Frame 5.
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0.918,1.311,0 10
expect selected Tail3
select Tail3
hold 4
key g
hold 4
key a
hold 6
wire graph_editor plot:0.01,0.03 plot:0.99,0.97 20
hold 4
tap graph_editor field:frame 10
hold 4
typeslow 5
key enter
hold 8
key g
hold 6
say: ^And the tip, starting on frame 7.
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+-1.040,0.937,0 10
expect selected Tail4
select Tail4
hold 4
key g
hold 4
key a
hold 6
wire graph_editor plot:0.01,0.03 plot:0.99,0.97 20
hold 4
tap graph_editor field:frame 10
hold 4
typeslow 7
key enter
hold 8
key g
hold 6
# Not recorded: the second piece's and the tip's keys after the flop
# are 2 and 6 frames later now.
rec off
frame 57
expect value Tail2 avars:rz -6 0.5
frame 61
expect value Tail4 avars:rz -6 0.5
# The tip's avar panel would sit over the ball as it plays, and the
# ball's flips to its left at the end of the skid, over the tail.
# Tail1's root is further back, so its panel stays right of the
# ball all the way, as in lesson 4's plays.
select Tail1
expect selected Tail1
rec on
say: ^Here's the whole shot. Watch every swing roll from the root to the tip, and on the stop, the tip whip over last.
key home
hold 4
play 69 2
say: And that's a ball with a tail, animated in ovRig. We blocked the hops, sharpened them in the graph editor, added squash, stretch and a lean, made the tail drag and follow through, and rolled it with overlap. Thanks for animating along with me!
hold 40
