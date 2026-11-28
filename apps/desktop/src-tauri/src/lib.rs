use std::path::{Path, PathBuf};

use base64::Engine;
use markit_batch::{run_batch as run_batch_job, BatchConfig, BatchSummary, JobEvent};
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
    let img = image::open(path).map_err(|e| e.to_string())?;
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
    watermark: WatermarkSource,
    output_dir: PathBuf,
    placement: Placement,
    jpeg_quality: u8,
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
async fn read_image_preview(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || image_preview_data_url(Path::new(&path)))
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
            read_image_preview,
            render_text_preview,
            font_capabilities,
            reveal_output_folder,
            run_batch,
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
}
