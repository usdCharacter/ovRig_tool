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
rigging course. The shot: the ball waits on the left, crouches, takes off
on frame 13, lands near the middle on 29 and bounces straight into a
smaller hop, lands on 39 and skids to a stop on 45. The tail drags behind
it all the way, and when the ball stops it keeps going: it flips up over
the ball's back, flops down, bounces and settles. The keys and why they
are what they are:

- The ball's height (Ball, avars ty) is 0 on 13, 3.5 on 21, 0 on 29, 1.4
  on 34 and 0 on 39. Lesson 2 breaks the handles at the three contacts and
  turns the sides that face a hop steeply up. The big hop's handles have a
  slope of 3.5 / 4 frames = 0.875 a frame, the small one's 1.4 / 2.5 =
  0.56, each a third of its segment long: that is the parabola a thrown
  ball follows, with the same gravity in both hops.
- Its sideways place (Ball, tx) is -3 on 13, 0.5 on 29, 2.4 on 39 and 2.9
  on 45. Lesson 2 makes the key on 29 Linear, which straightens the
  segments on both sides of it, so the ball crosses at a steady speed in
  the air (a little slower in the small hop) and only eases in the skid
  from 39 to 45.
- The squash control (Squash, sx and sy) crouches before take-off,
  stretches as it leaves and falls, squashes on each landing and is round
  at the top of each hop. The ball's rz rocks it forward (minus) as it
  skids to a stop, back past upright and level again.
- The four tail controls (Tail1 at the root to Tail4 at the tip, each
  inside the one before) are turned together about their own roots, so
  the same rz on each curls the whole tail; +rz turns a piece's tip down.
  The tail does what the ball did a moment before: it winds up (up) in the
  crouch, is dragged down as the ball rises, trails up as it falls, and on
  the stop swings on up to -34, which with all four pieces turned curls it
  up over the ball's back, then flops down and settles level (0). The tail
  is long (about 2.8 ball widths) and its belly hangs nearly to the floor,
  so while the ball is on the ground it stays level or up (0 or less, as
  on frames 1, 10, 13, 29, 39 and from 51): the swing down only starts once
  the ball has left the floor (17), or the belly would go through it when
  all four turn together (lesson 4's playback). The flip stops at -34: more
  folds the fat middle in on itself. Lesson 5 slides Tail2's keys 2 frames later, Tail3's 4 and
  Tail4's 6, so every swing rolls from the root to the tip; the tip's last
  key is on frame 68 of 70.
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
# corner. The tail's circles overlap each other and the ball's, so each is
# clicked where it is at least 0.2 from every other guide and clear of the
# ball and the tail: (radius, degrees from the control's +X).
BALL_PT = f"world {BALL}+1.2,1,0"
SQUASH_PT = f"world {SQUASH}+0.18,2.6,0"
TAIL_SPOTS = [(0.9, 150), (1.0, 59), (1.6, 55), (1.4, 138)]
TAIL_PTS = [f"world {path}+{r * math.cos(math.radians(a)):.3f},{r * math.sin(math.radians(a)):.3f},0"
            for path, (r, a) in zip(TAILS, TAIL_SPOTS)]

# The ball's keys (lessons 1 and 2): its place across and its height.
BALL_TX = [(13, "-3"), (29, "0.5"), (39, "2.4"), (45, "2.9")]
BALL_TY = [(13, "0"), (21, "3.5"), (29, "0"), (34, "1.4"), (39, "0")]
# The contacts' handle ends in lesson 2, as (frame, value) on the graph: a
# third of the segment out from the key, along the parabola's slope.
BIG, SMALL = 8.0 / 3.0, 5.0 / 3.0            # a third of each half hop
OUT_13 = (13 + BIG, 0.875 * BIG)
IN_29 = (29 - BIG, 0.875 * BIG)
OUT_29 = (29 + SMALL, 0.56 * SMALL)
IN_39 = (39 - SMALL, 0.56 * SMALL)

# The tail's keys, the same rz on all four pieces. Each turn is a drag on
# the gizmo's Z ring, the one facing the camera in the front view, centred
# on 45 degrees so it stays clear of the X and Y rings, which show edge on
# as the gizmo's vertical and horizontal lines.
TAIL_KEYS = [(1, -2), (10, -8), (13, -3), (17, 12), (21, 0), (25, -14), (29, -10),
             (31, 4), (34, 0), (37, -10), (39, -14), (41, -22), (44, -34), (48, -12),
             (51, 0), (55, -6), (62, 0)]
# Lesson 5: each piece's keys this many frames after Tail1's.
OFFSETS = [("Tail2", 1, 2), ("Tail3", 2, 4), ("Tail4", 3, 6)]
LAST = 70


def graph(point):
    return f"graph:{point[0]:.3f},{point[1]:.3f}"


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
BLOCK = [
    (13, [("tx", "-3"), ("ty", "0")],
     ["Here's the plan. It waits, takes off on frame 13 and lands near the middle on 29. Then it bounces straight into a smaller hop, lands on 39 and skids to a stop on 45. ^First, the take-off spot. On frame 13, I tap tx, type minus 3 and press Enter, so it starts over on the left,",
      "^and ty 0, on the ground. Typing a value sets a key right there, on the current frame."]),
    (21, [("ty", "3.5")], ["^Frame 21, the top of the big hop: ty 3.5."]),
    (29, [("tx", "0.5"), ("ty", "0")], ["^Frame 29, it lands near the middle: tx 0.5,", "^ty 0."]),
    (34, [("ty", "1.4")], ["^Frame 34, the top of the little hop: ty 1.4."]),
    (39, [("tx", "2.4"), ("ty", "0")], ["^Frame 39, it lands again: tx 2.4,", "^ty 0."]),
    (45, [("tx", "2.9")], ["^And frame 45, where it skids to a stop: tx 2.9."]),
]
s = Story()
s.add("title: Lesson 1: Block out the hops",
      "summary: Turn to a front view, select the ball's control and key where it goes in the avar panel: tx and ty for a take-off on frame 13, a big hop that lands on 29 and bounces straight into a small one, a landing on 39 and a skid to a stop on 45, then play it.",
      "run: balltail",
      f"range: 1 {LAST}",
      "# The app opens in the Animate workspace on a scratch copy of starter/BallTailShot.usda.",
      "# Setup, not recorded: let the shot load.",
      "wait 40",
      "rec on",
      "hold 10")
s.say("Hey! Today I'm animating a classic: a bouncy red ball with a big, swooping tail, in ovRig. I'm still pretty new to ovRig, so I'm learning it as I go. By the end, this ball will hop across the floor and skid to a stop, and its tail will flip right over its back.")
s.add("hold 20")
s.say("First, a straight front view. ^I hold Alt and drag to turn the camera,")
s.add("orbitfront", "hold 4")
s.say("^press F to frame the whole scene,")
s.add("key f", "hold 4")
s.say("^and scroll in closer.")
# F frames the floor and wall, which run wide for the tail; seven notches in,
# the whole hop, the tail at rest at the take-off spot and its flip over the
# ball all stay in view.
s.add("scroll 0.5 0.45 7", "hold 10")
s.say("The ball has three kinds of handles. ^The big circle around it moves the whole ball,")
s.add(f"glide {BALL_PT} 16", "hold 6")
s.say("^the little diamond on top squashes and stretches it,")
s.add(f"glide {SQUASH_PT} 16", "hold 6")
s.say("^and the four circles along the tail bend it, one piece each.")
s.add(f"glide {TAIL_PTS[0]} 14", f"glide {TAIL_PTS[1]} 8", f"glide {TAIL_PTS[2]} 8",
      f"glide {TAIL_PTS[3]} 8", "hold 8")
s.say("Let's start with the ball itself. ^I click the big circle to select it.")
s.pick(BALL_PT, "Ball")
s.add("hold 4")
s.say("These rows next to it are its avars, the values an animator keys. ^tx slides the ball sideways,")
s.add("glide avar row:tx 14", "hold 6")
s.say("^and ty is its height.")
s.add("glide avar row:ty 10", "hold 10")
for frame, values, lines in BLOCK:
    for n, ((channel, value), line) in enumerate(zip(values, lines)):
        s.say(line)
        if n == 0:
            s.frame(frame)
        s.hud("Ball", channel, value)
    s.add("hold 4")
s.add("hold 4")
s.say("Let's watch. ^Home goes to the start, and play.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("It gets there, but it's mushy. It floats off the ground, it eases into every landing like it's on the moon, and it speeds up and slows down in the air. Let's fix that next.")
s.add("hold 40")
s.write("01_block_the_hops.story")

# ---------------------------------------------------------------- lesson 2
s = Story()
s.add("title: Lesson 2: Sharp bounces, steady travel",
      "summary: Open the graph editor on the ball, break the height curve's handles at the take-off, the bounce and the last landing and turn them steeply up, so the ball leaves and hits the ground at full speed, then make the sideways curve's key on frame 29 Linear so the ball crosses at a steady speed, and play.",
      "# Lesson 1 left the ball selected.",
      "rec on",
      "hold 8")
s.say("Welcome back! My hops float, and the place to fix that is the graph editor. ^With the ball selected, I press G to open it,")
s.add("key g", "hold 6")
s.say("^and A to fit every curve in view.")
s.add("key a", "hold 10")
s.say("There are two curves. ^This one with the two bumps is the height, ty,")
s.add("glide graph_editor key:Ball.ty@21 16", "hold 6")
s.say("^and this one climbing across is tx, the ball sliding sideways.")
s.add("glide graph_editor key:Ball.tx@39 16", "hold 8")
s.say("^Look at frame 13, where it takes off. The height curve leaves the ground gently, so the ball eases into the air.")
s.add("glide graph_editor key:Ball.ty@13 16", "hold 10")
s.say("A thrown ball leaves the ground at full speed and slows down as it rises. ^So I click the key on frame 13,")
s.add("tap graph_editor key:Ball.ty@13 8", "hold 4")
s.say("^press Break, so each handle can turn on its own,")
s.add("tap graph_editor bar:break 12", "hold 6")
s.say("^and drag the right handle up steeply, so the curve shoots off the ground.")
s.add(f"wire graph_editor out:Ball.ty@13 {graph(OUT_13)} 20", "hold 10")
s.say("Frame 29 is the bounce, so it's sharp on both sides. ^Click its key, Break,")
s.add("tap graph_editor key:Ball.ty@29 10", "hold 3",
      "tap graph_editor bar:break 10", "hold 3")
s.say("^drag the left handle up, so it comes down fast,")
s.add(f"wire graph_editor in:Ball.ty@29 {graph(IN_29)} 20", "hold 6")
s.say("^and the right handle up too, a bit less steep, because the next hop is smaller.")
s.add(f"wire graph_editor out:Ball.ty@29 {graph(OUT_29)} 18", "hold 8")
s.say("^The last landing, on frame 39. Click, Break, and drag the left handle up.")
s.add("tap graph_editor key:Ball.ty@39 10", "hold 3",
      "tap graph_editor bar:break 10", "hold 3",
      f"wire graph_editor in:Ball.ty@39 {graph(IN_39)} 18", "hold 10")
s.say("Now the height is a row of sharp bounces with round tops. That's gravity.")
s.add("hold 10")
s.say("The sideways curve still bends, so the ball speeds up and slows down in mid air. ^I click its key on frame 29,")
s.add("tap graph_editor key:Ball.tx@29 10", "hold 4")
s.say("^and press Linear. Now it's a straight line on both sides, so the ball crosses at a steady speed, and only eases off at the end, in the skid.")
s.add("tap graph_editor bar:linear 12", "hold 12")
s.say("^G closes the graph editor.")
s.add("key g", "hold 6",
      "# Not recorded: the hops are a thrown ball's, and the crossing is steady.",
      "rec off",
      "frame 17",
      "expect value Ball avars:ty 2.625 0.05",
      "frame 25",
      "expect value Ball avars:ty 2.625 0.05",
      "frame 32",
      "expect value Ball avars:ty 1.176 0.05",
      "frame 21",
      "expect value Ball avars:tx -1.25 0.02",
      "frame 34",
      "expect value Ball avars:tx 1.45 0.02",
      "rec on")
s.say("^Let's play it again.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("Way better! It snaps off the ground, bounces, and skids to a stop.")
s.add("hold 30")
s.write("02_sharp_bounces.story")

# ---------------------------------------------------------------- lesson 3
SQUASH_KEYS = [
    (10, "1.25", "0.72", "First, a crouch before the jump, so we feel it push off. ^On frame 10, sx 1.25 and sy 0.72, wider and shorter."),
    (5, "1", "1", "Wider and shorter keeps about the same volume, so it looks squishy and not smaller. ^Frame 5 gets 1 and 1, so it sits round until then."),
    (13, "0.82", "1.3", "^On frame 13 it leaves the ground, stretched tall, 0.82 and 1.3."),
    (19, "1", "1", "^Frame 19, round near the top, where it's slowest."),
    (27, "0.85", "1.22", "^Frame 27, falling fast, so it stretches,"),
    (29, "1.3", "0.68", "^frame 29, it hits and squashes flat,"),
    (31, "0.9", "1.15", "^frame 31, it springs off, stretched,"),
    (34, "1", "1", "^frame 34, round at the top of the little hop,"),
    (38, "0.92", "1.08", "^frame 38, stretched a little on the way down,"),
    (39, "1.25", "0.72", "^frame 39, a big squash on the landing,"),
    (45, "1", "1", "^and frame 45, round again as it stops."),
]
LEAN_KEYS = [
    (39, "0", "^Frame 39, it lands upright, 0,"),
    (43, "-12", "^frame 43, it rocks forward, minus 12,"),
    (47, "4", "^frame 47, it rocks back past upright, 4,"),
    (51, "0", "^and frame 51, it settles at 0."),
]
s = Story()
s.add("title: Lesson 3: Squash, stretch and a lean",
      "summary: Select the squash control and key its sx and sy in the avar panel: a crouch before take-off, stretched as it leaves and falls, squashed on each landing and round at the top of each hop. Then select the ball and key its rz, so it rocks forward and back as it skids to a stop, and play.",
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
s.say("One more thing for the body. When something skids to a stop, its own weight tips it forward. ^I click the big circle to select the ball again.")
s.pick(BALL_PT, "Ball")
s.say("^Its rz tilts it around its base, and minus tips it forward, the way it's going.")
s.add("glide avar row:rz 12", "hold 8")
for frame, value, line in LEAN_KEYS:
    s.say(line)
    s.frame(frame)
    s.hud("Ball", "rz", value)
s.add("hold 8")
s.say("^Let's watch.")
s.add("key home", "hold 4", f"play {LAST - 1}")
s.say("Now it crouches, pushes off, splats on each landing and rocks to a stop. It feels like rubber.")
s.add("hold 30")
s.write("03_squash_stretch_lean.story")

# ---------------------------------------------------------------- lesson 4
TURN_LINES = {
    1: "^On frame 1 it perks up a touch. I drag clockwise on the blue ring, the one facing us, and the tail lifts, minus 2 degrees. Counterclockwise would turn it down.",
    10: "^Frame 10, the ball crouches, and the tail winds up, ready to go.",
    13: "^Frame 13, the take-off. The tail's only just starting down. It's so long that if it swung down while the ball's still on the floor, it would dig right in.",
    17: "^Frame 17, the ball's shooting up, so the tail gets left behind, swinging down.",
    21: "^Frame 21, at the top, it catches up and straightens out.",
    25: "^Frame 25, the ball's falling, so the tail trails up high.",
    29: "^Frame 29, the bounce, and it's still up there,",
    31: "^frame 31, the ball springs up, so the tail whips down,",
    34: "^frame 34, it catches up again at the top,",
    37: "^frame 37, it trails up as the ball drops,",
    39: "^and frame 39, the landing.",
    41: "Now the fun part. The ball stops, but the tail doesn't. ^Frame 41, it keeps on going, up and forward,",
    44: "^frame 44, it flips right up over the ball's back,",
    48: "^frame 48, it starts to fall,",
    51: "^frame 51, it flops down,",
    55: "^frame 55, it bounces back up a little,",
    62: "^and frame 62, it settles.",
}
s = Story()
s.add("title: Lesson 4: Make the tail drag and follow through",
      "summary: Select the four tail controls, set the rotate gizmo to turn each about its own root, and key the tail doing what the ball did a moment before: wound up in the crouch, dragged down as the ball rises, trailing up as it falls, and on the stop it keeps going, flips over the ball's back, flops down and settles.",
      "# Not recorded: lessons 4 and 5 key the tail with the gizmo and the",
      "# graph editor, not the avar panel, and the panel got in the way of",
      "# the tail: beside the ball, still selected from lesson 3, it flips",
      "# left over the tail at the end of the skid, and beside Tail2 to Tail4",
      "# it sits over the ball. So it is hidden for both lessons (the gizmo",
      "# shows each turn's degrees as it is dragged), and the ball is let",
      "# go, so the lesson opens on the whole ball and tail.",
      "command avar.toggle",
      "select",
      "expect selected",
      "rec on",
      "hold 8")
s.say("Now for my favorite part, the tail.")
s.add("hold 8")
s.say("^Right now it just sticks straight out, like a stick glued on.")
s.add("key home", "hold 4", f"play {LAST - 1}")
# The first control clicked leads, and the gizmo sits at its root:
# Tail1, at the tail's root, leads.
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
s.say("Now the keys. The tail never leads. It's loose, so it does what the ball did a moment ago. When the ball shoots up, the tail gets left behind, and when the ball stops, the tail keeps on going. And I'm not being shy with it. Big, loose swings are what make a tail feel alive.")
s.add("hold 10")
held = 0
for frame, value in TAIL_KEYS:
    s.say(TURN_LINES[frame])
    s.frame(frame)
    s.turn(value - held, value)
    held = value
    if frame == 1:
        s.add("hold 6")
s.add("hold 8",
      "# Not recorded: the tail is let go for the playback, so no gizmo",
      "# sits on it, and picked up again after, for lesson 5's Q.",
      "rec off",
      "select",
      "expect selected",
      "rec on")
s.say("^Let's see it.")
s.add("key home", "hold 4", f"play {LAST - 1}")
# The shot plays on under the closing words, in real time, not a held
# frame: four passes outlast them.
s.say("It's alive! It drags through the hops and flips over when the ball stops. But it bends all at once, like a stiff paddle. One more trick fixes that.")
s.add("key home", f"play {LAST - 1} 4",
      "rec off",
      "select Tail1 Tail2 Tail3 Tail4",
      "expect selected Tail1 Tail2 Tail3 Tail4")
s.write("04_tail_drag.story")

# ---------------------------------------------------------------- lesson 5
s = Story()
s.add("title: Lesson 5: Overlap",
      "summary: In the graph editor, slide the second tail piece's keys 2 frames later, the third's 4 and the tip's 6 with the Frame field, so every swing rolls from the root to the tip, then play the whole shot.",
      "rec on",
      "hold 8")
s.say("Here's the secret to a tail that looks alive. A real tail doesn't bend all at once. The root moves first, and each piece follows a moment later, like a wave rolling down to the tip. That's called overlap.")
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
flop = TAIL_KEYS[-2]
s.add("# Not recorded: the second piece's and the tip's keys after the flop",
      "# are 2 and 6 frames later now.",
      "rec off",
      f"frame {flop[0] + 2}",
      f"expect value Tail2 avars:rz {flop[1]} 0.5",
      f"frame {flop[0] + 6}",
      f"expect value Tail4 avars:rz {flop[1]} 0.5",
      "# The avar panel is hidden since lesson 4; the tip is let go too,",
      "# so nothing is drawn on the ball or the tail as the shot plays.",
      "select",
      "expect selected",
      "rec on")
# The shot plays in real time under both lines, not a held frame: three
# passes outlast the first and six the closing words.
s.say("^Here's the whole shot. Watch every swing roll from the root to the tip, and on the stop, the tip whip over last.")
s.add("key home", "hold 4", f"play {LAST - 1} 3")
s.say("And that's a ball with a tail, animated in ovRig. We blocked the hops, sharpened them in the graph editor, added squash, stretch and a lean, made the tail drag and follow through, and rolled it with overlap. Thanks for animating along with me!")
s.add("key home", f"play {LAST - 1} 6")
s.write("05_overlap.story")
print("wrote 5 storyboards")
