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
