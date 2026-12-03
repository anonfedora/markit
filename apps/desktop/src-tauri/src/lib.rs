use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use markit_batch::{run_batch as run_batch_job, BatchConfig, BatchSummary, CancelHandle, JobEvent};
use markit_core::{Placement, TextWatermark, WatermarkSource};
#[cfg(not(target_os = "android"))]
use markit_video::Ffmpeg;
use markit_video::VideoBackend;
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;
#[cfg(target_os = "android")]
use tauri::Manager;
#[cfg(target_os = "android")]
use tauri_plugin_markit_mobile::MarkitMobileExt;

#[cfg(target_os = "android")]
mod android_video;
#[cfg(target_os = "android")]
use android_video::AndroidFfmpegKit;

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

fn image_bytes_to_preview_data_url(bytes: &[u8]) -> Result<String, String> {
    let img = markit_core::load_image_bytes(bytes).map_err(|e| e.to_string())?;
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

/// Reads an image file and returns it as a `data:` URL, downscaled to fit
/// within [`PREVIEW_MAX_DIMENSION`]. Used instead of Tauri's asset
/// protocol (`convertFileSrc`) so the webview never needs filesystem
/// access of its own — the backend already has it, and this avoids
/// granting a broad `assetProtocol.scope` just to preview user-picked
/// files that can be located anywhere on disk.
pub fn image_preview_data_url(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    image_bytes_to_preview_data_url(&bytes)
}

/// `export_files`'s `MediaStore` insert needs a MIME type. markit-batch's
/// output for an image is always one of these (HEIC inputs are
/// re-encoded to `.jpg` by `markit_core::watermark_file`, since there's
/// no HEIC encoder here — see its doc comment); video output keeps its
/// original container extension (ffmpeg/FFmpegKit write to the same
/// extension the staged input had).
#[cfg(target_os = "android")]
fn image_mime_type(path: &str) -> String {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "bmp" => "image/bmp",
        "tiff" | "tif" => "image/tiff",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "m4v" => "video/x-m4v",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// `content://` display names can (rarely) carry a path separator or be
/// empty; this keeps staged files to a single safe path segment.
#[cfg(target_os = "android")]
fn sanitize_file_name(name: &str) -> String {
    Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "file".to_string())
}

/// Copies one picked `content://` URI into `dest_dir` as a real file,
/// under its original display name (fetched via the markit-mobile plugin,
/// since the URI itself usually has no usable extension) prefixed with
/// `index` to keep names unique — `markit-core`/`markit-batch` dispatch by
/// file extension, so the staged name has to carry a plausible one.
///
/// Format detection (HEIC or not) happens on the Kotlin side, from the
/// file's real bytes, not from this name — see `MarkitMobilePlugin`'s
/// `stageContentUri` doc comment for why: a file's name and declared
/// MIME type can both lie (confirmed on-device — a photo shared off an
/// iPhone can carry a `.jpeg` name while its bytes are still
/// HEIC-encoded), and separately, a picked file's `content://` URI can
/// only be opened for one real read, so peeking its format here in Rust
/// and then reading it again to stage it would permanently break the
/// second read.
///
/// When Kotlin reports the source was HEIC, the just-written file is
/// renamed here to carry a `.jpg` extension — cheap (same filesystem, no
/// data copy) and necessary for two separate reasons. First, the
/// watermarked output later inherits this staged file's exact name (see
/// `markit_batch::run_batch`), and `export_results`'s MediaStore insert
/// picks a MIME type from that name's extension — confirmed on-device
/// that a mismatched extension (e.g. still `.heic` on what's actually
/// re-encoded bytes) makes MediaStore reject the insert outright ("MIME
/// type application/octet-stream cannot be inserted"). Second, and more
/// fundamentally: `.jpg` has to *match the real bytes* Kotlin wrote
/// (JPEG, not PNG) — a HEIC photo decoded and re-encoded as *lossless*
/// PNG is how a real multi-megabyte photo turned into a 20-30MB output
/// file, confirmed on-device. See the Kotlin side's doc comment for the
/// full explanation.
#[cfg(target_os = "android")]
fn stage_content_uri(
    app: &AppHandle,
    uri: &str,
    dest_dir: &Path,
    index: usize,
) -> Result<PathBuf, String> {
    let name = app.markit_mobile().file_name(uri).map_err(|e| e.to_string())?;
    let sanitized = sanitize_file_name(&name);
    let dest = dest_dir.join(format!("{index:04}-{sanitized}"));
    let is_heic = app
        .markit_mobile()
        .stage_content_uri(uri, &dest.to_string_lossy())
        .map_err(|e| e.to_string())?;
    if is_heic {
        let renamed = dest.with_extension("jpg");
        std::fs::rename(&dest, &renamed).map_err(|e| e.to_string())?;
        Ok(renamed)
    } else {
        Ok(dest)
    }
}

/// Stages a whole batch's `content://` inputs (and the watermark image, if
/// it's an image rather than text) into the app's private cache as real
/// files, so [`run_batch_sync`] — which expects real paths — runs
/// completely unchanged on Android. Outputs land in a *separate* cache
/// subdirectory from inputs: `markit-batch`'s overwrite-protection would
/// otherwise see every staged input and output sharing one folder and
/// correctly-but-uselessly skip the entire batch.
/// `run_batch_sync`'s [`JobEvent`]s carry whatever path they were given,
/// which on Android is the staged real path, not the original `content://`
/// URI the frontend's per-file state is keyed by (it only ever sees what
/// `pick_inputs` returned). Without translating back, every per-file status
/// update silently fails to match anything in the frontend — this map is
/// what [`run_batch`] uses to translate each emitted event's path back to
/// the URI the frontend actually knows about.
///
/// A file that fails to stage at all (see [`stage_batch_for_android`]) has
/// no entry here and so is skipped rather than aborting the whole batch —
/// the rest of the batch still runs, and the caller is told which inputs
/// were dropped and why.
#[cfg(target_os = "android")]
fn stage_batch_for_android(
    app: &AppHandle,
    inputs: Vec<String>,
    watermark: WatermarkSource,
) -> Result<(Vec<PathBuf>, WatermarkSource, PathBuf, std::collections::HashMap<PathBuf, String>, Vec<(String, String)>), String> {
    let cache_dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    let input_dir = cache_dir.join("markit-input");
    let output_dir = cache_dir.join("markit-output");
    std::fs::create_dir_all(&input_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;

    // Staging runs one file at a time, deliberately — tried running
    // several through Kotlin's executor concurrently (since it already
    // bounds that pool to 3 threads), but confirmed on-device this makes
    // HEIC staging *slower*, not faster: several `BitmapFactory` HEIC
    // decodes contending for the device's one hardware video codec at
    // once produced repeated decoder failures and retries (visible in
    // logcat as repeated "Fatal error in decoder"), stalling the whole
    // batch far longer than running them one at a time ever did.
    let mut staged_inputs = Vec::with_capacity(inputs.len());
    let mut original_by_staged = std::collections::HashMap::with_capacity(inputs.len());
    let mut stage_failures = Vec::new();
    for (i, uri) in inputs.iter().enumerate() {
        match stage_content_uri(app, uri, &input_dir, i) {
            Ok(dest) => {
                original_by_staged.insert(dest.clone(), uri.clone());
                staged_inputs.push(dest);
            }
            Err(e) => {
                eprintln!("[markit] couldn't stage {uri:?} for watermarking: {e}");
                stage_failures.push((uri.clone(), e));
            }
        }
    }

    let watermark = match watermark {
        WatermarkSource::Image(uri_path) => {
            let uri = uri_path.to_string_lossy().into_owned();
            let staged = stage_content_uri(app, &uri, &input_dir, inputs.len())?;
            WatermarkSource::Image(staged)
        }
        text @ WatermarkSource::Text(_) => text,
    };

    Ok((staged_inputs, watermark, output_dir, original_by_staged, stage_failures))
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
/// so it's callable (and testable) without a live `AppHandle` — `app` is
/// `None` on desktop and in tests (its `Ffmpeg` backend needs no app
/// handle at all); Android's backend needs a real one, so `run_batch`
/// always passes `Some` there. Thin: just resolves the right
/// `VideoBackend` and hands off to `run_batch_with_backend`, which is the
/// part integration tests actually call — keeping `AppHandle` (a complex,
/// deeply generic Tauri type) out of the signature any external test
/// crate links against.
pub fn run_batch_sync(
    app: Option<AppHandle>,
    inputs: Vec<PathBuf>,
    watermark: WatermarkSource,
    output_dir: PathBuf,
    placement: Placement,
    jpeg_quality: u8,
    cancel: CancelHandle,
    on_event: impl Fn(JobEvent) + Send + Sync + 'static,
) -> Result<BatchSummary, String> {
    #[cfg(target_os = "android")]
    let video_backend: Arc<dyn VideoBackend> =
        Arc::new(AndroidFfmpegKit(app.expect("Android's run_batch always passes an AppHandle")));
    #[cfg(not(target_os = "android"))]
    let video_backend: Arc<dyn VideoBackend> = {
        let _ = &app;
        Arc::new(Ffmpeg {
            ffmpeg_bin: sidecar_or_path("ffmpeg"),
            ffprobe_bin: sidecar_or_path("ffprobe"),
        })
    };
    run_batch_with_backend(video_backend, inputs, watermark, output_dir, placement, jpeg_quality, cancel, on_event)
}

/// The actual batch-config-and-dispatch logic, taking an already-resolved
/// `VideoBackend` directly rather than an `AppHandle` — this is what
/// `tests/run_batch.rs` calls, so the integration test binary never links
/// against `tauri::AppHandle` at all.
pub fn run_batch_with_backend(
    video_backend: Arc<dyn VideoBackend>,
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
        video_backend,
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
async fn read_image_preview(_app: AppHandle, path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "android")]
        {
            // This command is called with two different kinds of `path`
            // on Android: a `content://` URI straight from the system
            // picker (previewing a file the user just selected, before
            // it's ever been staged), or a real filesystem path under the
            // app's own private cache (previewing an already-watermarked
            // *output* file, e.g. for Batch Complete's or a recent
            // batch's thumbnails) — confirmed the latter always silently
            // failed ("No content provider") since this branch used to
            // treat every path as a content URI. A real path is just as
            // readable via `std::fs` on Android as anywhere else — only
            // a picker URI actually needs the ContentResolver-based route
            // below, so branch on which this one is.
            if path.starts_with('/') {
                image_preview_data_url(Path::new(&path))
            } else {
                // `preview_content_uri` does format detection and (for
                // HEIC, which `markit_core::load_image_bytes` can't
                // decode on Android — see its own doc comment) a
                // downscaled decode on the Kotlin side, off a single read
                // — see its doc comment for why that single-read
                // constraint matters here.
                let bytes = _app
                    .markit_mobile()
                    .preview_content_uri(&path, PREVIEW_MAX_DIMENSION)
                    .map_err(|e| e.to_string())?;
                image_bytes_to_preview_data_url(&bytes)
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            image_preview_data_url(Path::new(&path))
        }
    })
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

/// Not called from the Android frontend — Android has no output-folder
/// concept (results stay in the app's private cache and leave via
/// export/share instead), and `tauri-plugin-dialog`'s folder picker isn't
/// even implemented for Android (no `blocking_pick_folder` on that
/// platform, so this couldn't compile there unconditionally).
#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn pick_output_dir(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn pick_output_dir(_app: AppHandle) -> Option<String> {
    None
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
    let placement = Placement {
        x_pct: placement.x,
        y_pct: placement.y,
        scale_pct: placement.scale,
        opacity: placement.opacity,
    };

    // Android has no real output folder to pick, so `output_dir` from the
    // frontend is unused there — results always land in the app's private
    // cache, from where `export_results` copies them out.
    let _ = &output_dir;
    #[cfg(target_os = "android")]
    let (inputs, watermark, output_dir, original_by_staged, stage_failures) =
        stage_batch_for_android(&app, inputs, watermark)?;
    #[cfg(target_os = "android")]
    for (uri, error) in &stage_failures {
        let _ = app.emit("batch-event", &JobEvent::Failed { path: PathBuf::from(uri), error: error.clone() });
    }
    // `inputs` (the staged copies, not the user's real photos) gets moved
    // into `run_batch_sync` below — keep the paths around so they can be
    // cleaned up once the batch is done with them. Confirmed these never
    // got deleted anywhere: every batch left its full staged-input copies
    // sitting in the app's private cache permanently, on top of the
    // output files, which is real, unbounded storage use over time.
    #[cfg(target_os = "android")]
    let staged_inputs_for_cleanup = inputs.clone();
    #[cfg(not(target_os = "android"))]
    let (inputs, output_dir) = (
        inputs.into_iter().map(PathBuf::from).collect::<Vec<PathBuf>>(),
        PathBuf::from(output_dir),
    );

    let cancel = CancelHandle::new();
    *active_batch.0.lock().unwrap() = Some(cancel.clone());

    // The notification's "N of total" counts every file the user actually
    // picked, including ones that failed to stage before `run_batch_sync`
    // ever saw them — those were already reported as Failed above.
    #[cfg(target_os = "android")]
    let total = inputs.len() as u32 + stage_failures.len() as u32;
    #[cfg(target_os = "android")]
    {
        // Best-effort: a batch still runs fine without the notification
        // (e.g. permission denied, or some other plugin error) — this
        // only improves the odds the process survives backgrounding.
        let _ = app.markit_mobile().begin_processing(total);
    }
    // Shared across the image/video thread pools `run_batch_sync` uses
    // internally — counts files that have reached a terminal per-file
    // state, which is what the notification's "N of total" means. Starts
    // pre-seeded with files that already failed to stage.
    #[cfg(target_os = "android")]
    let done_count =
        std::sync::Arc::new(std::sync::atomic::AtomicU32::new(stage_failures.len() as u32));

    let emit_app = app.clone();
    let batch_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking({
        #[cfg(target_os = "android")]
        let done_count = done_count.clone();
        move || {
            run_batch_sync(
                Some(batch_app),
                inputs,
                watermark,
                output_dir,
                placement,
                jpeg_quality,
                cancel,
                move |event: JobEvent| {
                    // On Android, `event`'s path is the staged real path
                    // `stage_batch_for_android` wrote it to — translate it
                    // back to the original `content://` URI the frontend's
                    // per-file state is actually keyed by before anything
                    // downstream (logging, the notification, the emitted
                    // event) sees it.
                    #[cfg(target_os = "android")]
                    let event = rewrite_event_path(event, &original_by_staged);
                    if let JobEvent::Failed { path, error } = &event {
                        eprintln!("[markit] watermark failed for {path:?}: {error}");
                    }
                    #[cfg(target_os = "android")]
                    {
                        let is_terminal = matches!(
                            event,
                            JobEvent::Done { .. }
                                | JobEvent::Failed { .. }
                                | JobEvent::Skipped { .. }
                                | JobEvent::Cancelled { .. }
                        );
                        if is_terminal {
                            let done =
                                done_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            let _ = emit_app.markit_mobile().update_processing(done, total);
                        }
                    }
                    let _ = emit_app.emit("batch-event", &event);
                },
            )
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    *active_batch.0.lock().unwrap() = None;
    #[cfg(target_os = "android")]
    {
        let _ = app.markit_mobile().end_processing();
    }

    // The staged copy of each input has already done its one job (being
    // the real file `run_batch_sync` read from) regardless of whether
    // that file's own watermarking succeeded or failed — nothing later
    // reads it again, so there's no reason to keep it. The *output*
    // files are left alone here: unlike the input copies, those are the
    // actual result the user is about to save or share, and get cleaned
    // up separately, only once `export_results` confirms they're safely
    // copied into the user's own Photos library.
    #[cfg(target_os = "android")]
    for path in &staged_inputs_for_cleanup {
        let _ = std::fs::remove_file(path);
    }

    // Files that never made it into `run_batch_sync` at all (failed to
    // stage) are real failures from the user's point of view — fold them
    // into the summary `run_batch_sync` returns, which only knows about
    // the files it actually attempted.
    #[cfg(target_os = "android")]
    let result = result.map(|mut summary| {
        summary.total += stage_failures.len();
        summary.failed += stage_failures.len();
        summary
    });

    // The one notification that actually matters for "Run in
    // background": the ongoing progress notification `end_processing`
    // just removed only meant anything while the batch was still running
    // — without this, finishing is silent, and there's nothing to tap to
    // get back to the results. Best-effort, same as the rest of this
    // plugin's notification calls.
    #[cfg(target_os = "android")]
    if let Ok(summary) = &result {
        if let Err(e) = app
            .markit_mobile()
            .notify_batch_complete(summary.succeeded as u32, summary.total as u32)
        {
            eprintln!("[markit] couldn't show the batch-complete notification: {e}");
        }
    }
    result
}

/// Rewrites a [`JobEvent`]'s path using the staged→original map built by
/// [`stage_batch_for_android`]. A path missing from the map (shouldn't
/// happen — every staged path was inserted when it was created) passes
/// through unchanged rather than panicking.
#[cfg(target_os = "android")]
fn rewrite_event_path(event: JobEvent, original_by_staged: &std::collections::HashMap<PathBuf, String>) -> JobEvent {
    let lookup = |p: PathBuf| original_by_staged.get(&p).map(PathBuf::from).unwrap_or(p);
    match event {
        JobEvent::Started { path } => JobEvent::Started { path: lookup(path) },
        JobEvent::Progress { path, fraction } => JobEvent::Progress { path: lookup(path), fraction },
        JobEvent::Done { path, output_path } => JobEvent::Done { path: lookup(path), output_path },
        JobEvent::Failed { path, error } => JobEvent::Failed { path: lookup(path), error },
        JobEvent::Skipped { path, reason } => JobEvent::Skipped { path: lookup(path), reason },
        JobEvent::Cancelled { path } => JobEvent::Cancelled { path: lookup(path) },
    }
}

/// Exports results that `run_batch` wrote to a real output folder
/// (desktop) or the app's private cache (Android) out to somewhere the
/// user can actually find them. On desktop this is a no-op — the output
/// folder is already visible, `reveal_output_folder` opens it directly —
/// on Android it copies each path into the device's Photos via the
/// markit-mobile plugin, the Android equivalent of "show in folder".
#[tauri::command]
async fn export_results(_app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let mime_types: Vec<String> = paths.iter().map(|p| image_mime_type(p)).collect();
        let staged_paths = paths.clone();
        tauri::async_runtime::spawn_blocking(move || {
            _app.markit_mobile()
                .export_files(&paths, &mime_types)
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())??;
        // By the time `export_files` returns Ok, every one of these has
        // already been fully copied into the user's own Photos library —
        // confirmed these were never deleted anywhere, so a private
        // duplicate of every exported batch just sat in the app's cache
        // taking up storage for good, on top of the staged input copies
        // (see `run_batch`'s own cleanup) doing the same thing.
        for path in &staged_paths {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = paths;
        Ok(())
    }
}

/// Hands results to the system share sheet instead of saving them —
/// Android only; there's no equivalent desktop action (desktop already has
/// the real output folder to drag files out of).
#[tauri::command]
async fn share_results(_app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let mime_types: Vec<String> = paths.iter().map(|p| image_mime_type(p)).collect();
        tauri::async_runtime::spawn_blocking(move || {
            _app.markit_mobile()
                .share_files(&paths, &mime_types)
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = paths;
        Ok(())
    }
}

/// A `content://` URI's own last path segment is usually just an opaque
/// numeric id (e.g. a photo picked via the system picker, or the watermark
/// image before it's staged) — real filesystem paths already have a usable
/// name, so this only needs to do anything on Android, and only for actual
/// `content://` URIs.
#[tauri::command]
async fn content_display_name(_app: AppHandle, uri: String) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        if uri.starts_with("content://") {
            return tauri::async_runtime::spawn_blocking(move || {
                _app.markit_mobile().file_name(&uri).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(uri)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_markit_mobile::init())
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
            export_results,
            share_results,
            content_display_name,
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
