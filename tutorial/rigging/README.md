# Rig a cyborg arm in ovRig: recording kit

The rigging course, made the same way as the animation course in
`tutorial/`: storyboards that drive the real app with `--script`, a frame
saved per step, a human-sounding narration from Chatterbox, and a page.
Everything runs on the RTX 4090 PC (Windows). Nothing is sent anywhere until
the last step publishes the page.

Every part of the rig is authored in ovRig during the lessons, with ovRig's
own tools: the node graph makes the root, the controls and the parent
constraints and wires them, the outliner takes the typed values, Subsets
makes the geom subsets and sets the movers' weights and pins, and the marking
menu adds the operators. ovRig doesn't model, so the cord ribbons the cloth
runs on are part of the starter file.

## What is in the kit

| Path | What it is |
| --- | --- |
| `starter/CyborgArm_start.usda` | The cyborg arm, nothing rigged: it references `cyborg_arm.usdc` (the arm in its neutral pose, palm down along minus X, metres, Z up), switches the tube cords off and adds `CordStrips`, one mesh of 13 flat ribbons, one per cord, with their ends in the cords' jacks. Frames 1 to 120 at 24 fps |
| `starter/cyborg_arm.usdc` | The arm itself: socket, shoulder, elbow, wrist, three knuckles on each finger and the thumb, and the stand |
| `starter/CyborgArm_start_strips.json` | Which ribbon is which cord, its rows and its points, for checking |
| `storyboards/0*.story` | The six lessons, one run (`run: rig`) |
| `tools/write_stories.py` | Writes the six storyboards; the lessons repeat the same few moves for every joint |
| `calib.txt` | The empty spots where new nodes go and where menus open, the guest spots in lesson 4 and the radius drag |
| `tools/make_page.py` | The course page, with videos once they exist |

The kit uses the animation course's tools as they are:
`tutorial/tools/expand.py`, `narrate.py`, `pointer_track.py` and
`assemble.py`.

## The lessons

1. **Controls for the arm.** Into `CyborgArm` in the node graph, a root
   `Rig`, then `ShoulderCtrl` with `ShoulderParent` moving the `Shoulder`
   joint; `ElbowCtrl` inside it moving `Elbow`; `WristCtrl` inside that
   moving `Wrist`. Rest values typed in the outliner, the three circles
   shrunk to 0.08 together, and a test bend of the elbow (avars ry 45, then
   undo).
2. **Controls for the fingers.** Inside `WristCtrl`, the index finger in
   full (`IndexProxCtrl`, `IndexMidCtrl` inside it, `IndexTipCtrl` inside
   that, each with its constraint and joint), then middle, ring, pinky and
   the thumb (`ThumbBaseCtrl`, `ThumbMidCtrl`, `ThumbTipCtrl`) at 6x speed.
   All fifteen circles shrunk to 0.015, and a fist (avars rx 40 on the
   twelve finger controls), then undo.
3. **Subsets for the cord ends.** Subsets on `CordStrips`: point subsets
   `socket_ends` (9 ends), `upper_arm_ends` (8), `forearm_ends` (7) and
   `hand_ends` (2), tapped with Through on and a radius of about 4.5 cm, then
   all four poured into `pins`.
4. **Cord ends that follow the arm.** Three matrix movers on `CordStrips`
   (`CordStrips_matrix`, `_matrix2`, `_matrix3`) wired to `ShoulderCtrl`,
   `ElbowCtrl` and `WristCtrl`. Each is tried as it goes on: its control is
   turned in the outliner (shoulder avars ry 30, elbow ry 50, wrist rx 30,
   left posed), the Rig workspace shows the unweighted mover carrying the
   whole mesh, then Subsets' Weight cell gives it its subset
   (`upper_arm_ends`, `forearm_ends`, `hand_ends`) and only those ends
   ride along.
5. **Cloth that hangs, swings and settles.** Setup, not recorded, puts the
   three controls back at rest. A cloth mover (`CordStrips_cloth`) after the
   matrix movers, pinned by `pins`; its default gravity pulls the cords
   along Y too hard, so gravity becomes (0, 0, -9.81). Keys on ElbowCtrl
   avars ry at frames 1, 30 and 60 (0, 70, 0), then plays to compare
   damping 2 (the swing outlasts the 16-frame window and snaps still),
   30 (barely swings) and 8 (settles inside the window), and bend
   compliance 0.05 (softer), undone back to 0.001.
6. **The cyborg arm in motion.** Setup, not recorded, closes Subsets and
   keys a move in the graph: shoulder avars ry 0, 30, 10, 0 at 1, 40, 90,
   120; elbow adds 45 at 90 and 0 at 120 to lesson 5's keys; wrist avars rx
   0, -25, 20, -20, 0 at 1, 30, 60, 90, 120; the twelve curling finger
   controls avars rx 0, 0, 45, 0 at 1, 50, 70, 100. Then it plays twice,
   orbits with Alt-drag and plays twice more.

## Steps

All commands from the checkout root, with `R` standing for
`tutorial/rigging` and `T` for `tutorial/tools`. Keep `R/build`, `R/site`
and the frames out of git.

1. **Build** this branch, `ovrig/rigging-tutorial-kit`, with `native-scene`
   and the ovrtx backend, the way the animation course was built. It has a
   C++ change (constraints get `rigExec:moves`), so rebuild the scene
   library and run its tests, not only the Rust side.
2. **A working copy.** The lessons edit the stage, so open a copy:
   `xcopy /E /I R\starter D:\ovrig_rig_work`.
3. **Expand and run once to check the spots.**
   ```
   python T/expand.py --calib R/calib.txt --frames D:/ovrig_rig_frames --out R/build R/storyboards/0*.story
   for %s in (01_arm_controls 02_fingers 03_subsets 04_cord_ends 05_cloth 06_finale) do mkdir D:\ovrig_rig_frames\%s
   ovrig --layer D:/ovrig_rig_work/CyborgArm_start.usda --size 1600x900 --workspace rig.graph --script R/build/rig.script > D:/ovrig_rig_frames/run.log
   ```
   About 8,600 frames. Look through the stills and the log (`ovrig:
   FAILED:` lines, and any step that found nothing to tap). Move any
   `calib.txt` spot that landed on a node or a panel, set `RADIUS_STEP` so
   the Subsets panel reads a radius near 0.045, then expand again, start
   from a fresh working copy and run again.
4. **Pointer track.** `python T/pointer_track.py D:/ovrig_rig_frames/run.log --track R/build/track.json`
5. **Narrate.** `python T/narrate.py --engine chatterbox R/build/narration.json R/build/voice`
   on the GPU, then check every cue with Whisper against its text and redo
   any take that comes out wrong by deleting its WAV and running again. The
   storyboards spell ovRig as it's written; `narrate.py` has the voice say
   "O V rig".
6. **Assemble.** `python T/assemble.py --frames D:/ovrig_rig_frames --build R/build --voice R/build/voice --out R/site`
7. **Page.** `python R/tools/make_page.py --build R/build --out R/site`, then
   publish `index.html` with every `*.mp4` and `*.jpg` in `R/site` as a new
   draft page. It is not the animation course's page.

## First run notes

Lessons 1 to 3 have run in ovRig and were recorded. Lessons 4 to 6 were
written after that run, so their first run is also their test. Narration
for lessons 1 to 3 is unchanged, and `narrate.py` keeps WAVs that are
already there. Check:

- **Each switch back to Rig: Rig** opens the workspace ring on a node by
  name (the control just posed, or `CordStrips_cloth`), so it never lands
  on a node by accident. Lesson 5's setup and the keys before lesson 6 use
  `$VIEW_EMPTY` with the arm posed; check it is still empty sky.
- **Lesson 4's demos.** That an unweighted matrix mover carries the whole
  `CordStrips` mesh (its default weight is 1), that Weight brings all but
  the subset's ends back, and that the narration matches what the frames
  show. The wrist's bend is taken to be avars rx, like the fingers' curl;
  if it rolls the hand instead, use the axis that bends it and change the
  lines that name it.
- **Lesson 5's cloth.** The line after Pin says the cords are pulled off
  one way, too hard: check that is what shows. With damping 2 the cords
  should still be swinging when the elbow stops at frame 60 and snap still
  about 16 frames later; with 30 barely swing; with 8 settle smoothly. If
  bend compliance 0.05 looks no different from 0.001, try a larger value
  and say it in the line. Undo must take back only the bend compliance.
- **Lesson 6's move.** The keys are checked at frames 40, 70 and 90
  (`expect value`). Check that the hand stays in the shot at the top of
  the move (dolly out before the first play if not) and that the orbit
  shows the arm from a new side.
- **Plays at their recorded speed.** `assemble.py` slows a cue's steps when
  its words outlast them, so each line said over a play is short or has a
  second play. If a take comes out longer, add a play or trim the words.
- **Playback.** As in the animation course, play is shown by stepping
  frames, so the cloth is solved frame by frame as it would be when
  scrubbing.
