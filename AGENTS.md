# Working in ovRig

Read this before you change a tool, a brush, a renderer backend or anything
that writes to the stage. [CLAUDE.md](CLAUDE.md) has the build and check
commands, and [docs/architecture.md](docs/architecture.md) explains each layer.

## Interactive edits: GPU buffer first, stage last

While an artist is dragging, sculpting or painting, the edit goes to the
picture. It goes to the USD stage only when the tool is done, in the background.

1. **The tool owns a GPU context.** Entering an interactive tool puts the mesh
   in a GPU buffer that stays there until the tool exits. Do not make a new
   buffer for each stroke or each frame.
2. **Change the buffer, not a copy of the mesh.** Write only the points,
   weights or colours that changed, straight into that buffer, and let the
   renderer draw from it. Do not copy the whole mesh per frame, and do not read
   it back from the GPU to draw it.
3. **Do not write the stage while the tool is active.** Strokes and their undo
   live in the tool's context. No USD authoring, change notices or recompiles
   because the pen moved.
4. **Write the stage when the tool context exits, asynchronously.** Author the
   result as one transaction on a worker thread. The thread that draws never
   waits for it, takes no lock it holds and joins no thread.
5. **Lose nothing.** Whatever needs the stage to be current (save, opening
   another file, closing, or an edit outside the tool) first asks the context
   to write what it holds, and goes on once that has landed. If the write
   fails, say so and keep the edits in the context.

### Where this belongs

- **Brush and rig maths: usdRig.** ovRig holds none of it. A GPU version of a
  brush or a mover is a RigExec backend, not a second evaluator in ovRig.
- **The buffer: the renderer,** in `libs/ovrigRender`. Previews that write to
  it belong in `ovrigDeform`. Know that `ovrig_render_map_points` is not such a
  buffer yet: it copies the whole mesh when mapped and again when unmapped, so
  do not call it every frame.
- **ovRig does not use Hydra.** Here "push to Hydra" means publishing the
  buffer to the active renderer (ovrtx or Metal). In usdRig's usdview it
  does mean Hydra, through its scene indices.
- **Stage writes: `ovrigScene`,** through an edit transaction. No other ovRig
  library writes to a USD layer.

### Before you call it done

- Moving the pen authors nothing, and copies no whole mesh per frame.
- The cost of a frame follows the points changed, not the size of the mesh.
- Undo, save, close and switching tools right after a stroke keep every edit.
- You measured it: a frame during a drag stays under 16 ms at p95.

Not all of the code follows these rules yet. New work must, and code you touch
should move towards them.
