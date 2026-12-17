title: Lesson 3: The graph editor
summary: Open the graph editor, read the cube's curves, step through the tangent types, give the cube a hard stop at the wall, and delete a key.
# Setup, not recorded: the course records in one run, so the keys from lessons 1 and 2 are still here.
select Cube
wait 5
rec on
hold 10
say: The timeline shows when your keys happen. The graph editor shows how the cube gets from one key to the next. ^Press G to open it.
key g
hold 12
say: ^Press A to frame every curve. Each curve is one of the cube's channels.
key a
hold 12
say: ^Time runs across the editor,
glide 0.12 0.80 10
glide 0.80 0.80 30
say: and the ^value runs up it.
glide 0.12 0.20 25
hold 6
say: ^Click the key where the cube's sideways curve reaches the wall, on frame 100.
click $GE_TX_KEY
hold 12
say: Tangents decide how a curve leaves and enters a key. These ^buttons set them: auto, spline, linear, flat and step.
glide gebar auto 12
hold 4
glide gebar spline 8
hold 4
glide gebar linear 8
hold 4
glide gebar flat 8
hold 4
glide gebar step 8
hold 6
say: ^Press 2, and the key turns spline; 1 makes it auto again. Watch the curve change.
key 2
hold 15
key 1
hold 15
say: Right now the cube slows down just before it touches the wall. For a hard stop, it should hit at full speed. So ^click Linear.
click $GE_LINEAR
caption: Linear
hold 12
say: See how the ^curve now runs straight into the key? The cube hits the wall and stops dead.
glide $GE_TX_KEY 18
hold 12
say: ^Press Delete to remove the selected key.
key delete
hold 15
say: And ^Control Z brings it right back.
key ctrl+z
hold 15
say: ^Right-click anywhere in here for everything else: inserting keys, buffer curves to compare before and after, and the options.
menu $GE_EMPTY
hold 30
key escape
hold 8
say: ^Press G again to close the graph editor.
key g
hold 10
say: Let's play it back, and ^watch the cube smack into that wall.
key home
hold 5
play 119
hold 20
