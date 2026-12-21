#!/usr/bin/env python3
"""Writes the ball-with-a-tail course's two starter files into DIR:

    python tutorial/balltail/tools/make_starter.py tutorial/balltail/starter

BallTail.usda is the character: a blue ball with two eyes and a big fluffy
orange tail of four pieces with a cream tip, rigged with six controls. BallTailShot.usda is the
shot the lessons open: the character on a floor in front of a wall, every
channel of every control an empty curve, frames 1 to 70 at 24 fps. The
floor is wide enough for the ball to hop across it, left to right.

Units are those of the beginner course's cube (metersPerUnit 0.01, Y up):
the ball is 2 units across and sits on the floor, its base at y = 0, its
front (the eyes) toward +Z but turned a little to its right (+X), the way
it hops, so it looks where it goes. The tail comes out of its left side
(-X).

The controls, nested as an animator wants them:

    Ball                  the whole character; its pivot is the middle of
                          the ball's base. A circle around the ball.
      Squash              scales the ball (and the eyes) about that same
                          base, so the contact never leaves the floor. A
                          small diamond above the ball. The tail is not
                          under it, so squash never bends the tail.
      Tail1               the tail's root, inside the ball's left side
        Tail2             each one a piece further along; turning one
          Tail3           carries every piece after it (FK), and turning
            Tail4         all four the same way curls the tail

Each tail piece is a rigid clump of fur tufts round a soft core, carried by
its own matrix mover; the cream tufts at the tip ride on Tail4 with a mover
of their own. The tail is broad where it leaves the ball, over half the
ball's width, and tapers to a point about one and a half ball widths out. Each piece's fluff reaches
a little over the next piece's root, so a bend shows no gap. Each tail
control's circle is drawn bigger than the fluff, so it can be clicked above
it. +rz on a tail control turns its piece's tip down.

Stdlib only; run it again after changing a size here."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "starter")

ICONS = "@../../../extern/usdRig/icons/{}.png@"
BLUE = (0.16, 0.42, 0.9)
ORANGE = [(0.98, 0.55, 0.1), (0.9, 0.42, 0.08)]
CREAM = (0.98, 0.9, 0.74)
WHITE = (0.96, 0.96, 0.96)
BLACK = (0.02, 0.02, 0.025)
FLOOR = (0.45, 0.47, 0.5)
WALL = (0.72, 0.75, 0.8)

EYE_TURN = 0.3                   # how far the eyes turn toward +X
RADIUS = 1.0                     # the ball's
CENTRE = (0.0, 1.0, 0.0)
# The tail: each piece's root (relative to the one before it; the first
# relative to the ball's base), its length and its control circle's radius.
# The circles clear the fluff at each root (rig() checks), and the lessons
# click them at their tops (write_stories.py's TAIL_PTS).
TAIL = [
    # name,   root,              length, circle
    ("Tail1", (-0.85, 0.9, 0.0), 0.80, 0.85),
    ("Tail2", (-0.80, 0.0, 0.0), 0.75, 0.75),
    ("Tail3", (-0.75, 0.0, 0.0), 0.70, 0.65),
    ("Tail4", (-0.70, 0.0, 0.0), 0.65, 0.5),
]
# The fluff's outline: its radius along the tail, from Tail1's root (0) to
# the tip, as (distance, radius); tufts of fur sit on it.
FLUFF = [(0.0, 0.58), (0.35, 0.62), (0.8, 0.58), (1.3, 0.5), (1.8, 0.4),
         (2.3, 0.27), (2.65, 0.15), (2.9, 0.05)]
TUFTS = 8            # tufts round the tail at each step along it
TUFT_STEP = 0.13     # between those steps
OVERLAP = 0.12       # how far a piece's fluff reaches past the next root
TIP_FROM = 2.45      # where along the tail the cream tip starts
SQUASH_GUIDE = (0.0, 2.6, 0.0)   # the diamond's middle, above the ball
SQUASH_SIZE = 0.18
BALL_GUIDE = 1.2                 # the ball's circle's radius
FLOOR_BOX = (-7.5, 5.5, -1.5, 1.5)   # x0 x1 z0 z1
WALL_TOP = 6.0
FRAMES = (1, 70)
AVARS = ["rx", "ry", "rz", "sx", "sy", "sz", "tx", "ty", "tz"]


def num(v):
    v = round(v, 5)
    if v == 0:
        v = 0.0
    text = f"{v:.5f}".rstrip("0").rstrip(".")
    return text if text not in ("", "-0") else "0"


def vec(p):
    return "(" + ", ".join(num(c) for c in p) + ")"


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def norm(a):
    n = math.sqrt(dot(a, a)) or 1.0
    return tuple(x / n for x in a)


class Mesh:
    """Points, vertex normals and faces, each face wound so that it faces
    the way its points' normals do (counterclockwise seen from outside)."""

    def __init__(self):
        self.points, self.normals, self.faces = [], [], []

    def add(self, point, normal):
        self.points.append(point)
        self.normals.append(norm(normal))
        return len(self.points) - 1

    def face(self, *ids):
        a, b, c = (self.points[i] for i in ids[:3])
        facing = cross(sub(b, a), sub(c, a))
        outward = [sum(self.normals[i][k] for i in ids) for k in range(3)]
        if dot(facing, outward) < 0:
            ids = tuple(reversed(ids))
        self.faces.append(ids)

    def ellipsoid(self, centre, radii, around=32, down=20):
        rx, ry, rz = radii
        top = self.add((centre[0], centre[1] + ry, centre[2]), (0, 1, 0))
        rings = []
        for i in range(1, down):
            phi = math.pi * i / down
            ring = []
            for j in range(around):
                th = 2 * math.pi * j / around
                d = (math.sin(phi) * math.cos(th), math.cos(phi), math.sin(phi) * math.sin(th))
                p = (centre[0] + rx * d[0], centre[1] + ry * d[1], centre[2] + rz * d[2])
                ring.append(self.add(p, (d[0] / rx, d[1] / ry, d[2] / rz)))
            rings.append(ring)
        bottom = self.add((centre[0], centre[1] - ry, centre[2]), (0, -1, 0))
        for j in range(around):
            k = (j + 1) % around
            self.face(top, rings[0][j], rings[0][k])
            for a, b in zip(rings, rings[1:]):
                self.face(a[j], b[j], b[k], a[k])
            self.face(bottom, rings[-1][k], rings[-1][j])

    def tube(self, root, length, r0, r1, around=20, along=4):
        """A tapered tube from root along -X."""
        slope = (r0 - r1) / length
        rows = []
        for i in range(along + 1):
            s = length * i / along
            r = r0 + (r1 - r0) * i / along
            row = []
            for j in range(around):
                th = 2 * math.pi * j / around
                c, n = math.cos(th), math.sin(th)
                p = (root[0] - s, root[1] + r * c, root[2] + r * n)
                row.append(self.add(p, (-slope, c, n)))
            rows.append(row)
        for a, b in zip(rows, rows[1:]):
            for j in range(around):
                k = (j + 1) % around
                self.face(a[j], b[j], b[k], a[k])

    def sleeve(self, root, s0, s1, radius, around=14, step=0.1):
        """A soft core from root along -X, radius(s) wide at s along the
        tail (s0 at root, s1 at its far end)."""
        n = max(2, math.ceil((s1 - s0) / step))
        rows = []
        for i in range(n + 1):
            s = s0 + (s1 - s0) * i / n
            r = radius(s)
            slope = (radius(s + 0.01) - radius(s - 0.01)) / 0.02
            row = []
            for j in range(around):
                th = 2 * math.pi * j / around
                c, n_ = math.cos(th), math.sin(th)
                p = (root[0] - (s - s0), root[1] + r * c, root[2] + r * n_)
                row.append(self.add(p, (slope, c, n_)))
            rows.append(row)
        for a, b in zip(rows, rows[1:]):
            for j in range(around):
                k = (j + 1) % around
                self.face(a[j], b[j], b[k], a[k])

    def tuft(self, base, along, width, length, around=6):
        """A clump of fur: a round head of the given width at base, tapering
        to a point length further on along `along`."""
        u = norm(along)
        v = norm(cross(u, (0, 0, 1)) if abs(u[2]) < 0.9 else cross(u, (0, 1, 0)))
        w = cross(u, v)

        def at(x, r, th, dx):
            # A point x along u and r out at angle th; dx is dr/dx there.
            rad = tuple(math.cos(th) * v[k] + math.sin(th) * w[k] for k in range(3))
            p = tuple(base[k] + x * u[k] + r * rad[k] for k in range(3))
            return self.add(p, tuple(rad[k] - dx * u[k] for k in range(3)))

        front = self.add(tuple(base[k] - width * u[k] for k in range(3)), tuple(-c for c in u))
        rings = []
        for phi in (math.pi / 4, math.pi / 2):           # the head
            x, r = -width * math.cos(phi), width * math.sin(phi)
            rings.append([at(x, r, 2 * math.pi * j / around, math.cos(phi) / math.sin(phi))
                          for j in range(around)])
        for t in (1 / 3, 2 / 3):                          # the taper
            r = width * (1 - t) ** 0.8
            dx = -0.8 * width * (1 - t) ** -0.2 / length
            rings.append([at(length * t, r, 2 * math.pi * j / around, dx) for j in range(around)])
        point = self.add(tuple(base[k] + length * u[k] for k in range(3)), u)
        for j in range(around):
            k = (j + 1) % around
            self.face(front, rings[0][k], rings[0][j])
            for a, b in zip(rings, rings[1:]):
                self.face(a[j], a[k], b[k], b[j])
            self.face(point, rings[-1][j], rings[-1][k])

    def quad(self, corners, normal):
        ids = [self.add(p, normal) for p in corners]
        self.face(*ids)

    def extent(self):
        lo = [min(p[k] for p in self.points) for k in range(3)]
        hi = [max(p[k] for p in self.points) for k in range(3)]
        return lo, hi

    def usda(self, name, colour, indent, doc=None):
        pad = " " * indent
        lo, hi = self.extent()
        lines = [f'{pad}def Mesh "{name}"', f"{pad}{{"]
        if doc:
            lines += [f"{pad}    # {line}" for line in doc]
        lines += [
            f"{pad}    float3[] extent = [{vec(lo)}, {vec(hi)}]",
            f"{pad}    int[] faceVertexCounts = [{', '.join(str(len(f)) for f in self.faces)}]",
            f"{pad}    int[] faceVertexIndices = [{', '.join(str(i) for f in self.faces for i in f)}]",
            f"{pad}    normal3f[] normals = [{', '.join(vec(n) for n in self.normals)}] (",
            f'{pad}        interpolation = "vertex"',
            f"{pad}    )",
            f"{pad}    point3f[] points = [{', '.join(vec(p) for p in self.points)}]",
            f"{pad}    color3f[] primvars:displayColor = [{vec(colour)}]",
            f'{pad}    uniform token subdivisionScheme = "none"',
            f"{pad}}}",
        ]
        return lines


def matrix(t):
    return f"( (1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), ({num(t[0])}, {num(t[1])}, {num(t[2])}, 1) )"


def control(name, rest, guide, indent, children=()):
    pad = " " * indent
    shape, size, offset, extra = guide
    lines = [
        f'{pad}def RigExecControl "{name}" (',
        f'{pad}    prepend apiSchemas = ["RigExecControlAPI", "NodeGraphNodeAPI"]',
        f"{pad})",
        f"{pad}{{",
    ]
    for a in AVARS:
        lines.append(f"{pad}    double avars:{a} = {1 if a.startswith('s') else 0}")
    lines += [
        f"{pad}    double guide:scaleX = {num(size)}",
        f"{pad}    double guide:scaleY = {num(size)}",
        f"{pad}    double guide:scaleZ = {num(size)}",
        f"{pad}    double3 guide:offset = {vec(offset)}",
    ]
    lines += [f"{pad}    {e}" for e in extra]
    lines += [
        f'{pad}    uniform token guide:shape = "{shape}"',
        f"{pad}    matrix4d rest:space = {matrix(rest)}",
        f"{pad}    uniform asset ui:nodegraph:node:icon = {ICONS.format('control')}",
    ]
    for child in children:
        lines.append("")
        lines += child
    lines.append(f"{pad}}}")
    return lines


def mover(name, mesh, ctrl):
    pad = " " * 12
    return [
        f'{pad}def RigExecMatrixMover "{name}" (',
        f'{pad}    prepend apiSchemas = ["RigExecMoverAPI", "NodeGraphNodeAPI"]',
        f"{pad})",
        f"{pad}{{",
        f"{pad}    float inputs:defaultWeight = 1",
        f"{pad}    rel rigExec:moves = </BallTailAsset/Geom/{mesh}.points>",
        f"{pad}    rel rigExec:transform = </BallTailAsset/Rig/Controls/{ctrl}> (",
        f'{pad}        rigExecReadPhase = "final"',
        f"{pad}    )",
        f"{pad}    uniform asset ui:nodegraph:node:icon = {ICONS.format('matrix_mover')}",
        f"{pad}}}",
    ]


def fluff(s):
    """The fluff's outline radius at s along the tail (FLUFF, eased)."""
    s = min(max(s, FLUFF[0][0]), FLUFF[-1][0])
    for (s0, r0), (s1, r1) in zip(FLUFF, FLUFF[1:]):
        if s <= s1:
            f = (1 - math.cos(math.pi * (s - s0) / (s1 - s0))) / 2
            return r0 + (r1 - r0) * f
    return FLUFF[-1][1]


def wobble(a, b):
    """A repeatable number in [0, 1) for tuft a of ring b."""
    return (math.sin(a * 12.9898 + b * 78.233) * 43758.5453) % 1.0


def fur(at, s0, s1, tip):
    """The tufts on the stretch of tail from s0 to s1, the piece's root at
    `at`. Tufts from TIP_FROM on go to `tip` when it is given."""
    body = Mesh()
    k = round(s0 / TUFT_STEP)
    s = k * TUFT_STEP + 0.04
    while s < s1:
        r = fluff(s)
        for j in range(TUFTS):
            a, b = wobble(j, k), wobble(k, j + 7)
            th = 2 * math.pi * (j + 0.5 * (k % 2) + 0.6 * (a - 0.5)) / TUFTS
            c, n = math.cos(th), math.sin(th)
            out = 0.6 + 0.4 * b
            x = at[0] - (s - s0) - 0.04 * (b - 0.5)
            base = (x, at[1] + 0.45 * r * c, at[2] + 0.45 * r * n)
            mesh = tip if tip is not None and s >= TIP_FROM else body
            mesh.tuft(base, (-1.0, out * c, out * n), r * (0.42 + 0.1 * a), r * (0.7 + 0.25 * b))
        k += 1
        s = k * TUFT_STEP + 0.04
    return body


def tail_roots():
    """Each tail control's rest position in the asset (world at rest)."""
    out, at = [], (0.0, 0.0, 0.0)
    for name, root, length, circle in TAIL:
        at = tuple(a + b for a, b in zip(at, root))
        out.append(at)
    return out


def rig():
    circle = ['uniform token guide:planeNormal = "Z"']
    # The tail controls, innermost first.
    nested = None
    paths = []
    for depth, (name, root, length, ring) in reversed(list(enumerate(TAIL))):
        indent = 16 + 4 * depth
        nested = control(name, root, ("circle", ring, (0, 0, 0), circle), indent,
                         [nested] if nested else [])
    # guide:offset is in the control's own units: the guide's scale sizes
    # the shape, not how far it sits from the pivot.
    squash = control("Squash", (0, 0, 0), ("diamond", SQUASH_SIZE, SQUASH_GUIDE, []), 16)
    ball = control("Ball", (0, 0, 0), ("circle", BALL_GUIDE, CENTRE, circle), 12,
                   [squash, nested])
    for i, (name, *_rest) in enumerate(TAIL):
        paths.append("Ball/" + "/".join(t[0] for t in TAIL[: i + 1]))

    body = Mesh()
    body.ellipsoid(CENTRE, (RADIUS,) * 3)
    whites, pupils = Mesh(), Mesh()
    for side in (-1, 1):
        d = norm((0.34 * side + EYE_TURN, 0.3, 0.89))
        at = tuple(c + RADIUS * k for c, k in zip(CENTRE, d))
        whites.ellipsoid(at, (0.2, 0.25, 0.12), 20, 12)
        out = tuple(a + 0.1 * k for a, k in zip(at, d))
        pupils.ellipsoid(out, (0.085, 0.11, 0.05), 16, 10)
    tails = []
    roots = tail_roots()
    tip = Mesh()
    s0 = 0.0
    for i, ((name, root, length, ring), at) in enumerate(zip(TAIL, roots)):
        last = i + 1 == len(TAIL)
        s1 = s0 + length + (0 if last else OVERLAP)
        piece = fur(at, s0, s1, tip if last else None)
        core = 0.6 * fluff(s0)
        piece.ellipsoid(at, (core,) * 3, 14, 8)
        piece.sleeve(at, s0, s1, lambda s: 0.6 * fluff(s))
        if last:
            # The very tip: one long tuft straight out.
            end = (at[0] - length + 0.12, at[1], at[2])
            tip.tuft(end, (-1.0, 0.0, 0.0), 0.12, 0.34)
        else:
            piece.ellipsoid((at[0] - (s1 - s0), at[1], at[2]), (0.6 * fluff(s1),) * 3, 14, 8)
        tails.append(piece)
        s0 += length
    # Every circle has to clear the fluff at its root, or a click on it
    # would land on the tail.
    for i, ((name, root, length, ring), at) in enumerate(zip(TAIL, roots)):
        if i == 0:
            continue
        reach = max(math.hypot(p[1] - at[1], p[2] - at[2])
                    for m in tails + [tip] for p in m.points if abs(p[0] - at[0]) < 0.06)
        assert ring > reach + 0.05, f"{name}'s circle ({ring}) is inside the fluff ({reach:.3f})"

    lines = [
        "#usda 1.0",
        "(",
        '    """',
        "    The ball-with-a-tail course's character: a blue ball with two eyes",
        "    and a fluffy orange tail of four pieces, with a cream tip, coming",
        "    out of its left side. Written by tutorial/balltail/tools/make_starter.py.",
        "",
        "    Ball is the whole character, its pivot the middle of the ball's",
        "    base. Squash, under it, scales the ball and the eyes about that",
        "    base: sy down and sx up to squash, the other way to stretch. Tail1",
        "    to Tail4 are nested inside Ball, each carrying the ones after it,",
        "    so turning all four the same way curls the tail; +rz turns a",
        "    piece's tip down. Every control has nine channels: tx ty tz, rx ry",
        "    rz (degrees, XYZ order) and sx sy sz.",
        "",
        "    The ball is 2 units across, on the ground at y = 0 (Y up), facing",
        "    +Z, its eyes turned a little toward +X; the tail reaches to about",
        "    x = -4.",
        '    """',
        '    defaultPrim = "BallTailAsset"',
        f"    endTimeCode = {FRAMES[1]}",
        "    metersPerUnit = 0.01",
        f"    startTimeCode = {FRAMES[0]}",
        "    timeCodesPerSecond = 24",
        '    upAxis = "Y"',
        ")",
        "",
        'def Xform "BallTailAsset"',
        "{",
        '    def RigExecRoot "Rig"',
        "    {",
        '        uniform token rigExec:partition = "BallTailAsset"',
        "",
        '        def Scope "Controls"',
        "        {",
        *ball,
        "        }",
        "",
        '        def Scope "Movers"',
        "        {",
    ]
    movers = [("BodyFollow", "Body", "Ball/Squash"), ("EyeWhitesFollow", "EyeWhites", "Ball/Squash"),
              ("PupilsFollow", "Pupils", "Ball/Squash")]
    movers += [(f"{t[0]}Follow", f"{t[0]}Mesh", p) for t, p in zip(TAIL, paths)]
    movers.append(("TailTipFollow", "TailTipMesh", paths[-1]))
    for k, (name, mesh, ctrl) in enumerate(movers):
        if k:
            lines.append("")
        lines += mover(name, mesh, ctrl)
    lines += ["        }", "    }", "", '    def Scope "Geom"', "    {"]
    geoms = [("Body", body, BLUE), ("EyeWhites", whites, WHITE), ("Pupils", pupils, BLACK)]
    geoms += [(f"{t[0]}Mesh", m, ORANGE[i % 2]) for i, (t, m) in enumerate(zip(TAIL, tails))]
    geoms.append(("TailTipMesh", tip, CREAM))
    for k, (name, mesh, colour) in enumerate(geoms):
        if k:
            lines.append("")
        lines += mesh.usda(name, colour, 8)
    lines += ["    }", "}", ""]
    return "\n".join(lines)


def spline_overs(indent):
    pad = " " * indent
    out = [f"{pad}# Empty curves, so a key lands as a curve key the graph",
           f"{pad}# editor can edit, not as a time sample."]
    for a in AVARS:
        out += [f"{pad}double avars:{a}.spline = {{", f"{pad}}}"]
    return out


def over(name, indent, children=()):
    pad = " " * indent
    lines = [f'{pad}over "{name}"', f"{pad}{{"] + spline_overs(indent + 4)
    for child in children:
        lines.append("")
        lines += child
    lines.append(f"{pad}}}")
    return lines


def shot():
    nested = None
    for depth, (name, *_rest) in reversed(list(enumerate(TAIL))):
        nested = over(name, 20 + 4 * depth, [nested] if nested else [])
    ball = over("Ball", 16, [over("Squash", 20), nested])
    x0, x1, z0, z1 = FLOOR_BOX
    floor, wall = Mesh(), Mesh()
    floor.quad([(x0, 0, z0), (x1, 0, z0), (x1, 0, z1), (x0, 0, z1)], (0, 1, 0))
    wall.quad([(x0, 0, z0), (x1, 0, z0), (x1, WALL_TOP, z0), (x0, WALL_TOP, z0)], (0, 0, 1))
    lines = [
        "#usda 1.0",
        "(",
        '    """',
        "    The ball-with-a-tail course's shot: the character on a floor in front",
        "    of a wall. Every channel of every control is an empty curve, so keys",
        "    land as curve keys. Frames 1 to 70; the ball hops across the floor",
        "    from left to right.",
        "    Written by tutorial/balltail/tools/make_starter.py. Open it from the",
        "    repository root:",
        "",
        "        ovrig --layer ovrig/tutorial/balltail/starter/BallTailShot.usda --workspace animate",
        '    """',
        '    defaultPrim = "Shot"',
        f"    endTimeCode = {FRAMES[1]}",
        "    metersPerUnit = 0.01",
        f"    startTimeCode = {FRAMES[0]}",
        "    timeCodesPerSecond = 24",
        '    upAxis = "Y"',
        ")",
        "",
        'def Xform "Shot"',
        "{",
        '    def Xform "BallTail" (',
        "        prepend references = @./BallTail.usda@</BallTailAsset>",
        "    )",
        "    {",
        '        over "Rig"',
        "        {",
        '            over "Controls"',
        "            {",
        *ball,
        "            }",
        "        }",
        "    }",
        "",
        '    def Scope "Set"',
        "    {",
        *floor.usda("Floor", FLOOR, 8),
        "",
        *wall.usda("Wall", WALL, 8, ["Behind the character, so the jump's height reads",
                                      "against it and Frame all takes it in."]),
        "    }",
        "}",
        "",
    ]
    return "\n".join(lines)


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, text in (("BallTail.usda", rig()), ("BallTailShot.usda", shot())):
        with open(os.path.join(OUT, name), "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        print("wrote", os.path.join(OUT, name))


if __name__ == "__main__":
    main()
