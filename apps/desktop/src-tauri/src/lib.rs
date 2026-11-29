use std::path::{Path, PathBuf};

use base64::Engine;
use markit_batch::{run_batch as run_batch_job, BatchConfig, BatchSummary, CancelHandle, JobEvent};
use markit_core::{Placement, TextWatermark, WatermarkSource};
use markit_video::Ffmpeg;
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

/// Largest dimension a preview image is downscaled to before being sent to
/// the frontend. Previews render in a few-hundred-pixel box, so there's no
/// reason to ship a multi-megabyte original over IPC.
const PREVIEW_MAX_DIMENSION: u32 = 1000;

fn rgba_to_data_url(img: &image::RgbaImage) -> Result<String, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes.get_ref());
    Ok(format!("data:image/png;base64,{encoded}"))
}

/// Reads an image file and returns it as a `data:` URL, downscaled to fit
/// within [`PREVIEW_MAX_DIMENSION`]. Used instead of Tauri's asset
/// protocol (`convertFileSrc`) so the webview never needs filesystem
/// access of its own — the backend already has it, and this avoids
/// granting a broad `assetProtocol.scope` just to preview user-picked
/// files that can be located anywhere on disk.
pub fn image_preview_data_url(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let img = markit_core::load_image_bytes(&bytes).map_err(|e| e.to_string())?;
    let img = if img.width() > PREVIEW_MAX_DIMENSION || img.height() > PREVIEW_MAX_DIMENSION {
        img.resize(
            PREVIEW_MAX_DIMENSION,
            PREVIEW_MAX_DIMENSION,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    rgba_to_data_url(&img.to_rgba8())
}

/// Grabs the first frame of a video and returns it as a `data:` URL, the
/// same way [`image_preview_data_url`] does for images — so the preview
/// pane has something real to show placement against instead of an empty
/// box when the selected file is a video.
pub fn video_preview_data_url(path: &Path) -> Result<String, String> {
    let output = std::process::Command::new(sidecar_or_path("ffmpeg"))
        .args(["-y", "-i"])
        .arg(path)
        .args([
            "-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-loglevel", "error", "pipe:1",
        ])
        .output()
        .map_err(|e| e.to_string())?;

    if !output.status.success() || output.stdout.is_empty() {
        return Err(format!(
            "ffmpeg couldn't extract a preview frame: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    let img = image::load_from_memory(&output.stdout).map_err(|e| e.to_string())?;
    let img = if img.width() > PREVIEW_MAX_DIMENSION || img.height() > PREVIEW_MAX_DIMENSION {
        img.resize(
            PREVIEW_MAX_DIMENSION,
            PREVIEW_MAX_DIMENSION,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    rgba_to_data_url(&img.to_rgba8())
}

const IMAGE_VIDEO_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "heic", "heif", "mp4", "mov", "mkv",
    "avi", "webm", "m4v",
];

fn is_supported_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Resolves drag-and-dropped paths into a flat list of media files: a
/// dropped folder expands to its (non-recursive) supported contents, a
/// dropped file passes through if it's a supported type, anything else
/// (an unsupported file, a nested folder's contents) is silently skipped
/// — the same filtering the native file-picker dialog already applies via
/// its extension filter.
#[tauri::command]
fn expand_dropped_paths(paths: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in paths {
        let path = PathBuf::from(&raw);
        if path.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                let mut children: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && is_supported_media(p))
                    .collect();
                children.sort();
                out.extend(children.into_iter().map(|p| p.to_string_lossy().into_owned()));
            }
        } else if path.is_file() && is_supported_media(&path) {
            out.push(raw);
        }
    }
    out
}

/// Resolves a bundled sidecar binary (declared under `bundle.externalBin`
/// in tauri.conf.json). Tauri's build script copies the
/// `<name>-<target-triple>[.exe]` file next to the compiled app executable,
/// stripping the triple suffix — so the sidecar always lives alongside
/// `current_exe()`, in both `tauri dev` and a bundled release build.
///
/// Falls back to a bare PATH lookup (e.g. a contributor who hasn't run
/// `scripts/fetch-ffmpeg.sh` yet) so local development isn't blocked on it.
pub fn sidecar_or_path(name: &str) -> String {
    let filename = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    let Some(mut dir): Option<PathBuf> =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(Into::into))
    else {
        return name.to_string();
    };

    // `cargo test` binaries run from target/debug/deps/ — the sidecar is
    // staged one level up, next to the actual app binary.
    if dir.ends_with("deps") {
        if let Some(parent) = dir.parent() {
            dir = parent.to_path_buf();
        }
    }

    let candidate: PathBuf = dir.join(&filename);
    if candidate.is_file() {
        candidate.to_string_lossy().into_owned()
    } else {
        name.to_string()
    }
}

/// The batch-processing logic behind the `run_batch` command, factored out
/// so it's callable (and testable) without a live `AppHandle`.
pub fn run_batch_sync(
    inputs: Vec<PathBuf>,
    watermark: WatermarkSource,
    output_dir: PathBuf,
    placement: Placement,
    jpeg_quality: u8,
    cancel: CancelHandle,
    on_event: impl Fn(JobEvent) + Send + Sync + 'static,
) -> Result<BatchSummary, String> {
    let config = BatchConfig {
        watermark,
        placement,
        output_dir,
        jpeg_quality,
        ffmpeg: Ffmpeg {
            ffmpeg_bin: sidecar_or_path("ffmpeg"),
            ffprobe_bin: sidecar_or_path("ffprobe"),
        },
        ..BatchConfig::default()
    };
    run_batch_job(&inputs, &config, cancel, on_event)
}

/// Holds the [`CancelHandle`] for whichever batch is currently running, so
/// `cancel_batch` (a separate IPC call, with no direct reference to the
/// `run_batch` call it should affect) can reach it.
#[derive(Default)]
struct ActiveBatch(std::sync::Mutex<Option<CancelHandle>>);

#[tauri::command]
fn cancel_batch(state: tauri::State<ActiveBatch>) {
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.cancel();
    }
}

#[tauri::command]
async fn pick_watermark(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .add_filter("PNG image", &["png"])
        .blocking_pick_file()
        .map(|p| p.to_string())
}

#[tauri::command]
async fn pick_inputs(app: AppHandle) -> Vec<String> {
    app.dialog()
        .file()
        .add_filter("Images & videos", IMAGE_VIDEO_EXTS)
        .blocking_pick_files()
        .map(|paths| paths.into_iter().map(|p| p.to_string()).collect())
        .unwrap_or_default()
}

#[tauri::command]
async fn read_image_preview(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || image_preview_data_url(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn read_video_preview(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || video_preview_data_url(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn render_text_preview(watermark: TextWatermark) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rgba_to_data_url(&markit_core::render_text_watermark(&watermark))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
struct FontCapability {
    family: markit_core::FontFamily,
    bold: bool,
    italic: bool,
}

/// Lets the UI disable (or reset) a style toggle instead of leaving it on
/// with no visible effect, for families with no real bold/italic file.
#[tauri::command]
fn font_capabilities() -> Vec<FontCapability> {
    markit_core::FontFamily::ALL
        .into_iter()
        .map(|family| FontCapability {
            family,
            bold: family.supports_bold(),
            italic: family.supports_italic(),
        })
        .collect()
}

/// Opens the output folder in the system's file manager (Finder/Explorer/
/// etc.) so the user can see the watermarked files without hunting for
/// the path themselves.
#[tauri::command]
fn reveal_output_folder(path: String) -> Result<(), String> {
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_output_dir(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[derive(Debug, serde::Deserialize)]
struct PlacementInput {
    x: f32,
    y: f32,
    scale: f32,
    opacity: f32,
}

#[tauri::command]
async fn run_batch(
    app: AppHandle,
    active_batch: tauri::State<'_, ActiveBatch>,
    inputs: Vec<String>,
    watermark: WatermarkSource,
    output_dir: String,
    placement: PlacementInput,
    jpeg_quality: u8,
) -> Result<BatchSummary, String> {
    let inputs: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    let output_dir = PathBuf::from(output_dir);
    let placement = Placement {
        x_pct: placement.x,
        y_pct: placement.y,
        scale_pct: placement.scale,
        opacity: placement.opacity,
    };

    let cancel = CancelHandle::new();
    *active_batch.0.lock().unwrap() = Some(cancel.clone());

    let result = tauri::async_runtime::spawn_blocking(move || {
        run_batch_sync(
            inputs,
            watermark,
            output_dir,
            placement,
            jpeg_quality,
            cancel,
            move |event: JobEvent| {
                if let JobEvent::Failed { path, error } = &event {
                    eprintln!("[markit] watermark failed for {path:?}: {error}");
                }
                let _ = app.emit("batch-event", &event);
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?;

    *active_batch.0.lock().unwrap() = None;
    result
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(ActiveBatch::default())
        .invoke_handler(tauri::generate_handler![
            pick_watermark,
            pick_inputs,
            pick_output_dir,
            read_image_preview,
            read_video_preview,
            render_text_preview,
            font_capabilities,
            reveal_output_folder,
            expand_dropped_paths,
            run_batch,
            cancel_batch,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn write_png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let path = dir.join(name);
        RgbaImage::from_pixel(w, h, Rgba([10, 20, 30, 255]))
            .save(&path)
            .unwrap();
        path
    }

    #[test]
    fn expand_dropped_paths_expands_folder_and_filters_by_extension() {
        let dir = tempfile::tempdir().unwrap();
        write_png(dir.path(), "a.png", 4, 4);
        write_png(dir.path(), "b.png", 4, 4);
        std::fs::write(dir.path().join("notes.txt"), "not media").unwrap();

        let result = expand_dropped_paths(vec![dir.path().to_string_lossy().into_owned()]);

        assert_eq!(result.len(), 2, "expected only the two .png files: {result:?}");
        assert!(result.iter().all(|p| p.ends_with(".png")));
    }

    #[test]
    fn expand_dropped_paths_passes_through_a_single_supported_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_png(dir.path(), "logo.png", 4, 4);

        let result = expand_dropped_paths(vec![file.to_string_lossy().into_owned()]);

        assert_eq!(result, vec![file.to_string_lossy().into_owned()]);
    }

    #[test]
    fn expand_dropped_paths_skips_unsupported_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("readme.txt");
        std::fs::write(&file, "hello").unwrap();

        let result = expand_dropped_paths(vec![file.to_string_lossy().into_owned()]);

        assert!(result.is_empty());
    }

    #[test]
    fn preview_downscales_large_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_png(dir.path(), "big.png", 4000, 3000);

        let data_url = image_preview_data_url(&path).unwrap();
        assert!(data_url.starts_with("data:image/png;base64,"));

        let b64 = data_url.strip_prefix("data:image/png;base64,").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() <= PREVIEW_MAX_DIMENSION);
        assert!(decoded.height() <= PREVIEW_MAX_DIMENSION);
        // Aspect ratio preserved (4000x3000 is 4:3).
        assert_eq!(decoded.width() * 3, decoded.height() * 4);
    }

    #[test]
    fn preview_does_not_upscale_small_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_png(dir.path(), "small.png", 200, 80);

        let data_url = image_preview_data_url(&path).unwrap();
        let b64 = data_url.strip_prefix("data:image/png;base64,").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (200, 80));
    }

    #[test]
    fn preview_rejects_missing_file() {
        assert!(image_preview_data_url(Path::new("/no/such/file.png")).is_err());
    }

    #[test]
    fn video_preview_extracts_a_real_frame() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipping: no ffmpeg on PATH to generate a test fixture");
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("clip.mp4");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=320x240:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(status.success());

        let data_url = video_preview_data_url(&clip).unwrap();
        assert!(data_url.starts_with("data:image/png;base64,"));
        let b64 = data_url.strip_prefix("data:image/png;base64,").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (320, 240));
    }

    #[test]
    fn video_preview_rejects_missing_file() {
        assert!(video_preview_data_url(Path::new("/no/such/file.mp4")).is_err());
    }
}
