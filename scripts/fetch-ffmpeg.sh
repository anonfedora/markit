#!/usr/bin/env bash
# Stages ffmpeg/ffprobe as Tauri sidecar binaries for LOCAL development, by
# copying whatever `ffmpeg`/`ffprobe` are already on PATH into
# apps/desktop/src-tauri/binaries/ under the naming convention Tauri's
# bundler expects: <name>-<target-triple>[.exe]
#
# This is NOT how you should source binaries for CI/release builds across
# platforms you aren't currently running on — see the per-OS notes below.
#
# NOTE (licensing): most prebuilt ffmpeg binaries, including Homebrew's and
# the ones linked below, are built with --enable-gpl --enable-libx264. If
# you ship this binary in a distributed installer, that carries GPL
# redistribution obligations (license text + a source offer) for the
# ffmpeg binary itself. Not yet addressed in this repo — handle before any
# public release. See docs/THIRD-PARTY-NOTICES.md.
#
# CI / other platforms:
#   - Linux (x86_64-unknown-linux-gnu / aarch64-unknown-linux-gnu):
#       static builds from https://github.com/BtbN/FFmpeg-Builds/releases
#   - Windows (x86_64-pc-windows-msvc):
#       builds from https://www.gyan.dev/ffmpeg/builds/ or the BtbN releases above
#   - macOS (x86_64-apple-darwin / aarch64-apple-darwin):
#       `brew install ffmpeg` on a runner matching the target arch, then
#       copy from `$(brew --prefix)/bin`, as this script does locally.

set -euo pipefail

BIN_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/apps/desktop/src-tauri/binaries"
mkdir -p "$BIN_DIR"

TRIPLE="$(rustc -vV | awk '/^host:/ { print $2 }')"
if [ -z "$TRIPLE" ]; then
  echo "error: could not determine the current Rust target triple (is rustc on PATH?)" >&2
  exit 1
fi

SUFFIX=""
case "$TRIPLE" in
  *windows*) SUFFIX=".exe" ;;
esac

DEST_PATHS=()
for name in ffmpeg ffprobe; do
  src="$(command -v "$name" || true)"
  if [ -z "$src" ]; then
    echo "error: '$name' not found on PATH. Install it first (e.g. \`brew install ffmpeg\`)." >&2
    exit 1
  fi
  # Chocolatey installs a tiny shim executable on PATH, not the real
  # binary — copying the shim breaks once it's moved out of its original
  # install location (it can no longer find what it redirects to; confirmed
  # by a real CI failure: "Cannot find file at '..\lib\ffmpeg\tools\...'").
  # Resolve straight to choco's actual binary when present.
  case "$TRIPLE" in
    *windows*)
      choco_real="/c/ProgramData/chocolatey/lib/${name}/tools/${name}/bin/${name}.exe"
      if [ -f "$choco_real" ]; then
        src="$choco_real"
      fi
      ;;
  esac
  dest="$BIN_DIR/${name}-${TRIPLE}${SUFFIX}"
  cp "$(readlink -f "$src" 2>/dev/null || greadlink -f "$src" 2>/dev/null || echo "$src")" "$dest" 2>/dev/null || cp "$src" "$dest"
  chmod +x "$dest"
  DEST_PATHS+=("$dest")
  echo "staged $dest  (from $src)"
done

case "$TRIPLE" in
  *apple-darwin*)
    # Homebrew's ffmpeg dynamically links ~20-40 .dylib files at absolute
    # /opt/homebrew/... paths — copying just the executable produces a
    # binary that only runs on THIS machine. dylibbundler collects the
    # dependency tree next to the binary and rewrites its load paths to be
    # self-contained, so the result actually survives being shipped.
    if ! command -v dylibbundler >/dev/null; then
      echo "error: dylibbundler not found. Install it: brew install dylibbundler" >&2
      exit 1
    fi
    # @rpath (not a hardcoded @executable_path/... prefix) because the lib
    # folder sits in a different place relative to the binary depending on
    # context: a sibling `lib/` next to the sidecar in `target/debug/`
    # during `tauri dev`/`cargo test`, vs `../Resources/lib/` once Tauri's
    # bundler places the sidecar in Contents/MacOS/ and the `resources`
    # config lands the dylibs in Contents/Resources/lib/ for a packaged
    # .app. Registering both search paths via -add_rpath lets the same
    # bundled binary resolve correctly in either layout.
    LIB_DIR="$BIN_DIR/lib"
    # dylibbundler gets its own fresh, private scratch directory (via -od,
    # safe here since nothing else uses this one) rather than writing
    # straight into the shared LIB_DIR: bundle-macos-app-dylibs.sh (run
    # later, for markit-desktop/libheif) shares that directory, and
    # dylibbundler reliably gets stuck in an infinite retry loop when its
    # destination already contains dylibs from a PRIOR run that it already
    # rewrote to reference each other via @rpath — it can't resolve those
    # back to a real source file and just spins (confirmed empirically,
    # not merely suspected: it has to be a clean directory every time).
    # The results are merged into LIB_DIR with a plain `cp` afterward,
    # which has no such issue.
    SCRATCH_LIB_DIR="$BIN_DIR/.lib-ffmpeg-scratch"
    rm -rf "$SCRATCH_LIB_DIR"
    args=(-od -b -d "$SCRATCH_LIB_DIR" -p '@rpath/')
    for dest in "${DEST_PATHS[@]}"; do
      args+=(-x "$dest")
    done
    dylibbundler "${args[@]}" >/dev/null
    mkdir -p "$LIB_DIR"
    cp -f "$SCRATCH_LIB_DIR"/*.dylib "$LIB_DIR/"
    rm -rf "$SCRATCH_LIB_DIR"
    for dest in "${DEST_PATHS[@]}"; do
      install_name_tool \
        -add_rpath '@executable_path/lib' \
        -add_rpath '@executable_path/../Resources/lib' \
        "$dest"
      # install_name_tool invalidates the ad-hoc signature dylibbundler just
      # applied — on Apple Silicon, an invalidly-signed binary doesn't just
      # fail to launch, it hangs the process indefinitely. Must re-sign
      # after every post-dylibbundler modification.
      codesign --force --sign - "$dest"
    done
    echo "bundled $(ls "$LIB_DIR" | wc -l | tr -d ' ') dylib(s) into $LIB_DIR"
    ;;
esac

echo
echo "Done. These are gitignored (apps/desktop/src-tauri/binaries/*) and"
echo "machine-local — re-run this script on each machine/CI runner that"
echo "builds the app."
