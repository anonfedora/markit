use base64::Engine;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::{
    ipc::Channel,
    plugin::{PluginApi, PluginHandle},
    AppHandle, Runtime,
};

const PLUGIN_IDENTIFIER: &str = "com.markit.mobile";

pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<MarkitMobile<R>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "MarkitMobilePlugin")?;
    Ok(MarkitMobile(handle))
}

#[derive(Debug)]
pub struct MarkitMobile<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Clone for MarkitMobile<R> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

#[derive(Serialize)]
struct GetFileNameArgs<'a> {
    uri: &'a str,
}

#[derive(Deserialize)]
struct GetFileNameResponse {
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StageContentUriArgs<'a> {
    uri: &'a str,
    dest_path: &'a str,
}

#[derive(Deserialize)]
struct StageContentUriResponse {
    #[serde(rename = "isHeic")]
    is_heic: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewContentUriArgs<'a> {
    uri: &'a str,
    max_dimension: u32,
}

#[derive(Deserialize)]
struct PreviewContentUriResponse {
    #[serde(rename = "bytesBase64")]
    bytes_base64: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportFilesArgs<'a> {
    paths: &'a [String],
    mime_types: &'a [String],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareFilesArgs<'a> {
    paths: &'a [String],
    mime_types: &'a [String],
}

#[derive(Serialize)]
struct BeginProcessingArgs {
    total: u32,
}

#[derive(Serialize)]
struct UpdateProcessingArgs {
    done: u32,
    total: u32,
}

#[derive(Serialize)]
struct NotifyBatchCompleteArgs {
    succeeded: u32,
    total: u32,
}

#[derive(Deserialize)]
struct Empty {}

#[derive(Serialize)]
struct ProbeVideoArgs<'a> {
    path: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbeVideoResponse {
    width: u32,
    height: u32,
    duration_secs: f64,
    bitrate: Option<u64>,
    has_audio: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WatermarkVideoArgs<'a> {
    args: &'a [String],
    /// Needed on the Kotlin side to turn FFmpegKit's statistics callback
    /// (elapsed encoded time) into a 0.0-1.0 fraction — Rust already has
    /// this from the `probeVideo` call `watermark_video`'s caller makes
    /// first, so there's no reason to probe it a second time in Kotlin.
    duration_secs: f64,
    progress: Channel<f32>,
}

impl<R: Runtime> MarkitMobile<R> {
    /// Stages one picked `content://` URI into a real file at `dest_path`
    /// — see the Kotlin side's doc comment for why format detection
    /// (HEIC or not) happens there, off a single read, rather than this
    /// Rust side peeking first: a `content://` URI from the system Photo
    /// Picker's compat shim can only be opened for one real read, so a
    /// separate peek-then-read here would permanently break the second
    /// read (confirmed on-device, reproducibly, as "could not open input
    /// stream" on the second open — not a timing fluke).
    ///
    /// Returns whether the source was HEIC — the bytes written to
    /// `dest_path` are always something `markit_core::load_image_bytes`
    /// can decode by content, but the caller picked `dest_path`'s *name*
    /// before this call could know that, so a HEIC source needs the
    /// caller to rename it afterward (see [`crate::lib`]'s caller for
    /// why: the later watermarked output inherits this name, and
    /// `export_results`'s MediaStore insert trusts that name's extension
    /// for a MIME type — confirmed on-device that mismatch makes
    /// MediaStore reject the insert outright).
    pub fn stage_content_uri(&self, uri: &str, dest_path: &str) -> crate::Result<bool> {
        let response = self
            .0
            .run_mobile_plugin::<StageContentUriResponse>(
                "stageContentUri",
                StageContentUriArgs { uri, dest_path },
            )
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(response.is_heic)
    }

    /// The preview-only counterpart to [`Self::stage_content_uri`]:
    /// returns bytes instead of writing a file, downscaled when the
    /// source turns out to be HEIC — see the Kotlin side's doc comment.
    pub fn preview_content_uri(&self, uri: &str, max_dimension: u32) -> crate::Result<Vec<u8>> {
        let response = self
            .0
            .run_mobile_plugin::<PreviewContentUriResponse>(
                "previewContentUri",
                PreviewContentUriArgs { uri, max_dimension },
            )
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(response.bytes_base64)?;
        Ok(bytes)
    }

    /// The picked file's original display name (with extension), looked
    /// up via `ContentResolver` — a `content://` URI's own path segment
    /// doesn't reliably carry one. Used only to pick a plausible staged
    /// filename (for `markit-batch`'s extension-based image/video
    /// dispatch) — never to decide the file's real *format*, which
    /// [`Self::stage_content_uri`]/[`Self::preview_content_uri`] sniff
    /// from actual bytes instead; see their doc comments for why a name
    /// (or declared MIME type) can't be trusted for that.
    pub fn file_name(&self, uri: &str) -> crate::Result<String> {
        let response = self
            .0
            .run_mobile_plugin::<GetFileNameResponse>("getFileName", GetFileNameArgs { uri })
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(response.name)
    }

    /// Copies files already sitting in the app's private cache into the
    /// device's Photos (MediaStore) — the Android equivalent of "Show in
    /// folder", since there's no output folder to show.
    pub fn export_files(&self, paths: &[String], mime_types: &[String]) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>("exportFiles", ExportFilesArgs { paths, mime_types })
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    /// Hands files to the system share sheet via a `FileProvider` URI —
    /// the Android equivalent of desktop's "Show in folder" when the user
    /// wants to send results elsewhere instead of saving to Photos.
    pub fn share_files(&self, paths: &[String], mime_types: &[String]) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>("shareFiles", ShareFilesArgs { paths, mime_types })
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    /// Starts `MarkitBatchService` so the OS keeps the app process alive
    /// (with a progress notification, where granted) for the duration of
    /// a batch — see the service's own doc comment for why this is needed
    /// at all. Call once per batch, before the first `update_processing`.
    pub fn begin_processing(&self, total: u32) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>("beginProcessingForeground", BeginProcessingArgs { total })
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    pub fn update_processing(&self, done: u32, total: u32) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>(
                "updateProcessingNotification",
                UpdateProcessingArgs { done, total },
            )
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    pub fn end_processing(&self) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>("endProcessingForeground", ())
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    /// Posts a notification announcing a finished batch, independent of
    /// the ongoing progress notification `end_processing` just removed —
    /// see the Kotlin side's doc comment for why this is the one that
    /// actually matters for "Run in background": tapping it reopens the
    /// app. Call once per batch, after `end_processing`.
    pub fn notify_batch_complete(&self, succeeded: u32, total: u32) -> crate::Result<()> {
        self.0
            .run_mobile_plugin::<Empty>(
                "showBatchCompleteNotification",
                NotifyBatchCompleteArgs { succeeded, total },
            )
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }

    /// Reads a video's dimensions/duration/bitrate/audio-presence via
    /// `FFprobeKit`, mirroring desktop's `Ffmpeg::probe` — but reading
    /// `MediaInformation`'s typed fields directly instead of scraping
    /// ffprobe's JSON output, since there's no subprocess/stdout here.
    pub fn probe_video(&self, path: &str) -> crate::Result<markit_video::VideoInfo> {
        let response = self
            .0
            .run_mobile_plugin::<ProbeVideoResponse>("probeVideo", ProbeVideoArgs { path })
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(markit_video::VideoInfo {
            width: response.width,
            height: response.height,
            duration_secs: response.duration_secs,
            bitrate: response.bitrate,
            has_audio: response.has_audio,
        })
    }

    /// Runs `FFmpegKit` with `args` (built by `markit_video::build_ffmpeg_args`
    /// — the same pure argument logic desktop's subprocess path uses),
    /// reporting progress as FFmpegKit's statistics callback fires. Blocks
    /// until the session completes; `progress` may be called from a
    /// different thread than the caller (FFmpegKit's callbacks run on its
    /// own executor), which is why it takes `&dyn Fn` rather than
    /// `impl FnMut`.
    pub fn watermark_video(
        &self,
        args: &[String],
        duration_secs: f64,
        progress: Box<dyn Fn(f32) + Send + Sync>,
    ) -> crate::Result<()> {
        let channel = Channel::new(move |body| {
            // Kotlin's `Channel.send` only accepts a `JSObject`, not a bare
            // primitive — see the Kotlin side's `watermarkVideo`, which
            // sends `{"fraction": <float>}`.
            if let tauri::ipc::InvokeResponseBody::Json(json) = body {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) {
                    if let Some(fraction) = value.get("fraction").and_then(|v| v.as_f64()) {
                        progress(fraction as f32);
                    }
                }
            }
            Ok(())
        });
        self.0
            .run_mobile_plugin::<Empty>(
                "watermarkVideo",
                WatermarkVideoArgs { args, duration_secs, progress: channel },
            )
            .map_err(|e| crate::Error::PluginInvoke(e.to_string()))?;
        Ok(())
    }
}
