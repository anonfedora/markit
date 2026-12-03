# Third-party notices

## ffmpeg / ffprobe (bundled as sidecar binaries)

markit bundles `ffmpeg`/`ffprobe` as Tauri sidecar binaries (see
`scripts/fetch-ffmpeg.sh` and `apps/desktop/src-tauri/tauri.conf.json`'s
`bundle.externalBin`) so video watermarking works without the end user
installing ffmpeg themselves.

Typical prebuilt ffmpeg binaries (including Homebrew's, and the common CI
sources) are built with `--enable-gpl --enable-libx264`, making the ffmpeg
binary itself **GPL-licensed**. Before shipping a public installer that
includes it, this needs:

- [ ] Including the GPL license text alongside the distributed binary
- [ ] A written offer (or included source) for the exact ffmpeg source
      corresponding to the bundled build
- [ ] Attribution in the app's "About"/licenses screen

This does not require markit's own source to be GPL-licensed — shelling
out to a separate GPL binary as a subprocess is standard practice (e.g.
Audacity, HandBrake, countless others ship it this way), but the ffmpeg
binary's own license terms still apply to that binary.

**Status: not yet done.** Tracked here so it isn't forgotten before a
public release; not a blocker for local development or testing builds.

## ffmpeg-kit-maintained (Android video watermarking)

Android links `dev.ffmpegkit-maintained:ffmpeg-kit-full-gpl` (an
actively-maintained community fork of the retired `arthenica/ffmpeg-kit`)
as a native library, via `tauri-plugin-markit-mobile`'s Kotlin glue — see
that plugin's `android/build.gradle.kts`. This is how video watermarking
works on Android at all: Android's W^X hardening blocks executing any
binary an app stages into its own storage (confirmed on-device during
this feature's implementation), ruling out a spawned-subprocess sidecar
the way desktop's ffmpeg works.

**This carries a different GPL posture than desktop's sidecar.** Desktop
shells out to `ffmpeg` as a separate subprocess — "mere aggregation",
which doesn't require markit's own source to be GPL-licensed (see above).
The Android build *links* `ffmpeg-kit-full-gpl` in-process via JNI, which
is squarely the kind of linking GPL's copyleft targets, not mere
aggregation. This was a deliberate choice (full feature parity with
desktop, i.e. libx264/H.264 encoding, over the non-GPL LGPL variant which
lacks it) made knowingly rather than overlooked — tracked here, like the
sidecar above, as not yet resolved before a public release:

- [ ] Including the GPL license text alongside the Android build
- [ ] A written offer (or included source) for the exact ffmpeg source
      corresponding to the linked build
- [ ] Attribution in the app's "About"/licenses screen
- [ ] A considered decision on whether the Android build specifically
      needs to ship under GPL-compatible terms given this linking (not
      yet resolved — flagged, not decided, as of this writing)

**Status: not yet done.** Same tracking rationale as above.
