#!/usr/bin/env python3
"""Runs the speed_* check scripts one after another and prints their table.

    call bin\\env.bat                          (the paths of the build)
    py tools/speed_gate.py                    all of checks/speed_*.script
    py tools/speed_gate.py speed_brush --runs 3
    py tools/speed_gate.py --read LOG...      only the table, of earlier runs

The numbers are p50 / p95 / worst, in milliseconds. "Ours" is the app's own
part, without the renderer's step and the present. Exits with 1 when a budget
in a script did not hold. A machine that does something else makes them
worse: the load before each run is printed with it.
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
TOOK = re.compile(r"took (\S+): right in ([\d.]+) ms, (?:answered in ([\d.]+) ms, ours ([\d.]+)|not)")


def load():
    """How busy the processors are, in percent, or None where unknown."""
    if os.name != "nt":
        return round(100 * os.getloadavg()[0] / (os.cpu_count() or 1))
    import ctypes
    import time

    def times():
        t = [ctypes.c_ulonglong() for _ in range(3)]
        ctypes.windll.kernel32.GetSystemTimes(*map(ctypes.byref, t))
        return [x.value for x in t]

    a = times()
    time.sleep(1)
    b = times()
    idle, kernel, user = (y - x for x, y in zip(a, b))
    return round(100 * (1 - idle / max(kernel + user, 1)))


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
        try:
            done = subprocess.run(
                command + ["--script", str(script)],
                cwd=ROOT, stdout=out, stderr=subprocess.STDOUT, timeout=limit,
            )
            return f"exit {done.returncode}"
        except subprocess.TimeoutExpired:
            return f"stopped after {limit} s"


def read(logs):
    frames, presses, took, failed = {}, {}, {}, []
    for log in logs:
        for line in open(log, encoding="utf8", errors="replace"):
            if m := FRAMES.search(line):
                frames.setdefault(m[1], []).append(m.groups()[1:])
            elif m := PRESSES.search(line):
                presses.setdefault(m[1], []).append(m.groups()[1:])
            elif m := TOOK.search(line):
                took.setdefault(m[1], []).append(m.groups()[1:])
            elif "FAILED" in line or "ovrig: script: " in line:
                failed.append((pathlib.Path(log).stem, line.strip()[:220]))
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
        first = [float(r[1]) for r in rows if r[1]]
        said = spread(first) if first else "none"
        if first and len(first) < len(rows):
            said += f" ({len(rows) - len(first)} not answered)"
        print(f"| {name} | {len(rows)} | {said} | {spread([float(r[0]) for r in rows])} |")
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
            before = load()
            how = play(script, log, args.layer, args.limit)
            print(f"{script.stem} {run + 1}: {how}, load {before}% before, {load()}% after", flush=True)
            ended &= not how.startswith("stopped") and "script done" in log.read_text(
                encoding="utf8", errors="replace"
            )
            logs.append(log)
    held = table(logs)
    return 0 if held and ended else 1


if __name__ == "__main__":
    sys.exit(main())
