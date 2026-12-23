# Animate a ball with a tail in ovRig: recording kit

An animation course made the same way as the others in `tutorial/`:
storyboards that drive the real app with `--script`, a frame saved per
step, a human-sounding narration from Chatterbox, and a page. Everything
runs on the RTX 4090 PC (Windows). Nothing is sent anywhere until the last
step publishes the page.

A ball crouches, hops across the floor, bounces into a smaller hop and
skids to a stop. Its tail drags behind it all the way, and when the ball
stops the tail keeps going: it flips up over the ball's back, flops down
and settles. Every key is set in ovRig during the lessons, with ovRig's own
tools: the avar panel beside the selected control takes typed values, the
graph editor shapes the contacts and slides the tail's keys, and the rotate
gizmo turns the tail. The narrator is an animator new to ovRig, learning it
as the lessons go, as in the rigging course. The course never names another
app or video.

## What is in the kit

| Path | What it is |
| --- | --- |
| `starter/BallTail.usda` | The rigged ball, the classic ball with a tail: a glossy red rubber ball with a white band round it and no face, and a long red tail of four pieces, sized from a side-on sketch: pinched thin where it leaves the back of the ball, it swells to about 1.3 times the ball's height a little past halfway, as much above its middle line as below it, and tapers to a fine point about 2.8 ball widths out. The tail starts inside the ball and meets its surface through a rounded fillet, so it stays joined, with no edge, while the ball squashes and stretches. It leaves the ball a touch above its middle and is tipped up 6.5 degrees, so its belly, which hangs lower than the ball's base, clears the floor. Ball, band and tail are Catmull-Clark subdivision surfaces that ask for refinement level 3 (`refinementEnableOverride`, `refinementLevel`), their cages fitted so the smooth surface lands on the traced shape. Glossy rubber materials (UsdPreviewSurface), with display colours to match. Controls: `Ball` (a circle round the body, moves it), `Squash` inside it (a diamond above the ball, its sx and sy squash and stretch the body, its band and the root of the tail about the ball's base) and `Tail1` to `Tail4`, each inside the one before, a circle at each piece's root. Matrix movers carry the ball and its band; one skin mover bends the tail with six influences (`Squash`, `Ball`, `Tail1` to `Tail4`), the part inside the ball following `Squash` and handing over through `Ball` to the tail along the neck, each control's turn spread over the piece after its root, so a curl bends evenly like rubber with no seams or lumps, a little softer than the controls. The tail circles are drawn bigger than the tail so they stay easy to click. Y up, the ball 2 units across, its base at the origin, the tail along minus X, away from the way it hops |
| `starter/BallTailShot.usda` | The shot: the ball referenced in, a floor and a wall behind it, empty curves on all nine avars of the six controls, frames 1 to 70 at 24 fps. The floor runs from x = -10.5 to 5.5, under the tail's tip at the take-off spot and past the skid, and the wall stands 8 high, above the tail's highest swing |
| `storyboards/0*.story` | The five lessons, one run (`run: balltail`) |
| `tools/make_starter.py` | Writes both starter files (no OpenUSD needed); run it again after changing the ball |
| `tools/write_stories.py` | Writes the five storyboards; the keys, and why they are what they are, are at its top |
| `tools/make_page.py` | The course page, with videos once they exist |

The kit uses the animation course's `tutorial/calib.txt` (the timeline and
the orbit spot are where they were; nothing else in it is used) and its
tools as they are: `tutorial/tools/expand.py`, `narrate.py`,
`pointer_track.py` and `assemble.py`. The lessons click nothing by
calibrated position but the timeline: the controls are found by a point on
their guide in their own frame (`tap world /Shot/BallTail/Rig/Controls/Ball+1.2,1,0`),
and the avar panel's rows, the gizmo's ring and the graph editor's keys,
handles, buttons and fields by name (`tap avar value:ty`,
`wire gizmo ring:43.5 ring:46.5`, `tap graph_editor key:Ball.ty@13`). This
branch adds those names to the app.

## The lessons

1. **Block out the hops.** A front view (Alt-drag, F, seven notches of
   scroll in, which keep the tail at the take-off spot and its flip in view), a look
   at the three kinds of handle, then `Ball` selected and keyed in the avar
   panel: tx -3 and ty 0 on 13 (the take-off spot), ty 3.5 on 21, tx 0.5
   and ty 0 on 29 (it lands and bounces), ty 1.4 on 34, tx 2.4 and ty 0 on
   39 (the last landing) and tx 2.9 on 45 (the end of the skid). Played: it
   floats, and it speeds up and slows down in the air.
2. **Sharp bounces, steady travel.** G, A; ty's keys on 13, 29 and 39 each
   clicked and Broken, and the handles that face a hop dragged up: 13's out
   to (15.667, 2.333), 29's in to (26.333, 2.333) and out to (30.667,
   0.933), 39's in to (37.333, 0.933). That is a slope of 0.875 a frame on
   the big hop and 0.56 on the small one, each handle a third of its
   segment: the parabola of a thrown ball, with the same gravity in both
   (checked at frames 17, 25 and 32). Then tx's key on 29 clicked and made
   Linear, which straightens both its segments, so the ball crosses at a
   steady speed and only eases in the skid (checked at 21 and 34).
3. **Squash, stretch and a lean.** `Squash` selected, sx and sy keyed: 1.25,
   0.72 on 10; 1, 1 on 5; 0.82, 1.3 on 13; 1, 1 on 19; 0.85, 1.22 on 27;
   1.3, 0.68 on 29; 0.9, 1.15 on 31; 1, 1 on 34; 0.92, 1.08 on 38; 1.25,
   0.72 on 39; 1, 1 on 45. Then `Ball` selected again and its rz keyed so
   it rocks as it skids to a stop: 0 on 39, -12 on 43 (forward), 4 on 47,
   0 on 51.
4. **Make the tail drag and follow through.** Off the recording, the avar
   panel is hidden for lessons 4 and 5 (`command avar.toggle`: they key
   with the gizmo and the graph editor, and beside the ball or the outer
   tail pieces the panel lands over the tail or the ball) and the ball is
   let go. The tail played stiff, then `Tail1` to `Tail4` selected root
   first (the first clicked leads, so the gizmo sits at `Tail1`'s root), E, Shift+P twice for the Individual pivot, and rz keyed on
   all four by dragging the gizmo's Z ring: -2, -8, -3, 12, 0, -14, -10, 4,
   0, -10, -14, -22, -34, -12, 0, -6, 0 on frames 1, 10, 13, 17, 21, 25,
   29, 31, 34, 37, 39, 41, 44, 48, 51, 55, 62 (+rz turns a piece's tip
   down). The tail winds up in the crouch, is dragged down as the ball
   rises, trails up as it falls, and when the ball stops on 39 it keeps
   going, up to -34 on 44, curled up over the ball's back, then flops down,
   bounces and settles level. The tail is long and its belly hangs nearly
   to the floor, so while the ball is on the ground it stays level or up:
   it only swings down once the ball is off the floor (frame 17). The
   tail is let go for the last play, which runs on four times under the
   closing line, then picked up again off the recording for lesson 5.
5. **Overlap.** Q, then for `Tail2`, `Tail3` and `Tail4` in turn: a click,
   G, A, a box round its keys and the Frame field set to 3, 5 and 7, so
   they start 2, 4 and 6 frames after `Tail1`'s and every swing rolls from
   the root to the tip. The tip's last key is on 68. With nothing
   selected, the whole shot plays three times, then six more under the
   closing line, so the lesson ends on it playing, not on a held frame.

## Steps

All commands from the checkout root, with `B` standing for
`tutorial/balltail` and `T` for `tutorial/tools`. Keep `B/build`, `B/site`
and the frames out of git.

1. **Build** this branch, `ovrig/ball-tail-tutorial`, with `native-scene`
   and the ovrtx backend, the way the other courses were built. Its own
   changes are on the Rust side (the names above); it sits on the rigging
   kit's branch, so build the scene library from there too if it isn't
   already.
2. **A working copy.** The lessons edit the stage, so open a copy:
   `xcopy /E /I B\starter D:\ovrig_balltail_work`.
3. **Expand and run once to check.**
   ```
   python T/expand.py --calib tutorial/calib.txt --frames D:/ovrig_balltail_frames --out B/build B/storyboards/0*.story
   for %s in (01_block_the_hops 02_sharp_bounces 03_squash_stretch_lean 04_tail_drag 05_overlap) do mkdir D:\ovrig_balltail_frames\%s
   ovrig --layer D:/ovrig_balltail_work/BallTailShot.usda --size 1600x900 --workspace animate --script B/build/balltail.script > D:/ovrig_balltail_frames/run.log
   ```
   About 4,280 frames. Look through the stills and the log (`ovrig:
   FAILED:` lines, and any step that found nothing to tap), go through the
   first-run checks below, then start from a fresh working copy for the
   real run.
4. **Pointer track.** `python T/pointer_track.py D:/ovrig_balltail_frames/run.log --track B/build/track.json`
5. **Narrate.** `python T/narrate.py --engine chatterbox B/build/narration.json B/build/voice`
   on the GPU, with the rigging course's deep male reference voice, then
   check every cue with Whisper against its text and redo any take that
   comes out wrong by deleting its WAV and running again. The storyboards
   spell ovRig as it's written; `narrate.py` has the voice say "O V rig".
6. **Assemble.** `python T/assemble.py --frames D:/ovrig_balltail_frames --build B/build --voice B/build/voice --out B/site`
7. **Page.** `python B/tools/make_page.py --build B/build --out B/site`, then
   republish the draft page `ed0ca45e-725a-4bc4-b425-43905152278e` (it
   holds the lessons and narration, with a note where each video goes) with
   `index.html` and every `*.mp4` and `*.jpg` in `B/site`. Keep it private.

## First run checks

The shot and the classic ball have run in ovRig; the long tail traced
from the sketch is new. Its motion was worked out in a small simulation of
the same keys, the same ball curves, mesh and skin weights (dual
quaternion, as the skin mover blends): its lowest point is 0.14 above the
floor in lessons 4 and 5, it tops out about 7.0 up in the big hop, and
past its neck it stays at least 0.73 clear of the ball. The curl folds softly on the inside of the tightest bend (frames 42
to 46). The tail's circles overlap each other and the
ball's, so `write_stories.py` clicks each at a spot at least 0.2 from every
other guide (`TAIL_SPOTS`). These need a look on each new run:

- **The framing.** The floor and wall are bigger for the long tail, so F
  frames from further out; seven lines of scroll bring it back in (about
  x = -14.6 to 9.6 and y = -2.1 to 10.1 on a 1600 by 804 viewport, the
  ball's radius about 66 px). The tail's tip at the take-off spot
  (about x = -9.5), the tail at its highest (about 7.3 up) and the ball at
  the end of the skid (x = 2.9, its right side near 4.2) should all be on
  screen, with the avar panel, right of the selected control's root,
  clear of the ball in lessons 1 to 3 (it is hidden in 4 and 5). Change the scroll's count if not.
- **The clicks on the guides.** Each should select its control (the
  `select` after each makes sure of it). Check the stills show the
  control picked and not the wall or the body. In lesson 4, `Tail1` must
  be the lead, so the gizmo sits at the tail's root.
- **Typed values.** Every key typed in the avar panel is checked with
  `expect value`, the minus ones (tx -3, rz -12) too.
- **Lesson 1's line** says the hops float and the ball speeds up and slows
  down in the air. Check the first play shows that, and change the line
  if the default tangents look different.
- **Lesson 2's handles.** The `expect value Ball avars:ty` lines at 17, 25
  and 32 check the parabolas. If they fail, look at whether Break acted on
  the clicked key, and whether the handle drag set both the slope and the
  length. Two keys sit close on frame 29 (ty 0 and tx 0.5): check the
  click on `key:Ball.tx@29` picked tx's, and that Linear made both its
  segments straight (`expect value Ball avars:tx` at 21 and 34).
- **Smooth surfaces.** Before recording, render frame 1 of `BallTail.usda`
  as it is and again with `refinementEnableOverride` set to 0 on `Body`,
  `Band` and `TailMesh`. The first should show a round ball and a smooth
  tail, the second visible facets. If both look the same, the renderer is
  ignoring the meshes' level: stop and report it before recording anything.
  On a Mac, Metal refines only with
  `OVRIG_METAL_SUBDIV_LEVEL=3` set (see `docs/metal.md`).
- **Lesson 3's lean.** The ball's rz turns it about its base: -12 should
  tip its top toward where it's going (to the right). If it tips back,
  swap the signs in `LEAN_KEYS` and the line that says minus tips it
  forward.
- **Lesson 4's ring.** Each turn is checked on `Tail1` and `Tail4` to half
  a degree. If every check fails with the opposite sign, a
  counterclockwise drag turns the ring the other way: swap `a0` and `a1`
  in `turn()` in `write_stories.py` and change "counterclockwise" in its
  first line (frame 1 turns clockwise, to -2, and says counterclockwise
  would turn it down). `expect tool gizmo mode=rotate pivot=Individual` checks
  Shift+P. Check the tail curls smoothly, bending at each control's root, and
  on frame 44 curls up over the ball's back without going into it, and that
  its belly never dips into the floor while the ball is down (frames 1 to
  13, 29, and from 39).
- **Lesson 5's box and Frame field.** The box drag starts in the plot's
  top left corner, which A leaves empty, and should select every key of
  the one piece; Frame then moves them all, keeping their spacing. Checks
  at frames 57 and 61 follow.
- **Plays at their recorded speed.** `assemble.py` slows a cue's steps when
  its words outlast them, so each line said over a play is short or has
  more than one pass. If a take comes out longer, trim the words. The
  closing lines of lessons 4 and 5 play the shot on under them (9.4 and
  14.1 seconds of playing); if a take outlasts that less the 0.45 second
  gap, add a pass in `write_stories.py`.
