# markit

Batch-watermark images and videos — a Tauri 2 + Rust desktop app (with a
companion CLI) for macOS, Windows, and Linux, plus a native Android app
for batch-watermarking photos on your phone — built to process hundreds
of files quickly while preserving their original dimensions, format, and
quality.

## Screenshots

**Preview & placement** — dragging a logo watermark onto a photo
![Preview pane with a logo watermark dragged onto a photo](docs/screenshots/preview.png)

**Batch running** — a batch of 86 HEIC files processing, with per-file status
![A batch of 86 HEIC files processing, with per-file status](docs/screenshots/batch-running.png)

**Batch complete** — 86 succeeded, 0 failed
![Batch complete summary: 86 succeeded, 0 failed](docs/screenshots/batch-complete.png)

## Features

**Batch processing**
- Images (PNG, JPEG, BMP, TIFF, WebP, GIF, HEIC/HEIF) and videos (MP4, MOV,
  MKV, AVI, WebM, M4V) in a single run. HEIC (the format iPhones save
  photos in) always comes out as JPEG — there's no viable HEIC re-encode
  path, so the original format isn't preserved for that one case
- Animated GIFs are watermarked frame-by-frame and re-encoded as a new
  animated GIF with the original delays preserved — not just the first
  frame. Animated WebP is skipped with a clear reason rather than silently
  flattened to a still image (the underlying image library can decode
  animated WebP but has no animated WebP *encoder*; static WebP images
  watermark normally)
- Parallel by default — images process on a wide thread pool sized to your
  CPU, video transcodes (heavier per-file) run on a narrower pool so a
  mixed batch doesn't bottleneck on video
- Drag-and-drop a folder or a selection of files onto the app (a dropped
  folder expands to its supported contents), or use the native file picker
- Cancel a running batch at any point — files already in progress finish,
  nothing new starts
- Retry only the files that failed, without re-running the ones that
  already succeeded
- "Show in folder" opens the output directory once a batch completes

**Watermarking**
- **Image logo**: any PNG with a transparent background
- **Text**: six bundled font families (Sans/Roboto, Serif/Merriweather,
  Mono/Roboto Mono, Display/Abril Fatface, Libre Franklin, Raleway) with
  bold/italic where the font actually has that style, custom color, and
  multi-line text
- Placement, size, and opacity are set by dragging directly on a live
  preview, as **relative** (percentage-based) values — so one placement
  applies correctly across a batch of images with completely different
  dimensions, instead of a fixed pixel position
- Same engine and placement model for both images and video (the overlay
  is rendered once, then composited onto images or fed to ffmpeg's overlay
  filter for video)

**Format & quality preservation**
- Output dimensions are always exactly preserved — the watermark is
  composited onto the existing canvas, never resized or cropped
- Lossless formats (PNG, BMP, TIFF) stay pixel-perfect outside the
  watermarked region, including not gaining an alpha channel they didn't
  have
- JPEG quality is configurable (re-encoding is unavoidable for a lossy
  format, visually equivalent at the default of 95, not byte-identical)
- Video is re-encoded at the source's own measured bitrate with audio
  stream-copied unchanged where possible

**Settings**
- Watermark choice and styling, placement, output folder, and JPEG quality
  persist across restarts

**Cross-platform**
- macOS, Windows, and Linux via Tauri 2
- ffmpeg/ffprobe ship as bundled sidecar binaries — end users don't need
  ffmpeg installed themselves (see [Development](#development) for how
  this is staged locally)

**Android**
- A native mobile wizard: pick photos or videos, set up an image or
  styled-text watermark, place and size it on a live preview, run the
  batch, then save to Photos or share — same placement/sizing model as
  desktop
- Video watermarking works the same as desktop (same placement math,
  bitrate-matched output, audio preserved) but via a linked native
  library (`ffmpeg-kit-maintained`) instead of a spawned `ffmpeg`
  subprocess — Android's W^X hardening blocks executing any binary an
  app stages into its own storage, which rules out a sidecar the way
  desktop uses one. See `docs/THIRD-PARTY-NOTICES.md` for the licensing
  note this carries
- Up to 100 files per batch — Android's own system Photo Picker enforces
  this cap; it isn't something the app can raise
- Runs as a foreground service with a progress notification, so a batch
  keeps going if you switch apps or lock the screen, with a completion
  notification you can tap to come back and save the results
- HEIC decodes natively via the platform (no `libheif` needed on Android)
  and always comes out as JPEG, same as desktop

## Installing a release build

Download the installer for your OS from the
[Releases page](https://github.com/anonfedora/markit/releases).

**macOS**: after moving `markit.app` to `/Applications`, the first launch
will show *"markit is damaged and can't be opened"*. This is expected — the
app is ad-hoc signed but not yet notarized with a paid Apple Developer
certificate, and current macOS surfaces that as a "damaged" error rather
than the older "unidentified developer" prompt. Clear the quarantine flag
once in Terminal and it opens normally from then on:

```sh
xattr -cr /Applications/markit.app
```

**Windows**: SmartScreen may warn that the app is unrecognized (same
cause — no code-signing certificate yet). Click "More info" → "Run anyway".

**Android**: download the `.apk` from the Releases page and open it on
your device — Android will prompt you to allow installs from this source
the first time. Requires Android 9 (API 28) or newer. A batch is capped
at 100 files (see [Features](#features)).

## Repository layout

```
crates/
  markit-core    image compositing, text rendering, format handling
  markit-video   ffmpeg/ffprobe wrapper for video watermarking
  markit-batch   dispatches a batch across concurrent worker pools
  markit-cli     `markit` binary — batch watermarking from the command line
apps/
  desktop        the Tauri 2 + React/TypeScript app (desktop + Android)
    src/android/                              the Android-only wizard UI
    src-tauri/plugins/tauri-plugin-markit-mobile
      Android-only native plugin (Kotlin + Rust): photo-picker staging,
      HEIC decode, EXIF-correct previews, a foreground batch-processing
      service with notifications, and MediaStore export/share
scripts/
  fetch-ffmpeg.sh  stages the ffmpeg sidecar for local dev/CI
docs/
  THIRD-PARTY-NOTICES.md  licensing notes for bundled ffmpeg/fonts
```

## Development

Prerequisites: Rust (stable), Node 22+, `ffmpeg`/`ffprobe` available locally
(e.g. `brew install ffmpeg` on macOS) to stage the sidecar, and `libheif`
(e.g. `brew install libheif` on macOS, `apt install libheif-dev` on Linux)
for HEIC/HEIF decoding — markit-core links against it directly, so it's
needed to compile, not just to run.

```sh
./scripts/fetch-ffmpeg.sh        # stages ffmpeg/ffprobe for the app build
cd apps/desktop
npm install
npm run tauri dev                # launch the app
```

Run the test suite (Rust unit + integration tests, including real
end-to-end batches through actual image/video files):

```sh
cargo test --workspace
```

Build the CLI directly:

```sh
cargo run -p markit-cli -- --input <dir> --watermark <logo.png> --output <dir>
# or a text watermark:
cargo run -p markit-cli -- --input <dir> --text "© 2024" --font serif --output <dir>
```

Android development (requires Android Studio's SDK/NDK and
`cargo install cargo-ndk`):

```sh
cd apps/desktop
npm run tauri android dev      # launch on an emulator/device
npm run tauri android build    # produce a signed release APK
```

A release APK needs a real signing key: generate one with `keytool` and
drop its path/passwords into a gitignored `keystore.properties` next to
`src-tauri/gen/android/build.gradle.kts` (that file documents the exact
properties it reads). Without it, release builds silently fall back to
the debug key, which is fine for local testing but not for a public
release.

CI (`.github/workflows/ci.yml`) builds and tests the full Rust workspace
on Linux, Windows, and macOS on every push/PR — it doesn't build or test
the Android app. `.github/workflows/release.yml` builds and attaches
desktop installers to a GitHub Release on a `v*.*.*` tag push; it doesn't
build the Android APK either — that's currently built and uploaded to
the release by hand (see [Installing a release build](#installing-a-release-build)).

## License notes

Bundled fonts and the ffmpeg sidecar carry their own licenses (Apache 2.0
and SIL OFL for fonts; ffmpeg is typically GPL when built with libx264,
which this project's sidecar is) — see
[`docs/THIRD-PARTY-NOTICES.md`](docs/THIRD-PARTY-NOTICES.md) and
[`crates/markit-core/assets/fonts/README.md`](crates/markit-core/assets/fonts/README.md).
