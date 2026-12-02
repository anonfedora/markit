//! Android-only native glue markit needs that Tauri's own plugins don't
//! cover: decoding HEIC (via the platform's own `BitmapFactory`, since
//! there's no Android build of `libheif`) and saving watermarked results
//! to the device's Photos (there's no "pick an output folder" on Android
//! — see the root project's Android port plan for why).
//!
//! The actual implementation only exists behind `#[cfg(target_os =
//! "android")]` — on every other platform `init()` registers a plugin
//! that does nothing, so the main app can call
//! `.plugin(tauri_plugin_markit_mobile::init())` unconditionally without
//! needing its own `cfg` gate at the call site.

#[cfg(target_os = "android")]
mod mobile;

#[cfg(target_os = "android")]
pub use mobile::MarkitMobile;

#[cfg(target_os = "android")]
use tauri::Manager;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("tauri error: {0}")]
    Tauri(#[from] tauri::Error),
    #[cfg(target_os = "android")]
    #[error("plugin registration failed: {0}")]
    PluginRegister(#[from] tauri::plugin::mobile::PluginInvokeError),
    #[error("plugin invocation failed: {0}")]
    PluginInvoke(String),
    #[error("base64 decode failed: {0}")]
    Base64(#[from] base64::DecodeError),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(target_os = "android")]
pub trait MarkitMobileExt<R: Runtime> {
    /// The Android-only HEIC decode / export-to-Photos APIs. Only
    /// compiled when `target_os = "android"` — there's nothing to call
    /// on desktop, since desktop handles both natively (HEIC via
    /// `libheif` in `markit-core`, and a real output folder instead of
    /// an export step).
    fn markit_mobile(&self) -> &MarkitMobile<R>;
}

#[cfg(target_os = "android")]
impl<R: Runtime, T: tauri::Manager<R>> MarkitMobileExt<R> for T {
    fn markit_mobile(&self) -> &MarkitMobile<R> {
        self.state::<MarkitMobile<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("markit-mobile")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                let handle = mobile::init(_app, _api)?;
                _app.manage(handle);
            }
            Ok(())
        })
        .build()
}
