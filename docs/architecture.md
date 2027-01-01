# ovRig architecture

ovRig is the standalone animation and rigging application for usdRig. It
replaces the usdview tool plugins (`plugin/rigExecUsdview`, `plugin/touchPose`,
`plugin/shapeEditor`, `plugin/usdNoodles`) with one Rust application over C++
libraries, drawn by NVIDIA's ovrtx renderer on Windows and Linux and by our own
Metal renderer on macOS. RigExec stays the only rig evaluator: ovRig consumes it
through its public API and never re-implements a mover, solver or constraint.

This page is the plan for the base architecture that lands first. It records
the decisions, the library boundaries, the folder layout and the order in which
the tools return. The [parity map](parity.md) lists where every retired tool
lands.

## Decisions

| Question | Decision |
|---|---|
| Shell | A Rust application. C++ libraries sit behind C ABIs; Rust reaches them only through `ovrig-sys`. No Kit, no Kit extensions, no Omniverse UI. |
| Platforms | Windows and Linux render with ovrtx (RTX GPU required). macOS renders with ovRig's own Metal backend. Storm and EEVEE are not used. |
| Render path | No Hydra. ovrtx loads the USD stage itself into its runtime scene store (ovstage) and takes evaluated poses as mapped attribute writes. See [Render path](#render-path). |
| Omniverse pieces | ovrtx (RTX renderer, picking, selection outlines), ovstage (the runtime scene store that plays Fabric's role for ovrtx: per-attribute change tracking and CPU/CUDA mapped writes), Warp (CUDA preview kernels, compiled ahead of time). |
| Scope | 1:1 with the retired usdview toolset, touchPose, shapeEditor and usdNoodles. |
| Workspaces | Animate (animation authoring in the viewport) and three Rig workspaces: Prim and Layer, Rig, Graph. Rig workspaces can index off the authoring mover's rigExec space. |
| Panes | The viewport and the timeline only. Every editor is an in-viewport overlay, marking menu, contextual HUD or timeline lane. |
| Input | Pen and touch are first-class; mouse and keyboard map onto the same gestures. |
| First milestone | This branch: architecture, folders, build files, API boundaries and stubs; the old tooling removed. |

## Libraries

ovRig has two kinds of library. C++ libraries own anything that talks to
OpenUSD, RigExec, a GPU API or a vendored C++ codebase. Rust crates own the
application: session state, input, the in-viewport UI, tools and workspaces.

Every C++ library publishes exactly one C header under
`libs/<lib>/include/ovrig/<name>.h`. The header is C11, holds opaque
handles, plain structs and status codes, includes only C standard headers and
`ovrig/abi.h`, and names no OpenUSD, RigExec, ovrtx, CUDA or Metal type. No C++
library includes another C++ library's headers: the application wires them
together through the shared plain types in `ovrig/abi.h`.
`tools/check_layers.py` enforces the header rule, the library links,
the Rust crate graph below and where `unsafe` may appear, all from
`layers.json`.

An exception that leaves an export or a thread ends the application, with the
work that was not saved. So every export is a `try` block that ends in
`OVRIG_GUARD` (`libs/ovrigAbi/guard/ovrig/guard.h`, private to the C++ side):
the call returns `OVRIG_ERROR` and the library's `last_error` says what was
thrown. Threads begin with `ovrig::Thread`, and callbacks from an SDK run in
`ovrig::Contained`. `check_layers.py` lists every export without a guard and
every bare `std::thread`; SDK callbacks it cannot tell apart.

### C++ libraries (`libs/`)

| Library | Public header | Owns | Links |
|---|---|---|---|
| `ovrigAbi` | `ovrig/abi.h` | The shared plain types: status, string and buffer views, path ids, ordinals, pose packets, camera, overlay draw lists, pointer samples. Header-only. | nothing |
| `ovrigScene` | `ovrig/scene.h` | The USD stage, RigExec evaluators and the background frame scheduler, the path table, rig and mover discovery with each mover's rigExec space, pose packets for the renderer, interactive overrides, and every authored edit (transactions, undo and redo, edit target, layer muting). The only ovRig library that writes to a USD layer. Built only with `OVRIG_WITH_USD`. | `rigExec`, `rigExecScene`, `rigExecMathKernels` (the brushes) (private) |
| `ovrigRender` | `ovrig/render.h` | The renderer API and its backends: `ovrtx` (Windows, Linux), `metal` (macOS) and `null` (tests, headless). Camera, pose publication, the overlay composite pass, picking, selection outlines and mapped point buffers for GPU writers. | the backend SDK, private |
| `ovrigDeform` | `ovrig/deform.h` | Display-only GPU previews written straight into renderer-mapped buffers: weight and falloff heat maps, brush previews, shape-delta previews before commit, onion tints. Warp kernels compiled ahead of time to CUBIN and launched through the CUDA driver API; no Python at run time. | Warp's native runtime, CUDA driver, private |
| `ovrigGraph` | `ovrig/graph.h` | The node-graph model, automatic layout and hit testing for graph authoring, built on the GL-free core of the noodles fork that usdNoodles used. | the vendored noodles core, private |
| `ovrigLive` | `ovrig/live.h` | Live sessions: the connection to a Live Edit service, the sessions of a stage, joining and leaving, and who is there. Knows nothing of OpenUSD; the session's layer is `ovrigScene`'s. | `ovrigAbi`; the ovlive client, private |

### Rust crates (`crates/`)

Each crate may depend only on the crates listed beside it; `check_layers.py`
reads every `Cargo.toml` and fails on any other edge.

| Crate | Owns | May depend on |
|---|---|---|
| `ovrig-types` | Rust mirrors of the `ovrig/abi.h` plain types, plus the two values that cross from one native library to another through the app: the pose packet and the overlay draw list. Keeping them here lets `ovrig-render` take a packet without depending on `ovrig-scene`. | none |
| `ovrig-sys` | Raw `extern "C"` declarations for the seven C headers, and the system clipboard's text (`clipboard`, the Win32 calls on Windows and nothing elsewhere), which `ovrig-render` passes on so tools reach it. Links the C++ libraries when `OVRIG_NATIVE_LIB_DIR` is set. `unsafe` is allowed only here and in the `native.rs` of `ovrig-scene`, `ovrig-render`, `ovrig-deform`, `ovrig-graph`, `ovrig-storage` and `ovrig-live`, which wrap these calls in safe types. | `ovrig-types` |
| `ovrig-core` | Session state: time, selection, edit target, commands and the undo stack's Rust side, the change bus. | `ovrig-types` |
| `ovrig-input` | Pointer samples from mouse, pen, eraser and touch; gesture recognizers; hotkeys and the input map. | `ovrig-types` |
| `ovrig-overlay` | The in-viewport UI system: marking menus, context menus, HUDs, full-viewport editor overlays, hit testing, layout and the overlay draw list; the multi-line text widget (`code`) and the usda lexer that colours it (`usda`); the pen in-viewport panels are drawn with (`ink`), the gear of a drag (`feel`) and the brush widgets (`studio`). | `ovrig-types`, `ovrig-input` |
| `ovrig-scene` | The `Scene` trait, its native implementation over `ovrigScene` and a null implementation. | `ovrig-types`, `ovrig-core`, `ovrig-sys` |
| `ovrig-render` | The `Renderer` trait, its native implementation over `ovrigRender`, a null implementation, and the CPU compositor (`raster`) the null renderer draws its frame with. | `ovrig-types`, `ovrig-sys` |
| `ovrig-deform` | Safe wrapper over `ovrigDeform`. | `ovrig-types`, `ovrig-sys` |
| `ovrig-graph` | Safe wrapper over `ovrigGraph`, with a Rust fallback layout for headless tests. | `ovrig-types`, `ovrig-sys` |
| `ovrig-storage` | The `Storage` trait the File menu browses, opens and saves through: its native implementation over `ovrigStorage`, a plain `std::fs` one for a build without the library, and the address helpers (parent, join, breadcrumbs, display path). | `ovrig-types`, `ovrig-sys` |
| `ovrig-live` | The `Live` trait the Live session panel connects, lists, creates, joins and leaves through: its native implementation over `ovrigLive` and a scripted fake for tests. | `ovrig-types`, `ovrig-sys` |
| `ovrig-viewport` | The viewport: camera navigation, the active tool's input routing, and composing a frame from scene, renderer and overlay. | `ovrig-types`, `ovrig-core`, `ovrig-input`, `ovrig-overlay`, `ovrig-scene`, `ovrig-render` |
| `ovrig-timeline` | The timeline, the one pane beside the viewport, and its lanes: keys, cache strip, animation layers and the docked graph editor. | `ovrig-types`, `ovrig-core`, `ovrig-input`, `ovrig-overlay` |
| `ovrig-tools` | The `Tool` trait and one module per retired tool. | everything above except `ovrig-sys` |
| `ovrig-workspace` | Workspace definitions, the workspace registry and mover-space indexing. | `ovrig-types`, `ovrig-core`, `ovrig-input`, `ovrig-overlay`, `ovrig-scene`, `ovrig-viewport`, `ovrig-timeline`, `ovrig-tools` |
| `ovrig-app` | The executable: window and event loop (the `shell` module, feature `window`), backend selection, wiring. | everything except `ovrig-sys` |

The two-implementation rule (native and null) for scene, render, deform and
graph keeps `cargo test` runnable on any machine with no C++ build, no GPU and
no OpenUSD. The `native` Cargo feature switches the app to the C++ libraries.

Third-party crates are kept to what the shell needs, each permissively
licensed: `winit` (Apache-2.0) for the window and platform input,
`softbuffer` (MIT or Apache-2.0) for presenting CPU pixels. The compositor's
text is Poppins Medium (SIL Open Font License 1.1), drawn from a
multi-channel distance-field atlas the way noodles draws its text: the median
of the three channels, scaled to screen pixels, with a gamma lift. The atlas
in `ovrig-render/assets/fonts` is cut down from the noodles one by
`build_atlas.py` beside it, and `ovrig_types::font` holds the advances so
panels measure text as it will be drawn. The view cube's face labels are
outlines of Roboto Bold (Apache-2.0), the font usdview's stylesheet gives the
plugin's cube, laid out by Qt as the plugin draws them and projected onto each
face as a filled polygon (`ovrig-viewport/src/view_cube/labels.rs`, made by
`build_labels.py` beside it).
`check_layers.py` checks only edges between
ovRig's own crates.

### The shell

`ovrig-app`'s `shell` opens one winit window and owns no app state. It turns
mouse, touch, pen and keyboard events into `PointerSample`s and `KeyChord`s
(a touch contact with an altitude angle is a pen, its force is pressure and
its altitude is tilt; Command is Ctrl on macOS), drives `App::frame` from a
monotonic clock and presents `App::present`, which lays the viewport above
the timeline strip. With the null renderer the viewport's pixels come from
the CPU compositor: a backdrop, the ground grid through the camera, the scene
dim and the overlay. ovrtx 0.7 has no window or swapchain API, only render
vars mapped to CPU or CUDA memory, so ovrigRender has a presenter of its own.
`ovrig_presenter_*` attaches it to a renderer and a native window. Each frame
it copies the frame's CUDA array into an image shared with D3D12 (Windows) or
Vulkan (Linux), orders that copy before the draw with a shared fence or
timeline semaphore, and draws the window in one pass. The shell hands it
winit's raw window handle (`App::attach_window`). `App::present_window` gives
it the timeline list, and the renderer rasterises the overlay and timeline
on the CPU into a premultiplied layer, uploaded only when it changes; the
scene dim and the blend run in the shader. The CPU path stays as the
fallback: `ovrig_render_read_color` copies the last frame back and the shell
composites with `raster::over_scene`. It is used for a renderer with no
presenter, for `--present cpu`, for headless runs and `--save`, and through
softbuffer. `raster::layer` and `raster::apply_layer` state the GPU blend on
the CPU, and a unit test holds them to that composite. The translation lives
in plain functions so it is tested without a display.

What the CPU draws, it draws in bands of rows on threads that stand by
(`ovrig-render`'s `crew`): they are started once, sleep between frames, and
the thread that asks takes bands itself until none wait, so a frame never
waits for a thread to be started (sixteen take about 2 ms to start and join
on a quiet machine and far longer on a busy one, and a frame did that two or
three times). A band is a job that owns a copy of its rows, which is what
lets a thread that outlives the call draw it with no `unsafe`; the copy is
made by the job and written back once. The overlay's bands take theirs from
the kept picture of the meshes, and `App::present` has the null renderer
draw into the window's own rows (`Renderer::read_color_at`), so of the
frame's pixels there is one copy from the meshes' picture to the window and
one to the surface. Glass reads the picture round it, so its bands share
the backdrops made from that picture (`Arc`) and the frame under it goes by
an image between. The bands are cut the same way whatever draws them and
the picture does not depend on it.

### Storage (`ovrigStorage`)

`ovrigStorage` (`ovrig/storage.h`, `libs/ovrigStorage/`) is what the File menu
opens, saves and browses through, so the app does not care where a file
lives. It links `ovrigAbi` alone and knows nothing of OpenUSD: `fetch` gives
a local path, and the scene opens the stage from it. Five operations: `stat`,
`list` (directories first, then names without regard to case), `fetch`,
`put` (with an etag or no-overwrite precondition, reported as
`OVRIG_STORAGE_PRECONDITION_FAILED` or `OVRIG_STORAGE_ALREADY_EXISTS`) and
`roots`, the places a file browser starts from.

It is built on NVIDIA's ovstorage SDK, a build-time path like ovrtx:
`OVRIG_WITH_OVSTORAGE=ON` with `OVSTORAGE_ROOT` compiles the SDK's C sources
into the library and loads its provider plugins from the package at run
time. Nothing of the SDK is in the repository. Without the option the
library still builds, `ovrig_storage_create` returns `OVRIG_UNAVAILABLE`,
and `testOvrigStorage` is not built. A plugin that does not load is left
out and listed by `ovrig_storage_backend`; local files need none.

Addresses are native paths or URLs, and `ovrig_storage_normalize` gives the
one spelling the rest uses: a file URL with an upper-case drive letter, `.`
and `..` resolved, and the file backend's own percent-encoding. The stack
is `byte_cache` over `redirect_follower` over a `router` whose children are
the backends:

* `file`: every drive that answers when the storage is created, one
  connection per drive root, and a drive that appears later on first use.
  A drive root often holds an entry nobody may stat, which fails the
  backend's whole listing, so `list` then reads the directory natively and
  leaves that entry out. UNC paths are refused: the backend does not serve
  them.
* `http`: each `http(s)` host is connected anonymously the first time an
  address on it is used. It is read-only: `stat` and `fetch` work, `list`
  and `put` report `OVRIG_STORAGE_UNSUPPORTED`. A fetched object is a file
  in the cache directory, which the cache owns.
* `huggingface`: a Hub repository (model, dataset or space) is a read-only
  root, `hf://datasets/<namespace>/<name>/`, connected the first time an
  address in it is used. `ovrig_storage_normalize` rewrites what a user
  pastes into that form: the repository page, `tree/<ref>/<dir>`,
  `blob/<ref>/<file>` and `resolve/<ref>/<file>` on `huggingface.co`,
  `www.huggingface.co` and `hf.co`, with the ref as `?revision=<ref>` unless
  it is `main`. The SDK's alias layer is not used: it does not unwrap those
  web forms, and its spellings exist only once a connection does, while the
  repository has to be read out of the address to make the connection. The
  token is the Hub tools' own (`HF_TOKEN`, else the login's token file) and
  is looked up on every request; when it changes the connection is removed
  and added again, since the plugin does not turn an anonymous connection
  into a tokened one. A repository that wants a token, or refuses the one
  found, reports `OVRIG_STORAGE_AUTH_REQUIRED` with the remedy, and reads
  after the login without a restart. `stat`, `list` and `fetch` work, LFS
  files included; `put` reports `OVRIG_STORAGE_UNSUPPORTED`. A fetched file
  sits in the cache under its content hash, with no name or extension, and
  its neighbours are not fetched with it.
* `s3`, `azure`, `gcs`, `nucleus` and `opendal` route what
  `ovrig_storage_desc_t::connections_toml` declares, in the SDK's own
  `[[ovstorage.connections]]` schema, credentials included. With
  `anonymous_cloud` the first three also read public buckets with no
  connection.

Every operation is a request the UI thread polls
(`ovrig_storage_request_status`, one atomic read) and never waits on. The
SDK's own dispatch takes locks, so the owner thread does not call it: a
request goes onto a lock-free stack that a dispatcher thread, one per
storage, drains and hands to the SDK. The SDK answers on its worker
threads; the callback fills the request's result and publishes it with a
single atomic store, and the owner reads the result only after it has seen
that store. A request is reference-counted between the owner, the queue and
the callback in flight, so it may be cancelled (the SDK's cancel token) or
released at any moment, and it is freed on the dispatcher thread, as is the
lease that keeps a fetched path alive until its request is released.

On the Rust side `ovrig-storage` puts the library behind the `Storage`
trait: `stat`, `list`, `fetch`, `put` and `roots` each return a ticket, and
`poll` says where it stands. `NativeStorage` is the library; `FsStorage` is
the same over `std::fs`, one short-lived thread a request, for a build
without the library and as what the tests run on (`FsStorage::inline`
finishes a request before the call returns). `ovrig_storage::open` picks
the library when the build has it and it starts, else plain files, with
why. Creating the storage loads the SDK's plugins, about a second the first
time, so the File tool does it on a thread of its own (`ovrig-storage`)
when a rigging workspace first draws, and looks once a frame whether it is
done; Animate never starts it. The cache and the storage's bookkeeping are
under the user's own directories (`Dirs::user`: `%LOCALAPPDATA%\ovRig\storage`
on Windows, `~/Library/Caches/ovRig/storage` on macOS,
`$XDG_CACHE_HOME/ovrig/storage` elsewhere), never in the repository.

### Live sessions (`ovrigLive`)

A live session is several people on one stage at once: each edit goes to a
layer a Live Edit service keeps, and arrives at everyone who joined.
`ovrigLive` (`ovrig/live.h`, `libs/ovrigLive/`) is the part that talks to
the service about sessions: connect to an address, list the sessions of a
stage, create one, join, leave, and who else is there. It links `ovrigAbi`
alone and knows nothing of OpenUSD.

It is built on NVIDIA's ovlive client, a build-time path like ovstorage:
`OVRIG_WITH_OVLIVE=ON` with `OVLIVE_ROOT` pointing at a client package
built against the same OpenUSD, compiler and runtime as the tree (`bin/`,
`lib/`, `include/`, `resources/`). Nothing of the package is in the
repository.

```
cmake -S . -B build -DOVRIG_WITH_OVLIVE=ON -DOVLIVE_ROOT=D:/work/ovrtx-sdk/ovlive-0.2.0-usd26.08-splines
```

Keys need a client that carries animation curves. Stock ovlive 0.2 has no
encoding for a `TsSpline`; the package above is 0.2.0 with a local patch
that adds one (wire value type 65) and makes the client refuse a value it
cannot send before its layer changes (the package's `UPSTREAM_NOTES.md`).
Its headers and plugin resources are those of 0.2.0, so ovRig builds and
runs against either; what differs is whether keys travel (below).

Without the option both libraries still build: `ovrig_live_create` returns
`OVRIG_UNAVAILABLE`, `ovrig_scene_live_supported` is false, and the panel
says the build has no live sessions. At run time the client's library
(`omni_usd_live.dll`) is delay-loaded from `$OVRIG_OVLIVE_ROOT/bin`, else
from the package the build named, so it need not be on `PATH`; its USD
plugin (`resources/plugInfo.json`, the `live:` resolver and file format)
is registered by the first `ovrig_scene_open` of the process, because USD
lists its resolvers and file formats once.

Every command is a ticket the UI thread polls and never waits on, as with
storage. ovlive's runtime takes locks, so one dispatcher thread makes every
ovlive call: the owner pushes commands onto a lock-free stack, ovlive's
callbacks push what they were told onto the same stack, and the dispatcher
publishes a whole snapshot (connection, sessions, participants, the
layer's state, finished tickets) with one atomic exchange.
`ovrig_live_poll` takes the newest. Failures carry plain words and a typed
detail: "No Live Edit service answered at localhost:50001", "The service
at … wants an access token". The token goes to ovlive and is kept nowhere
else; no log holds it.

The stage's side is `ovrigScene`'s, the only library that writes to a
layer (`ovrig_scene_join_live`, `ovrig_scene_leave_live`,
`ovrig_scene_pump_live`; `src/live.cpp`). Joining opens the session's
layer through ovlive's host API, or creates it when the session has none,
makes it the first sublayer of the stage's session layer and the edit
target. So:

* every edit goes to the live layer through the same `ovrig_edit_commit`
  path, and reaches evaluators and the renderer as any edit does;
* no file of the stage names the live layer, and Save, Save as and the
  exported copy skip it: a save while joined writes the files as they
  were. ovlive's own `save` is asked after one, which only sends what the
  layer still holds;
* leaving removes the layer and with it every opinion the session held;
  the scene's undo steps go too, since they name the layer.

ovlive hands the host its work as jobs through a dispatcher the host
supplies, with a predicate that says whether the calling thread may touch
the stage. The scene's dispatcher is a lock-free queue and the predicate
is "this thread is the scene's owner". The owner is whichever thread has
the scene: the app's frame thread, or the commit, text or save thread
while the scene is away on it. Each claims ownership as it takes the scene
and runs the queue then (`ovrig_scene_pump_live`), so a job never runs
beside another call into the stage and ovlive's threads never touch USD.
The app pumps at the start of a frame; other participants' edits arrive
there, as stage changes the views already follow, and are no undo step.
That pump is the one place a frame writes to a layer: it is ovlive's write
of someone else's edit, not the app's, and the count that guards "a frame
never writes" does not include it.

Keys travel when the client can send them. A key, a curve edit and an
animation layer's change each put a spline in the edit target, so while
joined they put it in the session's layer, as one field that holds the
whole curve. Animation layers are prims of the stage (the `AnimLayers`
scope, a mover an avar, their curves), not USD layers of their own, so
while joined a new layer, its keys and its influence are the session's
like any other edit and leave the stage with it.

Whether the client can is asked of it once, at the join
(`ProbeCurves` in `src/live.cpp`): ovlive is asked to freeze a scratch
layer that holds one spline for a creation that is never started, which
encodes every value of the layer and sends nothing. The library that is
loaded answers, wherever it came from (`OVRIG_OVLIVE_ROOT` can name
another package than the build's), and so does its
`OMNI_USD_LIVE_WIRE_SPLINES=0` switch; a marker file or a compile-time
definition would describe the package the build saw instead.
`ovrig_live_info_t::carries_curves` is the answer, and the panel says it.
With a client that cannot (stock 0.2), a spline sent would fail the
session's layer for good, so an edit that would put one in the live layer
is refused at the commit with "A live session cannot carry animation
curves" and changes nothing, as before.

Every participant needs the patched client. The session has no way to ask
what the others decode: a stock 0.2 client's layer fails (`UNSUPPORTED`)
the moment a spline arrives, and it cannot open a layer that already
holds one. Its panel says "The session's layer stopped"; the others carry
on. A Kit participant is untested. A curve travels whole, so two people
keying the same curve at once leave the last writer's curve, and undoing a
key puts back the curve as it was before that key, the others' later keys
on it included.

What the wire still cannot carry is refused by the client before its layer
changes: it posts a USD error and throws through the Sdf call.
`ovrig_edit_commit` catches that, undoes what the edit had already done,
and fails with "A live session cannot carry this edit" and what the value
was, so no edit is half applied and the session carries on. Of what ovRig
authors that is one thing: a payload arc with a layer offset (Add arc).
ovRig authors no relocates and no path expressions, and its custom data is
text. Values, prims, relationships, references, operators, weights and
subsets travel.

`ovrig-live` puts the library behind the `Live` trait, with `NativeLive`
and a scripted `FakeLive` the tests run on. The panel is the File tool's
(`file/live.rs`, File > Live session, in the rigging workspaces): the
service's address, remembered beside the storage's state once it has
answered (`live_endpoint.txt`, `localhost:50001` to start with), an access
token, Connect, the stage's sessions, a name and Create, a tap on a
session to join, the people in it, and Leave. Sessions are listed for the
stage's address as the storage spells it, so two people see the same
sessions when they open the same address; a stage with no file is told to
save first. Joining and leaving are `StageRequest`s the app runs away from
the frame, as it does a save. While joined the Edits badge reads `live`
and the session's name, the edit target cannot be moved, the live and
session layers are not edited as text, and Open is refused until the
session is left.

`testOvrigLive` runs without a service (a closed port, bad arguments, the
stub), and `testOvrigScene` joins a stand-in layer
(`ovrig_live_join_t::stand_in`) that `ovrig_scene_live_inject` plays the
other participants into, a curve among their edits; a stand-in can also
stand for a session whose client carries no curves
(`stand_in_without_curves`). No test has a service, so the client's own
answer to the probe and its refusals are not in ctest.
`smokeOvrigLiveSession` is one participant for a run by hand against a
real service, with steps that key, wait for a key and try the payload the
wire refuses; `checks/README.md` has the recipe.

## Data flow

```
              authored edits (transactions, undo)          frames at time t
 ovrig-tools ───────────────────────────────▶ ovrigScene ─────────────────────▶ pose packet
     ▲                                          │  RigExec evaluator,           (path ids, xforms,
     │ gestures                                 │  background scheduler          points, primvars,
 ovrig-input ◀── pen / touch / mouse            │                               generation)
     │                                          │ change notices                    │
     ▼                                          ▼                                   ▼
 ovrig-overlay ── overlay draw list ─────────────────────────────────────▶ ovrigRender
                                                                         (ovrtx │ metal │ null)
                                                                                 │ mapped point buffers
                                                                       ovrigDeform (Warp previews)
```

* `ovrigScene` evaluates on RigExec's own threads and keeps every RigExec rule:
  evaluation never writes to the stage, edits go through authoring
  transactions only, and a background scheduler will warm frames (see
  [Scene](#scene)).
* A pose packet carries one generation's results as plain arrays keyed by
  path id: joint and provider transforms (row-vector `double[16]`), moved
  points, and display primvars. Its generation is the RigExec publish
  generation, which becomes the ovstage ordinal.
* The renderer never sees RigExec, and the scene never sees the renderer. The
  application moves packets from one to the other.

### Commits

What a hand does goes to the picture while it is down and to the stage once it
is up, and the stage is written on a thread of its own. There are three rules:

1. **A drag reaches the renderer directly.** The rig that reads the value has
   it as an override and answers with a pose; the renderer is handed the rest
   itself (see [Ahead of the stage](#ahead-of-the-stage)). Nothing is authored.
2. **The thread that draws never waits for USD to be written.** A finished
   drag, a typed value, undo and redo leave a `Commit` on the session's
   outbox (`Session::commit`, `Session::undo`, `Session::redo`). So does what
   the session alone turns on or off (`Session::switch`): a deformer, a muted
   layer, the controls. Its dot turns at once, by `Session::switches`.
3. **The view goes on meanwhile.** Frames are drawn, the camera moves and
   panels follow it for as long as the stage takes.

At the end of a frame drawn with something on the outbox, `App::launch` moves
the whole scene into a thread, with the preview still up. The thread drops the
overrides, applies the transactions and calls `Scene::settle`, which does the
reading the edit made stale (the pose, the touch meshes, what the panels
list, and the answers that take long and that an open panel will ask for
again). An edit of nothing but the numbers a mover has for each point of a mesh
(joint weights, a painted weight, a shape's offsets) leaves the lists and those
answers as they were read: `ovrig_scene_layout_stamp` says whether an edit was
more than that, or a rig was compiled again. An edit of nothing but avar values
reads no list of prims again, and one that turns shapes on or off only puts the
shape list it has in its new order. `App::frame` asks the thread whether it is finished and takes the scene
back when it is, records the undo steps that landed and logs the ones refused.
Nothing waits: there is no lock, no channel and no join on a thread that is
still running. The scene has one owner at a time, and that owner is the only
thread that touches the stage or an evaluator; ownership moves, it is never
shared, but for the evaluators [while they compile](#compiles).

Until the scene is back a stand-in has its place (`ovrig_scene::Away`). The
frame before the scene left was drawn through a `Recording`, which passes each
question a tool asks on to the scene and keeps the answer. The stand-in gives
those answers again. A tool draws from the same questions as long as nothing
but the view changes, so the panels, handles and wires are the ones they would
have been, from where the camera now is (`Viewport::still`). A question that
was never asked is counted, and what drew without its answer asks again once
the scene is back; `expect commit away` in a script fails on one, and a test
draws every workspace both ways and compares the pixels.

Input is sorted by what needs the scene:

| Input while the scene is away | What becomes of it |
|---|---|
| Undo and redo, by key, tap or the corner | Asked for at once and carried out after the steps on their way. With a drag under way, other input before them that waits, or a stage about to go, they wait too. One of a step that is then refused goes with it (`forget_undos`), so the step before stays |
| Orbit, pan, dolly, pinch, the wheel over the scene, the view cube, a panel's grip | Happens at once |
| A brush stroke on a mesh in hand, when nothing before it waits | Begins, draws and ends at once (`Tool::goes_on`); its commit follows the one that is away |
| A press a tool claims, its moves and its release | Told to the tool at once (`Tool::claims_press`) |
| Any other press on a tool, a tap, a key, text, a command | Waits, and is played in order when the scene is back |

A press that will need the scene also raises a flag the thread looks at
between the reads of `settle`. The writing is finished and the reading ahead
is left out, so the hand waits for the edit alone. While a tool has a drag
under way nothing is sent off at all (`App::in_hand`): what was asked meanwhile
goes when the hand lets go. The scene is also sent away to ready the rigs for
[background warming](#background-warming), which nobody asked for and so waits
until the pointer and the keys have been still for half a second and no brush
has a mesh in hand (`Tool::brushes`).

### Strokes that stay in the hand

A stroke in Shape Studio on a shape, or on the own points of a mesh that the
rig leaves as it is, is no commit. (Where the rig deforms the mesh, its own
points go to the stage at pen up: only the rig can tell what they come to, and
the next stroke begins on that.) It stays with the mesh in hand, in the
session's run (`Session::stroke`, `ovrig-core/src/run.rs`), and
its undo and redo move the points in the hand and nothing else. The history
has its label at once.

`Session::write_run` sends the run to the stage as one commit (`Step::Run`):
one change of the layer, made on the commit thread, with an undo step for each
stroke. A stroke taken back in the hand is a step to redo. So undo goes on past
the write as if it had not been there. It is called

- when the work ends: the panel closes, another workspace, shape or mesh is
  taken, or the rig is put in another pose;
- by `Session::commit`, `undo` past the first stroke, and `switch`, so that
  whatever changes the stage finds the strokes there;
- when a brush is taken that works on the offsets each of several shapes has,
  as those are the stage's;
- by whatever reads the whole stage: Save, Save As, Open, the text editor,
  joining and leaving a live session. These wait for it as they do for any
  commit, and frames go on.

In a live session nothing stays in the hand: each stroke is written at pen up,
as the others see only what is in the session's layer.

Right after each stroke a thread asks the rig whether the shape can take it
(`Sculpt::trial`, `ovrig_sculpt_trial`). What it works out the write need not.
A stroke that is refused goes off the mesh at once, and into `Session::kept`;
the notice names the reason and has Leave out and Try again. The others are
written without it, and so they are when a refusal only shows at the write.
A Save then says what it is without. When a run is refused for something that
is no stroke's fault, such as a locked layer, all of it is kept and Save stops.

Strokes on points are not asked about ahead: they are written as they are.
Painted weights still commit at the end of each stroke, because the rig takes
no weights but the stage's and the character would not follow the brush. So do
the brushes that work on the offsets of several shapes at once, and the brush
of the property editor.

`ovrig-app/src/tests/walk.rs` does random work twice, once with the strokes in
the hand and once with each written at pen up, and the two stages must agree.
`OVRIG_WALK=<seed>` does one seed again. With the `native-scene` feature it also
goes over a rig with every brush of the engine.

### Compiles

A shape made with its pose and drive, copied, removed, turned on or off, any of
that undone, and a deformer switched do not compile a rig: the engine patches
the program it has (`TakeUpEdits`), which was made with room for poses to come
(`SetEditRoom`), and the commit comes back with its pose. A rig is compiled
again when shapes are combined, when a weight's nodes change, when such an edit
is undone, and for any edit on a mesh
of under some 2,000 points, where a compile is as quick. That takes seconds on
a character, so the scene does not stay away for it.
`ovrig_scene::land` only writes (`Scene::evaluate_later`), and `Scene::settle`
then begins one compile of all it wrote on a thread of the scene's own. The
scene is back when the lists are read, and usable while the rig compiles
(`Scene::compiling`): the lists say how the stage is now, the pose stays the one
before, overrides are kept for afterwards, a mesh in hand stays in hand and
another can be taken up, and what needs the rig evaluated is `Status::Pending`.
What is asked of the stage meanwhile waits on the outbox and lands together, so
that however many edits come during a compile, one more follows it.

Whether the rig evaluates with an edit is known once it is compiled. The next
errand asks (`Scene::compiled`): steps it does not evaluate with are taken back,
from the last on, and the reason is told as for a refused commit. An undo that
was asked for since is done with that.

The result of an edit shows before the compile where the compiled rig can show
it. `Scene::shapes_off` says what to hold for the mesh to be as if shapes were
off; a tool holds that in the frame of the press and commits with `release`, and
as nothing is evaluated in between, the picture stays right until the compile is
through. A shape that is off is not in the compiled rig, so turning one on, or
undoing a removal, is in the lists at once and on the mesh after the compile. A
weight held for a shape that is off is not handed to the rig, which refuses to
evaluate with a value it does not read.

What is held changes with the step it is for. A copy is held on and what it is a
copy of off, so the pose of a step with what was held before it is a wrong one,
and the first there is is drawn. A tool therefore says with a commit what is
held once it is done (`Commit::holds`), also for shapes that have no names yet
(`Held::Made`); `ovrig_scene::land` hands what the last one says to
`Scene::hold_next`, and the compile takes both up. Shape Studio works out what
is in hand after each undo, redo and act on its way from what the steps before
made and removed (`studio/coming.rs`). Once all have landed it holds what is
really in hand, so a wrong guess lasts until the next frame.

Anything else that writes to the stage has to wait for the compile, which the
thread that draws must not. So input is held during one as it is while the scene
is away, but in the workspace where shapes and weights are worked on: the tools
there write by the outbox, and its gizmo and control wires, which do not move a
rig that is being compiled, say so by `Tool::not_yet`.

That answer can be out of date by the time the work begins: the mesh in hand turns
out to be of the pose before and is opened anew. The tool then does nothing with
the press and says so by `Tool::put_off`, and the app holds it again with all
that came after it. Only a refusal that stays is said to the artist.

Still made on the thread that draws, because what follows needs the result at
once: picking a control of the half of a limb that is not in charge (the drag
that begins there has to find the limb switched, `ikfk::present`), and choosing
the edit target, which writes nothing.

On the biped, on two cores of a cloud machine and leaving out the time to put
the picture on screen, a frame of a gizmo drag takes 21 ms, some 12 of them
the rigs, and one in which nothing moves 6 ms. They took 50 and 27 ms while
the list of deformers was made again for every frame and every control wire
was tested against the character in each frame of a drag. The scene now keeps
the list until the stage changes, and a drag tests an eighth of the wires a
frame.

## Scene

`ovrigScene` is the USD adapter: the one place that holds a `UsdStage`, RigExec
evaluators and the authoring path.

| | |
|---|---|
| Rigs | Every prim with a `RigExecRoot` gets a `RigExecRigEvaluator`. Movers come from the rig's prims and its mover order, each with a role (control, joint, solver, constraint, mover, weights) and the rigExec space it is authored in: `rigExec:channelSpaces` for controls, `rigExec:space` or `rigExec:transformSpace` for compiled movers. |
| Evaluation | `acquire_pose` evaluates every rig at the scene time when something changed, shares the frame, and fills one packet: control and joint frames as world matrices (asset space times the rig parent's local-to-world), moved `points`, and the matrices a rig computes for a mesh's shader (`primvars:` values such as an eye projector's frame, taken to world space, and its dials). It returns `PENDING` when nothing is newer than the last packet. Evaluation never writes to the stage. |
| Bounds | `ovrig_scene_bounds` gives the world box around everything drawn at the scene time: every active, visible boundable prim that is not guide purpose, with a rig's moved points in place of the stage's. The viewport frames this box, on F with nothing selected and when a stage opens. The posed transforms are only controls and joints, which can all sit inside the mesh they move, so a camera aimed at their origins can end up inside it. |
| Control frames | `control_frame` returns a control's world matrix, its channel space and its channel values (translate, rotate, scale, spin, rotation order and signs), which is all the gizmo needs. |
| Other frames | `pose_at` evaluates the rigs at another time into a packet of its own and puts the displayed pose, its time and its generation back, so nothing the viewport holds changes. `ghost_layer` writes a usda layer of the rig's meshes, once per tint, for the renderer to draw those poses with: double-sided, casting no shadow, in a translucent tint. Each ghost is drawn where its pose is, as usdview's is: what is in front hides it, the character and the set included, and it tints what is behind it. It is scaled about the eye by a hair for each step from the current frame, which leaves it put on screen and only settles which of two coincident surfaces shows. Onion skin fills a cache of such poses a frame or two at a time. `set_overrides_keyed` gives the overrides a key time of their own, for an edit at another frame than the playhead's, so a motion trail's knot is edited without the playhead moving. Such a key comes with one at the scene time that holds what is there, so the pose being looked at stays as it is and only the knot moves; the edit that lands keys both (`gizmo::hold_keys`). A tap on a trail dot picks its knot (`Session::edit_frame`; the dots are tap claims, so the tap is not a pick of what is behind) and a second tap lets it go; while a knot away from the playhead is picked the gizmo sits on the control where it is at that frame, read by evaluating the rig there once and kept until the selection, the playhead or the history moves, and its drags preview and key at that frame. `pose_keyed` is `pose_at` for an edit still being dragged: the overrides count as keyed at one time and not held at every time, so each goes through its attribute's spline or samples, or through the animation layer mover that would take the key, and the pose is what the edit shows at that frame once it lands. While overrides are in force the ghosts and trails are drawn from such previews, kept apart from the cache and dropped when the drag ends, remade one a frame, the one made longest ago first, so the drag is never held up. An override that would need a new layer mover, or that its layer would refuse, shows only once it lands. |
| Overrides | `set_overrides` hands values to RigExec's interactive overrides. They change the next pose and author nothing; clearing them restores the authored pose. A bad override fails the whole call. Overrides that no rig reads evaluate none. |
| Placed prims | `ovrig_scene_placed_prims` lists the gprims, instancers and lights under a prim that its transform carries, stopping at a reset, for a drag of that transform to place in the renderer. |
| Values | `ovrig_scene_value_info` says how a value is laid out (numbers an element, elements, array or not) and its limits, for every Sdf type (`libs/ovrigScene/src/values.cpp`); numbers cross as doubles, a quaternion's real part first, a matrix row by row. `ovrig_scene_value_texts` gives the text of a token, string or asset path, or of each entry of an array; `ovrig_scene_value_choices` what it is picked from (allowed tokens, or the files beside an asset's); `ovrig_scene_value_triples` a view of a `float3` array as it is stored. `ovrig_edit_set_elements` writes some elements of an array and `ovrig_edit_set_texts` text. `ovrig_scene_prim_world` gives a prim's local-to-world with some transform ops held at other values. |
| Edits | An edit is a transaction of value, target, define and remove operations, applied through the edit target. A failing commit rolls back what it applied. Every commit is one undo step that records each touched field or time sample (and a copy of a removed prim), so undo and redo restore exactly what was there. |
| Layers | `ovrig_scene_layers` reads the root layer's sublayer tree, strongest first, with each layer's file name, parent, muted and hidden state, unsaved edits and whether it is the edit target. Muted layers stay in the tree, read on their own, so a layer index never moves; the edit target and muting take that index. Muting is session state, not an undo step: the muted layers stay open so their unsaved edits survive, and an edit target that muting turns off moves to the root layer. |
| Files | `ovrig_scene_file_layers` lists every file the stage uses (the root layer first, then its layer stack, then the rest; anonymous layers and the session layer are not files) with whether it has unsaved edits and whether a save can write it. `ovrig_scene_save_layers` saves the named ones that are dirty, each to its own file. `ovrig_scene_root_assets` counts the root layer's asset paths that are relative to it and those that name nothing. `ovrig_scene_export_root` writes a copy of the root layer, unsaved edits included, to a file, with its relative asset paths (sublayers, references, payloads, asset-valued attributes and metadata, time samples) written again for a layer kept at an anchor path; with no anchor a layer with relative paths is refused, and so is a usdz package. `ovrig_scene_adopt_root` is Save as: in one change block it writes the relative paths again for the new directory and gives the root layer the new identifier, then saves it; the stage, its prims and the undo stack carry on, the file type must stay the same, and a path open as another layer is refused. None of these is an edit or an undo step. |
| Opinions | `ovrig_scene_opinions` lists what each layer of a prim's spec stack says about it, strongest first: metadata fields, attribute defaults with their time-sample counts, connections and relationship targets, each as one clipped line, with the layer's tree index (none for the session layer and referenced layers) and whether it is the strongest of its kind and key. `ovrig_edit_clear_opinion` removes one of them from its own layer, whatever the edit target, inside an ordinary undoable edit. |
| Opinion stacks | `ovrig_scene_opinion_stacks` (`libs/ovrigScene/src/opinionStack.cpp`) lists every opinion on a prim and on each of its properties through the whole composition, strongest first, by walking the prim index's nodes in strength order and each node's layer stack: the layer, the arc that brought it (root layer, sublayer, session, reference, payload, inherit, specialize, variant) with the prim and layer that introduce the arc, the value as one clipped line, whether it wins, whether it is in the edit target, the layer's tree index when it can be an edit target, and for every opinion that loses a sentence that says to what ("Weaker sublayer than shot.usda", "A reference is weaker than local (anim.usda)"). A property nothing authors, or whose opinions are all blocked, ends with the schema's fallback as a row of its own. |
| Layer text | `ovrig_scene_text_layers` lists the layers whose text can be shown: the session layer, the layer tree and every other layer the stage uses, with whether it can be written and a revision that moves on every `SdfNotice::LayersDidChange` for it. `ovrig_scene_layer_text` exports one to usda text and, given a prim or property path, the line its spec is written on, found by walking the exported text's own nesting and not by searching for a name. `ovrig_scene_apply_layer_text` parses text into an anonymous layer and, when it parses, copies across only the specs that differ, spec by spec, inside one change block as one undo step with the label it is given; a prim's variant sets are replaced with their prim. Text that does not parse changes nothing and comes back with the parser's line, column and message (`libs/ovrigScene/src/layerText.cpp`). |
| Composition arcs | `ovrig_scene_arcs` lists the references, payloads, inherits, specializes and variant set names each layer in the tree authors on a prim, in list op order with the arm (explicit, prepend, append, delete), asset, target, layer offset and the variant selection. `ovrig_scene_arc_targets` lists the prims an arc can target, on the stage (classes only for an inherit) or in an asset resolved from the edit target. `ovrig_edit_add_arc` adds one to the edit target, creating the spec or variant set it needs, and refuses composition cycles and bad paths; `ovrig_edit_remove_arc` and `ovrig_edit_move_arc` remove or reorder one item in its own layer. All three are ordinary undoable edits. |
| Channels | `ovrig_scene_channels` lists a control's rig-namespace attributes as the avar HUD shows them: translate, rotate and scale in schema order, then its own dials, then config, each with its kind, value type, unit (the stage's length unit, scaled by `unitScaleFactor`, or degrees), whether a mover drives it, whether it is keyed, its range (the rig's `limits` in `customData`, or a default for its kind) and the schema's fallback that a reset writes. Values are read with `attribute_value`. |
| Deformers | `ovrig_scene_deformers` lists every mover whose `rigExec:moves` targets a `points` property, grouped by the prim it writes, with its type, its weight object, its composed `inputs:enabled` at the scene time and whether the session layer holds a toggle. `ovrig_scene_set_deformers_enabled` writes those toggles into the session layer and `ovrig_scene_reset_deformers` removes them; neither is an undo step. The list is kept until the stage, the time or the compiled rigs change. |
| IK/FK limbs | `ovrig_scene_limbs` finds each `RigExecIkFkMatchConstraint` with its switch, controls, joints and the channels a switch may write (those that exist, read no connection and no mover writes). `ovrig_scene_published_values` reads a double array the newest evaluation published, such as the match's `outputs:ikValues` and `outputs:fkValues`. |
| Space switches | `ovrig_scene_space_switches` finds each `RigExecSpaceSwitch` with its control, the attribute selecting its space, the spaces' labels and the control's translate and rotate channels a switch may write. The rig publishes each space's match row as `<control>.spaces:matchValues`, read with `ovrig_scene_published_values`. |
| Touch regions | `ovrig_scene_touch_regions` lists each `RigExecTouchRegion` (face regions only) under a `RigExecTouchRegions` scope with its mesh, control and colour (its own, else the scope's palette, with the scope's alpha); `ovrig_scene_touch_meshes` gives each mesh's world bounds. `ovrig_scene_touch_cast` casts a world ray against the posed meshes (rig-moved points when a rig moves them, else the stage's at the scene time) and returns the nearest face's mesh, region (none on skin off every region) and distance; `ovrig_scene_touch_faces` and `ovrig_scene_touch_outline` give a region's face centres and normals and its boundary edges in world space. The face index comes from RigExec's touchPose mesh, compiled into `ovrigScene`; no Hydra. |
| Pose interpolators | `ovrig_scene_pose_interpolators` lists every `RigExecPoseInterpolator` by name, with its rig, driver joint, pose count and whether it is on. `ovrig_scene_interpolator_poses` lists an interpolator's poses, the neutral first, with each pose's `outputs:weight`, the `RigExecBlendInput` its weight drives (found by following the blend inputs' `inputs:weight` connections), its type (whole, swing or twist) and whether it is on. Weights are read like any output, through the published values; turning a pose or interpolator off is an ordinary value edit on its `inputs:enabled`. |
| Pose readers | `ovrig_scene_pose_readers` gives each of an interpolator's poses what it measures: the frame (the driver's parent), the twist axis and a side vector across it in that frame, carried by the driver's `rest:space` rotation and then the pose's `rigExec:rotation` (RigExec's own convention: a pose sits at the rest local rotation times its delta), the twist axis in the driver's own frame, `rigExec:rotationRadius`, `rigExec:falloff`, the pose type and its switch. Nothing is evaluated: the viewport carries the frame with the published world matrices. |
| Exec stack | `ovrig_scene_exec_stack` lists the rig's operations in the order its compile settled on: the compiled movers and constraints by stack slot (`GetMoverOrder`), then every `RigExec*` prim under the rig with a `rigExec:joints` relationship that the compile did not order (the solvers, scheduled by dependency, with the joints they declare), then the operations the compile set aside with its reason. `ovrig_scene_exec_targets` gives one entry's targets. Nothing is evaluated or inferred from a type. |
| Profiling | `ovrig_scene_profile` times a rig on demand: the shown frame evaluated again with nothing changed, then frames spread across the time range, with RigExec's profiler and operation timing on for both and restored after. It reads the compiled program's shape (`GetOpGraph`: operations, longest dependency chain, clusters), the profiler's scopes (`Summarize`) and each operation's last-run time (`GetLastOpTrace`), averaged over the runs that executed it and tied to the prim its label names. Nothing is authored; the shown frame is evaluated again on the next pose. `ovrig_scene_profile_write_trace` saves the Chrome trace. |
| Animation curves | `ovrig_scene_curve` says where an attribute's animation comes from: a spline, time samples (value clips count, and stay samples), or nothing, with its key count, extrapolation, whether the edit target can take edits and whether it has tangents and whether a spline is Hermite. `ovrig_scene_curve_keys` gives each key's time, values (both sides of a dual-valued key), slopes and widths, interpolation to the next key, and whether its tangents are auto or broken; a sample is a held or linear key. A number set at a time (`ovrig_edit_set_doubles`, as a gizmo's key is) is a spline knot with auto tangents, on a spline and on a channel with no key yet; only a channel already held in time samples takes one more sample. A key set on a straight segment makes it a curve through the key that still leaves and arrives straight at its old ends, a key on a stepped one steps, and a slope set on a straight side (`OVRIG_CURVE_SET_TANGENT`) makes that side's segment a curve the same way. `ovrig_scene_curve_values` draws the curve at evenly spread times. `ovrig_edit_curve` moves keys (on whole frames, never past a still key), sets their value, inserts a key where the curve already is, deletes keys, sets tangents on either side, sets one side's slope and length (a handle drag), breaks or unifies them, sets or drops the value a dual-valued key arrives with, moves those values alone, replaces every key at once (a buffer curve swapped in), sets the curve type (Bezier or Hermite) and sets the extrapolation, as one undo step written to the edit target; samples stay samples and refuse what they cannot hold. `ovrig_scene_curve_preview` applies one such edit to a copy of the curve and gives back its keys and values, authoring nothing: it is what a drag draws until it is let go. `ovrig_scene_preview_curves` holds such edited copies for the rigs to read in place of the attributes' own animation, at the scene time and at the times `ovrig_scene_pose_at` evaluates, until it is called again; an attribute with an override shows the override. |
| Animation layers | `ovrig_scene_anim_layers` lists every `RigExecAnimLayer`, stack by stack, top first, with its stack, rig root, blend, colour, influence at the scene time (and whether it is keyed), mute, solo, lock, mover count and whether it is the stack's active layer (the one its `usdRigAnimLayers:active` customData names, else the bottom one). `ovrig_scene_anim_layer_movers` lists a layer's `RigExecFloatMathMover` children. Edits to a layer's settings and its movers' `inputs:enabled` are ordinary value edits. `ovrig_edit_anim_layer` edits the stack itself (add, remove, raise, lower, activate, blend, rename, colour, duplicate, merge down), one snapshot of the stack's spec an undo step. While a rig has layers a keyed `ovrig_edit_set_doubles` on a control's scalar avar is routed to the active layer's mover, made if need be; `ovrig_scene_attribute_value` and the control frame read such an avar as the stack's mix; and an override on it holds its movers at no weight (`libs/ovrigScene/src/animLayers.cpp`). |
| Meshes in hand | `ovrig_scene_sculpt_open` takes a mesh's points, a painted weight layer or a skin's influence from the stage for a brush, as an object of its own that goes on while the scene is away; see [Meshes in hand](#meshes-in-hand). `ovrig_edit_sculpt` lands a stroke of it and `ovrig_scene_sculpt_sync` reads what others changed. |
| Notices | A `UsdNotice::ObjectsChanged` listener marks the frame cache stale and queues change records (values, structure, rig, layers) for `poll_changes`. |
| Keys and frames | `key_times` lists the authored time samples on the given prims; `frame_states` reports each frame as empty, warming, stale or ready, and `warm` (`ovrig_scene_warm`), called once a frame, warms the timeline's frames around the playhead; see Background warming below. |

## Render path

There is no Hydra in ovRig. The reasons:

1. ovrtx 0.4 and later hand scene ownership to ovstage, which loads the USD
   stage itself, keeps per-attribute change tracking, and takes writes from
   CPU or CUDA memory at application-chosen ordinals.
   Feeding it through Hydra scene indices would add a second scene
   representation and a translation step for every pose.
2. Pose writes are the hot path. They land in ovstage once per generation,
   and Warp kernels can write preview points on the GPU without a CPU round
   trip: ovstage reads a write's source tensor straight from CUDA memory.
3. RigExec already publishes display-only results as values, not authored
   opinions, so writing them to ovstage keeps the "never write back to the
   stage" rule: ovstage is renderer state, not a USD layer.
4. The Metal backend has no Hydra delegate to reuse either; giving both
   backends the same pose-packet contract keeps one code path above the
   renderer.

`libs/rigExecImaging` (the Hydra scene indices) stays in the repository for
other hosts; ovRig does not link it.

### ovrtx backend (Windows, Linux)

| ovRig call | ovrtx and ovstage calls |
|---|---|
| `ovrig_render_create` | once per process: `ovstage_initialize`, `ovrtx_register_schema_paths`, `ovrtx_initialize`; then `ovstage_create_instance`, `ovrtx_create_renderer`, `ovrtx_attach_ovstage`; the root layer is opened into ovstage and a small layer of ours adds `/OvRig/Camera` and the `/OvRig/View` RenderProduct with an `LdrColor` var; a stage with no UsdLux light (an `ovstage_query` on `usd-prim-type`) also gets `/OvRig/DefaultLights`, a dome and a distant light |
| `ovrig_render_bind_paths` | records each path id's prim path, resolved to ovstage prims once; `publish_pose` refuses an id that was never bound |
| `ovrig_render_set_camera` / `resize` / `set_mode` | `ovstage_write_attribute` on the camera (`omni:xform`, projection, focal length, apertures, clipping range) and the RenderProduct (`resolution`, `omni:rtx:rendermode`) |
| `ovrig_render_publish_pose` | `ovstage_write_attribute` of world-space `omni:xform` matrices (`float64` 4x4, with `omni:resetXformStack` set once per prim) and per-prim `points` arrays, one query per distinct prim list. A rig's shader primvars go out as constant `float4` attributes, value `i` of `NAME` as `primvars:NAMEi`, which is how an MDL material reads them (`scene::data_lookup_float4`); the meshes that get them also get `primvars:viewer0`, the camera's position, with each camera change, because MDL does not tell a material where it is seen from and ovrtx allows its `__view_direction` lookup in emission only |
| `ovrig_render_set_ghosts` | `ovstage_population_add_usd_reference_from_string` of the ghost layer at `/OvRig/Ghosts`, replacing the last one; an empty string removes it |
| `ovrig_render_set_heat` / `write_colors` | the weight heat mesh: a layer added at `/OvRig/Heat` as the ghosts' is, and `ovstage_write_attribute` of `primvars:displayColor` (float3, colour semantic) on its mesh |
| `ovrig_render_write_points` / `write_xforms` | the two halves of `publish_pose` on their own: points and world matrices for prims outside the pose packet, which is how the ghosts are posed and set back from the eye |
| `ovrig_render_write_values` | `ovstage_write_attribute` of one attribute of one prim, laid out as population lays out its USD type (`src/valueBytes.cpp`): the number type and lanes from the Sdf type, the semantic from its role, a token as its interned id. Not taken, and so shown by a reload once they are authored: text and asset paths, and the counts and indices that are only right together. A quaternion crosses with its real part first and is stored with it last. One ovstage refuses is reported as not shown |
| `ovrig_render_map_points` / `unmap_points` | map: `ovstage_read_attributes` seeds a buffer of ours with the prim's points, in host memory or a CUDA allocation (driver API, loaded at run time); unmap: `ovstage_write_attribute` from that buffer, synced on the caller's CUDA stream. ovstage 0.4 maps arrays only on the host (`map_attribute_on_device` answers `OVSTAGE_ERROR_NOT_SUPPORTED` for them), so a mapping is ours, not ovstage's. Mapping seals pending writes first, since reads see sealed data only |
| `ovrig_render_frame` | `ovstage_advance_write_floor` to the newest ordinal, `ovrtx_update_from_stage`, `ovrtx_step_with_stage`, `ovrtx_fetch_results`, then `LdrColor` mapped to the CPU for `read_color` (skipped while a presenter takes the colour without `keep_cpu_color`) |
| `ovrig_render_read_color` | the last frame's `LdrColor` as 8-bit RGBA rows; `OVRIG_UNAVAILABLE` while a presenter takes the colour without `keep_cpu_color` |
| `ovrig_presenter_create` / `present` | with a presenter attached, `frame` also maps `LdrColor` as `OVRTX_MAP_DEVICE_TYPE_CUDA_ARRAY` with the presenter's CUDA stream as `sync_stream`; the presenter copies it into its shared image (`cuMemcpy2DAsync`), signals the imported fence or timeline semaphore, and the mapping is unmapped with that stream as `before_destroy_cuda_sync` |
| `ovrig_render_enqueue_pick` / `fetch_pick` | `ovrtx_enqueue_pick_query` with an NDC rectangle, then the `OVRTX_RENDER_VAR_PICK_HIT` output |
| `ovrig_render_set_selection` | `ovrtx_set_selection_outline_group_strings`, `ovrtx_set_selection_group_styles` |
| `ovrig_render_notify_edits` | `ovstage_population_apply_usd_changes` at a fresh ordinal; structural edits also drop the cached prim queries |
| `ovrig_render_reload_stage` | ovstage reads the stage with a USD of its own, from disk, so edits held in the app's memory (a prim deleted in the text editor) never reach `apply_usd_changes`. When prims come or go, the layers change or a value cannot be written by itself, the viewport sends the stage flattened (`ovrig_scene_flattened_text`, made on the commit thread); the backend runs `ovstage_population_reset_usd`, `apply_usd_changes`, `open_usd_from_string`, then adds the view, lights and ghost and heat layers again and rewrites the render mode, resolution and camera. The viewport then writes the shown pose back. |

ovrtx is pre-release (0.7 at the time of writing) and licensed under NVIDIA's
software license; ovRig loads it as an optional SDK (`OVRIG_WITH_OVRTX`) and
never vendors it; [ovrtx.md](ovrtx.md) covers building and running with it.
Picking runs on CUDA device 0, which ovRig's device selection must respect on
multi-GPU machines.

### Metal backend (macOS)

NVIDIA ships no macOS build of ovrtx, and no open-source library offers the same
contract (embeddable C API, a runtime scene store with mapped writes, picking
and selection outlines) on Metal. Candidates looked at:

* Strelka: an OptiX and Metal path tracer with a Hydra delegate, but no
  embeddable library API.
* Autodesk Aurora: an open-source real-time path tracer with a Hydra
  delegate; no Metal backend that we could confirm.
* Cycles: Metal support, but an offline-first path tracer.

So ovRig builds its own `metal` backend behind the same `ovrigRender` API
([metal.md](metal.md) has the call mapping, building and what is checked):

* A scene store (`backends/metal/sceneData.cpp`): the composed stage's
  renderable prims read once through our own OpenUSD (meshes, implicit
  gprims, curves as tubes, points, point instancers, every prim's
  transform, preview materials and their textures, lights), per-attribute
  buffers in shared `MTLBuffer` storage, and pose packets taken at
  monotonically increasing generations. A world matrix written to a prim
  moves what is under it.
  The ghost and heat layers are stores of their own at `/OvRig/Ghosts` and
  `/OvRig/Heat`.
* Two modes, both path traced on Metal ray-tracing acceleration
  structures refit as points move rather than rebuilt: a real-time mode,
  one path a pixel a frame denoised by MetalFX's temporal denoiser, for
  animation, and a progressive mode that accumulates. A rasteriser stands
  in on a GPU that cannot trace rays. [metal.md](metal.md) gives the
  exposure, light units and shading model.
* Picking from an id render target; selection outlines from the same
  target and a selection-group buffer, with the API's group model.
* Objective-C++ (`metalBackend.mm`, `presenterMetal.mm`) for the Metal and
  AppKit side, plain C++ for the OpenUSD side, so the backend stays inside
  `ovrigRender`, no OpenUSD and Metal types meet in one file, and the Rust
  side never touches Objective-C. The plan named `metal-cpp`; the
  Objective-C++ needs no vendored headers.
* The Metal presenter shows the frame in the window through a
  `CAMetalLayer`. The backend renders on the presenter's command queue, so
  the frame stays on the GPU with no shared image or fence.

### GPU previews and the unified loop

RigExec's unified evaluation rule forbids a second evaluator. Warp therefore
never runs a mover: rig results come from RigExec on its CPU, CUDA or Vulkan
backends. `ovrigDeform` runs only display-side kernels over buffers the
renderer maps: weight and falloff colouring while painting, sculpt and shape
deltas shown before they are committed, touchPose region heat, and onion
tints. If a mover should run on Warp one day, it belongs in RigExec as a
registered GPU backend, not in ovRig.

## Workspaces

A workspace is a saved viewport mode: which tools are on the marking menus,
which overlays and HUDs show, which timeline lanes are open, and how the
camera and selection filters behave. Switching is a hotkey (Tab, or
Shift+Tab and Ctrl+Tab, which also step on from Rig: Graph, where Tab makes a
node), a pen barrel press-and-flick, or a two-finger swipe on the workspace
ring.

| Workspace | Focus | Tools (see the [parity map](parity.md)) |
|---|---|---|
| Animate | Animation authoring in the viewport | gizmos, picker and hover picker, avar HUD, IK/FK and space match, touchPose, keying, animation layers, graph editor (overlay, or docked on the timeline), cache strip, playblast, onion skins, view cube and axis |
| Rig: Prim and Layer | Prim and layer authoring | layer stack, layer opinions (the opinion debugger), the layer text editor, composition arcs, geometry subsets, prim outliner overlay, edit-target switcher |
| Rig: Rig | Rig authoring | the text editor and the opinion debugger from File, adding operators to a mesh from its marking menu, mover and solver authoring, volume weights, weight painting and nudging, geometry subsets, shapeEditor and pose readers, deformer toggles, exec stack, profiler |
| Rig: Graph | Graph authoring | the usdNoodles graph rebuilt on `ovrigGraph` as an overlay beside the outliner: prims as nodes, properties as pins, connections and relationship targets as wires; Tab makes a node |

Mover-space indexing: in a Rig workspace, picking a mover makes its rigExec
space the workspace's frame. Gizmos orient to that space, the view can frame
it, selection filters to prims the mover reads or revises, and the exec stack
and graph overlays open scoped to it. `ovrigScene` reports each mover's space
from the compiled rig, so the index follows the rig's wiring, never a scope
name or a fixed hierarchy.

## In-viewport UI

The window's icon, in the title bar and the taskbar, is the rig's pink
axolotl on a dark tile, drawn in code (`ovrig-app::icon`) so no image file
ships.

There are two panes: the viewport and the timeline. Everything else is drawn
by `ovrig-overlay` into the overlay draw list and composited by the renderer:

* Marking menus (radial, flick-selectable, nested) are the main command
  surface. Pen barrel press, a touch long-press or a held hotkey opens one at
  the pointer. An item that is a setting (`MenuItem::staying`: the onion
  skin's toggles and counts) leaves the menu open on its ring, pinned, with
  its labels read again, so a setting can be flipped or stepped several
  times; a tap outside closes it. An item that holds more opens its
  items as a second ring round the first, which stays in place with that
  wedge marked and its own labels put away (the one under the pointer
  shows over the wheel); a third ring opens round the second the same
  way. A flick out through such a wedge opens its ring under the pointer;
  coming back onto another wedge of an inner ring, or a tap on the open
  wedge or the hub, closes the ring past it.
* A marking menu can carry a list under its wheel, as a context menu
  carries its lines (`MenuRow`): what the menu is about, and what applies
  to it. A row has a label, a short detail at its right, and an on/off dot
  or an icon at its left; a header titles a section and is never chosen.
  The list works both ways the wheel does: press, drag from the hub onto a
  row and let go, or leave the menu pinned and tap. A row that is a setting
  leaves the menu open. A row whose dot is a command of its own
  (`MenuRow::toggling`) has two targets: the dot, the row's left 44 pixels,
  and the rest of the row. Rows are 28 pixels high; two short ones marked
  `MenuRow::half` share a line. The list shows ten lines and scrolls past
  that, by the wheel and, pinned, by a drag on it, with an arrow at each
  end that has more. It sits under the wheel, or above it when the pane
  has no room below, and never off the pane. Only the first ring shows it;
  a wedge with a ring behind it does not open while the pen is on its way
  from the hub to the list. Tools fill it through `Tool::menu_rows`, after
  `Tool::menu_opening` lets them read the scene, and a row's command is
  dispatched as a wedge's is.
* Contextual HUDs follow the selection: the avar HUD beside a control, a
  space-switch chip on a mover, a layer badge on a prim with stronger opinions
  elsewhere.
* Big editors (graph editor, usdNoodles graph, layer stack, composition arcs)
  open as full-viewport overlays over a dimmed scene and close with the same
  gesture. The animation graph editor can also dock as a timeline lane.
* There are no floating windows and no docked panels.

Tools draw into the overlay draw list with points, lines, rectangles, discs,
text, icons and filled polygons (`OVRIG_OVERLAY_POLYGON`, even-odd fill with
stroked edges). A tool that draws something it means to be pressed, such as a
picker button, adds its rectangle to `Viewport::claims` while drawing. Taps and
drags that start in a claim go to the tools instead of the viewport's pick and
navigation, so a middle-drag on a picker tab fades it rather than panning;
everywhere else the viewport keeps them.

## The X on every panel

Every panel closes with an X at its top right corner. A tool does not draw
it: while drawing it adds an `ovrig_overlay::Closer` to `Viewport::closers`,
with its panel's rectangle and the command that closes it, and the host draws
the X over the panel and answers it before any tool or grip. The mark is
small and what a finger can hit is 44 points wide. A surface with no frame,
such as a picker, the node graph or the brush's strip, has the X on a bead.
Where the window's own buttons hang into the pane's corner the X is below
them. An X works while the scene is away, unless closing needs the scene.

`Closer::shown_by` names what brings the panel back, for one that no menu row
opens. Once closed, that is a "Show ..." row at the end of the marking menu
until the panel shows again. `panel.close <tool>` and `panel.show <tool>` do
both by command.

## The brush widgets

`ovrig_overlay::studio` holds what a brush tool shows: the bead by the free
hand (size, strength and three held-or-tapped buttons), the strip along the
bottom (a shape and its scrubber, or a joint and its wiggle ball), the brush
ring, the weight numbers and the notice of a refusal, for Shape Studio.
Each is told its state every frame, draws into the draw list and answers a
touch with an event; none sees the scene or does a brush's sums. Hands are
told apart by device and contact, a cancelled touch answers `Undone` or
nothing, and `Stage` carries the pane, the hand, the stroke and reduced motion.

    cargo run --release -p ovrig-viewport --example studio_shots -- <folder>

draws every state over a dark and a bright scene and times building them.

## The rigging menu

In Animate a marking menu off every control is the scene's. In the three
rigging workspaces it is about the mesh under the pen, which becomes the
selection as a control does and titles the wheel. The mesh comes before any
control there, because touch posing and the control wires are Animate's and
a click at the same place selects the mesh. One selection is kept: an
operator that is selected and moves the mesh under the pen stays the
selection, and the wheel is titled with both ("StripDqSkin on StripDq"),
so its gizmo, its weights panel and its rows are still there when the
menu is opened to reach another of that mesh's tools. `ovrig_scene_mesh_cast` casts
the pointer's ray against every drawn mesh as posed, through the touch
index and its per-pose BVH, and answers the mesh, the face, the nearest
point of that face and the position.

In Rig: Rig the wheel on a mesh is Sculpt, Add operator, Weights (Shape
Studio's, see there), Inspect (Deformers, Shapes, the exec stack and the
profiler), Gizmo, File, Playback and Workspace, from the top clockwise:
eight wedges that keep their places, so none is folded under More. Rig: Prim and Layer has Layers,
Opinions, Arcs, File, Playback and Workspace; Rig: Graph has Create node,
Frame all, Layout, Up, Node (enter, collapse or deactivate the selected
nodes), File, Playback and Workspace. The File wedge (`file`) is on every
workspace's menu: Open, Save, Save as, Edit as text, Opinions and Live
session (Animate's without Opinions), as `file.open`, `file.save`, `file.save_as`, `file.edit_text`,
`file.opinions` and `file.live`. The first four are the File tool's (see
File), Opinions opens the opinion debugger (see Layer opinions), and Live
session answers that it is not built yet. Neither panel is a workspace of
its own or on the Shift+Tab ring.

The list under a rigging wheel begins with what is the mesh's own: one
row, Subsets, with how many it has, in Rig: Rig and Rig: Prim and Layer
(see Subsets). Under it in Rig: Rig are the mesh's operators and nothing
else: under "Operators on" the mesh, every mover that writes its points, in
the order they run (`ovrig_deformer_t::ordinal`), each with its type and a
dot. A tap on a row selects the operator and opens it, one at a time, and
the menu stays; a tap on its dot turns it on or off in the session layer,
as the deformer panel's dot does. An open operator's tools are rows of
their own, set in under it, and they are the tools its type supports, read
from the scene's operator types (`ovrig_operator_type_t::capabilities`) and
never from a list of type names in the menu: Edit shapes and Firing poses
for one that adds blend shapes, which open the shape editor about that
operator (see Shape editor), and Weights for one a weight object can be
bound to, which opens the weights panel on it (see Weights). A sub-row
puts the menu away. There is no section of tools that are not an
operator's: the exec stack and the deformer panel are on the wheel, under
Inspect.

Add operator (`operators`) opens the point-mover types the scene offers,
by family, then by type. `ovrig_scene_operator_types` lists every
registered point mover from rigExec's mover registry
(`RigExecMoverHandlers`, `RigExecIsPointMover`) with what it supports, and
marks the ones a menu may add: Bind (Matrix, Skin), Relax (Delta Mush,
Smooth, Volume Correct, Wrinkle), Shape (Blend Shape, Ml, Patch) and
Simulate (Cloth). The ring is those families and one more wedge, Open
graph, which is Rig: Graph with the mesh's operators selected and framed:
the drivers (Lattice, Surface, Surface Binding), a plugin's types and
anything else whose inputs are wires are made there, so the ring never
grows a wedge a type. Choosing a type is
`Command::AddOperator`: a prim of that type beside the mesh's last
operator, with the mover schemas applied and `rigExec:moves` on the mesh's
points, ordered to run after every other operator on it, as one undo step
named "Add <type> to <mesh>"; the new operator is then selected. Relax,
Blend Shape and Cloth run on their defaults. The others need wiring (a
transform, influences, a cage, a surface, a model) before they move
anything: the compile sets them aside, the exec stack says why, the list
marks them "not run" and the mesh is as it was. A Curve mover with no
curve stops the rig from evaluating, so it is not offered.

## File

Open, Save and Save as are the File tool (`ovrig-tools/src/file.rs`), on
every workspace's menu and not on the workspace ring. Save
labels itself with what is unsaved ("Save anim.usda", "Save 3 layers"),
and the Edits badge has an `unsaved` row while anything is.

Open and Save as show the file browser (`file/browser.rs`), a panel in the
middle of the viewport over a dimmed scene, made for a pen: rows are 40
pixels high and everything is a tap. It starts in the open stage's
directory. Up, Places (the storage's roots, hidden ones left out) and one
button per directory of the trail go round; the list is as the storage
orders it, folders and USD layers (`.usd`, `.usda`, `.usdc`, `.usdz`)
bright and other files dimmed and inert, and scrolls by the wheel and by a
drag. A tap on the address opens it for a typed or pasted path or URL; what
is typed first replaces what it held. Save as adds a file name field (a tap
on a layer takes its name) and Save. While the storage has not answered
the list says "Loading..."; a failure is said in the panel. Close, Escape
and a tap off the panel put it away. While it is open the tool is modal
(`Tool::modal`): it is offered every gesture first, it claims the whole
pane, and the hotkeys do nothing. A question (unsaved edits, overwrite, a
file changed on disk, a read-only stage) covers the list with its answers
as buttons, or stands alone when no browser is open. Left, Right and Tab
light another answer and Enter gives it. The panel takes the
room it is given (`browser::panel_rect`), so another panel of the tool,
such as a text editor, can sit beside it.

The tool owns the storage and no scene. What only the scene can do it asks
of the app at the session's `StageDesk`: `ask` gives a `StageAsk` for a
`StageRequest`, and `reply` has an answer for that one alone. Requests are
carried out one after another in the order they were asked, none taking
another's place, and the app takes one at the end of the frame that drew it,
so "Saving..." is on screen first.

* **Open.** The storage fetches the address to a local path and the app
  opens that stage on a thread of its own while the one on show keeps
  drawing. When it is loaded the app drops the old renderer, makes one for
  the new stage and gives it the window again, with a new session, timeline
  and tools; the File tool moves across with its storage
  (`Host::keep_tool`), and the old stage is closed on another thread. Making
  the renderer is the one part on the window's thread: it loads the stage
  into ovrtx, three to five seconds for the examples, and the window does
  not draw meanwhile. With unsaved edits Open asks first: Save, Discard or
  Cancel. It judges that once every edit on its way has landed and the rig
  has compiled. The request names the edits the answer was about; should
  another be made before the new stage is there, the stage on show stays
  and the panel says so. So it does, under its own name, when a stage
  cannot be opened. USD shares a layer between the stages that use it, so
  a stage opened after Discard can have the discarded edits: when it does,
  the files are read to see that they can be, the stage on show is closed,
  the layers are put back to their files (`revert_layers`) and the stage is
  opened again, with the last picture held meanwhile. "Opened" is said when the new stage is on show. What is
  pressed, scrolled or commanded beside the panel while a stage loads is
  held and done on the new one; what was for the old panel goes with it.
  A stage from a URL is one downloaded file in the storage's cache,
  kept there by holding its fetch for as long as the stage is open. The
  cache names an object by its hash, with no extension for USD to tell the
  format by, so the stage is opened from a hard link to it (a copy where
  links are refused) under its own name, in a directory of the storage's
  state that goes when another stage takes its place. Layers it names by
  relative path are not fetched, and the note after opening says how many
  asset paths did not resolve.
* **Save** writes every layer file with unsaved edits, never the session
  layer or an anonymous one, on the thread commits use, with the scene away
  and the last frame held. First the storage is asked for each file's
  etag, which is compared with the one read when the stage was opened or
  last saved; when a file changed meanwhile Save asks before it overwrites.
  A stage from a URL is read-only: Save offers Save as. A file is read
  again before it is said to be saved, and its prims, values and keys
  compared with the layer's; when they differ Save says so and the layer
  stays unsaved.
* **Save as** checks the name (the root layer's own file type; an
  extension is added when none is typed), has the scene write a copy of
  the root layer to the storage's state directory with its relative asset
  paths written for the new place, and puts that at the address with
  `no_overwrite`. Something already there is reported as
  `ALREADY_EXISTS` and asked about. Then the root layer takes the new file
  as its own (`adopt_root`) and the stage carries on there. Sublayers and
  referenced files are not copied: the saved layer names them where they
  are, by a relative path from its new directory. Other layers with
  unsaved edits stay unsaved. To an address no local path reaches, a layer
  with relative asset paths is refused; one without is uploaded as a copy
  and the stage stays on its file.
* **Closing the app** (`file/leave.rs`). The window's X, Alt+F4, the
  taskbar, Ctrl+Q (`file.quit`) and Windows shutting down or signing out
  all end in `App::close`. With nothing unsaved the window goes at once.
  Otherwise the same panel asks: Save, Discard or Cancel, and the way out is
  in `Session::closing`, from `Asked` to `Agreed`. Unsaved is a layer file
  with edits, an edit, undo or redo not landed yet (`Session::holds_work`),
  input held for the scene, and text typed in Edit as text and not applied.
  The question never waits for the scene: it is asked, answered and drawn
  while an edit, a save or a compile has it, and follows what lands under
  it. It waits for a hand at work, unless the user asks twice. Save has
  everything written to the stage (`Session::write_work`), then saves as
  above, its questions included, and the app closes once nothing is unsaved;
  a stage whose file is not there gets Save as. A save that fails or is
  called off leaves the app open. Discard begins nothing more, and waits only
  for a file that is being written. What was open under the question is as it
  was after Cancel. `--script`, `--window-frames` and `--headless` end without
  it.

  winit has no event for a shutdown, so `native.rs` answers Windows'
  `WM_QUERYENDSESSION` itself: with something unsaved it gives a reason to
  wait and closes the window as the X does. The user can still have Windows
  go on ("Shut down anyway"), and a forced or critical shutdown does not
  wait: the edits are lost then. On macOS winit ends the program for Quit in
  the Dock's menu, for logging out and for shutting down, with nothing to ask
  it to wait by. Its default menu, whose Quit does the same, is left out, so
  that Cmd+Q asks.

A script taps the panel by name (`tap file row:shot.usda`, `tap file
save`, `tap file answer:0`), which presses and releases at the place
`Tool::target` gives, and waits on the storage with `until` and `require`.

Live session opens the panel that joins the stage to a session other
people edit with you: see Live sessions under Libraries.

### Edit as text

`file.edit_text` opens a layer's usda text (`file/text_editor.rs`) in a
panel docked down the viewport's left, 45% of it between 520 and 760
pixels, so the stage stays in view beside it. In Rig: Prim and Layer it
is narrower, and says how wide it is in `Session::text_dock` so the
opinions panel fits between it and the outliner. It is not modal: the
viewport, the marking menu and the other panels work as before, and the
notice moves over to the part of the viewport left clear. It opens on
the edit target; the bar at its top names the layer, with a dot while
the text is unapplied, and lists the stage's layers to change to. A
layer that cannot be edited is shown read only. Changing layer with
unapplied text is refused until it is applied or reverted.

The text is an `ovrig-overlay` `CodeEditor`: caret, selection, word and
line motion, indent and outdent, a gutter of line numbers, a scrollbar,
undo and redo of its own, find, and the system clipboard. It keeps lines
in a vector and lexes only the rows on show, carrying each line's
opening state (inside a triple-quoted string or a block comment), so a
layer of 50,000 lines scrolls and edits as a short one does. The font is
the app's proportional one, measured with `ovrig_types::font`, and the
draw list has no clip, so a row is cut by whole characters. A pen or
mouse drag on the text selects; a finger drag, the wheel and a drag on
the gutter or scrollbar scroll.

Apply (Ctrl+Enter) sends the text to the scene as a `TextRequest` the
app flies on a thread of its own, as it does a commit, and lands as one
undo step, "Edit <layer> as text"; the frame and the pointer never
write. Text that does not parse changes nothing: the line is underlined,
the message bar says where and why, and the caret goes there. Revert
takes the stage's text again. Save (Ctrl+S) applies and then runs
`file.save`. Live, off unless turned on because a half-typed layer is
mostly a parse error, applies 0.6 seconds after the last key and marks
an error without moving the caret. When the layer's revision moves under
the editor (an undo, another tool's edit) clean text is read again and
edited text asks: Keep mine or Take stage. Escape closes find first,
then asks before unapplied text is dropped. The text, caret and scroll
are kept while the workspace is Animate, where the panel is not drawn.

A script taps it by name under `text:` (`tap file text:apply`, `tap file
text:line:41`, `tap file text:layer:anim.usda`) and types with `write`.

## Picker

The picker (`ovrig-tools::picker`) reads the asset's `RigPicker` prims through
`Scene::pickers`, which `ovrigScene` fills from `ovrig_scene_picker_*`, and
`Scene::attribute_value` for the dials its switches and modes read. Each panel
is a tab in the viewport with a round handle along the top edge: tap the handle
to collapse it, drag it to move, Shift-drag to scale and middle-drag to fade it;
the knob in the bottom-right corner fades every tab. P shows or hides the tabs,
in every workspace; the rigging ones have a row for it in the marking menu.
Tapping a select button sets the selection (Shift toggles, Ctrl or the eraser
removes, Alt adds the mirror side), a drag from a button marquees, and a switch
button writes its next value through one transaction, keyed in Animate. The
tool re-reads the pickers when `Session::structure_epoch` changes, which the
workspace bumps on rig and structure edits.

Command buttons run in the app. Zero Ctrls clears every authored pose channel
(`Scene::pose_channels`: the `avars:`, `foot:`, `face:` and `spaces:`
attributes, less config channels and anything a mover writes) of the selected
controls and joints, or of every control in the picker's rig when none is
selected, with `Command::Clear` in one transaction. Clearing rather than
setting zero returns each channel to the rig's own value, so scale goes back
to 1 and a space switch to its default. Ctrl Vis hides or shows the rig's
controls with a session-layer visibility opinion through
`Scene::set_controls_visible`, so the rig's layers never change and it is not
an undo step; its box is ticked while the controls show.

## IK/FK match and switch

The rig does the matching. A `RigExecIkFkMatchConstraint` keeps the half its
switch is not on following the joints and publishes, every evaluation, the
values that half needs to drive the joints unchanged. `ovrig-tools::ikfk`
reads them through `Scene::published_values` and writes them with the new
switch value in one transaction, keyed in Animate and as rest values in the
Rig workspaces; a switch to FK also zeroes the IK solve's pin and twist.
Nothing is solved in the app. The marking menu on any control of a limb (the
switch control, the FK and IK controls, the pole, or anything under the IK
control) offers "Switch L_Arm to FK", and with several limbs selected it
switches them together as one step. A picker switch button on a limb's switch
does the same matched switch, and falls back to a plain toggle when the rig
published nothing to match with.

## Layer stack

In Rig: Prim and Layer, `ovrig-tools::layer_stack` draws the sublayer tree
in the viewport, one row per layer indented under its parent. The dot at the
left of a row mutes or unmutes the layer and everything it sublayers, and a
tap on the rest of the row makes it the edit target; the marking menu's
Anim Layers ring does the same for pen and touch. Every other workspace shows a
badge naming the edit target. A layer change bumps the session's structure
epoch, since muting recomposes the stage.

## Prim outliner

In Rig: Prim and Layer and Rig: Graph, `ovrig-tools::outliner` draws the
stage's prims at the right edge of the viewport as a tree with four columns:
name, value, set type and type. A row has a checkbox for the prim's active
state, an arrow that opens it, and a picture for its type (an Xform is its
axes; any other rig or model
root is the axolotl). A prim's properties open under its row by the toggle at the end of
its name, and the lead selection's open by themselves until its toggle
closes them. Each shows its value at the current time and where the value
comes from (fallback, default, samples, spline, clips); a connection or
relationship shows its targets. A tap selects; a click on a numeric value
opens a field, a tap there with a pen, or anywhere on the row with a finger,
opens it in the property editor (below), and a drag across one scrubs it under a preview override,
the edit leaving for the scene when the drag ends. Either is one undo step,
a key at the current time when the value is animated and the default
otherwise. The wheel scrolls, and so does a drag that starts on a property's
row, under the last row, or from a finger. A mouse or pen drag that starts
on a prim's row picks the prim up, with the selected siblings when it is one
of the selection: dropped on the upper half of a sibling's row it lands
before it and on the lower half after it, as `Command::MoveChild`
(`ovrig_edit_move_child`), which writes the parent's `primOrder` in the edit
target as one undo step named "Move X before Y" or "Move X after Y". A drop
anywhere else leaves it, and when a stronger layer's `primOrder` keeps the
prim where it was the edit is refused and the layer left as it was.
The scene side is `prim_children`, `prim_info`, `properties`,
`property_links` and `prim_types` on the `Scene` trait, backed by
`ovrig_scene_prim_children` and its siblings in `ovrig/scene.h`.

The field across its top filters the tree (Text entry): a match shows under its
parents, and Enter selects the first and opens the tree to it.

## Property editor

`ovrig-tools::munge` edits any property by moving its value with a finger or
a pen. It opens on the selection from the marking menu's "Properties" row,
and on one property from a tap: a finger's anywhere on a property's row in
the outliner, a pen's on its value there or on the avar HUD, a mouse's on a
value with no number to type. It is in every workspace and in front of the
other panels; its title carries it.

Each property is a strip 46 points tall, and the strip is the control. A drag
that sets out along it moves the value; one that sets out up or down scrolls.
A tap opens it into a pad with everything its type can do:

| Type | On the strip | On the pad |
|---|---|---|
| bool | thrown over, or tapped | a lever |
| integers, half, float, double, timecode | slides along a ruler | the ruler |
| vectors, texCoord | the number under the hand; from the name, all together | a lane an axis, and a figure: a place is carried in the plane of the screen, a rotation turned as a ball, a scale stretched, a pair slid |
| normal | as a vector | aimed on a ball |
| quaternion | turned | a ball, with a ring round it that rolls it, and four lanes |
| matrix | turned | a ball, Carry, Stretch, and every number as a cell to drag |
| colour | round its hues | a wheel, and lanes for brightness and each channel |
| token with allowed tokens, asset path | flicked through its choices; for an asset the files beside it | a drum |
| string, asset, free token | the last digits in it turn | each run of digits turns, up for more; a tap types |
| token[], string[], asset[] | | rows to drag into order, or aside to drop |
| relationship, connection | | the same rows, and a wire to pull out and let go over a prim in the viewport or a row of the outliner |
| any array of numbers | | a wave to pull on with a soft edge, a bar and two fingers to look closer, and the chosen element's own pad |
| a mesh's points | | the mesh itself |

Moving away from the line of a drag changes its gear, ten times for every 84
pixels past a still zone of 28: up is finer and down is coarser (`munge::gear`,
which the outliner's and the avar HUD's scrubs use too). Travel adds up as it
happens, so a change of gear never makes a value jump. A firm press, or J,
keeps to whole steps. An attribute's `limits` hold it: the ruler gives past
the end, the value does not. The dot at the end of a strip switches between
writing the default and keys (`Session::edit_keys`, which the outliner's Set
Type column shows and switches too). Reset clears the edit target's default,
samples and spline, or a relationship's targets.

Nothing is written while a hand is down: the value goes to the picture (see
[Ahead of the stage](#ahead-of-the-stage)) and the edit to the outbox on
release, as one undo step.

### Points in place

With a mesh's `points` open, a pen or a finger on the mesh pulls, smooths,
puffs or dents it, and a pen's eraser smooths. `munge::sculpt` sets usdRig's
Grab, SmoothPoints and Inflate brushes to do so on the mesh in hand (see
[Meshes in hand](#meshes-in-hand)). The brush keeps the size in the world it
began with. On a mesh a rig deforms the pull is made in the pose and written
at rest. The indices alone and three numbers each are written, with the same
for undo, so neither the edit nor its undo step holds the array.

### Meshes in hand

Painting weights and pulling points are one thing: a brush of usdRig's
(`rigExecMathKernels`) on a mesh that has been taken from the stage. ovRig
holds no brush, mirror, weight or shape arithmetic.

`ovrig_sculpt_t` (`libs/ovrigScene/src/sculpt.cpp`) is the mesh in hand. Opening
one needs the scene; every other call works on what it copied, on any one
thread, so a stroke begins, draws and ends while a commit has the scene. What
grows with the mesh is done in `ovrig_sculpt_prepare`, on a worker
(`ovrig_scene::InHand`). A target is a kind and a path: points, a painted
layer, an influence of a skin, or a blend shape's sample.

A stroke takes the samples since the last frame in one call
(`ovrig_sculpt_dab`) and answers with the points it changed. Ending it gives
the values before and after at those points, which
`Command::Sculpt` carries to the commit thread. There a value the stage still
has as the stroke found it gets what the stroke made, and any other gets what
the stroke added, so two strokes made one upon the other both land whichever
way the first was changed meanwhile. The scene's undo step holds the points
touched.

An influence is in hand with its whole table (`Sculpt::skin`), which a stroke
changes as it goes, and `Sculpt::aim` turns to another influence of it between
strokes without the scene. What a brush takes away from one influence or gives
it the others make up for, so such a stroke lands by whole rows: a row the
stage still has as the stroke found it becomes what was shown, to the bit, and
any other gets what the stroke added to each influence and is normalised again
by usdRig. `Brush::locked` names the influences that keep their weights, in the
preview and in the landing both.

Several influences or samples can be in hand, and are then worked on as one:
the first leads, and nothing here says how they share. Influences have the
weight they have together as their value, and usdRig shares what a stroke adds
among them as they stood (`RigExecWeightStroke`). Samples each get the same
offsets, those that together show what was drawn, whether they are on in the
pose or not; `SculptPose` has how much of each is on and which are left out and
why. The brushes that work on offsets change each sample's own, which the
stroke then carries (`SculptStroke::own`) and the landing adds as they are; one
begun before the last stroke has landed is told to wait, as nobody knows yet
what the samples have. `Sculpt::shares` and `Sculpt::neighbours` say which
influences are at some points and beside others, and `Sculpt::scaled` shows the
samples with longer or shorter offsets by one evaluation of the private rig.

`Brush::mirror` paints the other side of the mesh too. usdRig pairs the points
by the mesh at rest as it was opened, and the influences by where they rest and
what they are called; ovRig gives it the rests, composed together by usdRig's
`RigExecAuthoredGuideRestSpaces` and carried into the mesh's space, and decides
no pair. `Sculpt::mirrored` says before a stroke whether the mesh and the
influence have another side, and how many points have none.

A blend shape's sample is in hand by where it has the mesh in the pose shown:
the brush works on the posed points and the values are those. usdRig finds how
each point of the pose follows an offset of the sample
(`rigExec/api/posedShape.h`), on a private stage over the same layers and
with a rig of its own that all the rig's shapes share. It is found on a thread
of its own (`Sculpt::standing`) and no stroke waits for it: a brush needs only
the points shown. What it finds is what the landing solves the offsets with. A
pose costs the drawing thread nothing but one evaluation without the shape,
which the brushes that erase and even out offsets go by. The pose is the scene time and the
overrides the rig then has. In another one `sculpt_sync` has the sample opened
anew; `MeshInHand::standing` says that the finding goes on, and
`Sculpt::unposed` why a shape turned out not to reach the mesh. A stroke carries the pose it was made in, and its landing there
has usdRig correct the offsets until the rig shows what the brush made, then
add them (`rigExecAuthoring/shapeAuthoring.h`). `SculptResult` says which points
stay short of it. The undo step is the fields the edit changed, which moves
values and rebuilds nothing.

Opening a mesh for a brush first finds how its faces hang together and lists
its shapes, a few frames' worth. The scene keeps both, and a worker finds them
when the wheel opens on the mesh (`Scene::sculpt_ahead`). The wheel then opens
the skin and the shape under it itself, a frame apart, and the brush that is
chosen takes the one it needs (`studio/early.rs`); how a shape stands in the
pose is left until then, as edits wait for it (`InHand::early`).
What is chosen on the wheel before the shapes are listed waits for them in the
app's own queue, with all that is done after it, and is given again each frame
(`Tool::not_now`, `Scene::shapes_ready`): the drawing thread does not.

Compiling that rig takes seconds, on the first shape and after an edit that
adds, removes or renames one. So the app has it done ahead of time
(`Scene::shapes_ahead`), away from the drawing thread, when a mesh with shapes
is selected in a rigging workspace, once the hand has been still for half a
second with no menu open, and after every edit while it is. A brush for weights
needs none of it and would have its commits wait, so nothing is made ready while
one has a mesh in hand (`Tool::brushes`). The rig takes as much memory as the scene's. There is
one, of the rig last sculpted, and it is let go of (`Scene::shapes_done`) half a
minute after its mesh was last selected, unless a mesh in hand still needs it.

The private stage reads the layers an edit writes, which must not be at the
same time. Layers belong to the process, and so does the lock that keeps the
two apart (`ovrig::LayerLock` in `libs/ovrigScene/src/shapes.h`): everything here
that writes a layer holds it, so a commit waits on its own thread while a shape
is prepared, and what a live session sent waits for a later frame. An edit of
the shapes themselves has both rigs compiled again. The thread that compiles the
scene's holds the lock and has the second take the edit in beside it
(`ovrig::WarmingBeside`); the next commit waits for both, so nothing is written,
an undo least of all, before either is through ([Compiles](#compiles)). A scene
that closes waits for its compile and for the threads that warmed its frames
before it takes the lock: those yield to every other thread, and on a busy
machine whoever waited for the lock would wait for them.
A rig that was sculpted lets go of the stage under the lock, which takes a
few milliseconds, and is freed on a thread of its own without it, which takes
most of a second on a character: neither the next edit nor another scene waits
for that (`ovrig::CloseShapes`). `ovrig_scene_close` does, once it has let go of
the lock, as the process may end after it.

`Scene::shapes` lists a mesh's shapes with their weights in the pose, and
`Scene::firing` those that are on, for some points or all of them.
`Command::Shape` edits them and the poses that drive them
(`rigExecAuthoring/shapeAuthoring.h` and `poseAuthoring.h`): a shape, one at the
pose shown, an in-between, a name, a copy, a combination, a mirror. What came
of it, the new prim's path or the reason it was refused, is
`Scene::shape_result`. An edit that adds or takes prims away is kept if the
rig still evaluates, and undone by the rig's spec; one of values is undone by
its fields. An edit of several shapes, and `Command::Skin`, which takes away,
prunes, evens out, mirrors and pastes the weights of some influences over a
whole skin (`rigExecMath/weightOps.h`), is one call of usdRig's, so the stage
changes once and one undo takes it back. It does what it can: the result has an
item for each thing given, with the reason where it could not be done, and the
edit is refused only when nothing could. `Scene::pose_goal` answers the control values on the way from
neutral to a pose, for an override to show and
`ShapeEdit::GoToPose` to author. A rig changed since a pose recorded its values
falls short with them, so usdRig turns the controls until the pose is
reached (`RigExecReachPose`) and the answer has the weight it got to. That is
worked out once for a pose, away from the thread that draws when
`Switch::FindPose` asks for it, together with the weight along the way
(`Scene::pose_weights`). It outlasts edits of shapes and holds on them, as no
pose goes by a shape, but where something else reads one's weight or a pose
lies below their mover (`Scene::pose_known`).

A stroke is laid once a frame. The weights tool lays for about 8 ms of it
(`MeshInHand::lay_some`) and leaves the samples a wide brush on a dense mesh
has over to the next frames, in order; the bits are those of laying them all
at once. The frames go on with it after the pen is up and it lands when they
are through, or at once when something has to come after it (`Tool::settle`):
a press, an undo or a command.

`mesh_in_hand` in `ovrig-tools` is what the two tools share: when to open,
when to read again (`Scene::sculpt_sync`), the queue of samples and the ray
under the pen. A stroke in progress ends with nothing written when the
platform cancels it, on undo, and when the workspace, the stage or the mesh
goes.

What moved goes to the renderer by its points. `Session::heat` and
`Session::live` carry the whole array and, in `Touched`, which points changed
at which stamp:

| Backend | A stroke's frame |
|---|---|
| null | the points that changed, in the colours and in the mesh it draws (`write_colors_at`, `bend_solid`) |
| ovrtx | the whole array: ovstage writes an attribute at a time |
| Metal | the whole array, and the normals of all of it |

Measured through the app on a Threadripper 3970X with the null renderer, one
sample a frame, from the sample's arrival to the renderer having the change;
median of the frames that changed something:

| Mesh | Stroke | Points changed a frame | Sample to renderer |
|---|---|---|---|
| 100,489 points | a joint's weight, 5,000 under the brush | 2,500 | 4 to 6 ms |
| 100,489 points | pulling points | 11,000 | 4 ms |
| the biped's body, 26,276 points | a joint's weight | 170 | 3 to 4 ms |
| the biped's body, 26,276 points | pulling points | 6,500 | 4.5 to 6 ms |

A shape on 100,489 points, through the C ABI alone (`testOvrigSculpt` with a
second argument), in milliseconds: opening it in a pose 4 to 7, preparing it on
a worker 80 to 130, a dab of 5,000 points along the surface 2 to 2.6, ending a
stroke of 11,000 points 2, and landing it 10 to 15.

A hand that crosses the 100,489 points in a few frames, four long samples in
each, has a worst frame of 22 to 26 ms on the same path, against 35 ms laid
all at once.

Of that the brush itself takes about 0.8 ms for 5,000 points in a straight
line, 1.5 ms along the surface and 1.9 ms for a joint's weights
(`testOvrigSculpt <folder> 317`), which also has taking a mesh of 100,489 points in
hand at 45 ms and preparing it at 40 ms. The null renderer then draws the
picture on the CPU, which takes longer than all of it.

### Ahead of the stage

`ovrig-tools::ahead` is what the property editor and the outliner's scrub show
a value through, so every value a hand moves reaches the picture the same way:

| Under the hand | What shows it |
|---|---|
| A number a rig reads | An override (`set_overrides`): the rig's next pose |
| A transform op | The world matrix of every gprim, instancer and light it moves (`Scene::placed_prims`), read once a drag; then one question of the scene a sample |
| Any other number, token or text | The attribute's own value, handed to the renderer |
| An array | The same, copying only the elements that moved |
| A mesh's points | The one buffer the stroke works in; on a mesh a rig moves, each point where the pose has it |

`Session::live` holds these: points with a stamp, world matrices, and values
with their type and a stamp. `ovrig-viewport::live` hands the renderer what
changed since the last frame (`write_points`, `write_xforms`, `write_values`),
and what the stage says once the hand lets go. A drag of keys on the timeline
previews the curves it makes (`preview_curves`), so the character moves with
them.

How a value stands ahead of the stage depends on whose stage the renderer
reads:

* ovrtx has a stage of its own. The value is written into it, and written
  again as the stage has it when the hand lets go. The same calls carry an
  authored edit to it, and undo of one. Before, only points, transforms and
  whole reloads reached it: a light's intensity edited in ovRig changed
  nothing in the picture, and an attribute's first edit in a layer cost a
  reload.
* Metal shares the app's layers. The value goes into the session layer of
  Metal's own stage (`backends/metal/heldValues.cpp`), over the shared layers
  and invisible to the app, and the prims it is on are read again. Letting go
  removes it. That needs no other thread to be writing the shared layers, so
  nothing is handed over while the scene is away.

A value no rig reads evaluates none: dragging a light in a shot with a
character leaves the character alone.

The null renderer has no stage. It is handed the drawn meshes
(`Renderer::takes_solids`, `raster::solid`) and draws them on the CPU with
smooth normals and three lights, so a build with no GPU backend shows what is
being edited. It keeps that picture until the view or a mesh moves, since most
frames change only what is laid over it. It is not meant for a heavy scene.

Of a material it draws the base colour and the opacity, numbers or pictures. `ovrigScene` reads
them (`ovrig_scene_mesh_materials`): the material `UsdShade` computes for the
mesh and for each of its `materialBind` face subsets, with its own rules for
strength, collections, inheritance and the `preview` purpose. A
`UsdPreviewSurface` gives its `diffuseColor`, any other shader the first colour
input named as a base colour, made linear when it is authored in another colour
space. Where
a material names no colour the mesh is in its `displayColor`, and without one in
grey. An opacity
is drawn to the nearest quarter by leaving samples out, so nothing has to be
sorted and a clear cornea hides nothing.

An input that a `UsdUVTexture` gives comes with that (`ovrig_map_t`): the
resolved file, the part of it that is read, its wrap, scale, bias and colour
space, the primvar its coordinates are in and a `UsdTransform2d` between them.
Other nodes, and files of many tiles (`<UDIM>`), are left to the texture's
`fallback`. `ovrig_scene_mesh_st` gives the coordinates for each corner; a mesh
has one set, and a map that reads another is not drawn. The files are read once
each through OpenUSD's `HioImage`, on up to four threads
(`ovrig-viewport::pictures`), to at most 1024 texels a side and halved down to
one. Until one is there the material is drawn by its numbers, and no frame waits
for it. The CPU renderer reads the size that fits how
small a triangle is on screen, and cuts out what is under `opacityThreshold`.
While the view or a mesh moves it reads one texel for a pixel, nearest meshes
first and without smooth edges, so that pictures cost a frame nothing. A tenth
of a second after the last move the same picture is drawn well, by threads that
no frame waits for (`raster::rest`), and put in band by band; the next move
drops the rest. A press, a drag, a key or a scroll stops them at once
(`Renderer::give_way`), and what is not done begins again after a tenth of a
second without one; a pointer that only hovers does not. It is
given roughness and metallic too, as numbers and pictures, but draws one gloss
for everything: they are for a renderer on a GPU.

An eye's shader works its picture out itself and names no colour, but an
animator needs the gaze. A shader with an `irisRadius` and a `pupilRadius` is
taken for one (`is_eye`), and the renderer paints a plain iris and pupil of those
sizes in colours of its own (`raster::solid::Eye`). It works them out at each
sample, from where that is in the eye's own space, so their edges are fine on a
coarse mesh. Where that space is and what the rig does to the sizes come with
each pose, in the `eyeProjector` and `eyeDials` primvars such a shader reads; an
eye without a rig is on its mesh's own axes. The look is a stand-in and shares
no code with `sbe_eye`, which has a licence of its own.

The colours reach the renderer as a `Skin`: a few paints, and which of them each
triangle has. It is read when a mesh is first drawn and again when an edit
touches a material, a binding, a collection or a subset (`live::rebinds`), or
at another time for one that is animated; a pose, a stroke and an edit of a rig
leave it be. A colour or an opacity in hand is drawn before it is written. A
weight field takes the mesh over whole. "Materials", in the list under every
marking menu, switches them off (`view.materials`), which the app remembers in
`view.txt` beside the storage's state (`ovrig_tools::remembered`); a run with a
script neither reads nor writes that. The row is there only with a renderer that
is handed its meshes.

## Layer opinions

`ovrig-tools::layer_opinions` is the opinion debugger: a panel at the
right of the viewport, beside the outliner where there is one, that says
for the lead selection who wins each value and why. It is open in Rig:
Prim and Layer and opened in Rig: Rig and Rig: Graph by File > Opinions
(`file.opinions`), which also closes it; it is not modal and follows the
selection.

A row per key, the prim's own (specifier, type, schemas, arcs, metadata)
and then its properties, shows the winning value and how many opinions
there are. A tap opens the key: every opinion strongest first, each with
its layer, the arc that brought it and the prim that introduces the arc,
its value, and "Wins" or the sentence that says what it loses to; the
schema's fallback is the last row where it applies, and the edit target's
layer is marked. An x in front of each authored opinion clears it from its
own layer, whatever the edit target, as one undo step through the outbox
(`Command::Clear`); on a specifier's opinion the x removes the prim's spec
from that layer instead (`Command::RemovePrimSpec`), and the x in front of
the prim's name in the header removes its spec from the edit target. A tap
on an opinion shows its two buttons: Show in text opens the text editor on
that layer with the caret on the spec's line (`Session::text_open`), and
Edit here makes its layer the edit target. An x or a button that cannot
act is dimmed and says why when tapped: a fallback is nothing authored, the
session layer and layers reached through an arc are not edited from here,
a muted layer cannot be, and the edit target may have no spec for the
prim. In Rig: Prim and Layer the marking menu's Opinions ring still clears
the edit target's opinions.

A script taps it by name: `tap layer_opinions key:avars:rz`, `opinion:<layer>`
(or `opinion:fallback`), `x:<layer>` (or `x:<n>`, the opinion's place in the
open key), `x:prim`, `show`, `edit`, `close`.

## Composition arcs

In Rig: Prim and Layer, `ovrig-tools::composition_arcs` draws the lead
selection's arcs at the bottom left of the viewport, a header per layer and a
row per arc in list op order. A row's arrows move the arc stronger or weaker
within its list op, and its cross removes it, in the arc's own layer as one
undo step. The marking menu's Arcs ring adds an arc to the edit target and
repeats the row actions for pen and touch. Adding opens a form at the top of
the viewport that asks for one field at a time (asset, target, then offset
and scale or the variants) with suggestions to tap, checks each field with
the same rules the scene authors by (`NewArc::checked`), and has Cancel,
Next or Add, and a strongest or weakest toggle as buttons. The form takes
the keyboard while it is open, as Text entry describes.

## Avar HUD

In Animate, `ovrig-tools::avar` draws the lead control's channels as a column
of rows beside it, clear of its gizmo (to the left near the right edge), or at
the right middle of the viewport when the control is off screen. Each row shows the value at the current time with previews, its
unit and a range bar. A drag along a row's value or bar scrubs the value through
`set_overrides` and keys it at the current time on release as one undo step
(rest values in the Rig workspaces); Ctrl scrubs ten times finer and
Ctrl+Shift ten times faster, as the usdview plugin's fields did, and the
rig's own limits clamp it. Straying up or down from the row does the same for
a hand with no keys under it, as in the property editor. A click on a value
opens a text field, as Text entry describes, a tap with a pen or a finger
opens it in the property editor, and either on a switch flips it. Driven channels, config channels
and values that are not numbers are drawn dimmed and take no edits. A drag
that starts where nothing is edited (a channel's name, a dimmed row, the
panel's edge) moves the HUD; it keeps that offset from the control, for
every control after, inside the viewport. The pin, a tab under the panel's
bottom right corner, holds the HUD to its place on screen instead, whatever
is selected and wherever the control goes; a drag then moves that place and
a second tap on the pin lets the HUD follow the control again. The
marking menu's Avars ring resets the control to its rest values as one undo
step, hides or shows the HUD and puts a moved HUD back. The HUD routes gestures before the gizmo, so
a drag on it scrubs instead of starting a marquee.

## Animation layers

In Animate, `ovrig-tools::anim_layers` draws the stack of the rig the
selection belongs to at the bottom left of the viewport, top layer at the
top: colour, name, blend, Mute, Solo and Lock, and an influence bar with a
diamond when the influence is keyed. Above the rows a header has four
buttons: + adds a layer above the active one and makes it active, - removes
the active layer (a stack keeps its last), and the arrows move it up and
down. A rig with no layers shows the header alone; its first layer makes
the stack, a Scope named AnimLayers under the rig root, and replaces, where
later layers combine. A tap on a name makes the layer active, which the
stack's customData keeps; a tap on the blend letter changes the blend;
a tap on a switch flips it as one undo step, and mute and solo also set the
layers' movers' `inputs:enabled` so RigExec's live blend follows (a muted
layer is off; while an unmuted layer is soloed only soloed layers play). A
drag on the bar previews the influence and writes it on release as one undo
step, keyed at the current frame when the influence is keyed. The marking
menu's Anim Layers ring offers the same. The stack routes gestures before touch
posing and the gizmo, so a drag on it never starts a marquee.

Keys go to the active layer. The scene does it, so every tool that keys an
avar is covered: a keyed write to a control's scalar avar on a rig with
layers becomes a key on the active layer's mover for that avar, whose value
is solved so that the stack, with the layers above and below, shows the
number that was set. A layer's first key on an avar makes the mover, and a
replace layer's first key also takes in what the avar shows at every time it
is keyed below, so one key does not flatten the curve. A mover that was
turned off (`inputs:enabled`) is turned on by its key, in the same undo
step, or the key would not show. The key is refused,
with the reason, when no value can show the pose: the layer is locked,
muted, silenced by a solo or at no influence, or a full-influence replace
layer above animates the avar. The avar's own value is what the stack
blends over; rest values (the rig workspaces) still write it. A drag
previews through the avar's override with its movers held at no weight, so
the viewport shows the value the release will key. A control's key times,
which the timeline's key lane shows, take in the keys its layers hold.

A tap on a layer's swatch gives it the next colour of the palette. The
Anim Layers ring renames the active layer through a text field (the name is the
prim's displayName, so paths and connections stay), duplicates it above
itself, and merges it down: at every whole frame and every key the layer
below takes what the two show together, becomes a replace layer at full
influence and is made active, and the merged layer leaves the stack.

An input the app declines, such as a key no layer can take, is printed and
also shown for five seconds at the top of the viewport (`App::declined`).

## Shape editor

In Rig: Rig, `ovrig-tools::shape_editor` lists the rig's pose interpolators
at the top right of the viewport, under a line that counts interpolators,
poses, the poses driving a corrective, those firing and the interpolators
switched off. Each interpolator opens to its poses, the neutral first, each
with a bar for its live weight (the value the rig published this
evaluation), the corrective it drives and a switch. A tap on a name opens or
closes an interpolator and selects its driver joint; a tap on a switch turns
the interpolator or pose on or off as one undo step. Find filters as you type
by the filter every list has (Text entry, below), and Firing keeps only the poses carrying weight.
The list reads the interpolators again only when the stage's structure or
the undo history moves, and the weights every frame. It routes gestures
before the gizmo, so a drag on it scrolls.

A blend shape operator's rows on the rigging menu open the list about that
operator (`shape_editor.operator.<index>`, and `shape_editor.firing.<index>`
with Firing on): only the poses that drive one of its shapes
(`rigExec:blendInputs`), under their interpolators, with a chip that names
the operator and goes back to every interpolator when tapped. It is the
same list, narrowed: the shapes themselves are not yet listed or edited.

`shape_editor::pose_readers` draws what the poses measure, at each driver
joint under the HUD: a cone for each swing or whole pose along its twist axis
and as wide as its reach, a fan for each twist pose from the neutral's side
to its own, and a line with a dot along the driver's axis where it points
now. A pose brightens with its weight, the neutral stays dim and a switched
off pose is barely drawn. The readers sit in the driver's parent's world
frame, so they turn with the parent and stay put as the driver moves, and
keep a fixed size on screen. They follow the selection and the open rows by
default; the Shapes ring switches them to firing interpolators, all or none,
and they stay drawn while the list is hidden. Sculpting correctives comes
next.

## Control wires

In every workspace, `ovrig-tools::control_wires` draws every visible
control's wire
guide over the scene and makes the wires a picker. The guides are read from
the `guide:*` attributes of each `RigExecControl` by `ovrigScene`
(`ovrig_scene_guide_lines`, `ovrig_scene_guide_points`): the unit shape,
plane normal, scale, orient and offset are baked into control-local points,
and colour and opacity are read at the scene time, following connections.
The tool places each line with the control's posed world matrix, so the
wires follow the pose. It claims taps over each wire's padded screen bounds
ahead of touch posing: a tap within 6 px of a wire selects the nearest
control by the picker's rules, and any other tap goes on to touch posing
and the viewport. Selected wires are drawn wider and lighter. The scene
occludes the wires: each segment's middle is tested with a ray from the eye
against the posed meshes the stage draws (`ovrig_scene_touch_occluded`):
the touch meshes and every other visible mesh of the default or render
purpose, a rig's in its pose. A hidden
segment is neither drawn nor picked. The rays are cast again only when the
camera, the wires or the published pose change.

## Touch Pose

`ovrig-tools::touch_pose` makes the character itself a picker: always in
Animate, and in the rigging workspaces once it is turned on with Shift+T or
its row in the marking menu (`touch_pose.toggle`). There a tap on the skin
off every region picks the mesh, and while a panel has the mesh for its brush
the skin is left to that.
It claims taps over each touch mesh's screen bounds ahead of the viewport: a
tap on a region selects the region's control by the picker's rules (Shift
toggles, Ctrl or the eraser removes), a tap on the skin off every region
clears the selection, and a tap that misses the character goes back to the
viewport, which picks as usual. The gizmo's marquee also takes the controls
of the regions it covers whose faces look toward the camera.

Regions are lit as usdview lit them: a tint on the skin, never an outline,
and nothing at rest. The region under the pen or mouse takes its hover
colour (the scope's palette at `rigExec:touch:hilight`, else the region's
colour, brightest channel at 1), the region of the control that leads the
selection the scope's lead colour (brightest channel at 0.95, green by
default) and the regions of the other selected controls its selected colour
(0.62, grey by default); hover wins over lead and lead over selected. usdview
mixed the tint into the skin's shader. ovRig's renderer takes no shader, so
the tool fills the region in the overlay from its posed faces
(`ovrig_scene_touch_polygons`), leaving out faces turned away and faces the
character hides (`ovrig_scene_touch_occluded`). The faces that show are one
even-odd shape, so no seam runs between them, filled with
`colour * (0.45 + 0.55 * |N.V|)`, the facing averaged over the region, at
the scope's `rigExec:touch:alpha`. There are no
fades, and everything goes dark during a drag and while playing. Hidden
controls take no taps. Region painting and saving, select all, clear and
invert, the opacity and colour controls, the pointing-hand cursor, the
hover label, region heat and voice come next.

## Weights

A mover of points binds one weight object (`rigExec:weightObject`), and that
object is a tree: a `RigExecCombineWeight` folds its inputs, and the leaves
are painted values (`RigExecStaticWeight`) or placed volumes (sphere, plane,
curve). `ovrig-tools::weights` is the panel for that tree. It opens from an
operator's Weights row on the rigging menu (`weights.open.<index>`), in Rig:
Rig only, floats over the scene and moves by its header, a label or any gap
between its buttons. It is a claim, so
the view cube steps aside for it.

It opens where it is least in the way (`mesh_marks::clear_of`): of three
homes, beside the deformers' list, at the pane's right and at its left,
the one at which it covers least of the mesh's screen bounds and of the
other tools' panels, a panel counting four times what the mesh does. A
home another panel is in is tried below that panel first. The panels are
the rectangles the tools claimed in the last frame drawn, which the host
leaves on the session (`Session::panels`); the Subsets panel that Weights
takes the mesh from, or the other way about, is not counted
(`Session::mesh_panel_rect`). Once the header has been dragged the panel
stays where it was put, for every mesh after.

The scene reads the tree (`libs/ovrigScene/src/weights.cpp`) and has usdRig
edit it (`rigExecAuthoring/weightAuthoring.h`):

| | |
| --- | --- |
| `ovrig_scene_weight_tree` | the composite, root first, each node with its kind, mode, strength, invert, falloff band, shape and what an edit may set |
| `ovrig_scene_weight_field` | one weight a point: the whole composite as the rig's evaluation published it (`WeightField`), or one static node alone from its authored values |
| `ovrig_scene_points_along` | the points of the posed mesh within a radius of a hit, measured along the surface, each with its distance, and the line where the radius falls, for a brush |
| `ovrig_scene_skin_influences`, `ovrig_scene_skin_weights`, `ovrig_scene_skin_layout` | a skin mover's joints, what one of them (or all of them together) has on each point, and how many slots a point has |
| `ovrig_scene_control_frame` | also answers for a placed volume (`WeightFrame`), so the gizmo moves and turns one |
| `ovrig_edit_weight` | add a painted layer, a sphere or a plane; group, ungroup, remove; a combine's mode; strength, invert, falloff; a static node's values. Each is one undo step. The rig is evaluated before the step is kept, and an edit that stops it from evaluating is refused and rolled back |
| `ovrig_edit_skin_weights` | one joint's weight on some points of a skin mover: the table is laid out again in the scene and written as one undo step, kept only if the rig still evaluates |

A new node starts where it changes nothing: a painted layer at the fold's
identity for the combine it joins, a volume as large as the mesh. New prims
go under `<rig>/Weights`.

**Heat.** The field is drawn as colour a point on a copy of the mesh, not on
the mesh itself. `ovrig_scene_heat_layer` writes a usda layer holding the
mesh's topology with a vertex-interpolated `primvars:displayColor` and no
material, the renderer adds it beside the stage at `/OvRig/Heat` as it adds
the ghosts (`ovrig_render_set_heat`), and `ovrig_render_write_colors` writes
the colours into ovstage (`primvars:displayColor`, float3). The copy takes
the mesh's points with each new pose and is scaled about the eye by a hair,
so it stands in front of the mesh without moving on screen. The other
routes were weighed and left: writing colours on the stage's own mesh
would fight its material binding and would have to be undone exactly on
close, and an overlay drawn in screen space cannot be hidden by the body in
front of it. The copy costs one more mesh to draw; colours are sent only
when they change and points only with a new pose
(`ovrig-viewport/src/heat.rs`). A renderer that is handed its meshes draws the
mesh itself in the field's colours, one a point and not one a face
(`ovrig-viewport/src/live.rs`). `Session::heat` is the contract: a tool sets the colours and a
stamp, and names the workspace that shows them, so the field is put away
in Animate without the tool being asked. Heatmap, bands and tint are the
three displays (`guide:weightDisplay` on the root picks the first one shown;
the choice on the panel is not authored). Colours are a vertex each and
the renderer blends across a face, so on a coarse mesh a band's edge is
soft.

**What is shown.** The whole composite by default. A painted layer shows
alone, from its authored values. A volume or a combine inside the tree has
no field of its own to read back, and ovRig runs no evaluator of its own to
make one, so with one selected the panel shows the composite and says so.

**Painting.** Selecting a painted layer arms the brush and takes the layer in
hand (see [Meshes in hand](#meshes-in-hand)); the brush is usdRig's. A stroke
weighs the points within the radius by their distance along the surface,
falling off smoothly to nothing at the radius and scaled by the pen's
pressure. The brush therefore never reaches the far side of a thin part, the
other leg or a shell the hit one is not joined to. Add, Subtract and Replace
are one coat: passing over a point twice in one stroke does not pile up.
Smooth is not, and goes on as long as the brush is moved over a place; once
over evens it out by the strength, as a tap does. The
cursor is the line where the radius falls, drawn on the surface and dim where
the body hides it (`points_along`: the scene's own search, a graph joining
each point to the others of every face it is on). The colours follow the
stroke at once, written into the copy alone; the layer's values are authored
once when it ends (`Command::Sculpt`), away from the drawing thread, as one
undo step, and the next stroke need not wait for that. A stroke that changes
nothing authors nothing. Radius and strength are numbers on the panel a drag
changes. A tap on the mesh is a dab; a tap off it still picks.

**Volumes.** A selected volume is put in the selection, which gives it the
gizmo, and its two shells are drawn in the scene: fully on within the
first, off beyond the second (rings for a sphere, by its scales; its
rectangle moved along the axis for a plane). Falloff, strength and invert
are number fields: a drag previews through the rig's overrides, so the
shells and the colours follow, and authors one edit when it ends.

**Skin.** A skin mover's panel shows its envelope composite like any
other's, and under it the joints it is bound to. A tap on one draws that
joint's weights and arms the same brush on it, so a joint is painted as a
layer is: the colours follow the stroke and the table is authored once when
it ends, away from the drawing thread, as one undo step (`Command::Sculpt`;
a nudge is still `Command::SkinWeights`, `ovrig_edit_skin_weights`). The points do not
follow during the stroke: the rig takes no array override, so there is
nothing cheap to preview the deformation with, and it moves when the edit
lands. The edit carries only the points the stroke changed and the scene
has usdRig lay the table out again
(`rigExecAuthoring/weightAuthoring.h`): the joint takes the slot a point
already has for it, else an empty one, and when a point has neither every
point grows by a slot (`rigExec:elementSize`), which the panel says. With
"Keep each point's weights summing to 1" on, as it is to start with, a
point's other joints are scaled to make room; a joint that is a point's
only one stays whole, since there is nothing to give the rest to. Off, the
one joint is set and the sum is left as it falls. Instance proxies and
animated or connected weights are refused. On the biped the commit takes
about 25 ms, the rig's evaluation included.

**Selecting and nudging.** The brush has a second hand, Select, beside
Paint on the panel. A tap takes the point of the hit face nearest the
pointer and a drag every point the brush reaches along the surface, with
the same radius and the same cursor as painting; points the mesh hides
from the eye are left out unless Through is on. Shift adds and Ctrl or an
eraser removes, as New, Add and Remove on the panel do without a
keyboard, and Clear drops them. A drag may begin off the mesh, in empty
space, and takes points from where it first reaches the mesh; one begun
on a control or a gizmo handle is still that handle's. The points taken
are dots drawn over the mesh, dim where the body hides them
(`ovrig-tools/src/mesh_marks.rs`).
Falloff is None, Surface or Volume: with either of the last two the
selection reaches Reach past its points, each further point with a share
that falls smoothly from one to nothing with its distance from the nearest
point taken, measured over the mesh's joins or in a straight line
(`ovrig_scene_points_from`, one search from all the points at once in
`libs/ovrigScene/src/surface.cpp`), and the field is dimmed where a nudge
would touch nothing. While Select has points and something the brush could
paint is chosen (a painted layer, or a skin's influence), a drag of the
middle button anywhere in the view is a nudge and not a pan
(`Viewport::middle_claim`); Alt with the middle button pans as ever, and
so does the middle button with nothing taken or in Paint. Right and up
raise the weights and left and down lower them, 0.002 a pixel, which is
0.2 for 100 pixels, and a tenth of that with Shift held at the press. Each
point moves by the drag times its share and is held to 0..1. The colours
follow, the change is written by the pointer and on the panel, and nothing
is authored until the drag ends: then it is the one edit a stroke would
be (`WeightEdit::Values` or `Command::SkinWeights`), named "Nudge", and
one undo step. The panel's Nudge strip is the same drag for a pen or a
finger. The points taken are also left on the session
(`Session::picked_points`) for the Subsets panel to use. On the biped a
selecting drag and a nudge of 767 points reaching 3072 with a surface
falloff both draw at the frame time painting has (about 48 ms a frame
against 46 ms for a paint stroke in the same build, the renderer's own
frame being 20 to 25 ms of it).

**Lasso, grow, shrink and mirror.** Select has three more ways to take
points, and the Subsets panel has the same three for what it tags.

Lasso arms an outline (`ovrig-tools/src/lasso.rs`). While it is armed
the panel owns every drag that begins in the viewport off the panels
(`Session::panels`), on the mesh or not: over a control, over a gizmo
handle and over empty space alike, since the panel is in front of the
other tools while it is open and does not ask what is under the pointer.
The view cube, the history pucks and the navigation drags (Alt, the
middle and the right button) are the viewport's and come first. The
outline is drawn as it goes and closed with a thin line; when the drag
ends the points whose projection is inside it are taken (even-odd, so a
loop inside the outline is a hole), and only then are the ones the mesh
hides asked for (`touch_occluded`), and only for the points inside,
unless Through is on. New, Add and Remove and Shift and Ctrl apply as
they do to a brushed drag, and a New outline round nothing takes
nothing. Escape (`gizmo.cancel`, which the panel answers while an
outline is being drawn) drops the outline and the rest of that drag;
the lasso stays armed until its button is tapped again. A tap is not a
drag and still takes the point under it. Nothing is written by an
outline in Weights: the selection is the panel's.

Grow adds the ring round what is taken and Shrink takes the ring off
its rim (`ovrig_scene_mesh_ring`, `libs/ovrigScene/src/select.cpp`).
The ring of a point is the points an edge away from it, so not the
far corner of a quad; of a face, the faces it shares a point with; of an
edge, the edges it shares a point with. Shrink drops whatever has
something not taken in its ring, so the mesh's own border does not eat
in, and Grow then Shrink gives back what there was.

Mirror takes the images of what is taken across a plane of the mesh's
own space, X, Y or Z, in place of it, and "+ Mirror" as well as it
(`ovrig_scene_mesh_mirror`). The images come from the mesh's authored
points, never the pose: a point's image is the point nearest its
reflection, if one is within a thousandth of the diagonal of the mesh's
bounds, the lower index on a tie. The plane goes through the origin of
the mesh's space, or through the middle of its bounds on that axis when
that pairs more points, so a mesh modelled off centre still mirrors. A
face's image is the face on the images of its corners and an edge's the
edge between the images of its ends, where the mesh has one. What has
no image is left out and the panel says how many. The table is made
once for a mesh and an axis and kept by the scene, checked against a
hash of the points and the topology.

On the biped's body (26276 points, 26274 faces, 52548 edges) an outline
round the whole figure costs 53 ms for points, 55 ms for
faces and 117 ms for edges, once, when the pen lifts, the test
against the mesh for what is hidden included; drawing the outline costs
nothing that depends on the mesh. With Through on the same outline costs under a millisecond. Half
the figure's visible points, 5716, all have an image across X; the frame
that first makes the table took 98 ms and a later mirror's 64 ms, Grow's
77 ms and Shrink's 63 ms, in a view whose frames are about 45 ms.

## Shape Studio

`studio` sculpts a mesh and paints a skin's joint weights with the brush
widgets, from the Sculpt and Weights wedges of a mesh's wheel in Rig: Rig.

Sculpt moves the mesh's own points: where the rig has them, written where
they are authored, at the scene's time only if the points are keyed. What a
stroke moves is shown ahead of the stage (`Live::points`) until it lands.
On a mesh with blend shapes the wedge takes the one that moves the skin
under the menu the farthest, and the rows name the ones that are on there;
with none on it refuses, and a row sculpts the mesh itself. Erase and the
Shape ring work on a shape, and refuse without one.

A shape is sculpted in the pose shown, and a stroke goes into its sample at
the weight it has or the next above. How it stands in the pose takes the
engine seconds to find the first time; strokes are drawn meanwhile and land
once it is found. A shape on by less than 0.05 refuses and offers to be held
on or to go to its pose. Holding a combination on turns off what works its
weight out for as long, or the shapes it is of would hold it down. `road.rs` is the way there: `Switch::FindPose` has
it found off the drawing thread, the scrubber and Go to pose preview it, and
where it ends is one step: a key at the current time on a control that is
keyed, as an edit by hand is, and its value at every time on any other. A
control that something stronger holds is named. The weight shown is always the rig's own, so a
pose that is not reached says how near it got. `pin.rs` is what the scene is
held at meanwhile, including a shape held on, or off for Before.

The Weights ring is the engine's brushes (Add, Subtract, Set, Scale, Smooth, Sharpen, Average); Gradient
refuses until usdRig has it. The joint with the most weight under the menu
is the one painted, and the mesh stays in hand (see Meshes in hand) from one
joint to the next, so neither choosing one nor beginning a stroke asks the
scene for anything.

- `studio.rs` is the tool: gestures, commands (`studio.*`) and what is
  drawn. `brush.rs` is the brush in hand and what the buttons and keys make
  of it, `pen.rs` the mesh in hand and the way of a stroke over it,
  `paint.rs` the skin, `sculpt.rs` the points, `wiggle.rs` the ball, `contours.rs` the lines,
  `ruler.rs` the value for Set and Scale, `look.rs` the rings, dots and pill.
- Several joints or shapes can be in hand, and what works on one works on
  all. `many.rs` gathers joints: Pick and a slide over the skin, taps, or a
  line round the dots from off the skin. `listing.rs` is the list card
  (`ovrig_overlay::studio::List`) for both: a slide down the circles takes
  rows, one down the switches locks joints or holds shapes off to look,
  which writes nothing. Its rows are made again only when what they show is
  another.
- `acts.rs` is what the wheel and its rows do to all in hand, opened by the
  strip's name, a row's right press or a hold. An edit of many is one
  command and one step. What it did is said in the frame it is asked for,
  with an Undo; what could not be done to some is said once it has landed.
  The scale ruler shows the mesh with the scaled
  offsets (`Sculpt::scaled`) before they are written; how they reach the mesh
  is measured on a thread of its own (`Sculpt::scaled_ahead`), begun when the
  wheel opens. Locks are the hand's
  own, so their Undo puts them back and no step is taken.
- `points.rs` takes points of the mesh with the gestures of Pick, while a
  shape is in hand. Clear, Scale and Paste then act on those alone, as in
  mix, and their rows and notices say on how many; the rest is of the whole
  shape, and strokes go anywhere. They are `Session::picked_points`, which
  the weights brush and the subsets use too. While there are any the strip
  has their count and an X.
- Every press is answered in the next frame. What takes the rig a while comes
  after the answer: turning off and deleting are said in one frame and shown on
  the mesh in the one after (`Scene::shapes_off`), and an undo or a redo is
  named as it is asked for (`Session::turning`), with the mesh as it stood
  there if it was seen there (`recall.rs`): a shape's points, or a skin's
  weights and the points they pose (`ViewState::points`). Of a step only the
  points it changed are kept, 32 steps and 16 MB each of weights and of points
  at most; what is not kept is shown when the stage has it. While a rig
  compiles, strokes that have landed stay in front of the pose from before them, and a shape just
  made or turned on is getting ready rather than too little on to sculpt.
- What an act that makes shapes takes from the hand is kept with what it puts
  there (`handed.rs`), so its undo has the one in hand again and a redo the
  other. A copy is driven by nothing: it is held on, and its original hidden,
  until it is let go of or something else is taken.
- A stroke on several shapes gives each the same change, shared so that the
  mesh ends as it was drawn, one that is off here included; those that a
  stroke cannot go into are named. Erase, Smooth shape and Amplify work on
  each one's own offsets, so one begun before the last stroke has landed is
  held until it has. Several joints are painted as their sum, and those of
  them that are locked keep what they have.
- A stroke is one `Command::Sculpt`. Its weights, its locks, its other side
  and the rows summing to one are the engine's; the tool shows what comes
  back. Locked joints are the session's own and are not written. A stroke
  that changed nothing says so; a brush smaller than the faces under it
  takes the nearest point.
- A finger draws until a pen has been seen, and after that only turns the
  camera, as any drag off the skin does. A second finger just after the
  first takes its stroke back (`Tool::takes_back`). Undo during a stroke
  drops it and no step.
- The bead's buttons hold for as long as a finger is on them, or stay on
  after a tap: Smooth, Opposite and Pick, or Shift, Ctrl and D.
- The ball turns the control nearest the joint through
  `Scene::set_overrides`, which writes nothing, and puts it back exactly. It
  is held still during a stroke, which stays on the pose it began on.
- While the brush is in hand (`Session::mesh_panel`) the panels that open by
  themselves about a mesh stand aside, and a right press on the skin opens
  the brush's own wheel (`Tool::menu_instead`) with a row back to the rig's.

The weights panel (see Weights) is still the way to envelopes, weight
objects and their layers, to choosing and nudging points, and to painting
without keeping the sums.

## Subsets

A `UsdGeomSubset` names some of a mesh's faces, points or edges.
`ovrig-tools::subsets` lists and edits them. The rigging menu on a mesh
has a Subsets row saying how many it has, in Rig: Rig and Rig: Prim and
Layer; it opens a panel that floats, opens clear of the mesh and moves by
its header as the weights panel does. A filter over the list (Text entry)
narrows it, and Enter takes the first subset it keeps. One of the two has the mesh at a
time (`Session::mesh_panel`): opening either closes the other.

| | |
| --- | --- |
| `ovrig_scene_subsets` | the mesh's active `UsdGeomSubset` children in order: name, element type, family, the family's type on the mesh, the index count, and what is wrong with it in plain words: indices that name nothing of the mesh, elements two subsets of an exclusive family share, elements a partition leaves out, each counted, and otherwise whatever `UsdGeomSubset::ValidateFamily` says |
| `ovrig_scene_subset_indices` | a subset's indices at the scene time |
| `ovrig_scene_mesh_materials` | the materials bound to a mesh and its face subsets, their base colours and opacities, and which each face has |
| `ovrig_scene_mesh_topology`, `ovrig_scene_mesh_points` | the faces as the mesh's own points, and where the newest pose put them |
| `ovrig_scene_mesh_cast` | also answers the edge of the hit face nearest the hit, as two points |
| `ovrig_scene_mesh_ring`, `ovrig_scene_mesh_mirror` | a set of points, faces or edges grown or shrunk by a ring, and its images across a plane with how many have none (see Weights) |
| `ovrig_edit_subset` | create, set indices, rename, delete, set a subset's family, set a family's type on the mesh; each one change of an undo step, authored through `UsdGeomSubset` in the edit target (`libs/ovrigScene/src/subsets.cpp`) |

Each subset has a colour from a list of eight, by its place. Faces are
filled: the heat mesh (see Weights) takes a colour a face instead of a
point (`Heat::per_face`, a uniform `primvars:displayColor`), so a face is
flat to its edges and nothing is written to the stage to draw it; a face
in two shown subsets has the later one's colour, or the active one's. Edges are lines and
points are dots drawn over the scene from the posed points, dim where the
mesh hides them. The eye on a row puts that subset away.

The copy covers the mesh while the panel is open, grey where no shown
face subset is, so the mesh's own material is not seen under it. The
panel's first row changes that. Texture takes the copy off: the mesh
shows as it is rendered, and the face subsets are drawn over it from the
posed points, each face a see-through polygon in its subset's colour.
Wire outlines every face over either. Both draw the faces the eye can
see, a face being seen while the mesh hides not all of its corners (one
ray a point, cast again when the eye or the pose changes), and neither
is an edit. Frame, which is also F while the panel is open, aims the
camera at what the active subset holds, or at the mesh while it holds
nothing: the tool leaves the points in `Session::frame_points` and the
viewport frames them when it next draws, as closely as they are small
(`OrbitCamera::frame_points_close`), where selected prims are never
taken to be under a unit across.

A tap on a row makes it the active subset, and a tap or a stroke on the
mesh then tags what is under the pointer into it, or out of it with
Remove, Ctrl or an eraser. Faces and points are taken as far as Radius
reaches along the surface (`points_along`; a face is in when all its
points are), and with the radius at nothing, as it starts, one face or
the nearest point; an edge is the nearest edge of the face under the
pointer. What is drawn follows the stroke; the indices are authored once
when it ends, away from the drawing thread, as one undo step ("Tag 12
faces in cap"). "Use N pts" tags from the points last taken in the weights
panel: the points themselves, the faces all of whose points were taken, or
the edges both of whose points were. Lasso, Grow, Shrink, Mirror and
"+ Mirror" are the weights panel's (see Weights), on the active subset's
elements: an outline takes the faces and the edges any part of which is
inside it on screen (a corner inside it, a side that crosses it, or the
outline all within a face; `lasso::touched`) and the points themselves,
the visible ones unless Through is on, a face or an edge being visible
while the mesh hides not all of its points; it tags with Add and
untags with Remove, Ctrl or an eraser, there being no New here. A drag
begun beside the mesh, with Lasso off, is a box that takes what an outline
of its shape would, where the gizmo's marquee over the prims used to be;
Escape drops it. Each
outline, ring and mirror is authored once as one undo step ("Tag 7 faces
in cap by lasso", "by a ring", "across X"), and one that changes nothing
authors nothing. Grow and Shrink are also > and <. A second tap where
one has just landed, on the same face, edge or point within 0.45 s and
8 px, takes the loop through it (`ovrig-tools::mesh_loops`, from the
faces alone), into the subset or out of it as the tap would, as one
step ("by a loop"): an edge's loop goes on through each point four
edges meet at to the edge there that shares no face with it, and a
border edge's is the border; a point's is the points of the loop of the
edge by it; a face's is the row of four-sided faces across the edge
nearest the pointer, or across the edge it shares with the face tapped
before it when the two are side by side. Clear empties the subset and
Invert puts what it does not hold in place of what it does ("by
inverting"). A row dragged onto another row pours its subset into that
one ("Tag 5 faces in brim from cap"), which becomes the active one, when
the two hold the same kind of element and are in the same family or both
in none, and says why not otherwise; in a family that keeps its members
apart that takes the elements out of the first. The eye's column still
drags the list along. A second tap on a row opens its name to be typed
over, as Rename does. + Faces,
+ Edges and + Points make one, named in a field (blank for faces1, edges1,
points1); Rename, Family and Delete act on the active one. A family is a
name typed in; with one, the row of types (Partition, No overlap,
Unrestricted) sets `familyType` on the mesh, and the line under the list
says what is wrong with it, a partition that leaves faces out for one.
Tagging into a family whose type keeps its members apart takes the
elements out of the family's other subsets in the same undo step.

An edge is two point indices, the lower first, and the pairs are sorted:
the encoding `UsdGeomSubset` gives `elementType = "edge"`, read and written
through its API and never by hand, so `GetUnassignedIndices` and
`ValidateFamily` agree with it (`libs/tests/testOvrigSubsets.cpp`).
Indices are authored at the default time. Delete removes the prim where the edit
target alone defines it and deactivates it there otherwise; Rename needs
the edit target to be its only definition. On the biped's body (26276
points, five material subsets over 26274 faces) the panel open costs
about 4 ms a frame over the same view without it, and a stroke of faces,
edges or points draws at 46 to 48 ms a frame, the frame time of a paint
stroke.

## Deformer toggles

In Rig: Rig, selecting a mesh or one of its deformers makes
`ovrig-tools::deformer_toggles` list the mesh's deformers in the order they
run, in the card the studio lists joints and shapes in
(`ovrig_overlay::studio::List`), at the left of the viewport. An eye turns a
deformer on or off, a circle takes it in hand, and a slide down either column
does so to every row it passes. A right press or a hold on a row opens the
wheel on what is in hand: off or on, only these, the others on, select,
weights, and the acts on the whole mesh. The filters show those that are off,
in hand, or changed from the asset. The rows are made again only when
something they show is another, and a toggle shows at once, before the stage
has it (`asked`). The card leaves its place to a brush of the studio's.
Toggles live in the session layer, so the asset never changes and closing the
stage throws them away. While any toggle is held and the card is not up,
Rig: Rig and Animate show a badge counting them, and the marking menu offers
the reset.

## Space match and switch

A `RigExecSpaceSwitch` re-expresses its control's avars in the space its
selector picks, so a plain switch moves the control. The rig publishes, every
evaluation, `<control>.spaces:matchValues`: six values (translate, rotate) per
space that keep the control where it is in that space. `ovrig-tools::space_switch`
writes the new selector value and that space's row on the writable channels
in one transaction, keyed in Animate and as rest values in the Rig
workspaces. Scale is never written. The marking menu on the lead control
offers a Space ring with one item per labelled space and the current one
marked, and the chip beside the control names its space and the rigExec
space its mover evaluates in.

## Exec stack

`exec_stack` lists the rig's evaluation order at the bottom right of the
viewport in Rig: Rig, from an Exec stack ring on the marking menu. It shows
what `ovrig_scene_exec_stack` reports and infers nothing: compiled movers and
constraints by slot, solvers marked `dep` with the joints they declare, and
the operations the compile set aside, marked `off` with its reason. When the
workspace is indexed off a rigExec space, the list keeps the entries authored
in that space, the space itself and those writing under it. The type groups
of the old panel come back as a filter chip, find keeps rows whose type, name
or targets match the filter every list has, and a tap on a row selects its prim so the other
tools follow. A drag over the rows scrolls them; a drag from the summary
line, or from the bar between the find box and the chip, moves the panel,
which stays whole inside the pane. The list reads the stack again when the stage's structure, the
undo history, the rig or the indexed space moves.

## Profiler

`profiler` measures only when asked, from the Profiler ring, because a
measurement evaluates the rig a few dozen times. The panel at the bottom left
of Rig: Rig gives both workloads as a median with best and worst, the
program's shape, then the operations slowest first or the profiler's scopes
costliest first. The report stays with the scene (`Scene::last_profile`), so
the exec stack shows each entry's time from the same measurement without the
two tools talking to each other. The thread count covers recorded scopes
only: per-point kernels split their work inside one scope.

## Graph editor

`graph_editor` opens over the whole viewport in Animate (G, or Graph editor
on the marking menu), the scene dimmed beneath and the timeline live below.
It shows the editable channels of the selected controls that have keys, each
in its axis colour, and with each the curve every animation layer keys the
channel with, named for the layer (the first button of the bar, All layers
or Active layer, and Options show the active layer's curves alone), sampled from the engine (`Scene::curve_values`) so what
it draws is what USD evaluates. Taps select keys, drags move them on whole
frames, a drag from empty space draws a marquee, two fingers or Alt pan and
zoom; A and F frame, I keys, Delete removes. A second tap on a curve keys
it at the whole frame there. A bar at the plot's top right switches the
curves between Bezier and Hermite (those with selected keys, else every
shown one), sets the selected keys' tangent type, the side a type goes to (both, in or
out) and breaks or unifies them; T steps to the next type and B breaks or
unifies. The Graph ring sets tangents,
breaks and unifies them and sets extrapolation. It comes first in the
routing order while open, so the gizmo's marquee and touch posing stay out
of its way. Splines carry tangents and extrapolation; time samples move, key
and delete and stay samples.

Selected keys on spline curves show their tangent handles, each as long as
its tangent is wide, so a handle's end is a point of the curve's own
control polygon. A drag on an end sets the side's slope and, with weighted
handles on (the default), its length; a unified key's other side turns with
it, and Shift holds the handle to 45-degree steps on screen. The key row's
Frame, Value and Pre fields show what the selected keys share and take a
typed number; Pre makes keys dual-valued, and a dual key draws a second
mark for the value it arrives with, which drags on its own.

A drag authors nothing until it is let go: each move asks
`Scene::curve_preview` what the edit would make of the curve and draws that,
and hands the same edits to `Scene::preview_curves`, so the rigs read the
edited curves at every time and the pose, the ghosts and the trails follow
the drag; the release applies the edit as one undo step and drops the
preview as it lands. A motion trail's tangent handles preview the same way. The editor reads
its curves when the selection or the undo history moves (and every
`STALE_FRAMES` frames, for an edit the history never saw), not every frame,
and keeps each curve's sampled values until the curve or the view changes.

With Active layer on, a channel is replaced by the curve the active
animation layer holds for it (`layer_curve_path`: the layer's mover for
that avar, `inputs:value`), so keys land on the layer and not on the
blended result. Buffer curves keep each curve as it was before the editor
first changed it; they draw grey beneath the curves and Swap exchanges the
two (`CurveEdit::Replace`). Docked, the editor is a lane along the
viewport's bottom whose frame axis is the timeline's (`dock_plot`), and the
scene stays lit above it.

## Input

`ovrig-input` turns every device into pointer samples carrying position,
pressure, tilt, twist, hover and contact id, then into gestures:

| Gesture | Pen | Touch | Mouse and keyboard |
|---|---|---|---|
| Select, drag | tip | one finger | left button |
| Marking menu | barrel button, or press and hold off a brush's mesh | long press | right button, or held hotkey |
| Brush in hand, on its mesh | draws from the press | draws from the press; resting for a long press, or a second finger, takes that back | draws from the press |
| Gizmo handle | pulls from the press; let go at once, a tap on what lies beneath | pulls once it has gone too far for a tap | pulls from the press; a click is one on what lies beneath |
| Orbit, pan, zoom | drag from a navigation puck (bottom right) | two-finger rotate, pan, pinch, or the pucks | Alt with left, middle or right button; middle alone pans; wheel |
| Undo, redo | the Undo and Redo pucks (bottom right, beside the navigation pucks) | the pucks, or a two-finger and a three-finger tap | Ctrl+Z; Shift+Z or Ctrl+Y; the pucks |
| Go to a view | tap a face, edge or corner of the view cube (top right), or its house for home; drag on the cube to tumble | the same | the same; Shift+V hides the cube |
| Frame selection | F | F | F; with the subsets panel open, what the active subset holds |
| Play or stop, go to the first or last frame | the buttons at the timeline's left end | the same | the same; Space |
| Scrub time | drag on timeline | one finger on timeline | drag on timeline |
| Select frames | not yet | not yet | Shift with a click or drag on the timeline |
| Move or copy keys | not yet | not yet | middle drag in the selected frames or on a key; Shift copies |
| Playback range | drag a range-bar handle, or its middle to slide it | one finger on the range bar | drag on the range bar |
| Play, step, jump | Playback ring on the marking menu | Playback ring | Space; Left and Right step a frame; Home and End jump to the range ends; comma and full stop jump between keys |
| Set key | Set key on the Playback ring | Set key on the Playback ring | S |
| Edit a property | tap its value, then drag; up is finer, down coarser, a firm press keeps to steps | tap its row, then drag, the same | click its value to type, or drag to scrub |
| Sculpt a mesh's points | tip with pressure; the eraser smooths | one finger, a set pressure | left button, a set pressure |
| Paint, touchPose | tip with pressure | finger with contact size | left button, fixed pressure |
| Undo, redo | flick gestures on the workspace ring | two- and three-finger tap | Ctrl+Z, Ctrl+Shift+Z |

What a finger and the pencil do can be changed, since a tablet has no buttons
and no keys: File > Preferences (Ctrl+comma) lists one finger's drag, tap and
hold, two, three and four fingers tapped together, a finger with a brush in
hand, and the pencil's hold. A tap on a row opens a wheel of what it can do. The
settings are `ovrig_core::touch`, on the session; the app gives them to the
recognizer and the input map, and `Remembered` keeps them for the next run.

Tools receive gestures, never raw devices, so a tool written once works with
all three.

The platform cancelling a contact, a palm it thinks better of, takes that
contact alone. What it was drawing or dragging is put back and nothing of it is
written (`Host::take_back`), and the pen's stroke beside it goes on. A finger's
brush stroke also gives way to a pen that comes down, and a finger beside the
pen's draws nothing. A finger, the pen or a
button that comes down where a tool says so (`Tool::claims_press`) is that
tool's own until it is up: the tool is told by `Gesture::Press`, `Carry` for
every move and `Release`, and the finger is no part of a pinch, a tap of
several fingers or a long press, so one hand can hold a button while the other
draws. Two fingers going to pinch seldom land together. A second one ends what
the first draws, and a tool can ask that a stroke of its own is taken back
instead when that comes within a quarter second of it (`Tool::takes_back`).
Whatever is told by how long a contact is down (a long press, a tap, a held
row or button, a finger's first quarter second) is told by a
`ovrig_input::Dwell`: a frame counts for a fifteenth of a second at most, so
one that hangs makes no hold of a tap or of a slide that had begun.
A tool that draws keeps the samples it is given until the frame and lays them
down together, so none of a fast pen's is lost and they cost one pass.

The wheel is a gesture too. `App::scroll` offers `Gesture::Scroll`, at the
pointer's last position, to the workspace's tools, and a panel that scrolls
takes it; when no tool does, the wheel dollies the camera. Tools are offered
a gesture in catalogue order, and the gizmo takes every drag it is offered
as a marquee, so the lists a drag scrolls come before it. Before a drag is
offered, the host asks each active tool whether a handle of its own is under
the pointer (`Tool::grabs`) and notes the answer in `Session::over_handle`:
the gizmo answers for its axes, planes, rings and centre, and the motion
trails, which come before it, leave such a drag to it. The free-rotate ball
is no answer, so a trail dot inside it is still picked.

### Keys in a panel

A tool with a multi-line editor answers `Tool::wants_keys` while its
editor has the keyboard. The app then gives it every key first
(`Tool::on_key`): a chord that types goes to it as text, the rest as the
chord, and none reaches the hotkey map, so Ctrl+Z is the editor's undo and
S types an s. A tap or a drag that starts anywhere tells every tool where
(`Tool::blur`), since the viewport takes a tap on the scene before any
tool is offered it; the editor lets the keyboard go when that is outside
its panel, and the keys are hotkeys again. `Tool::front` puts a tool with
an open panel ahead of the others for gestures, behind a modal one.

While a new stage is opening on its thread, keys, text, the wheel,
commands and pointer input are held, the camera's too, which a commit leaves
free ([Commits](#commits)). They are dropped when the stage arrives, since
they were meant for what was on show before, and replayed if the open fails.
The marking menu does not open while a modal panel such as the file browser
is up.

### Text entry

Some tools need a typed value, such as an asset path, a prim path or a variant
name. They show an `ovrig-overlay` `TextField` in their viewport panel: a
single line with a caret, a selection and up to six completions under it, which
a tap, a click or Tab picks. While an active tool's `wants_text` is true, the
shell routes keys as `TextInput` to `Tool::on_text` instead of the hotkey map,
lets keys repeat, and turns on the platform IME so a pen or touch device shows
its on-screen keyboard and committed IME text arrives as an insert. When no
field is open, every key is a hotkey as before.

The keys are those of any line edit (`TextInput::from_chord`): Shift with the
arrows, Home and End selects, Ctrl with the arrows goes by word, Ctrl+A selects
everything, Ctrl+C, X and V are the clipboard's, and Ctrl+Z and Ctrl+Y are the
field's own undo. None of these reaches the scene while a field has the
keyboard; other Ctrl and Alt chords, and keys that type nothing, stay hotkeys.
Enter submits and Escape cancels, which in a find field also empties it.

Pointers are the app's (`ovrig-app/src/fields.rs`), for every field alike. A
field keeps where it was last drawn, and a tool lists its fields
(`Tool::text_fields`), those on show without the keyboard too. A press puts the
caret, a drag selects, a second tap takes the word and a third everything. The
X at the right end, there while the field holds text, clears it and leaves the
keyboard in it. The right button or a long press opens a small wheel with
Select all, Copy, Paste, Cut and Clear. Each is a `TextInput` to the tool, so a
list that narrows as text is typed answers them the same. A tool that draws the
box itself draws what is in it with `TextField::draw_in`. The clipboard is the
app's to read and write; a script leaves the system's alone
(`ovrig_render::clipboard::keep_away`). Where another tool's panel is over a
field, a press is that panel's (`Host::covered`). A field marked
`secret` shows a mark for each character and is never copied.

A field that filters a list is made by `TextField::for_filter`. It has a search
icon, an example of what may be typed while it is empty, and an Aa toggle that
minds case. What it keeps is an `ovrig_overlay::Filter`, one set of rules for
every list, those of nxt's node search: a term is found anywhere in a name, `*`
is anything, `,` or `|` parts terms any of which may match, a term with a `/` is
of the whole path, and every other character is itself, so no half-typed
pattern empties a list. A filter of nothing but `*` and separators keeps
everything. A tree keeps what a match is under. Enter goes to the first match
and leaves the filter; Escape takes it away. A list sifts its rows only when the
filter or the rows are others, and a key reads nothing from the stage. The
outliner's reads all the prims once, 3 ms of a frame at a time, when its field
is opened.

The hotkeys are the usdview plugin's where it had one. Undo is Ctrl+Z and
redo Ctrl+Shift+Z, Shift+Z or Ctrl+Y. A binding can be a hold
(`Action::Hold`): the shell reports the key coming up as well as going down
(`App::key_up`), the session's `Holds` say what is held, and losing the
keyboard lets go of them all; J (step snap), X (grid snap) and D (pick with a brush) are holds. A
key can also mean one thing in an open editor and another in the viewport
(`Action::Tools`, the first command a tool takes): 1 to 5 make tangents
auto, spline, linear, flat or stepped and T breaks or unifies them, on the
graph editor's selected keys while it is open and else on the motion
trail knot's key, the picked knot's or the playhead's, of every spline
curve the selected controls have keyed there.

## Gizmos

The gizmo (`ovrig-tools::gizmo`) works on the selected controls' avars, never
on raw transforms. `Scene::control_frame` gives a control's world matrix, its
rigExec channel space and its channel values; the gizmo turns a world-space
drag into new avars (`world = avars * channel_space`, avars composed as
`S * R(order) * Rspin * T` in `ovrig_types::math`), previews them through
`Scene::set_overrides` so RigExec evaluates the pose without authoring it,
and on release writes only the channels that changed as one transaction. In
Animate that keys the current frame; in the rig workspaces it sets the
default value.

| | |
|---|---|
| Modes | Select only, Move, Rotate, Scale: Q, W, E, R, or the marking menu's Gizmo ring |
| Move | Axis arrows, plane squares and a screen-plane centre box; Ctrl on an axis moves in the plane across it |
| Rotate | Axis rings and a view ring; the angle accumulates, so a drag can wind past half a turn. The inside of the rings is a ball: a drag there turns the controls about the axis across the pointer's move, half a turn for a drag as long as the ball is wide, composed in world space from the pose at the press; step snap rounds the whole turn's angle |
| Scale | Axis boxes and a uniform centre box, by the cursor's distance ratio from the pivot; negative scale is prevented by default |
| Orientation | World, Object (the lead control) or Parent (its channel space): L goes between World and Object, as the usdview plugin's L went between Global and Local, and the menu has a ring to choose from all three |
| Group pivot | Centre, Lead or Individual origins: Shift+P cycles |
| Step snap | In force while J is held, or turned on from its ring in the menu; a pen pressed firmly (pressure 0.9 and up) snaps for that drag. Steps are 1 unit, 15 degrees and a factor of 1, the plugin's |
| Grid snap | While X is held a move lands the pivot on the world grid (1 unit): an arrow along a world axis rounds that coordinate, a plane facing one rounds the other two, halves away from zero, and handles that are not the world's step the travel instead. It comes before step snap; rotating and scaling have no grid |
| Handle size | + and - step it a tenth, between 20 and 400 px from 90 |
| Cancel | Escape, or the platform cancelling the stroke, drops the preview |
| Marquee | A drag that starts off the handles selects the controls whose origins fall inside, and in Animate the controls of the touch regions it covers; Shift toggles, Ctrl or the eraser removes |

Point, edge and surface snapping, pivot editing, gimbal rotation and
Preserve Children follow once `ovrigScene` exposes evaluated geometry and
rest spaces.

## Timeline and playback

`Session` owns the clock. It plays whole frames at the scene's rate over the
playback range, which sits inside the scene's range and is the pair of inner
handles on the range bar along the timeline's bottom (Maya's range slider):

| | |
|---|---|
| Real time | Skips frames to keep pace with the wall clock (default) |
| Every frame | Plays each frame once, however long it takes, and drops the backlog |
| Loop or once | Loops by default; once stops on the last frame, and Play starts it again from the first |
| Measured rate | While playing, the ruler shows the rate playback reaches beside the scene's rate |

At the timeline's left end are the buttons to play or stop, with the frame shown
written on it, and to go to the first and the last frame of the playback range.
Each is 44 points high and wide or more and runs the command of the marking
menu's Playback wedge. They have that end to themselves: the frame axis, the
docked graph editor's too, starts to the right of them (`transport_width`). A
timeline under 360 points wide has no buttons. A press lights a button at once,
and one let go off it does nothing.

The timeline's lanes come from the active workspace. The key lane shows the
selection's keys from `Scene::key_times`, on the active animation layer
alone where the rig has layers (`key_shift::LaneKeys`: the avars' own keys
and the other layers' are left out, and a channel the active layer does not
move yet has none), which is also what the key jumps and the key drags
keep to; the cache strip shows
`Scene::frame_states` per frame in the old cache strip's colours: cached
green, evaluating blue, stale red, not evaluated grey. Setting a key writes
every transform avar of the selected controls at the current frame as one
undo step.

### Background warming

`ovrigScene` keeps a frame per rig for every whole time it has evaluated
with nothing held over the stage's values (no override, no curve preview),
and shows a kept frame again without evaluating. `ovrig_scene_warm` fills
that ahead of the playhead (`warm.h`): on the thread that owns the scene it
samples the inputs of the nearest frames not yet kept
(`RigExecSampleFrameInputsWithBurstCache`, ahead before behind, until the
call's budget is spent; the app gives it 2 ms a frame, and a sample that runs
over, as a frame of the biped does at about 6 ms, is paid off by the next
calls sampling nothing; none is taken under a hand, nor in a frame of
playback that had its own pose to evaluate and is past 6 ms when it would
sample), and hands the values to background workers, which
evaluate them
(`RigExecEvaluateFrozen`) on workspaces of their own, at below-normal
priority, and hand the frames back. A worker never sees the stage or an
evaluator, and a frame RigExec will not evaluate that way is left to be
evaluated when it is shown.

There are no locks in it: each worker has a single-producer,
single-consumer ring in each direction, a job belongs to whichever side
holds its pointer, and the owner never waits; it collects what has come
back on its next call. Any stage change voids every kept frame and cancels
the jobs in flight, whose results are dropped by their epoch; nothing warms
while an override or a curve preview is held or a commit has the scene.

Before any of that, each rig's program is frozen for the stage as it stands
(`RigExecFreezeProgram`). After a stage change the program usually stands, and
the snapshot is kept with the moved avar values carried as a patch
(`RigExecCaptureFrozenAvarPatch`); the chain bindings and the burst sample
cache are made again. That is one long step (about 65 ms on the biped; about
half a second the first time, when the program is frozen), so no frame does
it. Eight calls after the last change `ovrig_scene_warm_due` says it is due,
and the app has `ovrig_scene_prepare_warm` do it on a thread of its own, a
step at a time, for as long as no hand wants the scene
([Commits](#commits)). A press that comes meanwhile waits for the step under
way, and a hand on the rig goes before frames worked out ahead: only a rig that
takes under 16 ms by `ovrig_scene_warm_cost` (its program's size times what an
input has cost so far) is prepared, once the hand has been still for a while.
The frames of a heavier one are evaluated when they are shown, and kept.

`OVRIG_WARM_WORKERS` (0 to 4; by default a quarter of the cores, at least
one) and `OVRIG_WARM_CACHE_MB` (1024 by default; the frames farthest from
the playhead go first) are read when the scene opens.

Frame selection and key drags follow rigExec's usdview timeline. Shift with
a click or a drag selects a span of whole frames, both ends in it, and
leaves the playhead alone; a plain press drops the span and scrubs. A
middle drag that starts in a span holding keys moves those keys, one that
starts on a key mark moves that key, and any other scrubs and keeps the
span. Shift at the press makes it a copy. The timeline only reports the
drag (`take_key_move`); `ovrig-tools::key_shift` applies it to every curve
the lane shows as one undo step, Move Keys or Copy Keys, with each key's
value and tangents kept. It is all or nothing: a moved key may land on a
frame another moved key leaves but on no other key, a copy on no key at
all, and a refusal names the frame. A span moves with its keys. Pen and
touch have no gesture for either yet. The outer handles that edit the
scene's own range, and sound, come with milestone 3.

## Folder layout

```
ovRig_tool/
  CMakeLists.txt          C++ libraries and their tests; finds the RigExec SDK with find_package(rigExec)
  Cargo.toml              Rust workspace
  extern/usdRig/          usdRig, pinned as a submodule: the engine, its schemas and example rigs
  bin/                    build_usdrig, build_ovrig, run_ovrig and env scripts (.sh and .bat)
  docs/                   this plan, the parity map and building.md
  checks/                 `--script` checks run on real rigs, and the layered arm they use
  tutorial/               the cube course
  libs/
    ovrigAbi/include/ovrig/abi.h
    ovrigScene/           include/ovrig/scene.h, src/
    ovrigRender/          include/ovrig/render.h, src/, backends/{null,ovrtx,metal}/
    ovrigDeform/          include/ovrig/deform.h, src/ (Warp kernel sources for AOT arrive with milestone 3)
    ovrigGraph/           include/ovrig/graph.h, src/, thirdparty/noodles/
    ovrigLive/            include/ovrig/live.h, src/
    tests/                C ABI tests (ctest)
  crates/
    ovrig-types  ovrig-sys  ovrig-core  ovrig-input  ovrig-overlay
    ovrig-scene  ovrig-render  ovrig-deform  ovrig-graph  ovrig-live
    ovrig-viewport  ovrig-timeline  ovrig-tools  ovrig-workspace  ovrig-app
  tools/check_layers.py   the boundary check (run by CI)
  layers.json             the allowed crate edges, unsafe files, header includes and library links
```

## Building

[building.md](building.md) has the step-by-step build. In short:

C++: ovRig is its own CMake project. With `OVRIG_WITH_USD=ON` (the default)
it finds the RigExec SDK that usdRig installs, with
`find_package(rigExec 0.3 CONFIG)`, and through it OpenUSD. `ovrigScene`
links `rigExec::rigExec` and `rigExec::rigExecScene` and also compiles one
usdRig source, `libs/rigExecImaging/touchPoseMesh.cpp`, from the usdRig
checkout named by `USDRIG_SOURCE_DIR` (default `extern/usdRig`), so that it
does not pull in Hydra. `ovrigAbi`, `ovrigRender` (null backend),
`ovrigDeform`, `ovrigGraph`, `ovrigStorage` and `ovrigLive` build with
`OVRIG_WITH_USD=OFF` too, with no OpenUSD or usdRig at all.
`OVRIG_WITH_OVLIVE=ON` with `OVLIVE_ROOT` enables live sessions
(Live sessions, above). `OVRIG_WITH_OVRTX=ON` with `OVRTX_ROOT` and `OVSTAGE_ROOT`
enables the ovrtx backend ([ovrtx.md](ovrtx.md)), `OVRIG_WITH_WARP=ON` with `WARP_ROOT` the preview kernels; the Metal
backend builds on macOS with `OVRIG_WITH_USD` and links OpenUSD and the
system's Metal, QuartzCore and AppKit frameworks privately
([metal.md](metal.md)); elsewhere a stub reports it unavailable. On Windows `ovrigRender` links `d3d12`,
`dxgi` and `d3dcompiler` for the D3D12 presenter.
`OVRIG_WITH_VULKAN_PRESENTER=ON` adds the Vulkan presenter. It needs the
Vulkan headers and `glslc`, which compiles its two shaders at build time,
and opens the loader at run time.

The noodles core builds as `ovrigNoodles`, a static, position-independent
archive linked privately into `ovrigGraph`.

Rust: `cargo test` builds and tests every crate with the null backends. Two
features switch to the C++ libraries: `native` links `ovrigRender`,
`ovrigGraph`, `ovrigDeform`, `ovrigStorage` and `ovrigLive`, and
`native-scene` adds `ovrigScene` (an OpenUSD build). Both read the libraries
from `OVRIG_NATIVE_LIB_DIR`, normally `<build>/ovrig/lib`. A Cargo build
script's run path does not reach the crates that depend on it, so running a
native build needs that directory on the loader path too: `LD_LIBRARY_PATH`
on Linux, `PATH` on Windows, `DYLD_LIBRARY_PATH` on macOS. `bin/env.sh` and
`bin\env.bat` set all of this.

```
cmake -S . -B build -G Ninja -DOVRIG_WITH_USD=OFF
cmake --build build
export OVRIG_NATIVE_LIB_DIR=$PWD/build/ovrig/lib LD_LIBRARY_PATH=$PWD/build/ovrig/lib
cargo test --features ovrig-app/native
cargo run -p ovrig-app -- --workspace rig.graph
cargo run -p ovrig-app -- --workspace rig.graph --frames 24
```

`ovrig` opens a window. `--headless`, or `--frames N`, runs without one: it
plays the frames through the viewport, timeline and workspace host and prints
which renderer it used and why, which is how CI runs it. Building with
`--no-default-features` leaves the window out and always runs headless.

## Milestones

1. **Base (this branch).** Architecture, folders, build files, C ABIs and Rust
   traits with null implementations, the boundary checks, the noodles core
   moved under `ovrigGraph`, the usdview tooling removed.
2. **Viewport.** Window and event loop, the ovrtx backend end to end
   (load, pose publication, pick, selection), `ovrigScene` over RigExec, camera
   navigation, the timeline with playback and the frame cache, gizmos and the
   picker.
3. **Animate.** Marking menus, avar HUD, keying, animation layers, graph
   editor, cache strip, IK/FK and space match, touchPose, playblast.
4. **Rig.** Layer stack, opinions, composition arcs, exec stack, deformer
   toggles, volume weights and painting, shapeEditor and pose readers,
   profiler, and the Graph workspace on `ovrigGraph`.
5. **Metal.** The macOS backend with the full viewport feature set:
   loading, poses, ghosts and heat, picking, selection, mapped points, the
   interactive and path-traced modes and a GPU presenter. What it does not
   draw yet is listed in [metal.md](metal.md).
6. **Assistant.** The AI Assistant's local MCP server, hosted by the app.
