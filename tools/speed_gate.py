#!/usr/bin/env python3
"""Runs the speed_* check scripts one after another and prints their table.

    call bin\\env.bat                          (the paths of the build)
    py tools/speed_gate.py                    all of checks/speed_*.script
    py tools/speed_gate.py speed_brush --runs 3
    py tools/speed_gate.py --read LOG...      only the table, of earlier runs
    py tools/speed_gate.py --points           and the acts without the app, from
                                              the edit to the deformed points

The numbers are p50 / p95 / worst, in milliseconds. "Ours" is the app's own
part, without the renderer's step and the present. Exits with 1 when a budget
in a script did not hold. A machine that does something else makes them
worse: how busy others kept it during a run is printed with it.
"""
import argparse
import math
import os
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
THREE = r"([\d.]+) / ([\d.]+) / ([\d.]+)"
FRAMES = re.compile(rf"lap (\S+): ms .*: ours {THREE}, of that input {THREE}; renderer {THREE}")
PRESSES = re.compile(
    rf"lap (\S+): ms .*: (\d+) presses answered in {THREE}, ours of that {THREE}; "
    r"(\d+) in the next frame, (\d+) only on lifting, (\d+) never"
)
TOOK = re.compile(r"took (\S+): (?:right in ([\d.]+) ms|never right), (?:answered in ([\d.]+) ms, ours ([\d.]+)|not)")

# From the start of the app; the window must be drawing within START ms.
WINDOW = re.compile(r"a window with a picture (\d+) ms after the start")
STANDS = re.compile(r"the stage at rest in it (\d+) ms after the start")
POSED = re.compile(r"the stage posed in it (\d+) ms after the start")
START = 300

ACT = re.compile(rf"^act (\S+): do {THREE}, undo {THREE}, redo {THREE}")
NOT = re.compile(r"^act (\S+): (?:refused|not undone)")

# What Maya with mix takes for the same act on the same mesh, in ms: from the
# edit to the deformed points, and in its window until it is drawn (None where
# that was not timed). Then what it must take here: until the first answer
# shows, and until it is right. Mix's own number is the bar where nothing
# lower was set, and 100 ms where mix is slower than that.
FRAME = 33
MIX = {
    "shapes_clear_1": (12.4, 20.1, FRAME, 12),
    "shapes_clear_5": (25.5, None, FRAME, 20),
    "shapes_clear_20": (77.2, None, FRAME, 50),
    "shapes_scale_1": (25.8, 36.6, FRAME, 12),
    "shapes_scale_5": (67.9, None, FRAME, 20),
    "shapes_scale_20": (264, None, FRAME, 50),
    "shapes_prune_1": (33.0, 49.9, FRAME, 33),
    "shapes_prune_5": (162, None, FRAME, 50),
    "shapes_prune_20": (553, None, FRAME, 50),
    "shapes_mirror_1": (141, None, FRAME, 80),
    "shapes_mirror_5": (247, None, FRAME, 80),
    "shapes_mirror_20": (831, None, FRAME, 80),
    "shapes_copy_1": (7.9, None, FRAME, FRAME),
    "shapes_copy_5": (28.0, None, FRAME, FRAME),
    "shapes_copy_20": (103, None, FRAME, 100),
    "shapes_paste_1": (22.6, 31.2, FRAME, 22),
    "shapes_paste_5": (54.8, None, FRAME, 54),
    "shapes_paste_20": (186, None, FRAME, 100),
    "joints_lock_1": (44.2, 60.9, FRAME, FRAME),
    "joints_unlock_1": (44.6, None, FRAME, FRAME),
    "joints_lock_20": (61.4, None, FRAME, FRAME),
    "joints_unlock_20": (55.7, None, FRAME, FRAME),
    "joints_lock_others_1": (50.6, 67.8, FRAME, FRAME),
    "joints_mirror_20": (377, None, FRAME, 100),
    "joints_prune_20": (315, None, FRAME, 100),
    # Mix is there at once; here the rig is shown on the way for 0.10 s, so what
    # counts is that it sets off in the next frame.
    "go": (38.0, 89.0, FRAME, 150),
    "neutral": (62.4, 87.0, FRAME, 150),
    "new_shape": (63.4, None, 60, 100),
    "duplicate_1": (28.7, None, 30, 100),
    "combine_2": (60.4, None, 60, 100),
    "delete_1": (52.9, None, 60, 100),
    "off_1": (40.1, 76.8, FRAME, 100),
    "deformer_shapes": (6.8, 34.2, FRAME, FRAME),
    "deformer_skin": (3.3, 11.8, FRAME, FRAME),
}
# Undo and redo of an edit of offsets, there and here.
MIX_BACK = (9.0, 18.0, 16)
# From a press to the picture there is a frame to draw on top.
DRAWN = 16


class Load:
    """How busy other programs keep the processors while a run plays, in
    percent, where the system says."""

    def __init__(self):
        self.began = self.busy()

    @staticmethod
    def busy():
        """Seconds of work done and the seconds there were, of all cores."""
        if os.name != "nt":
            return None
        import ctypes

        t = [ctypes.c_ulonglong() for _ in range(3)]
        ctypes.windll.kernel32.GetSystemTimes(*map(ctypes.byref, t))
        idle, kernel, user = (x.value / 1e7 for x in t)
        return kernel + user - idle, kernel + user

    def of_others(self, child):
        """Since the beginning, without what the finished `child` did."""
        if not self.began:
            return f"{100 * os.getloadavg()[0] / (os.cpu_count() or 1):.0f}% load"
        import ctypes

        t = [ctypes.c_ulonglong() for _ in range(4)]
        ctypes.windll.kernel32.GetProcessTimes(
            ctypes.c_void_p(int(child._handle)), *map(ctypes.byref, t)
        )
        own = (t[2].value + t[3].value) / 1e7
        done, there = (y - x for x, y in zip(self.began, self.busy()))
        return f"{100 * (done - own) / max(there, 1e-9):.0f}% of the processors busy with other programs"


def spread(values):
    """p50 / p95 / worst, each one of the values."""
    s = sorted(values)
    at = lambda share: s[max(math.ceil(share * len(s)), 1) - 1]
    return f"{at(0.5):.1f} / {at(0.95):.1f} / {s[-1]:.1f}"


def play(script, log, layer, limit):
    app = pathlib.Path(os.environ["OVRIG_BUILD"]) / "cargo" / "release" / "ovrig"
    if os.name == "nt":
        app = app.with_suffix(".exe")
    header = script.read_text(encoding="utf8")
    found = re.search(r"--layer\s+(\S+)", header)
    size = re.search(r"--size\s+(\S+)", header)
    command = [str(app), "--layer", layer or found[1], "--size", size[1], "--no-vsync"]
    with open(log, "w", encoding="utf8", errors="replace") as out:
        others = Load()
        child = subprocess.Popen(
            command + ["--script", str(script)], cwd=ROOT, stdout=out, stderr=subprocess.STDOUT
        )
        try:
            ended = f"exit {child.wait(limit)}"
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
            ended = f"stopped after {limit} s"
        return f"{ended}, {others.of_others(child)}"


def read(logs):
    frames, presses, took, failed = {}, {}, {}, []
    for log in logs:
        row = "?"  # A budget is held against the lap or the act before it.
        for line in open(log, encoding="utf8", errors="replace"):
            if m := re.search(r"(?:lap|took) (\S+): ", line):
                row = m[1]
            if m := FRAMES.search(line):
                frames.setdefault(m[1], []).append(m.groups()[1:])
            elif m := PRESSES.search(line):
                presses.setdefault(m[1], []).append(m.groups()[1:])
            elif m := TOOK.search(line):
                took.setdefault(m[1], []).append(m.groups()[1:])
            elif "FAILED" in line or "ovrig: script: " in line:
                failed.append((f"{pathlib.Path(log).stem} {row}", line.strip()[:220]))
    return frames, presses, took, failed


def starts(logs):
    """Prints how the runs started and says whether each was in time."""
    said = [open(log, encoding="utf8", errors="replace").read() for log in logs]
    of = lambda p: [float(m[1]) for m in map(p.search, said) if m]
    windows, stands, posed = of(WINDOW), of(STANDS), of(POSED)
    if not windows:
        return True
    late = sum(ms > START for ms in windows)
    print("\n| Start | times | ms |\n|---|---|---|")
    print(f"| a window that draws, {START} or less | {len(windows)}, {late} late | {spread(windows)} |")
    for what, times in (("at rest", stands), ("posed", posed)):
        if times:
            print(f"| the stage {what} in it | {len(times)} | {spread(times)} |")
    return not late


def table(logs):
    frames, presses, took, failed = read(logs)
    # Of several runs of a lap, the middle one of each number.
    middle = lambda rows, i: sorted(float(r[i]) for r in rows)[len(rows) // 2]
    three = lambda rows, i: " / ".join(f"{middle(rows, i + k):.1f}" for k in range(3))
    print("\n| Frames | ours | input | renderer |\n|---|---|---|---|")
    for name, rows in frames.items():
        print(f"| {name} | {three(rows, 0)} | {three(rows, 3)} | {three(rows, 6)} |")
    print("\n| Presses | first answer | ours | next frame, on lifting, never |\n|---|---|---|---|")
    for name, rows in presses.items():
        kinds = ", ".join(str(sum(int(r[i]) for r in rows)) for i in (7, 8, 9))
        print(f"| {name} | {three(rows, 1)} | {three(rows, 4)} | {kinds} |")
    print("\n| Act | times | first answer | right picture |\n|---|---|---|---|")
    for name, rows in took.items():
        said = []
        for i in (1, 0):
            had = [float(r[i]) for r in rows if r[i]]
            never = len(rows) - len(had)
            said.append((spread(had) if had else "") + (f" ({never} never)" if never else ""))
        print(f"| {name} | {len(rows)} | {said[0]} | {said[1]} |")
    if failed:
        print("\nOver budget, or not as expected:")
        for script, line in failed:
            print(f"  {script}: {line}")
    return starts(logs) and not failed


def points(layer, mesh, body, log, limit):
    """Times the acts without the app; whole rig, or the mesh's skin and
    shapes alone."""
    exe = pathlib.Path(os.environ["OVRIG_BUILD"]) / "cargo/release/examples"
    exe = exe / ("act_times.exe" if os.name == "nt" else "act_times")
    others = Load()
    with open(log, "w", encoding="utf8", errors="replace") as out:
        child = subprocess.Popen(
            [exe, layer, mesh] + ["body"] * body, cwd=ROOT, stdout=out, stderr=out
        )
        try:
            child.wait(limit)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
    acts = {}
    for line in open(log, encoding="utf8", errors="replace"):
        if m := ACT.search(line):
            n = [float(x) for x in m.groups()[1:]]
            name = m[1]
            if name.split("_")[0] in ("clear", "scale", "prune", "mirror", "paste"):
                name = f"shapes_{name}"
            acts[name], acts[f"{name}.undo"], acts[f"{name}.redo"] = n[:3], n[3:6], n[6:]
        elif m := NOT.search(line):
            acts[m[1]] = line.split(": ", 1)[1].strip()
    return acts, others.of_others(child)


def against_mix(took, whole, body):
    """Prints ours beside mix's and says whether every one is within its bar."""
    held = True
    shapes = [n for n in MIX if n.startswith("shapes_") and "copy" not in n]
    rows = dict(MIX)
    for name in shapes:
        for back in ("undo", "redo"):
            there, drawn, must = MIX_BACK
            rows[f"{name}.{back}"] = (there, drawn, FRAME, must)
    median = lambda ns: sorted(ns)[len(ns) // 2]
    print("\nBeside Maya with mix, medians in ms. Over its bar: *")
    print("| Act | mix, points | mix, drawn | must be: shown / right | points, whole rig"
          " | points, mesh alone | first answer | right picture |\n" + "|---" * 8 + "|")

    def cell(value, bar):
        nonlocal held
        if value is None:
            return "-"
        if isinstance(value, str):
            held = False
            return value
        held &= value <= bar
        return f"{value:.1f}{'*' if value > bar else ''}"

    for name, (there, drawn, shown, right) in rows.items():
        ran = took.get(name, [])
        answered = [float(r[1]) for r in ran if r[1]]
        landed = [float(r[0]) for r in ran if r[0]]
        of = lambda acts: v[0] if isinstance(v := acts.get(name), list) else v
        cells = [
            cell(of(whole), right),
            cell(of(body), right),
            cell(median(answered) if answered else None, shown),
            cell(median(landed) if landed else None, right + DRAWN),
        ]
        print(f"| {name} | {there} | {drawn or '-'} | {shown} / {right} | {' | '.join(cells)} |")
    return held


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("names", nargs="*")
    p.add_argument("--runs", type=int, default=1)
    p.add_argument("--layer", help="instead of the one in the script's header")
    p.add_argument("--limit", type=int, default=150, help="seconds a run may take")
    p.add_argument("--read", action="store_true", help="the names are logs of earlier runs")
    p.add_argument("--points", action="store_true", help="also time the acts without the app")
    p.add_argument("--mesh", default="/Biped/Geom/body_geo", help="the mesh of --points")
    args = p.parse_args()
    if args.read:
        held = table(args.names)
        return 0 if against_mix(read(args.names)[2], {}, {}) and held else 1
    scripts = [ROOT / "checks" / f"{n}.script" for n in args.names]
    scripts = scripts or sorted((ROOT / "checks").glob("speed_*.script"))
    out = pathlib.Path(os.environ["OVRIG_BUILD"]) / "speed"
    out.mkdir(parents=True, exist_ok=True)
    logs, ended = [], True
    for script in scripts:
        for run in range(args.runs):
            log = out / f"{script.stem}.{run + 1}.log"
            how = play(script, log, args.layer, args.limit)
            print(f"{script.stem} {run + 1}: {how}", flush=True)
            ended &= not how.startswith("stopped") and "script done" in log.read_text(
                encoding="utf8", errors="replace"
            )
            logs.append(log)
    whole = body = {}
    if args.points:
        layer = args.layer or "extern/usdRig/examples/biped/Biped_stack.usda"
        whole, how = points(layer, args.mesh, False, out / "points.log", 600)
        print(f"points, whole rig: {how}", flush=True)
        body, how = points(layer, args.mesh, True, out / "points_body.log", 600)
        print(f"points, mesh alone: {how}", flush=True)
        ended &= bool(whole and body)
    held = table(logs)
    held &= against_mix(read(logs)[2], whole, body)
    return 0 if held and ended else 1


if __name__ == "__main__":
    sys.exit(main())
