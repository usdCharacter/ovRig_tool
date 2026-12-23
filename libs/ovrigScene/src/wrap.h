// A wrap: one mesh's points ride another's surface. Each point is bound
// to the nearest spot on the driver's triangles, as barycentric weights
// and an offset in that triangle's frame, and a RigExecSurfaceBindingMover
// carries the binding. The frame is the one the mover's kernel builds with
// smooth normals, so at rest the bound points land where they were.
#ifndef OVRIG_SCENE_WRAP_H
#define OVRIG_SCENE_WRAP_H

#include "pxr/base/gf/matrix4d.h"
#include "pxr/base/vt/array.h"
#include "pxr/base/vt/types.h"
#include "pxr/usd/usd/prim.h"

#include <string>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

// A mesh where it rests, its points in one space for both meshes.
struct WrapMesh {
    VtVec3fArray points;
    VtIntArray counts;
    VtIntArray indices;
};

// What the mover holds: one stencil, a triangle, for each bound point.
struct WrapBinding {
    VtIntArray vertices;
    VtIntArray vertexOffsets;
    VtIntArray polygonOffsets;
    VtIntArray pointIndices;
    VtFloatArray barycentricWeights;
    VtFloatArray bindingWeights;
    VtVec3fArray offsets;
    // How many separate pieces the target has, and how many of the
    // driver's took one.
    size_t targetPieces = 0;
    size_t driverPieces = 0;
};

// Binds every target point to the driver. With `eachPiece`, each
// connected piece of the target follows the one piece of the driver
// nearest it as a whole, so two cords lying close never pull on each
// other. False with `why` when it cannot be done.
bool BindWrap(const WrapMesh &target, const WrapMesh &driver, bool eachPiece,
              WrapBinding *out, std::string *why);

// Authors the binding on `mover`, a RigExecSurfaceBindingMover that moves
// `mesh`: its surface is `driver`, read once the driver's own movers have
// run. Both meshes are read where they rest. False with `why`.
bool ApplyWrapEdit(const UsdPrim &mover, const UsdPrim &mesh,
                   const UsdPrim &driver, bool eachPiece, WrapBinding *out,
                   std::string *why);

} // namespace ovrig

#endif // OVRIG_SCENE_WRAP_H
