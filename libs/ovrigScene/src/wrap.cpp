#include "wrap.h"

#include "pxr/base/gf/vec3d.h"
#include "pxr/base/tf/token.h"
#include "pxr/usd/sdf/types.h"
#include "pxr/usd/usd/attribute.h"
#include "pxr/usd/usd/relationship.h"
#include "pxr/usd/usdGeom/mesh.h"
#include "pxr/usd/usdGeom/xformCache.h"

#include <algorithm>
#include <cmath>
#include <limits>
#include <numeric>
#include <vector>

namespace ovrig {

namespace {

constexpr double kLengthSqEpsilon = 1e-12;

// Which connected piece each point is in, numbered from 0, and how many.
size_t
Pieces(const WrapMesh &mesh, std::vector<int> *piece)
{
    const size_t n = mesh.points.size();
    std::vector<int> parent(n);
    std::iota(parent.begin(), parent.end(), 0);
    const auto find = [&parent](int i) {
        while (parent[size_t(i)] != i) {
            parent[size_t(i)] = parent[size_t(parent[size_t(i)])];
            i = parent[size_t(i)];
        }
        return i;
    };
    size_t start = 0;
    for (const int count : mesh.counts) {
        for (int k = 1; k < count; ++k) {
            const int a = find(mesh.indices[start]);
            const int b = find(mesh.indices[start + size_t(k)]);
            if (a != b) {
                parent[size_t(b)] = a;
            }
        }
        start += size_t(count);
    }
    piece->assign(n, -1);
    std::vector<int> number(n, -1);
    size_t pieces = 0;
    for (size_t i = 0; i < n; ++i) {
        const int root = find(int(i));
        if (number[size_t(root)] < 0) {
            number[size_t(root)] = int(pieces++);
        }
        (*piece)[i] = number[size_t(root)];
    }
    return pieces;
}

bool
FacesFit(const WrapMesh &mesh)
{
    size_t total = 0;
    for (const int count : mesh.counts) {
        if (count < 3) {
            return false;
        }
        total += size_t(count);
    }
    if (total != mesh.indices.size()) {
        return false;
    }
    for (const int i : mesh.indices) {
        if (i < 0 || size_t(i) >= mesh.points.size()) {
            return false;
        }
    }
    return true;
}

struct Triangle {
    int corner[3];
    int piece;
    GfVec3d lo, hi;
};

// The point of triangle abc nearest p, as weights of its corners
// (Ericson, Real-Time Collision Detection, 5.1.5).
GfVec3d
Nearest(const GfVec3d &p, const GfVec3d &a, const GfVec3d &b, const GfVec3d &c)
{
    const GfVec3d ab = b - a, ac = c - a, ap = p - a;
    const double d1 = GfDot(ab, ap), d2 = GfDot(ac, ap);
    if (d1 <= 0 && d2 <= 0) {
        return GfVec3d(1, 0, 0);
    }
    const GfVec3d bp = p - b;
    const double d3 = GfDot(ab, bp), d4 = GfDot(ac, bp);
    if (d3 >= 0 && d4 <= d3) {
        return GfVec3d(0, 1, 0);
    }
    const double vc = d1 * d4 - d3 * d2;
    if (vc <= 0 && d1 >= 0 && d3 <= 0) {
        const double v = d1 / (d1 - d3);
        return GfVec3d(1 - v, v, 0);
    }
    const GfVec3d cp = p - c;
    const double d5 = GfDot(ab, cp), d6 = GfDot(ac, cp);
    if (d6 >= 0 && d5 <= d6) {
        return GfVec3d(0, 0, 1);
    }
    const double vb = d5 * d2 - d1 * d6;
    if (vb <= 0 && d2 >= 0 && d6 <= 0) {
        const double w = d2 / (d2 - d6);
        return GfVec3d(1 - w, 0, w);
    }
    const double va = d3 * d6 - d5 * d4;
    if (va <= 0 && (d4 - d3) >= 0 && (d5 - d6) >= 0) {
        const double w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return GfVec3d(0, 1 - w, w);
    }
    const double denominator = 1.0 / (va + vb + vc);
    const double v = vb * denominator, w = vc * denominator;
    return GfVec3d(1 - v - w, v, w);
}

double
BoxDistanceSq(const GfVec3d &p, const GfVec3d &lo, const GfVec3d &hi)
{
    double d = 0;
    for (int i = 0; i < 3; ++i) {
        const double out = std::max({lo[i] - p[i], 0.0, p[i] - hi[i]});
        d += out * out;
    }
    return d;
}

struct Hit {
    int triangle = -1;
    GfVec3d weights;
    double distanceSq = std::numeric_limits<double>::infinity();
};

class Driver {
  public:
    explicit Driver(const WrapMesh &mesh)
    {
        _pieces = Pieces(mesh, &_piece);
        for (size_t i = 0; i < mesh.points.size(); ++i) {
            _points.emplace_back(mesh.points[i]);
        }
        // The kernel's smooth normals: each face's Newell normal, its
        // length its area, summed at its corners and made unit.
        _normals.assign(_points.size(), GfVec3d(0));
        size_t start = 0;
        for (const int count : mesh.counts) {
            GfVec3d normal(0);
            for (int k = 0; k < count; ++k) {
                const GfVec3d &a = _points[size_t(mesh.indices[start + size_t(k)])];
                const GfVec3d &b =
                    _points[size_t(mesh.indices[start + size_t((k + 1) % count)])];
                normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
                normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
                normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
            }
            for (int k = 0; k < count; ++k) {
                _normals[size_t(mesh.indices[start + size_t(k)])] += normal;
            }
            // A fan of triangles from the face's first corner.
            for (int k = 1; k + 1 < count; ++k) {
                Triangle t;
                t.corner[0] = mesh.indices[start];
                t.corner[1] = mesh.indices[start + size_t(k)];
                t.corner[2] = mesh.indices[start + size_t(k + 1)];
                const GfVec3d &a = _points[size_t(t.corner[0])];
                const GfVec3d &b = _points[size_t(t.corner[1])];
                const GfVec3d &c = _points[size_t(t.corner[2])];
                if (GfCross(b - a, c - a).GetLengthSq() <= kLengthSqEpsilon *
                                                              kLengthSqEpsilon) {
                    continue;
                }
                t.piece = _piece[size_t(t.corner[0])];
                for (int i = 0; i < 3; ++i) {
                    t.lo[i] = std::min({a[i], b[i], c[i]});
                    t.hi[i] = std::max({a[i], b[i], c[i]});
                }
                _triangles.push_back(t);
            }
            start += size_t(count);
        }
        for (GfVec3d &n : _normals) {
            const double length = n.GetLength();
            if (length > 0) {
                n /= length;
            }
        }
    }

    size_t pieces() const { return _pieces; }
    bool empty() const { return _triangles.empty(); }

    // The nearest spot on the driver's triangles, or on one piece's.
    Hit Find(const GfVec3d &p, int piece = -1) const
    {
        Hit best;
        for (size_t i = 0; i < _triangles.size(); ++i) {
            const Triangle &t = _triangles[i];
            if ((piece >= 0 && t.piece != piece) ||
                BoxDistanceSq(p, t.lo, t.hi) >= best.distanceSq) {
                continue;
            }
            const GfVec3d &a = _points[size_t(t.corner[0])];
            const GfVec3d &b = _points[size_t(t.corner[1])];
            const GfVec3d &c = _points[size_t(t.corner[2])];
            const GfVec3d w = Nearest(p, a, b, c);
            const double d = (a * w[0] + b * w[1] + c * w[2] - p).GetLengthSq();
            if (d < best.distanceSq) {
                best.triangle = int(i);
                best.weights = w;
                best.distanceSq = d;
            }
        }
        return best;
    }

    // Writes p's binding to hit's triangle into out: the stencil, its
    // weights and the offset in the frame the kernel builds there.
    void Bind(int vertex, const GfVec3d &p, const Hit &hit,
              WrapBinding *out) const
    {
        const Triangle &t = _triangles[size_t(hit.triangle)];
        const GfVec3d &w = hit.weights;
        GfVec3d base(0), normal(0);
        for (int k = 0; k < 3; ++k) {
            base += _points[size_t(t.corner[k])] * w[k];
            normal += _normals[size_t(t.corner[k])] * w[k];
            out->pointIndices.push_back(t.corner[k]);
            out->barycentricWeights.push_back(float(w[k]));
        }
        normal.Normalize();
        GfVec3d tangent(0);
        for (int k = 1; k < 3; ++k) {
            tangent = _points[size_t(t.corner[k])] - _points[size_t(t.corner[0])];
            if (tangent.GetLengthSq() > kLengthSqEpsilon) {
                break;
            }
        }
        tangent -= normal * GfDot(normal, tangent);
        tangent.Normalize();
        const GfVec3d bitangent = GfCross(normal, tangent);
        const GfVec3d d = p - base;
        out->vertices.push_back(vertex);
        out->vertexOffsets.push_back(int(out->offsets.size() + 1));
        out->offsets.push_back(GfVec3f(float(GfDot(d, tangent)),
                                       float(GfDot(d, bitangent)),
                                       float(GfDot(d, normal))));
        out->bindingWeights.push_back(1.0f);
        out->polygonOffsets.push_back(int(out->pointIndices.size()));
    }

  private:
    std::vector<int> _piece;
    size_t _pieces = 0;
    std::vector<GfVec3d> _points;
    std::vector<GfVec3d> _normals;
    std::vector<Triangle> _triangles;
};

// The mesh's points as they rest, and its faces.
bool
RestOf(const UsdPrim &prim, WrapMesh *out)
{
    const UsdGeomMesh geom(prim);
    if (!geom) {
        return false;
    }
    const UsdAttribute attr = geom.GetPointsAttr();
    return (attr.Get(&out->points) ||
            attr.Get(&out->points, UsdTimeCode::EarliestTime())) &&
           geom.GetFaceVertexCountsAttr().Get(&out->counts,
                                              UsdTimeCode::EarliestTime()) &&
           geom.GetFaceVertexIndicesAttr().Get(&out->indices,
                                               UsdTimeCode::EarliestTime());
}

template <class T>
bool
Put(const UsdPrim &prim, const char *name, const SdfValueTypeName &type,
    const T &value)
{
    // The schema declares each one; an unregistered schema still gets it.
    UsdAttribute attr = prim.GetAttribute(TfToken(name));
    if (!attr) {
        attr = prim.CreateAttribute(TfToken(name), type, false);
    }
    return attr && attr.Set(value);
}

} // namespace

bool
BindWrap(const WrapMesh &target, const WrapMesh &driver, bool eachPiece,
         WrapBinding *out, std::string *why)
{
    *out = WrapBinding();
    if (!FacesFit(driver) || !FacesFit(target)) {
        *why = "a mesh's faces name points it does not have";
        return false;
    }
    const Driver surface(driver);
    if (surface.empty()) {
        *why = "the driver has no faces to follow";
        return false;
    }
    if (target.points.empty()) {
        *why = "the mesh has no points to bind";
        return false;
    }
    std::vector<int> piece;
    out->targetPieces = Pieces(target, &piece);
    // Each of the target's pieces follows the driver's piece nearest it on
    // average, judged from a few of its points.
    std::vector<int> follows(out->targetPieces, -1);
    if (eachPiece) {
        std::vector<std::vector<size_t>> members(out->targetPieces);
        for (size_t i = 0; i < piece.size(); ++i) {
            members[size_t(piece[i])].push_back(i);
        }
        std::vector<char> taken(surface.pieces(), 0);
        for (size_t p = 0; p < members.size(); ++p) {
            const std::vector<size_t> &points = members[p];
            const size_t step = std::max<size_t>(1, points.size() / 32);
            double best = std::numeric_limits<double>::infinity();
            for (size_t d = 0; d < surface.pieces(); ++d) {
                double sum = 0;
                size_t samples = 0;
                for (size_t k = 0; k < points.size(); k += step) {
                    const Hit hit = surface.Find(
                        GfVec3d(target.points[points[k]]), int(d));
                    if (hit.triangle < 0) {
                        sum = std::numeric_limits<double>::infinity();
                        break;
                    }
                    sum += std::sqrt(hit.distanceSq);
                    ++samples;
                }
                const double mean = samples ? sum / double(samples) : sum;
                if (mean < best) {
                    best = mean;
                    follows[p] = int(d);
                }
            }
            if (follows[p] >= 0) {
                taken[size_t(follows[p])] = 1;
            }
        }
        out->driverPieces = size_t(std::count(taken.begin(), taken.end(), 1));
    } else {
        out->driverPieces = surface.pieces();
    }
    out->vertexOffsets.push_back(0);
    out->polygonOffsets.push_back(0);
    for (size_t i = 0; i < target.points.size(); ++i) {
        const GfVec3d p(target.points[i]);
        Hit hit = surface.Find(p, follows[size_t(piece[i])]);
        if (hit.triangle < 0) {
            hit = surface.Find(p);
        }
        surface.Bind(int(i), p, hit, out);
    }
    return true;
}

bool
ApplyWrapEdit(const UsdPrim &mover, const UsdPrim &mesh, const UsdPrim &driver,
              bool eachPiece, WrapBinding *out, std::string *why)
{
    static const TfToken kType("RigExecSurfaceBindingMover");
    static const TfToken kReadPhase("rigExecReadPhase");
    if (!mover || mover.GetTypeName() != kType) {
        *why = "it is not a surface binding mover";
        return false;
    }
    if (mesh == driver) {
        *why = "a mesh cannot follow itself";
        return false;
    }
    WrapMesh target, surface;
    if (!RestOf(mesh, &target)) {
        *why = mesh.GetPath().GetString() + " is not a mesh";
        return false;
    }
    if (!RestOf(driver, &surface)) {
        *why = driver.GetPath().GetString() + " is not a mesh";
        return false;
    }
    // Both meshes bind in world space, where they rest.
    UsdGeomXformCache cache(UsdTimeCode::Default());
    const GfMatrix4d surfaceToWorld = cache.GetLocalToWorldTransform(driver);
    const GfMatrix4d targetToWorld = cache.GetLocalToWorldTransform(mesh);
    if (std::abs(targetToWorld.GetDeterminant()) < 1e-12) {
        *why = mesh.GetPath().GetString() + " is scaled flat";
        return false;
    }
    for (GfVec3f &p : surface.points) {
        p = GfVec3f(surfaceToWorld.Transform(GfVec3d(p)));
    }
    for (GfVec3f &p : target.points) {
        p = GfVec3f(targetToWorld.Transform(GfVec3d(p)));
    }
    if (!BindWrap(target, surface, eachPiece, out, why)) {
        return false;
    }
    UsdRelationship rel =
        mover.CreateRelationship(TfToken("rigExec:surface"), false);
    const bool authored =
        rel && rel.SetTargets({driver.GetPath()}) &&
        rel.SetMetadata(kReadPhase, VtValue(std::string("final"))) &&
        Put(mover, "rigExec:vertices", SdfValueTypeNames->IntArray, out->vertices) &&
        Put(mover, "rigExec:vertexOffsets", SdfValueTypeNames->IntArray,
            out->vertexOffsets) &&
        Put(mover, "rigExec:polygonOffsets", SdfValueTypeNames->IntArray,
            out->polygonOffsets) &&
        Put(mover, "rigExec:pointIndices", SdfValueTypeNames->IntArray,
            out->pointIndices) &&
        Put(mover, "rigExec:barycentricWeights", SdfValueTypeNames->FloatArray,
            out->barycentricWeights) &&
        Put(mover, "rigExec:bindingWeights", SdfValueTypeNames->FloatArray,
            out->bindingWeights) &&
        Put(mover, "rigExec:offsets", SdfValueTypeNames->Vector3fArray, out->offsets) &&
        Put(mover, "rigExec:surfaceRestMatrix", SdfValueTypeNames->Matrix4d,
            GfMatrix4d(1.0)) &&
        Put(mover, "rigExec:surfaceToBinding", SdfValueTypeNames->Matrix4d,
            surfaceToWorld) &&
        Put(mover, "rigExec:targetRestMatrix", SdfValueTypeNames->Matrix4d,
            targetToWorld.GetInverse()) &&
        Put(mover, "rigExec:normalMode", SdfValueTypeNames->Token, TfToken("smooth"));
    if (!authored) {
        *why = "the layer did not take the binding";
        return false;
    }
    return true;
}

} // namespace ovrig
