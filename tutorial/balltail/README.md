# Animate a ball with a tail in ovRig: recording kit

An animation course made the same way as the others in `tutorial/`:
storyboards that drive the real app with `--script`, a frame saved per
step, a human-sounding narration from Chatterbox, and a page. Everything
runs on the RTX 4090 PC (Windows). Nothing is sent anywhere until the last
step publishes the page.

A ball crouches, hops and lands, and its tail drags behind it and follows
through. Every key is set in ovRig during the lessons, with ovRig's own
tools: the avar panel beside the selected control takes typed values, the
graph editor shapes the contacts and slides the tail's keys, and the rotate
gizmo turns the tail. The narrator is an animator new to ovRig, learning it
as the lessons go, as in the rigging course. The course never names another
app or video.

## What is in the kit

| Path | What it is |
| --- | --- |
| `starter/BallTail.usda` | The rigged ball: a body with eyes, and a big fluffy orange tail of four pieces, each a clump of fur tufts round a soft core: broad where it leaves the ball, over half the ball's width, and tapering to a cream point about one and a half ball widths out. Controls: `Ball` (a circle round the body, moves it), `Squash` inside it (a diamond above the ball, its sx and sy squash and stretch the body, eyes and pupils about the ball's base) and `Tail1` to `Tail4`, each inside the one before, a circle at each piece's root. Matrix movers carry each mesh, and the cream tip has a mover of its own on `Tail4`. The tail circles are drawn bigger than the fur so they stay easy to click. Y up, the ball 2 units across, its base at the origin, the tail along minus X |
| `starter/BallTailShot.usda` | The shot: the ball referenced in, a floor and a wall behind it, empty curves on all nine avars of the six controls, frames 1 to 49 at 24 fps |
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

1. **Block out the hop.** A front view (Alt-drag, F, a scroll in), a look at
   the three kinds of handle, then `Ball` selected and its ty keyed in the
   avar panel: 3.5 on frame 21, then 0 on 1, 13 and 29. Played: it floats.
2. **Sharp contacts in the graph editor.** G, A; frame 13's key Flat, Break
   and its out handle dragged to (15.667, 2.333); frame 29's the same with
   its in handle at (26.333, 2.333). Both handles have a slope of 0.875 a
   frame and a third of the segment's length, which makes the curve between
   them the parabola of a thrown ball (checked at frames 17 and 25).
3. **Squash and stretch.** `Squash` selected, sx and sy keyed: 1.2, 0.75 on
   9; 1, 1 on 1; 0.85, 1.3 on 13; 1, 1 on 19; 0.85, 1.25 on 27; 1.3, 0.65
   on 29; 0.92, 1.1 on 32; 1, 1 on 35.
4. **Make the tail drag.** The tail played stiff, then `Tail1` to `Tail4`
   selected root first (the first clicked leads, so `Tail1`, whose root stays put, leads and the avar panel sits clear of the gizmo), E, Shift+P
   twice for the Individual pivot, and rz keyed on all four by dragging the
   gizmo's Z ring: 3, -12, 5, 24, 0, -20, -26, 6, -22, 6, 3 on frames 1, 9,
   13, 16, 21, 25, 29, 32, 35, 38, 41 (+rz turns a piece's tip down). The
   swings are big in the air and up off the ground; a swing down on the
   ground stops at 6, which keeps the fur just off the floor when all four
   turn together.
5. **Overlap and a loop.** Q, then for `Tail2`, `Tail3` and `Tail4` in turn:
   a click, G, A, a box round its keys and the Frame field set to 3, 5 and
   7, so they start 2, 4 and 6 frames after `Tail1`'s. The playback range
   ends on 47, where the tip's last key puts everything back as it was on
   frame 1, and it plays three times round.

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
   for %s in (01_block_the_hop 02_sharp_contacts 03_squash_and_stretch 04_tail_drag 05_overlap_and_loop) do mkdir D:\ovrig_balltail_frames\%s
   ovrig --layer D:/ovrig_balltail_work/BallTailShot.usda --size 1600x900 --workspace animate --script B/build/balltail.script > D:/ovrig_balltail_frames/run.log
   ```
   About 2,650 frames. Look through the stills and the log (`ovrig:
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

None of the lessons has run in ovRig yet. The motion was worked out in a
small simulation of the same curves (the tail never reaches the floor: its
lowest point is 0.18 above it before the overlap and 0.54 after), but
these need a look on the first run:

- **The framing.** After the orbit, F and four lines of scroll, the ball at
  the top of its hop (its diamond at 6.1 up) and the tail's tip (about 3.9
  left of the ball) should both be on screen, and the avar panel, which
  sits 140 px right of the selected control's root, should be clear of the
  ball. Change the scroll's count if not.
- **The clicks on the guides.** Each should select its control (the
  `select` after each makes sure of it). Check the stills show the
  control picked and not the wall or the body. In lesson 4, `Tail1` must
  be the lead, so the gizmo sits at the tail's root.
- **Typed values.** Every key typed in the avar panel is checked with
  `expect value`. A tap on a value opens an empty field, and Enter keys it
  on the current frame.
- **Lesson 1's line** says the hop drifts up off the ground and slows down
  before it lands. Check the first play shows that, and change the line
  if the default tangents look different.
- **Lesson 2's handles.** The two `expect value Ball avars:ty 2.625` lines
  check the curve is the parabola. If they fail, look at whether Flat
  and Break acted on the clicked key, and whether the handle drag set
  both the slope and the length (weighted handles are on by default).
- **Lesson 4's ring.** Each turn is checked on `Tail1` and `Tail4` to half
  a degree. If every check fails with the opposite sign, a
  counterclockwise drag turns the ring the other way: swap `a0` and `a1`
  in `turn()` in `write_stories.py` and change "counterclockwise" in its
  first line. `expect tool gizmo mode=rotate pivot=Individual` checks
  Shift+P; the gizmo's state line prints its pivot now. Check the tail
  curls, each piece turning at its own root.
- **Lesson 5's box and Frame field.** The box drag starts in the plot's
  top left corner, which A leaves empty, and should select every key of
  the one piece; Frame then moves them all, keeping their spacing. Two
  checks at frame 42 and `expect range 1 49 1 47` follow.
- **Plays at their recorded speed.** `assemble.py` slows a cue's steps when
  its words outlast them, so each line said over a play is short or has
  more than one pass. If a take comes out longer, trim the words.
