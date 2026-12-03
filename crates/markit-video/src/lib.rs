//! Video watermarking: shells out to a system/bundled `ffmpeg`/`ffprobe`
//! so we don't have to link libav directly. Uses the same relative
//! (percentage-based) [`markit_core::Placement`] as the image pipeline.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

pub use markit_core::Placement;

#[derive(Debug, thiserror::Error)]
pub enum VideoError {
    #[error("failed to run `{0}`: {1}")]
    Spawn(String, std::io::Error),
    #[error("{0} failed: {1}")]
    NonZeroExit(String, String),
    #[error("could not parse ffprobe output: {0}")]
    Probe(String),
    #[error("could not read watermark image dimensions: {0}")]
    WatermarkDimensions(#[from] image::ImageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// A non-subprocess backend's own failure (e.g. Android's FFmpegKit
    /// plugin call) — not spawn/exit-code/probe-shaped like the others.
    #[error("{0}")]
    Backend(String),
}

#[derive(Debug, Clone)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
    /// Video bitrate in bits/sec, when ffprobe can report one.
    pub bitrate: Option<u64>,
    pub has_audio: bool,
}

/// Binaries used to probe/transcode. Defaults to whatever is on `PATH`;
/// point these at bundled sidecar binaries in the desktop app.
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
}

impl Default for Ffmpeg {
    fn default() -> Self {
        Self {
            ffmpeg_bin: "ffmpeg".to_string(),
            ffprobe_bin: "ffprobe".to_string(),
        }
    }
}

impl Ffmpeg {
    pub fn probe(&self, input: &Path) -> Result<VideoInfo, VideoError> {
        let output = Command::new(&self.ffprobe_bin)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=width,height,codec_type,bit_rate:format=duration,bit_rate",
                "-of",
                "json",
            ])
            .arg(input)
            .output()
            .map_err(|e| VideoError::Spawn(self.ffprobe_bin.clone(), e))?;

        if !output.status.success() {
            return Err(VideoError::NonZeroExit(
                self.ffprobe_bin.clone(),
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }

        parse_probe_json(&output.stdout)
    }

    /// Watermarks `input`, writing the result to `output`. `progress` is
    /// called with a 0.0-1.0 fraction as ffmpeg reports encode progress.
    pub fn watermark_video(
        &self,
        input: &Path,
        watermark_png: &Path,
        placement: &Placement,
        output: &Path,
        mut progress: impl FnMut(f32),
    ) -> Result<(), VideoError> {
        let info = self.probe(input)?;

        let (wm_width, wm_height) = image::image_dimensions(watermark_png)?;
        let watermark_aspect = wm_height as f32 / wm_width.max(1) as f32;
        let mut args = build_ffmpeg_args(&info, watermark_aspect, placement, input, watermark_png);
        args.extend([
            "-progress".into(),
            "pipe:1".into(),
            "-nostats".into(),
            "-loglevel".into(),
            "error".into(),
            output.to_string_lossy().into_owned(),
        ]);

        let mut child = Command::new(&self.ffmpeg_bin)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| VideoError::Spawn(self.ffmpeg_bin.clone(), e))?;

        // stderr must be drained concurrently with stdout, on its own
        // thread — ffmpeg writes to both pipes, and with `-loglevel error`
        // it only writes to stderr when something is actually wrong, but
        // if that output is ever left unread while we block on stdout
        // below, ffmpeg blocks trying to write to a full pipe and the
        // whole batch hangs rather than failing. This also means a
        // failure now actually says why instead of just "exited
        // non-zero" — the real ffmpeg error text was previously piped
        // and then silently discarded, never hung, only because error
        // output is normally short enough to fit the pipe buffer.
        let stderr = child.stderr.take();
        let stderr_thread = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(stderr) = stderr {
                use std::io::Read;
                let _ = BufReader::new(stderr).read_to_string(&mut text);
            }
            text
        });

        if let Some(stdout) = child.stdout.take() {
            let duration = info.duration_secs.max(0.001);
            // `out_time_ms` is the muxer's output timestamp, not a strictly
            // increasing "how much have we encoded" counter — when audio is
            // stream-copied alongside newly-encoded video (the common case
            // here), interleaved muxing can report it jumping backward
            // briefly even though real progress never does. Clamping to the
            // highest fraction seen so far keeps what's shown monotonic.
            let mut highest = 0.0f32;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(ms) = line.strip_prefix("out_time_ms=") {
                    if let Ok(us) = ms.trim().parse::<i64>() {
                        let secs = us as f64 / 1_000_000.0;
                        let fraction = (secs / duration).clamp(0.0, 1.0) as f32;
                        highest = highest.max(fraction);
                        progress(highest);
                    }
                } else if line.trim() == "progress=end" {
                    progress(1.0);
                }
            }
        }

        let status = child.wait()?;
        let stderr_text = stderr_thread.join().unwrap_or_default();
        if !status.success() {
            return Err(VideoError::NonZeroExit(
                self.ffmpeg_bin.clone(),
                stderr_text.trim().to_string(),
            ));
        }
        Ok(())
    }
}

/// Builds the ffmpeg argument list for watermarking `input` with
/// `watermark_png` per `placement`, up through the optional `-c:a copy` —
/// everything platform-independent. Does **not** include the output path
/// or any diagnostic/progress flags, since those differ: desktop appends
/// `-progress pipe:1 -nostats -loglevel error <output>` before spawning a
/// subprocess; the Android backend (which gets progress natively from
/// FFmpegKit's statistics callback) just appends `<output>`.
pub fn build_ffmpeg_args(
    info: &VideoInfo,
    watermark_aspect: f32,
    placement: &Placement,
    input: &Path,
    watermark_png: &Path,
) -> Vec<String> {
    let filter = build_filter(placement, watermark_aspect);
    let video_bitrate = info.bitrate.unwrap_or(6_000_000);

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-i".into(),
        watermark_png.to_string_lossy().into_owned(),
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "0:a?".into(),
        "-c:v".into(),
        "libx264".into(),
        "-b:v".into(),
        video_bitrate.to_string(),
        "-pix_fmt".into(),
        "yuv420p".into(),
    ];
    if info.has_audio {
        args.extend(["-c:a".into(), "copy".into()]);
    }
    args
}

/// A video-watermarking backend: desktop shells out to `ffmpeg`/`ffprobe`
/// as subprocesses ([`Ffmpeg`]); Android links `ffmpeg-kit-maintained` as a
/// native library instead, since Android's W^X hardening blocks executing
/// any binary an app stages into its own storage, no matter how it got
/// there — only properly bundled `.so`s loaded via the normal native
/// library loader are exempt. `progress` is an owned, boxed closure
/// (rather than a borrowed `&dyn Fn`) so an implementation can move it
/// into something that must outlive the call itself — the Android backend
/// moves it into a `tauri::ipc::Channel`, whose `'static` bound a borrowed
/// reference couldn't satisfy — and call it from a different thread than
/// the one blocking on the call (FFmpegKit's statistics callback runs on
/// its own executor, not the caller's thread).
pub trait VideoBackend: std::fmt::Debug + Send + Sync {
    fn probe(&self, input: &Path) -> Result<VideoInfo, VideoError>;

    fn watermark_video(
        &self,
        input: &Path,
        watermark_png: &Path,
        placement: &Placement,
        output: &Path,
        progress: Box<dyn Fn(f32) + Send + Sync>,
    ) -> Result<(), VideoError>;
}

impl VideoBackend for Ffmpeg {
    fn probe(&self, input: &Path) -> Result<VideoInfo, VideoError> {
        Ffmpeg::probe(self, input)
    }

    fn watermark_video(
        &self,
        input: &Path,
        watermark_png: &Path,
        placement: &Placement,
        output: &Path,
        progress: Box<dyn Fn(f32) + Send + Sync>,
    ) -> Result<(), VideoError> {
        Ffmpeg::watermark_video(self, input, watermark_png, placement, output, progress)
    }
}

/// Builds the `-filter_complex` graph: scales the watermark (input 1)
/// relative to the main video's width via `scale2ref`, applies the
/// opacity multiplier, then overlays it centered on `(x_pct, y_pct)`.
///
/// `watermark_aspect` (the watermark's own height/width ratio) is passed
/// in and used to compute an explicit pixel height, rather than letting
/// scale2ref's `h=-1` shorthand infer it: `-1`/`-2` preserve aspect ratio
/// via a sample-aspect-ratio (SAR) tag on the scaled stream, computed from
/// the *reference* stream's aspect ratio, not the watermark's own — and
/// `overlay` composites raw pixel grids without ever looking at that tag.
/// The result (confirmed with a real ffmpeg run, not just reasoned about)
/// is a silently distorted watermark — a circular logo comes out as an
/// ellipse — even though ffprobe reports a "correct" display aspect ratio
/// on the intermediate stream.
///
/// Two unrelated mistakes compounded here: `main_w` in a scale2ref
/// expression refers to the stream *being scaled* (the watermark, input
/// 1) — not the reference stream (the video, input 2) despite the name —
/// so sizing was never actually relative to the video's width at all; the
/// correct variable for that is `ref_w`.
fn build_filter(placement: &Placement, watermark_aspect: f32) -> String {
    let scale = placement.scale_pct.clamp(0.01, 1.0);
    let opacity = placement.opacity.clamp(0.0, 1.0);
    let x = placement.x_pct.clamp(0.0, 1.0);
    let y = placement.y_pct.clamp(0.0, 1.0);
    let aspect = if watermark_aspect.is_finite() && watermark_aspect > 0.0 {
        watermark_aspect
    } else {
        1.0
    };

    format!(
        "[1:v]format=rgba,colorchannelmixer=aa={opacity}[wmo];\
         [wmo][0:v]scale2ref=w=ref_w*{scale}:h=ref_w*{scale}*{aspect}[wm][base];\
         [base][wm]overlay=x=W*{x}-w/2:y=H*{y}-h/2:format=auto"
    )
}

fn parse_probe_json(bytes: &[u8]) -> Result<VideoInfo, VideoError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| VideoError::Probe(e.to_string()))?;

    let streams = value["streams"]
        .as_array()
        .ok_or_else(|| VideoError::Probe("missing `streams`".into()))?;

    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or_else(|| VideoError::Probe("no video stream".into()))?;

    let width = video["width"]
        .as_u64()
        .ok_or_else(|| VideoError::Probe("missing width".into()))? as u32;
    let height = video["height"]
        .as_u64()
        .ok_or_else(|| VideoError::Probe("missing height".into()))? as u32;

    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");

    let duration_secs = value["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let bitrate = value["format"]["bit_rate"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| video["bit_rate"].as_str().and_then(|s| s.parse::<u64>().ok()));

    Ok(VideoInfo {
        width,
        height,
        duration_secs,
        bitrate,
        has_audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_uses_placement_values() {
        let placement = Placement {
            x_pct: 0.5,
            y_pct: 0.92,
            scale_pct: 0.18,
            opacity: 0.8,
        };
        let filter = build_filter(&placement, 1.0);
        assert!(filter.contains("aa=0.8"));
        // `ref_w`, not `main_w` — see build_filter's doc comment: in a
        // scale2ref expression, `main_w` refers to the stream being
        // scaled (the watermark itself), not the reference video.
        assert!(filter.contains("ref_w*0.18"));
        assert!(!filter.contains("main_w"));
        assert!(filter.contains("x=W*0.5-w/2"));
        assert!(filter.contains("y=H*0.92-h/2"));
    }

    #[test]
    fn filter_height_uses_watermark_aspect_not_h_minus_1() {
        // A non-square watermark (e.g. a wide logo, aspect 0.5 = half as
        // tall as it is wide) must get an explicit height expression
        // scaled by its own aspect ratio — never ffmpeg's `h=-1`/`h=-2`
        // shorthand, which (confirmed against a real ffmpeg run) silently
        // distorts the watermark here: it infers height from the
        // reference stream's aspect ratio, which `overlay` then composites
        // as literal pixels, not from the watermark's own shape.
        let filter = build_filter(&Placement::default(), 0.5);
        assert!(filter.contains("h=ref_w*"));
        assert!(filter.contains("*0.5"));
        assert!(!filter.contains("h=-1"));
        assert!(!filter.contains("h=-2"));
    }

    #[test]
    fn parses_probe_json() {
        let json = br#"{
            "streams": [
                {"codec_type": "video", "width": 1920, "height": 1080, "bit_rate": "5000000"},
                {"codec_type": "audio"}
            ],
            "format": {"duration": "12.5", "bit_rate": "5200000"}
        }"#;
        let info = parse_probe_json(json).unwrap();
        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert_eq!(info.duration_secs, 12.5);
        assert_eq!(info.bitrate, Some(5_200_000));
        assert!(info.has_audio);
    }
}
