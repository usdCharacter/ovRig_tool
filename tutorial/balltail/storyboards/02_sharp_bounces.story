title: Lesson 2: Sharp bounces, steady travel
summary: Open the graph editor on the ball, break the height curve's handles at the take-off, the bounce and the last landing and turn them steeply up, so the ball leaves and hits the ground at full speed, then make the sideways curve's key on frame 29 Linear so the ball crosses at a steady speed, and play.
# Lesson 1 left the ball selected.
rec on
hold 8
say: Welcome back! My hops float, and the place to fix that is the graph editor. ^With the ball selected, I press G to open it,
key g
hold 6
say: ^and A to fit every curve in view.
key a
hold 10
say: There are two curves. ^This one with the two bumps is the height, ty,
glide graph_editor key:Ball.ty@21 16
hold 6
say: ^and this one climbing across is tx, the ball sliding sideways.
glide graph_editor key:Ball.tx@39 16
hold 8
say: ^Look at frame 13, where it takes off. The height curve leaves the ground gently, so the ball eases into the air.
glide graph_editor key:Ball.ty@13 16
hold 10
say: A thrown ball leaves the ground at full speed and slows down as it rises. ^So I click the key on frame 13,
tap graph_editor key:Ball.ty@13 8
hold 4
say: ^press Break, so each handle can turn on its own,
tap graph_editor bar:break 12
hold 6
say: ^and drag the right handle up steeply, so the curve shoots off the ground.
wire graph_editor out:Ball.ty@13 graph:15.667,2.333 20
hold 10
say: Frame 29 is the bounce, so it's sharp on both sides. ^Click its key, Break,
tap graph_editor key:Ball.ty@29 10
hold 3
tap graph_editor bar:break 10
hold 3
say: ^drag the left handle up, so it comes down fast,
wire graph_editor in:Ball.ty@29 graph:26.333,2.333 20
hold 6
say: ^and the right handle up too, a bit less steep, because the next hop is smaller.
wire graph_editor out:Ball.ty@29 graph:30.667,0.933 18
hold 8
say: ^The last landing, on frame 39. Click, Break, and drag the left handle up.
tap graph_editor key:Ball.ty@39 10
hold 3
tap graph_editor bar:break 10
hold 3
wire graph_editor in:Ball.ty@39 graph:37.333,0.933 18
hold 10
say: Now the height is a row of sharp bounces with round tops. That's gravity.
hold 10
say: The sideways curve still bends, so the ball speeds up and slows down in mid air. ^I click its key on frame 29,
tap graph_editor key:Ball.tx@29 10
hold 4
say: ^and press Linear. Now it's a straight line on both sides, so the ball crosses at a steady speed, and only eases off at the end, in the skid.
tap graph_editor bar:linear 12
hold 12
say: ^G closes the graph editor.
key g
hold 6
# Not recorded: the hops are a thrown ball's, and the crossing is steady.
rec off
frame 17
expect value Ball avars:ty 2.625 0.05
frame 25
expect value Ball avars:ty 2.625 0.05
frame 32
expect value Ball avars:ty 1.176 0.05
frame 21
expect value Ball avars:tx -1.25 0.02
frame 34
expect value Ball avars:tx 1.45 0.02
rec on
say: ^Let's play it again.
key home
hold 4
play 69
say: Way better! It snaps off the ground, bounces, and skids to a stop.
hold 30
