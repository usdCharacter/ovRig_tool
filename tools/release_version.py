#!/usr/bin/env python3
"""Decide whether this run of .github/workflows/release.yml builds and
publishes a release.

The version is `[workspace.package] version` in Cargo.toml; its tag is
`v<version>`. A push to main releases when the version's major.minor series
has no tag yet, so 0.1.x -> 0.2.0 releases and 0.2.0 -> 0.2.1 does not. A
manual run always builds, and publishes the version when its own tag is new
(that is how a patch is released by hand) unless it is a dry run.

Prints GitHub Actions outputs, one `key=value` per line:
  version  the workspace version, e.g. 0.2.0
  tag      v0.2.0
  build    true when the packages are built
  publish  true when a release is published after they pass

Usage:
  release_version.py [--event push|workflow_dispatch] [--dry-run]
                     [--tags v0.1.0,...]   (default: the origin's v* tags)
  release_version.py --self-test

Stdlib only (Python 3.11 for tomllib).
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SEMVER = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$")


def series(version: str) -> tuple[int, int]:
    match = SEMVER.match(version)
    if not match:
        raise ValueError(f"version {version!r} is not major.minor.patch")
    return int(match.group(1)), int(match.group(2))


def workspace_version(cargo_toml: Path) -> str:
    with cargo_toml.open("rb") as f:
        return tomllib.load(f)["workspace"]["package"]["version"]


def origin_tags() -> list[str]:
    out = subprocess.run(
        ["git", "ls-remote", "--tags", "--refs", "origin", "v*"],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return [line.split("refs/tags/", 1)[1] for line in out.splitlines() if "refs/tags/" in line]


def decide(version: str, tags: list[str], event: str, dry_run: bool) -> dict[str, str]:
    tag = f"v{version}"
    tag_is_new = tag not in tags
    released_series = set()
    for t in tags:
        try:
            released_series.add(series(t[1:]))
        except ValueError:
            continue  # a tag that is not a version, e.g. v-test
    if event == "workflow_dispatch":
        build = True
        publish = tag_is_new and not dry_run
    else:
        build = publish = tag_is_new and series(version) not in released_series
    return {
        "version": version,
        "tag": tag,
        "build": str(build).lower(),
        "publish": str(publish).lower(),
    }


def self_test() -> int:
    cases = [
        # (version, tags, event, dry_run) -> (build, publish)
        (("0.1.0", [], "push", False), ("true", "true")),
        (("0.1.0", ["v0.1.0"], "push", False), ("false", "false")),
        (("0.1.1", ["v0.1.0"], "push", False), ("false", "false")),
        (("0.2.0", ["v0.1.0"], "push", False), ("true", "true")),
        (("0.2.3", ["v0.1.0"], "push", False), ("true", "true")),
        (("1.0.0", ["v0.9.0", "vnext"], "push", False), ("true", "true")),
        (("0.1.1", ["v0.1.0"], "workflow_dispatch", False), ("true", "true")),
        (("0.1.0", ["v0.1.0"], "workflow_dispatch", False), ("true", "false")),
        (("0.2.0", [], "workflow_dispatch", True), ("true", "false")),
    ]
    failed = 0
    for (version, tags, event, dry), want in cases:
        got = decide(version, tags, event, dry)
        if (got["build"], got["publish"]) != want:
            failed += 1
            print(f"FAIL {version} {tags} {event} dry={dry}: got {got}, want {want}")
    for bad in ("1.2", "x.y.z"):
        try:
            series(bad)
        except ValueError:
            continue
        failed += 1
        print(f"FAIL {bad!r} parsed as a version")
    print("self-test:", "failed" if failed else f"{len(cases)} cases pass")
    return 1 if failed else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--event", default="push")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--tags", help="comma-separated tags in place of the origin's")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    version = workspace_version(ROOT / "Cargo.toml")
    series(version)  # fail early on a version that is not major.minor.patch
    tags = [t for t in args.tags.split(",") if t] if args.tags is not None else origin_tags()
    for key, value in decide(version, tags, args.event, args.dry_run).items():
        print(f"{key}={value}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
