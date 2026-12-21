"""Adds CordTubes to the rigging course's starter: the arm's thirteen round
tube cords as one mesh in asset space, beside the flat CordStrips the cloth
mover simulates, so a single wrap binds every tube to its strip.

The tubes are copied from the referenced arm where they rest (points, faces,
uvs and material subsets, one per material across all cords) and the
originals stay switched off. Nothing here is rigged: the course binds the
tubes to the strips in ovRig with Wrap. Needs OpenUSD's Python module.

    python3 add_tubes.py starter/CyborgArm_start.usda
"""
import sys

from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade, Vt

START = sys.argv[1]
TUBES = "/CyborgArm/CordTubes"

stage = Usd.Stage.Open(START)
root = stage.GetPrimAtPath("/CyborgArm")
layer = stage.GetRootLayer()
if stage.GetPrimAtPath(TUBES):
    stage.RemovePrim(TUBES)

# The tube cords are switched off in the starter; they are read from the
# arm itself, where they rest.
arm = Usd.Stage.Open(layer.ComputeAbsolutePath("./cyborg_arm.usdc"))
arm_root = arm.GetDefaultPrim()
cache = UsdGeom.XformCache(Usd.TimeCode.Default())
to_asset = cache.GetLocalToWorldTransform(arm_root).GetInverse()

cords = sorted(
    (p for p in arm.Traverse() if p.GetTypeName() == "Mesh" and p.GetName().startswith("Cord_")),
    key=lambda p: p.GetName(),
)
points, counts, indices = [], [], []
st_values, st_indices = [], []
by_material = {}
cord_faces = []
colors = []
for prim in cords:
    mesh = UsdGeom.Mesh(prim)
    world = cache.GetLocalToWorldTransform(prim) * to_asset
    base, face_base = len(points), len(counts)
    points += [Gf.Vec3f(world.Transform(Gf.Vec3d(p))) for p in mesh.GetPointsAttr().Get()]
    counts += list(mesh.GetFaceVertexCountsAttr().Get())
    indices += [i + base for i in mesh.GetFaceVertexIndicesAttr().Get()]
    st = UsdGeom.PrimvarsAPI(prim).GetPrimvar("st")
    corners = sum(mesh.GetFaceVertexCountsAttr().Get())
    if st and st.GetInterpolation() == UsdGeom.Tokens.faceVarying and st.IsIndexed():
        value_base = len(st_values)
        st_values += list(st.Get())
        st_indices += [i + value_base for i in st.GetIndices()]
    else:
        # A cord without uvs gets the first value for every corner.
        st_values.append(Gf.Vec2f(0, 0))
        st_indices += [len(st_values) - 1] * corners
    for subset in UsdGeom.Subset.GetAllGeomSubsets(UsdGeom.Imageable(prim)):
        targets = UsdShade.MaterialBindingAPI(subset.GetPrim()).GetDirectBindingRel().GetTargets()
        name = targets[0].name if targets else subset.GetPrim().GetName()
        by_material.setdefault(name, []).extend(i + face_base for i in subset.GetIndicesAttr().Get())
    cord_faces.append((prim.GetName()[5:], face_base, len(counts) - 1))
    color = mesh.GetDisplayColorAttr().Get()
    colors += [Gf.Vec3f(color[0]) if color else Gf.Vec3f(0.2)] * (len(counts) - face_base)

tubes = UsdGeom.Mesh.Define(stage, TUBES)
tubes.CreatePointsAttr(Vt.Vec3fArray(points))
tubes.CreateFaceVertexCountsAttr(Vt.IntArray(counts))
tubes.CreateFaceVertexIndicesAttr(Vt.IntArray(indices))
tubes.CreateSubdivisionSchemeAttr(UsdGeom.Tokens.none)
tubes.CreateDoubleSidedAttr(True)
tubes.CreateDisplayColorPrimvar(UsdGeom.Tokens.uniform).Set(Vt.Vec3fArray(colors))
tubes.CreateExtentAttr(UsdGeom.PointBased.ComputeExtent(Vt.Vec3fArray(points)))
st = UsdGeom.PrimvarsAPI(tubes.GetPrim()).CreatePrimvar(
    "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying
)
st.Set(Vt.Vec2fArray(st_values))
st.SetIndices(Vt.IntArray(st_indices))
UsdShade.MaterialBindingAPI.Apply(tubes.GetPrim())
tubes.GetPrim().CreateAttribute(
    "subsetFamily:materialBind:familyType", Sdf.ValueTypeNames.Token, False, Sdf.VariabilityUniform
).Set("nonOverlapping")
for name, faces in sorted(by_material.items()):
    subset = UsdGeom.Subset.Define(stage, f"{TUBES}/{name}")
    subset.CreateElementTypeAttr(UsdGeom.Tokens.face)
    subset.CreateFamilyNameAttr("materialBind")
    subset.CreateIndicesAttr(Vt.IntArray(sorted(set(faces))))
    binding = UsdShade.MaterialBindingAPI.Apply(subset.GetPrim())
    binding.GetDirectBindingRel().SetTargets([Sdf.Path(f"/CyborgArm/_materials/{name}")])

layer.comment = (
    "Starter for the ovRig rigging course: the cyborg arm with its thirteen tube cords\n"
    "gathered into CordTubes (the originals switched off), and CordStrips, one flat ribbon\n"
    "per cord in asset space for the cloth mover. Nothing here is rigged; the course\n"
    "authors the rig in ovRig and binds the tubes to the strips with Wrap."
)
layer.Save()
print(f"CordTubes: {len(cords)} cords, {len(points)} points, {len(counts)} faces, "
      f"{len(by_material)} material subsets")
for name, first, last in cord_faces:
    print(f"  {name}: faces {first}-{last}")
