#!/usr/bin/env bash
# Bundles the dylib dependencies of the main app executable (currently just
# libheif + its own dependency chain, e.g. libde265) so the packaged .app
# doesn't rely on Homebrew being installed on the end user's machine.
#
# This is the same problem — and the same fix — as the ffmpeg sidecar in
# fetch-ffmpeg.sh, just applied to markit-desktop itself instead. It has to
# run as a separate step (wired up as Tauri's `beforeBundleCommand` in
# tauri.macos.conf.json) because, unlike the sidecar, this binary doesn't
# exist yet when fetch-ffmpeg.sh runs — it's produced by `cargo build`,
# which Tauri runs itself right before this hook fires.
#
# Dylibs land in apps/desktop/src-tauri/binaries/lib/, the same directory
# fetch-ffmpeg.sh already bundles ffmpeg/ffprobe's dylibs into — so they
# ride along via the existing `resources` mapping into Contents/Resources/lib
# with no separate tauri.conf.json entry needed.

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
LIB_DIR="$REPO_ROOT/apps/desktop/src-tauri/binaries/lib"

if [ ! -f "$BIN" ]; then
  echo "error: $BIN not found (expected cargo to have built it already)" >&2
  exit 1
fi

if ! command -v dylibbundler >/dev/null; then
  echo "error: dylibbundler not found. Install it: brew install dylibbundler" >&2
  exit 1
fi

mkdir -p "$LIB_DIR"
dylibbundler -od -b -x "$BIN" -d "$LIB_DIR" -p '@rpath/' >/dev/null

# Same two-rpath trick as the ffmpeg sidecar: the flat `lib/` next to the
# binary covers `tauri dev`/`cargo test`-style layouts, `../Resources/lib`
# covers the packaged .app's Contents/MacOS + Contents/Resources/lib split.
install_name_tool \
  -add_rpath '@executable_path/lib' \
  -add_rpath '@executable_path/../Resources/lib' \
  "$BIN"
# install_name_tool invalidates whatever ad-hoc signature `cargo build`'s
# linker applied — re-sign so the binary isn't left in the broken
# "signature present but invalid" state (indefinite hang on Apple Silicon,
# not a clean failure) before Tauri's own bundler re-signs the whole .app.
codesign --force --sign - "$BIN"

echo "bundled $(ls "$LIB_DIR" | wc -l | tr -d ' ') dylib(s) total into $LIB_DIR"
