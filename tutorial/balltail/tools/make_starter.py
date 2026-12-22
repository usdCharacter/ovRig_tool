#!/usr/bin/env python3
"""Writes the ball-with-a-tail course's two starter files into DIR:

    python tutorial/balltail/tools/make_starter.py tutorial/balltail/starter

BallTail.usda is the character, the classic ball with a tail: a glossy red
rubber ball with a white band round it and a long tail of four pieces,
pinched thin where it grows out of the back of the ball, that swells out
fatter than the ball a little past halfway and tapers to a fine point,
rigged with six controls. BallTailShot.usda is the shot the lessons open:
the character on a floor in front of a wall, every channel of every
control an empty curve, frames 1 to 70 at 24 fps. The floor is wide enough
for the ball to hop across it, left to right.

Units are those of the beginner course's cube (metersPerUnit 0.01, Y up):
the ball is 2 units across and sits on the floor, its base at y = 0. It
hops toward +X, so its back is -X, and the tail grows out of it there.

The controls, nested as an animator wants them:

    Ball                  the whole character; its pivot is the middle of
                          the ball's base. A circle around the ball.
      Squash              scales the ball about that same base, so the
                          contact never leaves the floor. A small diamond
                          above the ball. The tail is not under it, so
                          squash never stretches the tail; only the part
                          of the tail inside the ball goes with it.
      Tail1               the tail's root, inside the back of the ball
        Tail2             each one a piece further along; turning one
          Tail3           carries every piece after it (FK), and turning
            Tail4         all four the same way curls the tail

The tail is one smooth mesh traced from a side-on sketch: pinched thin
where it leaves the ball, it swells to about 1.3 times the ball's height a
little past halfway and tapers to a fine point about 2.8 ball widths out,
held nearly level. Right at the ball it widens a little into the ball's
surface, and it carries on inside the ball, so it always grows out of it.
One skin mover bends it: the part inside the ball follows Squash, so the
tail stays joined to the ball however it squashes and stretches, and the
weight slides from Squash to Tail1 along the neck; each stretch after that
follows its tail control, and across each control's root the weight
slides smoothly from the one before to it, so a curl bends the tail like
rubber, with no seams. Each tail control's circle is drawn bigger than the
tail, so it can be clicked above it. +rz on a tail control turns its
piece's tip down.

The ball, its band and the tail are Catmull-Clark subdivision surfaces
that ask the renderer to refine them three times (refinementLevel 3, as
OpenSubdiv's level 3), and their cages are fitted so that the smooth
surface, not the cage, keeps the traced shape. They have UsdPreviewSurface
materials (glossy rubber) and a displayColor to match, for viewers without
materials.

Stdlib only; run it again after changing a size here."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "starter")

ICONS = "@../../../extern/usdRig/icons/{}.png@"
RED = (0.78, 0.04, 0.03)
TAIL_RED = (0.74, 0.04, 0.03)
BAND = (0.95, 0.93, 0.88)
FLOOR = (0.45, 0.47, 0.5)
WALL = (0.72, 0.75, 0.8)

RADIUS = 1.0                     # the ball's
CENTRE = (0.0, 1.0, 0.0)
# The tail, side on, as drawn: its upper and lower edges as (s, height) in
# ball radii, s along the tail from where it leaves the ball's side, the
# heights from the line through its root. Pinched very thin where it leaves
# the ball, it swells smoothly to fatter than the ball itself (2.6 radii tall)
# a little past halfway, then narrows to a fine point 5.5 radii out, a touch
# below the root's line, its outline curving in near both ends. TAIL_SIZE
# scales the drawing.
UPPER = [(0.0, 0.05), (0.15, 0.055), (0.35, 0.062), (0.6, 0.085), (0.9, 0.181), (1.25, 0.34),
         (1.6, 0.594), (2.0, 0.882), (2.4, 1.093), (2.8, 1.233), (3.2, 1.271), (3.5, 1.223),
         (3.8, 1.045), (4.1, 0.773), (4.4, 0.37), (4.7, 0.001), (5.0, -0.159), (5.25, -0.226),
         (5.52, -0.318)]
LOWER = [(0.0, -0.05), (0.15, -0.057), (0.35, -0.126), (0.6, -0.231), (0.9, -0.395), (1.25, -0.649),
         (1.6, -0.84), (2.0, -1.038), (2.4, -1.204), (2.8, -1.304), (3.2, -1.342), (3.5, -1.342),
         (3.8, -1.308), (4.1, -1.201), (4.4, -1.033), (4.7, -0.807), (5.0, -0.57), (5.25, -0.442),
         (5.52, -0.318)]
TAIL_SIZE = 1.0
IN_BALL = 0.15       # how far the root sits inside the ball's side
# Where it meets the ball the tail widens, NECK_FLARE taller each side right
# at the ball's surface, narrowing into the drawn neck FLARE_OUT out from it,
# so it grows out of the ball and doesn't sit against it. It carries on
# INSIDE past its root, into the ball, where it follows Squash; SQUASH_TO_TAIL
# is the stretch of the neck (along the tail, from the root) over which its
# weight slides from Squash to Tail1.
NECK_FLARE = 0.05
FLARE_OUT = 0.3
INSIDE = 0.15
SQUASH_TO_TAIL = (0.05, 0.65)
DEPTH = 0.62         # the tail's thickness front to back, over its height
DEPTH_MAX = 0.85
# Where the tail leaves the ball: ROOT_HEIGHT above the ball's middle, and
# tipped up PITCH degrees, just enough that its belly, which hangs lower than
# the ball's base, clears the floor at rest.
ROOT_HEIGHT = 0.1
PITCH = 6.5
# The four tail controls: each piece's length along the tail and its
# control circle's radius. The circles clear the tail at each root (rig()
# checks), and the lessons click each at a spot clear of the other guides,
# the ball and the tail (write_stories.py's TAIL_SPOTS).
PIECES = [
    # name,   length, circle
    ("Tail1", 1.42, 0.9),
    ("Tail2", 1.42, 1.0),
    ("Tail3", 1.42, 1.6),
    ("Tail4", 1.42, 1.4),
]


def tail_axis():
    """The way the tail points at rest: out of the ball's left side (-X),
    tipped up by PITCH."""
    a = math.radians(PITCH)
    return (-math.cos(a), math.sin(a), 0.0)


def tail_root():
    """Tail1's root: IN_BALL inside the ball's surface, ROOT_HEIGHT above
    its middle, back along the tail's axis."""
    side = -math.sqrt(RADIUS * RADIUS - ROOT_HEIGHT * ROOT_HEIGHT)
    at = (side, CENTRE[1] + ROOT_HEIGHT, 0.0)
    ax = tail_axis()
    return tuple(p - IN_BALL * a for p, a in zip(at, ax))


def tail_offsets():
    """Each piece's root, relative to the one before it (Tail1's relative to
    the ball's base): (name, root, length, circle), the way rig() reads it."""
    out, ax = [], tail_axis()
    prev = None
    for name, length, circle in PIECES:
        root = tail_root() if prev is None else tuple(round(prev * a, 6) for a in ax)
        out.append((name, tuple(round(v, 6) for v in root), length, circle))
        prev = length
    return out


TAIL = tail_offsets()
SQUASH_GUIDE = (0.0, 2.6, 0.0)   # the diamond's middle, above the ball
SQUASH_SIZE = 0.18
BALL_GUIDE = 1.2                 # the ball's circle's radius
# The floor runs under the tail's tip while the ball waits at tx -3 (about
# x = -9.5) and past the end of the skid; the wall stands above the tail's
# highest swing (about 7.3, in the big hop) so the tail never pokes over it.
FLOOR_BOX = (-10.5, 5.5, -1.5, 1.5)   # x0 x1 z0 z1
WALL_TOP = 8.0
FRAMES = (1, 70)
REFINEMENT = 3       # how many times the renderer refines the ball and tail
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

    def ball(self, centre, radius, cells=8):
        """A sphere: a cube of cells x cells quads a side, blown out round.
        It has no poles, so it subdivides evenly all over."""
        ids = {}

        def at(key):
            if key not in ids:
                d = norm(tuple(math.tan((2 * v / cells - 1) * math.pi / 4) for v in key))
                ids[key] = self.add(tuple(c + radius * k for c, k in zip(centre, d)), d)
            return ids[key]
        for axis in range(3):
            for side in (0, cells):
                for i in range(cells):
                    for j in range(cells):
                        corners = []
                        for di, dj in ((0, 0), (1, 0), (1, 1), (0, 1)):
                            key = [0, 0, 0]
                            key[axis], key[(axis + 1) % 3], key[(axis + 2) % 3] = side, i + di, j + dj
                            corners.append(at(tuple(key)))
                        self.face(*corners)

    def band(self, centre, radius, y0, y1, around=32, rows=2):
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

    def sweep(self, root, s0, s1, around=16, step=0.06):
        """The tail from s0 to its tip at s1 along it, root the point on its
        line at s = 0: rings of section() across tail_axis(), each normal
        worked out from its neighbours, closed at the inner end by a
        rounded cap and at the tip by a single point. Returns each point's
        s, for the skin's weights."""
        last = s1 - step / 2                 # the last ring, just short of the tip
        n = max(2, math.ceil((last - s0) / step))
        ax = tail_axis()
        up = (ax[1], -ax[0], 0.0)       # square to the axis, toward +Y

        def on_line(s, h=0.0, z=0.0):
            return tuple(root[k] + s * ax[k] + h * up[k] for k in range(2)) + (root[2] + z,)
        grid, where = [], []
        for i in range(n + 1):
            s = s0 + (last - s0) * i / n
            mid, half, depth = section(s)
            grid.append([on_line(s, mid + half * math.cos(2 * math.pi * j / around),
                                 depth * math.sin(2 * math.pi * j / around)) for j in range(around)])
            where.append(s)
        ids = []
        for i, ring in enumerate(grid):
            row = []
            centre = tuple(sum(q[k] for q in ring) / around for k in range(3))
            for j, p in enumerate(ring):
                a = grid[min(i + 1, n)][j]
                b = grid[max(i - 1, 0)][j]
                c = ring[(j + 1) % around]
                d = ring[(j - 1) % around]
                along, round_ = sub(a, b), sub(c, d)
                normal = cross(round_, along)
                if dot(normal, sub(p, centre)) < 0:
                    normal = tuple(-v for v in normal)
                if dot(normal, normal) < 1e-12:
                    normal = sub(p, centre)
                row.append(self.add(p, normal))
            ids.append(row)
        s_of = [w for w, row in zip(where, ids) for _ in row]
        for a, b in zip(ids, ids[1:]):
            for j in range(around):
                k = (j + 1) % around
                self.face(a[j], b[j], b[k], a[k])
        # The inner end, deep in the ball, rounds off a little past its
        # last ring; the tip is the drawing's point.
        mid0, half0, _ = section(s0)
        for row, at, out, s in ((ids[0], on_line(s0 - half0 / 2, mid0), -1.0, s0 - half0 / 2),
                                (ids[-1], on_line(s1, section(s1)[0]), 1.0, s1)):
            cap = self.add(at, tuple(out * v for v in ax))
            s_of.append(s)
            for j in range(around):
                self.face(cap, row[j], row[(j + 1) % around])
        return s_of

    def fit(self, rounds=16):
        """Moves the cage's points so that its subdivision surface passes
        through where they are now, the shape as built: subdivision rounds
        a cage off and shrinks it a little, so each round moves every point
        by how far its spot on the smooth surface falls short of it."""
        target = list(self.points)
        for _ in range(rounds):
            reach = limit(self.points, self.faces)
            self.points = [tuple(p[k] + t[k] - r[k] for k in range(3))
                           for p, t, r in zip(self.points, target, reach)]

    def quad(self, corners, normal):
        ids = [self.add(p, normal) for p in corners]
        self.face(*ids)

    def extent(self):
        lo = [min(p[k] for p in self.points) for k in range(3)]
        hi = [max(p[k] for p in self.points) for k in range(3)]
        return lo, hi

    def usda(self, name, colour, indent, doc=None, look=None, smooth=False):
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
        ]
        if not smooth:
            lines += [
                f"{pad}    normal3f[] normals = [{', '.join(vec(n) for n in self.normals)}] (",
                f'{pad}        interpolation = "vertex"',
                f"{pad}    )",
            ]
        lines += [
            f"{pad}    point3f[] points = [{', '.join(vec(p) for p in self.points)}]",
            f"{pad}    color3f[] primvars:displayColor = [{vec(colour)}]",
        ]
        if smooth:
            # A subdivision surface takes its normals from the smooth
            # surface. The refinement level asks the renderer (Omniverse
            # RTX reads these two) to refine it three times, OpenSubdiv's
            # level 3, whatever its own default.
            lines += [
                f"{pad}    bool refinementEnableOverride = 1",
                f"{pad}    int refinementLevel = {REFINEMENT}",
                f'{pad}    uniform token subdivisionScheme = "catmullClark"',
            ]
        else:
            lines.append(f'{pad}    uniform token subdivisionScheme = "none"')
        lines.append(f"{pad}}}")
        return lines


def limit(points, faces):
    """Where each point of a Catmull-Clark cage lands on its smooth (limit)
    surface, with open edges kept as smooth curves, USD's default: one
    round of subdivision, which leaves every face a quad, then the limit
    rule for quads."""
    n = len(points)
    mean = lambda ps: tuple(sum(p[k] for p in ps) / len(ps) for k in range(3))
    face_pts = [mean([points[i] for i in f]) for f in faces]
    edge_faces, vert_faces, vert_edges = {}, [[] for _ in range(n)], [[] for _ in range(n)]
    for fi, f in enumerate(faces):
        for k, a in enumerate(f):
            b = f[(k + 1) % len(f)]
            key = (min(a, b), max(a, b))
            if key not in edge_faces:
                edge_faces[key] = []
                vert_edges[a].append(key)
                vert_edges[b].append(key)
            edge_faces[key].append(fi)
            vert_faces[a].append(fi)
    edge_pts = {}
    for (a, b), fs in edge_faces.items():
        if len(fs) == 2:
            edge_pts[(a, b)] = mean([points[a], points[b], face_pts[fs[0]], face_pts[fs[1]]])
        else:
            edge_pts[(a, b)] = mean([points[a], points[b]])
    out = []
    for v in range(n):
        p, edges, fs = points[v], vert_edges[v], vert_faces[v]
        rim = [e for e in edges if len(edge_faces[e]) == 1]
        if not edges:
            out.append(p)
        elif rim:
            # On an open edge the surface's edge is a cubic B-spline through
            # the edge's points: (1 4 1) / 6 at the subdivided point.
            ends = [e[0] if e[1] == v else e[1] for e in rim]
            moved = tuple((points[ends[0]][k] + 6 * p[k] + points[ends[-1]][k]) / 8 for k in range(3))
            out.append(tuple((edge_pts[rim[0]][k] + 4 * moved[k] + edge_pts[rim[-1]][k]) / 6 for k in range(3)))
        else:
            m = len(edges)
            q = mean([face_pts[f] for f in fs])
            r = mean([mean([points[a], points[b]]) for a, b in edges])
            moved = tuple((q[k] + 2 * r[k] + (m - 3) * p[k]) / m for k in range(3))
            e_sum = [sum(edge_pts[e][k] for e in edges) for k in range(3)]
            f_sum = [sum(face_pts[f][k] for f in fs) for k in range(3)]
            out.append(tuple((m * m * moved[k] + 4 * e_sum[k] + f_sum[k]) / (m * (m + 5)) for k in range(3)))
    return out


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


SKIN_BLEND = 0.71    # half the length over which a joint's weight slides: half a piece, so it never stops sliding


def smooth(u):
    u = min(max(u, 0.0), 1.0)
    return u * u * (3 - 2 * u)


def skin_weights(s):
    """The two influences a point s along the tail follows, and how much,
    as indices into Squash, Tail1 to Tail4: inside the ball and along the
    neck, Squash sliding into Tail1 over SQUASH_TO_TAIL; then its own
    stretch's control, blended over SKIN_BLEND either side of each root
    into the next one's."""
    a, b = SQUASH_TO_TAIL
    assert b <= TAIL[0][2] - SKIN_BLEND, "the neck's blend runs into Tail2's"
    if s < b:
        # Eased out: the neck turns toward the tail as soon as it leaves the
        # ball and runs smoothly into it, so a squash bends it once, not in
        # an S.
        u = min(max((s - a) / (b - a), 0.0), 1.0)
        t = 1 - (1 - u) ** 2
        return (0, 1), (1.0 - t, t)
    ids, ws = tail_weights(s)
    return tuple(i + 1 for i in ids), ws


def tail_weights(s):
    """The two tail controls a point s along the tail follows past the
    neck, and how much."""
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
    root, negative inside the ball past it): the height of its middle above
    the root's line, and its half height and half depth, an ellipse. Out
    from the ball's surface it widens by up to NECK_FLARE, most at the
    surface and steeply there, the way a fillet grows out of a surface, and
    inside the ball it keeps that size."""
    d = (s - IN_BALL) / TAIL_SIZE
    up, low = edge(UPPER, d) * TAIL_SIZE, edge(LOWER, d) * TAIL_SIZE
    u = min(max(d * TAIL_SIZE / FLARE_OUT, 0.0), 1.0)
    half = max(up - low, 0.0) / 2 + NECK_FLARE * (1 - u) ** 2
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
# a rubber ball).
LOOKS = [
    ("Rubber", RED, 0.32, 1.0),
    ("BandPaint", BAND, 0.35, 1.0),
    ("TailRubber", TAIL_RED, 0.36, 0.8),
]


def look(name, colour, rough, coat):
    pad = " " * 8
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

    paths.insert(0, "Ball/Squash")

    body = Mesh()
    body.ball(CENTRE, RADIUS)
    # The white band, a little below the middle: it shows the squash and
    # the lean.
    band = Mesh()
    band.band(CENTRE, RADIUS * 1.006, -0.36, -0.14)
    roots = tail_roots()
    tail = Mesh()
    along = tail.sweep(roots[0], -INSIDE, tail_end())
    indices, weights = [], []
    for s in along:
        ids, ws = skin_weights(s)
        indices += ids
        weights += ws
    # Every circle has to clear the tail at its root, or a click on it
    # would land on the tail.
    starts = [0.0]
    for _name, _root, length, _ring in TAIL[:-1]:
        starts.append(starts[-1] + length)
    for i, ((name, root, length, ring), at, s0) in enumerate(zip(TAIL, roots, starts)):
        if i == 0:
            continue
        reach = max(math.dist(p, at) for p, s in zip(tail.points, along) if abs(s - s0) < 0.06)
        assert ring > reach + 0.05, f"{name}'s circle ({ring}) is inside the tail ({reach:.3f})"
    # The part of the tail that follows only Squash has to be inside the
    # ball, where squashing can't pull it out of it.
    for p, s in zip(tail.points, along):
        if s <= SQUASH_TO_TAIL[0]:
            assert math.dist(p, CENTRE) < RADIUS - 0.02, f"the tail at {s:.2f} pokes out of the ball"
    for mesh in (body, band, tail):
        mesh.fit()

    lines = [
        "#usda 1.0",
        "(",
        '    """',
        "    The ball-with-a-tail course's character: a glossy red ball with a",
        "    white band and a long tail that grows out of its back (-X), swells",
        "    out fatter than the ball and tapers to a fine point, skinned to",
        "    Squash, where it runs into the ball, and to four tail controls.",
        "    Written by tutorial/balltail/tools/make_starter.py.",
        "",
        "    Ball is the whole character, its pivot the middle of the ball's",
        "    base. Squash, under it, scales the ball, its band and the root of",
        "    the tail inside it about that base: sy down and sx up to squash,",
        "    the other way to stretch. Tail1",
        "    to Tail4 are nested inside Ball, each carrying the ones after it,",
        "    so turning all four the same way curls the tail; +rz turns a",
        "    piece's tip down. Every control has nine channels: tx ty tz, rx ry",
        "    rz (degrees, XYZ order) and sx sy sz.",
        "",
        "    The ball is 2 units across, on the ground at y = 0 (Y up); the",
        "    tail reaches to about x = -6.5. The ball, band and tail are",
        "    Catmull-Clark subdivision surfaces, refined three times",
        "    (refinementLevel 3) where the renderer reads it.",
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
    movers = [(f"{m}Follow", m, "Ball/Squash") for m in ("Body", "Band")]
    for k, (name, mesh, ctrl) in enumerate(movers):
        if k:
            lines.append("")
        lines += mover(name, mesh, ctrl)
    lines.append("")
    lines += skin_mover("TailSkin", "TailMesh", paths, indices, weights)
    lines += ["        }", "    }", "", '    def Scope "Looks"', "    {"]
    for k, (name, colour, rough, coat) in enumerate(LOOKS):
        if k:
            lines.append("")
        lines += look(name, colour, rough, coat)
    lines += ["    }", "", '    def Scope "Geom"', "    {"]
    geoms = [("Body", body, RED, "Rubber"), ("Band", band, BAND, "BandPaint"),
             ("TailMesh", tail, TAIL_RED, "TailRubber")]
    for k, (name, mesh, colour, material) in enumerate(geoms):
        if k:
            lines.append("")
        lines += mesh.usda(name, colour, 8, look=material, smooth=True)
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
