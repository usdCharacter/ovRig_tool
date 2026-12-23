// The stage's files: which layers have unsaved edits, saving them, and
// moving the root layer to another file. An asset path written relative to
// the root layer (a sublayer, a reference, a payload, an asset value) names
// a file beside it, so a root layer saved elsewhere has those paths written
// again from its new place.
#ifndef OVRIG_SCENE_FILES_H
#define OVRIG_SCENE_FILES_H

#include "pxr/usd/sdf/layer.h"
#include "pxr/usd/usd/stage.h"

#include <cstdint>
#include <functional>
#include <string>
#include <vector>

PXR_NAMESPACE_USING_DIRECTIVE

namespace ovrig {

struct FileLayer {
    std::string path; // the file it saves to, with '/' separators
    std::string name;
    bool dirty = false;
    bool root = false;
    bool writable = false;
};

// What the scene knows of the stage's layers and the stage does not: the
// muted layers and all under them, which no longer compose but whose edits
// are still the user's, and whether a layer holds edits its file does not.
struct Kept {
    SdfLayerHandleVector muted;
    std::function<bool(const SdfLayerHandle &)> unsaved;
};

// Every layer the stage uses that is a file, muted ones too: the root layer
// first, then its layer stack, then the rest by path. The session layer and
// anonymous layers are left out, but for a new stage's root layer, which
// has a name and no path.
std::vector<FileLayer> FileLayers(const UsdStageRefPtr &stage,
                                  const Kept &kept);

// What a person calls the layer: its file's name, or what an anonymous one
// was made as.
std::string LayerName(const SdfLayerHandle &layer);

// Whether the layer's own file can be written over.
bool CanSave(const SdfLayerHandle &layer);

// Saves those of `paths` that have unsaved edits. One that cannot be
// written is named in `error`, with why, and the others are saved.
bool SaveLayers(const UsdStageRefPtr &stage, const Kept &kept,
                const std::vector<std::string> &paths, std::string *error);

// Whether the root layer can be saved as `path`: not over a file the stage
// is made of. Asked before anything is written there.
bool RootCanMoveTo(const UsdStageRefPtr &stage, const Kept &kept,
                   const std::string &path, std::string *error);

struct RootAssets {
    uint32_t relative = 0;   // asset paths anchored at the root layer
    uint32_t unresolved = 0; // asset paths that name nothing
};

RootAssets ReadRootAssets(const SdfLayerHandle &root);

// Writes a copy of the root layer to `to`, with its relative asset paths
// written for a file at `anchor`. With no anchor the copy is for a place
// no local path reaches, and a layer with relative asset paths is refused.
bool ExportRoot(const SdfLayerHandle &root, const std::string &to,
                const std::string &anchor, std::string *error);

// Makes `path` the root layer's file and saves it there. The layer object
// and so the stage, the edit target and the undo steps stay.
bool AdoptRoot(const SdfLayerHandle &root, const std::string &path,
               std::string *error);

} // namespace ovrig

#endif
