// Values held over the stage the Metal backend shares with the application:
// what a hand has made of an attribute before anything is authored.
#ifndef OVRIG_RENDER_METAL_HELD_VALUES_H
#define OVRIG_RENDER_METAL_HELD_VALUES_H

#include "backend.h"
#include "sceneData.h"

#include <cstdint>
#include <string>
#include <vector>

namespace ovrig::render::metal {

// Puts the values in the session layer of the store's own stage, which is
// stronger than every layer it shares with the application and which the
// application never sees, and reads the prims they are on again. `shown` has
// a place for each and says which were taken: a value whose prim is not here
// or whose numbers do not make its type is left out. False when the store
// has to be read again whole.
bool HoldValues(const std::vector<ValueWrite> &values, SceneData *scene,
                std::vector<uint8_t> *shown, Refreshed *refreshed,
                std::string *error);

// Takes the values out again, so the prims show what the stage says.
bool ReleaseValues(const std::vector<ValueWrite> &values, SceneData *scene,
                   Refreshed *refreshed, std::string *error);

} // namespace ovrig::render::metal

#endif // OVRIG_RENDER_METAL_HELD_VALUES_H
