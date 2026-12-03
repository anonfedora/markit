//! Android's [`VideoBackend`]: links `ffmpeg-kit-maintained` as a native
//! library (via `tauri-plugin-markit-mobile`'s Kotlin glue) instead of
//! spawning `ffmpeg`/`ffprobe` as subprocesses like desktop's [`Ffmpeg`] —
//! Android's W^X hardening blocks executing any binary an app stages into
//! its own storage, no matter how it got there, so a spawned sidecar
//! binary (confirmed on-device, not just assumed) isn't an option here.
//! Only properly bundled `.so`s loaded via the normal native library
//! loader — which is how a linked FFmpegKit runs — are exempt.

use std::path::Path;

use markit_video::{Placement, VideoBackend, VideoError, VideoInfo};
use tauri::AppHandle;
use tauri_plugin_markit_mobile::MarkitMobileExt;

#[derive(Debug)]
pub struct AndroidFfmpegKit(pub AppHandle);

impl VideoBackend for AndroidFfmpegKit {
    fn probe(&self, input: &Path) -> Result<VideoInfo, VideoError> {
        self.0
            .markit_mobile()
            .probe_video(&input.to_string_lossy())
            .map_err(|e| VideoError::Backend(e.to_string()))
    }

    /// Mirrors desktop's `Ffmpeg::watermark_video` shape, but builds the
    /// args via the same pure `markit_video::build_ffmpeg_args` and hands
    /// them to FFmpegKit instead of spawning a subprocess — no
    /// `-progress pipe:1`/`-nostats`/`-loglevel` tail needed here, since
    /// FFmpegKit's statistics callback reports progress natively (see the
    /// plugin's `watermarkVideo` command).
    fn watermark_video(
        &self,
        input: &Path,
        watermark_png: &Path,
        placement: &Placement,
        output: &Path,
        progress: Box<dyn Fn(f32) + Send + Sync>,
    ) -> Result<(), VideoError> {
        let info = self.probe(input)?;
        let (wm_width, wm_height) = image::image_dimensions(watermark_png)?;
        let watermark_aspect = wm_height as f32 / wm_width.max(1) as f32;
        let mut args =
            markit_video::build_ffmpeg_args(&info, watermark_aspect, placement, input, watermark_png);
        args.push(output.to_string_lossy().into_owned());

        self.0
            .markit_mobile()
            .watermark_video(&args, info.duration_secs, progress)
            .map_err(|e| VideoError::Backend(e.to_string()))
    }
}
