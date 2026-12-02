import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";

export type Placement = { x: number; y: number; scale: number; opacity: number };

export type FontFamily = "Sans" | "Serif" | "Mono" | "Display" | "LibreFranklin" | "Raleway";
export const FONT_OPTIONS: { value: FontFamily; label: string }[] = [
  { value: "Sans", label: "Sans (Roboto)" },
  { value: "Serif", label: "Serif (Merriweather)" },
  { value: "Mono", label: "Mono (Roboto Mono)" },
  { value: "Display", label: "Display (Abril Fatface)" },
  { value: "LibreFranklin", label: "Sans (Libre Franklin)" },
  { value: "Raleway", label: "Sans (Raleway)" },
];

export type TextWatermark = {
  text: string;
  family: FontFamily;
  bold: boolean;
  italic: boolean;
  color: [number, number, number];
};
export type WatermarkSource = { Image: string } | { Text: TextWatermark };
export type FontCapability = { family: FontFamily; bold: boolean; italic: boolean };

export function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace("#", "");
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

// Persisted across restarts: everything that's a "setting" (watermark
// choice/styling, output folder, placement, quality). Deliberately
// excludes per-run state (input files, statuses, summary) — those are
// specific to one batch, not a standing preference.
export type PersistedSettings = {
  watermarkMode: "image" | "text";
  watermark: string | null;
  text: string;
  family: FontFamily;
  bold: boolean;
  italic: boolean;
  textColorHex: string;
  outputDir: string | null;
  placement: Placement;
  jpegQuality: number;
};

export const SETTINGS_KEY = "markit:settings:v1";

export function loadSettings(): Partial<PersistedSettings> {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

// Read once at module load, not per-render — only used to seed useState's
// lazy initial values below.
const initialSettings = loadSettings();

export type JobEvent =
  | { type: "Started"; path: string }
  | { type: "Progress"; path: string; fraction: number }
  | { type: "Done"; path: string; output_path: string }
  | { type: "Failed"; path: string; error: string }
  | { type: "Skipped"; path: string; reason: string }
  | { type: "Cancelled"; path: string };

export type BatchSummary = {
  total: number;
  succeeded: number;
  failed: number;
  skipped: number;
  cancelled: number;
};

export type FileStatus =
  | { status: "queued" }
  | { status: "processing"; fraction?: number }
  | { status: "done" }
  | { status: "failed"; detail: string }
  | { status: "skipped"; detail: string }
  | { status: "cancelled" };

const IMAGE_EXT = new Set([
  "png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "heic", "heif",
]);

export function fileName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

export function isImage(path: string) {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return IMAGE_EXT.has(ext);
}

export function clamp(n: number, min: number, max: number) {
  return Math.min(max, Math.max(min, n));
}

// Fetches a downscaled data: URL for a file path via the Rust-side
// `read_image_preview`/`read_video_preview` commands, instead of Tauri's
// asset protocol — so the webview never needs filesystem access of its
// own to preview a user-picked file that could be located anywhere on
// disk. `read_video_preview` grabs the video's first frame via ffmpeg.
export function useMediaPreview(path: string | null) {
  const [state, setState] = useState<{ url: string | null; error: string | null }>({
    url: null,
    error: null,
  });

  useEffect(() => {
    if (!path) {
      setState({ url: null, error: null });
      return;
    }
    let cancelled = false;
    const command = isImage(path) ? "read_image_preview" : "read_video_preview";
    invoke<string>(command, { path })
      .then((dataUrl) => {
        if (!cancelled) setState({ url: dataUrl, error: null });
      })
      .catch((e) => {
        if (!cancelled) setState({ url: null, error: String(e) });
      });
    return () => {
      cancelled = true;
    };
  }, [path]);

  return state;
}

function useImagePreview(path: string | null) {
  return useMediaPreview(path).url;
}

// The preview's natural pixel size — needed to work out how much of the
// preview box is actual image/video content vs. letterboxing (see
// `containedRect` below). A data: URL decodes instantly from cache, so a
// plain <img> load is simplest here; no Rust round-trip needed.
export function useNaturalSize(url: string | null) {
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);

  useEffect(() => {
    if (!url) {
      setSize(null);
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (!cancelled) setSize({ width: img.naturalWidth, height: img.naturalHeight });
    };
    img.src = url;
    return () => {
      cancelled = true;
    };
  }, [url]);

  return size;
}

// Where the actual image/video content sits inside a `background-size:
// contain` box — the box itself almost never matches the media's aspect
// ratio, so the content is letterboxed (centered, with empty bars on one
// axis) rather than filling the box edge-to-edge. Placement is defined as
// a fraction of the media itself (and that's what ffmpeg positions
// against in the real output), so dragging — and rendering the dragged
// position — has to be measured against this rect, not the outer box,
// or "top-left of the video" and "top-left of the box" silently diverge.
export function containedRect(
  box: { width: number; height: number },
  natural: { width: number; height: number } | null,
) {
  if (!natural || !natural.width || !natural.height) {
    return { left: 0, top: 0, width: box.width, height: box.height };
  }
  const boxAspect = box.width / box.height;
  const naturalAspect = natural.width / natural.height;
  if (naturalAspect > boxAspect) {
    const height = box.width / naturalAspect;
    return { left: 0, top: (box.height - height) / 2, width: box.width, height };
  }
  const width = box.height * naturalAspect;
  return { left: (box.width - width) / 2, top: 0, width, height: box.height };
}

// Debounced data: URL preview for a text watermark, re-rendered via the
// Rust-side `render_text_preview` command whenever any styling changes.
export function useTextPreview(
  text: string,
  family: FontFamily,
  bold: boolean,
  italic: boolean,
  color: [number, number, number],
) {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    if (!text.trim()) {
      setUrl(null);
      return;
    }
    let cancelled = false;
    const handle = setTimeout(() => {
      invoke<string>("render_text_preview", { watermark: { text, family, bold, italic, color } })
        .then((dataUrl) => {
          if (!cancelled) setUrl(dataUrl);
        })
        .catch(() => {
          if (!cancelled) setUrl(null);
        });
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(handle);
    };
  }, [text, family, bold, italic, color]);

  return url;
}

export default function App() {
  const [watermarkMode, setWatermarkMode] = useState<"image" | "text">(initialSettings.watermarkMode ?? "image");
  const [watermark, setWatermark] = useState<string | null>(initialSettings.watermark ?? null);
  const [text, setText] = useState(initialSettings.text ?? "");
  const [family, setFamily] = useState<FontFamily>(initialSettings.family ?? "Sans");
  const [bold, setBold] = useState(initialSettings.bold ?? false);
  const [italic, setItalic] = useState(initialSettings.italic ?? false);
  const [textColorHex, setTextColorHex] = useState(initialSettings.textColorHex ?? "#ffffff");
  const [fontCapabilities, setFontCapabilities] = useState<Record<FontFamily, { bold: boolean; italic: boolean }>>(
    {} as Record<FontFamily, { bold: boolean; italic: boolean }>,
  );
  const [inputs, setInputs] = useState<string[]>([]);
  const [outputDir, setOutputDir] = useState<string | null>(initialSettings.outputDir ?? null);
  const [placement, setPlacement] = useState<Placement>(
    initialSettings.placement ?? { x: 0.5, y: 0.92, scale: 0.18, opacity: 1 },
  );
  const [jpegQuality, setJpegQuality] = useState(initialSettings.jpegQuality ?? 95);
  const [running, setRunning] = useState(false);
  const [summary, setSummary] = useState<BatchSummary | null>(null);
  const [statuses, setStatuses] = useState<Record<string, FileStatus>>({});

  const previewRef = useRef<HTMLDivElement>(null);
  const draggingRef = useRef(false);
  const watermarkDropRef = useRef<HTMLDivElement>(null);
  const inputsDropRef = useRef<HTMLDivElement>(null);
  const [dragOverZone, setDragOverZone] = useState<"watermark" | "inputs" | null>(null);

  // Persist settings (not the input file list or run results, which are
  // per-batch, not standing preferences) so they survive an app restart.
  useEffect(() => {
    const settings: PersistedSettings = {
      watermarkMode,
      watermark,
      text,
      family,
      bold,
      italic,
      textColorHex,
      outputDir,
      placement,
      jpegQuality,
    };
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    } catch {
      // Ignore (e.g. storage disabled) — persistence is a convenience, not
      // required for the app to function.
    }
  }, [watermarkMode, watermark, text, family, bold, italic, textColorHex, outputDir, placement, jpegQuality]);

  useEffect(() => {
    const unlisten = listen<JobEvent>("batch-event", (event) => {
      const e = event.payload;
      setStatuses((prev) => {
        const next = { ...prev };
        if (e.type === "Started") next[e.path] = { status: "processing" };
        else if (e.type === "Progress") next[e.path] = { status: "processing", fraction: e.fraction };
        else if (e.type === "Done") next[e.path] = { status: "done" };
        else if (e.type === "Failed") next[e.path] = { status: "failed", detail: e.error };
        else if (e.type === "Skipped") next[e.path] = { status: "skipped", detail: e.reason };
        else if (e.type === "Cancelled") next[e.path] = { status: "cancelled" };
        return next;
      });
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    invoke<FontCapability[]>("font_capabilities").then((caps) => {
      setFontCapabilities(
        Object.fromEntries(caps.map((c) => [c.family, { bold: c.bold, italic: c.italic }])) as Record<
          FontFamily,
          { bold: boolean; italic: boolean }
        >,
      );
    });
  }, []);

  // Tauri's drag-drop event is window-level, not element-level, and reports
  // positions in physical pixels — hit-test it against each drop zone's
  // bounding rect (converted to logical pixels) to decide where a drop
  // should land, and to drive hover highlighting.
  useEffect(() => {
    const hitTest = (ref: React.RefObject<HTMLElement | null>, physX: number, physY: number) => {
      const el = ref.current;
      if (!el) return false;
      const scale = window.devicePixelRatio || 1;
      const rect = el.getBoundingClientRect();
      const x = physX / scale;
      const y = physY / scale;
      return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
    };

    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "leave") {
          setDragOverZone(null);
          return;
        }

        const { x, y } = payload.position;
        const zone: "watermark" | "inputs" =
          watermarkMode === "image" && hitTest(watermarkDropRef, x, y) ? "watermark" : "inputs";

        if (payload.type === "drop") {
          setDragOverZone(null);
          if (zone === "watermark") {
            const png = payload.paths.find((p) => p.toLowerCase().endsWith(".png"));
            if (png) setWatermark(png);
          } else {
            invoke<string[]>("expand_dropped_paths", { paths: payload.paths }).then((expanded) => {
              if (expanded.length) {
                setInputs(expanded);
                setStatuses({});
                setSummary(null);
              }
            });
          }
        } else {
          setDragOverZone(zone);
        }
      })
      .then((fn) => {
        unlisten = fn;
      });

    return () => unlisten?.();
  }, [watermarkMode]);

  const currentFontCapability = fontCapabilities[family];

  // A toggle left "on" for a style the current font has no real file for
  // would silently do nothing — reset it instead of leaving that trap set.
  useEffect(() => {
    if (!currentFontCapability) return;
    if (bold && !currentFontCapability.bold) setBold(false);
    if (italic && !currentFontCapability.italic) setItalic(false);
  }, [family, currentFontCapability, bold, italic]);

  const previewSample = inputs[0] ?? null;
  const { url: samplePreviewUrl, error: samplePreviewError } = useMediaPreview(previewSample);
  const sampleNaturalSize = useNaturalSize(samplePreviewUrl);

  // Tracked explicitly (not just read from previewRef on drag/render) so a
  // window resize recomputes the content rect too, not just a new drag.
  const [previewBoxSize, setPreviewBoxSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const el = previewRef.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setPreviewBoxSize({ width, height });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const previewContent = containedRect(previewBoxSize, sampleNaturalSize);

  const imageWatermarkPreviewUrl = useImagePreview(watermark);
  const textColor = useMemo(() => hexToRgb(textColorHex), [textColorHex]);
  const textWatermarkPreviewUrl = useTextPreview(text, family, bold, italic, textColor);
  const overlayPreviewUrl = watermarkMode === "image" ? imageWatermarkPreviewUrl : textWatermarkPreviewUrl;

  const pickWatermark = useCallback(async () => {
    const path = await invoke<string | null>("pick_watermark");
    if (path) setWatermark(path);
  }, []);

  const pickInputs = useCallback(async () => {
    const paths = await invoke<string[]>("pick_inputs");
    if (paths.length) {
      setInputs(paths);
      setStatuses({});
      setSummary(null);
    }
  }, []);

  const pickOutputDir = useCallback(async () => {
    const dir = await invoke<string | null>("pick_output_dir");
    if (dir) setOutputDir(dir);
  }, []);

  const moveTo = useCallback(
    (clientX: number, clientY: number) => {
      const rect = previewRef.current?.getBoundingClientRect();
      if (!rect || !previewContent.width || !previewContent.height) return;
      const x = clamp((clientX - rect.left - previewContent.left) / previewContent.width, 0, 1);
      const y = clamp((clientY - rect.top - previewContent.top) / previewContent.height, 0, 1);
      setPlacement((p) => ({ ...p, x, y }));
    },
    [previewContent],
  );

  const onWatermarkPointerDown = useCallback(
    (e: React.PointerEvent) => {
      e.preventDefault();
      draggingRef.current = true;
      moveTo(e.clientX, e.clientY);
      const onMove = (ev: PointerEvent) => draggingRef.current && moveTo(ev.clientX, ev.clientY);
      const onUp = () => {
        draggingRef.current = false;
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    },
    [moveTo],
  );

  const hasWatermark = watermarkMode === "image" ? Boolean(watermark) : text.trim().length > 0;

  // Shared by the main run and "Retry failed" — only the target subset's
  // statuses are touched, so a retry doesn't reset already-done files.
  const runBatch = useCallback(
    async (targets: string[]) => {
      if (!hasWatermark || !outputDir || targets.length === 0) return;
      const watermarkSource: WatermarkSource =
        watermarkMode === "image"
          ? { Image: watermark as string }
          : { Text: { text, family, bold, italic, color: textColor } };
      setRunning(true);
      setSummary(null);
      setStatuses((prev) => ({
        ...prev,
        ...Object.fromEntries(targets.map((p) => [p, { status: "queued" as const }])),
      }));
      try {
        const result = await invoke<BatchSummary>("run_batch", {
          inputs: targets,
          watermark: watermarkSource,
          outputDir,
          placement,
          jpegQuality,
        });
        setSummary(result);
      } finally {
        setRunning(false);
      }
    },
    [hasWatermark, watermarkMode, watermark, text, family, bold, italic, textColor, outputDir, placement, jpegQuality],
  );

  const run = useCallback(() => runBatch(inputs), [runBatch, inputs]);

  const failedInputs = useMemo(
    () => inputs.filter((p) => statuses[p]?.status === "failed"),
    [inputs, statuses],
  );
  const retryFailed = useCallback(() => runBatch(failedInputs), [runBatch, failedInputs]);

  const cancelRun = useCallback(() => {
    invoke("cancel_batch");
  }, []);

  const canRun = Boolean(hasWatermark && outputDir && inputs.length > 0 && !running);

  return (
    <div className="h-screen bg-neutral-950 text-neutral-100 p-6 flex flex-col gap-6 overflow-hidden">
      <header className="flex items-center gap-3">
        <img src="/logo.png" alt="" className="w-10 h-10 rounded-lg" />
        <div>
          <h1 className="text-2xl font-semibold">markit</h1>
          <p className="text-neutral-400 text-sm">Batch-watermark images and videos.</p>
        </div>
      </header>

      <div className="grid grid-cols-[1fr_320px] gap-6 flex-1 min-h-0">
        <section className="flex flex-col gap-3 min-h-0">
          <h2 className="font-medium text-neutral-200">Preview — drag the logo to reposition it</h2>

          <div
            ref={previewRef}
            className="relative flex-1 min-h-[420px] rounded-lg bg-neutral-900 border border-neutral-800 overflow-hidden select-none"
            style={
              samplePreviewUrl
                ? {
                    backgroundImage: `url(${samplePreviewUrl})`,
                    backgroundSize: "contain",
                    backgroundPosition: "center",
                    backgroundRepeat: "no-repeat",
                  }
                : undefined
            }
          >
            {!samplePreviewUrl && (
              <div className="absolute inset-0 flex items-center justify-center text-neutral-600 text-sm px-8 text-center">
                {inputs.length === 0
                  ? "Choose files to see a preview"
                  : samplePreviewError
                    ? `Couldn't load a preview — placement still applies: ${samplePreviewError}`
                    : "Loading preview…"}
              </div>
            )}
            {overlayPreviewUrl && (
              <img
                src={overlayPreviewUrl}
                onPointerDown={onWatermarkPointerDown}
                draggable={false}
                className="absolute cursor-move"
                style={{
                  left: `${previewContent.left + placement.x * previewContent.width}px`,
                  top: `${previewContent.top + placement.y * previewContent.height}px`,
                  width: `${placement.scale * previewContent.width}px`,
                  transform: "translate(-50%, -50%)",
                  opacity: placement.opacity,
                }}
              />
            )}
          </div>

          <div className="flex gap-8 text-sm text-neutral-300">
            <label className="flex items-center gap-2">
              Size
              <input
                type="range"
                min={0.03}
                max={0.6}
                step={0.01}
                value={placement.scale}
                onChange={(e) => setPlacement((p) => ({ ...p, scale: Number(e.target.value) }))}
              />
            </label>
            <label className="flex items-center gap-2">
              Opacity
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={placement.opacity}
                onChange={(e) => setPlacement((p) => ({ ...p, opacity: Number(e.target.value) }))}
              />
            </label>
            <label className="flex items-center gap-2">
              JPEG quality
              <input
                type="range"
                min={50}
                max={100}
                value={jpegQuality}
                onChange={(e) => setJpegQuality(Number(e.target.value))}
              />
              <span>{jpegQuality}</span>
            </label>
          </div>
        </section>

        <aside className="flex flex-col gap-4 min-h-0">
          <div className="flex flex-col gap-2">
            <span className="text-xs uppercase tracking-wide text-neutral-500">Watermark</span>
            <div className="flex rounded-md border border-neutral-800 overflow-hidden text-sm">
              <button
                onClick={() => setWatermarkMode("image")}
                className={`flex-1 py-1.5 ${watermarkMode === "image" ? "bg-blue-600" : "bg-neutral-900 text-neutral-400"}`}
              >
                Image logo
              </button>
              <button
                onClick={() => setWatermarkMode("text")}
                className={`flex-1 py-1.5 ${watermarkMode === "text" ? "bg-blue-600" : "bg-neutral-900 text-neutral-400"}`}
              >
                Text
              </button>
            </div>

            {/* Fixed min-height so switching modes doesn't shift everything
                below it — kept small since both branches are now similarly
                tall (a thumbnail in Image mode, one extra control row in
                Text mode), rather than leaving a big empty gap either way. */}
            {watermarkMode === "image" ? (
              <div
                ref={watermarkDropRef}
                className={`min-h-[88px] flex flex-col gap-2 rounded-md transition-shadow ${
                  dragOverZone === "watermark" ? "ring-2 ring-blue-500" : ""
                }`}
              >
                <Picker label="PNG, transparent background" value={watermark} onPick={pickWatermark} />
                {imageWatermarkPreviewUrl && (
                  <img
                    src={imageWatermarkPreviewUrl}
                    alt=""
                    className="h-10 rounded border border-neutral-800 bg-neutral-900 object-contain self-start px-2"
                  />
                )}
              </div>
            ) : (
              <div className="min-h-[88px] flex flex-col gap-2">
                <textarea
                  value={text}
                  onChange={(e) => setText(e.target.value)}
                  placeholder="© Your name 2027"
                  rows={2}
                  className="rounded-md border border-neutral-800 bg-neutral-900 px-3 py-2 text-sm placeholder:text-neutral-600 resize-none"
                />
                <div className="flex gap-2">
                  <select
                    value={family}
                    onChange={(e) => setFamily(e.target.value as FontFamily)}
                    className="flex-1 rounded-md border border-neutral-800 bg-neutral-900 px-2 py-1.5 text-sm"
                  >
                    {FONT_OPTIONS.map((f) => (
                      <option key={f.value} value={f.value}>
                        {f.label}
                      </option>
                    ))}
                  </select>
                  <button
                    onClick={() => setBold((b) => !b)}
                    disabled={currentFontCapability ? !currentFontCapability.bold : false}
                    title={currentFontCapability?.bold === false ? "This font has no bold weight" : undefined}
                    className={`w-9 rounded-md border text-sm font-bold disabled:opacity-30 disabled:cursor-not-allowed ${
                      bold ? "border-blue-500 bg-blue-600" : "border-neutral-800 bg-neutral-900 text-neutral-400"
                    }`}
                  >
                    B
                  </button>
                  <button
                    onClick={() => setItalic((i) => !i)}
                    disabled={currentFontCapability ? !currentFontCapability.italic : false}
                    title={currentFontCapability?.italic === false ? "This font has no italic style" : undefined}
                    className={`w-9 rounded-md border text-sm italic disabled:opacity-30 disabled:cursor-not-allowed ${
                      italic ? "border-blue-500 bg-blue-600" : "border-neutral-800 bg-neutral-900 text-neutral-400"
                    }`}
                  >
                    I
                  </button>
                  <input
                    type="color"
                    value={textColorHex}
                    onChange={(e) => setTextColorHex(e.target.value)}
                    className="w-9 rounded-md border border-neutral-800 bg-neutral-900"
                  />
                </div>
              </div>
            )}
          </div>
          <div
            ref={inputsDropRef}
            className={`rounded-md transition-shadow ${dragOverZone === "inputs" ? "ring-2 ring-blue-500" : ""}`}
          >
            <Picker
              label={`Input files or drop them here${inputs.length ? ` (${inputs.length} selected)` : ""}`}
              value={inputs[0] ?? null}
              extra={inputs.length > 1 ? `+${inputs.length - 1} more` : undefined}
              onPick={pickInputs}
            />
          </div>
          <Picker label="Output folder" value={outputDir} onPick={pickOutputDir} />

          {running ? (
            <button
              onClick={cancelRun}
              className="mt-2 rounded-md border border-red-800 bg-red-950 text-red-300 py-2 font-medium hover:bg-red-900"
            >
              Cancel
            </button>
          ) : (
            <button
              onClick={run}
              disabled={!canRun}
              className="mt-2 rounded-md bg-blue-600 disabled:bg-neutral-800 disabled:text-neutral-500 py-2 font-medium"
            >
              {`Watermark ${inputs.length || ""} file${inputs.length === 1 ? "" : "s"}`}
            </button>
          )}

          {summary && (
            <div className="flex flex-col gap-2">
              <p className="text-sm text-neutral-300">
                {summary.succeeded} succeeded, {summary.failed} failed, {summary.skipped} skipped,{" "}
                {summary.cancelled} cancelled (of {summary.total}).
              </p>
              {summary.failed > 0 && (
                <button
                  onClick={retryFailed}
                  disabled={running}
                  className="rounded-md border border-neutral-800 bg-neutral-900 py-1.5 text-sm hover:border-neutral-700 disabled:opacity-50"
                >
                  Retry {summary.failed} failed file{summary.failed === 1 ? "" : "s"}
                </button>
              )}
              {summary.succeeded > 0 && outputDir && (
                <button
                  onClick={() => invoke("reveal_output_folder", { path: outputDir })}
                  className="rounded-md border border-neutral-800 bg-neutral-900 py-1.5 text-sm hover:border-neutral-700"
                >
                  Show in folder
                </button>
              )}
            </div>
          )}

          <div className="flex-1 overflow-y-auto rounded-md border border-neutral-800 divide-y divide-neutral-800">
            {inputs.map((path) => {
              const status = statuses[path];
              const detail =
                status?.status === "failed" || status?.status === "skipped" ? status.detail : undefined;
              return (
                <div key={path} className="px-3 py-2 text-xs flex flex-col gap-0.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate">{fileName(path)}</span>
                    <StatusBadge status={status} />
                  </div>
                  {detail && (
                    <span
                      title={detail}
                      className={`truncate ${status?.status === "failed" ? "text-red-400/80" : "text-yellow-400/80"}`}
                    >
                      {detail}
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        </aside>
      </div>
    </div>
  );
}

function Picker({
  label,
  value,
  extra,
  onPick,
}: {
  label: string;
  value: string | null;
  extra?: string;
  onPick: () => void;
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs uppercase tracking-wide text-neutral-500">{label}</span>
      <button
        onClick={onPick}
        className="text-left rounded-md border border-neutral-800 bg-neutral-900 px-3 py-2 text-sm hover:border-neutral-700"
      >
        {value ? (
          <span className="truncate block">
            {fileName(value)} {extra && <span className="text-neutral-500">{extra}</span>}
          </span>
        ) : (
          <span className="text-neutral-500">Click to choose…</span>
        )}
      </button>
    </div>
  );
}

function StatusBadge({ status }: { status?: FileStatus }) {
  if (!status) return <span className="text-neutral-600">pending</span>;
  switch (status.status) {
    case "queued":
      return <span className="text-neutral-500">queued</span>;
    case "processing":
      return (
        <span className="text-blue-400">
          {status.fraction !== undefined ? `${Math.round(status.fraction * 100)}%` : "processing"}
        </span>
      );
    case "done":
      return <span className="text-green-400">done</span>;
    case "failed":
      return (
        <span className="text-red-400" title={status.detail}>
          failed
        </span>
      );
    case "skipped":
      return (
        <span className="text-yellow-400" title={status.detail}>
          skipped
        </span>
      );
    case "cancelled":
      return <span className="text-neutral-500">cancelled</span>;
  }
}
