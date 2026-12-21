#!/usr/bin/env python3
"""Writes the five ball-with-tail storyboards into DIR:

    python tutorial/balltail/tools/write_stories.py tutorial/balltail/storyboards

The lessons type a lot of keys the same way (go to a frame, tap a value in
the avar panel, type it, Enter; or go to a frame and turn the tail on the
rotate gizmo's ring), so they are written from here rather than by hand.
Edit the narration or the keys here and run it again; the .story files it
writes are what expand.py reads.

Everything a lesson clicks is found by the app: the controls by a point in
their own frame on their guide (so the point rides along when they move),
the avar panel's rows, the gizmo's ring and the graph editor's keys,
handles and buttons by name. Each click on a control is followed by a
`select` of it by name, in case the click lands on the mesh instead.

The narrator is new to ovRig and learning it as the lessons go, as in the
rigging course. The keys and why they are what they are:

- The ball's height (Ball, avars ty) is 0 on frames 1 and 13, 3.5 on 21
  and 0 on 29. Lesson 2 makes the contacts sharp: frame 13's out handle and
  frame 29's in handle get a slope of 3.5 / 4 frames = 0.875 a frame, with
  the default third-of-the-segment length, which is the parabola a thrown
  ball follows.
- The squash control (Squash, sx and sy) crouches before take-off,
  stretches into and out of the air and squashes on the landing.
- The four tail controls (Tail1 at the root to Tail4 at the tip, each
  inside the one before) are turned together about their own roots, so
  the same rz on each curls the whole tail; +rz turns a piece's tip down.
  The swings are big in the air, where there is room, and up off the
  ground. A swing down on the ground stops at 6, the most that keeps the
  fur off the floor when all four turn together (lesson 4's playback):
  the tail slaps down on 32, bounces back up on 35, flops down on 38 and
  settles on 41.
  Lesson 5 slides Tail2's keys 2 frames later, Tail3's 4 and Tail4's 6, so
  the last key is on frame 47 and the shot loops from 47 back to 1.
"""
import math
import os
import sys

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)

CTRLS = "/Shot/BallTail/Rig/Controls"
BALL = f"{CTRLS}/Ball"
SQUASH = f"{BALL}/Squash"
TAILS = [f"{BALL}/Tail1", f"{BALL}/Tail1/Tail2", f"{BALL}/Tail1/Tail2/Tail3",
         f"{BALL}/Tail1/Tail2/Tail3/Tail4"]

# Points on each guide, in the control's own frame (make_starter.py has the
# guides' sizes). The ball's circle (radius 1.2 round the body's middle,
# 1 up) on its right; the squash diamond (0.18, 2.6 up) at its right
# corner; the tail circles at their tops, but Tail1's (radius 0.85), whose
# top is on the body, up and back at 115 degrees, clear of the body, the
# ball's circle and the fur.
BALL_PT = f"world {BALL}+1.2,1,0"
SQUASH_PT = f"world {SQUASH}+0.18,2.6,0"
T1_A = math.radians(115.0)
TAIL_PTS = [f"world {TAILS[0]}+{0.85 * math.cos(T1_A):.3f},{0.85 * math.sin(T1_A):.3f},0",
            f"world {TAILS[1]}+0,0.75,0",
            f"world {TAILS[2]}+0,0.65,0",
            f"world {TAILS[3]}+0,0.5,0"]

# The tail's keys, the same rz on all four pieces. Each turn is a drag on
# the gizmo's Z ring, the one facing the camera in the front view, centred
# on 45 degrees so it stays clear of the X and Y rings, which show edge on
# as the gizmo's vertical and horizontal lines.
TAIL_KEYS = [(1, 3), (9, -12), (13, 5), (16, 24), (21, 0), (25, -20), (29, -26),
             (32, 6), (35, -22), (38, 6), (41, 3)]
# Lesson 5: each piece's keys this many frames after Tail1's.
OFFSETS = [("Tail2", 1, 2), ("Tail3", 2, 4), ("Tail4", 3, 6)]
LOOP_END = 47
LAST = 49


class Story:
    def __init__(self):
        self.lines = []

    def add(self, *lines):
        self.lines.extend(lines)

    def say(self, text):
        self.lines.append(f"say: {text}")

    def pick(self, point, name, shift=False, frames=10, picked=None):
        """Clicks a control's guide. The check says what the click picked
        (a miss shows as a failure); the select after a plain click makes
        sure of it for the rest of the run. PICKED is the selection a
        shift-click should leave, in order."""
        self.add(f"tap {point} {frames}" + (" shift" if shift else ""))
        self.add("expect selected " + " ".join(picked or [name]))
        if not shift:
            self.add(f"select {name}")
        self.add("hold 4")

    def frame(self, n):
        self.add(f"frame {n}", "hold 3")

    def hud(self, prim, channel, value):
        """Types VALUE into the avar panel's CHANNEL row: a key on this frame."""
        self.add(f"tap avar value:{channel} 10", f"typeslow {value}", "key enter", "hold 3",
                 f"expect value {prim} avars:{channel} {value} 0.001")

    def turn(self, degrees, value):
        """Drags round the gizmo's Z ring by DEGREES; the tail reads VALUE after."""
        a0, a1 = 45.0 - degrees / 2.0, 45.0 + degrees / 2.0
        # A turn of a few degrees is only a few pixels round the ring, under
        # the tap slop: it swings out 10 degrees past its end and back.
        via = ""
        if abs(degrees) < 8.0:
            via = f" via ring:{a1 + math.copysign(10.0, degrees):g}"
        self.add(f"wire gizmo ring:{a0:g} ring:{a1:g} 18{via}", "hold 4",
                 f"expect value Tail1 avars:rz {value} 0.5",
                 f"expect value Tail4 avars:rz {value} 0.5")

    def write(self, name):
        with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
            f.write("\n".join(self.lines) + "\n")


# ---------------------------------------------------------------- lesson 1
s = Story()
s.add("title: Lesson 1: Block out the hop",
      "summary: Turn to a front view, select the ball's control and key its height in the avar panel: on the ground on frames 1 and 13, 3.5 up on frame 21 and back down on 29, then play the hop.",
      "run: balltail",
      f"range: 1 {LAST}",
      "# The app opens in the Animate workspace on a scratch copy of starter/BallTailShot.usda.",
      "# Setup, not recorded: let the shot load.",
      "wait 40",
      "rec on",
      "hold 10")
s.say("Hey! Today I'm animating a ball with a big fluffy tail in ovRig. I'm still pretty new to ovRig, so I'm learning it as I go. By the end, this ball will crouch, hop and land, and its tail will whip along behind it.")
s.add("hold 20")
s.say("First, a straight front view. ^I hold Alt and drag to turn the camera,")
s.add("orbitfront", "hold 4")
s.say("^press F to frame the whole scene,")
s.add("key f", "hold 4")
s.say("^and scroll in a little.")
s.add("scroll 0.5 0.4 4", "hold 10")
s.say("The ball has three kinds of handles. ^The big circle around it moves the whole ball,")
s.add(f"glide {BALL_PT} 16", "hold 6")
s.say("^the little diamond on top squashes and stretches it,")
s.add(f"glide {SQUASH_PT} 16", "hold 6")
s.say("^and the four circles along the tail bend it, one piece each.")
s.add(f"glide {TAIL_PTS[0]} 14", f"glide {TAIL_PTS[1]} 8", f"glide {TAIL_PTS[2]} 8",
      f"glide {TAIL_PTS[3]} 8", "hold 8")
s.say("Let's start with the hop. ^I click the big circle to select the ball.")
s.pick(BALL_PT, "Ball")
s.add("hold 4")
s.say("These rows next to it are its avars, the values an animator keys. ^ty is the ball's height.")
s.add("glide avar row:ty 14", "hold 10")
s.say("The plan: it sits still, takes off on frame 13, is at the top on frame 21 and lands on frame 29. ^So I go to frame 21,")
s.frame(21)
s.say("^tap ty's value, type 3.5 and press Enter.")
s.hud("Ball", "ty", "3.5")
s.add("hold 6")
s.say("Typing a value sets a key right there, on the current frame. Now the ground. ^Frame 1, ty 0,")
s.frame(1)
s.hud("Ball", "ty", "0")
s.say("^frame 13, 0 again, so it waits on the ground until then,")
s.frame(13)
s.hud("Ball", "ty", "0")
s.say("^and frame 29, back down to 0.")
s.frame(29)
s.hud("Ball", "ty", "0")
s.add("hold 8")
s.say("Let's watch it. ^Home goes to the start, and play.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("It hops, but it floats. It drifts up off the ground, and it slows down before it lands, like it's on the moon. Let's fix that next.")
s.add("hold 40")
s.write("01_block_the_hop.story")

# ---------------------------------------------------------------- lesson 2
s = Story()
s.add("title: Lesson 2: Sharp contacts in the graph editor",
      "summary: Open the graph editor on the ball's height, make the keys on frames 13 and 29 flat, break their handles and turn the side that faces the hop steeply up, so the ball leaves and hits the ground at full speed, then play.",
      "# Lesson 1 left the ball selected.",
      "rec on",
      "hold 8")
s.say("Welcome back! My hop floats, and the place to fix that is the graph editor. ^With the ball selected, I press G to open it,")
s.add("key g", "hold 6")
s.say("^and A to fit every curve in view.")
s.add("key a", "hold 10")
s.say("This curve is the ball's height over time, and the bump is the hop. ^Look at frame 13, where it takes off. The curve leaves the ground gently, so the ball eases into the air.")
s.add("glide graph_editor key:Ball.ty@13 16", "hold 12")
s.say("A ball that's thrown leaves the ground at full speed and slows down as it rises. ^So I click the key on frame 13,")
s.add("tap graph_editor key:Ball.ty@13 8", "hold 4")
s.say("^press Flat, so both its handles lie level and the ball sits still before it jumps,")
s.add("tap graph_editor bar:flat 12", "hold 6")
s.say("^and Break, so each handle can turn on its own.")
s.add("tap graph_editor bar:break 12", "hold 6")
s.say("^Then I drag the right handle up steeply, so the curve shoots off the ground.")
s.add("wire graph_editor out:Ball.ty@13 graph:15.667,2.333 20", "hold 10")
s.say("The landing on frame 29 is the mirror image. ^Click its key, Flat, Break,")
s.add("tap graph_editor key:Ball.ty@29 10", "hold 3",
      "tap graph_editor bar:flat 10", "hold 3",
      "tap graph_editor bar:break 10", "hold 3")
s.say("^and drag the left handle up, so it comes down fast.")
s.add("wire graph_editor in:Ball.ty@29 graph:26.333,2.333 20", "hold 10")
s.say("Now the top of the curve is round and slow, and both ends are sharp. That's gravity. ^G closes the graph editor.")
s.add("key g", "hold 6",
      "# Not recorded: halfway up and halfway down, the curve is the thrown ball's.",
      "rec off",
      "frame 17",
      "expect value Ball avars:ty 2.625 0.05",
      "frame 25",
      "expect value Ball avars:ty 2.625 0.05",
      "rec on")
s.say("^Let's play it again.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("Way better! It snaps off the ground and comes down with a smack.")
s.add("hold 30")
s.write("02_sharp_contacts.story")

# ---------------------------------------------------------------- lesson 3
SQUASH_KEYS = [
    (9, "1.2", "0.75", "First, a crouch before the jump, so we feel it push off. ^On frame 9, sx 1.2 and sy 0.75, wider and shorter."),
    (1, "1", "1", "Wider and shorter keeps about the same volume, so it looks squishy and not smaller. ^Frame 1 gets 1 and 1, so it starts out round."),
    (13, "0.85", "1.3", "^On frame 13, as it leaves the ground, it stretches up, 0.85 and 1.3."),
    (19, "1", "1", "^Frame 19, round again near the top, where it's slowest."),
    (27, "0.85", "1.25", "^Frame 27, falling fast, so it stretches,"),
    (29, "1.3", "0.65", "^frame 29, it hits the ground and squashes flat,"),
    (32, "0.92", "1.1", "^frame 32, a little bounce back,"),
    (35, "1", "1", "^and frame 35, round again."),
]
s = Story()
s.add("title: Lesson 3: Squash and stretch",
      "summary: Select the squash control and key its sx and sy in the avar panel: a crouch on frame 9, stretched at take-off on 13, round near the top on 19, stretched as it falls on 27, squashed on the landing on 29, a small rebound on 32 and round again on 35, then play.",
      "rec on",
      "hold 8")
s.say("Welcome back! The timing's good now, but the ball is stiff as a rock. A rubber ball squashes when it lands and stretches when it moves fast.")
s.add("hold 12")
s.say("That's the little diamond's job. ^I click it to select the squash control.")
s.pick(SQUASH_PT, "Squash")
s.add("hold 4")
s.say("Its avars ^sx and sy are the ball's width and height, and 1 is its normal shape.")
s.add("glide avar row:sx 12", "glide avar row:sy 8", "hold 8")
for n, (frame, sx, sy, line) in enumerate(SQUASH_KEYS):
    s.say(line)
    s.frame(frame)
    s.hud("Squash", "sx", sx)
    s.hud("Squash", "sy", sy)
    if n < 2:
        s.add("hold 6")
s.add("hold 8")
s.say("^Let's watch.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("Now it crouches, pushes off, and splats when it lands. It feels like rubber.")
s.add("hold 30")
s.write("03_squash_and_stretch.story")

# ---------------------------------------------------------------- lesson 4
TURN_LINES = {
    1: "^On frame 1 it droops a touch, 3 degrees. I drag counterclockwise on the blue ring, the one facing us, and the tail turns down.",
    9: "^Frame 9, the ball crouches down, so the tail flicks way up.",
    13: "^Frame 13, it launches, and the tail starts to lag.",
    16: "^Frame 16, it's rising fast, so the tail swings right down behind it.",
    21: "^Frame 21, at the top, the tail catches up and straightens out.",
    25: "^Frame 25, it's falling, so the tail trails up high.",
    29: "^Frame 29, it lands, and the tail is still curling up over it.",
    32: "^Frame 32, the tail slaps down,",
    35: "^frame 35, it bounces way back up,",
    38: "^frame 38, it flops down again,",
    41: "^and frame 41, it settles.",
}
s = Story()
s.add("title: Lesson 4: Make the tail drag",
      "summary: Select the four tail controls, set the rotate gizmo to turn each about its own root, and key the tail lagging behind the ball: up as it crouches, down as it launches and rises, up as it falls and lands, then a slap down, a bounce back up and a settle.",
      "rec on",
      "hold 8")
s.say("Now for my favorite part, the tail.")
s.add("hold 8")
s.say("^Right now it just sticks straight out, like a stick glued on.")
s.add("key home", "hold 4", f"play {LAST - 1} 2")
# The first control clicked leads: the avar panel sits beside it, and
# beside Tail4 it covered the gizmo's ring. Tail1, at the root, leads.
s.say("A tail is loose, so it should drag behind whatever the ball does. I want to bend all four pieces at once. ^I click the circle at the root,")
s.pick(TAIL_PTS[0], "Tail1")
s.say("^then hold Shift and click the other three, working out to the tip.")
s.pick(TAIL_PTS[1], "Tail2", shift=True, frames=8, picked=["Tail1", "Tail2"])
s.pick(TAIL_PTS[2], "Tail3", shift=True, frames=8, picked=["Tail1", "Tail2", "Tail3"])
s.pick(TAIL_PTS[3], "Tail4", shift=True, frames=8, picked=["Tail1", "Tail2", "Tail3", "Tail4"])
s.add("select Tail1 Tail2 Tail3 Tail4", "hold 6")
s.say("^E switches the gizmo to rotate.")
s.add("key e", "hold 6", "expect tool gizmo mode=rotate")
s.say("With several controls picked, the gizmo turns them all around their middle, like one stiff piece. I want each piece to bend at its own root, so the tail curls. ^Shift+P steps the pivot from Centre to Lead,")
s.add("key shift+p", "hold 8")
s.say("^and once more, to Individual.")
s.add("key shift+p", "hold 8", "expect tool gizmo mode=rotate pivot=Individual")
s.say("Now the keys. The rule is simple: the tail does the opposite of the ball, a moment later. When the ball goes down, the tail swings up, and when the ball shoots up, the tail gets left behind. And I'm not being shy with it. Big, loose swings are what make a tail feel alive.")
s.add("hold 10")
held = 0
for frame, value in TAIL_KEYS:
    s.say(TURN_LINES[frame])
    s.frame(frame)
    s.turn(value - held, value)
    held = value
    if frame == 1:
        s.add("hold 6")
s.add("hold 8")
s.say("^Let's see it.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("It's alive! But it bends all at once, like a stiff paddle. One more trick fixes that.")
s.add("hold 30")
s.write("04_tail_drag.story")

# ---------------------------------------------------------------- lesson 5
s = Story()
s.add("title: Lesson 5: Overlap and a loop",
      "summary: In the graph editor, slide the second tail piece's keys 2 frames later, the third's 4 and the tip's 6 with the Frame field, so the bend rolls down the tail, then end the playback range on frame 47 so the hop loops, and play it.",
      "rec on",
      "hold 8")
s.say("Here's the secret to a tail that looks alive. A real tail doesn't bend all at once. The root moves first, and each piece follows a moment later. That's called overlap.")
s.add("hold 10")
s.say("So I'll slide each piece's keys a little later: 2 frames for the second piece, 4 for the third and 6 for the tip. ^Q puts the gizmo away, so a click just selects.")
s.add("key q", "hold 6")
for name, index, offset in OFFSETS:
    first = TAIL_KEYS[0][0] + offset
    if index == 1:
        s.say("^I click the second circle, so it's the only one selected,")
    elif index == 2:
        s.say(f"Same again for the third piece. ^Click it, G, A, box the keys, and Frame {first}.")
    else:
        s.say(f"^And the tip, starting on frame {first}.")
    s.pick(TAIL_PTS[index], name)
    if index == 1:
        s.say("^G opens the graph editor, and A fits its curve.")
    s.add("key g", "hold 4", "key a", "hold 6")
    if index == 1:
        s.say("^I drag a box around all its keys to select them,")
    s.add("wire graph_editor plot:0.01,0.03 plot:0.99,0.97 20", "hold 4")
    if index == 1:
        s.say("^then tap the Frame field. It's for the first selected key, now on frame 1.")
    s.add("tap graph_editor field:frame 10", "hold 4")
    if index == 1:
        s.say(f"^I type {first}, and Enter. All its keys move {offset} frames later, together.")
    s.add(f"typeslow {first}", "key enter", "hold 8")
    if index == 1:
        s.say("^G closes the graph editor.")
    s.add("key g", "hold 6")
s.add("# Not recorded: the tip's second-last key is 6 frames later now.",
      "rec off",
      f"frame {TAIL_KEYS[-2][0] + 6}",
      f"expect value Tail4 avars:rz {TAIL_KEYS[-2][1]} 0.5",
      f"expect value Tail1 avars:rz {TAIL_KEYS[-1][1]} 0.5",
      "# The tip's avar panel would sit over the ball for the loop; the",
      "# ball's own panel sits clear of it, as in lessons 1 to 3.",
      "select Ball",
      "expect selected Ball",
      "rec on")
s.say(f"Now the tip's last key is on frame {LOOP_END}, and by then everything is back where it started. So the hop can loop. ^I drag the end of the playback range back from {LAST} to {LOOP_END}.")
s.add(f"rangeend {LOOP_END}", "hold 8", f"expect range 1 {LAST} 1 {LOOP_END}")
s.say("^Here it is, on a loop. Watch the bend roll down the tail, from the root to the tip, and the tip flick round after it.")
s.add("key home", "hold 4", f"play {LOOP_END - 1} 3")
s.say("And that's a ball with a tail, animated in ovRig. We blocked the hop, sharpened it in the graph editor, added squash and stretch, and made the tail drag and overlap. Thanks for animating along with me!")
s.add("hold 40")
s.write("05_overlap_and_loop.story")
print("wrote 5 storyboards")
