#!/usr/bin/env python3
"""Fills in the cursor of the frames that expand.py marked "app": those where
the app, not the storyboard, found what the pointer went to (a node, a port,
an outliner value). Each `save` line of the run's log ends with where the
pointer was:

    ovrig: saved D:/ovrig_frames/05_arm/f00042.ppm pointer 0.6123 0.4410 down

    ovrig --layer ... --script build/rigging.script > build/rigging.log
    python3 tools/pointer_track.py build/rigging.log [more.log ...] --track build/track.json

Run it after the recording and before assemble.py. Frames the storyboard
placed itself are left as they are.
"""
import argparse
import json
import re
import sys

SAVED = re.compile(r"ovrig: saved (\S+) pointer ([-\d.]+) ([-\d.]+) (down|up)\s*$")


def tail(path):
    """The segment and file name: the last two parts of the path."""
    parts = re.split(r"[\\/]", path)
    return "/".join(parts[-2:])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("logs", nargs="+")
    ap.add_argument("--track", default="build/track.json")
    a = ap.parse_args()
    pointers = {}
    for log in a.logs:
        for line in open(log, encoding="utf-8", errors="replace"):
            m = SAVED.search(line)
            if m:
                pointers[tail(m.group(1))] = ([float(m.group(2)), float(m.group(3))],
                                              m.group(4) == "down")
    track = json.load(open(a.track, encoding="utf-8"))
    filled, missing = 0, []
    for frames in track.values():
        for rec in frames:
            if not rec.get("app"):
                continue
            found = pointers.get(rec["file"])
            if found is None:
                missing.append(rec["file"])
                continue
            rec["cursor"], rec["down"] = found
            filled += 1
    with open(a.track, "w", encoding="utf-8") as f:
        json.dump(track, f)
    print(f"{filled} frames take their cursor from the app")
    if missing:
        print(f"{len(missing)} have no pointer in the logs, from {missing[0]}")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
