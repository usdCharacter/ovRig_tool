"""Where lesson 3 taps each cord end, and what ovRig makes of each tap.

The four lists are the tap spots for the subsets socket_ends, upper_arm_ends,
forearm_ends and hand_ends, one spot for each strip end plugged in there, in
the order of the strips table (a strip's start before its end).
write_stories.py taps them; hang_cords.py hangs the strips with the pins they
paint, so the cords hang still when the cloth goes on.

A tap in ovRig's Subsets brush, framed as lesson 3 frames the arm (F, the
default camera, the tubes switched off), goes like this: the ray under the
pointer takes the first face it meets, if that face is on CordStrips. If it
meets something else first, or nothing, Through takes the strips point
nearest the pointer on screen, within 10 pixels (points within a pixel of
each other count as as near, and then the one nearest the eye wins). The
brush then takes every point within its radius of the hit, along the strip.

So a tap aimed at a cord end can land on another cord that passes in front
of it, or, through the shell, on another end that sits as near on screen.
Then that end is never pinned and its cord hangs from one end. The check
below taps every spot for several window sizes and slightly moved cameras
and fails if any tap lands off its own end, if an end is left loose, or if
the pins come out different in a window of another size:

    python3 taps.py starter/CyborgArm_start.usda

With --suggest it also prints, for each end that fails, the nearest spot to
the end's third row that holds up. Needs OpenUSD's Python module and numpy.
"""
import json
import math
import os
import sys

try:
    import numpy as np
    from pxr import Usd, UsdGeom
except ImportError:  # write_stories.py needs only the spots
    np = Usd = UsdGeom = None

SOCKET = ["0.155,0.000,0.987", "0.152,-0.043,0.974", "0.155,-0.042,1.008",
          "0.143,0.015,0.961", "0.149,-0.018,0.945", "0.150,0.048,1.010",
          "0.151,-0.035,1.029", "0.153,0.027,1.032", "0.142,0.047,0.989"]
UPPER = ["-0.214,0.101,0.960", "-0.154,-0.091,0.934", "-0.214,0.051,0.920",
         "-0.254,0.088,1.041", "-0.144,-0.117,0.997", "-0.273,0.029,0.902",
         "-0.213,0.043,1.075", "-0.184,-0.109,0.963"]
FORE = ["-0.451,0.050,0.931", "-0.497,0.074,1.035", "-0.469,0.060,0.926",
        "-0.477,-0.026,1.091", "-0.567,0.000,0.914", "-0.514,0.002,0.913",
        "-0.574,0.057,1.001"]
HAND = ["-0.604,0.060,0.986", "-0.641,-0.021,1.067"]
# Which plug each list is for, as the strips table names a strip end's plug.
GROUPS = [("Socket", SOCKET), ("Shoulder", UPPER), ("Elbow", FORE), ("Wrist", HAND)]

STRIPS = "/CyborgArm/CordStrips"
TUBES = "/CyborgArm/CordTubes"
RADIUS = 0.045  # lesson 3's brush radius, along the surface
THROUGH_REACH = 10.0  # pixels
FOV = 35.0  # the default camera's vertical field of view
HEIGHTS = (600, 700, 780, 900, 1080)  # viewport heights tried, in pixels
# Small changes to the framed camera: yaw and pitch in degrees, distance as a
# factor, and the target moved, in metres.
NUDGES = [(0, 0, 1, (0, 0, 0)), (1, 0, 1, (0, 0, 0)), (-1, 0, 1, (0, 0, 0)),
          (0, 1, 1, (0, 0, 0)), (0, -1, 1, (0, 0, 0)), (0, 0, 1.04, (0, 0, 0)),
          (0, 0, 0.96, (0, 0, 0)), (0, 0, 1, (0.01, 0, 0)), (0, 0, 1, (0, 0.01, 0)),
          (0, 0, 1, (0, 0, 0.01)), (0, 0, 1, (0, 0, -0.01))]
NEAR_END = 4  # a tap should land within this many rows of its strip's end


def ends(table):
    """Each list's ends, in tap order: (plug, list index, strip, 'start' or 'end')."""
    out = []
    for plug, spots in GROUPS:
        mine = [(s, e) for s in table for e in ("start", "end") if s[e] == plug]
        assert len(mine) == len(spots), f"{plug}: {len(mine)} ends, {len(spots)} taps"
        out += [(plug, k, s, e) for k, (s, e) in enumerate(mine)]
    return out


def spot(text):
    return np.array([float(v) for v in text.split(",")])


class Scene:
    """The starter as lesson 3 shows it, with the strips at `points` if given."""

    def __init__(self, stage, points=None):
        tris, owner, lo, hi = [], [], np.full(3, 1e9), np.full(3, -1e9)
        for prim in stage.Traverse():
            if not prim.IsA(UsdGeom.Mesh):
                continue
            path = str(prim.GetPath())
            if path.startswith(TUBES):
                continue
            if UsdGeom.Imageable(prim).ComputeVisibility() == UsdGeom.Tokens.invisible:
                continue
            mesh = UsdGeom.Mesh(prim)
            local = np.array(mesh.GetPointsAttr().Get(), float)
            if path == STRIPS and points is not None:
                local = np.array([tuple(p) for p in points], float)
            xf = np.array(UsdGeom.Xformable(prim).ComputeLocalToWorldTransform(
                Usd.TimeCode.Default()))
            world = local @ xf[:3, :3] + xf[3, :3]
            lo, hi = np.minimum(lo, world.min(0)), np.maximum(hi, world.max(0))
            counts = mesh.GetFaceVertexCountsAttr().Get()
            corners = mesh.GetFaceVertexIndicesAttr().Get()
            if path == STRIPS:
                self.points = world
                self.faces, at = [], 0
                for c in counts:
                    self.faces.append(list(corners[at:at + c]))
                    at += c
            at = 0
            for f, c in enumerate(counts):
                face = corners[at:at + c]
                at += c
                for j in range(1, c - 1):
                    tris.append((world[face[0]], world[face[j]], world[face[j + 1]]))
                    owner.append((path == STRIPS, f))
        self.tris = np.array(tris)
        self.e1 = self.tris[:, 1] - self.tris[:, 0]
        self.e2 = self.tris[:, 2] - self.tris[:, 0]
        self.owner = owner
        # F with nothing selected frames the scene's bounds.
        corners8 = np.array([[(lo, hi)[c & 1][0], (lo, hi)[c >> 1 & 1][1], (lo, hi)[c >> 2 & 1][2]]
                             for c in range(8)])
        self.centre = corners8.mean(0)
        self.radius = max(0.5, float(np.linalg.norm(corners8 - self.centre, axis=1).max()))
        self.next_to = [set() for _ in self.points]
        self.edges = set()
        for face in self.faces:
            for a in face:
                self.next_to[a].update(b for b in face if b != a)
            for k, a in enumerate(face):
                b = face[(k + 1) % len(face)]
                self.edges.add((min(a, b), max(a, b)))

    def camera(self, nudge=NUDGES[0]):
        """Eye and screen axes of the default camera (yaw 30, pitch 15, Z up) after F."""
        dyaw, dpitch, scale, move = nudge
        yaw, pitch = math.radians(30 + dyaw), math.radians(15 + dpitch)
        back = np.array([math.sin(yaw) * math.cos(pitch), -math.cos(yaw) * math.cos(pitch),
                         math.sin(pitch)])
        right = np.array([math.cos(yaw), math.sin(yaw), 0.0])
        up = np.cross(back, right)
        distance = self.radius * 1.25 / math.sin(math.radians(FOV / 2)) * scale
        return self.centre + np.array(move) + back * distance, back, right, up

    def cast(self, eye, direction):
        """The first face the ray meets: (on the strips, face, distance), or None."""
        pv = np.cross(direction, self.e2)
        det = (self.e1 * pv).sum(1)
        ok = np.abs(det) > 1e-12
        inv = np.where(ok, 1 / np.where(ok, det, 1), 0)
        tv = eye - self.tris[:, 0]
        u = (tv * pv).sum(1) * inv
        qv = np.cross(tv, self.e1)
        v = (qv * direction).sum(1) * inv
        t = (self.e2 * qv).sum(1) * inv
        hit = np.where(ok & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 1e-6))[0]
        if not len(hit):
            return None
        j = hit[np.argmin(t[hit])]
        return self.owner[j][0], self.owner[j][1], float(t[j])

    def pick(self, at, nudge=NUDGES[0], height=780):
        """Where a tap at world spot `at` lands: (face, position) on the strips, or None."""
        eye, back, right, up = self.camera(nudge)
        direction = (at - eye) / np.linalg.norm(at - eye)
        hit = self.cast(eye, direction)
        if hit and hit[0]:
            return hit[1], eye + direction * hit[2]
        pixels = (height / 2) / math.tan(math.radians(FOV / 2))

        def screen(p):
            v = p - eye
            depth = -(v @ back)
            return np.stack([v @ right / depth, v @ up / depth], -1) * pixels

        gap = np.linalg.norm(screen(self.points) - screen(at), axis=1)
        near = np.where(gap <= THROUGH_REACH)[0]
        if not len(near):
            return None
        far = np.linalg.norm(self.points - eye, axis=1)
        point = min(near, key=lambda i: (round(gap[i]), far[i]))
        face = next(f for f, corners in enumerate(self.faces) if point in corners)
        return face, self.points[point]

    def brush(self, face, position, radius=RADIUS):
        """The points within `radius` of the hit, along the surface."""
        import heapq
        reach, heap = {}, []
        for c in self.faces[face]:
            d = float(np.linalg.norm(self.points[c] - position))
            if d <= radius and d < reach.get(c, math.inf):
                reach[c] = d
                heapq.heappush(heap, (d, c))
        while heap:
            d, a = heapq.heappop(heap)
            if d > reach[a]:
                continue
            for b in self.next_to[a]:
                nd = d + float(np.linalg.norm(self.points[a] - self.points[b]))
                if nd <= radius and nd < reach.get(b, math.inf):
                    reach[b] = nd
                    heapq.heappush(heap, (nd, b))
        return set(reach)

    def ring(self, taken, shrink):
        """Subsets' Grow (or Shrink): every point an edge away from the
        subset joins it (or every point with an edge to a point outside it
        leaves)."""
        out = set(taken)
        for a, b in self.edges:
            if shrink:
                if a not in taken or b not in taken:
                    out.discard(a)
                    out.discard(b)
            else:
                if a in taken or b in taken:
                    out.update((a, b))
        return out

    def pins(self, radius=RADIUS, height=780):
        """For each strip point, the index in GROUPS of the subset that takes
        it, or -1 for a free point: each subset's taps, then Grow and Shrink,
        which fill in a point the brush left out at a strip's tip."""
        part = [-1] * len(self.points)
        for g, (_, spots) in enumerate(GROUPS):
            taken = set()
            for text in spots:
                hit = self.pick(spot(text), height=height)
                if hit:
                    taken |= self.brush(*hit, radius)
            for i in self.ring(self.ring(taken, False), True):
                part[i] = g
        return part


def row_of(strip, point):
    width = (strip["last_row_first_point"] - strip["first_point"]) // (strip["rows"] - 1)
    return (point - strip["first_point"]) // width


def lands(scene, at, strip, end):
    """Whether a tap at `at` lands near this end of this strip for every
    window size and camera nudge."""
    for nudge in NUDGES:
        eye = scene.camera(nudge)[0]
        ray = scene.cast(eye, (at - eye) / np.linalg.norm(at - eye))
        # The ray's own hit doesn't depend on the window size; Through does.
        for height in HEIGHTS[:1] if ray and ray[0] else HEIGHTS:
            hit = scene.pick(at, nudge, height)
            if hit is None:
                return False
            point = scene.faces[hit[0]][0]
            if not strip["first_point"] <= point < strip["last_row_first_point"] + 3:
                return False
            row = row_of(strip, point)
            if (row if end == "start" else strip["rows"] - 1 - row) > NEAR_END:
                return False
    return True


def suggest(scene, strip, end):
    """The spot nearest the end's third-row centre, to the millimetre, that lands."""
    width = (strip["last_row_first_point"] - strip["first_point"]) // (strip["rows"] - 1)
    base = strip["first_point"] if end == "start" else strip["last_row_first_point"]
    step = width if end == "start" else -width
    P = scene.points
    ideal = P[base + 2 * step + width // 2]
    spots = []
    for r in range(NEAR_END + 1):
        row = base + r * step
        nxt = row + step
        for a in np.linspace(0, width - 1, 4 * (width - 1) + 1):
            i = min(int(a), width - 2)
            f = a - i
            here = P[row + i] * (1 - f) + P[row + i + 1] * f
            spots.append(here)
            if r < NEAR_END:
                there = P[nxt + i] * (1 - f) + P[nxt + i + 1] * f
                spots += [here * (1 - b) + there * b for b in (0.25, 0.5, 0.75)]
    seen = set()
    for p in sorted(spots, key=lambda p: np.linalg.norm(p - ideal)):
        text = "%.3f,%.3f,%.3f" % tuple(p)
        if text not in seen:
            seen.add(text)
            if lands(scene, spot(text), strip, end):
                return text
    return None


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    starter = args[0]
    table = json.load(open(os.path.splitext(starter)[0] + "_strips.json"))
    scene = Scene(Usd.Stage.Open(starter))
    bad = 0
    for plug, k, strip, end in ends(table):
        text = dict(GROUPS)[plug][k]
        ok = lands(scene, spot(text), strip, end)
        print(f"{'ok  ' if ok else 'MISS'} {plug:8s} {text:22s} {strip['name']} {end}")
        if not ok:
            bad += 1
            if "--suggest" in sys.argv:
                print(f"     try {suggest(scene, strip, end)}")
    part = scene.pins()
    # Through picks by whole pixels, so a window of another size can pick
    # another point; the pins should come out the same in any window.
    shifty = set()
    for height in HEIGHTS:
        other = scene.pins(height=height)
        for i, (a, b) in enumerate(zip(part, other)):
            if a != b:
                shifty.update(s["name"] for s in table
                              if s["first_point"] <= i < s["last_row_first_point"] + 3)
    print(f"pins that change with the window size: {', '.join(sorted(shifty)) or 'none'}")
    loose = []
    for s in table:
        width = (s["last_row_first_point"] - s["first_point"]) // (s["rows"] - 1)
        for e, base, step in (("start", s["first_point"], width),
                              ("end", s["last_row_first_point"], -width)):
            if all(part[base + r * step + j] < 0 for r in range(NEAR_END + 1) for j in range(width)):
                loose.append(f"{s['name']} {e}")
    print(f"{sum(p >= 0 for p in part)} of {len(part)} strip points pinned;"
          f" ends left loose: {', '.join(loose) or 'none'}")
    sys.exit(1 if bad or loose or shifty else 0)


if __name__ == "__main__":
    main()
