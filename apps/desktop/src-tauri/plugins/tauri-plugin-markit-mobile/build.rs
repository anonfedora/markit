// This plugin exposes its functionality as plain Rust functions (called
// directly from apps/desktop/src-tauri's own commands), not as
// JS-invokable `#[tauri::command]`s — so there's no COMMANDS list to
// declare here, just the Android project to wire in.
fn main() {
    tauri_plugin::Builder::new(&[])
        .android_path("android")
        .try_build()
        .unwrap();
}
