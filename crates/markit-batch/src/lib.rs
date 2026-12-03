//! Dispatches a mixed batch of image/video files to the right engine,
//! bounding concurrency separately for each (images are cheap and run
//! wide; videos are CPU/memory heavy and run narrow), and reports
//! progress per file via a callback.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use markit_core::{Placement, WatermarkSource};
use markit_video::{Ffmpeg, VideoBackend};
use rayon::ThreadPoolBuilder;
use serde::Serialize;

/// A shared flag that lets a caller stop a running batch early. Cloning
/// shares the same underlying flag — hand one clone to [`run_batch`] and
/// keep another to call [`CancelHandle::cancel`] from elsewhere (e.g. a
/// button handler on a different thread).
///
/// Cancellation only stops files that haven't *started* yet — an in-flight
/// ffmpeg transcode runs to completion rather than being killed mid-write,
/// so a partially-written output file is never left behind.
#[derive(Debug, Clone, Default)]
pub struct CancelHandle(Arc<AtomicBool>);

impl CancelHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "heic", "heif",
];
const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v"];

pub fn classify(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGE_EXTS.contains(&ext.as_str()) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

/// True when watermarking `path` into `output_dir` would write back over
/// the original file — e.g. the output folder is the same folder the
/// input came from. For video this just means ffmpeg refuses to open the
/// same file for both read and write; for images there's no such
/// protection at all, since the whole file is read into memory before
/// anything is written back out, so this is the only thing standing
/// between picking the wrong output folder and silently destroying the
/// original photo.
///
/// Compares canonicalized *directories* rather than the full output path,
/// since the output file may not exist yet (canonicalize requires the
/// final path component to exist).
fn would_overwrite_source(path: &Path, output_dir: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let (Ok(canonical_parent), Ok(canonical_output_dir)) =
        (parent.canonicalize(), output_dir.canonicalize())
    else {
        return false;
    };
    canonical_parent == canonical_output_dir
}

#[derive(Debug, Clone)]
pub struct BatchConfig {
    pub watermark: WatermarkSource,
    pub placement: Placement,
    pub output_dir: PathBuf,
    pub jpeg_quality: u8,
    /// Desktop's `Ffmpeg` shells out to subprocesses; Android's backend
    /// (defined in `src-tauri`, since it needs a Tauri `AppHandle`) links
    /// `ffmpeg-kit-maintained` as a native library instead.
    pub video_backend: Arc<dyn VideoBackend>,
    /// Images process in parallel; this bounds how many at once.
    pub image_concurrency: usize,
    /// Each video transcode is itself CPU-heavy, so this stays low.
    pub video_concurrency: usize,
}

impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            watermark: WatermarkSource::Image(PathBuf::new()),
            placement: Placement::default(),
            output_dir: PathBuf::new(),
            jpeg_quality: markit_core::DEFAULT_JPEG_QUALITY,
            video_backend: Arc::new(Ffmpeg::default()),
            image_concurrency: num_cpus(),
            video_concurrency: 2,
        }
    }
}

fn num_cpus() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum JobEvent {
    Started { path: PathBuf },
    Progress { path: PathBuf, fraction: f32 },
    Done { path: PathBuf, output_path: PathBuf },
    Failed { path: PathBuf, error: String },
    Skipped { path: PathBuf, reason: String },
    Cancelled { path: PathBuf },
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct BatchSummary {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled: usize,
}

/// Runs the batch. `on_event` is called from worker threads (images and
/// videos are processed on separate thread pools, each internally
/// parallel), so it must be `Send + Sync`. Check `cancel.is_cancelled()`
/// from another thread (e.g. a UI button) to stop processing further
/// files; files already in flight still run to completion.
pub fn run_batch(
    inputs: &[PathBuf],
    config: &BatchConfig,
    cancel: CancelHandle,
    on_event: impl Fn(JobEvent) + Send + Sync + 'static,
) -> Result<BatchSummary, String> {
    std::fs::create_dir_all(&config.output_dir).map_err(|e| e.to_string())?;

    let watermark =
        Arc::new(markit_core::load_watermark_image(&config.watermark).map_err(|e| e.to_string())?);
    let on_event = Arc::new(on_event);

    let mut images = Vec::new();
    let mut videos = Vec::new();
    let mut skipped = 0usize;
    for path in inputs {
        match classify(path) {
            Some(MediaKind::Image) => images.push(path.clone()),
            Some(MediaKind::Video) => videos.push(path.clone()),
            None => {
                skipped += 1;
                on_event(JobEvent::Skipped {
                    path: path.clone(),
                    reason: "unsupported file extension".into(),
                });
            }
        }
    }

    let total = images.len() + videos.len();
    let succeeded = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let failed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cancelled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let skipped_during_processing = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    if !images.is_empty() {
        let pool = ThreadPoolBuilder::new()
            .num_threads(config.image_concurrency.max(1))
            .build()
            .map_err(|e| e.to_string())?;

        let watermark = watermark.clone();
        let on_event = on_event.clone();
        let succeeded = succeeded.clone();
        let failed = failed.clone();
        let cancelled = cancelled.clone();
        let skipped_during_processing = skipped_during_processing.clone();
        let cancel = cancel.clone();
        let placement = config.placement;
        let jpeg_quality = config.jpeg_quality;
        let output_dir = config.output_dir.clone();

        pool.install(|| {
            use rayon::prelude::*;
            images.par_iter().for_each(|path| {
                if cancel.is_cancelled() {
                    cancelled.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    on_event(JobEvent::Cancelled { path: path.clone() });
                    return;
                }
                on_event(JobEvent::Started { path: path.clone() });
                if would_overwrite_source(path, &output_dir) {
                    skipped_during_processing.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    on_event(JobEvent::Skipped {
                        path: path.clone(),
                        reason: "output folder is the same as this file's folder — \
                                 refusing to risk overwriting the original"
                            .into(),
                    });
                    return;
                }
                let output_path = output_dir.join(path.file_name().unwrap());
                match markit_core::watermark_file(
                    path,
                    &watermark,
                    &placement,
                    &output_path,
                    jpeg_quality,
                ) {
                    Ok((output_path, _format)) => {
                        succeeded.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        on_event(JobEvent::Done {
                            path: path.clone(),
                            output_path,
                        });
                    }
                    Err(markit_core::MarkitError::AnimatedWebpUnsupported) => {
                        skipped_during_processing.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        on_event(JobEvent::Skipped {
                            path: path.clone(),
                            reason: markit_core::MarkitError::AnimatedWebpUnsupported.to_string(),
                        });
                    }
                    Err(e) => {
                        failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        on_event(JobEvent::Failed {
                            path: path.clone(),
                            error: e.to_string(),
                        });
                    }
                }
            });
        });
    }

    if !videos.is_empty() {
        // The watermark needs to live on disk for ffmpeg; write it out once.
        let watermark_png = config.output_dir.join(".markit-watermark.png");
        watermark
            .save(&watermark_png)
            .map_err(|e| e.to_string())?;

        let pool = ThreadPoolBuilder::new()
            .num_threads(config.video_concurrency.max(1))
            .build()
            .map_err(|e| e.to_string())?;

        let on_event = on_event.clone();
        let succeeded = succeeded.clone();
        let failed = failed.clone();
        let cancelled = cancelled.clone();
        let skipped_during_processing = skipped_during_processing.clone();
        let cancel = cancel.clone();
        let placement = config.placement;
        let output_dir = config.output_dir.clone();
        let video_backend = config.video_backend.clone();

        pool.install(|| {
            use rayon::prelude::*;
            videos.par_iter().for_each(|path| {
                if cancel.is_cancelled() {
                    cancelled.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    on_event(JobEvent::Cancelled { path: path.clone() });
                    return;
                }
                on_event(JobEvent::Started { path: path.clone() });
                if would_overwrite_source(path, &output_dir) {
                    skipped_during_processing.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    on_event(JobEvent::Skipped {
                        path: path.clone(),
                        reason: "output folder is the same as this file's folder — \
                                 refusing to risk overwriting the original"
                            .into(),
                    });
                    return;
                }
                let output_path = output_dir.join(path.file_name().unwrap());
                let on_event_progress = on_event.clone();
                let path_for_progress = path.clone();
                let progress: Box<dyn Fn(f32) + Send + Sync> = Box::new(move |fraction: f32| {
                    on_event_progress(JobEvent::Progress {
                        path: path_for_progress.clone(),
                        fraction,
                    });
                });
                let result = video_backend.watermark_video(
                    path,
                    &watermark_png,
                    &placement,
                    &output_path,
                    progress,
                );
                match result {
                    Ok(()) => {
                        succeeded.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        on_event(JobEvent::Done {
                            path: path.clone(),
                            output_path,
                        });
                    }
                    Err(e) => {
                        failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        on_event(JobEvent::Failed {
                            path: path.clone(),
                            error: e.to_string(),
                        });
                    }
                }
            });
        });

        let _ = std::fs::remove_file(&watermark_png);
    }

    Ok(BatchSummary {
        total,
        succeeded: succeeded.load(std::sync::atomic::Ordering::Relaxed),
        failed: failed.load(std::sync::atomic::Ordering::Relaxed),
        skipped: skipped + skipped_during_processing.load(std::sync::atomic::Ordering::Relaxed),
        cancelled: cancelled.load(std::sync::atomic::Ordering::Relaxed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_extension() {
        assert_eq!(classify(Path::new("a.PNG")), Some(MediaKind::Image));
        assert_eq!(classify(Path::new("a.gif")), Some(MediaKind::Image));
        assert_eq!(classify(Path::new("a.mp4")), Some(MediaKind::Video));
        assert_eq!(classify(Path::new("a.txt")), None);
    }

    #[test]
    fn cancelling_before_start_skips_every_file() {
        let dir = tempfile::tempdir().unwrap();
        let logo = dir.path().join("logo.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 200]))
            .save(&logo)
            .unwrap();

        let in_dir = dir.path().join("in");
        std::fs::create_dir_all(&in_dir).unwrap();
        let mut inputs = Vec::new();
        for i in 0..3 {
            let path = in_dir.join(format!("photo{i}.png"));
            image::RgbaImage::from_pixel(32, 32, image::Rgba([10, 20, 30, 255]))
                .save(&path)
                .unwrap();
            inputs.push(path);
        }

        let config = BatchConfig {
            watermark: WatermarkSource::Image(logo),
            output_dir: dir.path().join("out"),
            ..BatchConfig::default()
        };

        let cancel = CancelHandle::new();
        cancel.cancel(); // cancel before any file starts

        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let events_sink = events.clone();
        let summary = run_batch(&inputs, &config, cancel, move |e| {
            events_sink.lock().unwrap().push(e);
        })
        .unwrap();

        assert_eq!(summary.total, 3);
        assert_eq!(summary.succeeded, 0);
        assert_eq!(summary.cancelled, 3);

        let events = events.lock().unwrap();
        assert!(events.iter().all(|e| matches!(e, JobEvent::Cancelled { .. })));
        assert!(
            !dir.path().join("out").join("photo0.png").exists(),
            "cancelled file should never have been written"
        );
    }

    #[test]
    fn refuses_to_run_when_output_dir_is_the_input_dir() {
        let dir = tempfile::tempdir().unwrap();
        let logo = dir.path().join("logo.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 255, 255, 200]))
            .save(&logo)
            .unwrap();

        let photos_dir = dir.path().join("photos");
        std::fs::create_dir_all(&photos_dir).unwrap();
        let original_pixels = image::Rgba([10, 20, 30, 255]);
        let photo = photos_dir.join("photo.png");
        image::RgbaImage::from_pixel(32, 32, original_pixels).save(&photo).unwrap();
        let original_bytes = std::fs::read(&photo).unwrap();

        let config = BatchConfig {
            watermark: WatermarkSource::Image(logo),
            // Same folder the input came from, not a separate output dir.
            output_dir: photos_dir.clone(),
            ..BatchConfig::default()
        };

        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let events_sink = events.clone();
        let summary = run_batch(&[photo.clone()], &config, CancelHandle::new(), move |e| {
            events_sink.lock().unwrap().push(e);
        })
        .unwrap();

        assert_eq!(summary.total, 1);
        assert_eq!(summary.succeeded, 0);
        assert_eq!(summary.skipped, 1, "should be skipped, not processed");

        let events = events.lock().unwrap();
        assert!(matches!(&events[..], [JobEvent::Started { .. }, JobEvent::Skipped { .. }]));

        assert_eq!(
            std::fs::read(&photo).unwrap(),
            original_bytes,
            "original file must be byte-for-byte untouched"
        );
    }

    #[test]
    fn would_overwrite_source_true_only_for_same_directory() {
        let dir = tempfile::tempdir().unwrap();
        let in_dir = dir.path().join("in");
        let out_dir = dir.path().join("out");
        std::fs::create_dir_all(&in_dir).unwrap();
        std::fs::create_dir_all(&out_dir).unwrap();
        let photo = in_dir.join("photo.png");
        std::fs::write(&photo, b"fake").unwrap();

        assert!(would_overwrite_source(&photo, &in_dir));
        assert!(!would_overwrite_source(&photo, &out_dir));
    }
}
