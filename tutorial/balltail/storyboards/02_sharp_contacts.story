title: Lesson 2: Sharp contacts in the graph editor
summary: Open the graph editor on the ball's height, make the keys on frames 13 and 29 flat, break their handles and turn the side that faces the hop steeply up, so the ball leaves and hits the ground at full speed, then play.
# Lesson 1 left the ball selected.
rec on
hold 8
say: Welcome back! My hop floats, and the place to fix that is the graph editor. ^With the ball selected, I press G to open it,
key g
hold 6
say: ^and A to fit every curve in view.
key a
hold 10
say: This curve is the ball's height over time, and the bump is the hop. ^Look at frame 13, where it takes off. The curve leaves the ground gently, so the ball eases into the air.
glide graph_editor key:Ball.ty@13 16
hold 12
say: A ball that's thrown leaves the ground at full speed and slows down as it rises. ^So I click the key on frame 13,
tap graph_editor key:Ball.ty@13 8
hold 4
say: ^press Flat, so both its handles lie level and the ball sits still before it jumps,
tap graph_editor bar:flat 12
hold 6
say: ^and Break, so each handle can turn on its own.
tap graph_editor bar:break 12
hold 6
say: ^Then I drag the right handle up steeply, so the curve shoots off the ground.
wire graph_editor out:Ball.ty@13 graph:15.667,2.333 20
hold 10
say: The landing on frame 29 is the mirror image. ^Click its key, Flat, Break,
tap graph_editor key:Ball.ty@29 10
hold 3
tap graph_editor bar:flat 10
hold 3
tap graph_editor bar:break 10
hold 3
say: ^and drag the left handle up, so it comes down fast.
wire graph_editor in:Ball.ty@29 graph:26.333,2.333 20
hold 10
say: Now the top of the curve is round and slow, and both ends are sharp. That's gravity. ^G closes the graph editor.
key g
hold 6
# Not recorded: halfway up and halfway down, the curve is the thrown ball's.
rec off
frame 17
expect value Ball avars:ty 2.625 0.05
frame 25
expect value Ball avars:ty 2.625 0.05
rec on
say: ^Let's play it again.
key home
hold 4
play 48
say: Way better! It snaps off the ground and comes down with a smack.
hold 30
