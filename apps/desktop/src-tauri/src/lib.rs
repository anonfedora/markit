use std::path::PathBuf;

use markit_batch::{run_batch as run_batch_job, BatchConfig, BatchSummary, JobEvent};
use markit_core::Placement;
use markit_video::Ffmpeg;
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

const IMAGE_VIDEO_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "mp4", "mov", "mkv", "avi", "webm", "m4v",
];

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
    watermark: PathBuf,
    output_dir: PathBuf,
    placement: Placement,
    jpeg_quality: u8,
    on_event: impl Fn(JobEvent) + Send + Sync + 'static,
) -> Result<BatchSummary, String> {
    let config = BatchConfig {
        watermark_path: watermark,
        placement,
        output_dir,
        jpeg_quality,
        ffmpeg: Ffmpeg {
            ffmpeg_bin: sidecar_or_path("ffmpeg"),
            ffprobe_bin: sidecar_or_path("ffprobe"),
        },
        ..BatchConfig::default()
    };
    run_batch_job(&inputs, &config, on_event)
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
    inputs: Vec<String>,
    watermark: String,
    output_dir: String,
    placement: PlacementInput,
    jpeg_quality: u8,
) -> Result<BatchSummary, String> {
    let inputs: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    let watermark = PathBuf::from(watermark);
    let output_dir = PathBuf::from(output_dir);
    let placement = Placement {
        x_pct: placement.x,
        y_pct: placement.y,
        scale_pct: placement.scale,
        opacity: placement.opacity,
    };

    tauri::async_runtime::spawn_blocking(move || {
        run_batch_sync(
            inputs,
            watermark,
            output_dir,
            placement,
            jpeg_quality,
            move |event: JobEvent| {
                let _ = app.emit("batch-event", &event);
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            pick_watermark,
            pick_inputs,
            pick_output_dir,
            run_batch,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
