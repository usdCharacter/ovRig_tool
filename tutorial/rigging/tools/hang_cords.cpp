// Hangs the rigging course's cloth strips at rest with usdRig's own cloth
// solver, the one ovRig's cloth mover runs, so the starter's strips already
// sit where the cloth would settle them and stand still when the cloth is
// added. hang_cords.py writes the input and reads the output; see there.
//
//   hang_cords IN OUT TICKS DAMPING CHECK_WINDOW TETHER_SLACK
//
// IN holds "n faces corners", the rest points (n lines of x y z), the face
// vertex counts, the face vertex indices, a pin weight per point (1 pinned,
// 0 free) and the points to start from (n lines). The cloth settles over
// TICKS still frames at 24 frames a second, with the solver's defaults
// (bend compliance 0.001, stretch 0, tethers on) but the lesson's tether
// slack, and gravity -9.81 m/s/s along Z. OUT gets the settled points, n
// lines.
//
// The check then solves CHECK_WINDOW frames from the settled points at the
// lesson's damping of 2, as a still arm plays, and prints how far the strips
// moved: near zero means the cords will hang still.
//
// Build with the usdRig submodule's headers only:
//   c++ -O2 -std=c++17 -I../../../extern/usdRig/libs hang_cords.cpp -o hang_cords
#include "rigExecMath/clothKernel.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <vector>

using namespace rigExec;

namespace {

bool Solve(const RigExecClothMesh &mesh, const RigExecClothSettings &settings,
           const std::vector<float> &start, float damping, int ticks, std::vector<float> *out)
{
    RigExecClothParameters parameters;
    parameters.gravity[0] = 0;
    parameters.gravity[1] = 0;
    parameters.gravity[2] = -9.81f;
    parameters.damping = damping;
    std::vector<RigExecClothTick> history(ticks + 1);
    for (auto &tick : history) {
        tick.entering = start.data();
        tick.parameters = parameters;
    }
    RigExecClothColliders colliders;
    RigExecClothWorkspace workspace;
    std::string why;
    out->assign(start.size(), 0.f);
    if (!RigExecSolveCloth(mesh, colliders, settings, history.data(), history.size(), 1.0 / 24.0,
                           &workspace, out->data(), &why)) {
        std::fprintf(stderr, "hang_cords: %s\n", why.c_str());
        return false;
    }
    return true;
}

double Farthest(const std::vector<float> &a, const std::vector<float> &b)
{
    double worst = 0;
    for (size_t i = 0; i + 2 < a.size(); i += 3) {
        const double x = a[i] - b[i], y = a[i + 1] - b[i + 1], z = a[i + 2] - b[i + 2];
        worst = std::max(worst, std::sqrt(x * x + y * y + z * z));
    }
    return worst;
}

}  // namespace

int main(int argc, char **argv)
{
    if (argc != 7) {
        std::fprintf(stderr, "usage: hang_cords IN OUT TICKS DAMPING CHECK_WINDOW TETHER_SLACK\n");
        return 2;
    }
    const int ticks = std::atoi(argv[3]);
    const float damping = static_cast<float>(std::atof(argv[4]));
    const int window = std::atoi(argv[5]);
    const float slack = static_cast<float>(std::atof(argv[6]));

    std::ifstream in(argv[1]);
    size_t n = 0, faces = 0, corners = 0;
    in >> n >> faces >> corners;
    std::vector<float> rest(3 * n), start(3 * n), pins(n);
    std::vector<int> counts(faces), indices(corners);
    for (auto &v : rest) in >> v;
    for (auto &c : counts) in >> c;
    for (auto &c : indices) in >> c;
    for (auto &w : pins) in >> w;
    for (auto &v : start) in >> v;
    if (!in) {
        std::fprintf(stderr, "hang_cords: could not read %s\n", argv[1]);
        return 1;
    }

    // The window settings only choose where a playing cloth's history
    // starts; each solve here is handed its whole history.
    RigExecClothSettings settings;
    settings.tetherSlack = slack;
    RigExecClothMesh mesh;
    std::string why;
    if (!RigExecBuildClothMesh(n, counts.data(), faces, indices.data(), corners, false, rest.data(),
                               pins.data(), settings, &mesh, &why)) {
        std::fprintf(stderr, "hang_cords: %s\n", why.c_str());
        return 1;
    }

    std::vector<float> settled, check;
    if (!Solve(mesh, settings, start, damping, ticks, &settled) ||
        !Solve(mesh, settings, settled, 2.f, window, &check)) {
        return 1;
    }
    std::printf("settling moved the strips up to %.1f mm\n", 1000 * Farthest(settled, start));
    std::printf("a still arm over %d frames moves them up to %.2f mm\n", window,
                1000 * Farthest(check, settled));

    std::ofstream out(argv[2]);
    out.precision(9);
    for (size_t i = 0; i < 3 * n; ++i) out << settled[i] << (i % 3 == 2 ? "\n" : " ");
    return out ? 0 : 1;
}
