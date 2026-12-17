title: Lesson 1: Your first keyframes
summary: Open the cube shot and turn to the front view, then select the cube, key it on frame 1, slide and turn it on frame 100, key it again, and play it back.
# Opening: the shot, the cube's control and the front view.
run: course
view: -6 0 -3 6 4 3
range: 1 250
cube: 0 0
# Setup, not recorded: let the shot load. ovRig frames the whole shot when it opens.
wait 40
rec on
hold 10
say: Hey, and welcome! Today we're making your very first animation in ovRig, and all it takes is getting this little cube to move.
hold 20
say: ^This big area is the viewport. It's where you see the shot and pose things.
glide 0.45 0.40 16
hold 6
say: And ^this strip along the bottom is the timeline.
glide ruler 125 16
hold 6
say: See the ^wire box around the cube? That's its control. Grab it, and you've got the whole cube, eyes and all.
glide cube 20
hold 8
say: To look around, hold Alt and drag. ^Let's swing round until we're looking at the cube straight from the front. Animating is way easier from here.
orbitfront
hold 10
say: If you ever get lost, just ^tap F to frame the whole shot again.
key f
hold 15

# Keyframes: recording is already on.
say: Okay, keyframes. A keyframe stores where the cube is at one moment. Give ovRig a couple, and it fills in every frame in between.
hold 25
say: First, ^click the cube's wire box to select it. Its outline lights up.
clickcube
hold 10
say: We're on frame 1. ^Press S to set a key, and it keys all nine channels at once: where the cube is, how it's turned, and how big it is.
key s
hold 6
say: See that ^little mark on the timeline? That's your key.
glide key 1 16
hold 8
say: Now ^click frame 100 on the timeline.
frame 100
hold 8
say: ^Press W for the move tool.
key w
hold 6
say: See the ^little square in the middle of the arrows? That's the cube's pivot, right at the middle of its base.
glide pivot 16
hold 6
say: ^Drag it up a bit and over toward the wall.
moveto 3 1
hold 8
say: Now ^press E to rotate.
key e
hold 6
say: ^Grab the blue ring, the one facing you, and tip the cube a quarter turn onto its side, like it just rolled there.
turn -90
hold 8
say: ^Press S to key that new pose.
key s
hold 15
say: ^Press Home to jump back to frame 1.
key home
hold 6
say: Now ^play it. Look at that! ovRig fills in every frame between your two keys.
play 99
hold 20
