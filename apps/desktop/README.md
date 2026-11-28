# markit desktop

Tauri + React + TypeScript frontend for batch-watermarking images and videos.

## Setup

Before `npm run tauri dev` or `npm run tauri build`, stage the ffmpeg/ffprobe
sidecar binaries this build needs for video watermarking:

```sh
../../scripts/fetch-ffmpeg.sh
```

This stages them under `src-tauri/binaries/` (gitignored, machine-local —
re-run on every machine/CI runner that builds the app). On macOS it also
runs `dylibbundler` to make the result portable; see that script's header
comment for what it does and why, and `docs/THIRD-PARTY-NOTICES.md` for the
licensing note on bundling ffmpeg.

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)
