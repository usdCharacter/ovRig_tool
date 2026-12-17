# Releasing ovRig

`.github/workflows/release.yml` builds, checks and publishes ovRig for
Linux (x86_64), Windows (x86_64) and macOS (Apple silicon).

## When a release happens

The version is `[workspace.package] version` in the root `Cargo.toml`, and
its release is tagged `v<version>`. Every push to main asks
`tools/release_version.py` whether that version releases:

- A new major.minor series releases: 0.1.0 -> 0.2.0, or 0.9.3 -> 1.0.0.
- A patch in a series that already has a release does not: 0.2.0 -> 0.2.1.

So to cut a release, bump the minor (or major) version in `Cargo.toml` and
push it to main. To release a patch anyway, bump it and start the workflow by
hand (Actions > release > Run workflow): a manual run builds the current
version and publishes it when its tag is new. "Dry run" builds and checks the
packages without publishing; they stay downloadable from the run for two
weeks.

## What a run does

1. **version**: reads the version and the tags already on GitHub.
2. **package**, on each platform: builds OpenUSD v26.08 and the RigExec SDK
   from `extern/usdRig` (each cached by the commit it was built from, with
   the same keys as `ci.yml` on Linux), runs `bin/build_ovrig` with its
   ctest, then `tools/package_release.py`.
3. **run the package**: unpacks each archive on a runner that built nothing
   and opens `ArmShotAnim.usda` and the rolling-ball tutorial headless
   through the launcher, and checks that a broken layer fails.
4. **publish**: creates the release with the three archives and
   `SHA256SUMS.txt`.

A release stops before publishing when any platform fails, so a release
always has all three downloads. GitHub drops a cache unused for a week; a
Windows or macOS release after a quiet spell rebuilds OpenUSD first, which
takes two to three hours.

## What is in an archive

`ovrig-<version>-<platform>.tar.gz` (`.zip` on Windows) unpacks to one folder
with the `ovrig` launcher (`ovrig.cmd` on Windows), the app in `bin/`,
ovRig's libraries in `lib/`, the RigExec SDK and OpenUSD runtimes in
`rigexec/` and `usd/` in their install layout, the tutorial and example rigs
in `usdRig/`, and every license in `licenses/`. `README.txt` inside says how
to run it on that platform. To try the packaging locally after a full build:

```
python3 tools/package_release.py --version 0.1.0 --out dist
```

## Limits

- Linux and Windows draw the viewport on the CPU: the ovrtx backend needs
  NVIDIA's SDK, which is never shipped. macOS uses the Metal backend.
- Nothing is signed or notarized.
- The Linux build needs glibc 2.39 (Ubuntu 24.04 or later); the Mac build
  needs macOS 13 on Apple silicon.
