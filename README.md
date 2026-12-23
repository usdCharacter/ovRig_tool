# ovRig

ovRig is the standalone animation and rigging app for
[usdRig](https://github.com/usdCharacter/usdRig). It renders with NVIDIA
ovrtx on Windows and Linux and with its own Metal backend on macOS, evaluates
rigs with RigExec, and keeps every tool inside the viewport and the timeline:
marking menus, HUDs and full-viewport editor overlays, with pen and touch as
first-class input.

The base holds the architecture, the folders, the C ABIs and Rust traits
with null implementations and the boundary checks. The app opens a window on
the viewport and timeline, drawn on the CPU until the ovrtx backend lands.
ovrtx end to end and the tools themselves land in the milestones listed in
the architecture document.

- [Architecture](docs/architecture.md): the libraries, their boundaries, the
  render decision (no Hydra), workspaces, input, build and milestones.
- [Parity map](docs/parity.md): every retired usdview tool and where it lives
  in ovRig.
- [Rigging with the menu](docs/rigging-tutorial.md): a first walk-through for
  a rigger, from opening a file to a saved rig change, by the marking menu,
  its panels and the viewport alone.

## Download

Each minor version is released for Linux, Windows and macOS on the
[releases page](https://github.com/usdCharacter/ovRig_tool/releases): unpack
the archive and run `./ovrig` (`ovrig.cmd` on Windows) to open the tutorial.
[docs/releasing.md](docs/releasing.md) says how releases are made.

## Getting the code

usdRig is a git submodule at `extern/usdRig`, pinned to the commit ovRig is
built and tested against. Clone with it:

```
git clone --recurse-submodules https://github.com/usdCharacter/ovRig_tool
```

or run `git submodule update --init` in an existing clone.

## Try it

Without OpenUSD, on the null backends:

```
cargo test
cargo run -p ovrig-app -- --workspace animate
cargo run -p ovrig-app -- --workspace rig.graph --frames 24
python3 tools/check_layers.py
python3 tools/check_connected.py
```

With a rig on stage, build OpenUSD, the RigExec SDK from usdRig, then ovRig:

```
bin/build_usdrig.sh
bin/build_ovrig.sh
bin/run_ovrig.sh --layer extern/usdRig/examples/ArmShotAnim.usda --workspace animate
```

[docs/building.md](docs/building.md) has the details, the Windows scripts and
the options for the ovrtx, Metal and Vulkan backends.

## Panes

Edit as text, the opinions, the outliner, the graph editor and the panels the
assistant builds each have a grip across the top. Drag it to pull the pane out
into a window of its own. Carry that window back over the main one and a bar of
places appears at the top: left, right, top, bottom, the four corners, or where
the pane started. Let go on one and it docks there. The window's edges work too.

## The assistant

Shift+~ drops a console from the top of the viewport. Ask about the stage or
the rig, or ask for a change: it works on the scene directly, each change one
undo step, and never saves. The Edits button makes it look only. `/help` lists
its commands.

It knows the app's commands and hotkeys and can run them, so you can ask how to
do something, or to have an editor opened. Ask for a panel and it builds one
over the viewport, with sliders, switches and buttons on the controls you name
or on whatever is selected. Its buttons can select prims too, and it can have a
field that takes the prim you click next in the viewport.
A panel can float or fill a side of the viewport, and its sliders can go up and
down. It lasts until you close it or the app.
It has the grip and x of the app's own panes; ask for one without if you like.

It can put handles of its own in the viewport, too: an arrow, a ring or a dot
on a prim or on whatever is selected, which you drag to drive an avar or an
attribute, as live as the app's own gizmo and one undo step when you let go.
Ask it to show you something and it draws debug info at a prim, updated every
frame: values as the rig evaluates them, where the prim is and how fast it
moves, its axes, its box, the path it took, whether the frame is cached and how
long the rig took.

It can change the app's own UI while it runs: take away, move, resize, rename
or recolour a panel, a button or the timeline, put your own items on the marking
menu and change the hotkeys. Ask for it in words. Something it moves keeps
everything it does: the timeline can go down the left or the right of the
window, with its frames running top to bottom. That lasts until the app
closes, and `/ui reset` puts everything back.

Whatever you can do in the app, it can do or put on a panel: every edit of the
stage, every command, the camera and the time, and for the rest it presses,
drags and types on the app's own UI as you would. Opening, saving and sharing
files and the clipboard stay yours.

The Effort button, or `/effort low` up to `max`, sets how hard the model thinks.
`/model` changes the model, and the console's first line says which one answers.

It runs [Claude Code](https://claude.com/claude-code), which has to be
installed and signed in; `OVRIG_CLAUDE` names the program when it is not on
the path. Nothing is sent until you ask something. Then your question, the
chat and what the assistant reads of the stage, pictures included, go to
Anthropic under that sign in.

To ask through a gateway such as
[Switchyard](https://github.com/NVIDIA-NeMo/Switchyard), start it and type
`/server http://127.0.0.1:4000 switchyard`: its address, then the name of its
route. Or set `ANTHROPIC_BASE_URL`, `ANTHROPIC_MODEL` and, if the gateway wants
a key, `ANTHROPIC_AUTH_TOKEN` before starting ovRig. `OVRIG_ASSISTANT_SERVER`
and `OVRIG_ASSISTANT_MODEL` set the same for ovRig alone and leave your other
Claude Code as it is; `OVRIG_ASSISTANT_EFFORT` sets the effort it starts with. A
gateway with no key set is shown your Claude sign in, as Claude Code does with any gateway, unless it is
on another machine over plain http: that one never sees it, but what you ask
still crosses the network unencrypted.

Drawover notes are [designed](docs/drawover.md), not built yet.

## History

ovRig grew inside usdRig, under `ovrig/` on its `ovRig` branch. This
repository was split from that branch at usdRig commit `e75f59e1` with its
history kept; the pull request numbers in older commit messages refer to
usdRig.

## License

MIT, as usdRig. [NOTICE](NOTICE) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) list the bundled code and
fonts.
