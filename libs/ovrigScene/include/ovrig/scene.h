/* ovrig/scene.h -- the USD stage and RigExec, as ovRig sees them.
 *
 * ovrigScene owns the composed USD stage, the RigExec evaluator of every
 * RigExecRoot on it, RigExec's background frame scheduler, the path table and
 * all authoring. It is the only ovRig library that writes to a USD layer, and
 * it writes only through edit transactions. Evaluation never authors: results
 * leave as pose packets (ovrig/abi.h) that the application hands to the
 * renderer.
 *
 * Threading: every call is made from the application's owner thread. Pose
 * packets are produced by RigExec's own workers and published at generation
 * fences; acquire/release only borrows a published packet.
 */
#ifndef OVRIG_SCENE_H
#define OVRIG_SCENE_H

#include "ovrig/abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ovrig_scene ovrig_scene_t;
typedef struct ovrig_edit ovrig_edit_t;

typedef struct ovrig_scene_desc {
    uint32_t abi_version;   /* OVRIG_ABI_VERSION */
    ovrig_str_t root_layer; /* path or identifier */
    bool load_payloads;
    uint32_t worker_threads; /* 0: RigExec's default */
} ovrig_scene_desc_t;

OVRIG_API ovrig_status_t ovrig_scene_open(const ovrig_scene_desc_t *desc,
                                          ovrig_scene_t **out_scene);
OVRIG_API void ovrig_scene_close(ovrig_scene_t *scene);
/* Opens the private stage that edits of rigs are made on first, or brings it
 * up to date, for a moment when nobody waits: tens of milliseconds on a
 * character, which the first edit takes otherwise. It is kept as long as the
 * scene. */
OVRIG_API ovrig_status_t ovrig_scene_ready_edits(ovrig_scene_t *scene);
/* Message of the last failed call on this thread; valid until the next call. */
OVRIG_API ovrig_str_t ovrig_scene_last_error(void);
/* Ends the process with this exit code once the C streams are written out, and
 * does not return. For a program that has put away all it had: nothing that a
 * library would do at exit is done. OpenUSD's frees layers then, on threads
 * that Windows has ended by that time, and now and then waits for ever. */
OVRIG_API void ovrig_scene_end_process(int32_t code);

/* ---- Path table -------------------------------------------------------- */

OVRIG_API ovrig_status_t ovrig_scene_path_id(ovrig_scene_t *scene,
                                             ovrig_str_t path_text,
                                             ovrig_path_id_t *out_id);
OVRIG_API ovrig_status_t ovrig_scene_path_text(ovrig_scene_t *scene,
                                               ovrig_path_id_t id,
                                               ovrig_str_t *out_text);

/* ---- Time and evaluation ----------------------------------------------- */

typedef struct ovrig_time_range {
    double start;
    double end;
    double frames_per_second;
} ovrig_time_range_t;

OVRIG_API ovrig_status_t ovrig_scene_time_range(ovrig_scene_t *scene,
                                                ovrig_time_range_t *out_range);
/* Requests the displayed time. The background scheduler warms around it. */
OVRIG_API ovrig_status_t ovrig_scene_set_time(ovrig_scene_t *scene,
                                              double time);

/* Borrows the newest packet for the displayed time, evaluating it first when
 * the time, an override or the stage changed. Returns OVRIG_PENDING when
 * nothing is newer than the last packet acquired. Transforms are world
 * matrices of the rigs' controls and joints; points are in their mesh's own
 * space. The packet stays valid until ovrig_scene_release_pose. */
OVRIG_API ovrig_status_t
ovrig_scene_acquire_pose(ovrig_scene_t *scene, ovrig_pose_packet_t *out_packet);
OVRIG_API void ovrig_scene_release_pose(ovrig_scene_t *scene,
                                        const ovrig_pose_packet_t *packet);

typedef enum ovrig_rig_fault {
    OVRIG_RIG_FAULT_OTHER = 0,       /* what `reason` says */
    OVRIG_RIG_FAULT_SKIN_WEIGHTS = 1, /* negative, or no numbers */
    OVRIG_RIG_FAULT_SKIN_JOINTS = 2,  /* of joints the skin does not have */
    OVRIG_RIG_FAULT_SKIN_COUNT = 3,   /* not as many as the mesh's points */
    OVRIG_RIG_FAULT_MOVER = 4         /* another mover is left out: `reason` */
} ovrig_rig_fault_t;

/* A rig that does not evaluate, or one that does without a skin of its. */
typedef struct ovrig_bad_rig {
    ovrig_path_id_t rig;
    ovrig_rig_fault_t fault;
    ovrig_path_id_t mesh; /* the skin's; 0 for OVRIG_RIG_FAULT_OTHER, and the
                             mover itself for OVRIG_RIG_FAULT_MOVER */
    uint32_t point_count; /* how many of its points are at fault, if some */
    bool stands;          /* the rig does not evaluate */
    ovrig_str_t reason;   /* as RigExec gives it; until the next evaluation */
} ovrig_bad_rig_t;

/* The first rig that is not in the newest packet because it did not evaluate:
 * whoever draws the packets has it in the last pose it had. With none, the
 * first that had to leave a skin or another mover out, as it was opened or
 * since: a mover made here is told of once it has run. OVRIG_NOT_FOUND when
 * all is well.
 * Evaluates nothing, and looks for the fault once for each packet. */
OVRIG_API ovrig_status_t ovrig_scene_bad_rig(ovrig_scene_t *scene,
                                             ovrig_bad_rig_t *out_rig);

/* The pose at another time, as ovrig_scene_acquire_pose would give it there,
 * with the overrides in force. The displayed time, its packet and its
 * generation are untouched; the packet's generation is 0. It stays valid
 * until the next ovrig_scene_pose_at. */
OVRIG_API ovrig_status_t ovrig_scene_pose_at(ovrig_scene_t *scene, double time,
                                             ovrig_pose_packet_t *out_packet);

/* The pose at another time were the overrides keyed at `key_time` and not
 * held at every time: what an edit previewed at `key_time` shows at `time`
 * once it lands. A one-number override goes through its attribute's spline
 * or samples, or through the animation layer mover that would take the key;
 * one that would not be keyed, or would need a mover made first, is left
 * out. Other overrides hold as they are. Overrides set with a key time of
 * their own (ovrig_scene_set_overrides_keyed) keep it. A NaN `key_time` is
 * ovrig_scene_pose_at. The packet stays valid until the next of either. */
OVRIG_API ovrig_status_t
ovrig_scene_pose_keyed(ovrig_scene_t *scene, double time, double key_time,
                       ovrig_pose_packet_t *out_packet);

/* A usda layer of ghosts for an onion skin: under its default prim `Ghosts`,
 * `count` copies `g0`, `g1`, ... of every mesh the displayed pose moves, as
 * `m0`, `m1`, ... in the order of out_meshes, each placed by its mesh's
 * world transform and shaded in its ghost's colour and opacity (`rgba`, four
 * floats a ghost). The copies have their mesh's topology and every point at
 * the origin, so a ghost draws nothing until it is given points. The text
 * stays valid until the next call. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t
ovrig_scene_ghost_layer(ovrig_scene_t *scene, const float *rgba, uint32_t count,
                        ovrig_str_t *out_text, ovrig_path_id_t *out_meshes,
                        uint32_t capacity, uint32_t *out_count);

/* The world box around everything drawn at the displayed time: every active,
 * visible boundable prim that is not guide purpose, with a rig's moved points
 * in place of the stage's. This is what a camera frames, where the posed
 * transforms are only the controls and joints. NOT_FOUND when nothing is
 * drawn. */
typedef struct ovrig_bounds {
    double lo[3];
    double hi[3];
} ovrig_bounds_t;

OVRIG_API ovrig_status_t ovrig_scene_bounds(ovrig_scene_t *scene,
                                            ovrig_bounds_t *out_bounds);

/* Display-time values that are not authored (gizmo drags, touchPose):
 * RigExec interactive overrides, replaced as a set on every call. */
typedef struct ovrig_value_override {
    ovrig_path_id_t attribute;
    const double *values;
    uint32_t value_count;
} ovrig_value_override_t;

OVRIG_API ovrig_status_t ovrig_scene_set_overrides(
    ovrig_scene_t *scene, const ovrig_value_override_t *overrides,
    uint32_t count);

/* Overrides that preview a key at `key_time` and not a value held at every
 * time: the displayed pose, and ovrig_scene_pose_at, show what keying them
 * there leaves at the time evaluated (see ovrig_scene_pose_keyed), so an
 * edit at another frame is previewed without moving the scene time. The key
 * comes with one at the scene time that holds what is there, so the pose
 * being looked at does not move; the edit that lands has to key both. A NaN
 * `key_time` is ovrig_scene_set_overrides. */
OVRIG_API ovrig_status_t ovrig_scene_set_overrides_keyed(
    ovrig_scene_t *scene, const ovrig_value_override_t *overrides,
    uint32_t count, double key_time);

/* Frame-cache state for the timeline's cache strip. */
typedef enum ovrig_frame_state {
    OVRIG_FRAME_EMPTY = 0,
    OVRIG_FRAME_WARMING = 1,
    OVRIG_FRAME_READY = 2,
    OVRIG_FRAME_STALE = 3
} ovrig_frame_state_t;

OVRIG_API ovrig_status_t
ovrig_scene_frame_states(ovrig_scene_t *scene, double start, double step,
                         ovrig_frame_state_t *out_states, uint32_t count);

/* Warms the whole frames of [start, end] around the displayed time on
 * background workers: call it once a frame from the owner thread. It never
 * waits on a worker. It collects the frames that have come back, samples
 * inputs for more for at most budget_ms, and does only the collecting while
 * an override or a curve preview is held, the displayed pose is not yet
 * evaluated or the rigs have to be prepared (ovrig_scene_warm_due). A warmed
 * frame is shown without evaluating until the stage changes. out_warmed, when
 * given, counts the frames workers have delivered since the scene opened.
 * OVRIG_WARM_WORKERS (0 to 4) and OVRIG_WARM_CACHE_MB, read at open, size the
 * workers and the cache. */
OVRIG_API ovrig_status_t ovrig_scene_warm(ovrig_scene_t *scene, double start,
                                          double end, double budget_ms,
                                          uint64_t *out_warmed);
/* Whether warming waits for ovrig_scene_prepare_warm: the last call to
 * ovrig_scene_warm found frames to warm, and the stage has changed since the
 * rigs were prepared. */
OVRIG_API ovrig_status_t ovrig_scene_warm_due(ovrig_scene_t *scene,
                                              uint8_t *out_due);
/* Takes a step in readying the rigs for the workers as the stage now stands;
 * call it until ovrig_scene_warm_due says there is no more. On a character a
 * step takes tens of milliseconds, and up to half a second when its program
 * is new, so call it where nobody waits: the scene may be handed to another
 * thread for it. */
OVRIG_API ovrig_status_t ovrig_scene_prepare_warm(ovrig_scene_t *scene);
/* About how many milliseconds readying the rigs will take, by the size of
 * their programs and what it has taken so far. */
OVRIG_API ovrig_status_t ovrig_scene_warm_cost(ovrig_scene_t *scene,
                                               double *out_ms);

/* Edits of what a rig is compiled from, without anybody waiting for the
 * compile, which takes seconds on a character. From ovrig_scene_evaluate_later
 * on, commits, undos and redos only write to the stage. ovrig_scene_compile
 * then has the rigs evaluated with all of them at once: right there, where each
 * takes them up by a patch of its program, or on a thread of its own
 * (out_started) if one has to be compiled.
 *
 * While that thread runs the scene may be used, by one thread as ever, and no
 * call but these waits for it: a commit, undo, redo or anything else that
 * writes to the stage, a save, ovrig_scene_evaluate_later and
 * ovrig_scene_compiled. The scene lists the stage as it is now and poses it as
 * it was: ovrig_scene_acquire_pose has nothing new, overrides are kept for
 * when it is done, and what has to be evaluated for the answer
 * (ovrig_scene_pose_at, _pose_keyed, _pose_goal, _pose_weights, _profile) is
 * OVRIG_PENDING.
 *
 * ovrig_scene_compiled ends it and evaluates the pose. The rigs have to
 * evaluate with what was written: steps they do not are taken back, from the
 * last on, and are in neither the undo nor the redo steps. out_taken_back is
 * how many since it was last asked, and out_reason why, a view that holds
 * until the next edit. */
typedef enum ovrig_compile_state {
    OVRIG_COMPILE_NONE = 0,
    OVRIG_COMPILE_RUNNING = 1,
    OVRIG_COMPILE_DONE = 2 /* ovrig_scene_compiled will not wait */
} ovrig_compile_state_t;
OVRIG_API ovrig_status_t ovrig_scene_evaluate_later(ovrig_scene_t *scene);
/* What ovrig_scene_set_overrides is to hold once the rigs evaluate with what
 * was written since ovrig_scene_evaluate_later: ovrig_scene_compile takes it
 * up with that, so no pose has the one without the other. An attribute that
 * is not there by then is left out. */
OVRIG_API ovrig_status_t ovrig_scene_hold_next(
    ovrig_scene_t *scene, const ovrig_value_override_t *overrides,
    uint32_t count);
OVRIG_API ovrig_status_t ovrig_scene_compile(ovrig_scene_t *scene,
                                             bool *out_started);
OVRIG_API ovrig_status_t
ovrig_scene_compile_state(const ovrig_scene_t *scene,
                          ovrig_compile_state_t *out_state);
OVRIG_API ovrig_status_t ovrig_scene_compiled(ovrig_scene_t *scene,
                                              uint32_t *out_taken_back,
                                              ovrig_str_t *out_reason);

/* A control's evaluated frame and its channel values at the displayed time,
 * overrides included, for the gizmo: world = avars * channel_space, with the
 * avars composed as S * R(order) * Rspin * T (row vectors). */
typedef struct ovrig_control_frame {
    double world[16];         /* row-vector */
    double channel_space[16]; /* world from the channel space, row-vector */
    double translate[3];      /* avars:tx, ty, tz */
    double rotate[3];         /* avars:rx, ry, rz, degrees, before the sign */
    double scale[3];          /* avars:sx, sy, sz */
    double rspin;             /* avars:rspin, degrees */
    double rotation_sign[3];  /* avars:rotationSign, each +1 or -1 */
    uint32_t rotation_order;  /* 0 XYZ, 1 XZY, 2 YXZ, 3 YZX, 4 ZXY, 5 ZYX */
} ovrig_control_frame_t;

/* A control's frame, or a placed weight volume's (RigExecSphereWeight,
 * RigExecPlaneWeight, RigExecCurveWeight), which is positioned by the same
 * avars. */
OVRIG_API ovrig_status_t
ovrig_scene_control_frame(ovrig_scene_t *scene, ovrig_path_id_t control,
                          ovrig_control_frame_t *out_frame);

/* Times the prims' attributes have time samples at, sorted and unique, for
 * the timeline's key lane. A property path counts its own samples only.
 * *out_count is the total; when it exceeds capacity, call again with more. */
OVRIG_API ovrig_status_t ovrig_scene_key_times(
    ovrig_scene_t *scene, const ovrig_path_id_t *prims, uint32_t prim_count,
    double *out_times, uint32_t capacity, uint32_t *out_count);

/* An attribute's value at the scene time, with interactive overrides
 * applied, as doubles (a bool or int reads as 0 or 1, a vector as its
 * components). *out_count is the component count; when it exceeds capacity,
 * call again with more. NOT_FOUND when the path is not an attribute with a
 * numeric value. */
OVRIG_API ovrig_status_t ovrig_scene_attribute_value(ovrig_scene_t *scene,
                                                     ovrig_path_id_t attribute,
                                                     double *out_values,
                                                     uint32_t capacity,
                                                     uint32_t *out_count);

/* The avar an edit of `attribute` lands on: for a proxy avar (a control's
 * avar connected, one connection at a time, to another control's avar) the
 * avar at the end of the chain, which holds the animation; any other
 * attribute is its own. Edits, keys, overrides and value and curve reads
 * of a proxy already go to its source; this tells a tool which avars share
 * one, so it writes each source once. */
OVRIG_API ovrig_status_t ovrig_scene_avar_source(ovrig_scene_t *scene,
                                                 ovrig_path_id_t attribute,
                                                 ovrig_path_id_t *out_source);

/* ---- Control pickers --------------------------------------------------- */

/* RigExecPicker prims on the stage, read as plain records. A picker is scene
 * data: one RigExecPickerPanel per tab, one RigExecPickerButton per shape.
 * Strings and arrays stay valid until the next ovrig_scene_picker_count. */

typedef enum ovrig_picker_button_kind {
    OVRIG_PICKER_SELECT = 0,    /* rigExec:picker:controls */
    OVRIG_PICKER_SWITCH = 1,    /* rigExec:picker:attribute */
    OVRIG_PICKER_COMMAND = 2,   /* rigExec:picker:command */
    OVRIG_PICKER_DECORATION = 3 /* none of these: backdrops, labels */
} ovrig_picker_button_kind_t;

typedef struct ovrig_picker_info {
    ovrig_path_id_t prim;
    ovrig_path_id_t rig; /* rigExec:picker:rig, or 0 when unauthored */
    ovrig_str_t label;   /* ui:label, else the prim's name */
    uint32_t panel_count;
    uint32_t button_count;
} ovrig_picker_info_t;

typedef struct ovrig_picker_panel {
    ovrig_path_id_t prim;
    ovrig_str_t label; /* ui:label, else the prim's name */
    float size[2];     /* ui:size, panel units */
    ovrig_rgba_t background;
} ovrig_picker_panel_t;

typedef struct ovrig_picker_button {
    ovrig_path_id_t prim;
    uint32_t panel; /* index into the picker's panels */
    ovrig_picker_button_kind_t kind;
    /* SELECT: every control target is a RigExecControl or RigExecJoint in
     * the picker's rig (the stage when it names none). SWITCH: the
     * attribute's prim is one. COMMAND and DECORATION: true. */
    bool live;
    bool bold;
    bool alternate;
    float position[2]; /* top-left, panel units, y down */
    float size[2];
    float depth;
    float rotation;
    float roundness;
    float slope_left;
    float slope_right;
    float stroke_width;
    float font_size;
    ovrig_rgba_t fill;
    ovrig_rgba_t stroke;
    ovrig_rgba_t text_color;
    ovrig_rgba_t value_color;
    ovrig_str_t shape;      /* ui:shape */
    ovrig_str_t direction;  /* ui:direction */
    ovrig_str_t text;       /* ui:text, may be empty */
    ovrig_str_t text_align; /* ui:textAlign */
    ovrig_str_t command;    /* rigExec:picker:command */
    ovrig_str_t mode;       /* rigExec:picker:mode: "ik", "fk" or empty */
    const float *polygon;   /* xy pairs relative to position */
    uint32_t polygon_count; /* points */
    const float *bezier;    /* xy pairs, three per knot */
    uint32_t bezier_count;  /* points */
    const ovrig_path_id_t *controls;
    uint32_t control_count;
    ovrig_path_id_t attribute;           /* SWITCH: the attribute it edits */
    const ovrig_str_t *attribute_labels; /* label i names value i */
    uint32_t attribute_label_count;
    ovrig_path_id_t mode_dial; /* the attribute mode is tested against */
    ovrig_path_id_t mirror;    /* the mirrored button's prim, or 0 */
} ovrig_picker_button_t;

/* Reads the stage's pickers again when it changed since the last call. */
OVRIG_API ovrig_status_t ovrig_scene_picker_count(ovrig_scene_t *scene,
                                                  uint32_t *out_count);
OVRIG_API ovrig_status_t ovrig_scene_picker_info(ovrig_scene_t *scene,
                                                 uint32_t picker,
                                                 ovrig_picker_info_t *out_info);
OVRIG_API ovrig_status_t
ovrig_scene_picker_panel(ovrig_scene_t *scene, uint32_t picker, uint32_t panel,
                         ovrig_picker_panel_t *out_panel);
OVRIG_API ovrig_status_t
ovrig_scene_picker_button(ovrig_scene_t *scene, uint32_t picker,
                          uint32_t button, ovrig_picker_button_t *out_button);

/* ---- Controls ---------------------------------------------------------- */

/* The active RigExecControl prims under scope, or on the whole stage when
 * scope is OVRIG_INVALID_PATH_ID, in stage order. *out_count is the total;
 * when it exceeds capacity, call again with more. */
OVRIG_API ovrig_status_t ovrig_scene_controls(ovrig_scene_t *scene,
                                              ovrig_path_id_t scope,
                                              ovrig_path_id_t *out_controls,
                                              uint32_t capacity,
                                              uint32_t *out_count);

/* A control's or joint's pose channels: its attributes in the rig
 * namespaces (avars:, foot:, face:, spaces:), less the config channels
 * (avars:rotationOrder, avars:rotationSign, avars:unitScaleFactor,
 * avars:defaultSpace) and any property a mover writes through rigExec:moves.
 * With authored_only, just those with an authored value, which is what
 * zeroing the control clears. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_pose_channels(
    ovrig_scene_t *scene, ovrig_path_id_t prim, bool authored_only,
    ovrig_path_id_t *out_attributes, uint32_t capacity, uint32_t *out_count);

/* What a channel moves, in the order the avar HUD lists them. */
typedef enum ovrig_channel_kind_t {
    OVRIG_CHANNEL_TRANSLATE = 0,
    OVRIG_CHANNEL_ROTATE = 1,
    OVRIG_CHANNEL_SCALE = 2,
    OVRIG_CHANNEL_CUSTOM = 3,
    OVRIG_CHANNEL_OTHER = 4
} ovrig_channel_kind_t;

/* A channel's value type, as far as the HUD cares. */
typedef enum ovrig_channel_type_t {
    OVRIG_CHANNEL_FLOAT = 0, /* double or float */
    OVRIG_CHANNEL_INT = 1,
    OVRIG_CHANNEL_BOOL = 2,
    OVRIG_CHANNEL_TOKEN = 3,
    OVRIG_CHANNEL_STRING = 4,
    OVRIG_CHANNEL_UNSUPPORTED = 5 /* arrays, matrices, anything else */
} ovrig_channel_type_t;

/* One rig-namespace attribute of a prim, for the avar HUD. The strings stay
 * valid until the next call into the scene. */
typedef struct ovrig_channel_t {
    ovrig_path_id_t attribute;
    ovrig_str_t name; /* "avars:tx", "foot:roll" */
    ovrig_str_t unit; /* "cm", "deg", "x2 cm", or empty */
    ovrig_channel_kind_t kind;
    ovrig_channel_type_t type;
    /* A number an animator may set here: a float, int or bool that no
     * mover writes, other than avars:defaultSpace and avars:rotationSign. */
    bool editable;
    /* A mover writes it through rigExec:moves. */
    bool driven;
    /* It configures the control rather than posing it (avars:rotationOrder,
     * avars:unitScaleFactor and the two above); zeroing leaves it. */
    bool config;
    /* It has time samples. */
    bool animated;
    /* minimum and maximum come from the attribute's `limits` customData
     * (soft, else hard) rather than the kind's default range. */
    bool limited;
    /* The range a full drag covers: authored limits, else one metre either
     * way for translate, +-180 degrees for rotate, 0 to 2 for scale, 0 to 1
     * for any other float, 0 to 10 for an int and 0 to 1 for a bool. The
     * current value may lie outside it. */
    double minimum;
    double maximum;
    /* What reset writes: the schema fallback, else the authored default,
     * else 1 for scale and 0 otherwise. */
    double fallback;
} ovrig_channel_t;

/* A prim's rig-namespace attributes (avars:, foot:, face:, spaces:):
 * translate, rotate, scale, then custom and other channels, the schema's
 * channels in schema order and the rest by name. Values are read with
 * ovrig_scene_attribute_value. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_channels(ovrig_scene_t *scene,
                                              ovrig_path_id_t prim,
                                              ovrig_channel_t *out_channels,
                                              uint32_t capacity,
                                              uint32_t *out_count);

/* For each of count controls, whether it has a shape to draw and pick:
 * out_drawn[i] is 0 for one whose guide:scaleX, Y and Z are all zero, as a
 * rig's helper controls author, and for a prim that is not there, and 1 for
 * any other. One without a guide scale is drawn. */
OVRIG_API ovrig_status_t ovrig_scene_controls_drawn(
    ovrig_scene_t *scene, const ovrig_path_id_t *controls, uint32_t count,
    uint8_t *out_drawn);

/* Whether every control under scope (as for ovrig_scene_controls) that the
 * rig does not itself author invisible is visible at the scene time. False
 * when there is no such control. */
OVRIG_API ovrig_status_t ovrig_scene_controls_visible(ovrig_scene_t *scene,
                                                      ovrig_path_id_t scope,
                                                      bool *out_visible);

/* Hides the controls under scope with an invisible opinion in the session
 * layer, or shows them by clearing it. The rig's layers never change, so
 * this is not an undo step, and controls the rig itself hides stay hidden. */
OVRIG_API ovrig_status_t ovrig_scene_set_controls_visible(ovrig_scene_t *scene,
                                                          ovrig_path_id_t scope,
                                                          bool visible);

/* ---- IK/FK limbs -------------------------------------------------------- */

/* One switchable limb, found from its RigExecIkFkMatchConstraint. The match
 * constraint publishes, every evaluation, the channel values each half needs
 * to hold the limb's joints where they are (read them with
 * ovrig_scene_published_values):
 *
 *   outputs:ikValues = ik control tx ty tz rx ry rz, pole tx ty tz,
 *                      upper scale, lower scale                 (11)
 *   outputs:fkValues = fk controls 0..2 tx ty tz rx ry rz,
 *                      upper scale, lower scale                 (20)
 *
 * ik_channels and fk_channels name, in that layout, the attribute each value
 * goes to, or OVRIG_INVALID_PATH_ID where a switch may not write it: it does
 * not exist, it is connected, or a mover writes it through rigExec:moves. */
typedef struct ovrig_limb {
    ovrig_path_id_t match;            /* the constraint prim */
    ovrig_path_id_t rig_root;         /* its RigExecRoot, or 0 */
    ovrig_path_id_t switch_control;   /* the prim holding the switch */
    ovrig_path_id_t switch_attribute; /* what inputs:switch reads */
    double ik_value;                  /* rigExec:ikValue; FK is 1 - ik_value */
    ovrig_path_id_t joints[3];        /* root to end */
    ovrig_path_id_t fk_controls[3];
    ovrig_path_id_t ik_control;
    ovrig_path_id_t effector;
    ovrig_path_id_t pole;
    ovrig_path_id_t ik_channels[11];
    ovrig_path_id_t fk_channels[20];
    ovrig_path_id_t pin;   /* zeroed by a switch to FK; 0 when not writable */
    ovrig_path_id_t twist; /* likewise */
} ovrig_limb_t;

/* The stage's switchable limbs, in stage order. Constraints missing a
 * switch, an IK control, a pole, an effector, three FK controls or three
 * joints are left out. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_limbs(ovrig_scene_t *scene,
                                           ovrig_limb_t *out_limbs,
                                           uint32_t capacity,
                                           uint32_t *out_count);

/* A numeric property a rig published in its newest evaluation at the
 * scene time, previews included: a double array (an IK/FK match's
 * outputs:ikValues or outputs:fkValues), or a float or double, scalar or
 * array (a pose's outputs:weight), widened to doubles. OVRIG_NOT_FOUND when
 * no rig published it. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_published_values(ovrig_scene_t *scene,
                                                      ovrig_path_id_t property,
                                                      double *out_values,
                                                      uint32_t capacity,
                                                      uint32_t *out_count);

/* ---- Space switches ----------------------------------------------------- */

/* One space a control can be switched to and matched in, found from a
 * RigExecSpaceSwitch. Every evaluation the rig publishes, on the control,
 * spaces:matchValues: six values (tx ty tz rx ry rz) per space, in source
 * order, that keep the control where it is in that space (read them with
 * ovrig_scene_published_values). channels names, in that order, the
 * control's avars a switch may write, or OVRIG_INVALID_PATH_ID as for
 * ovrig_limb_t. Scale is never written. A switch selected by several
 * attributes gives one record for each. */
typedef struct ovrig_space_switch {
    ovrig_path_id_t prim;     /* the RigExecSpaceSwitch */
    ovrig_path_id_t rig_root; /* its RigExecRoot, or 0 */
    ovrig_path_id_t control;  /* rigExec:target */
    ovrig_path_id_t active;   /* a rigExec:activeSpaceAttribute target */
    ovrig_path_id_t channels[6];
    const ovrig_str_t *labels; /* rigExec:spaceLabels, else the sources'
                                * names: label i names space i */
    uint32_t label_count;
} ovrig_space_switch_t;

/* The stage's space switches, in stage order. Switches with no target or
 * no active space attribute are left out. Labels stay valid until the next
 * call into the scene. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_space_switches(
    ovrig_scene_t *scene, ovrig_space_switch_t *out_switches, uint32_t capacity,
    uint32_t *out_count);

/* ---- Deformer toggles --------------------------------------------------- */

/* A mover that writes a point-based prim's points: one whose rigExec:moves
 * targets a property named points. Movers that only drive scalars or
 * matrices are rig plumbing and are left out. */
typedef struct ovrig_deformer {
    ovrig_path_id_t mover;  /* the mover prim */
    ovrig_path_id_t mesh;   /* the prim whose points it writes */
    ovrig_path_id_t weight; /* its rigExec:weightObject, or
                               OVRIG_INVALID_PATH_ID with none bound */
    ovrig_str_t type_name;  /* the mover's schema type */
    int32_t ordinal;        /* its place in its rig's compiled order, later
                               running later; -1 when the compile left it
                               out */
    bool enabled;           /* inputs:enabled as composed; true when unset */
    bool toggled;           /* the session layer holds an inputs:enabled */
} ovrig_deformer_t;

/* The stage's deformers, grouped by the prim they write in path order, each
 * group by mover name. A mover that writes several prims is listed under
 * the first. Type names stay valid until the next call into the scene.
 * *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_deformers(ovrig_scene_t *scene,
                                               ovrig_deformer_t *out_deformers,
                                               uint32_t capacity,
                                               uint32_t *out_count);

/* Turns deformers on or off with an inputs:enabled opinion in the session
 * layer: movers[i] gets enabled[i]. Nothing on disk changes, so this is not
 * an undo step. A mover that is not a deformer gives OVRIG_NOT_FOUND and
 * leaves every toggle as it was. */
OVRIG_API ovrig_status_t ovrig_scene_set_deformers_enabled(
    ovrig_scene_t *scene, const ovrig_path_id_t *movers, const bool *enabled,
    uint32_t count);

/* Removes every inputs:enabled the session layer holds on a deformer, so
 * each goes back to what the asset says: a deformer the asset ships off
 * stays off. */
OVRIG_API ovrig_status_t ovrig_scene_reset_deformers(ovrig_scene_t *scene);

/* ---- Touch regions (touchPose) ----------------------------------------- */

/* A RigExecTouchRegion: faces of a mesh that stand for a control. Every
 * answer below is about the mesh as the newest pose packet draws it. */
typedef struct ovrig_touch_region {
    ovrig_path_id_t region;  /* the RigExecTouchRegion prim */
    ovrig_path_id_t mesh;    /* its scope's rigExec:touch:mesh */
    ovrig_path_id_t control; /* rigExec:touch:control's first target, or
                                OVRIG_INVALID_PATH_ID */
    float color[4];          /* rigExec:touch:color, else the scope's palette
                                in turn; alpha is the scope's
                                rigExec:touch:alpha */
    float hover[3];          /* lit with this while hovered: the scope's
                                palette at rigExec:touch:hilight, else the
                                region's colour, brightest channel at 1 */
    float lead[3];           /* ... while its control leads the selection:
                                the scope's rigExec:touch:leadColor at 0.95 */
    float selected[3];       /* ... while its control is selected: the
                                scope's rigExec:touch:selectedColor at 0.62 */
    float reserved;
} ovrig_touch_region_t;

/* The stage's face regions, scope by scope in stage order, each scope's in
 * child order. A face two regions list belongs to the first. *out_count as
 * for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_touch_regions(
    ovrig_scene_t *scene, ovrig_touch_region_t *out_regions, uint32_t capacity,
    uint32_t *out_count);

/* A mesh that carries touch regions, and its posed bounds in world space. */
typedef struct ovrig_touch_mesh {
    ovrig_path_id_t mesh;
    double lo[3];
    double hi[3];
} ovrig_touch_mesh_t;

/* The meshes ovrig_scene_touch_regions names, in the same order, less any
 * that is not a valid polygon mesh. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t
ovrig_scene_touch_meshes(ovrig_scene_t *scene, ovrig_touch_mesh_t *out_meshes,
                         uint32_t capacity, uint32_t *out_count);

/* One polyline of a control's wire guide (guide:shape and the rest of
 * guide:*), in the control's local frame: place it with the control's posed
 * world matrix. Controls that are invisible at the scene time are left out;
 * rgba carries guide:displayColor and the opacity, a connected one
 * followed to its source. */
typedef struct ovrig_guide_line {
    ovrig_path_id_t control;
    float rgba[4];
    uint32_t first; /* first point in ovrig_scene_guide_points */
    uint32_t count;
} ovrig_guide_line_t;

/* A number that is another one after every edit of the stage and every compile
 * of a rig, but for edits of the numbers a mover has for each point of a mesh:
 * joint weights, painted weights and the offsets of shapes. While it is the
 * same, so are the answers of ovrig_scene_guide_lines, _exec_stack,
 * _pose_interpolators, _interpolator_poses, _pose_readers, _deformers,
 * _pickers, _limbs and _space_switches at one time.
 * ovrig_scene_wires_stamp is the same for ovrig_scene_guide_lines alone, and
 * stays what it is after edits and compiles that are nothing to a wire. Where
 * the lines last asked for vary over time it is another at every time, and
 * otherwise the same at all of them. */
OVRIG_API ovrig_status_t ovrig_scene_wires_stamp(ovrig_scene_t *scene,
                                                 uint64_t *out_stamp);
OVRIG_API ovrig_status_t ovrig_scene_layout_stamp(ovrig_scene_t *scene,
                                                  uint64_t *out_stamp);
/* How many times the rigs have been evaluated since the scene opened. A
 * question that must not make them (the list of a rig's movers, once it is
 * built) leaves it as it was; tests and timings ask. */
OVRIG_API ovrig_status_t ovrig_scene_evaluations(ovrig_scene_t *scene,
                                                 uint64_t *out_count);
/* Lends the rigs' evaluator to the calling thread (`lent` true), or takes
 * it back for whoever calls next (`lent` false). A scene is used by one
 * thread at a time, which its owner sees to; while it is lent, an
 * evaluation asked for by any other thread shows that the owner did not.
 * Such an evaluation is still made, counted, and said on stderr the first
 * time. `out_breaches`, if not null, receives how many there have been
 * since the scene opened: a test or the owner checks that it is zero. */
OVRIG_API ovrig_status_t ovrig_scene_lend(ovrig_scene_t *scene, bool lent,
                                          uint64_t *out_breaches);

/* Every visible control's wire lines, in stage order. *out_count as for
 * ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_guide_lines(ovrig_scene_t *scene,
                                                 ovrig_guide_line_t *out_lines,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* The points the lines index, three floats each, as the last call to
 * ovrig_scene_guide_lines read them. capacity and *out_count count points. */
OVRIG_API ovrig_status_t ovrig_scene_guide_points(ovrig_scene_t *scene,
                                                  float *out_xyz,
                                                  uint32_t capacity,
                                                  uint32_t *out_count);

typedef struct ovrig_touch_hit {
    ovrig_path_id_t mesh;   /* the touch mesh the ray met first */
    ovrig_path_id_t region; /* the region of the face it met, or
                               OVRIG_INVALID_PATH_ID off every region */
    double distance;        /* along the normalized direction */
} ovrig_touch_hit_t;

/* The nearest touch mesh face along a world ray, either side of the
 * surface. OVRIG_NOT_FOUND when the ray meets no touch mesh, or meets a
 * drawn mesh without touch regions first (a prop in front of the skin). */
OVRIG_API ovrig_status_t ovrig_scene_touch_cast(ovrig_scene_t *scene,
                                                const double origin[3],
                                                const double direction[3],
                                                ovrig_touch_hit_t *out_hit);

/* For tests: the meshes a ray is cast at, how many of them have their
 * search tree, and how many trees were made from nothing so far. Makes
 * none. */
OVRIG_API ovrig_status_t ovrig_scene_touch_trees(ovrig_scene_t *scene,
                                                 uint32_t *out_meshes,
                                                 uint32_t *out_ready,
                                                 uint64_t *out_built);

typedef struct ovrig_mesh_hit {
    ovrig_path_id_t mesh; /* the drawn mesh the ray met first */
    uint32_t face;        /* the face it met, in the mesh's own faces */
    uint32_t point;       /* the vertex of that face nearest the hit, in the
                             mesh's own points */
    uint32_t edge[2];     /* the edge of that face nearest the hit, as two of
                             the mesh's own points, the lower first */
    double position[3];   /* where it met the face, in world space */
    double distance;      /* along the normalized direction */
} ovrig_mesh_hit_t;

/* The nearest face along a world ray over every mesh the stage draws, as
 * the newest pose moved it, either side of the surface. Guide, proxy and
 * invisible meshes are not drawn. OVRIG_NOT_FOUND when the ray meets none.
 * Each mesh's hierarchy is refit once per pose, not per call. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_cast(ovrig_scene_t *scene,
                                               const double origin[3],
                                               const double direction[3],
                                               ovrig_mesh_hit_t *out_hit);

/* A region's faces in world space: each face's vertex count, then every
 * face's vertices in turn, three floats each. *out_faces and *out_points
 * are the totals, which may exceed the capacities. */
OVRIG_API ovrig_status_t ovrig_scene_touch_polygons(
    ovrig_scene_t *scene, ovrig_path_id_t region, uint32_t *out_counts,
    uint32_t face_capacity, uint32_t *out_faces, float *out_xyz,
    uint32_t point_capacity, uint32_t *out_points);

/* For each of count world points (xyz triples), whether a mesh the stage
 * draws lies between the eye and the point: out_hidden[i] is 1 when it
 * does. Touch meshes count, and so does every other visible mesh of the
 * default or render purpose. A point on the surface counts as seen. */
OVRIG_API ovrig_status_t ovrig_scene_touch_occluded(ovrig_scene_t *scene,
                                                    const double eye[3],
                                                    const double *xyz,
                                                    uint32_t count,
                                                    uint8_t *out_hidden);

/* One face of a region in world space: its centroid and unit normal. */
typedef struct ovrig_touch_face {
    float center[3];
    float normal[3];
} ovrig_touch_face_t;

/* A region's faces, in its rigExec:touch:faces order, for a marquee to test
 * which face the camera sees. OVRIG_NOT_FOUND for a prim that is not a
 * region. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_touch_faces(ovrig_scene_t *scene,
                                                 ovrig_path_id_t region,
                                                 ovrig_touch_face_t *out_faces,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* A region's border in world space: the edges only one of its faces uses,
 * six floats (two points) a segment. capacity and *out_count count
 * segments. OVRIG_NOT_FOUND for a prim that is not a region. */
OVRIG_API ovrig_status_t ovrig_scene_touch_outline(ovrig_scene_t *scene,
                                                   ovrig_path_id_t region,
                                                   float *out_points,
                                                   uint32_t capacity,
                                                   uint32_t *out_count);

/* ---- Animation layers -------------------------------------------------- */

/* A RigExecAnimLayer's blend (rigExec:blend). */
typedef enum ovrig_anim_blend {
    OVRIG_ANIM_BLEND_REPLACE = 0,
    OVRIG_ANIM_BLEND_COMBINE = 1,
} ovrig_anim_blend_t;

/* ovrig_anim_layer_t.flags */
enum {
    OVRIG_ANIM_LAYER_KEYED = 1u << 0,  /* rigExec:influence is keyed */
    OVRIG_ANIM_LAYER_ACTIVE = 1u << 1, /* the stack's active layer */
};

/* One RigExecAnimLayer. Layers are siblings under one stack prim beneath a
 * rig root; the first listed is the top of the stack. */
typedef struct ovrig_anim_layer {
    ovrig_path_id_t layer; /* the RigExecAnimLayer prim */
    ovrig_path_id_t stack; /* its parent */
    ovrig_path_id_t rig;   /* the RigExecRoot above it, or
                              OVRIG_INVALID_PATH_ID */
    double influence;      /* rigExec:influence at the scene time */
    float color[3];        /* rigExec:color */
    uint32_t blend;        /* ovrig_anim_blend_t */
    uint32_t movers;       /* child RigExecFloatMathMover prims */
    uint8_t mute;          /* rigExec:mute */
    uint8_t solo;          /* rigExec:solo */
    uint8_t lock;          /* rigExec:lock */
    uint8_t flags;         /* OVRIG_ANIM_LAYER_* */
} ovrig_anim_layer_t;

/* Every animation layer on the stage, stack by stack in stage order, each
 * stack top layer first. The active layer is the one the stack's
 * customData usdRigAnimLayers:active names, else its bottom layer.
 * *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_anim_layers(ovrig_scene_t *scene,
                                                 ovrig_anim_layer_t *out_layers,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* The name a prim shows: its displayName, else its name. The view lasts
 * until the next call. */
OVRIG_API ovrig_status_t ovrig_scene_display_name(ovrig_scene_t *scene,
                                                  ovrig_path_id_t prim,
                                                  ovrig_str_t *out_name);

/* A layer's RigExecFloatMathMover children, in child order: one per avar
 * the layer animates. OVRIG_NOT_FOUND for a prim that is not an animation
 * layer. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_anim_layer_movers(
    ovrig_scene_t *scene, ovrig_path_id_t layer, ovrig_path_id_t *out_movers,
    uint32_t capacity, uint32_t *out_count);

/* A stack edit. */
typedef enum ovrig_anim_layer_op {
    OVRIG_ANIM_LAYER_ADD = 0,       /* target: the rig root; text: a name, or
                                     empty for Layer<n> */
    OVRIG_ANIM_LAYER_REMOVE = 1,    /* target: the layer; never the last one */
    OVRIG_ANIM_LAYER_RAISE = 2,     /* target: the layer, one place up */
    OVRIG_ANIM_LAYER_LOWER = 3,     /* ... or down */
    OVRIG_ANIM_LAYER_ACTIVATE = 4,  /* target: the layer keys go to */
    OVRIG_ANIM_LAYER_BLEND = 5,     /* target: the layer; text: replace or
                                     combine */
    OVRIG_ANIM_LAYER_RENAME = 6,    /* target: the layer; text: the name it
                                     shows (its displayName; the prim and
                                     its path stay) */
    OVRIG_ANIM_LAYER_COLOR = 7,     /* target: the layer; text: #rrggbb */
    OVRIG_ANIM_LAYER_DUPLICATE = 8, /* target: the layer; the copy goes
                                       above it and is made active */
    OVRIG_ANIM_LAYER_MERGE_DOWN = 9 /* target: the layer, baked into the
                                       one below, which becomes a replace
                                       layer at full influence and active;
                                       refused for the bottom layer, a
                                       muted one of the two, or a locked
                                       lower one */
} ovrig_anim_layer_op_t;

/* Edits a rig's layer stack, in the edit target. The stack is the Scope
 * AnimLayers under the rig root, made by the first add: that layer
 * replaces, later ones combine and go above the active layer, and a new
 * layer becomes the active one. Removing the active layer makes the one
 * below it active. A blend change re-authors the operation of the layer's
 * movers.
 *
 * While a rig has layers, a keyed ovrig_edit_set_doubles on a control's
 * scalar avar goes to the active layer (the only layer, when there is
 * one): the layer's mover for the avar is made if need be and keyed with
 * the value that makes the stack show the number given. The commit fails
 * with OVRIG_INVALID_ARGUMENT when no value can: the layer is locked,
 * muted, silenced by a solo or at no influence, or a full-influence
 * replace layer above animates the avar. ovrig_scene_attribute_value on
 * such an avar is the stack's mix, and an override on it holds the avar's
 * movers at no weight, so a drag shows the value it sets. */
OVRIG_API ovrig_status_t ovrig_edit_anim_layer(ovrig_edit_t *edit,
                                               ovrig_path_id_t target,
                                               ovrig_anim_layer_op_t op,
                                               ovrig_str_t text);

/* ---- Pose interpolators ------------------------------------------------ */

/* ovrig_pose_interpolator_t.flags and ovrig_pose_t.flags */
enum {
    OVRIG_POSE_ENABLED = 1u << 0, /* inputs:enabled */
    OVRIG_POSE_NEUTRAL = 1u << 1, /* the pose named neutral: the rest pose,
                                     which weighs 1 when nothing else does */
};

/* A RigExecPose's rigExec:poseType, numbered as the schema numbers it. */
typedef enum ovrig_pose_type {
    OVRIG_POSE_WHOLE = 0,
    OVRIG_POSE_SWING = 1,
    OVRIG_POSE_TWIST = 2,
} ovrig_pose_type_t;

/* One RigExecPoseInterpolator: a driver joint's pose set. */
typedef struct ovrig_pose_interpolator {
    ovrig_path_id_t interpolator; /* the RigExecPoseInterpolator prim */
    ovrig_path_id_t rig;          /* the RigExecRoot above it, or
                                     OVRIG_INVALID_PATH_ID */
    ovrig_path_id_t driver;       /* its first rigExec:driver target, or
                                     OVRIG_INVALID_PATH_ID */
    uint32_t poses;               /* child RigExecPose prims */
    uint32_t flags;               /* OVRIG_POSE_ENABLED */
} ovrig_pose_interpolator_t;

/* One RigExecPose of an interpolator. Its live weight is the evaluated
 * outputs:weight: read it with ovrig_scene_published_values. */
typedef struct ovrig_pose {
    ovrig_path_id_t pose;   /* the RigExecPose prim */
    ovrig_path_id_t weight; /* its outputs:weight property */
    ovrig_path_id_t target; /* the RigExecBlendInput whose inputs:weight
                               connects to that weight, or
                               OVRIG_INVALID_PATH_ID */
    uint32_t pose_type;     /* ovrig_pose_type_t */
    uint32_t flags;         /* OVRIG_POSE_* */
} ovrig_pose_t;

/* Every pose interpolator on the stage, by prim name and then path.
 * Toggle one, or one pose, by authoring its inputs:enabled.
 * *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_pose_interpolators(
    ovrig_scene_t *scene, ovrig_pose_interpolator_t *out_interpolators,
    uint32_t capacity, uint32_t *out_count);

/* An interpolator's poses, the neutral first and the rest by name.
 * OVRIG_NOT_FOUND for a prim that is not a pose interpolator.
 * *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_interpolator_poses(
    ovrig_scene_t *scene, ovrig_path_id_t interpolator, ovrig_pose_t *out_poses,
    uint32_t capacity, uint32_t *out_count);

/* Where one pose sits, for drawing its pose reader. axis and side are unit
 * vectors in the frame of `frame`, the driver's namespace parent: axis is
 * the interpolator's rigExec:twistAxis and side a vector perpendicular to
 * it, each carried from the driver's own frame by the pose's local rotation
 * (rest:space's rotation, then rigExec:rotation from rest, as RigExec
 * measures the driver). The angle about axis from one pose's side to
 * another's is the twist between them. */
typedef struct ovrig_pose_reader {
    ovrig_path_id_t pose;  /* the RigExecPose prim */
    ovrig_path_id_t frame; /* the driver's parent prim, or
                              OVRIG_INVALID_PATH_ID for world */
    float axis[3];
    float side[3];
    float local_axis[3]; /* the twist axis in the driver's own frame: the
                            driver's world rotation carries it to where the
                            driver points now */
    float radius;        /* rigExec:rotationRadius, radians */
    float falloff;       /* rigExec:falloff */
    uint32_t pose_type;  /* ovrig_pose_type_t */
    uint32_t flags;      /* OVRIG_POSE_* */
} ovrig_pose_reader_t;

/* An interpolator's pose readers, in ovrig_scene_interpolator_poses'
 * order. An interpolator with no driver lists none. OVRIG_NOT_FOUND for a
 * prim that is not a pose interpolator.
 * *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_pose_readers(
    ovrig_scene_t *scene, ovrig_path_id_t interpolator,
    ovrig_pose_reader_t *out_readers, uint32_t capacity, uint32_t *out_count);

/* ---- Rigs, movers and spaces ------------------------------------------- */

typedef enum ovrig_rig_role {
    OVRIG_ROLE_CONTROL = 0,
    OVRIG_ROLE_JOINT = 1,
    OVRIG_ROLE_SOLVER = 2,
    OVRIG_ROLE_CONSTRAINT = 3,
    OVRIG_ROLE_MOVER = 4,
    OVRIG_ROLE_WEIGHTS = 5,
    OVRIG_ROLE_OTHER = 6
} ovrig_rig_role_t;

typedef struct ovrig_mover_info {
    ovrig_path_id_t prim;
    ovrig_path_id_t rig_root;
    ovrig_rig_role_t role;
    /* The rigExec space the mover authors in: the prim whose frame its
     * inputs and outputs are expressed in, from the compiled rig. The Rig
     * workspaces index off this. */
    ovrig_path_id_t space;
    uint32_t order; /* position in its compiled stack */
} ovrig_mover_info_t;

OVRIG_API ovrig_status_t ovrig_scene_rig_count(ovrig_scene_t *scene,
                                               uint32_t *out_count);
OVRIG_API ovrig_status_t ovrig_scene_rig_root(ovrig_scene_t *scene,
                                              uint32_t index,
                                              ovrig_path_id_t *out_root);
OVRIG_API ovrig_status_t ovrig_scene_mover_count(ovrig_scene_t *scene,
                                                 ovrig_path_id_t rig_root,
                                                 uint32_t *out_count);
OVRIG_API ovrig_status_t ovrig_scene_mover_info(ovrig_scene_t *scene,
                                                ovrig_path_id_t rig_root,
                                                uint32_t index,
                                                ovrig_mover_info_t *out_info);

/* What a rig's execution stack holds. */
typedef enum ovrig_exec_kind {
    OVRIG_EXEC_MOVER = 0,      /* a compiled mover, in its stack slot */
    OVRIG_EXEC_CONSTRAINT = 1, /* a compiled constraint operator */
    OVRIG_EXEC_SOLVER = 2,     /* a solver: scheduled by dependency */
    OVRIG_EXEC_SKIPPED = 3     /* set aside by the last compile */
} ovrig_exec_kind_t;

/* ovrig_exec_op_t.flags */
#define OVRIG_EXEC_ENABLED 0x1u /* inputs:enabled, true when unauthored */

/* One entry of a rig's execution stack. */
typedef struct ovrig_exec_op {
    ovrig_path_id_t prim;
    ovrig_str_t type;      /* the schema type, e.g. "RigExecAimConstraint" */
    ovrig_str_t reason;    /* why the compile set it aside; empty otherwise */
    uint32_t kind;         /* ovrig_exec_kind_t */
    int32_t ordinal;       /* stack slot; -1 for solvers and skipped */
    uint32_t target_count; /* what it writes, ovrig_scene_exec_targets */
    uint32_t flags;        /* OVRIG_EXEC_* */
} ovrig_exec_op_t;

/* A rig's execution stack as the last compile left it: the compiled movers
 * and constraints in execution order, then the solvers by path with the
 * joints they declare as outputs (rigExec:joints), then the operations the
 * compile set aside with its reason, by path. Strings stay valid until the
 * next call into the scene. OVRIG_NOT_FOUND for a prim that is not a rig
 * root. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_exec_stack(ovrig_scene_t *scene,
                                                ovrig_path_id_t rig_root,
                                                ovrig_exec_op_t *out_ops,
                                                uint32_t capacity,
                                                uint32_t *out_count);
/* What entry `index` of ovrig_scene_exec_stack writes: a mover's targets
 * (properties where the compile canonicalised them, such as a mesh's
 * points), a solver's joints. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_exec_targets(
    ovrig_scene_t *scene, ovrig_path_id_t rig_root, uint32_t index,
    ovrig_path_id_t *out_targets, uint32_t capacity, uint32_t *out_count);

/* ---- Profiling --------------------------------------------------------- */

/* What a measurement of one rig found. Times are wall milliseconds. */
typedef struct ovrig_profile_summary {
    uint32_t samples;       /* evaluations timed in each workload */
    uint32_t op_count;      /* operations in the compiled program */
    uint32_t longest_path;  /* longest dependency chain, in operations */
    uint32_t cluster_count; /* operation clusters the compile formed */
    uint32_t thread_count;  /* threads that recorded a profiled scope */
    uint32_t scope_count;   /* rows of ovrig_scene_profile_scopes */
    uint32_t op_row_count;  /* rows of ovrig_scene_profile_ops */
    uint32_t reserved;
    /* The shown frame evaluated again with nothing changed. */
    double replay_best_ms, replay_median_ms, replay_worst_ms;
    /* Frames spread across the stage's time range, in order. */
    double scrub_best_ms, scrub_median_ms, scrub_worst_ms;
} ovrig_profile_summary_t;

/* One profiler scope's cost across a measurement. */
typedef struct ovrig_profile_scope {
    ovrig_str_t name;     /* e.g. "Evaluate.Run" */
    ovrig_str_t category; /* e.g. "evaluate", "baked" */
    uint64_t count;       /* times it was recorded */
    double total_ms;
    double max_ms;
} ovrig_profile_scope_t;

/* One operation of the compiled program, timed in the runs that executed
 * it. */
typedef struct ovrig_profile_op {
    ovrig_path_id_t prim; /* the prim its label names; 0 when it names none */
    ovrig_str_t label;    /* the program's own label for the step */
    ovrig_str_t domain;   /* the step's domain, e.g. "geometry" */
    uint32_t runs;        /* timed runs that executed it */
    uint32_t reserved;
    double mean_ms;
    double max_ms;
} ovrig_profile_op_t;

/* Times a rig: `samples` evaluations of the shown frame with nothing
 * changed, then `samples` frames spread across the stage's time range, with
 * profiling and operation timing on for both and restored after. The shown
 * frame is evaluated again on the next ovrig_scene_acquire_pose. Nothing is
 * authored. The rows stay readable until the next measurement of this rig.
 * `samples` 0 means 30; at most 500. OVRIG_NOT_FOUND for a prim that is
 * not a rig root. */
OVRIG_API ovrig_status_t
ovrig_scene_profile(ovrig_scene_t *scene, ovrig_path_id_t rig_root,
                    uint32_t samples, ovrig_profile_summary_t *out_summary);
/* The last measurement's scopes, costliest first. *out_count as for
 * ovrig_scene_controls; 0 before the first measurement. */
OVRIG_API ovrig_status_t ovrig_scene_profile_scopes(
    ovrig_scene_t *scene, ovrig_path_id_t rig_root,
    ovrig_profile_scope_t *out_scopes, uint32_t capacity, uint32_t *out_count);
/* The last measurement's operations, slowest mean first. *out_count as for
 * ovrig_scene_controls; 0 before the first measurement. */
OVRIG_API ovrig_status_t ovrig_scene_profile_ops(ovrig_scene_t *scene,
                                                 ovrig_path_id_t rig_root,
                                                 ovrig_profile_op_t *out_ops,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);
/* Writes the last measurement as a Chrome trace (Perfetto opens it).
 * OVRIG_ERROR with a message when the file cannot be written. */
OVRIG_API ovrig_status_t ovrig_scene_profile_write_trace(
    ovrig_scene_t *scene, ovrig_path_id_t rig_root, ovrig_str_t path);

/* ---- Authoring --------------------------------------------------------- */

/* The root layer's sublayer tree, strongest first, depth first. Muted
 * layers stay in it, read on their own, so their children show what
 * unmuting brings back; a layer index counts every entry, so muting never
 * moves one. Strings stay valid until the next call into the scene. */
typedef struct ovrig_layer_info {
    ovrig_str_t identifier; /* what the stage mutes by */
    ovrig_str_t name;       /* its file name */
    uint32_t parent;        /* the sublayering entry; UINT32_MAX for root */
    uint32_t depth;         /* 0 for the root layer */
    bool muted;             /* its own state */
    bool hidden;            /* off because an ancestor is muted */
    bool missing;           /* could not be opened */
    bool dirty;             /* has unsaved edits */
    bool edit_target;       /* edits go here */
} ovrig_layer_info_t;

OVRIG_API ovrig_status_t ovrig_scene_layers(ovrig_scene_t *scene,
                                            ovrig_layer_info_t *out_layers,
                                            uint32_t capacity,
                                            uint32_t *out_count);
/* The tree's size and one entry's identifier, by the same index. */
OVRIG_API ovrig_status_t ovrig_scene_layer_count(ovrig_scene_t *scene,
                                                 uint32_t *out_count);
OVRIG_API ovrig_status_t ovrig_scene_layer_identifier(
    ovrig_scene_t *scene, uint32_t index, ovrig_str_t *out_identifier);
/* Edits go to a layer of the tree; OVRIG_INVALID_ARGUMENT for one that is
 * muted, under a muted layer or missing. */
OVRIG_API ovrig_status_t ovrig_scene_set_edit_target(ovrig_scene_t *scene,
                                                     uint32_t layer_index);
/* Mutes or unmutes a layer of the tree, which turns off everything it
 * sublayers. Session state, not an edit: no layer is written and it is not
 * an undo step. The muted layers stay open, so unsaved edits survive, and
 * an edit target muting turns off moves to the root layer. The root layer
 * stays on (OVRIG_INVALID_ARGUMENT). */
OVRIG_API ovrig_status_t ovrig_scene_set_layer_muted(ovrig_scene_t *scene,
                                                     uint32_t layer_index,
                                                     bool muted);

/* ---- Files ------------------------------------------------------------- */

/* A layer the stage uses that is a file. Strings stay valid until the next
 * call into the scene. */
typedef struct ovrig_file_layer {
    ovrig_str_t path; /* the file it saves to, with '/' separators */
    ovrig_str_t name; /* its file name */
    bool dirty;       /* has unsaved edits */
    bool root;        /* the stage's root layer */
    bool writable;    /* a save can write it */
} ovrig_file_layer_t;

/* Every file the stage uses, sublayers and referenced layers alike: the
 * root layer first, then its layer stack, then the rest by path. The
 * session layer and anonymous layers are left out. */
OVRIG_API ovrig_status_t ovrig_scene_file_layers(ovrig_scene_t *scene,
                                                 ovrig_file_layer_t *out_layers,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);
/* Saves those of `paths` (as ovrig_scene_file_layers spells them) that have
 * unsaved edits, each to its own file. Not an edit and not an undo step.
 * OVRIG_ERROR when one cannot be written or is not a layer of the stage;
 * the layers before it stay saved. */
OVRIG_API ovrig_status_t ovrig_scene_save_layers(ovrig_scene_t *scene,
                                                 const ovrig_str_t *paths,
                                                 uint32_t count);
/* Puts every layer with unsaved edits back to what is in its file, in every
 * stage that uses it: layers are shared, so a stage opened while another
 * has edits in one of them has the edits too. Reads all the files first;
 * OVRIG_ERROR when one cannot be, with nothing changed. With `check` it
 * only reads them. Not an edit and not an undo step. */
OVRIG_API ovrig_status_t ovrig_scene_revert_layers(ovrig_scene_t *scene,
                                                   bool check);

/* The asset paths the root layer authors: sublayers, references, payloads
 * and asset values, on every spec. */
typedef struct ovrig_root_assets {
    uint32_t relative;   /* anchored at the root layer's own place */
    uint32_t unresolved; /* naming nothing the resolver finds */
} ovrig_root_assets_t;

OVRIG_API ovrig_status_t
ovrig_scene_root_assets(ovrig_scene_t *scene, ovrig_root_assets_t *out_assets);
/* Writes a copy of the root layer, unsaved edits included, to the file
 * `to`, with its relative asset paths written again so they name the same
 * files from a layer kept at `anchor`. With an empty anchor the copy is for
 * a place no local path reaches: a layer with relative asset paths is then
 * refused (OVRIG_ERROR), since they would name nothing there. The stage is
 * left as it was. */
OVRIG_API ovrig_status_t ovrig_scene_export_root(ovrig_scene_t *scene,
                                                 ovrig_str_t to,
                                                 ovrig_str_t anchor);
/* Save as: makes the file `path` the root layer's and saves it there. In
 * another directory its relative asset paths are first written again so
 * they name the same files; the sublayers and referenced files stay where
 * they are. The stage, the edit target and the undo steps carry on, and
 * the file it was opened from is left as last saved. OVRIG_ERROR for
 * another file type than the layer's, or a file open as another layer.
 * Not an undo step. */
OVRIG_API ovrig_status_t ovrig_scene_adopt_root(ovrig_scene_t *scene,
                                                ovrig_str_t path);

/* ---- Live sessions ----------------------------------------------------- */

/* A live session's layer in this stage. The layer is a sublayer of the
 * session layer, strongest, and the edit target: every edit goes to it and
 * so to the other participants, and theirs arrive in it. No file of the
 * stage ever names it. Keys and curves travel when the session's ovlive
 * client encodes a spline (ovrig_live_info_t::carries_curves, asked of the
 * client at the join); with a client that does not, an edit that would put
 * a spline in the layer fails at ovrig_edit_commit with OVRIG_ERROR and
 * changes nothing. So does any edit the client refuses to send. */
typedef struct ovrig_live_join {
    /* The layer's address in the session (ovrig_live_state_t::layer_uri).
     * Ignored for a stand-in. */
    ovrig_str_t layer_uri;
    /* Start the layer, empty; false opens the one the session has. Creating
     * replaces a layer another participant created meanwhile. */
    bool create;
    /* A local layer in a live layer's place, with no service: what tests
     * join. ovrig_scene_live_inject plays the other participants. */
    bool stand_in;
    /* A stand-in for a session whose client cannot carry a spline. */
    bool stand_in_without_curves;
    uint32_t timeout_ms; /* how long the open may wait; 0: 30 s */
} ovrig_live_join_t;

typedef struct ovrig_live_info {
    bool joined;
    bool stand_in;
    bool carries_curves;    /* keys and curve edits travel; false: refused */
    ovrig_str_t identifier; /* the live layer's; until the next call */
    uint32_t pending_jobs;  /* queued for ovrig_scene_pump_live */
} ovrig_live_info_t;

/* Whether this library can join a real session (built with ovlive). A
 * stand-in joins either way. ovlive's USD plugin is registered by the first
 * ovrig_scene_open of the process, from $OVRIG_OVLIVE_ROOT/resources or
 * else the package the library was built against: USD lists its resolvers
 * and file formats once, so a later registration would not be seen. */
OVRIG_API bool ovrig_scene_live_supported(void);
/* Joins: opens or creates the layer, composes it and makes it the edit
 * target. Waits for the service, so call it where a wait is allowed. Not an
 * undo step. OVRIG_ERROR when already joined, OVRIG_UNAVAILABLE without
 * ovlive or when the service does not answer, OVRIG_NOT_FOUND when the
 * session has no such layer. The stage is as it was after a failure. */
OVRIG_API ovrig_status_t ovrig_scene_join_live(ovrig_scene_t *scene,
                                               const ovrig_live_join_t *join);
/* Leaves: the edit target returns to the layer it was, the live layer goes
 * and with it every opinion only the session held. The undo steps are
 * dropped, since they name a layer that is gone. OK when not joined. */
OVRIG_API ovrig_status_t ovrig_scene_leave_live(ovrig_scene_t *scene);
/* Runs what the session queued for the stage: other participants' edits
 * and the sending of local ones. Call once a frame from the thread that
 * owns the scene, outside any other scene call; that thread is then the
 * one whose edits the session takes. A thread handed the scene calls this
 * before it edits. Does nothing when not joined. */
OVRIG_API ovrig_status_t ovrig_scene_pump_live(ovrig_scene_t *scene,
                                               uint32_t *out_jobs_run);
OVRIG_API ovrig_status_t ovrig_scene_live_info(ovrig_scene_t *scene,
                                               ovrig_live_info_t *out_info);
/* Stand-in only: queues `usda` as an edit from another participant. The
 * next ovrig_scene_pump_live lays its opinions over the live layer's.
 * OVRIG_UNAVAILABLE in a real session. */
OVRIG_API ovrig_status_t ovrig_scene_live_inject(ovrig_scene_t *scene,
                                                 ovrig_str_t usda);

/* What one layer says about a prim, as the prim's spec stack holds it. */
typedef enum ovrig_opinion_kind {
    OVRIG_OPINION_METADATA = 0,    /* a field of the prim spec: specifier,
                                      typeName, kind, active, references... */
    OVRIG_OPINION_ATTRIBUTE = 1,   /* an attribute's default and time samples */
    OVRIG_OPINION_CONNECTION = 2,  /* an attribute's connections */
    OVRIG_OPINION_RELATIONSHIP = 3 /* a relationship's targets */
} ovrig_opinion_kind_t;

typedef struct ovrig_opinion {
    uint32_t layer;         /* index into ovrig_scene_layers; UINT32_MAX for a
                               layer outside the root's tree: the session
                               layer, or one reached by a reference */
    ovrig_str_t layer_name; /* its file name, or "session" */
    ovrig_opinion_kind_t kind;
    ovrig_str_t key;   /* the field or property name */
    ovrig_str_t value; /* one line, clipped: the default, the targets,
                               the field's value */
    uint32_t samples;  /* an attribute's time samples in this layer */
    bool winning;      /* the strongest opinion of its kind and key */
} ovrig_opinion_t;

/* Every opinion a prim has, strongest layer first, in the order a layer
 * holds them: its metadata, then its properties. An attribute spec that
 * only declares the attribute is not an opinion and is left out. A list op
 * that is not explicit (prepend references) adds to the weaker ones rather
 * than overriding them, so it wins alongside them; an over is no specifier
 * opinion. Strings stay valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_opinions(ovrig_scene_t *scene,
                                              ovrig_path_id_t prim,
                                              ovrig_opinion_t *out_opinions,
                                              uint32_t capacity,
                                              uint32_t *out_count);

/* How a layer reaches a prim. */
typedef enum ovrig_stack_arc {
    OVRIG_STACK_LOCAL = 0, /* the root layer stack: the session layer, the
                              root layer or one it sublayers */
    OVRIG_STACK_REFERENCE = 1,
    OVRIG_STACK_PAYLOAD = 2,
    OVRIG_STACK_INHERIT = 3,
    OVRIG_STACK_SPECIALIZE = 4,
    OVRIG_STACK_VARIANT = 5,
    OVRIG_STACK_RELOCATE = 6,
    OVRIG_STACK_FALLBACK = 7 /* no layer: the prim definition's fallback */
} ovrig_stack_arc_t;

/* One opinion of a prim's composition on one key. */
typedef struct ovrig_stack_opinion {
    ovrig_opinion_kind_t kind;
    ovrig_str_t key;              /* the field or property name */
    uint32_t layer;               /* as ovrig_opinion_t::layer */
    ovrig_str_t layer_name;       /* its file name, "session", or empty for a
                                     fallback */
    ovrig_str_t layer_identifier; /* for ovrig_scene_layer_text */
    ovrig_str_t spec_path;        /* the spec in that layer, for
                                     ovrig_scene_locate_spec */
    ovrig_stack_arc_t arc;
    ovrig_str_t introduced_at; /* the prim whose spec authors the arc; empty
                                  for a local opinion */
    ovrig_str_t introduced_in; /* the layer that spec is in, by name */
    ovrig_str_t value;         /* one line, clipped */
    uint32_t samples;          /* an attribute's time samples in this layer */
    bool spline;               /* it holds a spline */
    bool blocks;               /* a value block: nothing weaker is read */
    bool winning;              /* it is, or adds to, the resolved value */
    bool additive;             /* a list edit or a dictionary: it combines
                                  with weaker opinions */
    bool session;              /* in a session layer */
    bool root_layer;           /* in the stage's root layer */
    bool edit_target;          /* its layer is where edits go */
    bool editable;             /* its layer is one of the tree that is on:
                                  ovrig_edit_clear_opinion and
                                  ovrig_scene_set_edit_target apply */
    ovrig_str_t reason;        /* why it loses; empty when it wins */
} ovrig_stack_opinion_t;

/* Every opinion the prim's composition holds: its metadata by field, then
 * its properties by name, each key's opinions together and strongest first,
 * across the root layer stack and every reference, payload, inherit,
 * specialize and variant, in the order of the prim index's nodes, which is
 * the order values resolve in. An attribute's value opinions (a default,
 * samples or a spline) end in its schema fallback when it has one; the
 * fallback wins when nothing is authored or a value block is strongest. A
 * list edit that is not explicit, and a dictionary, add to the weaker
 * opinions and win with them. Strings stay valid until the next call into
 * the scene. */
OVRIG_API ovrig_status_t
ovrig_scene_opinion_stacks(ovrig_scene_t *scene, ovrig_path_id_t prim,
                           ovrig_stack_opinion_t *out_opinions,
                           uint32_t capacity, uint32_t *out_count);

/* ---- Layers as text ---------------------------------------------------- */

/* A layer the stage uses, as a text editor lists it. */
typedef struct ovrig_text_layer {
    ovrig_str_t identifier;
    ovrig_str_t name; /* its file name, or "session" */
    uint32_t layer;   /* as ovrig_opinion_t::layer */
    bool writable;    /* ovrig_scene_apply_layer_text may change it: it can
                          be edited and, when it is a file, saved */
    bool session;     /* a session layer */
    bool anonymous;   /* no file */
    bool local;       /* in the root layer stack */
    bool edit_target;
    bool dirty;        /* has unsaved edits */
    uint64_t revision; /* goes up whenever the layer's content changes */
} ovrig_text_layer_t;

/* The root layer stack, session layers first, in strength order, then the
 * layers arcs reach, by name. Strings stay valid until the next call. */
OVRIG_API ovrig_status_t ovrig_scene_text_layers(ovrig_scene_t *scene,
                                                 ovrig_text_layer_t *out_layers,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* A layer's content as usda text (SdfLayer::ExportToString, whatever its
 * file format) and its revision as of that text. The text can be megabytes:
 * call it away from a frame. It stays valid until the next call to this
 * function. */
OVRIG_API ovrig_status_t ovrig_scene_layer_text(ovrig_scene_t *scene,
                                                ovrig_str_t identifier,
                                                ovrig_str_t *out_text,
                                                uint64_t *out_revision);

/* The composed stage flattened into one layer, as usda text: references,
 * payloads, sublayers and the selected variants folded in, asset paths
 * anchored, deactivated prims left out. For a renderer that reads its own
 * copy of the stage with a USD of its own, which cannot see the edits this
 * stage holds in memory. It can be megabytes and takes as long as composing
 * the stage again. It stays valid until the next call to this function. */
OVRIG_API ovrig_status_t ovrig_scene_flattened_text(ovrig_scene_t *scene,
                                                    ovrig_str_t *out_text);

/* Where a spec starts in the text ovrig_scene_layer_text last returned,
 * which must have been for this layer: the line and the byte column, both
 * from 1. A prim is at its specifier, a property at the first statement
 * that names it, a variant at its name. The place is read from that very
 * text, by its structure, so it is exact for it. OVRIG_NOT_FOUND when the
 * last text was another layer's or holds no such spec. */
OVRIG_API ovrig_status_t ovrig_scene_locate_spec(ovrig_scene_t *scene,
                                                 ovrig_str_t identifier,
                                                 ovrig_str_t spec_path,
                                                 uint32_t *out_line,
                                                 uint32_t *out_column);

typedef struct ovrig_text_result {
    uint32_t changed; /* specs the edit touched */
    uint32_t line;    /* a parse error's place, from 1; 0 when the parser
                            gave none */
    uint32_t column;
    ovrig_str_t message; /* the parse error; valid until the next call */
} ovrig_text_result_t;

/* Makes a layer's content that of `text`, as one undo step named `label`.
 * The text is parsed into a layer of its own and compared with the live one
 * spec by spec; only the fields and specs that differ are written, in one
 * change block, so everything else keeps its identity and the stage sees a
 * small change. Text equal in content changes nothing and adds no undo
 * step. A change inside a variant replaces the prim that owns the variant
 * set. Text that does not parse changes nothing: OVRIG_INVALID_ARGUMENT,
 * with the place and the message in *out_result. OVRIG_NOT_FOUND for a
 * layer the stage does not use, OVRIG_ERROR for one that is not writable. */
OVRIG_API ovrig_status_t ovrig_scene_apply_layer_text(
    ovrig_scene_t *scene, ovrig_str_t identifier, ovrig_str_t text,
    ovrig_str_t label, ovrig_text_result_t *out_result);

/* ---- Prims and properties ---------------------------------------------- */

/* A prim, as an outliner row or a graph node shows it. */
typedef struct ovrig_prim_info {
    ovrig_path_id_t path;
    ovrig_str_t name;
    ovrig_str_t type_name; /* empty for an untyped prim */
    ovrig_str_t kind;      /* the model kind; empty with none */
    uint32_t child_count;
    bool active;
    bool defined; /* not an over or a class */
    bool instance;
    bool arcs; /* carries references, payloads, inherits, specializes or
                      variant sets */
    bool rig;  /* a rig root the evaluator compiles, or the prim that
                  holds one: a character */
} ovrig_prim_info_t;

/* A prim's children in namespace order, or the stage's root prims for
 * OVRIG_INVALID_PATH_ID. Inactive prims and overs are listed; classes are
 * not. Strings stay valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_prim_children(ovrig_scene_t *scene,
                                                   ovrig_path_id_t parent,
                                                   ovrig_prim_info_t *out_prims,
                                                   uint32_t capacity,
                                                   uint32_t *out_count);
/* One prim; OVRIG_NOT_FOUND with none at the path. */
OVRIG_API ovrig_status_t ovrig_scene_prim_info(ovrig_scene_t *scene,
                                               ovrig_path_id_t prim,
                                               ovrig_prim_info_t *out_prim);

typedef enum ovrig_value_source {
    OVRIG_VALUE_NONE = 0,
    OVRIG_VALUE_FALLBACK = 1,
    OVRIG_VALUE_DEFAULT = 2,
    OVRIG_VALUE_SAMPLES = 3,
    OVRIG_VALUE_SPLINE = 4,
    OVRIG_VALUE_CLIPS = 5
} ovrig_value_source_t;

typedef struct ovrig_property_info {
    ovrig_path_id_t path;
    ovrig_str_t name;      /* namespaces included */
    ovrig_str_t type_name; /* an attribute's value type; "rel" */
    ovrig_str_t value;     /* one line, clipped, at the scene's time */
    ovrig_value_source_t source;
    bool relationship;
    bool custom;
    bool authored;
    uint32_t link_count; /* connections, or a relationship's targets */
    uint32_t components; /* numbers in a value ovrig_edit_set_doubles takes,
                            up to 4; else 0 */
} ovrig_property_info_t;

/* A prim's properties in the order USD lists them. Strings stay valid until
 * the next call into the scene. */
OVRIG_API ovrig_status_t
ovrig_scene_properties(ovrig_scene_t *scene, ovrig_path_id_t prim,
                       ovrig_property_info_t *out_properties, uint32_t capacity,
                       uint32_t *out_count);
/* An attribute's connections or a relationship's targets, in order. */
OVRIG_API ovrig_status_t ovrig_scene_property_links(ovrig_scene_t *scene,
                                                    ovrig_path_id_t property,
                                                    ovrig_path_id_t *out_paths,
                                                    uint32_t capacity,
                                                    uint32_t *out_count);
/* How an attribute's value at the scene's time is laid out, for an editor of
 * any type. A numeric value is `length` elements of `stride` numbers: a
 * matrix4d is one element of 16, a quaternion one of 4 with the real part
 * first, and an array has an element an entry. */
typedef struct ovrig_value_info {
    uint32_t stride; /* 0 for a type that holds no numbers */
    uint32_t length; /* elements, or entries of text; 0 with no value */
    bool array;
    bool has_low; /* the attribute's limits metadata, soft before hard */
    bool has_high;
    bool strict; /* RigExec refuses a value past them */
    double low;
    double high;
} ovrig_value_info_t;
OVRIG_API ovrig_status_t ovrig_scene_value_info(ovrig_scene_t *scene,
                                                ovrig_path_id_t attribute,
                                                ovrig_value_info_t *out_info);
/* The text of a string, token, asset or path expression at the scene's
 * time, or of each entry of an array of them; OVRIG_NOT_FOUND for any other
 * type and with no value. Strings stay valid until the next call into the
 * scene. */
OVRIG_API ovrig_status_t ovrig_scene_value_texts(ovrig_scene_t *scene,
                                                 ovrig_path_id_t attribute,
                                                 ovrig_str_t *out_texts,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);
/* What an attribute's text can be picked from: a token's allowed tokens, or
 * for an asset the files of its kind beside the one it names, at most 500,
 * spelled as the authored path is. None when anything goes. Strings stay
 * valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_value_choices(ovrig_scene_t *scene,
                                                   ovrig_path_id_t attribute,
                                                   ovrig_str_t *out_choices,
                                                   uint32_t capacity,
                                                   uint32_t *out_count);
/* An array of three-float elements (a mesh's points, normals) as authored at
 * the scene's time, xyz after xyz: `capacity` and *out_count are elements.
 * OVRIG_NOT_FOUND for an attribute that holds no such array. */
OVRIG_API ovrig_status_t ovrig_scene_value_triples(ovrig_scene_t *scene,
                                                   ovrig_path_id_t attribute,
                                                   float *out_xyz,
                                                   uint32_t capacity,
                                                   uint32_t *out_count);
/* A prim's local-to-world matrix at the scene's time, row-vector, with the
 * attributes in `held` reading their numbers there and not the stage's: where
 * a transform op would put the prim before anything is authored. */
OVRIG_API ovrig_status_t ovrig_scene_prim_world(
    ovrig_scene_t *scene, ovrig_path_id_t prim,
    const ovrig_value_override_t *held, uint32_t count, double *out_matrix);
/* The meshes the stage draws at the scene's time: of the default or render
 * purpose, and visible. ovrig_scene_mesh_points and
 * ovrig_scene_mesh_topology answer for each. */
OVRIG_API ovrig_status_t ovrig_scene_drawn_meshes(ovrig_scene_t *scene,
                                                  ovrig_path_id_t *out_meshes,
                                                  uint32_t capacity,
                                                  uint32_t *out_count);
/* What a prim's own transform places: the drawn prims (gprims, instancers and
 * lights) at and under it, in stage order, without those under a prim that
 * resets the transform stack. With their world matrices these are all a
 * renderer needs to follow a transform in hand. */
OVRIG_API ovrig_status_t ovrig_scene_placed_prims(ovrig_scene_t *scene,
                                                  ovrig_path_id_t prim,
                                                  ovrig_path_id_t *out_prims,
                                                  uint32_t capacity,
                                                  uint32_t *out_count);
/* The properties a prim's type and applied schemas declare, in the order
 * its definition lists them. */
OVRIG_API ovrig_status_t ovrig_scene_schema_properties(
    ovrig_scene_t *scene, ovrig_path_id_t prim, ovrig_path_id_t *out_paths,
    uint32_t capacity, uint32_t *out_count);
/* The concrete prim types a new prim can be given, by name. Strings stay
 * valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_prim_types(ovrig_scene_t *scene,
                                                ovrig_str_t *out_types,
                                                uint32_t capacity,
                                                uint32_t *out_count);

/* What an operator of a type supports, as bits of
 * ovrig_operator_type_t::capabilities. */
typedef enum ovrig_operator_capability {
    /* A menu may add one to a mesh: a family names it, and with only its
     * schema defaults the rig still evaluates. */
    OVRIG_OPERATOR_OFFERED = 1u << 0,
    /* It reads the mover envelope, so a weight object can be bound to it. */
    OVRIG_OPERATOR_TAKES_WEIGHT = 1u << 1,
    /* It adds blend shapes (rigExec:blendInputs). */
    OVRIG_OPERATOR_HAS_SHAPES = 1u << 2,
    /* Pose interpolators can drive its shapes. */
    OVRIG_OPERATOR_HAS_FIRING_POSES = 1u << 3,
    /* It carries per-joint weights (rigExec:jointWeights). */
    OVRIG_OPERATOR_HAS_JOINT_WEIGHTS = 1u << 4
} ovrig_operator_capability_t;

/* A registered point mover type. */
typedef struct ovrig_operator_type {
    ovrig_str_t type_name; /* the schema type, e.g. RigExecSmoothMover */
    ovrig_str_t name;      /* what a menu calls it, e.g. Smooth */
    ovrig_str_t family;    /* the group a menu lists it under; empty for a
                              type no menu offers */
    bool needs_wiring;     /* with only its defaults the compile sets it
                              aside, and says why on the exec stack, until
                              its inputs (a transform, influences, a cage)
                              are wired */
    uint32_t capabilities; /* ovrig_operator_capability_t bits */
} ovrig_operator_type_t;

/* Every registered point mover type, family by family, with what an
 * operator of it supports. One with OVRIG_OPERATOR_OFFERED can be given to
 * a mesh with nothing but its schema defaults
 * (ovrig_edit_add_operator): it either runs as it is or is set aside by
 * the compile, leaving the mesh as it was, until it is wired. Strings stay
 * valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_operator_types(
    ovrig_scene_t *scene, ovrig_operator_type_t *out_types, uint32_t capacity,
    uint32_t *out_count);

typedef enum ovrig_weight_kind_t {
    OVRIG_WEIGHT_STATIC = 0,  /* RigExecStaticWeight: authored values */
    OVRIG_WEIGHT_SPHERE = 1,  /* RigExecSphereWeight */
    OVRIG_WEIGHT_PLANE = 2,   /* RigExecPlaneWeight */
    OVRIG_WEIGHT_CURVE = 3,   /* RigExecCurveWeight */
    OVRIG_WEIGHT_DYNAMIC = 4, /* RigExecDynamicWeight */
    OVRIG_WEIGHT_COMBINE = 5, /* RigExecCombineWeight: folds its inputs */
    OVRIG_WEIGHT_OTHER = 6
} ovrig_weight_kind_t;

typedef enum ovrig_weight_flag_t {
    /* The prim takes opinions: it is not inside an instance. */
    OVRIG_WEIGHT_EDITABLE = 1u << 0,
    /* A placed volume: ovrig_scene_control_frame answers for it and it
     * has a falloff band. */
    OVRIG_WEIGHT_VOLUME = 1u << 1,
    /* Its strength and invert are plain values, not animated or wired. */
    OVRIG_WEIGHT_STRENGTH = 1u << 2,
    /* Its falloff band is plain values, not animated or wired. */
    OVRIG_WEIGHT_FALLOFF = 1u << 3,
    /* ovrig_scene_weight_field answers for this node on its own. */
    OVRIG_WEIGHT_FIELD = 1u << 4
} ovrig_weight_flag_t;

/* One weight object of a mover's composite. */
typedef struct ovrig_weight_node_t {
    ovrig_path_id_t prim;
    int32_t parent; /* its index in the list; -1 for the root */
    int32_t depth;  /* 0 for the root */
    ovrig_weight_kind_t kind;
    uint32_t flags; /* ovrig_weight_flag_t bits */
    ovrig_str_t type_name;
    /* A combine's rigExec:combineMode, a static weight's
     * rigExec:representation, a volume's rigExec:falloffProfile. */
    ovrig_str_t mode;
    ovrig_str_t display; /* guide:weightDisplay: tint, heatmap, bands */
    double strength;     /* inputs:strength; 1 where there is none */
    double invert;       /* inputs:invert; 0 where there is none */
    double falloff_min;  /* inputs:falloffMin: fully on within it */
    double falloff_max;  /* inputs:falloffMax: fully off beyond it */
    /* A sphere's inputs:scaleX, Y, Z; a plane's inputs:extentU, extentV
     * and its axis (0 x, 1 y, 2 z). */
    double shape[3];
    uint32_t value_count; /* a static weight's authored values */
    uint32_t reserved;
} ovrig_weight_node_t;

/* The composite a mover's rigExec:weightObject binds, the root first and
 * each combine's inputs after it in their order. Nothing when none is
 * bound. Values are read at the scene time. Strings stay valid until the
 * next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_weight_tree(ovrig_scene_t *scene,
                                                 ovrig_path_id_t mover,
                                                 ovrig_weight_node_t *out_nodes,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* One weight per point of the mover's mesh at the scene time.
 * OVRIG_INVALID_PATH_ID for `node` is the whole composite as the rig's
 * evaluation resolved it (all ones with none bound); a node with
 * OVRIG_WEIGHT_FIELD answers alone, a static weight from its authored
 * values. OVRIG_UNAVAILABLE for any other node. */
OVRIG_API ovrig_status_t ovrig_scene_weight_field(
    ovrig_scene_t *scene, ovrig_path_id_t mover, ovrig_path_id_t node,
    float *out_weights, uint32_t capacity, uint32_t *out_count);

/* What a brush of `radius` reaches on a posed mesh from `center`, a world
 * point on its face `face` (ovrig_mesh_hit_t's): each point's index and
 * its distance, measured along the surface as the newest pose moved it. A
 * point is joined to the others of each face it is on, and the distance is
 * the shortest path over those joins from the face's own corners, so
 * nothing is reached across a gap, in a part the mesh does not join to
 * the face, or on the far side of a thin part. `out_rim` takes the line at
 * the radius as world segments, six floats each. */
OVRIG_API ovrig_status_t ovrig_scene_points_along(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, uint32_t face,
    const double center[3], double radius, uint32_t *out_indices,
    float *out_distances, uint32_t capacity, uint32_t *out_count,
    float *out_rim, uint32_t rim_capacity, uint32_t *out_rim_count);

/* What lies within `radius` of the nearest of `count` points of a posed
 * mesh, `sources`: each point's index and its distance, the sources
 * themselves at none. With `along_surface` the distance is the shortest
 * path over the mesh's joins, as ovrig_scene_points_along measures it;
 * without, a straight line, whatever is between. */
OVRIG_API ovrig_status_t ovrig_scene_points_from(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, const uint32_t *sources,
    uint32_t count, double radius, bool along_surface, uint32_t *out_indices,
    float *out_distances, uint32_t capacity, uint32_t *out_count);

/* A drawn mesh's points in world space as the newest pose moved them,
 * three floats each. OVRIG_NOT_FOUND for a prim that is no posed mesh. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_points(ovrig_scene_t *scene,
                                                 ovrig_path_id_t mesh,
                                                 float *out_xyz,
                                                 uint32_t capacity,
                                                 uint32_t *out_count);

/* A mesh's faces: each face's vertex count, then every face's vertices in
 * turn as the mesh's own points. *out_faces and *out_indices are the
 * totals, which may exceed the capacities. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_topology(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, uint32_t *out_counts,
    uint32_t face_capacity, uint32_t *out_faces, uint32_t *out_indices,
    uint32_t index_capacity, uint32_t *out_index_count);

/* A selection of a mesh's faces, points or edges one ring larger, or with
 * `shrink` one smaller. `element` is an ovrig_subset_element_t; `indices`
 * holds `count` numbers: faces or points, or for edges pairs of points. A
 * point's ring is the points an edge from it; a face's, the faces that
 * share a point with it; an edge's, the edges that share a point with it.
 * Shrinking takes out what has something unselected in its ring. The
 * answer is in rising order, edges as pairs with the lower point first;
 * *out_count is how many numbers it holds, which may exceed the capacity.
 * OVRIG_NOT_FOUND for a prim that is no mesh. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_ring(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, uint32_t element, bool shrink,
    const int32_t *indices, uint32_t count, int32_t *out_indices,
    uint32_t capacity, uint32_t *out_count);

/* The image of each of a mesh's faces, points or edges in the mesh's plane
 * of symmetry across `axis` (0 x, 1 y, 2 z of the mesh's own space):
 * out_images takes `count` numbers in the order of `indices`, -1 for one
 * with no image (twice for an edge). A point's image is the point whose
 * rest position, the mesh's authored points, is nearest its own reflected,
 * within a thousandth of the points' extent; a face's is the face on its
 * corners' images, an edge's the edge between its ends'. The plane goes
 * through the origin of the mesh's space, or through the middle of its
 * extent when that pairs more points. *out_unmatched is how many of
 * `indices` have no image. The pairing is kept for a mesh until its
 * points or faces change. OVRIG_NOT_FOUND for a prim that is no mesh. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_mirror(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, uint32_t element, uint32_t axis,
    const int32_t *indices, uint32_t count, int32_t *out_images,
    uint32_t *out_unmatched);

/* A layer holding one copy of a mesh, `Heat/mesh`, with a colour a point
 * in primvars:displayColor, or a colour a face with `per_face`, and no
 * material, for a renderer to add beside the stage and draw a weight field
 * or a mesh's subsets with. `*out_points` is its point count and
 * `*out_colors` how many colours it takes. The text stays valid until the
 * next call. */
OVRIG_API ovrig_status_t ovrig_scene_heat_layer(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, bool per_face,
    ovrig_str_t *out_text, uint32_t *out_points, uint32_t *out_colors);

/* A skin mover's influences (rigExec:influences), in order. */
OVRIG_API ovrig_status_t ovrig_scene_skin_influences(ovrig_scene_t *scene,
                                                     ovrig_path_id_t mover,
                                                     ovrig_path_id_t *out_prims,
                                                     uint32_t capacity,
                                                     uint32_t *out_count);

/* Every influence at once, for ovrig_scene_skin_weights. */
#define OVRIG_SKIN_ALL_INFLUENCES 0xffffffffu

/* One weight per point of a skin mover's mesh: what influence `influence`
 * has on it, from rigExec:jointIndices and rigExec:jointWeights. With
 * OVRIG_SKIN_ALL_INFLUENCES, what all of them have together: a point whose
 * total is under one keeps that much of where it rests. */
OVRIG_API ovrig_status_t ovrig_scene_skin_weights(
    ovrig_scene_t *scene, ovrig_path_id_t mover, uint32_t influence,
    float *out_weights, uint32_t capacity, uint32_t *out_count);

/* How a skin mover's joint weights are laid out. */
typedef struct ovrig_skin_layout_t {
    uint32_t element_size;    /* rigExec:elementSize: slots a point */
    uint32_t point_count;     /* rows authored; 0 with no table */
    uint32_t influence_count; /* rigExec:influences */
    bool editable;            /* ovrig_edit_skin_weights can take it */
} ovrig_skin_layout_t;

OVRIG_API ovrig_status_t
ovrig_scene_skin_layout(ovrig_scene_t *scene, ovrig_path_id_t mover,
                        ovrig_skin_layout_t *out_layout);

typedef enum ovrig_weight_op_t {
    /* A new weight object of the kind `text` names (painted, sphere,
     * plane), beside `node`: bound to the mover when it has none, added to
     * the combine `node` is or is in, and otherwise folded with the
     * mover's weight under a new combine. It starts where it changes
     * nothing: a painted layer at the fold's identity, a volume around the
     * whole mesh. */
    OVRIG_WEIGHT_ADD = 0,
    /* Puts `node` under a new combine that takes its place. */
    OVRIG_WEIGHT_WRAP = 1,
    /* Gives a combine's inputs its place and removes it. The root can be
     * unwrapped only with one input. */
    OVRIG_WEIGHT_UNWRAP = 2,
    /* Takes `node` out of the composite, and a combine left with nothing
     * with it. */
    OVRIG_WEIGHT_REMOVE = 3,
    OVRIG_WEIGHT_SET_MODE = 4,     /* text: a combine's mode */
    OVRIG_WEIGHT_SET_STRENGTH = 5, /* values[0] */
    OVRIG_WEIGHT_SET_INVERT = 6,   /* values[0], 0 to 1 */
    OVRIG_WEIGHT_SET_FALLOFF = 7,  /* values[0], [1]: falloffMin, falloffMax */
    /* A static weight's values, one a point: it becomes dense. */
    OVRIG_WEIGHT_SET_VALUES = 8,
    /* A static weight's values as (index, weight) pairs and after them
     * the weight of every other point: it becomes sparse. */
    OVRIG_WEIGHT_SET_SPARSE = 9,
    /* Computes again where along its curve a wire (RigExecCurveMover) has
     * each point its weight reaches, from the mesh and the curve at rest.
     * Of the mover, without a node. */
    OVRIG_WEIGHT_BIND = 10
} ovrig_weight_op_t;

/* Queues an edit of a mover's weight composite. Every object it authors
 * weights the mover's own target, values are held to 0..1, and an edit the
 * rig could not evaluate after is refused at commit with the reason:
 * OVRIG_INVALID_ARGUMENT. One op is one change of the edit's undo step.
 * `node` is OVRIG_INVALID_PATH_ID for an add with nothing to stand
 * beside, and for a bind. */
OVRIG_API ovrig_status_t
ovrig_edit_weight(ovrig_edit_t *edit, ovrig_path_id_t mover,
                  ovrig_path_id_t node, ovrig_weight_op_t op, ovrig_str_t text,
                  const double *values, uint32_t count);

/* Queues an edit of a skin mover's joint weights: the weight influence
 * `influence` is to have on each of `count` points, held to 0..1. With
 * `normalise`, a point's other influences are scaled so its weights sum
 * to one, and where it has no other this one takes it whole. An influence
 * new to a point takes a slot of its row whose weight is zero. When some
 * point has none, rigExec:elementSize grows by one and every row is laid
 * out again, which the rig compiles anew. One op is one change of the
 * edit's undo step, and an edit the rig could not evaluate after is
 * refused at commit: OVRIG_INVALID_ARGUMENT. */
OVRIG_API ovrig_status_t
ovrig_edit_skin_weights(ovrig_edit_t *edit, ovrig_path_id_t mover,
                        uint32_t influence, const uint32_t *points,
                        const float *weights, uint32_t count, bool normalise);

/* What a UsdGeomSubset's indices count. */
typedef enum ovrig_subset_element_t {
    OVRIG_SUBSET_FACE = 0,
    OVRIG_SUBSET_POINT = 1,
    /* Two indices an edge: the points it joins, the lower first. */
    OVRIG_SUBSET_EDGE = 2,
    OVRIG_SUBSET_OTHER = 3 /* segment, tetrahedron: listed, not edited */
} ovrig_subset_element_t;

/* One UsdGeomSubset of a mesh. */
typedef struct ovrig_subset_t {
    ovrig_path_id_t prim;
    ovrig_str_t name;
    ovrig_subset_element_t element;
    ovrig_str_t family; /* familyName; empty for none */
    /* What the mesh says of the family: partition, nonOverlapping or
     * unrestricted. */
    ovrig_str_t family_type;
    /* Why the subset's family, or the subset alone with none, is not
     * valid (UsdGeomSubset::ValidateFamily), in plain words; empty when it
     * is. */
    ovrig_str_t problem;
    uint32_t index_count; /* entries of indices: two an edge */
    uint32_t reserved;
} ovrig_subset_t;

/* The active UsdGeomSubset children of a mesh, in their order. The
 * strings stay valid until the next call. */
OVRIG_API ovrig_status_t ovrig_scene_subsets(ovrig_scene_t *scene,
                                             ovrig_path_id_t mesh,
                                             ovrig_subset_t *out_subsets,
                                             uint32_t capacity,
                                             uint32_t *out_count);

/* A subset's indices at the scene time. */
OVRIG_API ovrig_status_t ovrig_scene_subset_indices(ovrig_scene_t *scene,
                                                    ovrig_path_id_t subset,
                                                    int32_t *out_indices,
                                                    uint32_t capacity,
                                                    uint32_t *out_count);

/* An input of a material that a picture gives. `file` is empty for one that
 * has none, and the strings stay valid until the next call that lists
 * materials. */
typedef struct ovrig_map_t {
    ovrig_str_t file; /* resolved; see ovrig_picture_read */
    ovrig_str_t st;   /* the mesh's coordinates; see ovrig_scene_mesh_st */
    /* 0 as the file says, 1 its numbers as they are, 2 as sRGB. */
    uint32_t space;
    uint32_t channel; /* 0 to 3 for one of r, g, b, a; 4 for rgb */
    /* Past the edges, across and up: 0 nothing (0 everywhere), 1 the edge, 2
     * the picture again, 3 again and mirrored. */
    uint32_t wrap[2];
    float scale[4]; /* a value is the picture's times this ... */
    float bias[4];  /* ... and this added */
    /* It is read at s*[0] + t*[1] + [2], s*[3] + t*[4] + [5]; t goes up. */
    float place[6];
} ovrig_map_t;

/* What a material bound to a mesh says of its look. */
typedef struct ovrig_material_t {
    ovrig_path_id_t prim;
    /* The attribute whose value the colour is, as it stands; invalid when it
     * is worked out from one or nothing names it. */
    ovrig_path_id_t colour_from;
    /* The same of the opacity. */
    ovrig_path_id_t opacity_from;
    float colour[3]; /* the base colour, linear Rec.709; see has_colour */
    float opacity;   /* 1 for a surface nothing is seen through */
    /* False when the material names no colour: the mesh's displayColor is
     * its colour then. */
    bool has_colour;
    bool varies; /* may be another at another time */
    /* An eye: a material that works an iris and a pupil out from their sizes
     * and names no colour. Half of their widths and heights, on an eyeball of
     * radius 1 that looks along +Z; a rig says where it is and what it does
     * to the sizes in the mesh's eyeProjector and eyeDials primvars. */
    bool is_eye;
    float iris[2];
    float pupil[2];
    /* An opacity under this is 0 and any other 1, when it is over 0; opacity
     * is so already, opacity_map is not. */
    float threshold;
    float roughness;
    float metallic;
    uint32_t reserved;
    /* Pictures over the values of the same name, which stand in for them. */
    ovrig_map_t colour_map;
    ovrig_map_t opacity_map;
    ovrig_map_t roughness_map;
    ovrig_map_t metallic_map;
} ovrig_material_t;

/* A face of a mesh that no material is bound to. */
#define OVRIG_NO_MATERIAL 0xffffffffu

/* The materials UsdShade computes for a mesh and its materialBind face
 * subsets at the scene's time (for previews, then for any purpose), and
 * which of them each face has. *out_faces is 0 when every face has the
 * first, or there is none. The totals may exceed the capacities. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_materials(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, ovrig_material_t *out_materials,
    uint32_t capacity, uint32_t *out_count, uint32_t *out_face_materials,
    uint32_t face_capacity, uint32_t *out_faces);

/* A mesh's texture coordinates by a primvar's name, two for each corner of
 * each face in turn, whatever they are authored for. *out_count is the
 * corners, 0 when it has none that fit. *out_varies may be NULL: whether they
 * may be others at another time. */
OVRIG_API ovrig_status_t ovrig_scene_mesh_st(ovrig_scene_t *scene,
                                             ovrig_path_id_t mesh,
                                             ovrig_str_t name, float *out_st,
                                             uint32_t capacity,
                                             uint32_t *out_count,
                                             bool *out_varies);

/* A picture, four bytes a texel (r, g, b, a) and row by row from the top. */
typedef struct ovrig_picture_t ovrig_picture_t;

/* Reads a picture by an ovrig_map_t's file and space. One of 8 bits a part is
 * made smaller when a side is longer than `most`. It needs no scene and takes as long as the file
 * does: call it on a thread that nothing waits for. */
OVRIG_API ovrig_status_t ovrig_picture_read(ovrig_str_t file, uint32_t space,
                                            uint32_t most,
                                            ovrig_picture_t **out_picture);
/* Its texels stay valid until it is freed. */
OVRIG_API ovrig_status_t ovrig_picture_texels(const ovrig_picture_t *picture,
                                              const uint8_t **out_texels,
                                              uint32_t *out_width,
                                              uint32_t *out_height,
                                              bool *out_srgb);
OVRIG_API void ovrig_picture_free(ovrig_picture_t *picture);

typedef enum ovrig_subset_op_t {
    /* A new subset named `name`; text: its element type (face, point,
     * edge); indices: what it starts with. */
    OVRIG_SUBSET_CREATE = 0,
    /* The subset's indices, replaced. They are authored sorted with none
     * twice, an edge's two points the lower first. */
    OVRIG_SUBSET_SET_INDICES = 1,
    /* text: the new name. The subset must be defined in the edit target
     * alone. */
    OVRIG_SUBSET_RENAME = 2,
    /* Removes the subset where the edit target alone defines it, and
     * deactivates it there otherwise. */
    OVRIG_SUBSET_DELETE = 3,
    OVRIG_SUBSET_SET_FAMILY = 4, /* text: the familyName; empty for none */
    /* `name` is a family's; text: partition, nonOverlapping or
     * unrestricted, authored on the mesh. */
    OVRIG_SUBSET_SET_FAMILY_TYPE = 5
} ovrig_subset_op_t;

/* Queues an edit of a mesh's UsdGeomSubsets, authored through
 * UsdGeomSubset in the edit target. One op is one change of the edit's
 * undo step. */
OVRIG_API ovrig_status_t
ovrig_edit_subset(ovrig_edit_t *edit, ovrig_path_id_t mesh, ovrig_str_t name,
                  ovrig_subset_op_t op, ovrig_str_t text,
                  const int32_t *indices, uint32_t count);

/* An edit is one undoable transaction. Nothing reaches the layer until
 * commit; cancel drops it. */
OVRIG_API ovrig_status_t ovrig_scene_begin_edit(ovrig_scene_t *scene,
                                                ovrig_str_t label,
                                                ovrig_edit_t **out_edit);
/* The numbers are written as the attribute's own type, whichever numeric one
 * it is (ovrig_value_info_t says how many it takes); a whole type rounds
 * each. */
OVRIG_API ovrig_status_t
ovrig_edit_set_doubles(ovrig_edit_t *edit, ovrig_path_id_t attribute,
                       double time, /* NaN: default value */
                       const double *values, uint32_t count);
OVRIG_API ovrig_status_t ovrig_edit_set_string(ovrig_edit_t *edit,
                                               ovrig_path_id_t attribute,
                                               ovrig_str_t value);
/* The text of a string, token, asset or path expression attribute, or with
 * an array type of every entry. */
OVRIG_API ovrig_status_t ovrig_edit_set_texts(ovrig_edit_t *edit,
                                              ovrig_path_id_t attribute,
                                              double time, /* NaN: default */
                                              const ovrig_str_t *values,
                                              uint32_t count);
/* Some elements of a numeric array, by index, the rest staying as they are:
 * `values` holds value_count / count numbers for each, element after
 * element. The undo step keeps those elements alone when the edit target
 * already holds the array, so a stroke over a large mesh costs what it
 * moved. */
OVRIG_API ovrig_status_t ovrig_edit_set_elements(ovrig_edit_t *edit,
                                                 ovrig_path_id_t attribute,
                                                 double time, /* NaN: default */
                                                 const uint32_t *elements,
                                                 uint32_t count,
                                                 const double *values,
                                                 uint32_t value_count);
OVRIG_API ovrig_status_t ovrig_edit_set_targets(
    ovrig_edit_t *edit, ovrig_path_id_t relationship_or_connection,
    const ovrig_path_id_t *targets, uint32_t count);
/* Removes the edit target's opinions on an attribute, its default, every
 * time sample and its spline, so it reads what weaker layers or its schema
 * say; or on a relationship, its targets. */
OVRIG_API ovrig_status_t ovrig_edit_clear(ovrig_edit_t *edit,
                                          ovrig_path_id_t attribute);
/* Removes one opinion, as ovrig_scene_opinions reports it, from a layer of
 * the tree, whatever the edit target: a metadata field, an attribute's
 * default and samples, its connections or a relationship's targets. The
 * layer must be on (OVRIG_INVALID_ARGUMENT otherwise); a layer with no such
 * opinion fails the commit with OVRIG_NOT_FOUND. */
OVRIG_API ovrig_status_t ovrig_edit_clear_opinion(ovrig_edit_t *edit,
                                                  uint32_t layer_index,
                                                  ovrig_path_id_t prim,
                                                  ovrig_opinion_kind_t kind,
                                                  ovrig_str_t key);
OVRIG_API ovrig_status_t ovrig_edit_define_prim(ovrig_edit_t *edit,
                                                ovrig_str_t path,
                                                ovrig_str_t type_name);
OVRIG_API ovrig_status_t ovrig_edit_remove_prim(ovrig_edit_t *edit,
                                                ovrig_path_id_t prim);
/* Removes the prim's spec, with everything under it, from the layer of the
 * tree at layer_index (as ovrig_scene_layers lists it), whatever the edit
 * target: the spec the prim's composition finds in that layer. The prim
 * stays wherever other layers still say something of it. One undo step
 * puts the spec back as it was. A muted or missing layer, or one with no
 * spec for the prim, is refused. */
OVRIG_API ovrig_status_t ovrig_edit_remove_prim_spec(ovrig_edit_t *edit,
                                                     uint32_t layer_index,
                                                     ovrig_path_id_t prim);
/* Defines a point mover of type_name at path in the edit target, with the
 * mover API applied and rigExec:moves naming mesh's points, and everything
 * else at its schema default. `after` is the mover it is to run right
 * after, a sibling of path: the new prim is ordered just above it, since
 * the lower sibling runs first. With OVRIG_INVALID_PATH_ID the order is
 * left to where path puts it. The commit fails with OVRIG_INVALID_ARGUMENT
 * when the type is no registered point mover or mesh has no points, and
 * with OVRIG_ERROR when a prim is already at path. */
OVRIG_API ovrig_status_t ovrig_edit_add_operator(ovrig_edit_t *edit,
                                                 ovrig_str_t path,
                                                 ovrig_str_t type_name,
                                                 ovrig_path_id_t mesh,
                                                 ovrig_path_id_t after);
/* Declares an attribute on a prim in the edit target; one that is there
 * already is left as it is. */
OVRIG_API ovrig_status_t ovrig_edit_create_attribute(ovrig_edit_t *edit,
                                                     ovrig_path_id_t prim,
                                                     ovrig_str_t name,
                                                     ovrig_str_t type_name);
/* Activates or deactivates a prim in the edit target. */
/* Sets the stage's frame range, its startTimeCode and endTimeCode, in the
 * root layer whatever the edit target: a stage reads its range from there
 * alone. start must not be after end (OVRIG_INVALID_ARGUMENT otherwise). */
OVRIG_API ovrig_status_t ovrig_edit_set_time_range(ovrig_edit_t *edit,
                                                   double start, double end);
OVRIG_API ovrig_status_t ovrig_edit_set_active(ovrig_edit_t *edit,
                                               ovrig_path_id_t prim,
                                               bool active);
/* Moves a prim among its siblings: before or after `beside`, or to the end
 * when that is OVRIG_INVALID_PATH_ID. It writes the parent's primOrder in the
 * edit target; the commit fails with OVRIG_ERROR when a stronger layer's
 * primOrder keeps the prim where it was. */
OVRIG_API ovrig_status_t ovrig_edit_move_child(ovrig_edit_t *edit,
                                               ovrig_path_id_t prim,
                                               ovrig_path_id_t beside,
                                               bool after);
OVRIG_API ovrig_status_t ovrig_edit_commit(ovrig_edit_t *edit);
OVRIG_API void ovrig_edit_cancel(ovrig_edit_t *edit);

/* ---- Composition arcs -------------------------------------------------- */

/* The arcs a prim's specs author, one per item of a list op. */
typedef enum ovrig_arc_kind {
    OVRIG_ARC_REFERENCE = 0,
    OVRIG_ARC_PAYLOAD = 1,
    OVRIG_ARC_INHERIT = 2,
    OVRIG_ARC_SPECIALIZE = 3,
    OVRIG_ARC_VARIANT_SET = 4 /* a name in variantSetNames */
} ovrig_arc_kind_t;

/* Which part of the list op holds the item. An explicit list replaces what
 * weaker layers say; prepended items win over theirs, appended ones lose,
 * and deleted ones take theirs away. */
typedef enum ovrig_arc_arm {
    OVRIG_ARC_EXPLICIT = 0,
    OVRIG_ARC_PREPEND = 1,
    OVRIG_ARC_APPEND = 2,
    OVRIG_ARC_DELETE = 3
} ovrig_arc_arm_t;

typedef struct ovrig_arc {
    uint32_t layer;         /* index into ovrig_scene_layers */
    ovrig_str_t layer_name; /* its file name */
    ovrig_arc_kind_t kind;
    ovrig_arc_arm_t arm;
    uint32_t index;        /* its place in the arm, strongest first */
    ovrig_str_t asset;     /* a reference's or payload's asset path; empty for
                              an internal one and for the other kinds */
    ovrig_str_t target;    /* the prim it composes, as authored: empty for an
                              asset's defaultPrim; a variant set's name */
    ovrig_str_t selection; /* a variant set's selection in this layer */
    double offset;         /* a reference's or payload's layer offset */
    double scale;
} ovrig_arc_t;

/* The arcs a prim's specs author in the layers of ovrig_scene_layers,
 * strongest layer first; in a layer, references, payloads, inherits,
 * specializes, then variant sets, each in list-op order. Arcs authored in
 * the session layer or in a referenced asset are not listed: editing them
 * here would change the asset for every stage that uses it. Strings stay
 * valid until the next call into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_arcs(ovrig_scene_t *scene,
                                          ovrig_path_id_t prim,
                                          ovrig_arc_t *out_arcs,
                                          uint32_t capacity,
                                          uint32_t *out_count);

/* Prim paths an arc can target, for completing a typed path. With an empty
 * asset, the stage's own prims (class_only: only class prims, the usual
 * target of an inherit or specialize); with an asset path, resolved against
 * the edit target layer, the prims that layer holds. Up to 500, in
 * namespace order; OVRIG_NOT_FOUND for an asset that does not resolve,
 * which is still legal to author. Strings stay valid until the next call
 * into the scene. */
OVRIG_API ovrig_status_t ovrig_scene_arc_targets(
    ovrig_scene_t *scene, ovrig_str_t asset, bool class_only,
    ovrig_str_t *out_paths, uint32_t capacity, uint32_t *out_count);

/* A new arc. target is absolute or relative to the prim (../_class_Arm);
 * a reference or payload with no asset is internal and needs a target. A
 * variant set takes its name as target and its variants, the first of
 * which the edit target selects; offset, scale and asset are unused. */
typedef struct ovrig_new_arc {
    ovrig_arc_kind_t kind;
    ovrig_str_t asset;
    ovrig_str_t target;
    double offset;
    double scale; /* not 0 */
    bool append;  /* weaker than the arcs already there, not stronger */
    const ovrig_str_t *variants;
    uint32_t variant_count;
} ovrig_new_arc_t;

/* Adds an arc to the prim in the edit target, creating its spec there if
 * need be. OVRIG_INVALID_ARGUMENT, with the reason, for an arc that cannot
 * compose: a target that is not a prim path, an arc to the prim itself, an
 * ancestor or a descendant (a cycle), an external arc with no asset, or a
 * variant set the prim already has. */
OVRIG_API ovrig_status_t ovrig_edit_add_arc(ovrig_edit_t *edit,
                                            ovrig_path_id_t prim,
                                            const ovrig_new_arc_t *arc);
/* Removes one arc, as ovrig_scene_arcs reports it, from its own layer.
 * Removing the last item of a list op clears the field: an empty explicit
 * list would still block every weaker arc. The commit fails with
 * OVRIG_NOT_FOUND when the layer has no such item. */
OVRIG_API ovrig_status_t ovrig_edit_remove_arc(
    ovrig_edit_t *edit, uint32_t layer_index, ovrig_path_id_t prim,
    ovrig_arc_kind_t kind, ovrig_arc_arm_t arm, uint32_t index);
/* Moves one arc a place stronger or weaker inside its own arm; it never
 * changes arm, since that changes whether it wins over weaker layers. */
OVRIG_API ovrig_status_t ovrig_edit_move_arc(
    ovrig_edit_t *edit, uint32_t layer_index, ovrig_path_id_t prim,
    ovrig_arc_kind_t kind, ovrig_arc_arm_t arm, uint32_t index, bool stronger);

/* Takes the last step back, or puts the last one taken back there again, with
 * the specs its values were in. OVRIG_NOT_FOUND with none. OVRIG_ERROR where a
 * layer does not take all of it: then none of it is done, and the step is
 * still the next. */
OVRIG_API ovrig_status_t ovrig_scene_undo(ovrig_scene_t *scene);
OVRIG_API ovrig_status_t ovrig_scene_redo(ovrig_scene_t *scene);

/* ---- Animation curves -------------------------------------------------- */

/* Where an attribute's animation comes from. A spline is a Ts spline with
 * tangents and extrapolation; time samples are one key per sample, joined
 * the way the stage interpolates them, and stay samples when edited. */
typedef enum ovrig_curve_source {
    OVRIG_CURVE_NONE = 0,    /* not animated: a default value or nothing */
    OVRIG_CURVE_SAMPLES = 1, /* time samples (or value clips) */
    OVRIG_CURVE_SPLINE = 2   /* a spline */
} ovrig_curve_source_t;

/* What a curve does before its first key and after its last. */
typedef enum ovrig_extrapolation {
    OVRIG_EXTRAP_CONSTANT = 0,     /* holds the end key's value */
    OVRIG_EXTRAP_LINEAR = 1,       /* carries on along the end tangent */
    OVRIG_EXTRAP_CYCLE = 2,        /* repeats the keys exactly */
    OVRIG_EXTRAP_CYCLE_OFFSET = 3, /* repeats them, offset so ends meet */
    OVRIG_EXTRAP_OSCILLATE = 4,    /* repeats them, every other one reversed */
    OVRIG_EXTRAP_OTHER = 5         /* something these names do not cover */
} ovrig_extrapolation_t;

/* The segment after a key. */
typedef enum ovrig_interp {
    OVRIG_INTERP_HELD = 0,   /* stays at the key's value: a step */
    OVRIG_INTERP_LINEAR = 1, /* a straight line to the next key */
    OVRIG_INTERP_CURVE = 2,  /* shaped by the two keys' tangents */
    OVRIG_INTERP_BLOCK = 3   /* no value until the next key */
} ovrig_interp_t;

typedef struct ovrig_curve_info {
    ovrig_curve_source_t source;
    uint32_t key_count;
    ovrig_extrapolation_t pre_extrapolation;
    ovrig_extrapolation_t post_extrapolation;
    bool editable; /* a varying float, double or half attribute */
    bool tangents; /* a spline: tangents and extrapolation can change */
    bool hermite;  /* a spline of Hermite segments: tangents have slopes
                      and no lengths. False for a Bezier spline. */
    uint8_t reserved[5];
} ovrig_curve_info_t;

/* One key of a curve. Slopes are value units per frame and widths are
 * frames; a held or linear neighbour leaves its side's tangent unused. A
 * time sample reads as a key whose tangents follow its neighbours. */
typedef struct ovrig_key {
    double time;
    double value;     /* the value the curve leaves the key with */
    double pre_value; /* the value it arrives with; == value unless dual */
    double pre_slope;
    double post_slope;
    double pre_width;
    double post_width;
    ovrig_interp_t next_interp;
    bool dual;      /* arrives and leaves at different values */
    bool pre_auto;  /* the in tangent follows the neighbours (auto ease) */
    bool post_auto; /* the out tangent does */
    bool broken;    /* the two tangents move apart */
} ovrig_key_t;

OVRIG_API ovrig_status_t ovrig_scene_curve(ovrig_scene_t *scene,
                                           ovrig_path_id_t attribute,
                                           ovrig_curve_info_t *out_info);
/* The curve's keys, earliest first. *out_count as for
 * ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_curve_keys(ovrig_scene_t *scene,
                                                ovrig_path_id_t attribute,
                                                ovrig_key_t *out_keys,
                                                uint32_t capacity,
                                                uint32_t *out_count);
/* The attribute's value at `count` times spread evenly from `start` to
 * `end`, both included, for drawing its curve. Overrides are left out: this
 * is the authored curve. A time with no value reads NaN. `count` is 2 to
 * 4096. */
OVRIG_API ovrig_status_t ovrig_scene_curve_values(ovrig_scene_t *scene,
                                                  ovrig_path_id_t attribute,
                                                  double start, double end,
                                                  uint32_t count,
                                                  double *out_values);

typedef enum ovrig_curve_op_kind {
    /* Moves the keys at `times` by `dt` frames and `dv`. Keys keep their
     * order: a key stops short of a neighbour that is not moving, and one
     * with no room keeps its time. With `snap`, times land on whole
     * frames. */
    OVRIG_CURVE_MOVE_KEYS = 0,
    /* Gives the keys at `times` the value `value`. */
    OVRIG_CURVE_SET_VALUE = 1,
    /* Keys `time` at the curve's value there, or at the attribute's value
     * when it is not animated. A key already there stays as it is. */
    OVRIG_CURVE_INSERT_KEY = 2,
    /* Removes the keys at `times`. Removing the last key clears the edit
     * target's animation, so a weaker layer's shows again. When every key
     * is a weaker layer's, the channel is left unanimated at the value it
     * shows at the scene's time, authored as the edit target's default;
     * when they are a stronger layer's, OVRIG_NOT_FOUND. */
    OVRIG_CURVE_DELETE_KEYS = 3,
    /* Puts `tangent` on the `side` of the keys at `times`. Splines only. */
    OVRIG_CURVE_TANGENTS = 4,
    /* Unlocks the two tangents of the keys at `times`, curve unchanged.
     * Splines only. */
    OVRIG_CURVE_BREAK = 5,
    /* Locks them again; the out slope wins. Splines only. */
    OVRIG_CURVE_UNIFY = 6,
    /* Sets the extrapolation before and after the keys; a side whose value
     * is OVRIG_EXTRAP_OTHER is left as it is. Splines only. */
    OVRIG_CURVE_EXTRAPOLATE = 7,
    /* Gives the `side` (in or out, not both) of the keys at `times` the
     * slope `value` and, when `width` is finite, that length in frames; a
     * NaN `width` keeps the length. The side becomes an authored tangent.
     * While the key's tangents are unified the other side takes the slope
     * too and keeps its length. Splines only. */
    OVRIG_CURVE_SET_TANGENT = 8,
    /* Makes the keys at `times` arrive at `value` and leave at the value
     * they have: dual-valued keys. Splines only. */
    OVRIG_CURVE_SET_PRE_VALUE = 9,
    /* Makes the keys at `times` single-valued again. Splines only. */
    OVRIG_CURVE_SINGLE = 10,
    /* Moves the keys at `times` by `dt` frames as MOVE_KEYS does, and the
     * value the dual-valued ones arrive with by `dv`. */
    OVRIG_CURVE_MOVE_PRE = 11,
    /* Replaces every key with `keys`, earliest first, and sets the
     * extrapolation as EXTRAPOLATE does. No keys clears the animation. */
    OVRIG_CURVE_REPLACE = 12,
    /* Makes the spline's segments Hermite (`hermite`) or Bezier. Splines
     * only. */
    OVRIG_CURVE_SET_TYPE = 13
} ovrig_curve_op_kind_t;

typedef enum ovrig_tangent {
    OVRIG_TANGENT_AUTO = 0,   /* eases through the neighbours */
    OVRIG_TANGENT_SPLINE = 1, /* the slope of the line through them */
    OVRIG_TANGENT_LINEAR = 2, /* a straight segment */
    OVRIG_TANGENT_FLAT = 3,   /* zero slope */
    OVRIG_TANGENT_STEP = 4    /* a held segment */
} ovrig_tangent_t;

/* Which tangent of a key: the one it arrives with, leaves with, or both. */
typedef enum ovrig_key_side {
    OVRIG_SIDE_BOTH = 0,
    OVRIG_SIDE_IN = 1,
    OVRIG_SIDE_OUT = 2
} ovrig_key_side_t;

typedef struct ovrig_curve_op {
    ovrig_curve_op_kind_t kind;
    ovrig_tangent_t tangent;
    ovrig_key_side_t side;
    uint32_t time_count;
    const double *times;                     /* the keys an op names, by time */
    double dt, dv;                           /* MOVE_KEYS */
    double value;                            /* SET_VALUE */
    double time;                             /* INSERT_KEY */
    ovrig_extrapolation_t pre_extrapolation; /* EXTRAPOLATE */
    ovrig_extrapolation_t post_extrapolation;
    bool snap;    /* MOVE_KEYS, MOVE_PRE: whole frames */
    bool hermite; /* SET_TYPE */
    uint8_t reserved[6];
    double width;            /* SET_TANGENT: frames, or NaN to keep */
    const ovrig_key_t *keys; /* REPLACE */
    uint32_t key_count;
    uint32_t reserved2;
} ovrig_curve_op_t;

/* Edits an attribute's curve in the edit target, as part of the edit. A
 * spline stays a spline and time samples stay samples; an attribute with
 * neither gets a spline.
 * OVRIG_INVALID_ARGUMENT for an attribute that is not editable, for a
 * tangent, break, unify or extrapolation on time samples, and for times
 * that name no key; the commit fails with OVRIG_NOT_FOUND when a key has
 * gone by then. */
OVRIG_API ovrig_status_t ovrig_edit_curve(ovrig_edit_t *edit,
                                          ovrig_path_id_t attribute,
                                          const ovrig_curve_op_t *op);

/* What `op` would make of an attribute's curve, without editing anything:
 * its keys and its value at `count` times spread evenly from `start` to
 * `end`, as ovrig_scene_curve_keys and ovrig_scene_curve_values give them
 * for the curve as it is. The graph editor draws a drag with it before the
 * drag is committed. `out_keys` may be null with a zero `capacity`.
 * Statuses are ovrig_edit_curve's. */
OVRIG_API ovrig_status_t ovrig_scene_curve_preview(
    ovrig_scene_t *scene, ovrig_path_id_t attribute, const ovrig_curve_op_t *op,
    double start, double end, uint32_t count, double *out_values,
    ovrig_key_t *out_keys, uint32_t capacity, uint32_t *out_count);

/* Shows curves as edits in progress would leave them, without editing
 * anything: until the next call the rigs read each attribute `attributes`
 * names from its curve with its `ops` entry applied, at the scene time and
 * at the times ovrig_scene_pose_at is asked for, so the pose, the ghosts
 * and the trails follow a tangent or a key being dragged. Edits of one
 * attribute apply in order. A count of zero ends the preview. An attribute
 * with an override shows the override. Statuses are ovrig_edit_curve's. */
OVRIG_API ovrig_status_t ovrig_scene_preview_curves(
    ovrig_scene_t *scene, const ovrig_path_id_t *attributes,
    const ovrig_curve_op_t *ops, uint32_t count);

/* ---- Sculpting and painting -------------------------------------------- */

/* A mesh in hand: its surface, what a brush changes on it, and one stroke
 * at a time. The scene is read when it opens and when it is synced, and is
 * not needed between: a stroke goes on while a commit has the scene, and
 * after the scene is closed. The kernels are usdRig's (rigExecMath).
 *
 * One thread at a time. Opening and preparing are apart so that a worker
 * can do what grows with the mesh: hand it the object, and take it back. */
typedef struct ovrig_sculpt ovrig_sculpt_t;

/* What a brush changes. */
typedef enum ovrig_sculpt_target_t {
    /* The points a mesh has on the stage, `prim`. A mesh a rig deforms is
     * worked on where it is seen and written where it is authored. */
    OVRIG_SCULPT_POINTS = 0,
    /* The values of a static weight `node` of the mover `prim`. */
    OVRIG_SCULPT_WEIGHTS = 1,
    /* The weight `influences` of the skin mover `prim` have together. What a
     * brush adds or takes they share as they stood at the point, evenly where
     * none had any; the brushes that even out act on each. */
    OVRIG_SCULPT_INFLUENCE = 2,
    /* Blend shape `samples`, by where they have the points of the mesh `prim`
     * in the pose shown. The values are those points; what they need of the
     * samples, the same offsets for each, is worked out when a stroke lands.
     * The pose is the scene time and the overrides then set, and an object is
     * of one: in another it is to be opened anew. */
    OVRIG_SCULPT_SHAPE = 3
} ovrig_sculpt_target_t;

typedef struct ovrig_sculpt_desc {
    uint32_t abi_version; /* OVRIG_ABI_VERSION */
    ovrig_sculpt_target_t target;
    ovrig_path_id_t prim;
    ovrig_path_id_t node; /* OVRIG_SCULPT_WEIGHTS */
    const ovrig_path_id_t *samples; /* OVRIG_SCULPT_SHAPE */
    const uint32_t *influences;     /* OVRIG_SCULPT_INFLUENCE */
    uint32_t count; /* of either, each once and the first leading */
    double time;    /* OVRIG_SCULPT_POINTS: the sample worked on; NaN for the
                       default value */
} ovrig_sculpt_desc_t;

/* Reads the target, and the mesh as the newest pose has it. What it cannot
 * open it says why: a prim that is no mesh or mover, a weight that is
 * computed, a table that does not fit its mesh, a prim that is no sample. */
OVRIG_API ovrig_status_t ovrig_scene_sculpt_open(
    ovrig_scene_t *scene, const ovrig_sculpt_desc_t *desc,
    ovrig_sculpt_t **out_sculpt);
OVRIG_API void ovrig_sculpt_close(ovrig_sculpt_t *sculpt);

typedef enum ovrig_sculpt_state_t {
    OVRIG_SCULPT_PREPARING = 0, /* ovrig_sculpt_prepare has not been done */
    OVRIG_SCULPT_READY = 1,
    OVRIG_SCULPT_REFUSED = 2 /* the mesh is none a brush can work on */
} ovrig_sculpt_state_t;

/* Builds the connectivity and the index over the faces. */
OVRIG_API ovrig_status_t ovrig_sculpt_prepare(ovrig_sculpt_t *sculpt);
/* `out_reason` is borrowed, and empty unless it is refused. */
OVRIG_API ovrig_status_t
ovrig_sculpt_state(const ovrig_sculpt_t *sculpt,
                   ovrig_sculpt_state_t *out_state, ovrig_str_t *out_reason);

typedef struct ovrig_sculpt_info_t {
    ovrig_path_id_t mesh;
    uint32_t point_count;
    uint32_t face_count;
    uint32_t components; /* of a value: 3 for a point, 1 for a weight */
    bool deformed; /* OVRIG_SCULPT_POINTS: shown elsewhere than authored */
    double bounds_min[3], bounds_max[3]; /* of what is shown, in the world */
} ovrig_sculpt_info_t;

OVRIG_API ovrig_status_t ovrig_sculpt_info(const ovrig_sculpt_t *sculpt,
                                           ovrig_sculpt_info_t *out_info);

/* How each point of a mesh follows a shape in the pose, which is found apart
 * from ovrig_sculpt_prepare: a stroke is made on the points as they are shown
 * and does not wait for it, its landing does. Finding it evaluates the rig on
 * a stage of its own and compiles it there if nothing has before
 * (ovrig_scene_shapes_ahead), which can take seconds. An edit that comes
 * meanwhile has that dropped and begun again; a stroke on a shape waits.
 *
 * A standing may be found on any thread while the mesh is in use on another,
 * and closed after it. OVRIG_UNAVAILABLE for what is no shape. */
typedef struct ovrig_standing ovrig_standing_t;
OVRIG_API ovrig_status_t ovrig_sculpt_standing(const ovrig_sculpt_t *sculpt,
                                               ovrig_standing_t **out_standing);
OVRIG_API ovrig_status_t ovrig_standing_find(ovrig_standing_t *standing);
/* Whether what was found is of the stage as it is and all is ready for
 * ovrig_sculpt_scaled. Where it is not, ovrig_standing_find sees to it.
 * OVRIG_PENDING until it is found, and while the layers are in use. */
OVRIG_API ovrig_status_t ovrig_sculpt_stands(const ovrig_sculpt_t *sculpt,
                                             bool *out_stands);
OVRIG_API void ovrig_standing_close(ovrig_standing_t *standing);

/* A sample that strokes leave out: it has other points, or an opinion over
 * the edit target's hides what would be written. */
typedef struct ovrig_refused_shape_t {
    ovrig_path_id_t sample;
    ovrig_str_t reason;
} ovrig_refused_shape_t;

/* What was found. The points are ascending and everything is borrowed for as
 * long as the object is open. */
typedef struct ovrig_sculpt_pose_t {
    float effect; /* the part of an offset the mesh shows, at the median */
    uint32_t singular_count;
    const uint32_t *singular; /* points no offset takes where a brush does */
    const uint32_t *limited;  /* points that may stay short of the brush: all
                                 the way would take an offset out of all
                                 proportion */
    uint32_t limited_count;
    uint32_t part_count;
    const float *parts; /* how much of each of the target's samples is on: 0
                           for one that is off, which takes offsets too, and
                           for one refused */
    const ovrig_refused_shape_t *refused;
    uint32_t refused_count;
    double seconds; /* it took to find out */
} ovrig_sculpt_pose_t;

/* OVRIG_SCULPT_SHAPE alone. OVRIG_PENDING until it is found, and
 * OVRIG_INVALID_ARGUMENT with the reason for a shape that does not reach the
 * mesh in the pose: a stroke on it would be refused. */
OVRIG_API ovrig_status_t ovrig_sculpt_pose(const ovrig_sculpt_t *sculpt,
                                           ovrig_sculpt_pose_t *out_pose);
/* The values as they now are, a stroke under way included, borrowed until
 * the next call that changes them: the points in the mesh's own space as
 * they are shown, or a weight a point. */
OVRIG_API ovrig_status_t ovrig_sculpt_values(ovrig_sculpt_t *sculpt,
                                             const float **out_values,
                                             uint32_t *out_count);

/* A skin's whole table as it now is, a stroke under way included: a row of
 * `slots` influences and their weights for each point. A slot of weight zero
 * is a free one, whatever influence it names. */
typedef struct ovrig_skin_rows_t {
    uint32_t point_count;
    uint32_t slots;
    const int32_t *influences;
    const float *weights;
} ovrig_skin_rows_t;

/* OVRIG_SCULPT_INFLUENCE alone. Borrowed until the next call that changes
 * the object. */
OVRIG_API ovrig_status_t ovrig_sculpt_skin(const ovrig_sculpt_t *sculpt,
                                           ovrig_skin_rows_t *out_rows);
/* Goes on with other influences of the same skin, between strokes and
 * without the scene. What the object is of and its values are theirs from
 * then on. */
OVRIG_API ovrig_status_t ovrig_sculpt_aim(ovrig_sculpt_t *sculpt,
                                          const uint32_t *influences,
                                          uint32_t count);

/* What an influence has on some points. */
typedef struct ovrig_skin_share_t {
    uint32_t influence;
    uint32_t points; /* those it has weight on */
    float mean;      /* over all of them */
    float most;
} ovrig_skin_share_t;

/* OVRIG_SCULPT_INFLUENCE alone, as the table now is: the influences that have
 * weight on `points`, or on the mesh with none given, the heaviest first.
 * Borrowed until the next call of this or of ovrig_sculpt_neighbours. */
OVRIG_API ovrig_status_t ovrig_sculpt_shares(
    ovrig_sculpt_t *sculpt, const uint32_t *points, uint32_t count,
    const ovrig_skin_share_t **out_shares, uint32_t *out_count);
/* The same for the influences beside some: the others that have more than
 * `least` on a point where these together do, over the points where these
 * do. */
OVRIG_API ovrig_status_t ovrig_sculpt_neighbours(
    ovrig_sculpt_t *sculpt, const uint32_t *influences, uint32_t count,
    float least, const ovrig_skin_share_t **out_shares, uint32_t *out_count);

typedef struct ovrig_sculpt_hit_t {
    uint32_t face;
    uint32_t point; /* the corner of the face nearest the hit */
    double position[3]; /* in the world, like everything here */
    double normal[3];   /* the face's outside, unit */
    double distance;
} ovrig_sculpt_hit_t;

/* What of the surface as it now is a ray meets first; OVRIG_NOT_FOUND for
 * a miss. */
OVRIG_API ovrig_status_t ovrig_sculpt_cast(const ovrig_sculpt_t *sculpt,
                                           const double origin[3],
                                           const double direction[3],
                                           ovrig_sculpt_hit_t *out_hit);

typedef enum ovrig_brush_distance_t {
    OVRIG_BRUSH_VOLUME = 0,   /* a straight line */
    OVRIG_BRUSH_SURFACE = 1,  /* along the surface */
    OVRIG_BRUSH_CONNECTED = 2 /* straight, where the surface joins up */
} ovrig_brush_distance_t;

/* What a brush reaches, borrowed until the next call. */
typedef struct ovrig_sculpt_reach_t {
    const uint32_t *points;
    const float *distances;
    uint32_t count;
    const float *rim; /* the line at the radius: six floats a segment */
    uint32_t rim_count;
} ovrig_sculpt_reach_t;

/* The points within `radius` of a hit's position on its face, by either
 * of the first two distances. The line at the radius is found along the
 * surface only. */
OVRIG_API ovrig_status_t ovrig_sculpt_reach(ovrig_sculpt_t *sculpt,
                                            const double position[3],
                                            uint32_t face, double radius,
                                            ovrig_brush_distance_t distance,
                                            ovrig_sculpt_reach_t *out_reach);

/* The brushes of points, in the order of RigExecPointBrushKind, and from
 * OVRIG_BRUSH_ADD those of weights, in that of RigExecWeightBrushKind. */
typedef enum ovrig_brush_kind_t {
    OVRIG_BRUSH_GRAB = 0,
    OVRIG_BRUSH_ELASTIC_GRAB = 1,
    OVRIG_BRUSH_THUMB = 2,
    OVRIG_BRUSH_SNAKE_HOOK = 3,
    OVRIG_BRUSH_NUDGE = 4,
    OVRIG_BRUSH_TWIST = 5,
    OVRIG_BRUSH_SCALE_POINTS = 6,
    OVRIG_BRUSH_DRAW = 7,
    OVRIG_BRUSH_LAYER = 8,
    OVRIG_BRUSH_CLAY = 9,
    OVRIG_BRUSH_INFLATE = 10,
    OVRIG_BRUSH_BLOB = 11,
    OVRIG_BRUSH_CREASE = 12,
    OVRIG_BRUSH_PINCH = 13,
    OVRIG_BRUSH_FLATTEN = 14,
    OVRIG_BRUSH_FILL = 15,
    OVRIG_BRUSH_SCRAPE = 16,
    OVRIG_BRUSH_SMOOTH_POINTS = 17,
    OVRIG_BRUSH_RELAX = 18,
    OVRIG_BRUSH_SHARPEN_POINTS = 19,
    /* OVRIG_SCULPT_SHAPE alone: these work on how far the shape has the
     * points from where they are without it. */
    OVRIG_BRUSH_ERASE_DELTA = 20,
    OVRIG_BRUSH_SMOOTH_DELTA = 21,
    OVRIG_BRUSH_AMPLIFY_DELTA = 22,
    OVRIG_BRUSH_ADD = 64,
    OVRIG_BRUSH_SUBTRACT = 65,
    OVRIG_BRUSH_REPLACE = 66,
    OVRIG_BRUSH_SCALE = 67,
    OVRIG_BRUSH_SMOOTH = 68,
    OVRIG_BRUSH_SHARPEN = 69,
    OVRIG_BRUSH_AVERAGE = 70,
    OVRIG_BRUSH_GRADIENT = 71
} ovrig_brush_kind_t;

/* A brush. The fields are RigExecSculptTip's, RigExecPointBrush's and
 * RigExecWeightBrush's, which say what each does. */
typedef struct ovrig_brush_t {
    ovrig_brush_kind_t kind;
    ovrig_brush_distance_t distance;
    float radius; /* world units */
    float strength;
    float hardness;
    const float *curve; /* the falloff at even steps from the rim to the
                           centre; null for a smooth one */
    uint32_t curve_count;
    float spacing; /* of dabs, in radii */
    float dabs_per_second;
    float pressure_to_radius;
    float pressure_to_strength;
    float tilt_to_stretch;
    bool front_faces_only;
    bool invert;
    uint32_t iterations;
    bool preserve_volume; /* points */
    float plane_offset;   /* points */
    float value;          /* weights */
    float end_value;      /* weights */
    bool accumulate;      /* weights */
    /* OVRIG_SCULPT_INFLUENCE: a point's other influences take up what it
     * gains or loses, so its weights sum to one. */
    bool normalise;
    /* OVRIG_SCULPT_INFLUENCE with normalise: the brushes that even out do
     * so to every influence a point has, and not to the one alone. */
    bool all_influences;
    /* OVRIG_SCULPT_INFLUENCE: the influences whose weights are to stay. */
    const uint32_t *locked;
    uint32_t locked_count;
    /* Paints the other side of the mesh too: 0 for no, or 1, 2 or 3 for
     * the axis the mirror stands across, x, y or z of the mesh's own. An
     * influence paints its partner there, and needs normalise if that is
     * another one. See ovrig_sculpt_mirror. */
    uint32_t mirror;
} ovrig_brush_t;

typedef struct ovrig_brush_sample_t {
    double position[3]; /* in the world: on the surface, or where the
                           pointer has carried it */
    double normal[3];   /* may be zero */
    double view[3];     /* from the eye; may be zero */
    double tilt[3];     /* the way the pen leans, as long as the sine of how
                           far */
    float pressure;
    float amount;
    double time; /* seconds, never less than the sample before */
} ovrig_brush_sample_t;

/* The points a call changed, each once, and their values now: `components`
 * floats each, as ovrig_sculpt_values gives them. Borrowed until the next
 * call. */
typedef struct ovrig_sculpt_change_t {
    const uint32_t *indices;
    const float *values;
    uint32_t count;
} ovrig_sculpt_change_t;

/* How a mesh answers itself across a mirror. */
typedef struct ovrig_sculpt_mirror_t {
    uint32_t paired;    /* points with one on the other side */
    uint32_t seam;      /* points on the plane */
    uint32_t unmatched; /* points with none, which a stroke leaves alone */
    /* OVRIG_SCULPT_INFLUENCE: the influences painted on the other side, by
     * the target's, itself for one in the middle and left out where there is
     * none. Borrowed until the next call. */
    uint32_t influence_count;
    const uint32_t *influences;
} ovrig_sculpt_mirror_t;

/* Offsets of a blend shape, x y z a point. */
typedef struct ovrig_shape_deltas_t {
    const uint32_t *points;
    const float *offsets;
    uint32_t count;
} ovrig_shape_deltas_t;

/* A finished stroke as plain data, for ovrig_edit_sculpt: each point it
 * changed, ascending, and its value as authored before and after. A stroke
 * on an influence with normalise also has the points' whole rows, `slots`
 * influences and weights each, which are what lands. */
typedef struct ovrig_stroke_t {
    ovrig_sculpt_desc_t target;
    uint32_t point_count; /* the mesh's */
    const uint32_t *indices;
    const float *before;
    const float *after;
    uint32_t count;
    bool normalise;
    /* What the kernels say of it. */
    uint32_t dabs, reached, masked, locked, unnormalized;
    double seconds;
    uint32_t slots; /* 0 with no rows */
    const int32_t *row_influences_before;
    const float *row_weights_before;
    const int32_t *row_influences_after;
    const float *row_weights_after;
    const uint32_t *locks; /* the brush's */
    uint32_t lock_count;
    uint64_t pose; /* OVRIG_SCULPT_SHAPE: which it was made in, for the scene
                      it is of; otherwise 0 */
    /* Several samples under OVRIG_BRUSH_ERASE_DELTA, SMOOTH_DELTA or
     * AMPLIFY_DELTA, which work on the offsets each has: what they did to
     * each of the target's. That is what lands, and `count` may be 0 where
     * all that changed is off. */
    const ovrig_shape_deltas_t *own;
    uint32_t own_count;
} ovrig_stroke_t;

/* Whether a stroke can be mirrored, as ovrig_brush_t.mirror counts axes
 * from 1, by the mesh and the joints as they rest. OVRIG_UNAVAILABLE, with
 * the reason as the last error, when no point has a partner or the influence
 * has none. The first call for an axis pairs the points, which grows with
 * the mesh, and ovrig_sculpt_begin does so if nothing asked before it. */
OVRIG_API ovrig_status_t ovrig_sculpt_mirror(ovrig_sculpt_t *sculpt,
                                             uint32_t mirror,
                                             ovrig_sculpt_mirror_t *out_mirror);
/* Begins a stroke. Refused with a reason, and no stroke begun, for a brush
 * of the other sort, settings that are not finite numbers, and before the
 * object is ready. */
OVRIG_API ovrig_status_t ovrig_sculpt_begin(ovrig_sculpt_t *sculpt,
                                            const ovrig_brush_t *brush);
/* Takes every sample since the last call at once, oldest first. */
OVRIG_API ovrig_status_t ovrig_sculpt_dab(ovrig_sculpt_t *sculpt,
                                          const ovrig_brush_sample_t *samples,
                                          uint32_t count,
                                          ovrig_sculpt_change_t *out_change);
/* Ends it. The object goes on from what the stroke made, whether or not it
 * is ever committed. The stroke is borrowed until the next call that
 * changes the object; `out_change` may be null, and has what the end of the
 * path still moved. */
OVRIG_API ovrig_status_t ovrig_sculpt_end(ovrig_sculpt_t *sculpt,
                                          ovrig_stroke_t *out_stroke,
                                          ovrig_sculpt_change_t *out_change);
/* Drops it: every point goes back. */
OVRIG_API ovrig_status_t
ovrig_sculpt_cancel(ovrig_sculpt_t *sculpt, ovrig_sculpt_change_t *out_change);

/* Holds some points of an OVRIG_SCULPT_POINTS target where these numbers
 * put them, three a point and as authored, and lets go of the ones held
 * before: a preview of an edit by other means than a brush. A count of
 * zero lets go of all. */
OVRIG_API ovrig_status_t ovrig_sculpt_hold(ovrig_sculpt_t *sculpt,
                                           const uint32_t *points,
                                           const double *values,
                                           uint32_t count,
                                           ovrig_sculpt_change_t *out_change);
/* Takes what is held as what is authored: it is about to be. */
OVRIG_API ovrig_status_t ovrig_sculpt_keep(ovrig_sculpt_t *sculpt);

/* OVRIG_SCULPT_SHAPE, between strokes: shows the mesh with the samples'
 * offsets `factor` times as long, to look at before OVRIG_SHAPE_SCALE. Nothing
 * is authored. Evaluates the rig once, unless ovrig_sculpt_stands, the factor
 * is at most 2 and the points move in a line with it. 1 puts the points back, and so does
 * the next stroke or sync. Only `points` are shown so, or all with none.
 * OVRIG_PENDING until ovrig_sculpt_pose has an answer, after an edit until
 * ovrig_sculpt_stands, and while an edit or a mesh being made ready has the
 * layers. */
OVRIG_API ovrig_status_t ovrig_sculpt_scaled(ovrig_sculpt_t *sculpt,
                                             float factor,
                                             const uint32_t *points,
                                             uint32_t point_count,
                                             ovrig_sculpt_change_t *out_change);

/* Queues a stroke's landing: one op of an ordinary edit, undone with it.
 * Where the stage still has what the stroke began from it is given what the
 * stroke made, and elsewhere what the stroke added; a shape is always given
 * what the stroke added, in the pose it was made in. Refused at commit when
 * the target is gone or its mesh has other points. The arrays are copied. */
OVRIG_API ovrig_status_t ovrig_edit_sculpt(ovrig_edit_t *edit,
                                           const ovrig_stroke_t *stroke);

/* The edit is a run of strokes on one shape, or on one mesh's own points, made
 * one after the other in one pose with nothing written in between: as many
 * ovrig_edit_sculpt ops, and nothing else, as there are labels. The stage gets
 * what they come to together, in one change, and an undo step for each with its
 * label. The last `undone` of them were taken back before any of it was
 * written: the stage is as without them, and they are what ovrig_scene_redo
 * puts back next. The commit takes all of them or none
 * (ovrig_scene_run_refused). */
OVRIG_API ovrig_status_t ovrig_edit_run(ovrig_edit_t *edit,
                                        const ovrig_str_t *labels,
                                        uint32_t count, uint32_t undone);
/* Whether the stage will take a stroke that a mesh in hand has ended, for the
 * hand to know at once: the stroke `n` of its run, counted from 0. It costs an
 * evaluation or a few of the rig, so ovrig_trial_find is for another thread,
 * with the mesh in use here. What it finds, the run's commit need not. An edit
 * waits for it. OVRIG_UNAVAILABLE for a stroke on no shape and for one that
 * says what it did to the offsets of several. */
typedef struct ovrig_trial ovrig_trial_t;
OVRIG_API ovrig_status_t ovrig_sculpt_trial(const ovrig_sculpt_t *sculpt,
                                            const ovrig_stroke_t *stroke,
                                            uint32_t n,
                                            ovrig_trial_t **out_trial);
/* OVRIG_OK when it will. ovrig_scene_last_error of this thread is why not. */
OVRIG_API ovrig_status_t ovrig_trial_find(ovrig_trial_t *trial);
OVRIG_API void ovrig_trial_close(ovrig_trial_t *trial);
/* Which stroke of the run the last commit refused it for, counted from 0.
 * OVRIG_NOT_FOUND when that was no run, or refused for none of them alone. */
OVRIG_API ovrig_status_t ovrig_scene_run_refused(ovrig_scene_t *scene,
                                                 uint32_t *out_stroke);

/* How the last stroke of the last commit landed. */
typedef struct ovrig_sculpt_result_t {
    uint32_t touched; /* points written */
    uint32_t skipped; /* values that were not finite numbers */
    uint32_t rebased; /* of the touched, those something else had changed
                         since the stroke began */
    double max_error; /* the most a value on the stage is from what it was
                         to be */
    ovrig_str_t reason; /* why it was refused; empty when it landed */
    /* OVRIG_SCULPT_SHAPE: points that stay short of where the stroke had
     * them, ascending, whose error is not in max_error. */
    const uint32_t *unreached;
    uint32_t unreached_count;
    /* OVRIG_SCULPT_SHAPE: the farthest a point the stroke left alone moved
     * with the others, as a mover after the shape may have it. */
    double spill;
} ovrig_sculpt_result_t;

/* OVRIG_NOT_FOUND before any. The reason and the points are borrowed until
 * the next commit. */
OVRIG_API ovrig_status_t ovrig_scene_sculpt_result(
    ovrig_scene_t *scene, ovrig_sculpt_result_t *out_result);

/* What ovrig_scene_sculpt_sync found to be others. */
#define OVRIG_SCULPT_MOVED 1u  /* where the points are shown */
#define OVRIG_SCULPT_VALUES 2u /* the values, or the points as authored */

/* Reads the stage again: after an undo, a new pose or time, or an edit by
 * other means. Costs a comparison when nothing is other than it was.
 * Refused during a stroke, OVRIG_PENDING, and for a target that is gone or
 * whose mesh has other faces, which is to be opened anew. */
OVRIG_API ovrig_status_t ovrig_scene_sculpt_sync(ovrig_scene_t *scene,
                                                 ovrig_sculpt_t *sculpt,
                                                 uint32_t *out_changed);

/* What to hold for the pose shown to be the one turning `shapes` off will make,
 * before a rig is compiled for that: their weights at none, and what reads one
 * of them, a combination, at what it has now. All of one rig, in one call and
 * while none of them is held already. A shape that is off adds nothing. They
 * are for this pose: ask again at another, and let go of them with the edit
 * (ovrig_scene_set_overrides). *out_count as for ovrig_scene_controls; the
 * values are views that hold until the next call. OVRIG_PENDING while a rig is
 * being compiled. */
OVRIG_API ovrig_status_t ovrig_scene_shapes_off(
    ovrig_scene_t *scene, const ovrig_path_id_t *shapes, uint32_t count,
    ovrig_value_override_t *out_overrides, uint32_t capacity,
    uint32_t *out_count);

/* A mesh's blend shape movers, the one that runs first at the front and new
 * shapes in it. *out_count as for ovrig_scene_controls. */
OVRIG_API ovrig_status_t ovrig_scene_shape_movers(ovrig_scene_t *scene,
                                                  ovrig_path_id_t mesh,
                                                  ovrig_path_id_t *out_movers,
                                                  uint32_t capacity,
                                                  uint32_t *out_count);

/* Has a mesh's shapes ready to be sculpted before one is: its rig is compiled
 * on the stage of its own that all the rig's shapes share, or what was written
 * since is taken in there. *out_standing is to be found on another thread and
 * closed. An edit that comes meanwhile does not wait: the work is dropped, and
 * there is as much to do as before. It is null for a mesh without shapes and
 * when there is nothing to do, which costs next to nothing to ask. */
OVRIG_API ovrig_status_t
ovrig_scene_shapes_ahead(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         ovrig_standing_t **out_standing);
/* How far a copy of a rig is. */
typedef enum ovrig_copy_state {
    OVRIG_COPY_NONE = 0,    /* of nothing that has shapes */
    OVRIG_COPY_WORKING = 1, /* ask again in the next frame */
    OVRIG_COPY_RESTING = 2, /* the rig changed just now: ask again later */
    OVRIG_COPY_REFUSED = 3, /* it changes too often, or cannot be copied */
    OVRIG_COPY_MADE = 4     /* it is there, or a shape has the rig open */
} ovrig_copy_state_t;
/* Copies the compiled rig of a mesh's shapes for about so many milliseconds,
 * so that the first shape taken in hand has nothing to compile. `of` is the
 * mesh, or what moves it by them. For each frame the scene is there for: from
 * the first call on, a shape in hand whose rig is not open yet waits for these
 * calls, and that rig goes before `of`, which may be OVRIG_INVALID_PATH_ID. A stroke that lands copies what is left at
 * once. A rig that cannot be copied is compiled as before. */
OVRIG_API ovrig_status_t ovrig_scene_shapes_copy(ovrig_scene_t *scene,
                                                 ovrig_path_id_t of,
                                                 double milliseconds,
                                                 ovrig_copy_state_t *out_state);
/* What of opening a mesh for sculpting or painting can be done before one
 * does, for as soon as somebody may: it takes milliseconds. *out_standing is
 * to be found on another thread and closed; null when there is nothing to
 * do. A mesh opened meanwhile takes what there is and makes the rest. */
OVRIG_API ovrig_status_t
ovrig_scene_sculpt_ahead(ovrig_scene_t *scene, ovrig_path_id_t mesh,
                         ovrig_standing_t **out_standing);
/* Whether the shapes of a mesh can be asked for without a wait. False while
 * what ovrig_scene_sculpt_ahead gave is yet to be found or is listing them,
 * for some milliseconds: ask again a frame later. True again when that has to
 * wait for an edit or a compile. Once this is true they are not listed there
 * any more until ovrig_scene_sculpt_ahead is next asked. */
OVRIG_API ovrig_status_t ovrig_scene_shapes_ready(ovrig_scene_t *scene,
                                                  bool *out_ready);
/* Lets go of the rig that is kept for them, which takes as much memory as the
 * scene's own; it is freed where *out_standing is found. Null when none is
 * kept or a mesh open for sculpting still needs it. The next shape has it
 * made again. */
OVRIG_API ovrig_status_t
ovrig_scene_shapes_done(ovrig_scene_t *scene, ovrig_standing_t **out_standing);

typedef struct ovrig_shape_sample_t {
    ovrig_path_id_t prim; /* what OVRIG_SCULPT_SHAPE is opened on */
    float activation;     /* the weight at which it is the whole shape */
} ovrig_shape_sample_t;

typedef struct ovrig_shape_t {
    ovrig_path_id_t prim;
    ovrig_path_id_t weight_attr;
    ovrig_path_id_t driver; /* the prim its weight is connected to, a pose
                               for one; invalid with none */
    const ovrig_path_id_t *combined; /* the shapes its weight is made of */
    const ovrig_shape_sample_t *samples; /* by activation */
    uint32_t combined_count;
    uint32_t sample_count;
    float weight; /* in the pose shown */
    bool on;      /* false for one OVRIG_SHAPE_TURN has off */
    ovrig_path_id_t interpolator; /* of the pose that drives it; or invalid */
    ovrig_path_id_t partner; /* the shape of the mover for the other side of
                                the body, by its name; or invalid */
} ovrig_shape_t;

/* The shapes of a blend shape mover, in its order and then those that are
 * off, borrowed until the next call. */
OVRIG_API ovrig_status_t ovrig_scene_shapes(ovrig_scene_t *scene,
                                            ovrig_path_id_t mover,
                                            ovrig_shape_t *out_shapes,
                                            uint32_t capacity,
                                            uint32_t *out_count);

typedef struct ovrig_firing_shape_t {
    ovrig_path_id_t shape;
    ovrig_path_id_t pose; /* the RigExecPose that drives it; invalid with
                             none, as for one other shapes make up */
    float weight;
    float offset; /* the longest it adds on the points asked about, before
                     what moves them after it */
} ovrig_firing_shape_t;

/* The shapes that are on for a mesh in the pose shown, heaviest first: with
 * points, those that move one of them. */
OVRIG_API ovrig_status_t ovrig_scene_firing(
    ovrig_scene_t *scene, ovrig_path_id_t mesh, const uint32_t *points,
    uint32_t point_count, ovrig_firing_shape_t *out_shapes, uint32_t capacity,
    uint32_t *out_count);

typedef struct ovrig_control_value_t {
    ovrig_path_id_t attribute;
    double value;
} ovrig_control_value_t;

typedef struct ovrig_refused_control_t {
    ovrig_path_id_t attribute;
    ovrig_str_t reason;
} ovrig_refused_control_t;

/* The way to a pose. */
typedef struct ovrig_pose_goal_t {
    const ovrig_control_value_t *values; /* to override, or to author */
    const ovrig_refused_control_t *refused; /* those that cannot be moved */
    uint32_t value_count;
    uint32_t refused_count;
    float weight; /* the pose's own, all the way there */
    float recorded_weight; /* and with the values the pose recorded, which a
                              rig changed since may be short of it with */
} ovrig_pose_goal_t;

/* The controls `amount` of the way, 0 to 1, from their neutral values to the
 * RigExecPose `pose`, at the scene time. The values the pose
 * recorded are corrected until the rig is nearest to it. The first call for a
 * pose evaluates the rig for that, up to some dozens of times, and the ones
 * after it nothing until the stage or what else is held changes; edits of
 * shapes below their mover and holds on them are no such change, unless
 * something other than shapes reads what is there. Borrowed until the next
 * call. OVRIG_UNAVAILABLE for a pose that does not say how it
 * is reached. */
OVRIG_API ovrig_status_t ovrig_scene_pose_goal(ovrig_scene_t *scene,
                                               ovrig_path_id_t pose,
                                               float amount,
                                               ovrig_pose_goal_t *out_goal);

/* The weight the pose has at `count` even steps of that way, the ends
 * included. Evaluates the rig for each the first time. */
OVRIG_API ovrig_status_t ovrig_scene_pose_weights(ovrig_scene_t *scene,
                                                  ovrig_path_id_t pose,
                                                  float *out_weights,
                                                  uint32_t count);

/* Whether that way and those weights are known already, and as they would be
 * found now. Evaluates nothing. */
OVRIG_API ovrig_status_t ovrig_scene_pose_known(ovrig_scene_t *scene,
                                                ovrig_path_id_t pose,
                                                bool *out_known);

/* The offsets a sample has. Borrowed until the next call. */
OVRIG_API ovrig_status_t
ovrig_scene_shape_deltas(ovrig_scene_t *scene, ovrig_path_id_t sample,
                         ovrig_shape_deltas_t *out_deltas);

typedef enum ovrig_shape_op_t {
    /* A shape `name` for the mesh `prim`, off and with nothing in it; with
     * `shapes`, on as OVRIG_SHAPE_COMBINE has it. */
    OVRIG_SHAPE_CREATE = 0,
    /* One that a new pose where the rig now is drives. `other` is the joint
     * or control the pose goes by, or invalid for the joint that has turned
     * most. */
    OVRIG_SHAPE_CREATE_AT_POSE = 1,
    /* A sample of the shape `prim` at the weight `amount`, with what the
     * shape already is there. `name` may be empty. */
    OVRIG_SHAPE_IN_BETWEEN = 2,
    OVRIG_SHAPE_RENAME = 3,
    /* Copies of `shapes`, each by the name beside it, which nothing
     * drives. */
    OVRIG_SHAPE_DUPLICATE = 4,
    /* Shapes and in-betweens, `shapes`. */
    OVRIG_SHAPE_REMOVE = 5,
    /* The shape `prim` is on as far as `shapes` are together: their weights
     * multiplied, or with `flag` the least of them. */
    OVRIG_SHAPE_COMBINE = 6,
    /* Reflects the samples `shapes` across `axis` of the mesh at rest: one
     * side of it, that of the greater coordinates with from_positive, onto
     * the other, or with `flag` each onto the other. The sample beside it in
     * `to` gets the outcome, or itself where that is invalid; two may be each
     * other's. */
    OVRIG_SHAPE_MIRROR = 7,
    /* Authors ovrig_scene_pose_goal's values for the pose `prim`. A control
     * with time samples gets one at the scene time. */
    OVRIG_SHAPE_GO_TO_POSE = 8,
    /* Gives the samples `shapes` the offsets beside each in `deltas`, in place
     * of all it has, or with `flag` on top of it. */
    OVRIG_SHAPE_PASTE = 9,
    /* Drops the offsets of the samples `shapes` no longer than `amount`. */
    OVRIG_SHAPE_PRUNE = 10,
    /* Makes the offsets of the samples `shapes` `amount` times as long; 0
     * leaves them without any. */
    OVRIG_SHAPE_SCALE = 11,
    /* Turns `shapes` on with `flag`, else off: they keep their offsets and
     * what drives them, and the rig, which is compiled again, is without
     * them. */
    OVRIG_SHAPE_TURN = 12
} ovrig_shape_op_t;

typedef struct ovrig_shape_edit_t {
    ovrig_shape_op_t op;
    ovrig_path_id_t prim;
    ovrig_path_id_t other;
    ovrig_str_t name;
    const ovrig_path_id_t *shapes;
    uint32_t shape_count;
    uint32_t axis; /* 0, 1 or 2 */
    float amount;
    bool flag;
    bool from_positive;
    /* One for each of `shapes`. */
    const ovrig_path_id_t *to;          /* OVRIG_SHAPE_MIRROR */
    const ovrig_str_t *names;           /* OVRIG_SHAPE_DUPLICATE */
    const ovrig_shape_deltas_t *deltas; /* OVRIG_SHAPE_PASTE */
    /* OVRIG_SHAPE_PASTE, OVRIG_SHAPE_SCALE: only these points, or with none
     * all. The offsets of the others stay. One of them that `deltas` has
     * nothing for loses its own, but not with `flag`. */
    const uint32_t *points;
    uint32_t point_count;
} ovrig_shape_edit_t;

/* Queues an edit of a mesh's shapes: one op of an ordinary edit, undone with
 * it. One of several does what it can: it is refused when none of them can
 * take it, and otherwise ovrig_scene_shape_result says which could not. The
 * stage changes once, however many they are. The arrays are copied. */
OVRIG_API ovrig_status_t ovrig_edit_shape(ovrig_edit_t *edit,
                                          const ovrig_shape_edit_t *shape);

/* How one of the shapes an edit was given fared. */
typedef struct ovrig_shape_item_t {
    ovrig_path_id_t of;
    ovrig_path_id_t prim;   /* what was made of it or changed, by its name
                               now; invalid with neither */
    ovrig_path_id_t shared; /* the one before it that has the same offsets,
                               whose edit was its too; or invalid */
    ovrig_str_t reason;     /* why it could not be done; or empty */
    /* An edit of offsets: the points the sample then moves, and of a mirror
     * those whose offset has no other side to go to. */
    uint32_t touched;
    uint32_t unmatched_count;
    const uint32_t *unmatched;
} ovrig_shape_item_t;

/* What the last shape edit of the last commit that had one did. */
typedef struct ovrig_shape_result_t {
    ovrig_str_t reason;   /* why it was refused; empty when it landed */
    ovrig_path_id_t prim; /* what it made or changed, by its name now, or the
                             first of it */
    ovrig_path_id_t pose; /* OVRIG_SHAPE_CREATE_AT_POSE: the new pose */
    /* And the pose whose weight it changes most, somewhere on the ways
     * between any two of the poses and the rest that is not its own, with by
     * how much, up or down; negative where that is not known. */
    ovrig_path_id_t most_changed;
    float largest_change;
    float weight; /* OVRIG_SHAPE_GO_TO_POSE: what the pose has all the way
                     there; 0 for neutral, which is not asked of the rig */
    /* One for each of an edit's `shapes`, but for those that make or combine
     * a shape. */
    uint32_t item_count;
    const ovrig_shape_item_t *items;
} ovrig_shape_result_t;

/* OVRIG_NOT_FOUND before any. Borrowed until the next commit. */
OVRIG_API ovrig_status_t ovrig_scene_shape_result(
    ovrig_scene_t *scene, ovrig_shape_result_t *out_result);

/* The weights some influences have, to keep and paste. */
typedef struct ovrig_skin_clip_t {
    const uint32_t *influences;
    uint32_t influence_count;
    uint32_t mesh_points;   /* how many points the mesh has */
    const uint32_t *points; /* that any of them has weight on, ascending */
    const float *weights;   /* influence_count for each of those */
    uint32_t point_count;
} ovrig_skin_clip_t;

/* Borrowed until the next call. */
OVRIG_API ovrig_status_t ovrig_scene_skin_clip(ovrig_scene_t *scene,
                                               ovrig_path_id_t mover,
                                               const uint32_t *influences,
                                               uint32_t count,
                                               ovrig_skin_clip_t *out_clip);

typedef enum ovrig_skin_op_t {
    /* Takes all their weight away. What they had goes to the others at the
     * point, or where there is none to those nearby. They stay influences of
     * the mover. */
    OVRIG_SKIN_REMOVE = 0,
    /* Drops their weights below `amount`. */
    OVRIG_SKIN_PRUNE = 1,
    /* Evens each out over the mesh, `amount` of the way, `iterations`
     * times. */
    OVRIG_SKIN_SMOOTH = 2,
    /* Gives each one's partner across `axis` of the mesh at rest what it has,
     * from the side where it has most. For one in the middle, and for a pair
     * that are both given, from that of the greater coordinates with
     * from_positive. */
    OVRIG_SKIN_MIRROR = 3,
    /* Gives them the weights in `clip`: the first for the first of as many
     * influences, and their total for any other number, shared as a stroke
     * shares it. */
    OVRIG_SKIN_PASTE = 4
} ovrig_skin_op_t;

typedef struct ovrig_skin_edit_t {
    ovrig_skin_op_t op;
    float amount;
    ovrig_path_id_t mover;
    const uint32_t *influences;
    const uint32_t *locked; /* those of the skin whose weights are to stay */
    uint32_t influence_count;
    uint32_t locked_count;
    uint32_t iterations;
    uint32_t axis; /* 0, 1 or 2 */
    bool from_positive;
    const ovrig_skin_clip_t *clip;
} ovrig_skin_edit_t;

/* Queues an edit of what some influences have over a whole skin, one op of an
 * ordinary edit, undone with it: the others that are not locked take up what
 * these gain or lose. As with ovrig_edit_shape, one of several does what it
 * can. The arrays are copied. */
OVRIG_API ovrig_status_t ovrig_edit_skin(ovrig_edit_t *edit,
                                         const ovrig_skin_edit_t *skin);

/* How one of the influences an edit was given fared. */
typedef struct ovrig_skin_item_t {
    uint32_t influence;
    uint32_t touched; /* points where its weight, or its partner's, is
                         another */
    ovrig_str_t reason; /* why it could not be done; or empty */
} ovrig_skin_item_t;

/* What the last such edit did. */
typedef struct ovrig_skin_result_t {
    ovrig_str_t reason; /* why it was refused; empty when it landed */
    const ovrig_skin_item_t *items;
    uint32_t item_count;
    uint32_t touched; /* points whose weights it changed */
    /* Those where not all of it could be done, as nothing unlocked was there
     * or near to take the weight, ascending. */
    const uint32_t *unreached;
    uint32_t unreached_count;
} ovrig_skin_result_t;

/* OVRIG_NOT_FOUND before any. Borrowed until the next commit. */
OVRIG_API ovrig_status_t ovrig_scene_skin_result(
    ovrig_scene_t *scene, ovrig_skin_result_t *out_result);

/* ---- Change notices ---------------------------------------------------- */

typedef enum ovrig_change_kind {
    OVRIG_CHANGE_VALUE = 0,     /* attribute values only */
    OVRIG_CHANGE_STRUCTURE = 1, /* prims, properties, arcs, topology */
    OVRIG_CHANGE_RIG = 2,       /* a rig recompiled */
    OVRIG_CHANGE_LAYERS = 3     /* layer stack, muting, edit target */
} ovrig_change_kind_t;

typedef struct ovrig_change {
    ovrig_change_kind_t kind;
    ovrig_path_id_t path;
} ovrig_change_t;

/* Drains up to capacity pending changes. *out_count < capacity means drained. */
OVRIG_API ovrig_status_t ovrig_scene_poll_changes(ovrig_scene_t *scene,
                                                  ovrig_change_t *out_changes,
                                                  uint32_t capacity,
                                                  uint32_t *out_count);

#ifdef __cplusplus
}
#endif

#endif /* OVRIG_SCENE_H */
