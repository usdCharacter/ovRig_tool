// Background warming: the frames around the playhead, evaluated ahead of
// being shown and kept until the stage changes.
//
// The owner freezes each rig's program (RigExecFreezeProgram), which takes
// long enough to be asked for by itself (Prepare), samples a frame's inputs through a prepared burst cache
// (RigExecSampleFrameInputsWithBurstCache) and hands the worker values only;
// a worker evaluates them (RigExecEvaluateFrozen) on a workspace of its own
// and hands the frame back. Workers never see the stage or an evaluator.
//
// No locks: each worker has a single-producer, single-consumer ring in each
// direction, and a job belongs to whichever side holds its pointer. The owner
// never waits on a worker; Service collects what has come back and tops the
// rings up. An edit bumps the epoch and cancels: what comes back from before
// it is dropped.
#ifndef OVRIG_SCENE_WARM_H
#define OVRIG_SCENE_WARM_H

#include "rigExec/api/frameReader.h"
#include "rigExec/api/rigEvaluator.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

namespace ovrig {

class Warmer {
public:
    Warmer();
    ~Warmer();
    // One that was moved from can only be destroyed.
    Warmer(Warmer &&other) noexcept;
    Warmer(const Warmer &) = delete;
    Warmer &operator=(const Warmer &) = delete;

    // Ends the workers, dropping what they are at, and waits for them. Nothing
    // warms from then on. They yield to every other thread, so on a busy
    // machine this takes long: not for whoever holds a lock. They take none.
    void Stop();

    // Whether there are workers to warm on.
    bool Enabled() const;

    // The stage changed: every kept frame and every job in flight is void.
    void Invalidate();

    // Collects finished frames and queues more around `time`, nearest
    // first and ahead before behind, inside [start, end]. While the shown
    // time moves a frame or a few at a time (playback), the frames ahead of
    // it in that direction are all asked for before any behind it. `rigs` are the
    // scene's evaluators, settled at the stage as it stands; `frameBytes`
    // is what one frame of all of them weighs. Sampling stops after
    // `budgetMs`. With `hold` it only collects, as it does while the rigs
    // are not prepared for the stage as it stands: it is then due.
    void Service(const std::vector<rigExec::RigExecRigEvaluator *> &rigs,
                 double time, double start, double end, size_t frameBytes,
                 double budgetMs, bool hold);

    // Whether the last Service found frames to warm and a rig that has to
    // be prepared first. Nothing warms until Prepare.
    bool Due() const;

    // One step of making a rig ready for the stage as it stands: freezing it,
    // or sampling a first frame. A step takes tens of milliseconds to half a
    // second on a character, so it is not for a thread that draws. Due says
    // whether there is another.
    void Prepare(const std::vector<rigExec::RigExecRigEvaluator *> &rigs,
                 double time);

    // About how long the steps still to take will last together, in
    // milliseconds: by the size of the rigs' programs and what it has taken.
    double
    PrepareCost(const std::vector<rigExec::RigExecRigEvaluator *> &rigs) const;

    // The frame kept for one rig at a whole time, or null.
    rigExec::RigExecSharedFrame Find(long long frame, size_t rig) const;

    // Keeps a frame the owner evaluated itself.
    void Store(long long frame, size_t rig, size_t rigCount,
               rigExec::RigExecSharedFrame result);

    // Whether every rig's frame is kept at a whole time.
    bool Ready(long long frame) const;

    // Whether a job for a whole time is queued or running.
    bool Warming(long long frame) const;

    // Frames workers have handed back and the owner kept, since open.
    uint64_t Warmed() const;

private:
    struct Impl;
    std::unique_ptr<Impl> _impl;
};

} // namespace ovrig

#endif
