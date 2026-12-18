# Drawover notes: design

Status: a design, nothing of it is built but the clean capture it starts
from (`Viewport::want_scene` and `read_scene`). The pictures are mockups on a
real frame of the app.

A reviewer stops on a frame, draws on it, types a line and submits it. The
animator opens the same shot, sees the marks on the timeline, and steps
through them with each note's frame, camera and selection put back. Both
stay in the viewport, and a pen is enough for all of it.

![Drawing on a captured frame](images/drawover/draw.png)

## The workflow

1. **Capture.** N, or Note on the pull tab at the viewport's top. Playback
   stops and the frame is taken clean, without controls, handles or panels.
   The app's HUDs go away, a red frame shows that the pen now draws, and the
   first stroke can follow at once: there is no dialog. N on a frame that
   has a note of yours in draft opens that one.
2. **Draw.** The tools are in one column at the left. Pressure sets the
   width. The pen's eraser end erases whatever tool is chosen.
3. **Say it.** The line at the bottom takes the note's text. It is optional:
   a drawing alone is a note, and so is text alone.
4. **Edit.** Every mark stays an object until the end. Select takes one by a
   tap or a lasso, to move, scale, recolour or delete. Undo in drawing mode
   undoes marks and never the stage.
5. **Submit.** Enter keeps the draft and goes back to the shot; Submit opens
   the sheet below. Several drafts can go at once, so a pass over a shot is
   one submission.

| Input | Does |
|---|---|
| Pen or left button | Draws with the chosen tool |
| One finger | Nothing, so a resting hand leaves no mark |
| Two fingers, or wheel | Zooms and pans the picture, marks with it |
| B A R T E V | Pen, arrow, shape, text, erase, select |
| `[` `]` | Thinner, thicker |
| Left, Right | Draft kept, next frame: draw a correction over several frames |
| Escape | Back to the shot, draft kept. Only Discard throws a note away |

**Live** swaps the captured picture for the live viewport under the marks, to
compare the correction with the note. **Onion** shows the marks of the notes
on the frames before and after, dimmed.

![The notes of a shot, and submitting one](images/drawover/submit.png)

## Reading and answering notes

Shift+N opens the list. Each note is a mark on the timeline in the colour of
its state. A tap on either goes to the note: its frame, its camera, its
selection and its marks over the live scene. The camera is put back on
leaving, so reading notes never loses a working view.

A note is **draft**, **open** or **done**. The animator replies with text or
a drawing of their own, and ticks it done.

Editing a submitted note makes a new revision and marks it edited. The
revision someone already acted on stays readable.

## What a note holds

A note is a folder beside the shot, in `<shot>.notes/`. It is never written
into the USD stage: a review must not dirty a layer, show up in a diff or be
published with the asset.

```
shot_010.usda
shot_010.notes/
  20261218-101502-nb-7f3a/
    note.json      text, author, state, frame, camera, selection, marks
    plate.png      the clean capture
    note.png       the picture with the marks, for anything that only shows images
    replies/       one file a reply, so two people never write the same file
```

- Marks are vectors in the picture's own 0..1 space, with pressure, so they
  redraw sharp at any size. `note.png` is made from them on each save.
- The camera is its matrix and lens, not a name, so a note survives the
  camera being moved or renamed.
- A mark that starts on a prim also records the prim's path and the point hit.
  That gives "which control is this about" without guessing. Marks do not
  follow the prim: they were drawn on that picture.
- The stage's version (root layer, edit-layer hash) says when a note is about
  an older file; the list then shows it as such.
- Each note has its own folder and writes are to a temporary name, then a
  rename, so a shared drive needs no locking.
- A stage with no file of its own keeps its drafts in the user's folder until
  it is saved.

## Where submit sends it

Submitting writes the note's state first, then hands it to one target. A
target that fails leaves the note a draft and says why.

| Target | What happens | Needs |
|---|---|---|
| Shot folder (default) | The note becomes open in `<shot>.notes/`; anyone with the folder sees it | Nothing |
| Copy | `note.png` and the text on the clipboard, for chat or mail | An image clipboard |
| Command | Runs the studio's program with the note's folder | One setting |
| Tracker | A note with attachments on the version in ShotGrid, ftrack or Kitsu | That service's login, kept by the system's key store |
| Live session | The note goes to everyone in the session as it is submitted | Message support in `ovrigLive` |

The first three cover any studio, since a Command can post to whatever
tracker is in use. A built-in tracker is worth it once we know which.

## With the assistant

Three tools are added beside its own: list the notes, read one (text,
`note.png`, frame, the prims under the marks), and draft one. "Go through
Ana's notes" then works: it reads each, makes the change as
one undo step, and replies. It never submits or ticks done; those are a
person's.

## How it is built

| Part | Where | What |
|---|---|---|
| Marks: shapes, hit test, undo, `note.json` | new crate `ovrig-notes`, on `ovrig-types` alone | Tested without a window |
| Drawing mode, list, sheet | tool `notes` in `ovrig-tools`, in all workspaces | An editor over the viewport, as the graph editor is |
| Strokes with varying width | `DrawList` gets a ribbon prim | Polylines have one width today |
| Clean picture | `Viewport::want_scene`, `read_scene` | Built, with the assistant |
| PNG | `assistant/png.rs` moves down to `ovrig-render` | Writing is built; reading is new |
| Files | `ovrig-storage` | `put`, `list` and `fetch` are there |
| Timeline marks | `ovrig-timeline` | A row of marks like the keys |

In this order, each step of use by itself:

1. Capture, pen, erase, undo, text line, save to the shot folder, Copy.
2. The list, timeline marks, going to a note, done and replies.
3. Arrow, shape, text and select; editing a submitted note; Onion and Live.
4. Command target, the assistant's tools, then a tracker or live sessions.

## Open questions

- **Where do notes go today?** The target to build in after the shot folder
  depends on it.
- **Who is the author?** Planned: the system's user name, changeable in the
  list's header.
- **Frame ranges.** A note is on one frame here. "Frames 1010 to 1024 are too
  fast" could be a drag on the timeline before N.
