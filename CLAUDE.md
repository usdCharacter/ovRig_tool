# ovRig

The standalone animation and rigging app for usdRig. usdRig is a submodule at
`extern/usdRig`; ovRig links the RigExec SDK it installs. See
docs/building.md and docs/architecture.md.

- Layers: `python3 tools/check_layers.py` must pass. `layers.json` lists the
  allowed crate edges, unsafe files, header includes and library links.
- Quick loop, no OpenUSD: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`; for the C++ libraries, the "Without OpenUSD" build in docs/building.md.
- Full build: `bin/build_usdrig.sh`, then `bin/build_ovrig.sh` (ctest plus the app).
- Never edit `extern/usdRig` here: engine changes go to usdRig, then move the pin.
- Interactive tools: GPU buffer first, stage last. Follow AGENTS.md, included here:

@AGENTS.md
