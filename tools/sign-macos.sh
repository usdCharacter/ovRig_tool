#!/bin/bash
# Code-sign the ovRig macOS bundle (the ovRig.app inside $1) and, when
# notary credentials are present, notarize and staple it. The same process
# as usdRig's packaging/sign-macos.sh, and the same secrets.
#
#   tools/sign-macos.sh dist/stage/ovrig-0.2.0-macos-arm64
#
# Inputs (environment):
#   MACOS_SIGNING_IDENTITY   "Developer ID Application: Name (TEAMID)";
#                            "-" signs ad hoc (test runs: no timestamp, no
#                            notarization); unset -> warn and exit 0
#                            (unsigned build), unless
#                            OVRIG_REQUIRE_NOTARIZATION is 1
#   AC_API_KEY_ID, AC_API_ISSUER_ID, AC_API_KEY_PATH
#                            App Store Connect API key; all three set ->
#                            the .app is zipped, notarized, and stapled
#   OVRIG_REQUIRE_NOTARIZATION
#                            1 -> a missing or ad hoc signing identity, or
#                            missing notary credentials, are an error, not
#                            a warning. The release workflow sets this for
#                            every published release, so a release can
#                            never ship unsigned or unnotarized.
#
# Every Mach-O and every nested bundle in the app is signed with the
# hardened runtime, innermost first, then the .app itself with the
# entitlements. Symlinked binaries are signed once, at their real path.
# Resources/bin/ovrig also gets the entitlements: the launcher hands it
# DYLD_LIBRARY_PATH and PXR_PLUGINPATH_NAME, and it loads OpenUSD and
# RigExec plugins with dlopen. Any patching (install names, rpath,
# stripping) must happen before this runs: it invalidates signatures.
set -euo pipefail

bundle="${1:?usage: sign-macos.sh <bundle-dir>}"
app="$bundle/ovRig.app"
entitlements="$(cd "$(dirname "$0")" && pwd)/ovRig.entitlements"
require="${OVRIG_REQUIRE_NOTARIZATION:-0}"

if [ -z "${MACOS_SIGNING_IDENTITY:-}" ]; then
    if [ "$require" = "1" ]; then
        echo "error: MACOS_SIGNING_IDENTITY not set: refusing to" \
            "publish an UNSIGNED bundle" >&2
        exit 1
    fi
    echo "warning: MACOS_SIGNING_IDENTITY not set: bundle stays UNSIGNED" >&2
    exit 0
fi
test -d "$app" || { echo "no ovRig.app in $bundle" >&2; exit 1; }

if [ "$MACOS_SIGNING_IDENTITY" = "-" ]; then
    if [ "$require" = "1" ]; then
        echo "error: an ad hoc signature cannot be notarized: refusing to" \
            "publish" >&2
        exit 1
    fi
    timestamp=--timestamp=none
else
    timestamp=--timestamp
fi

sign_plain() {
    codesign --force --options runtime "$timestamp" \
        --sign "$MACOS_SIGNING_IDENTITY" "$1"
}
sign_entitled() {
    codesign --force --options runtime "$timestamp" \
        --entitlements "$entitlements" \
        --sign "$MACOS_SIGNING_IDENTITY" "$1"
}

# The app's launcher (as part of the .app) and the ovRig executable it
# runs get the entitlements; libraries and plugins do not.
needs_entitlements() {
    case "$1" in
        */Contents/Resources/bin/ovrig) return 0 ;;
        *.app) return 0 ;;
        *) return 1 ;;
    esac
}

# Collect every signable, innermost first. Regular Mach-O files and
# symlinks to them (signed once, at the resolved path), plus nested
# bundle directories, which must be signed as bundles to seal their
# resources. Sorting by descending path length signs nested code
# before the bundle that contains it.
{
    app_real="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$app")"
    find "$app" \( -type f -o -type l \) | while IFS= read -r file; do
        resolved="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$file")"
        if [ -f "$resolved" ] && file -b "$resolved" | grep -q "Mach-O"; then
            case "$resolved" in
                "$app_real"/*) echo "$resolved" ;;
                *) echo "error: Mach-O symlink escapes the bundle:" \
                       "$file -> $resolved" >&2; exit 1 ;;
            esac
        fi
    done
    find "$app_real" -type d \( -name "*.framework" -o -name "*.app" \
        -o -name "*.xpc" -o -name "*.appex" \) | while IFS= read -r dir; do
        if [ "$dir" != "$app_real" ]; then
            echo "$dir"
        fi
    done
} | sort -u | awk '{ print length, $0 }' | sort -rn | cut -d' ' -f2- | \
while IFS= read -r target; do
    if needs_entitlements "$target"; then
        sign_entitled "$target"
    else
        sign_plain "$target"
    fi
done

sign_entitled "$app"
codesign --verify --deep --strict --verbose=2 "$app"

if [ "$MACOS_SIGNING_IDENTITY" = "-" ]; then
    echo "warning: signed ad hoc for testing: NOT notarized" >&2
elif [ -n "${AC_API_KEY_ID:-}" ] && [ -n "${AC_API_ISSUER_ID:-}" ] && \
   [ -n "${AC_API_KEY_PATH:-}" ]; then
    notary_dir="$(mktemp -d)"
    trap 'rm -rf "$notary_dir"' EXIT
    zip_file="$notary_dir/ovRig.zip"
    result_file="$notary_dir/submission.json"
    ditto -c -k --keepParent "$app" "$zip_file"
    submit_exit=0
    xcrun notarytool submit "$zip_file" \
        --key "$AC_API_KEY_PATH" --key-id "$AC_API_KEY_ID" \
        --issuer "$AC_API_ISSUER_ID" --wait --output-format json \
        > "$result_file" || submit_exit=$?
    cat "$result_file"
    read -r submission_id status < <(python3 - "$result_file" <<'PYNOTARY'
import json
import sys

try:
    with open(sys.argv[1], encoding="utf-8") as stream:
        result = json.load(stream)
    print(result.get("id") or "-", result.get("status") or "-")
except (OSError, ValueError, AttributeError):
    print("- -")
PYNOTARY
    )
    if [ "$submit_exit" != "0" ] || [ "$status" != "Accepted" ]; then
        echo "error: notarization not accepted (status: $status," \
            "submit exit: $submit_exit, submission: $submission_id)" >&2
        if [ "$submission_id" != "-" ]; then
            xcrun notarytool log "$submission_id" \
                --key "$AC_API_KEY_PATH" --key-id "$AC_API_KEY_ID" \
                --issuer "$AC_API_ISSUER_ID" || \
                echo "warning: could not retrieve notarization log" >&2
        fi
        exit 1
    fi
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    spctl -a -t exec -vvv "$app"
    echo "notarized and stapled"
elif [ "$require" = "1" ]; then
    echo "error: App Store Connect key incomplete: refusing to" \
        "publish a signed but NOT notarized bundle" >&2
    exit 1
else
    echo "warning: App Store Connect key incomplete: signed but NOT notarized" >&2
fi
