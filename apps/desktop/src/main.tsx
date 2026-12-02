import React from "react";
import ReactDOM from "react-dom/client";
import { platform } from "@tauri-apps/plugin-os";
import App from "./App";
import AndroidApp from "./android/AndroidApp";
import "./index.css";

// `platform()` reads a global the os plugin's init script injects into the
// Tauri webview before page scripts run — guarded here because that global
// is absent (and this throws) when the dev server's bare URL is loaded
// outside a Tauri webview, e.g. a plain browser tab or `tauri`'s own
// dev-server readiness check.
function isAndroid() {
  try {
    return platform() === "android";
  } catch {
    return false;
  }
}

const Root = isAndroid() ? AndroidApp : App;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
