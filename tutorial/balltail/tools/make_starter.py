#!/usr/bin/env python3
"""Writes the ball-with-a-tail course's two starter files into DIR:

    python tutorial/balltail/tools/make_starter.py tutorial/balltail/starter

BallTail.usda is the character: a blue ball with two eyes and an orange tail
of four tapered pieces, rigged with six controls. BallTailShot.usda is the
shot the lessons open: the character on a floor in front of a wall, every
channel of every control an empty curve, frames 1 to 49 at 24 fps.

Units are those of the beginner course's cube (metersPerUnit 0.01, Y up):
the ball is 2 units across and sits on the floor, its base at y = 0, its
front (the eyes) toward +Z. The tail comes out of its left side (-X).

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

Each tail piece is a rigid tapered tube with a ball at its root, carried by
its own matrix mover. Each tail control's circle is drawn bigger than the
tube, so it can be clicked above it. +rz on a tail control turns its piece's
tip down.

Stdlib only; run it again after changing a size here."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "starter")

ICONS = "@../../../extern/usdRig/icons/{}.png@"
BLUE = (0.16, 0.42, 0.9)
ORANGE = [(0.98, 0.55, 0.1), (0.9, 0.42, 0.08)]
WHITE = (0.96, 0.96, 0.96)
BLACK = (0.02, 0.02, 0.025)
FLOOR = (0.45, 0.47, 0.5)
WALL = (0.72, 0.75, 0.8)

RADIUS = 1.0                     # the ball's
CENTRE = (0.0, 1.0, 0.0)
# The tail: each piece's root (relative to the one before it; the first
# relative to the ball's base), its length and its radius at the root.
TAIL = [
    # name,   root,              length, radius, circle
    ("Tail1", (-0.85, 0.9, 0.0), 0.80, 0.20, 0.42),
    ("Tail2", (-0.80, 0.0, 0.0), 0.75, 0.16, 0.34),
    ("Tail3", (-0.75, 0.0, 0.0), 0.70, 0.12, 0.28),
    ("Tail4", (-0.70, 0.0, 0.0), 0.65, 0.085, 0.22),
]
TIP_RADIUS = 0.035
SQUASH_GUIDE = (0.0, 2.6, 0.0)   # the diamond's middle, above the ball
SQUASH_SIZE = 0.18
BALL_GUIDE = 1.2                 # the ball's circle's radius
FLOOR_BOX = (-5.0, 3.0, -1.5, 1.5)   # x0 x1 z0 z1
WALL_TOP = 6.0
FRAMES = (1, 49)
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


def tail_roots():
    """Each tail control's rest position in the asset (world at rest)."""
    out, at = [], (0.0, 0.0, 0.0)
    for name, root, length, radius, circle in TAIL:
        at = tuple(a + b for a, b in zip(at, root))
        out.append(at)
    return out


def rig():
    circle = ['uniform token guide:planeNormal = "Z"']
    # The tail controls, innermost first.
    nested = None
    paths = []
    for depth, (name, root, length, radius, ring) in reversed(list(enumerate(TAIL))):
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
        d = norm((0.34 * side, 0.3, 0.89))
        at = tuple(c + RADIUS * k for c, k in zip(CENTRE, d))
        whites.ellipsoid(at, (0.2, 0.25, 0.12), 20, 12)
        out = tuple(a + 0.1 * k for a, k in zip(at, d))
        pupils.ellipsoid(out, (0.085, 0.11, 0.05), 16, 10)
    tails = []
    roots = tail_roots()
    for i, ((name, root, length, radius, ring), at) in enumerate(zip(TAIL, roots)):
        end = TAIL[i + 1][3] if i + 1 < len(TAIL) else TIP_RADIUS
        piece = Mesh()
        piece.ellipsoid(at, (radius,) * 3, 16, 10)
        piece.tube(at, length, radius, end)
        if i + 1 == len(TAIL):
            piece.ellipsoid((at[0] - length, at[1], at[2]), (end,) * 3, 12, 8)
        tails.append(piece)

    lines = [
        "#usda 1.0",
        "(",
        '    """',
        "    The ball-with-a-tail course's character: a blue ball with two eyes",
        "    and an orange tail of four tapered pieces coming out of its left",
        "    side. Written by tutorial/balltail/tools/make_starter.py.",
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
        "    +Z; the tail reaches to about x = -3.7.",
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
    for k, (name, mesh, ctrl) in enumerate(movers):
        if k:
            lines.append("")
        lines += mover(name, mesh, ctrl)
    lines += ["        }", "    }", "", '    def Scope "Geom"', "    {"]
    geoms = [("Body", body, BLUE), ("EyeWhites", whites, WHITE), ("Pupils", pupils, BLACK)]
    geoms += [(f"{t[0]}Mesh", m, ORANGE[i % 2]) for i, (t, m) in enumerate(zip(TAIL, tails))]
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
        "    land as curve keys. Frames 1 to 49; the lessons loop 1 to 48.",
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
