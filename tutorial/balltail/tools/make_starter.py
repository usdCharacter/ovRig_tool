#!/usr/bin/env python3
"""Writes the ball-with-a-tail course's two starter files into DIR:

    python tutorial/balltail/tools/make_starter.py tutorial/balltail/starter

BallTail.usda is the character, the classic ball with a tail: a glossy red
rubber ball with a white band round it, big eyes with a glint in each and
brows over them, and a big tail of four pieces, pinched where it leaves
the ball, that flares out to nearly the ball's own height and tapers to a
hooked point, rigged with six controls. BallTailShot.usda is the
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

The tail is one smooth mesh traced from a side-on sketch: pinched where it
leaves the ball's side, it flares out to nearly the ball's own height and
tapers to a hooked point. One skin mover bends it: each stretch of it
follows its tail control, and across each control's root the weight
slides smoothly from the one before to it, so a curl bends the tail like
rubber, with no seams. Each tail control's circle is drawn
bigger than the tail, so it can be clicked above it. +rz on a tail control
turns its piece's tip down. The body, band, eyes and tail have
UsdPreviewSurface materials (glossy rubber, and gloss on the eyes)
and a displayColor to match, for viewers without materials.

Stdlib only; run it again after changing a size here."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "starter")

ICONS = "@../../../extern/usdRig/icons/{}.png@"
RED = (0.78, 0.04, 0.03)
TAIL_RED = (0.74, 0.04, 0.03)
BAND = (0.95, 0.93, 0.88)
CREAM = (0.98, 0.9, 0.74)
WHITE = (0.96, 0.96, 0.96)
BLACK = (0.02, 0.02, 0.025)
BROW = (0.08, 0.02, 0.02)
FLOOR = (0.45, 0.47, 0.5)
WALL = (0.72, 0.75, 0.8)

EYE_TURN = 0.3                   # how far the eyes turn toward +X
RADIUS = 1.0                     # the ball's
CENTRE = (0.0, 1.0, 0.0)
# The tail: each piece's root (relative to the one before it; the first
# relative to the ball's base), its length and its control circle's radius.
# The circles clear the tail at each root (rig() checks), and the lessons
# click each at a spot clear of the other guides, the ball and the tail
# (write_stories.py's TAIL_PTS).
TAIL = [
    # name,   root,              length, circle
    ("Tail1", (-0.85, 1.35, 0.0), 0.58, 0.85),
    ("Tail2", (-0.58, 0.0, 0.0), 0.58, 0.7),
    ("Tail3", (-0.58, 0.0, 0.0), 0.58, 0.9),
    ("Tail4", (-0.58, 0.0, 0.0), 0.58, 0.85),
]
# The tail's outline, side on, traced off the sketch it was drawn from: its
# upper and lower edges as (s, height) in ball radii, s along the tail from
# where it leaves the ball's side, the heights from the line through its
# root. Pinched where it leaves the ball, it flares out to about the ball's
# own height, its top rising to a high back near the end, its underside
# sweeping down and back up into a notch, and it ends in a hooked point
# that turns down. TAIL_SIZE scales the drawing.
UPPER = [(0.0, 0.03), (0.34, 0.12), (0.73, 0.40), (1.13, 0.67), (1.53, 0.85), (1.85, 0.88),
         (2.04, 0.75), (2.24, 0.40), (2.36, 0.04), (2.41, -0.31)]
LOWER = [(0.0, -0.03), (0.18, -0.08), (0.30, -0.40), (0.54, -0.67), (0.81, -0.87), (1.09, -0.95),
         (1.37, -0.91), (1.65, -0.71), (1.81, -0.46), (1.92, -0.42), (2.06, -0.48), (2.15, -0.85),
         (2.18, -0.89), (2.32, -0.56), (2.41, -0.31)]
TAIL_SIZE = 0.85
IN_BALL = 0.15       # how far the root sits inside the ball's side
DEPTH = 0.62         # the tail's thickness front to back, over its height
DEPTH_MAX = 0.5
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

    def turned(self, centre, radii, axes, around=20, down=12):
        """An ellipsoid whose radii lie along the three given axes."""
        first = len(self.points)
        self.ellipsoid((0.0, 0.0, 0.0), radii, around, down)
        u, v, w = (norm(a) for a in axes)
        for i in range(first, len(self.points)):
            p, n = self.points[i], self.normals[i]
            self.points[i] = tuple(centre[k] + p[0] * u[k] + p[1] * v[k] + p[2] * w[k] for k in range(3))
            self.normals[i] = norm(tuple(n[0] * u[k] + n[1] * v[k] + n[2] * w[k] for k in range(3)))

    def band(self, centre, radius, y0, y1, around=48, rows=4):
        """The part of a sphere between heights y0 and y1 (from its centre),
        open at both edges, like a painted stripe round a ball."""
        rings = []
        for i in range(rows + 1):
            y = y0 + (y1 - y0) * i / rows
            r = math.sqrt(radius * radius - y * y)
            ring = []
            for j in range(around):
                th = 2 * math.pi * j / around
                d = (r * math.cos(th), y, r * math.sin(th))
                ring.append(self.add(tuple(c + k for c, k in zip(centre, d)), d))
            rings.append(ring)
        for a, b in zip(rings, rings[1:]):
            for j in range(around):
                k = (j + 1) % around
                self.face(a[j], a[k], b[k], b[j])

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

    def sweep(self, root, s0, s1, around=32, step=0.025):
        """The tail from s0 to s1 along it, root the point on its line at
        s0: rings of section(), each normal worked out from its neighbours.
        A ring that shrinks to nothing closes the end."""
        n = max(2, math.ceil((s1 - s0) / step))
        grid = []
        for i in range(n + 1):
            s = s0 + (s1 - s0) * i / n
            mid, half, depth = section(s)
            x = root[0] - (s - s0)
            grid.append([(x, root[1] + mid + half * math.cos(2 * math.pi * j / around),
                          root[2] + depth * math.sin(2 * math.pi * j / around)) for j in range(around)])
        ids = []
        for i, ring in enumerate(grid):
            row = []
            for j, p in enumerate(ring):
                a = grid[min(i + 1, n)][j]
                b = grid[max(i - 1, 0)][j]
                c = ring[(j + 1) % around]
                d = ring[(j - 1) % around]
                along, round_ = sub(a, b), sub(c, d)
                normal = cross(round_, along)
                centre = (p[0], sum(q[1] for q in ring) / around, root[2])
                if dot(normal, sub(p, centre)) < 0:
                    normal = tuple(-v for v in normal)
                if dot(normal, normal) < 1e-12:
                    normal = sub(p, centre)
                row.append(self.add(p, normal))
            ids.append(row)
        for a, b in zip(ids, ids[1:]):
            for j in range(around):
                k = (j + 1) % around
                self.face(a[j], b[j], b[k], a[k])
        for row, out in ((ids[0], 1.0), (ids[-1], -1.0)):
            ring = [self.points[i] for i in row]
            c = tuple(sum(q[k] for q in ring) / around for k in range(3))
            cap = self.add(c, (out, 0.0, 0.0))
            for j in range(around):
                self.face(cap, row[j], row[(j + 1) % around])

    def quad(self, corners, normal):
        ids = [self.add(p, normal) for p in corners]
        self.face(*ids)

    def extent(self):
        lo = [min(p[k] for p in self.points) for k in range(3)]
        hi = [max(p[k] for p in self.points) for k in range(3)]
        return lo, hi

    def usda(self, name, colour, indent, doc=None, look=None):
        pad = " " * indent
        lo, hi = self.extent()
        if look:
            lines = [f'{pad}def Mesh "{name}" (', f'{pad}    prepend apiSchemas = ["MaterialBindingAPI"]',
                     f"{pad})", f"{pad}{{"]
        else:
            lines = [f'{pad}def Mesh "{name}"', f"{pad}{{"]
        if doc:
            lines += [f"{pad}    # {line}" for line in doc]
        if look:
            lines.append(f"{pad}    rel material:binding = </BallTailAsset/Looks/{look}>")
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


SKIN_BLEND = 0.29    # half the length over which a joint's weight slides: half a piece, so it never stops sliding


def smooth(u):
    u = min(max(u, 0.0), 1.0)
    return u * u * (3 - 2 * u)


def skin_weights(s):
    """The two tail controls a point s along the tail follows, and how much:
    its own stretch's control, blended over SKIN_BLEND either side of each
    root into the next one's."""
    bounds, b = [], 0.0
    for _name, _root, length, _ring in TAIL[:-1]:
        b += length
        bounds.append(b)
    for k, b in enumerate(bounds):
        if s < b + SKIN_BLEND:
            t = smooth((s - b + SKIN_BLEND) / (2 * SKIN_BLEND)) if k or s > SKIN_BLEND else 0.0
            if s <= b - SKIN_BLEND:
                return (k, k + 1), (1.0, 0.0)
            return (k, k + 1), (1.0 - t, t)
    n = len(TAIL) - 1
    return (n - 1, n), (0.0, 1.0)


def skin_mover(name, mesh, ctrls, indices, weights):
    pad = " " * 12
    paths = ",\n".join(f"{pad}        </BallTailAsset/Rig/Controls/{c}>" for c in ctrls)

    def wrap(values):
        out = []
        for i in range(0, len(values), 16):
            out.append(f"{pad}        " + ", ".join(values[i:i + 16]) + ",")
        return out
    return [
        f'{pad}def RigExecSkinMover "{name}" (',
        f'{pad}    prepend apiSchemas = ["RigExecMoverAPI", "NodeGraphNodeAPI"]',
        f"{pad})",
        f"{pad}{{",
        f"{pad}    uniform int rigExec:elementSize = 2",
        f"{pad}    rel rigExec:influences = [",
        paths + ",",
        f"{pad}    ] (",
        f'{pad}        rigExecReadPhase = "final"',
        f"{pad}    )",
        f"{pad}    int[] rigExec:jointIndices = [",
        *wrap([str(i) for i in indices]),
        f"{pad}    ]",
        f"{pad}    float[] rigExec:jointWeights = [",
        *wrap([num(w) for w in weights]),
        f"{pad}    ]",
        f"{pad}    rel rigExec:moves = </BallTailAsset/Geom/{mesh}.points>",
        f'{pad}    uniform token rigExec:skinningMethod = "dualQuaternion"',
        f"{pad}    uniform asset ui:nodegraph:node:icon = {ICONS.format('skin_mover')}",
        f"{pad}}}",
    ]


def edge(points, s):
    """A traced edge at s along the drawing: a monotone cubic through its
    points (smooth, and never bulging past them)."""
    s = min(max(s, points[0][0]), points[-1][0])
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    n = len(points)
    d = [(ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]) for i in range(n - 1)]
    # Each point's slope: the harmonic mean of the slopes either side, 0
    # where the edge turns (Fritsch and Carlson), so it never overshoots.
    m = [d[0]] + [0.0 if d[i - 1] * d[i] <= 0 else 2 / (1 / d[i - 1] + 1 / d[i])
                  for i in range(1, n - 1)] + [d[-1]]
    for i in range(n - 1):
        if s <= xs[i + 1]:
            h = xs[i + 1] - xs[i]
            u = (s - xs[i]) / h
            h00, h10 = 2 * u ** 3 - 3 * u ** 2 + 1, u ** 3 - 2 * u ** 2 + u
            h01, h11 = -2 * u ** 3 + 3 * u ** 2, u ** 3 - u ** 2
            return h00 * ys[i] + h10 * h * m[i] + h01 * ys[i + 1] + h11 * h * m[i + 1]
    return ys[-1]


def section(s):
    """The tail's cross-section at s along it (in scene units from Tail1's
    root): the height of its middle above the root's line, and its half
    height and half depth, an ellipse."""
    d = (s - IN_BALL) / TAIL_SIZE
    if d <= 0:
        return 0.0, 0.03, 0.03
    up, low = edge(UPPER, d) * TAIL_SIZE, edge(LOWER, d) * TAIL_SIZE
    half = max(up - low, 0.0) / 2
    return (up + low) / 2, half, min(DEPTH * half, DEPTH_MAX)


def tail_end():
    return IN_BALL + UPPER[-1][0] * TAIL_SIZE


def tail_roots():
    """Each tail control's rest position in the asset (world at rest)."""
    out, at = [], (0.0, 0.0, 0.0)
    for name, root, length, circle in TAIL:
        at = tuple(a + b for a, b in zip(at, root))
        out.append(at)
    return out


# The materials: name, base colour, roughness, clearcoat (the wet shine of
# a rubber ball), glow (the eye glints light up a touch so they read).
LOOKS = [
    ("Rubber", RED, 0.32, 1.0, 0.0),
    ("BandPaint", BAND, 0.35, 1.0, 0.0),
    ("TailRubber", TAIL_RED, 0.36, 0.8, 0.0),
    ("EyeWhite", WHITE, 0.15, 1.0, 0.0),
    ("Pupil", BLACK, 0.12, 1.0, 0.0),
    ("Glint", WHITE, 0.2, 0.0, 0.8),
    ("Brow", BROW, 0.6, 0.0, 0.0),
]


def look(name, colour, rough, coat, glow):
    pad = " " * 8
    glowing = tuple(glow * c for c in colour)
    return [
        f'{pad}def Material "{name}"',
        f"{pad}{{",
        f"{pad}    token outputs:surface.connect = </BallTailAsset/Looks/{name}/Surface.outputs:surface>",
        "",
        f'{pad}    def Shader "Surface"',
        f"{pad}    {{",
        f'{pad}        uniform token info:id = "UsdPreviewSurface"',
        f"{pad}        float inputs:clearcoat = {num(coat)}",
        f"{pad}        float inputs:clearcoatRoughness = 0.06",
        f"{pad}        color3f inputs:diffuseColor = {vec(colour)}",
        f"{pad}        color3f inputs:emissiveColor = {vec(glowing)}",
        f"{pad}        float inputs:metallic = 0",
        f"{pad}        float inputs:roughness = {num(rough)}",
        f"{pad}        token outputs:surface",
        f"{pad}    }}",
        f"{pad}}}",
    ]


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
    body.ellipsoid(CENTRE, (RADIUS,) * 3, 48, 32)
    # The white band, a little below the middle, under the eyes: it shows
    # the squash and the lean.
    band = Mesh()
    band.band(CENTRE, RADIUS * 1.006, -0.36, -0.14)
    whites, pupils, glints, brows = Mesh(), Mesh(), Mesh(), Mesh()
    for side in (-1, 1):
        d = norm((0.3 * side + EYE_TURN, 0.32, 0.9))
        at = tuple(c + 0.93 * RADIUS * k for c, k in zip(CENTRE, d))
        whites.ellipsoid(at, (0.23, 0.29, 0.16), 24, 14)
        # The pupils look where it hops (+X), a little past the middle.
        gaze = norm((d[0] + 0.35, d[1] - 0.05, d[2]))
        out = tuple(a + 0.12 * k for a, k in zip(at, gaze))
        pupils.ellipsoid(out, (0.11, 0.14, 0.06), 18, 10)
        glints.ellipsoid(tuple(o + k for o, k in zip(out, (-0.03, 0.05, 0.055))), (0.035,) * 3, 10, 6)
        # A brow over each eye, level but for a touch of lift at its inner end: bright.
        up = tuple(c + 1.02 * RADIUS * k for c, k in zip(CENTRE, norm((d[0], d[1] + 0.33, d[2]))))
        tilt = math.radians(-3 * side)
        brows.turned(up, (0.19, 0.045, 0.05),
                     ((math.cos(tilt), math.sin(tilt), 0), (-math.sin(tilt), math.cos(tilt), 0), (0, 0, 1)))
    roots = tail_roots()
    tail = Mesh()
    tail.sweep(roots[0], 0.0, tail_end())
    indices, weights = [], []
    for p in tail.points:
        ids, ws = skin_weights(roots[0][0] - p[0])
        indices += ids
        weights += ws
    # Every circle has to clear the tail at its root, or a click on it
    # would land on the tail.
    for i, ((name, root, length, ring), at) in enumerate(zip(TAIL, roots)):
        if i == 0:
            continue
        reach = max(math.hypot(p[1] - at[1], p[2] - at[2])
                    for p in tail.points if abs(p[0] - at[0]) < 0.06)
        assert ring > reach + 0.05, f"{name}'s circle ({ring}) is inside the tail ({reach:.3f})"

    lines = [
        "#usda 1.0",
        "(",
        '    """',
        "    The ball-with-a-tail course's character: a glossy red ball with a",
        "    white band, big eyes and brows, and a big tail that flares out",
        "    and tapers to a hooked point, out of its left side, skinned to four",
        "    tail controls. Written by",
        "    tutorial/balltail/tools/make_starter.py.",
        "",
        "    Ball is the whole character, its pivot the middle of the ball's",
        "    base. Squash, under it, scales the ball, its band and its face about that",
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
    face = ["Body", "Band", "EyeWhites", "Pupils", "Glints", "Brows"]
    movers = [(f"{m}Follow", m, "Ball/Squash") for m in face]
    for k, (name, mesh, ctrl) in enumerate(movers):
        if k:
            lines.append("")
        lines += mover(name, mesh, ctrl)
    lines.append("")
    lines += skin_mover("TailSkin", "TailMesh", paths, indices, weights)
    lines += ["        }", "    }", "", '    def Scope "Looks"', "    {"]
    for k, (name, colour, rough, coat, glow) in enumerate(LOOKS):
        if k:
            lines.append("")
        lines += look(name, colour, rough, coat, glow)
    lines += ["    }", "", '    def Scope "Geom"', "    {"]
    geoms = [("Body", body, RED, "Rubber"), ("Band", band, BAND, "BandPaint"),
             ("EyeWhites", whites, WHITE, "EyeWhite"), ("Pupils", pupils, BLACK, "Pupil"),
             ("Glints", glints, WHITE, "Glint"), ("Brows", brows, BROW, "Brow")]
    geoms.append(("TailMesh", tail, TAIL_RED, "TailRubber"))
    for k, (name, mesh, colour, material) in enumerate(geoms):
        if k:
            lines.append("")
        lines += mesh.usda(name, colour, 8, look=material)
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
