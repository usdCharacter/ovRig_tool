# ovRig beginner course: recording kit

Everything here runs on the RTX 4090 PC (Windows). Nothing is sent anywhere
until the last step publishes the page.

Published draft page (republish to this slug with the videos):
`bb779164-8de6-4cea-b48b-dfe021a3a836`

You animate a cube. In ovRig that cube is a small rig.

## What is in the kit

| Path | What it is |
| --- | --- |
| `starter/CubeRig.usda` | The cube character: a red 2 x 2 x 2 cube with bevelled edges and two big white oval eyes with black pupils on its front. One control, `Cube`, with avars tx ty tz, rx ry rz, sx sy sz (location, rotation and scale) and its pivot at the middle of the base. Squash and stretch is its scale |
| `starter/CubeFirstShot.usda` | Lessons 1 to 3: the cube on a floor with a wall to its right, frames 1 to 250 at 24 fps, no keys |
| `starter/CubeJumpShot.usda` | Lesson 4, the exercise: the cube on an open floor, frames 0 to 110 (the lesson trims the end to 100) |
| `storyboards/0*.story` | The four lessons: ovRig script commands, cube and timeline commands, and `say:` narration |
| `storyboards/calibrate.story.txt` | A short run that saves stills for checking the computed screen points |
| `calib.txt` | Overrides for the computed layout, and the two graph editor points to measure |
| `tools/expand.py` | Storyboards to `--script` runs that save a frame per step, plus the cursor and caption track |
| `tools/narrate.py` | Narration WAVs with a local voice: Chatterbox, Kokoro, Piper or Windows SAPI (no install) |
| `tools/assemble.py` | Frames + track + WAVs to one MP4 per lesson (Pillow, ffmpeg) |
| `tools/make_page.py` | The tutorial page, with videos once they exist |

Both shots author empty curves on the nine avars of `Cube`,
so S writes curve keys the timeline and graph editor show, not time samples.

## How the storyboards find things on screen

The lessons work in a straight front view: lesson 1 opens by Alt-dragging the default
camera (yaw 30, pitch 15) by 100 px and -50 px, which makes yaw and pitch 0.
ovRig frames the shot's bounding box when it opens, so with the box given on
each lesson's `view:` line `expand.py` works out where the cube's pivot (the
middle of its base) is on screen. `moveto X Y` drags the move gizmo's centre
square from there, `turn D` drags round the rotate gizmo's blue Z ring (80 px)
by D degrees, `spin D` drags sideways across the rotate gizmo's ball, clear
of its rings, for the trackball's turn about the vertical, `scaleto W H`
drags the scale gizmo's X handle and then its Y handle (along the cube's
own axes once `key l` has set the Object orientation), and
`frame`, `slidekey` and `rangeend` use the timeline's layout (12 px insets,
22 px ruler, 16 px lanes and range bar). The numbers come from the ovRig
source and are listed in `DEFAULTS` at the top of `expand.py`; any of them
can be overridden in `calib.txt`.

## Steps

1. **Build.** Use a checkout of `ovrig/tutorial-kit` (the stack tip, PR #202's
   `ovrig/app-icon`, plus this folder) built with `native-scene` and the
   ovrtx backend, set up the way
   `D:\work\usdRig\ovrtx-smoke-wt\run_ovrig_biped.bat` sets up the biped run.
2. **Check the layout.** All commands from the checkout root, with `KIT`
   standing for `tutorial`. Keep `build/`, `site/` and the frames out
   of git:
   ```
   python KIT/tools/expand.py --calib KIT/calib.txt --frames D:/ovrig_frames --out D:/ovrig_calib KIT/storyboards/calibrate.story.txt
   mkdir D:\ovrig_frames\calibrate.story
   ovrig --layer KIT/starter/CubeFirstShot.usda --size 1600x900 --workspace animate --script D:/ovrig_calib/course.script
   ```
   In the saved stills, check that the view is straight on, that the move
   gizmo's centre square sits on the middle of the cube's base before and after the
   move, and that frame 100 was picked. If the square is off, set
   `CUBE_FIX`; if the view isn't straight on, check `ORBIT_RATE` and the
   pitch direction. Then run lessons 01 to 03 once without
   recording and measure `GE_TX_KEY`, `GE_EMPTY` and `GE_LINEAR` from lesson
   3's graph editor after A, not from the calibration still: lesson 1's turn
   adds curves, so the framing differs. Confirm with a probe that
   `GE_TX_KEY` selects the tx key at frame 100.
3. **Record.** Two runs, one per shot:
   ```
   python KIT/tools/expand.py --calib KIT/calib.txt --frames D:/ovrig_frames --out KIT/build KIT/storyboards/0*.story
   for %s in (01_keyframes 02_timeline 03_graph_editor 04_exercise) do mkdir D:\ovrig_frames\%s
   ovrig --layer KIT/starter/CubeFirstShot.usda --size 1600x900 --workspace animate --script KIT/build/course.script
   ovrig --layer KIT/starter/CubeJumpShot.usda --size 1600x900 --workspace animate --script KIT/build/exercise.script
   ```
   About 4,800 frames of 1600x900 PPM, near 21 GB. Check that each drag
   moved the cube where the narration says before going on.
4. **Narrate.** `python KIT/tools/narrate.py --engine chatterbox KIT/build/narration.json KIT/build/voice`
   on the GPU. Chatterbox reads each sentence as its own take, with short
   pauses between them, and evens out the loudness. It is unseeded, so a
   take that comes out wrong is redone by deleting its WAV and running
   again. Check every cue with Whisper against its text.
   A `^` in a `say:` line marks the word the steps start on; `assemble.py`
   starts the voice that much ahead, so the screen does what the voice says
   as it says it.
   Storyboards that point at things by name (`glide TOOL WHAT`, `tap TOOL
   WHAT`, `wire`, `pull`, as the rigging lessons do) let the app move the
   pointer, and only the app knows where it landed. ovRig prints
   `ovrig: saved <file> pointer X Y down|up` for each saved frame, so keep
   each run's output (`... --script KIT/build/course.script > D:/ovrig_frames/run.log`)
   and, before assembling, copy those points into the track:
   `python KIT/tools/pointer_track.py D:/ovrig_frames/run.log --track KIT/build/track.json`.
   It says how many frames took their cursor from the app; any it couldn't
   match keep no cursor.
5. **Assemble.** `python KIT/tools/assemble.py --frames D:/ovrig_frames --build KIT/build --voice KIT/build/voice --out KIT/site`
6. **Page.** `python KIT/tools/make_page.py --build KIT/build --out KIT/site`, then
   republish the slug above with `index.html`, every `*.mp4` and `*.jpg` in `site`.

## Known gaps to check while recording

- Playback is shown by stepping frames (`play N`), because ovRig's playback
  runs on the wall clock and saving every frame would make it uneven.
- `clickcube` clicks the wire box's edge and then selects `Cube` by name, so
  the lesson still works if the click lands on the mesh.
- New frames past the last key are assumed to hold the last key's pose
  (USD's held extrapolation); `expand.py` tracks the cube that way.
- None of the squash and stretch has run in the real app yet. On the first
  run of lesson 4, check that the cube scales from its base, that the wire
  box follows it, and that after `key l` the Y handle points along the
  tilted cube's own up.
- `scaleto W H` presses 60 px out along the X handle, then the Y handle,
  so the factor (distance from the pivot over the distance at the press)
  is fine-grained and a few pixels of pivot error barely move it. It
  leaves sz alone, which the front view can't show. The first HiveMind
  probe found the old centre-box press (8 px from the pivot) missed the box.
  Turned about Y under Object orientation, the X handle lines up with the
  blue Z handle on screen; for a positive turn the Z handle is in front and
  takes the press (second HiveMind probe, frames 72 to 90). `scaleto` then
  presses X past the Z handle's end, or, past about 40 degrees, presses L
  once for Parent, scales, and presses L twice to come back to Object.
  Lesson 4's frame-72 narration says so. A scale drag shorter than the
  6 px tap slop is a click, so it never registered (1.40 to 1.45 at frame
  36 left heights about 4% low from frame 42 on); `scaleto` now goes 10 px
  out and back for such a drag.
- `turn D` uses the blue Z ring, not the outer view ring: the view ring
  turns about the line to the eye, and in lesson 1 that left the cube
  tilted (rx 7.9, ry 3.9) after a -90 turn.
- T only switches a key between auto and spline (graph_editor.rs: a
  spline key has no shared type, so the cycle starts over), so lesson 3
  clicks the bar's Linear button for the hard stop. Linear on both sides
  makes the segment into the key straight (curves.cpp SetSegments).
- `spin D` takes the trackball's rate, travel / (2 x 80 px) x 180 degrees,
  from `gizmo.rs`. If the cube turns more or less than the narration says,
  scale the drag in `expand.py`.
- Blocking keys are often set to Constant. ovRig's graph editor has no
  select-all for keys, so lesson 4 keeps them smooth and says so.
- The polish pass's `cubeat` lines give the pose on each copied key, worked
  out from the blocking. If a retimed key landed a frame off, the copy and
  the stretch still work but the narration's frame numbers will be off.
