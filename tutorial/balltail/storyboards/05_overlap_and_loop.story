title: Lesson 5: Overlap and a loop
summary: In the graph editor, slide the second tail piece's keys 2 frames later, the third's 4 and the tip's 6 with the Frame field, so the bend rolls down the tail, then end the playback range on frame 47 so the hop loops, and play it.
rec on
hold 8
say: Here's the secret to a tail that looks alive. A real tail doesn't bend all at once. The root moves first, and each piece follows a moment later. That's called overlap.
hold 10
say: So I'll slide each piece's keys a little later: 2 frames for the second piece, 4 for the third and 6 for the tip. ^Q puts the gizmo away, so a click just selects.
key q
hold 6
say: ^I click the second circle, so it's the only one selected,
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2+0,0.75,0 10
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
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3+0,0.65,0 10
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
tap world /Shot/BallTail/Rig/Controls/Ball/Tail1/Tail2/Tail3/Tail4+0,0.5,0 10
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
# Not recorded: the tip's second-last key is 6 frames later now.
rec off
frame 44
expect value Tail4 avars:rz 6 0.5
expect value Tail1 avars:rz 3 0.5
# The tip's avar panel would sit over the ball for the loop; the
# ball's own panel sits clear of it, as in lessons 1 to 3.
select Ball
expect selected Ball
rec on
say: Now the tip's last key is on frame 47, and by then everything is back where it started. So the hop can loop. ^I drag the end of the playback range back from 49 to 47.
rangeend 47
hold 8
expect range 1 49 1 47
say: ^Here it is, on a loop. Watch the bend roll down the tail, from the root to the tip, and the tip flick round after it.
key home
hold 4
play 46 3
say: And that's a ball with a tail, animated in ovRig. We blocked the hop, sharpened it in the graph editor, added squash and stretch, and made the tail drag and overlap. Thanks for animating along with me!
hold 40
