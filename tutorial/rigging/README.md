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
| `storyboards/0*.story` | The four lessons, one run (`run: rig`) |
| `tools/write_stories.py` | Writes the four storyboards; the lessons repeat the same few moves for every joint |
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
4. **Cords that swing with cloth.** Three matrix movers on `CordStrips`
   (`CordStrips_matrix`, `_matrix2`, `_matrix3`) wired to `ShoulderCtrl`,
   `ElbowCtrl` and `WristCtrl`, weighted from the subsets with Subsets'
   Weight cell; a cloth mover (`CordStrips_cloth`) after them, pinned by
   `pins`, with gravity (0, 0, -9.81) and damping 8; keys on ElbowCtrl
   avars ry at frames 1, 30 and 60 (0, 70, 0); then play.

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
   for %s in (01_arm_controls 02_fingers 03_subsets 04_cords) do mkdir D:\ovrig_rig_frames\%s
   ovrig --layer D:/ovrig_rig_work/CyborgArm_start.usda --size 1600x900 --workspace rig.graph --script R/build/rig.script > D:/ovrig_rig_frames/run.log
   ```
   About 5,500 frames. Look through the stills and the log (`ovrig:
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

## Not yet run in the real app

None of these lessons has run in ovRig yet, so the first run is also the
test. Check:

- **Building and the C++ change.** The constraint's `rigExec:moves` and its
  test, and that a parent constraint gives its joint the control's frame
  exactly (FBX style, no offsets). The controls' rest values are the joints'
  own frames, worked out from `cyborg_arm.usdc`, so a joint should not jump
  when its constraint is wired.
- **Nested controls.** `ElbowCtrl` lives inside `ShoulderCtrl` and the
  finger controls inside `WristCtrl`; check that their rest values are taken
  from the parent control and that the constraints inside them evaluate.
- **The graph.** That the marking menu on a node has Node, Enter and Frame
  all, and on empty graph space Bring in and Workspace; that Tab makes the
  node at the pointer; the breadcrumb row with six folders deep
  (`crumb:WristCtrl`); and the empty spots in `calib.txt`, above all the
  fifteen inside `WristCtrl` and `GUEST_1`, `GUEST_2` after Frame all.
- **The outliner.** That a control's `rest:*`, `avars:*` and
  `guide:scale*` show under it, and that a value typed with several
  controls selected goes to all of them as one undo step (the fist's undo).
- **Lesson 3's taps.** That each `tap world` with Through on takes the end
  of the cord it aims at, and not a cord passing in front; the points are
  two rows in from each plugged-in end. That `pull ... field:radius`
  grows the radius by the expected amount.
- **Lesson 4.** That adding a matrix mover switches to the graph with it
  selected, its transform pin name (`rigExec:transform`), the Weight and
  Pin cells, the typed gravity `(0, 0, -9.81)`, that the Set Type tap
  makes the typed values keys at the current frame, and that the cloth
  stays steady while stepping through 90 frames. If it jitters, raise
  damping or substeps.
- **Playback.** As in the animation course, play is shown by stepping
  frames, so the cloth is solved frame by frame as it would be when
  scrubbing.
