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
   ctest, then `tools/package_release.py`. On macOS the folder holds
   `ovRig.app`, which is signed, notarized and stapled before it is archived
   (see Signing).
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

`ovrig-<version>-<platform>.tar.gz` (`.zip` on Windows), where the platform is
`linux-x86_64`, `win-x86_64` or `macos-arm64`, unpacks to one folder
with the `ovrig` launcher (`ovrig.cmd` on Windows), the app in `bin/`,
ovRig's libraries in `lib/`, the RigExec SDK and OpenUSD runtimes in
`rigexec/` and `usd/` in their install layout, the tutorial and example rigs
in `usdRig/`, and every license in `licenses/`. On macOS everything but the
readme and licenses is inside `ovRig.app/Contents/Resources`, with a small
compiled launcher (`tools/macos_launcher.c`) as `Contents/MacOS/ovRig`, and
`ovrig` beside the app is a link to that launcher for Terminal use. `README.txt` inside says how
to run it on that platform. To try the packaging locally after a full build:

```
python3 tools/package_release.py --version 0.1.0 --out dist
```

## Signing

macOS follows usdRig's process (its `.github/workflows/release.yml` and
`packaging/sign-macos.sh`) and uses the same repository secrets, so their
values can be copied from usdRig (Settings > Secrets and variables >
Actions), or set once as organization secrets for both repositories:

| Secret | What it holds |
|---|---|
| `MACOS_SIGNING_IDENTITY` | The certificate's name, `Developer ID Application: Name (TEAMID)` |
| `MACOS_CERTIFICATE_BASE64` | The Developer ID Application certificate and its private key, exported as `.p12` and base64-encoded |
| `MACOS_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `AC_API_KEY_ID` | App Store Connect API key ID, for notarization |
| `AC_API_ISSUER_ID` | App Store Connect issuer ID |
| `AC_API_KEY_BASE64` | The key's `AuthKey_<id>.p8`, base64-encoded |

`tools/sign-macos.sh` signs every Mach-O in `ovRig.app` with the hardened
runtime, innermost first, then the app with `tools/ovRig.entitlements`
(dyld variables and library loading stay allowed, for the launcher's paths
and OpenUSD's plugins), notarizes a zip of the app with `notarytool`,
staples the ticket and checks it with `spctl`. The workflow then runs the
signed app headless before archiving it, and the verify job checks the
signature and the ticket again after unpacking.

A published release must be signed and notarized: without the secrets, or
with a rejected notarization, the macOS job fails and nothing is published.
A dry run without the secrets signs the app ad hoc instead, so the hardened
runtime is still exercised; such a build cannot be notarized. When Apple
rejects a submission, the job prints its report; `notarization-log.yml`
fetches it again later from the submission ID.

To test the secrets without signing anything, run Actions > signing check:
it lists which of the six are set, signs in to Apple's notary service with
the App Store Connect key, and checks that the certificate imports and holds
`MACOS_SIGNING_IDENTITY`.

`tools/test_sign_macos.py` checks the script's gate and order with mocked
tools on macOS; the release workflow runs it before signing.

Windows and Linux files are not signed.

## Limits

- The Windows package has no ovrtx in it; the first start offers to download
  it from NVIDIA ([ovrtx.md](ovrtx.md#releases-the-first-start-download)). The
  runners have no RTX GPU, so before publishing run the package from a dry run
  on a PC with one, accept the download and look at the tutorial ball.
- The released Linux viewport shows the controls and the interface but not the
  scene's geometry: that needs a build with ovrtx. macOS uses the Metal backend.
- Only the macOS app is signed; Windows SmartScreen may ask before the
  first run.
- The Linux build needs glibc 2.39 (Ubuntu 24.04 or later); the Mac build
  needs macOS 13 on Apple silicon.
