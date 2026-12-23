// The render library's contract, checked on the null backend: argument
// checks, generation order, the pick ticket cycle and selection.
#include "ovrig/render.h"

#include <cstdio>
#include <cstring>

namespace {

int gFailures = 0;

void
Check(bool ok, const char *what)
{
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++gFailures;
    }
}

ovrig_str_t
Str(const char *text)
{
    return ovrig_str_t{text, std::strlen(text)};
}

ovrig_status_t
Publish(ovrig_renderer_t *renderer, ovrig_generation_t generation,
        ovrig_path_id_t prim = 1)
{
    static const double kIdentity[16] = {1, 0, 0, 0, 0, 1, 0, 0,
                                         0, 0, 1, 0, 0, 0, 0, 1};
    ovrig_pose_packet_t packet;
    std::memset(&packet, 0, sizeof(packet));
    packet.generation = generation;
    packet.xform_count = 1;
    packet.xform_prims = &prim;
    packet.xform_matrices = kIdentity;
    return ovrig_render_publish_pose(renderer, &packet);
}

} // namespace

int
main()
{
    Check(ovrig_render_backend_available(OVRIG_RENDER_NULL),
          "null backend is always available");

    ovrig_render_desc_t desc;
    std::memset(&desc, 0, sizeof(desc));
    desc.abi_version = OVRIG_ABI_VERSION;
    desc.backend = OVRIG_RENDER_NULL;
    desc.root_layer = Str("shot.usda");
    desc.width = 640;
    desc.height = 360;
    desc.cuda_device = -1;

    ovrig_renderer_t *renderer = nullptr;
    Check(ovrig_render_create(nullptr, &renderer) == OVRIG_INVALID_ARGUMENT,
          "create refuses a null desc");
    Check(ovrig_render_last_error().size > 0,
          "a refusal leaves an error message");

    desc.abi_version = OVRIG_ABI_VERSION + 1;
    Check(ovrig_render_create(&desc, &renderer) == OVRIG_ABI_MISMATCH,
          "ABI mismatch");
    desc.abi_version = OVRIG_ABI_VERSION;

    Check(ovrig_render_create(&desc, &renderer) == OVRIG_OK && renderer,
          "create null");
    Check(ovrig_render_backend(renderer) == OVRIG_RENDER_NULL,
          "backend is null");

    ovrig_generation_t generation = 99;
    Check(ovrig_render_published_generation(renderer, &generation) ==
              OVRIG_NOT_FOUND,
          "nothing published yet");
    Check(Publish(renderer, 1) == OVRIG_NOT_FOUND,
          "an unbound prim id is refused");
    const ovrig_path_id_t ids[] = {1};
    const ovrig_str_t paths[] = {Str("/Rig/Arm_L/ctl")};
    Check(ovrig_render_bind_paths(renderer, ids, paths, 1) == OVRIG_OK,
          "bind path id 1");
    Check(Publish(renderer, 3) == OVRIG_OK, "publish generation 3");
    Check(Publish(renderer, 3) == OVRIG_INVALID_ARGUMENT,
          "a repeated generation is refused");
    Check(Publish(renderer, 2) == OVRIG_INVALID_ARGUMENT,
          "an older generation is refused");
    Check(Publish(renderer, 4) == OVRIG_OK, "publish generation 4");
    Check(ovrig_render_published_generation(renderer, &generation) ==
                  OVRIG_OK &&
              generation == 4,
          "newest generation is 4");

    const double identity[16] = {1, 0, 0, 0, 0, 1, 0, 0,
                                 0, 0, 1, 0, 0, 0, 0, 1};
    ovrig_pose_packet_t shown;
    std::memset(&shown, 0, sizeof(shown));
    shown.generation = 4;
    shown.xform_count = 1;
    shown.xform_prims = ids;
    shown.xform_matrices = identity;
    Check(ovrig_render_rewrite_pose(renderer, &shown) == OVRIG_OK,
          "a pose published is written again");
    const ovrig_path_id_t unbound[] = {7};
    shown.xform_prims = unbound;
    Check(ovrig_render_rewrite_pose(renderer, &shown) == OVRIG_NOT_FOUND,
          "but not for an unbound prim id");
    Check(ovrig_render_published_generation(renderer, &generation) ==
                  OVRIG_OK &&
              generation == 4,
          "and publishes nothing");
    Check(ovrig_render_set_stage_time(renderer, 12.0, 24.0, paths, 1) ==
              OVRIG_OK,
          "show the stage at a time");
    Check(ovrig_render_set_stage_time(renderer, 12.0, 0.0, nullptr, 0) ==
              OVRIG_INVALID_ARGUMENT,
          "a second has time codes");

    uint32_t ticket = 0;
    Check(ovrig_render_enqueue_pick(renderer, -0.1f, 0.1f, 0.1f, -0.1f,
                                    &ticket) == OVRIG_OK,
          "enqueue pick");
    ovrig_pick_hit_t hits[2];
    uint32_t hitCount = 7;
    Check(ovrig_render_fetch_pick(renderer, ticket, hits, 2, &hitCount) ==
              OVRIG_PENDING,
          "pick waits for a frame");
    Check(ovrig_render_frame(renderer) == OVRIG_OK, "frame");
    Check(ovrig_render_fetch_pick(renderer, ticket, hits, 2, &hitCount) ==
                  OVRIG_OK &&
              hitCount == 0,
          "null backend serves the pick with no hits");
    Check(ovrig_render_fetch_pick(renderer, ticket, hits, 2, &hitCount) ==
              OVRIG_NOT_FOUND,
          "a ticket is served once");

    const ovrig_str_t selection[] = {Str("/Rig/Arm_L/ctl")};
    Check(ovrig_render_set_selection(renderer, 1, selection, 1) == OVRIG_OK,
          "select");
    Check(ovrig_render_set_selection(renderer, 0, nullptr, 0) == OVRIG_OK,
          "clear selection");

    ovrig_overlay_draw_list_t overlay;
    std::memset(&overlay, 0, sizeof(overlay));
    overlay.dim_scene = 0.25f;
    Check(ovrig_render_set_overlay(renderer, &overlay) == OVRIG_OK,
          "empty overlay");

    ovrig_mapped_points_t mapped;
    Check(ovrig_render_map_points(renderer, Str("/Rig/Body"), OVRIG_MEMORY_CPU,
                                  5, &mapped) == OVRIG_UNAVAILABLE,
          "null backend maps no points");

    // Another stage: its ids, generations and picks start afresh.
    Check(ovrig_render_open_stage(nullptr, Str("next.usda")) ==
              OVRIG_INVALID_ARGUMENT,
          "no renderer to open a stage in");
    Check(ovrig_render_enqueue_pick(renderer, -0.1f, 0.1f, 0.1f, -0.1f,
                                    &ticket) == OVRIG_OK,
          "enqueue a pick the next stage drops");
    Check(ovrig_render_open_stage(renderer, Str("next.usda")) == OVRIG_OK,
          "open another stage");
    Check(ovrig_render_fetch_pick(renderer, ticket, hits, 2, &hitCount) ==
              OVRIG_NOT_FOUND,
          "the old stage's pick is gone");
    Check(ovrig_render_published_generation(renderer, &generation) ==
              OVRIG_NOT_FOUND,
          "nothing of the next stage is published yet");
    Check(Publish(renderer, 1) == OVRIG_NOT_FOUND,
          "the old stage's ids are unbound");
    Check(ovrig_render_bind_paths(renderer, ids, paths, 1) == OVRIG_OK &&
              Publish(renderer, 1) == OVRIG_OK,
          "generations start again with the next stage");
    const uint32_t oldTicket = ticket;
    Check(ovrig_render_enqueue_pick(renderer, -0.1f, 0.1f, 0.1f, -0.1f,
                                    &ticket) == OVRIG_OK &&
              ticket != oldTicket,
          "a new pick never takes an old ticket's number");
    Check(ovrig_render_open_stage(renderer, ovrig_str_t{nullptr, 0}) ==
              OVRIG_OK,
          "open an empty stage");

    Check(ovrig_render_resize(renderer, 0, 10) == OVRIG_INVALID_ARGUMENT,
          "zero size refused");
    ovrig_render_destroy(renderer);

    if (gFailures == 0) {
        std::printf("testOvrigRenderNull: ok\n");
    }
    return gFailures == 0 ? 0 : 1;
}
