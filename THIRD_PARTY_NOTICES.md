# Third-party notices and provenance

The root [MIT license](LICENSE) covers ovRig's original code, documentation
and project-owned assets. It does not replace licenses or grant rights in
material owned by others.

## usdRig

[usdRig](https://github.com/usdCharacter/usdRig) is a dependency, not part
of this repository's code: `extern/usdRig` is a git submodule, and ovRig's
scene library links the RigExec SDK built from it. usdRig carries its own
license and notices, OpenUSD's among them, and its example rigs and shaders
(the Squarebit Eye shader and its MDL port included) keep their terms there.

## Bundled code

`libs/ovrigGraph/thirdparty/noodles` is this project's fork of the
[noodles](https://github.com/facebookexperimental/noodles) node-graph core,
pinned at `ff5d473f10e8c37ceaf0da11ea7cb80805bc8314`: its layout, spatial
index and link geometry, without the OpenGL renderer. It keeps Meta's MIT
license, whose text is `LICENSE.txt` beside the sources, and is not
relicensed under the root MIT. The distribution [NOTICE](NOTICE) records
these component boundaries.

ovRig draws its text in [Poppins](https://github.com/itfoundry/Poppins)
Medium, Copyright 2020 The Poppins Project Authors, under the SIL Open Font
License 1.1. `crates/ovrig-render/assets/fonts/poppins_medium_msdf.rgb`
is a distance-field atlas of its printable ASCII glyphs, cut down from the
atlas noodles distributes, and `crates/ovrig-render/src/font_data.rs`
and `crates/ovrig-types/src/font_advances.rs` are that atlas's glyph
boxes and advances. They keep the Open Font License, whose text is `OFL.txt`
beside the atlas, and are not relicensed under MIT.

ovRig's view cube labels its faces with outlines of
[Roboto](https://github.com/googlefonts/roboto) Bold, Copyright 2011
Google Inc., under the Apache License 2.0. `crates/ovrig-viewport/src/view_cube/labels.rs`
holds the outlines of the six face names; they keep the Apache License,
whose text is `ROBOTO_LICENSE.txt` beside them, and are not relicensed under
MIT.

## SDKs that are never vendored

The ovrtx and ovstage packages (NVIDIA's license), the ovstorage SDK and the
ovlive client (Apache-2.0) and NVIDIA Warp are found at build time from
paths you give (`OVRTX_ROOT`, `OVSTAGE_ROOT`, `OVSTORAGE_ROOT`,
`OVLIVE_ROOT`, `WARP_ROOT`) and are never part of this repository. The Rust
crates' own licences are listed in [docs/architecture.md](docs/architecture.md).
