#!/usr/bin/env python3
"""Runs the speed_* check scripts one after another and prints their table.

    call bin\\env.bat                          (the paths of the build)
    py tools/speed_gate.py                    all of checks/speed_*.script
    py tools/speed_gate.py speed_brush --runs 3
    py tools/speed_gate.py --read LOG...      only the table, of earlier runs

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
    return not failed


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("names", nargs="*")
    p.add_argument("--runs", type=int, default=1)
    p.add_argument("--layer", help="instead of the one in the script's header")
    p.add_argument("--limit", type=int, default=150, help="seconds a run may take")
    p.add_argument("--read", action="store_true", help="the names are logs of earlier runs")
    args = p.parse_args()
    if args.read:
        return 0 if table(args.names) else 1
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
    held = table(logs)
    return 0 if held and ended else 1


if __name__ == "__main__":
    sys.exit(main())
