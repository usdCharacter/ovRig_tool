/* ovRig.app's launcher (Contents/MacOS/ovRig). It points the loader and
 * OpenUSD at the libraries and plugins in Contents/Resources, then runs
 * Contents/Resources/bin/ovrig with the given arguments; with none (a
 * double-click in the Finder) it opens the rolling-ball tutorial.
 *
 * A compiled launcher rather than a script, so the bundle's main
 * executable is Mach-O and signs and notarizes like usdRig's. Built by
 * tools/package_release.py:
 *   clang -O2 -mmacosx-version-min=13.0 \
 *     -DOVRIG_PLUGIN_DIRS='"lib/usd/a/resources:lib/usd/b/resources"' \
 *     -o ovRig tools/macos_launcher.c
 * OVRIG_PLUGIN_DIRS lists the RigExec plugin folders relative to
 * Resources/rigexec, separated by ':'. */
#include <errno.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifndef OVRIG_PLUGIN_DIRS
#error "define OVRIG_PLUGIN_DIRS"
#endif

static const char *TUTORIAL = "usdRig/docs/examples/tutorial_rolling_ball.usda";

static void fail(const char *what) {
    fprintf(stderr, "ovRig: %s: %s\n", what, strerror(errno));
    exit(127);
}

/* Puts `value` in front of the variable's current value. */
static void prepend(const char *name, const char *value) {
    const char *old = getenv(name);
    char *joined = NULL;
    if (old && *old) {
        if (asprintf(&joined, "%s:%s", value, old) < 0) fail("asprintf");
    } else if (!(joined = strdup(value))) {
        fail("strdup");
    }
    if (setenv(name, joined, 1) != 0) fail("setenv");
    free(joined);
}

int main(int argc, char **argv) {
    char raw[PATH_MAX];
    uint32_t size = sizeof raw;
    if (_NSGetExecutablePath(raw, &size) != 0) {
        fprintf(stderr, "ovRig: executable path too long\n");
        return 127;
    }
    char contents[PATH_MAX];
    if (!realpath(raw, contents)) fail(raw);
    /* .../ovRig.app/Contents/MacOS/ovRig -> .../ovRig.app/Contents */
    for (int i = 0; i < 2; ++i) {
        char *slash = strrchr(contents, '/');
        if (!slash) { fprintf(stderr, "ovRig: unexpected path %s\n", contents); return 127; }
        *slash = '\0';
    }
    char *res = NULL, *libs = NULL, *exe = NULL, *layer = NULL;
    if (asprintf(&res, "%s/Resources", contents) < 0) fail("asprintf");
    if (asprintf(&libs, "%s/lib:%s/rigexec/lib:%s/usd/lib", res, res, res) < 0) fail("asprintf");
    if (asprintf(&exe, "%s/bin/ovrig", res) < 0) fail("asprintf");
    if (asprintf(&layer, "%s/%s", res, TUTORIAL) < 0) fail("asprintf");
    prepend("DYLD_LIBRARY_PATH", libs);

    /* Each plugin folder, made absolute under Resources/rigexec. */
    char *dirs = strdup(OVRIG_PLUGIN_DIRS), *plugins = NULL;
    if (!dirs) fail("strdup");
    for (char *dir = strtok(dirs, ":"); dir; dir = strtok(NULL, ":")) {
        char *next = NULL;
        if (asprintf(&next, "%s%s%s/rigexec/%s", plugins ? plugins : "",
                     plugins ? ":" : "", res, dir) < 0) fail("asprintf");
        free(plugins);
        plugins = next;
    }
    if (plugins) prepend("PXR_PLUGINPATH_NAME", plugins);

    /* Older macOS passes -psn_... when the Finder opens an app. */
    char **args = calloc((size_t)argc + 8, sizeof *args);
    if (!args) fail("calloc");
    int n = 0;
    args[n++] = exe;
    for (int i = 1; i < argc; ++i)
        if (strncmp(argv[i], "-psn_", 5) != 0) args[n++] = argv[i];
    if (n == 1) {
        args[n++] = "--layer";
        args[n++] = layer;
        args[n++] = "--workspace";
        args[n++] = "animate";
        args[n++] = "--size";
        args[n++] = "1600x900";
    }
    args[n] = NULL;
    execv(exe, args);
    fail(exe);
    return 127;
}
