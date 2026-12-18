#!/usr/bin/env python3
"""Pack a built ovRig into a release archive.

Run after bin/build_usdrig and bin/build_ovrig, with the same locations
bin/env.sh uses (USD, USDRIG_SOURCE, USDRIG_SDK, OVRIG_BUILD; each has the
same default). The archive unpacks to one folder:

  ovrig-<version>-<platform>/
    ovrig, ovrig.cmd   launcher: sets the library and USD plugin paths, then
                       runs bin/ovrig; with no arguments it opens the
                       rolling-ball tutorial
    bin/               the ovrig executable (Windows: and the MSVC runtime)
    lib/               ovRig's C++ libraries
    rigexec/           the RigExec SDK's runtime: libraries and USD plugins
    usd/               OpenUSD's runtime: libraries, plugins, TBB, OpenSubdiv
    usdRig/            the tutorial and example rigs and their icons
    ovrtx/, ovstage/   Windows and Linux, when built with ovrtx: the runtime
                       bin/ folders of NVIDIA's ovrtx and ovstage
    licenses/          ovRig, usdRig, OpenUSD, oneTBB, OpenSubdiv, Rust crates
                       (and ovrtx, ovstage when shipped)
    README.txt

Headers, CMake files, static and import libraries and debug symbols are
left out. Linux and macOS get a .tar.gz (symlinks kept), Windows a .zip.

Usage:
  package_release.py --version 0.1.0 [--platform linux-x86_64] [--out dist]
                     [--openusd-tag v26.08] [--no-download]
                     [--ovrtx-root DIR --ovstage-root DIR]

--no-download skips fetching OpenUSD's, oneTBB's and OpenSubdiv's license
texts (for a local trial; a release needs them).

--ovrtx-root and --ovstage-root (or OVRTX_ROOT and OVSTAGE_ROOT) name the
unpacked SDKs ovRig was built against (docs/ovrtx.md). Their bin/ folders
ship next to the app and the launcher points ovrigRender at them, so the
viewport renders with ovrtx. They are required when the build has
OVRIG_WITH_OVRTX on, since the paths it baked in only exist on the build
machine. macOS draws with Metal and takes neither.
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import time
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = sys.platform == "win32"
MACOS = sys.platform == "darwin"
SHARED = (".dll",) if WINDOWS else ((".dylib",) if MACOS else (".so",))

# Build-time files no one needs to run the app.
SKIP_DIRS = {"include", "cmake", "pkgconfig", "share", "src", "build", "__pycache__"}
SKIP_SUFFIXES = {".a", ".lib", ".pdb", ".exp", ".ilk", ".h", ".hpp", ".cmake"}

# RigExec's USD plugin folders, as bin/env.sh lists them. The SDK always has
# the first two; operator plugins are only there when usdRig built some.
RIGEXEC_PLUGINS = [
    "lib/usd/rigExecSchema/resources",
    "lib/usd/rigExecImaging/resources",
]
RIGEXEC_OPTIONAL_PLUGINS = ["lib/usd/rigExecOpPlugins"]
TUTORIAL = "usdRig/docs/examples/tutorial_rolling_ball.usda"

# What a run leaves in an ovrtx or ovstage bin/ folder: logs and crash dumps.
# (bin/cache is NVIDIA's prebuilt shader cache and ships.)
SDK_RUNTIME_SUFFIXES = {".log", ".dmp"}


def unix_launcher(plugin_dirs: list[str], ovrtx: bool = False) -> str:
    sdk = ""
    if ovrtx:
        sdk = ('OVRIG_OVRTX_BIN="$here/ovrtx/bin"; OVRIG_OVSTAGE_BIN="$here/ovstage/bin"\n'
               "export OVRIG_OVRTX_BIN OVRIG_OVSTAGE_BIN\n")
    return f"""#!/bin/sh
# ovRig launcher: points the loader and OpenUSD at the libraries and plugins
# in this folder, then runs bin/ovrig with your arguments. With none it opens
# the rolling-ball tutorial in the animate workspace.
here="$(cd "$(dirname "$0")" && pwd)"
libs="$here/lib:$here/rigexec/lib:$here/usd/lib"
case "$(uname -s)" in
    Darwin) DYLD_LIBRARY_PATH="$libs${{DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}}"; export DYLD_LIBRARY_PATH ;;
    *)      LD_LIBRARY_PATH="$libs${{LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}}"; export LD_LIBRARY_PATH ;;
esac
plugins="{':'.join('$here/rigexec/' + p for p in plugin_dirs)}"
PXR_PLUGINPATH_NAME="$plugins${{PXR_PLUGINPATH_NAME:+:$PXR_PLUGINPATH_NAME}}"
export PXR_PLUGINPATH_NAME
{sdk}if [ $# -eq 0 ]; then
    set -- --layer "$here/{TUTORIAL}" --workspace animate --size 1600x900
fi
exec "$here/bin/ovrig" "$@"
"""


def windows_launcher(plugin_dirs: list[str], ovrtx: bool = False) -> str:
    sdk = [
        'set "OVRIG_OVRTX_BIN=%HERE%ovrtx\\bin"',
        'set "OVRIG_OVSTAGE_BIN=%HERE%ovstage\\bin"',
    ] if ovrtx else []
    return "\r\n".join([
        "@echo off",
        "rem ovRig launcher: points Windows and OpenUSD at the libraries and plugins",
        "rem in this folder, then runs bin\\ovrig.exe with your arguments. With none",
        "rem it opens the rolling-ball tutorial in the animate workspace.",
        "setlocal",
        'set "HERE=%~dp0"',
        'set "PATH=%HERE%bin;%HERE%lib;%HERE%rigexec\\lib;%HERE%rigexec\\bin;%HERE%usd\\lib;%HERE%usd\\bin;%PATH%"',
        'set "PXR_PLUGINPATH_NAME=' + ";".join(
            "%HERE%rigexec\\" + p.replace("/", "\\") for p in plugin_dirs) + ';%PXR_PLUGINPATH_NAME%"',
        *sdk,
        'if "%~1"=="" (',
        '    "%HERE%bin\\ovrig.exe" --layer "%HERE%' + TUTORIAL.replace("/", "\\")
        + '" --workspace animate --size 1600x900',
        ") else (",
        '    "%HERE%bin\\ovrig.exe" %*',
        ")",
        "exit /b %ERRORLEVEL%",
        "",
    ])


README = """ovRig {version} for {platform}
{rule}

ovRig is the standalone animation and rigging app for usdRig:
https://github.com/usdCharacter/ovRig_tool

Run it with the launcher in this folder, which sets the library and OpenUSD
plugin paths the app needs:

  {launcher}
  {launcher} --layer {examples}{sep}ArmShotAnim.usda --workspace animate
  {launcher} --layer FILE.usda --workspace rig.graph

With no arguments it opens the rolling-ball tutorial. An unknown argument
prints the usage line with every option.

{notes}
Built from ovRig_tool {commit} with usdRig {usdrig}, OpenUSD {openusd}
(OpenExec on, Python and usdview off). licenses{sep} holds the terms of
everything inside.
"""

CPU_VIEWPORT = (
    "The viewport shows the controls and the interface but not the scene's\n"
    "geometry: that needs the RTX (ovrtx) backend and NVIDIA's SDK, which is not\n"
    "shipped; build from source with it (docs/ovrtx.md).\n"
)
OVRTX_VIEWPORT = (
    "The viewport renders with NVIDIA ovrtx {ovrtx} (ovstage {ovstage}), shipped in\n"
    "ovrtx{sep} and ovstage{sep} under NVIDIA's license (licenses{sep}ovrtx). It needs an\n"
    "RTX GPU and a current NVIDIA driver; without one the app says why in its\n"
    "status line and falls back to a blank viewport. The first start can take a\n"
    "minute or two while ovrtx prepares its shaders. ovrtx sends NVIDIA one\n"
    "anonymous startup report per run (licenses{sep}ovrtx{sep}TELEMETRY.md).\n"
)

NOTES = {
    "linux": (
        CPU_VIEWPORT +
        "Needs glibc 2.39 or newer (Ubuntu 24.04, Fedora 40 or later), X11 or\n"
        "Wayland, and OpenGL.\n"
    ),
    "win": (
        CPU_VIEWPORT +
        "Windows 10 or 11, 64-bit. The files are not signed, so SmartScreen may\n"
        "ask before the first run.\n"
    ),
    "macos": (
        "Open ovRig.app, or run ./ovrig from Terminal (it runs the app's launcher,\n"
        "ovRig.app/Contents/MacOS/ovRig). The example rigs are inside the app, in\n"
        "ovRig.app/Contents/Resources/usdRig. The viewport draws with ovRig's Metal\n"
        "backend. Apple silicon, macOS 13 or later. Published releases are signed\n"
        "with a Developer ID and notarized by Apple.\n"
    ),
}


def default_platform() -> str:
    machine = platform.machine().lower()
    arch = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "arm64", "aarch64": "arm64"}.get(machine, machine)
    system = "win" if WINDOWS else ("macos" if MACOS else "linux")
    return f"{system}-{arch}"


def location(name: str, default: Path) -> Path:
    value = os.environ.get(name)
    path = Path(value) if value else default
    if not path.is_absolute():
        path = ROOT / path
    return path.resolve()


def skip(dirpath: str, names: list[str]) -> set[str]:
    out = set()
    for name in names:
        full = Path(dirpath, name)
        if name in SKIP_DIRS and full.is_dir() and not full.is_symlink():
            out.add(name)
        elif Path(name).suffix.lower() in SKIP_SUFFIXES:
            out.add(name)
    return out


def copy_tree(src: Path, dst: Path) -> None:
    if not src.is_dir():
        raise SystemExit(f"package_release: missing {src}")
    shutil.copytree(src, dst, symlinks=True, ignore=skip, dirs_exist_ok=True)
    # Drop folders the filter left empty.
    for dirpath, dirnames, filenames in os.walk(dst, topdown=False):
        if not dirnames and not filenames and Path(dirpath) != dst:
            Path(dirpath).rmdir()


def fetch(url: str) -> bytes:
    for attempt in range(4):
        try:
            with urllib.request.urlopen(url, timeout=60) as response:
                return response.read()
        except OSError as error:
            if attempt == 3:
                raise SystemExit(f"package_release: fetching {url}: {error}")
            time.sleep(5 * (attempt + 1))
    raise AssertionError


def third_party_licenses(dest: Path, openusd_tag: str) -> None:
    raw = "https://raw.githubusercontent.com"
    usd = dest / "OpenUSD"
    usd.mkdir(parents=True)
    for name in ("LICENSE.txt", "NOTICE.txt"):
        (usd / name).write_bytes(fetch(f"{raw}/PixarAnimationStudios/OpenUSD/{openusd_tag}/{name}"))
    # The oneTBB and OpenSubdiv versions OpenUSD's build script downloads.
    script = fetch(f"{raw}/PixarAnimationStudios/OpenUSD/{openusd_tag}/build_scripts/build_usd.py").decode()
    found = {}
    for repo, folder in (("oneTBB", "oneTBB"), ("OpenSubdiv", "OpenSubdiv")):
        match = re.search(rf"github\.com/([\w.-]+/{repo})/archive/(?:refs/tags/)?([\w.-]+?)\.(?:zip|tar\.gz)", script)
        if not match:
            raise SystemExit(f"package_release: no {repo} download in OpenUSD's build_usd.py")
        owner_repo, ref = match.groups()
        target = dest / folder
        target.mkdir()
        for name in ("LICENSE.txt", "LICENSE", "NOTICE.txt"):
            try:
                with urllib.request.urlopen(f"{raw}/{owner_repo}/{ref}/{name}", timeout=60) as response:
                    (target / name).write_bytes(response.read())
            except OSError:
                continue
        if not any(target.iterdir()):
            raise SystemExit(f"package_release: no license text for {owner_repo} at {ref}")
        found[folder] = ref
    (dest / "VERSIONS.txt").write_text(
        f"OpenUSD {openusd_tag}\n" + "".join(f"{k} {v}\n" for k, v in found.items()))


def rust_licenses(dest: Path) -> None:
    """The license files of every third-party crate in the workspace."""
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked",
         "--manifest-path", str(ROOT / "Cargo.toml")],
        check=True, capture_output=True, text=True).stdout)
    lines = []
    for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if package.get("source") is None:
            continue  # a workspace crate
        lines.append(f"{package['name']} {package['version']}: {package.get('license') or 'see files'}")
        crate_dir = Path(package["manifest_path"]).parent
        texts = [p for p in crate_dir.iterdir()
                 if p.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense)", p.name)]
        if texts:
            target = dest / f"{package['name']}-{package['version']}"
            target.mkdir(parents=True)
            for text in texts:
                shutil.copy2(text, target / text.name)
    (dest / "CRATES.txt").write_text("\n".join(lines) + "\n")


def built_with_ovrtx(ovrig_build: Path) -> bool:
    """Whether the CMake build turned the ovrtx backend on."""
    cache = ovrig_build / "CMakeCache.txt"
    if not cache.is_file():
        return False
    return re.search(r"^OVRIG_WITH_OVRTX:BOOL=(ON|TRUE|1|YES)\s*$",
                     cache.read_text(errors="replace"), re.M | re.I) is not None


def sdk_version(root: Path) -> str:
    version = root / "VERSION.md"
    return version.read_text().strip() if version.is_file() else "unknown"


def copy_sdk(name: str, root: Path, payload: Path, licenses: Path) -> None:
    """An ovrtx or ovstage package's bin/ folder, as NVIDIA ships it, and its
    license texts. Not the logs and dumps a run leaves there."""
    src = root / "bin"
    if not src.is_dir():
        raise SystemExit(f"package_release: no {src}; unpack the {name} archive whole")

    def ignore(dirpath: str, names: list[str]) -> set[str]:
        return {entry for entry in names if Path(entry).suffix.lower() in SDK_RUNTIME_SUFFIXES}

    shutil.copytree(src, payload / name / "bin", symlinks=True, ignore=ignore)
    if not (root / "LICENSE").is_file():
        raise SystemExit(f"package_release: {root} has no LICENSE; it must ship with {name}")
    (licenses / name).mkdir(parents=True)
    for text in ("LICENSE", "THIRD-PARTY-NOTICES.txt", "TELEMETRY.md", "VERSION.md"):
        if (root / text).is_file():
            shutil.copy2(root / text, licenses / name / text)


def git_head(path: Path) -> str:
    try:
        return subprocess.run(["git", "-C", str(path), "rev-parse", "--short=8", "HEAD"],
                              check=True, capture_output=True, text=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def msvc_runtime(bin_dir: Path) -> None:
    """App-local copy of the MSVC runtime, so no redistributable install is needed."""
    redist = os.environ.get("VCToolsRedistDir")
    if not redist:
        raise SystemExit("package_release: VCToolsRedistDir is unset; run from a VS x64 developer environment")
    crts = sorted(Path(redist, "x64").glob("Microsoft.VC*.CRT"))
    if not crts:
        raise SystemExit(f"package_release: no MSVC runtime under {redist}\\x64")
    for dll in crts[-1].glob("*.dll"):
        shutil.copy2(dll, bin_dir / dll.name)


INFO_PLIST = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" \\
"http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>ovRig</string>
  <key>CFBundleIdentifier</key><string>org.usdrig.ovRig</string>
  <key>CFBundleName</key><string>ovRig</string>
  <key>CFBundleDisplayName</key><string>ovRig</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"""


def macos_app(stage: Path, version: str, plugin_dirs: list[str]) -> Path:
    """ovRig.app: the compiled launcher in Contents/MacOS, the payload in
    Contents/Resources, so the whole app signs and notarizes as one unit
    (the layout of usdRig's usdRigView.app). Returns Contents/Resources."""
    contents = stage / "ovRig.app" / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Info.plist").write_text(INFO_PLIST.format(version=version))
    subprocess.run(
        ["clang", "-O2", "-Wall", "-Werror", "-mmacosx-version-min=13.0",
         f"-DOVRIG_PLUGIN_DIRS=\"{':'.join(plugin_dirs)}\"",
         "-o", str(contents / "MacOS" / "ovRig"), str(ROOT / "tools" / "macos_launcher.c")],
        check=True)
    # For Terminal: ./ovrig runs the launcher, as on Linux.
    (stage / "ovrig").symlink_to("ovRig.app/Contents/MacOS/ovRig")
    return contents / "Resources"


def archive(folder: Path, out: Path) -> Path:
    if WINDOWS:
        path = out / f"{folder.name}.zip"
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9,
                             strict_timestamps=False) as zf:
            for file in sorted(folder.rglob("*")):
                if file.is_file():
                    zf.write(file, file.relative_to(folder.parent).as_posix())
    else:
        path = out / f"{folder.name}.tar.gz"
        with tarfile.open(path, "w:gz", compresslevel=9) as tf:
            tf.add(folder, arcname=folder.name)
    return path


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--version", required=True)
    parser.add_argument("--platform", default=default_platform())
    parser.add_argument("--out", default="dist")
    parser.add_argument("--openusd-tag", default="v26.08")
    parser.add_argument("--no-download", action="store_true")
    parser.add_argument("--no-archive", action="store_true",
                        help="leave the folder in OUT/stage/ (macOS: to sign it) and make no archive")
    parser.add_argument("--ovrtx-root", default=os.environ.get("OVRTX_ROOT"),
                        help="the unpacked ovrtx SDK the build used (Windows, Linux)")
    parser.add_argument("--ovstage-root", default=os.environ.get("OVSTAGE_ROOT"),
                        help="the unpacked ovstage SDK the build used (Windows, Linux)")
    args = parser.parse_args()
    if not args.platform or not args.version:
        parser.error("--version and --platform must not be empty")
    if MACOS and (args.ovrtx_root or args.ovstage_root):
        parser.error("macOS draws with Metal; --ovrtx-root and --ovstage-root are for Windows and Linux")
    if bool(args.ovrtx_root) != bool(args.ovstage_root):
        parser.error("--ovrtx-root and --ovstage-root go together")

    usd = location("USD", ROOT.parent / "usd-install")
    usdrig_source = location("USDRIG_SOURCE", ROOT / "extern/usdRig")
    sdk = location("USDRIG_SDK", ROOT / "build/usdrig-sdk")
    ovrig_build = location("OVRIG_BUILD", ROOT / "build/ovrig")
    exe = ROOT / "target" / "release" / ("ovrig.exe" if WINDOWS else "ovrig")
    for path in (usd / "lib", sdk / "lib", ovrig_build / "ovrig" / "lib", exe):
        if not path.exists():
            raise SystemExit(f"package_release: missing {path}; build with bin/build_usdrig and bin/build_ovrig first")
    for plugin in RIGEXEC_PLUGINS:
        if not (sdk / plugin).is_dir():
            raise SystemExit(f"package_release: the RigExec SDK has no {plugin}")
    plugin_dirs = RIGEXEC_PLUGINS + [p for p in RIGEXEC_OPTIONAL_PLUGINS if (sdk / p).is_dir()]

    # ovrtx ships when the build has it; a build with it and no SDK to ship
    # would look for ovrtx at the build machine's paths and draw nothing.
    ovrtx = bool(args.ovrtx_root)
    with_ovrtx = built_with_ovrtx(ovrig_build)
    if with_ovrtx and not ovrtx:
        raise SystemExit("package_release: ovRig was built with OVRIG_WITH_OVRTX; "
                         "pass --ovrtx-root and --ovstage-root so the SDK ships with it")
    if ovrtx and not with_ovrtx:
        raise SystemExit(f"package_release: --ovrtx-root given but {ovrig_build} was built "
                         "without OVRIG_WITH_OVRTX; rebuild with it (docs/ovrtx.md)")
    ovrtx_root = Path(args.ovrtx_root).resolve() if ovrtx else None
    ovstage_root = Path(args.ovstage_root).resolve() if ovrtx else None

    out = Path(args.out).resolve()
    name = f"ovrig-{args.version}-{args.platform}"
    stage = out / "stage" / name
    if stage.parent.exists():
        shutil.rmtree(stage.parent)
    out.mkdir(parents=True, exist_ok=True)
    stage.mkdir(parents=True)

    # Where the app, libraries and examples go: the folder itself, or on
    # macOS the app bundle's Resources.
    payload = macos_app(stage, args.version, plugin_dirs) if MACOS else stage

    # The app and ovRig's own libraries.
    (payload / "bin").mkdir(parents=True)
    shutil.copy2(exe, payload / "bin" / exe.name)
    (payload / "lib").mkdir()
    native = [p for p in (ovrig_build / "ovrig" / "lib").iterdir()
              if p.name.removeprefix("lib").startswith("ovrig") and any(s in p.name for s in SHARED)]
    if not any("ovrigScene" in p.name for p in native):
        raise SystemExit("package_release: no ovrigScene library; was ovRig built with OpenUSD?")
    for lib in native:
        if lib.is_symlink():
            os.symlink(os.readlink(lib), payload / "lib" / lib.name)
        else:
            shutil.copy2(lib, payload / "lib" / lib.name)
    if WINDOWS:
        msvc_runtime(payload / "bin")

    # The RigExec SDK and OpenUSD runtimes, in their install layout: OpenUSD
    # and RigExec find their plugins relative to their own libraries.
    copy_tree(sdk, payload / "rigexec")
    copy_tree(usd, payload / "usd")

    # The tutorial and example rigs, at the same relative paths as in usdRig
    # so their icon and texture references resolve.
    rig = payload / "usdRig"
    copy_tree(usdrig_source / "docs" / "examples", rig / "docs" / "examples")
    copy_tree(usdrig_source / "icons", rig / "icons")
    (rig / "examples").mkdir(parents=True)
    for example in ("ArmRig.usda", "ArmShotAnim.usda"):
        shutil.copy2(usdrig_source / "examples" / example, rig / "examples" / example)

    # Licenses.
    licenses = stage / "licenses"
    (licenses / "ovRig").mkdir(parents=True)
    for path in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md",
                 "crates/ovrig-render/assets/fonts/OFL.txt",
                 "crates/ovrig-viewport/src/view_cube/ROBOTO_LICENSE.txt"):
        shutil.copy2(ROOT / path, licenses / "ovRig" / Path(path).name)
    shutil.copy2(ROOT / "libs/ovrigGraph/thirdparty/noodles/LICENSE.txt",
                 licenses / "ovRig" / "noodles_LICENSE.txt")
    (licenses / "usdRig").mkdir()
    for path in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"):
        if (usdrig_source / path).exists():
            shutil.copy2(usdrig_source / path, licenses / "usdRig" / path)
    if not args.no_download:
        third_party_licenses(licenses, args.openusd_tag)
    rust_licenses(licenses / "rust-crates")

    # NVIDIA's renderer, for the Windows and Linux viewport.
    if ovrtx:
        copy_sdk("ovrtx", ovrtx_root, payload, licenses)
        copy_sdk("ovstage", ovstage_root, payload, licenses)

    # Launcher and readme.
    system = args.platform.split("-")[0]
    if WINDOWS:
        (stage / "ovrig.cmd").write_text(windows_launcher(plugin_dirs, ovrtx), newline="")
        launcher, sep = "ovrig.cmd", "\\"
    elif MACOS:
        launcher, sep = "./ovrig", "/"
    else:
        script = stage / "ovrig"
        script.write_text(unix_launcher(plugin_dirs, ovrtx))
        script.chmod(script.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        launcher, sep = "./ovrig", "/"
    notes = NOTES.get(system, "")
    if ovrtx:
        notes = notes.replace(CPU_VIEWPORT, OVRTX_VIEWPORT.format(
            ovrtx=sdk_version(ovrtx_root), ovstage=sdk_version(ovstage_root), sep=sep))
    title = f"ovRig {args.version} for {args.platform}"
    (stage / "README.txt").write_text(README.format(
        version=args.version, platform=args.platform, rule="=" * len(title),
        launcher=launcher, sep=sep, notes=notes,
        examples=sep.join(([*payload.relative_to(stage).parts] if MACOS else []) + ["usdRig", "examples"]),
        commit=git_head(ROOT), usdrig=git_head(usdrig_source), openusd=args.openusd_tag))

    if args.no_archive:
        print(f"package_release: {stage} (not archived)")
        return 0
    path = archive(stage, out)
    shutil.rmtree(stage.parent)
    size = path.stat().st_size / (1 << 20)
    print(f"package_release: {path} ({size:.1f} MiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
