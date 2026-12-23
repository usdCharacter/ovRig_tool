# Rig a cyborg arm in ovRig: recording kit

The rigging course, made the same way as the animation course in
`tutorial/`: storyboards that drive the real app with `--script`, a frame
saved per step, a human-sounding narration from Chatterbox, and a page.
Everything runs on the RTX 4090 PC (Windows). Nothing is sent anywhere until
the last step publishes the page.

Every part of the rig is authored in ovRig during the lessons, with ovRig's
own tools: the node graph makes the root, the controls and the parent
constraints and wires them, the outliner takes the typed values, Subsets
makes the geom subsets and sets the movers' weights and pins, the marking
menu adds the operators, Wrap binds the round cords to the cloth strips,
and Touch groups ties parts of the arm to the controls a tap on them picks.
The Layers menu adds the asset's rig and deform layers and the Edits notch
picks which layer each edit goes to; File, Arcs and Add transform build the
last lesson's shot.
ovRig doesn't model, so both kinds of cord are part of the starter file: the
round tubes you see, and the flat strips inside them that the cloth
simulates.

The narrator is a rigger new to ovRig, learning it as the lessons go: each
term is said plainly the first time it comes up, and the surprises the
video shows (an unweighted mover carrying every cord, the cords falling
before they're pinned) are met as discoveries.

## What is in the kit

| Path | What it is |
| --- | --- |
| `starter/CyborgArm_work.usda` | The work file the lessons open: test poses, keys, and anything switched off to see past. It sublayers the asset and holds nothing else at the start. Frames 1 to 120 |
| `starter/CyborgArm.usda` | The asset a shot references: default prim `CyborgArm`, metres, Z up, 24 fps. It holds no prims of its own and sublayers the geometry; lesson 1 adds `CyborgArm_rig.usda` inside it (rig structure, the Finger class, rings, touch groups) and lesson 3 `CyborgArm_deform.usda` (subsets, movers, wires, weights, pins, cloth, wrap), so it ends as deform over rig over geo |
| `starter/CyborgArm_geo.usda` | The cyborg arm's geometry, nothing rigged: it references `cyborg_arm.usdc` (the arm in its neutral pose, palm down along minus X, metres, Z up), switches its 13 tube cords off and adds them back as one mesh, `CordTubes` (their faces, uvs and one material subset per material), and `CordStrips`, one mesh of 13 flat ribbons, one along the middle of each tube, with their ends in the cords' jacks. The strips and tubes hang where the cloth settles them. `CordStrips` keeps its rest shape in `primvars:rest`: every strip laid out flat and straight at its modelled length and width, the strips 2 m apart; `CordTubes` keeps its modelled shape there. Frames 1 to 120 at 24 fps |
| `starter/cyborg_arm.usdc` | The arm itself: socket, shoulder, elbow, wrist, three knuckles on each finger and the thumb, and the stand |
| `starter/CyborgArm_geo_strips.json` | Which ribbon is which cord, its rows and its points, for checking, and each strip's modelled points, which `hang_cords.py` starts from |
| `storyboards/0*.story` | The eight lessons, one run (`run: rig`) |
| `tools/write_stories.py` | Writes the eight storyboards; the lessons repeat the same few moves for every joint |
| `tools/add_tubes.py` | Gathers the 13 tube cords into `CordTubes` in the starter (needs OpenUSD's Python module); run again after the arm's cords change, then `hang_cords.py` |
| `tools/hang_cords.py`, `tools/hang_cords.cpp` | Hangs `CordStrips` where the cloth mover settles them, with usdRig's own cloth solver, exactly the pins lesson 3's taps paint (from `taps.py`) and lesson 5's tether slack (0.2), writes the straight rest shape into `primvars:rest` and carries `CordTubes` along: `python3 R/tools/hang_cords.py R/starter/CyborgArm_geo.usda` (needs OpenUSD's Python module, numpy and a C++17 compiler). It prints how far a still arm moves the strips over 144 frames, which should be near 0. Why straight: the cloth's tethers tie each free point to its nearest pinned point by a straight line in the rest shape. In the modelled shape that line cut across loops and bends, so the elbow cords were tied to both of their ends at once and tore and jittered as the elbow bent; laid out straight, each point is tied along its own strip to its nearer end |
| `tools/taps.py` | Lesson 3's tap spots for the 26 cord ends (`write_stories.py` and `hang_cords.py` take them from here), and a check of what ovRig makes of each tap: `python3 R/tools/taps.py R/starter/CyborgArm_geo.usda [--suggest]`. A tap takes the first face its ray meets if that face is a strip, else, with Through, the strips point nearest on screen, then the brush's radius along the strip (about 4.4 cm: six drags of `RADIUS_STEP` across the 1600 px window, scaled by the scene's size, as the Subsets panel does), then Grow and Shrink. The check taps every spot in windows 600 to 1080 pixels tall and with the camera moved a little, and fails if a tap lands on another cord or more than four rows from its end, if an end is left loose, if the pins change with the window size, or if they change within 0.1 mm of the radius (a point at the brush's edge can go either way in the app, and flips between hangs); each spot takes whole rows at its end, the same for 2 to 3 mm either side of the radius; `--suggest` prints a spot that holds up for each end that fails. Run it after `hang_cords.py`. Why: a tap aimed at an end tucked behind another cord or the shell can land on the cord in front instead; four did, so four cords hung from one end, below the floor, and PowerMain whipped with the wrist |
| `calib.txt` | The empty spots where new nodes go and where menus open, the guest spots in lesson 4 and the radius drag |
| `tools/make_page.py` | The course page, with videos once they exist |

The kit uses the animation course's tools as they are:
`tutorial/tools/expand.py`, `narrate.py`, `reuse_voice.py`,
`pointer_track.py` and `assemble.py`.

## The lessons

1. **Controls for the arm.** Into `CyborgArm` in the node graph, a root
   `Rig`, then `ShoulderCtrl` with `ShoulderParent` moving the `Shoulder`
   joint; `ElbowCtrl` inside it moving `Elbow`; `WristCtrl` inside that
   moving `Wrist`. Rest values typed in the outliner, each circle turned
   into a yellow ring around the part it moves (plane normal Z, sized to
   the part, offset along the bone), and a test bend of the elbow (avars ry
   45, then undo).
2. **Controls for the fingers, from one class.** One finger is built once,
   as a USD class at the rig's top level: Tab, `Class` makes `class
   "Class1"`, renamed `Finger` with a double-click on its name (a teal node marked class, which nothing poses or
   draws), and inside it `ProxCtrl` with `ProxParent`, `MidCtrl` inside
   `ProxCtrl` with `MidParent`, `TipCtrl` inside that with `TipParent`,
   each constraint's sources wired to its control. Then, inside
   `WristCtrl`, Tab, `Finger` makes `Finger1` from the class, renamed
   `Index` (a node marked instance of Finger: a prim that inherits the
   class).
   Inside it the class's three controls, constraints and wires are already
   there, folded as they were left in the class, and only what differs is
   done per finger: the rest values, typed in the outliner on
   `Index > ProxCtrl`, `Index > ProxCtrl > MidCtrl` and
   `Index > ProxCtrl > MidCtrl > TipCtrl`, and each constraint's joint
   brought in and wired to its moves pin. Middle, ring, pinky and the
   thumb follow at 4x speed, each with a box over the picture of its
   rest values and joints (the same box is in the page's written steps).
   The thumb fits the same class: its `ProxCtrl` is its base, on
   `Thumb_Metacarpal`, with all six rest values. The rings are set once,
   on the class's three controls (green, 0.013, each in the middle of its
   bone), and all fifteen finger controls show them; the thumb's own
   three then override the class (0.017; its base, its thickest bone and
   half in the palm, 0.024 and 0 0 0.034 out along it). Then a fist
   (avars rx 40 on the twelve finger controls). F frames
   the hand at the camera's first angle, which looks along the row of
   fingers, so two Alt-drags turn it: round to the fingertips for the
   fist, then, after undo, down along the open fingers; eight wheel lines
   zoom in. Lesson 3 turns it back and zooms out before it records.
   ovRig hides a ring where the posed hand covers it (its touch meshes
   follow the joints the rig turns), so each ring shows its near side.

   Why each finger inherits the class rather than being an instanceable
   instance of it: an instanceable prim's insides take no opinions of its
   own, so every finger would have the same rest values, joints and rings,
   and the rig doesn't pose prims inside an instance. A prim that inherits
   the class gets its own copy of everything in it, with the wires inside
   the class pointing at that finger's own controls, and anything set on
   the finger wins over the class. Changing the class still changes every
   finger that hasn't set that value itself. In Touch groups, where the
   fingers' controls share their names, each group is named with its
   finger: `Index_ProxCtrl`, `Thumb_MidCtrl`.
3. **Subsets for the cord ends.** The tubes are switched off in the
   outliner (the box on `CordTubes`' row) so the strips can be worked on.
   Subsets on `CordStrips`: point subsets
   `socket_ends` (9 ends), `upper_arm_ends` (8), `forearm_ends` (7) and
   `hand_ends` (2), tapped with Through on and a radius of about 4.4 cm,
   each then grown and shrunk by a ring (Grow, Shrink), which fills in a
   point the brush left out at a strip's tip, then all four poured into
   `pins`. They should come to 113, 102, 102 and 24 points, and `pins` to
   341, every strip held at both ends by whole rows (the two wide black
   cords also by the middle point of one more row); the subsets report
   shows the counts.
4. **Cord ends that follow the arm.** Three matrix movers on `CordStrips`
   (`CordStrips_matrix`, `_matrix2`, `_matrix3`) wired to `ShoulderCtrl`,
   `ElbowCtrl` and `WristCtrl`. Each is tried as it goes on: its control is
   turned in the outliner (shoulder avars ry 30, elbow ry 50, wrist rx 30,
   left posed), the Rig workspace shows the unweighted mover carrying the
   whole mesh, then Subsets' Weight cell gives it its subset
   (`upper_arm_ends`, `forearm_ends`, `hand_ends`) and only those ends
   ride along.
5. **Cloth that hangs, swings and settles.** It opens by putting the
   three controls back at rest on camera (`ShoulderCtrl` and `ElbowCtrl`
   selected together, avars ry 0; then `WristCtrl` avars rx 0). A cloth mover (`CordStrips_cloth`) after the
   matrix movers, pinned by `pins`; its default gravity pulls the cords
   along Y too hard, so gravity becomes (0, 0, -9.81), and the cords hang
   still where the starter has them: ovRig points the cloth's
   `rigExec:restShape` at the strips' `primvars:rest` (each strip laid out
   straight), which the outliner shows. `rigExec:tetherSlack` goes from
   0.05 to 0.2, so the long cords have room to swing, and a play with the
   arm still moves nothing. Keys on ElbowCtrl
   avars ry at frames 1, 30 and 60 (0, 70, 0), then plays (smooth: the
   cords swing, trail and ease to a stop). The outliner shows the
   `rigExec:windowFrames` ovRig gave the cloth when it was added, 144: the
   whole 120-frame shot and one second more, so every frame's solve starts
   before the shot and carries on the swing of the frames before it. Then
   plays with damping 0.5 (they sway on), 8 (calmer) and back to 2. Then `CordTubes` is
   switched back on, and a play shows it sitting still while the strips
   swing. Subsets closes. The menu on a tube has no Wrap row yet, so a
   Wrap mover is added from the wheel (Add operator, Bind, Wrap), which
   opens the Wrap panel; it binds `CordTubes` to `CordStrips` with Each
   piece on (each tube, cap and plug follows its own nearest strip), the
   eye hides the strips, and two plays show the round cords riding on the
   cloth. Wrap closes, and the menu on a tube now has its Wrap row, on
   `CordStrips`.
6. **Touch Pose.** Setup, not recorded: frame 1, nothing selected, F. The
   menu on the shoulder's armour plate opens Touch groups (a group for
   each of the 18 controls, all empty). `ShoulderCtrl` is picked and two
   parts tapped in (the armour plate, the upper arm's front plate), then
   Add the parts it moves fills it from the wiring (17 parts: everything
   under the shoulder joint and not under the elbow); `ElbowCtrl` the same
   (11). A wrong tap is shown and fixed: the armour plate tapped with the
   elbow's group picked moves to it (12), a second tap takes it out (11),
   and it goes back to `ShoulderCtrl` (17). Every control fills the rest
   (18 groups, 62 parts), `WristCtrl` is picked to show its 8, and the
   panel closes. In Animate, hovering the armour plate lights the upper
   arm, a tap picks `ShoulderCtrl`, the Avar HUD's ry takes 30, undo; the
   forearm picks `ElbowCtrl`, ry 60, undo. Unrecorded, back to Rig: Rig
   with nothing selected.
7. **The cyborg arm in motion.** Keys a move in the graph on camera, at
   4x speed with the keys in a box over the picture (three boxes, also
   in the page's written steps): shoulder avars ry 0, 30, 10, 0 at 1, 40, 90,
   120; elbow adds 45 at 90 and 0 at 120 to lesson 5's keys; wrist avars rx
   0, 25, -20, 20, 0 at 1, 30, 60, 90, 120 (the hand dips first, then
   lifts); the twelve curling finger
   controls avars rx 0, 0, 45, 0 at 1, 50, 70, 100. Then it plays twice,
   orbits with Alt-drag and plays twice more.

## Steps

All commands from the checkout root, with `R` standing for
`tutorial/rigging` and `T` for `tutorial/tools`. Keep `R/build`, `R/site`
and the frames out of git.

1. **Build** this branch, `ovrig/rigging-tutorial-kit`, with `native-scene`
   and the ovrtx backend, the way the animation course was built. It has
   C++ changes (constraints get `rigExec:moves`, Wrap authors a surface
   binding mover, and the scene tests cover authored touch regions), so
   rebuild the scene library and run its tests,
   not only the Rust side.
2. **A working copy.** The lessons edit the stage and add layers to it,
   and lesson 8 makes `Arms_shot.usda` beside them, so open a copy in a
   folder that doesn't exist yet, a new one for every run (a layer left
   over from an earlier run is opened again, and New scene never
   overwrites): `xcopy /E /I R\starter D:\ovrig_rig_work14`.
3. **Expand and run once to check the spots.**
   ```
   python T/expand.py --calib R/calib.txt --frames D:/ovrig_rig_frames14 --out R/build R/storyboards/0*.story
   for %s in (01_arm_controls 02_fingers 03_subsets 04_cord_ends 05_cloth 06_touch_pose 07_finale 08_two_arms) do mkdir D:\ovrig_rig_frames14\%s
   ovrig --layer D:/ovrig_rig_work14/CyborgArm_work.usda --size 1600x900 --workspace rig.graph --script R/build/rig.script > D:/ovrig_rig_frames14/run.log
   ```
   About 15,800 frames. Look through the stills and the log (`ovrig:
   FAILED:` lines, and any step that found nothing to tap). Move any
   `calib.txt` spot that landed on a node or a panel, check the Subsets
   panel reads a radius of 0.044 after lesson 3's six drags (`taps.py`
   works the brush out from `RADIUS_STEP` and the 1600 px window, so a
   change to either changes the pins: run `hang_cords.py` and `taps.py`
   again after one), then expand again, start
   from a fresh working copy and run again.
4. **Pointer track.** `python T/pointer_track.py D:/ovrig_rig_frames/run.log --track R/build/track.json`
5. **Narrate.** To keep the voice of lines that haven't changed, first copy
   their takes into a new, empty folder:
   `python T/reuse_voice.py --old-narration OLD/narration.json --old-voice OLD/voice R/build/narration.json R/build/voice`
   (it lists the lines still to say). Then
   `python T/narrate.py --engine chatterbox R/build/narration.json R/build/voice`
   on the GPU, with a deep male reference voice (not the animation
   course's), then check every cue with Whisper against its text and redo
   any take that comes out wrong by deleting its WAV and running again. The
   storyboards spell ovRig as it's written; `narrate.py` has the voice say
   "O V rig".
6. **Assemble.** `python T/assemble.py --frames D:/ovrig_rig_frames --build R/build --voice R/build/voice --out R/site --steps --crf 20 --max-mb 30`
   `--steps` writes each step at the bottom left as it happens (or at
   the top while the pointer works down there), and the boxes of a
   sped-up stretch go over the picture the same way, which stays its full
   size (it no longer shrinks to make room for them, which read as a zoom
   out and back in). Leave `--zoom` off:
   moving in and out on the pointer's work was hard to watch, so the
   videos show the whole window all the way through, and the step box
   writes out every name the pointer works on. `--max-mb 30` keeps
   each video under the page's 32 MiB a file.
7. **Page.** `python R/tools/make_page.py --build R/build --out R/site`, then
   publish `index.html` with every `*.mp4` and `*.jpg` in `R/site` as a new
   draft page. It is not the animation course's page.

## Layers and the two arms

The course now teaches how a rig is kept in layers, so it can be
referenced into any shot. The lessons open the work file. Lesson 1 adds a
rig layer to the asset (Rig: Prim and Layer, a click on `CyborgArm.usda`,
then Layers > New layer) and lesson 3 a deform layer the same way; from
then on the Edits notch, top right of the pane, picks where each edit
goes, on screen, before it's made. The rule the narration gives: what
every shot should get goes in one of the asset's layers, and tests, keys
and anything switched off to see past go in the work file. So lesson 4's
test bends go to the work file and its weights to the deform layer,
lesson 5's reset, test keys and the tubes switched off and on go to the
work file and the cloth and the wrap to the deform layer, lesson 6's
touch groups go to the rig layer and its poses to the work file, and
lesson 7's keys to the work file. Lessons 1 and 2 undo their quick test
bends at once, so those leave nothing in the rig layer.

Lesson 8 saves every layer, makes a new shot with File > New scene, and
gives two Xforms a reference each to `./CyborgArm.usda`. Add transform
then moves `RightArm` to x -0.7, and moves `LeftArm` to x 0.7 and scales
it by -1 in X: the rig evaluates in the asset's own space, so the left
copy is the right one's mirror image, geometry included, and Z stays up
for the cloth's gravity. Its checks: the elbow's control sits where the
asset's did, moved -0.7, and the left arm's elbow and index tip mirror the
right's; a pose on one arm's forearm moves that arm only; the same values
on both give mirror images. Relationships and wires resolve inside each
copy, which the scene library's mirrored-arms test checks on a test rig,
and so does each finger's inherit of the Finger class: USD remaps a
reference's class arcs into the copy (checked with OpenUSD's Python
module on a two-reference shot, not yet on the real arm). What
the run has to show by eye: the left arm drawn with its surfaces facing
out, not inside out, and `LAYER_EMPTY` (where lesson 8's menus open)
clear of both arms; move it in `calib.txt` if not.

The values panel (the avar HUD) opens beside the control that leads the
selection, and with both arms framed the right elbow's lands over the left
forearm: in the frames15 run the tap meant for the left arm hit the panel,
so the left arm was never picked and its ry 60 went back into the right
elbow. So before each tap on the other arm, and between the two shoulder
taps, lesson 8 taps `$VIEW_EMPTY` to clear the selection, which puts the
panel away, and checks that nothing is selected (`expect selected`). The
narration says why, so a beginner learns the habit too.

## Legibility pass

Watched as a beginner, the last run's videos were hard to follow in
places: the 1600x900 window scaled to a phone made names and values
too small, lesson 2 sped four fingers by at 6x with none of their values
said, lesson 3's new subsets were added below the list's last row, out
of sight, the chooser's long paths ran over the outliner in lesson 2,
lesson 5 started from a reset done off camera, and lesson 7's keys were
all set off camera. So: the outliner keeps a new or renamed subset in
view and the chooser keeps a path's end; every step (taps on the arm
included, by name) is written on screen and in the page's written steps;
the fingers play at 4x with
their values in a box; lesson 5's reset and lesson 7's keys are recorded;
lesson 3 says the radius (0.044). Reading the written steps alone, each
lesson's rig can be rebuilt from the starter (lesson 7's move from its
three boxes). The app changed, so run all seven again from a fresh copy
of the starter. Lessons 2, 3, 5 and 7 have new lines: copy the other
takes over with `reuse_voice.py` and narrate the rest.

## Making and naming nodes as a person does

A node is made with Tab at an empty spot, the kind of node (`Control`,
`ParentConstraint`, `Root`, `Xform`, the word `Class`, or a class's name
for a prim made from it) and Enter. It comes in named for its kind and the
first number free (`Control1`, `Class1`, `Finger1`). A double-click on its
name opens a rename box over the title, the old name selected, so what is
typed replaces it, and Enter renames the prim as one undo step: anything
in the edit target that named it (a wire, a relationship, an inherit)
follows the new name. Node > Rename on the marking menu opens the same box.
The lessons make every node this way (`Story.make`, and `doubletap noodles
title:NAME` in the scripts, both clicks in one frame so they always land
inside the double-click time), and each checks that the box opened
(`require tool noodles renaming`).

Enter, which goes into the selected node, is a wedge on the graph's first
ring whenever a node is selected; Frame all and Layout moved under a View
wedge to make room (F still frames).

## First run notes

All seven lessons have run in ovRig, and the last run passed every
`expect`. Its cord check failed in lesson 7 only: WristFiber, the cord that
crosses the wrist, wobbled 0.95 mm on its strip and 1.16 mm on its tube
around frames 33 to 55. The wrist lifted the hand first (rx -25) while the
shoulder and the elbow came up, which folded the cord's free part over near
the hand until it flicked back. The wrist now dips the hand first (rx 25,
then -20 and 20); in the lab, which now bends the wrist about the same axis
as the app (it had turned the hand sideways, so it missed this) and gives
0.95 and 1.16 mm for the old keys, the largest wobble in lesson 7 is
0.43 mm on the strips and 0.32 mm on the tubes. Lesson 7's lines are
unchanged. The run before that stopped at lesson 6's
touch group check (17 groups, not 18): back in lesson 2 the drag that wires
the thumb's base joint had been let go as a tap, so ThumbBaseCtrl moved
nothing and the joint's two parts fell to WristCtrl. That joint is brought
in by the graph's minimap, with the middle of its title under it, and a
script's target there moved the view mid-drag. The graph now aims at the
clear part of a node's title first, and every wire in lessons 1 and 2 is
followed by an `expect` that names it, so a missed wire stops the run
where it happens. Since the earlier runs, the starter's strips keep a
straight rest shape, lesson 5 sets tether slack 0.2, lesson 3 taps the cord
ends at new spots and grows and shrinks each subset (four of the old taps
landed on a cord in front of the end they aimed at), and the strips hang
where the cloth settles them with exactly those pins. So run all seven
again from a fresh copy of the starter. Lessons 3, 5, 6 and 7 have new or
changed lines, so narrate them with the same deep voice into an empty
folder (`narrate.py` keeps WAVs that are already there); the other
lessons' lines are unchanged.
Check:

- **Lessons 1 and 2's wires.** Each drag from a constraint's pin should
  end on the node it names (the `expect` after it fails otherwise); watch
  the thumb's base joint, at the bottom of the hand's graph.
- **Each switch back to Rig: Rig** opens the workspace ring on a node by
  name (the control just posed, or `CordStrips_cloth`), so it never lands
  on a node by accident. Lesson 5's setup and the keys before lesson 7 use
  `$VIEW_EMPTY` with the arm posed; check it is still empty sky.
- **Lesson 4's demos.** That an unweighted matrix mover carries the whole
  `CordStrips` mesh (its default weight is 1), that Weight brings all but
  the subset's ends back, and that the narration matches what the frames
  show. The wrist's bend is taken to be avars rx, like the fingers' curl;
  if it rolls the hand instead, use the axis that bends it and change the
  lines that name it.
- **Lesson 5's cloth.** The line after Pin says the cords are pulled off
  one way, too hard: check that is what shows. After gravity the cords
  should hang exactly where they were before the cloth went on, the
  outliner should show `rigExec:restShape` on `CordStrips_cloth` naming
  `CordStrips.primvars:rest`, `rigExec:tetherSlack` should read 0.2
  after the edit (the `expect` line checks it), and the still play should
  move nothing. If
  they sag or creep instead, the cloth has no rest shape (this branch's
  scene library adds it) or the starter's strips weren't hung with the
  same pins: check the Subsets radius read 0.044 in lesson 3 and the
  subsets came to 113, 102, 102 and 24 points (`pins` 341), and run
  `hang_cords.py`, then `taps.py`, on a fresh starter. The outliner should show
  `rigExec:windowFrames` 144 on `CordStrips_cloth` (the `expect` line
  checks it); 16, the engine's default, means the scene library is older
  than this branch, and the cords would jump from frame 17 on, each frame
  starting over from the unsimulated shape. With 144 they should swing
  smoothly and ease to a stop by about frame 100, with no frame jumping
  from the one before and no shiver: no point of a strip or a tube should
  wobble back and forth from frame to frame (in the lab, with ovRig's
  kernel, the largest such wobble, a fourth difference over 16, is under
  0.5 mm on the strips and on the wrapped tubes in lessons 5 and 7: 0.37
  and 0.18 mm in lesson 5, 0.43 and 0.32 mm in lesson 7), and no strip
  should stretch more than a fifth past its rest length; with damping 0.5 still sway at frame 120; with 8 be
  still by about frame 75. Each frame solves the whole shot up to it, so
  the cloth takes a moment to draw.
- **The tubes and the wrap.** Lesson 3 switches `CordTubes` off with its
  outliner box (`tap outliner check:CordTubes`); check it goes off and
  that the menus on the strips then open on `CordStrips`. In lesson 5,
  check the box brings the tubes back, that the menu on the Core cord's
  tube opens on `CordTubes` with no Wrap row, that Add operator, Bind,
  Wrap adds `CordTubes_wrap` in `Rig` and opens the Wrap panel on
  `CordTubes`, that `CordStrips` is in Wrap's list, that Bind binds it
  (the `report` line), that the menu on a tube shows Wrap on `CordStrips`
  at the end, that every tube sits on its strip and swings with it, and that
  hiding the strips with the eye leaves the tubes drawn and still moving.
- **Lesson 6's touch groups.** The menu on the armour plate should have a
  Touch groups row, and each tap in the panel should add, move or take out
  a part (the `expect` lines check the counts: 2, 17, 11, 12, 11, 17, then
  18 groups and 62 parts, and 8 on `WristCtrl`); the panel's last line
  says what each tap did. A tap within 6 pixels of a control's circle
  picks that control before Touch groups sees it, so the armour plate and
  front plate spots are at least 10 pixels from every circle at the
  default camera; if a tap selects `ShoulderCtrl` instead of adding the
  part, F didn't frame as expected: check the strips are hidden and the
  camera hasn't been orbited. The picked group's parts should be tinted.
  In Animate, hovering a part should tint its whole group, the tap should
  pick the control (`expect selected`), and the Avar HUD's ry should take
  the typed value (`expect value`) and undo back. The app should stay
  responsive there: the tint is worked out once and reused until the
  camera, the frame or the scene changes.
- **Lesson 7's move.** The keys are checked at frames 40, 70 and 90
  (`expect value`). Check that the hand stays in the shot at the top of
  the move (dolly out before the first play if not) and that the orbit
  shows the arm from a new side.
- **Plays at their recorded speed.** `assemble.py` slows a cue's steps when
  its words outlast them, so each line said over a play is short or has a
  second play. If a take comes out longer, add a play or trim the words.
- **Playback.** As in the animation course, play is shown by stepping
  frames, so the cloth is solved frame by frame as it would be when
  scrubbing.
