"""Hangs the rigging course's cord strips where the cloth mover settles them,
so the cords stand still when the cloth goes on and only swing when the arm
moves.

The strips are modelled along the tube cords, a little higher than gravity
would leave them. Left like that, the cloth starts every frame from the
modelled shape and the cords sag and drift on a still arm. This script runs
usdRig's own cloth solver (hang_cords.cpp, the same kernel as the cloth
mover) on the strips with the lesson's settings and writes the result into
the starter:

* CordStrips points: the strips hanging at rest.
* CordStrips primvars:rest: each strip laid out flat and straight, at its
  modelled length and width, the strips 2 m apart. ovRig hands the cloth
  mover this as its rest shape. A cable's own shape is straight, and the
  cloth's tethers measure straight lines in the rest shape: laid out
  straight, a strip's tether runs along the strip to its own nearer end, not
  across a loop or to a neighbouring cord, so a cord swings freely and
  never gets torn between its two ends.
* CordTubes points: the tubes carried along with their strips, so the wrap
  in lesson 5 binds them where they hang (their modelled points are kept in
  CordTubes primvars:rest, and the strips' in the starter's _strips.json,
  so the script can run again).

The cord ends are held still by the pins lesson 3 paints. taps.py works out
what its taps take, as ovRig picks a tap and reaches the brush's radius
(about 0.044, from lesson 3's drags) along the strip from it; the script
holds the pinned points where they were modelled, paints the pins again on
the hanging shape and settles again until they agree, so what lesson 3 pins
is what the strips were hung with, and the cords don't drop when the cloth
goes on. It stops if the pins flip between two hangs: a point then sits at
the brush's edge, and that end's tap should move. The tethers get
lesson 5's slack, 0.2.

Run it after add_tubes.py, and again whenever the tubes or strips are
rebuilt, then check the taps with taps.py. Needs OpenUSD's Python module,
numpy and a C++17 compiler ($CXX or c++).

    python3 hang_cords.py starter/CyborgArm_start.usda
"""
import json
import os
import subprocess
import sys
import tempfile

from pxr import Gf, Sdf, Usd, UsdGeom, Vt

import taps

START = sys.argv[1]
STRIPS = "/CyborgArm/CordStrips"
TUBES = "/CyborgArm/CordTubes"
SETTLE = 800  # still frames to settle over
SETTLE_DAMPING = 4.0  # a little more than the lesson's 2, to settle sooner
CHECK = 144  # the cloth's window: the 120 frame shot and a second more
TETHER_SLACK = 0.2  # lesson 5's tether slack
SPACING = 2.0  # metres between the straight strips of the rest shape
HERE = os.path.dirname(os.path.abspath(__file__))
KERNEL = os.path.normpath(os.path.join(HERE, "..", "..", "..", "extern", "usdRig", "libs"))

stage = Usd.Stage.Open(START)
layer = stage.GetRootLayer()
strips = UsdGeom.Mesh(stage.GetPrimAtPath(STRIPS))
tubes = UsdGeom.Mesh(stage.GetPrimAtPath(TUBES))
TABLE = os.path.splitext(START)[0] + "_strips.json"
table = json.load(open(TABLE))


def rest_of(mesh):
    """The mesh's modelled points: primvars:rest once this has run, else points."""
    rest = UsdGeom.PrimvarsAPI(mesh.GetPrim()).GetPrimvar("rest")
    value = rest.Get() if rest and rest.HasValue() else None
    return [Gf.Vec3f(p) for p in (value if value else mesh.GetPointsAttr().Get())]


def modelled_strips():
    """The strips as modelled: kept in the table once this has run; before
    that, in primvars:rest (where earlier runs kept it) or the points."""
    points = rest_of(strips)
    for strip in table:
        for k, p in enumerate(strip.get("modelled", [])):
            points[strip["first_point"] + k] = Gf.Vec3f(*p)
    return points


modelled = modelled_strips()
counts = list(strips.GetFaceVertexCountsAttr().Get())
indices = list(strips.GetFaceVertexIndicesAttr().Get())
n = len(modelled)

# Every corner of a face reaches every other, as the brush's surface walk does.
neighbours = [set() for _ in range(n)]
at = 0
for count in counts:
    face = indices[at:at + count]
    at += count
    for a in face:
        neighbours[a].update(b for b in face if b != a)


def row_width(strip):
    return (strip["last_row_first_point"] - strip["first_point"]) // (strip["rows"] - 1)


def straight(points):
    """Each strip laid out flat along +Y: a row at its centre line's length
    from the first row, its points at their distances from the centre, the
    k-th strip at x = k * SPACING."""
    out = list(points)
    for k, strip in enumerate(table):
        w, first, rows = row_width(strip), strip["first_point"], strip["rows"]
        along = 0.0
        for r in range(rows):
            centre = points[first + r * w + w // 2]
            if r:
                along += (centre - points[first + (r - 1) * w + w // 2]).GetLength()
            for j in range(w):
                side = (points[first + r * w + j] - centre).GetLength()
                side = side if j > w // 2 else -side
                out[first + r * w + j] = Gf.Vec3f(k * SPACING + side, along, 0)
    return out


rest = straight(modelled)


def pins_on(points):
    """Lesson 3's pins on these points: what its taps paint (taps.py)."""
    return [int(part >= 0) for part in taps.Scene(stage, points).pins()]


work = tempfile.mkdtemp(prefix="hang_cords_")
tool = os.path.join(work, "hang_cords")
subprocess.run([os.environ.get("CXX", "c++"), "-O2", "-std=c++17", f"-I{KERNEL}",
                os.path.join(HERE, "hang_cords.cpp"), "-o", tool], check=True)


def settle(start, pinned):
    src, out = os.path.join(work, "in.txt"), os.path.join(work, "out.txt")
    with open(src, "w") as f:
        f.write(f"{n} {len(counts)} {len(indices)}\n")
        f.writelines(f"{p[0]!r} {p[1]!r} {p[2]!r}\n" for p in rest)
        f.write(" ".join(map(str, counts)) + "\n")
        f.write(" ".join(map(str, indices)) + "\n")
        f.write(" ".join(map(str, pinned)) + "\n")
        f.writelines(f"{p[0]!r} {p[1]!r} {p[2]!r}\n" for p in start)
    run = subprocess.run([tool, src, out, str(SETTLE), str(SETTLE_DAMPING), str(CHECK),
                          str(TETHER_SLACK)],
                         check=True, capture_output=True, text=True)
    values = open(out).read().split()
    return [Gf.Vec3f(*map(float, values[3 * i:3 * i + 3])) for i in range(n)], run.stdout


# Settle with the pins the taps paint on the strips as the starter has them
# (the modelled shape, the first time), then repaint on the hanging shape and
# settle again until the pinned points stop changing. A pinned point sits where
# it was modelled, in its jack: one pinned only after an earlier round let it
# sag goes back there, or the cord's end would be held crumpled.
hanging, pinned, report, seen = modelled, None, "", []
for round_ in range(6):
    again = pins_on(strips.GetPointsAttr().Get() if round_ == 0 else hanging)
    if again == pinned:
        break
    if again in seen:
        sys.exit("the pins flip between hangs: a point sits right at the brush's edge;"
                 " move that end's tap (taps.py) and run this again")
    seen.append(again)
    pinned = again
    start = [modelled[i] if pinned[i] else hanging[i] for i in range(n)]
    hanging, report = settle(start, pinned)
    print(f"round {round_ + 1}: {sum(pinned)} of {n} points pinned")
else:
    sys.exit("the pins did not settle in six rounds")
print(report, end="")

# Carry each tube along its strip: a tube point keeps its place in the frame
# of the nearest stretch of the strip's centre line (across, along, out).


def frames(points, strip):
    w, first, rows = row_width(strip), strip["first_point"], strip["rows"]
    centres = [points[first + r * w + w // 2] for r in range(rows)]
    out = []
    for r in range(rows):
        along = centres[min(r + 1, rows - 1)] - centres[max(r - 1, 0)]
        across = points[first + r * w + w - 1] - points[first + r * w]
        along = along.GetNormalized()
        across = (across - along * (across * along)).GetNormalized()
        out.append((centres[r], across, along, Gf.Cross(across, along)))
    return out


def blend(a, b, t):
    c = a[0] * (1 - t) + b[0] * t
    x = (a[1] * (1 - t) + b[1] * t)
    y = (a[2] * (1 - t) + b[2] * t).GetNormalized()
    x = (x - y * (x * y)).GetNormalized()
    return c, x, y, Gf.Cross(x, y)


arm = Usd.Stage.Open(layer.ComputeAbsolutePath("./cyborg_arm.usdc"))
sizes = {p.GetName()[5:]: len(UsdGeom.Mesh(p).GetPointsAttr().Get())
         for p in arm.Traverse() if p.GetTypeName() == "Mesh" and p.GetName().startswith("Cord_")}
tube_modelled = rest_of(tubes)
tube_hanging = list(tube_modelled)
base = 0
for name in sorted(sizes):  # add_tubes.py gathers the cords in name order
    strip = next(s for s in table if s["name"] == name)
    before, after = frames(modelled, strip), frames(hanging, strip)
    for i in range(base, base + sizes[name]):
        p = tube_modelled[i]
        best = None
        for r in range(len(before) - 1):
            a, b = before[r][0], before[r + 1][0]
            seg = b - a
            t = min(1.0, max(0.0, ((p - a) * seg) / max(seg * seg, 1e-12)))
            d = (p - (a + seg * t)).GetLength()
            if best is None or d < best[0]:
                best = (d, r, t)
        _, r, t = best
        c, x, y, z = blend(before[r], before[r + 1], t)
        local = p - c
        u, v, w_ = local * x, local * y, local * z
        c, x, y, z = blend(after[r], after[r + 1], t)
        tube_hanging[i] = Gf.Vec3f(c + x * u + y * v + z * w_)
    base += sizes[name]
assert base == len(tube_modelled), "CordTubes does not match the arm's cords; run add_tubes.py"

for mesh, kept, points in ((strips, rest, hanging), (tubes, tube_modelled, tube_hanging)):
    mesh.GetPointsAttr().Set(Vt.Vec3fArray(points))
    mesh.GetExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(Vt.Vec3fArray(points)))
    UsdGeom.PrimvarsAPI(mesh.GetPrim()).CreatePrimvar(
        "rest", Sdf.ValueTypeNames.Point3fArray, UsdGeom.Tokens.vertex
    ).Set(Vt.Vec3fArray(kept))
layer.Save()
# The table keeps each strip's modelled points, one point to a line.
shapes = {}
for strip in table:
    first, count = strip["first_point"], strip["rows"] * row_width(strip)
    shapes[strip["name"]] = ",\n  ".join(
        json.dumps([round(float(v), 7) for v in modelled[i]]) for i in range(first, first + count))
    strip["modelled"] = "@" + strip["name"]
text = json.dumps(table, indent=1)
for name, shape in shapes.items():
    text = text.replace(f'"@{name}"', f"[\n  {shape}\n ]")
with open(TABLE, "w") as f:
    f.write(text + "\n")
sag = max((a - b).GetLength() for a, b in zip(hanging, modelled))
print(f"CordStrips hung: cords sag up to {sag * 1000:.0f} mm from their modelled shape")
