#!/usr/bin/env bash
# Bundles the dylib dependencies of the main app executable (currently just
# libheif + its own dependency chain, e.g. libde265) so the packaged .app
# doesn't rely on Homebrew being installed on the end user's machine, then
# does a final pass over the *whole* shared lib/ directory (ffmpeg's own
# dylibs included) fixing two problems that otherwise crash or hang the
# packaged app at launch — found by actually launching a real downloaded
# release build, not by reasoning about it:
#
# 1. dylibbundler, when a dylib depends on ANOTHER bundled dylib, adds the
#    rewritten dependency (`@rpath/libfoo.dylib`) but gives the DEPENDENT
#    dylib a literal, nonsensical rpath entry of "@rpath/" itself — which
#    can never resolve to anything, since @rpath is a placeholder that
#    needs a *real* rpath to resolve through, not another placeholder.
#    Fixed by replacing it with `@loader_path/` (the dylib's own
#    directory, where its sibling dylibs actually live).
#
# 2. Tauri enables hardened runtime by default. A hardened-runtime process
#    can only load dylibs signed by the same Team ID as itself — and ours
#    are ad-hoc (no paid Apple Developer certificate), so this fails
#    unconditionally regardless of how correctly the dylibs are signed.
#    The fix is accepting the `disable-library-validation` entitlement
#    (apps/desktop/src-tauri/entitlements.plist, wired up as
#    bundle.macOS.entitlements in tauri.macos.conf.json for the main app
#    bundle) — applied here directly to the ffmpeg/ffprobe sidecars too,
#    since Tauri's `entitlements` config is not known to extend to
#    externalBin sidecars the way it does the main app bundle.
#
# This has to run as a separate step (wired up as Tauri's
# `beforeBundleCommand` in tauri.macos.conf.json) because, unlike the
# sidecar, markit-desktop doesn't exist yet when fetch-ffmpeg.sh runs —
# it's produced by `cargo build`, which Tauri runs itself right before
# this hook fires. Because it runs *after* fetch-ffmpeg.sh, this is also
# the right place for the final whole-directory dylib pass below.

set -euo pipefail

case "$(uname -s)" in
  Darwin) ;;
  *)
    exit 0
    ;;
esac

PROFILE="${1:-release}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/target/$PROFILE/markit-desktop"
BINARIES_DIR="$REPO_ROOT/apps/desktop/src-tauri/binaries"
LIB_DIR="$BINARIES_DIR/lib"
ENTITLEMENTS="$REPO_ROOT/apps/desktop/src-tauri/entitlements.plist"

if [ ! -f "$BIN" ]; then
  echo "error: $BIN not found (expected cargo to have built it already)" >&2
  exit 1
fi

if ! command -v dylibbundler >/dev/null; then
  echo "error: dylibbundler not found. Install it: brew install dylibbundler" >&2
  exit 1
fi

mkdir -p "$LIB_DIR"
# dylibbundler gets its own fresh, private scratch directory rather than
# writing straight into the shared LIB_DIR (which fetch-ffmpeg.sh already
# populated by this point): it reliably gets stuck in an infinite retry
# loop when its destination already contains dylibs from a prior run that
# it already rewrote to reference each other via @rpath — it can't
# resolve those back to a real source file and just spins (confirmed
# empirically). The results are merged into LIB_DIR with a plain `cp`
# afterward, which has no such issue — see fetch-ffmpeg.sh for the same
# pattern, used there for exactly the same reason.
SCRATCH_LIB_DIR="$BINARIES_DIR/.lib-heif-scratch"
rm -rf "$SCRATCH_LIB_DIR"
dylibbundler -od -b -x "$BIN" -d "$SCRATCH_LIB_DIR" -p '@rpath/' >/dev/null
cp -f "$SCRATCH_LIB_DIR"/*.dylib "$LIB_DIR/"
rm -rf "$SCRATCH_LIB_DIR"

# Same two-rpath trick as the ffmpeg sidecar: the flat `lib/` next to the
# binary covers `tauri dev`/`cargo test`-style layouts, `../Resources/lib`
# covers the packaged .app's Contents/MacOS + Contents/Resources/lib split.
install_name_tool \
  -add_rpath '@executable_path/lib' \
  -add_rpath '@executable_path/../Resources/lib' \
  "$BIN"
codesign --force --sign - --options runtime --entitlements "$ENTITLEMENTS" "$BIN"

# Belt-and-suspenders: apply the same entitlement directly to the ffmpeg/
# ffprobe sidecar *source* binaries too, in case Tauri's bundle.macOS
# .entitlements config doesn't extend to externalBin sidecars the way it
# does the main app bundle. Tauri still re-signs its own copy of these
# inside the .app afterward, but starting from an entitled signature here
# is the most we can control from this side of that step.
for sidecar in "$BINARIES_DIR"/ffmpeg-* "$BINARIES_DIR"/ffprobe-*; do
  [ -f "$sidecar" ] || continue
  codesign --force --sign - --options runtime --entitlements "$ENTITLEMENTS" "$sidecar"
done

# Final pass over every dylib now in lib/ — the union of what
# fetch-ffmpeg.sh staged (ffmpeg's own libav* libraries plus its
# third-party codec deps) and what this script just staged (libheif's
# chain) — fixing the bogus "@rpath/" rpath entry described above on
# whichever ones have it (anything that itself depends on another
# bundled dylib), then re-signing.
for dylib in "$LIB_DIR"/*.dylib; do
  [ -f "$dylib" ] || continue
  while otool -l "$dylib" | grep -q 'path @rpath/ '; do
    install_name_tool -delete_rpath '@rpath/' "$dylib"
  done
  if ! otool -l "$dylib" | grep -q 'path @loader_path/ '; then
    install_name_tool -add_rpath '@loader_path/' "$dylib"
  fi
  codesign --force --sign - --options runtime "$dylib"
done

echo "bundled $(ls "$LIB_DIR" | wc -l | tr -d ' ') dylib(s) total into $LIB_DIR"
