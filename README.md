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
```

With a rig on stage, build OpenUSD, the RigExec SDK from usdRig, then ovRig:

```
bin/build_usdrig.sh
bin/build_ovrig.sh
bin/run_ovrig.sh --layer extern/usdRig/examples/ArmShotAnim.usda --workspace animate
```

[docs/building.md](docs/building.md) has the details, the Windows scripts and
the options for the ovrtx, Metal and Vulkan backends.

## History

ovRig grew inside usdRig, under `ovrig/` on its `ovRig` branch. This
repository was split from that branch at usdRig commit `e75f59e1` with its
history kept; the pull request numbers in older commit messages refer to
usdRig.

## License

MIT, as usdRig. [NOTICE](NOTICE) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) list the bundled code and
fonts.
