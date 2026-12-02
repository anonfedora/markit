import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./theme.css";
import {
  hexToRgb, loadSettings, SETTINGS_KEY,
  useNaturalSize, useTextPreview,
  type Placement, type FontFamily, type FontCapability,
  type WatermarkSource, type JobEvent, type BatchSummary, type FileStatus,
  type PersistedSettings,
} from "../App";
import {
  loadSavedWatermarks, saveSavedWatermark, loadRecentBatches, addRecentBatch, newId,
  type SavedWatermark, type RecentBatch,
} from "./store";
import { useAndroidImagePreview } from "./useImagePreview";
import { useDisplayName } from "./useDisplayName";
import { Home } from "./screens/Home";
import { Watermark } from "./screens/Watermark";
import { SelectPhotos } from "./screens/SelectPhotos";
import { PlacementScreen } from "./screens/Placement";
import { Processing } from "./screens/Processing";
import { BatchComplete } from "./screens/BatchComplete";
import { FailedDetails } from "./screens/FailedDetails";

type Screen = "home" | "watermark" | "select-photos" | "placement" | "processing" | "complete" | "failed-details";

const initialSettings: Partial<PersistedSettings> = loadSettings();
const DEFAULT_JPEG_QUALITY = 95;

export default function AndroidApp() {
  const [stack, setStack] = useState<Screen[]>(["home"]);
  const screen = stack[stack.length - 1];
  const push = useCallback((s: Screen) => setStack((st) => [...st, s]), []);
  const pop = useCallback(() => setStack((st) => (st.length > 1 ? st.slice(0, -1) : st)), []);
  const resetTo = useCallback((s: Screen) => setStack([s]), []);

  // --- Watermark config (mirrors App.tsx's desktop state) ---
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
  const [placement, setPlacement] = useState<Placement>(
    initialSettings.placement ?? { x: 0.95, y: 0.95, scale: 0.22, opacity: 0.9 },
  );

  // --- Per-batch state ---
  const [inputs, setInputs] = useState<string[]>([]);
  const [placementIndex, setPlacementIndex] = useState(0);
  const [statuses, setStatuses] = useState<Record<string, FileStatus>>({});
  const [outputPaths, setOutputPaths] = useState<string[]>([]);
  // Kept in sync with `outputPaths` but readable synchronously right
  // after `run_batch`'s invoke resolves, inside `runBatch` below — that
  // closure was created (and so closed over `outputPaths`) before the
  // batch even started, so the state itself would read back stale/empty
  // there. Needed to grab real output paths for `RecentBatch.thumbDataUrls`
  // the moment a batch finishes, not on some later render.
  const outputPathsRef = useRef<string[]>([]);
  const [summary, setSummary] = useState<BatchSummary | null>(null);
  const [startedAt, setStartedAt] = useState(0);
  const [batchName, setBatchName] = useState("");

  const [savedWatermarks, setSavedWatermarks] = useState<SavedWatermark[]>(() => loadSavedWatermarks());
  const [recentBatches, setRecentBatches] = useState<RecentBatch[]>(() => loadRecentBatches());
  // Which `RecentBatch` row (if any) Home can actually reopen — only the
  // one this still-running app process just finished, since its results
  // (`summary`/`outputPaths` below) only ever live in memory, not in the
  // persisted `RecentBatch` record itself. Cleared whenever a new batch
  // starts, so a stale "ready" row doesn't linger once its own data has
  // been overwritten by the next run.
  const [openableBatchId, setOpenableBatchId] = useState<string | null>(null);

  // Persist the watermark config exactly like desktop does (same key —
  // picking up a shared "last used watermark" is a reasonable thing for
  // the two platforms to share if someone ever ran both, and costs nothing
  // since Android never reads desktop-only fields like `outputDir`).
  useEffect(() => {
    const settings: PersistedSettings = {
      watermarkMode, watermark, text, family, bold, italic, textColorHex,
      outputDir: initialSettings.outputDir ?? null,
      placement,
      jpegQuality: DEFAULT_JPEG_QUALITY,
    };
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    } catch {
      // Persistence is a convenience, not required for the app to function.
    }
  }, [watermarkMode, watermark, text, family, bold, italic, textColorHex, placement]);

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
      if (e.type === "Done") {
        outputPathsRef.current = [...outputPathsRef.current, e.output_path];
        setOutputPaths(outputPathsRef.current);
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const textColor = useMemo(() => hexToRgb(textColorHex), [textColorHex]);
  const imageWatermarkPreview = useAndroidImagePreview(watermark);
  const imageWatermarkDims = useNaturalSize(imageWatermarkPreview.url);
  const textWatermarkPreviewUrl = useTextPreview(text, family, bold, italic, textColor);
  const textWatermarkDims = useNaturalSize(textWatermarkPreviewUrl);
  const overlayUrl = watermarkMode === "image" ? imageWatermarkPreview.url : textWatermarkPreviewUrl;
  const overlayDims = watermarkMode === "image" ? imageWatermarkDims : textWatermarkDims;
  const overlayNaturalAspect = overlayDims && overlayDims.width ? overlayDims.height / overlayDims.width : null;
  const hasWatermark = watermarkMode === "image" ? Boolean(watermark) : text.trim().length > 0;
  const watermarkDisplayName = useDisplayName(watermarkMode === "image" ? watermark : null);

  // --- Navigation / actions ---
  const startNewBatch = useCallback(() => {
    setInputs([]);
    setStatuses({});
    outputPathsRef.current = [];
    setOutputPaths([]);
    setSummary(null);
    setPlacementIndex(0);
    push("watermark");
  }, [push]);

  const pickSavedWatermark = useCallback(
    (mark: SavedWatermark) => {
      setWatermarkMode(mark.mode);
      if (mark.mode === "image" && mark.imagePath) setWatermark(mark.imagePath);
      if (mark.mode === "text") {
        setText(mark.text ?? "");
        setFamily(mark.family ?? "Sans");
        setBold(mark.bold ?? false);
        setItalic(mark.italic ?? false);
        setTextColorHex(mark.textColorHex ?? "#ffffff");
      }
      setInputs([]);
      setStatuses({});
      outputPathsRef.current = [];
      setOutputPaths([]);
      setSummary(null);
      setPlacementIndex(0);
      push("select-photos");
    },
    [push],
  );

  const onWatermarkContinue = useCallback(
    (saveAsName: string | null) => {
      if (saveAsName) {
        const mark: SavedWatermark = {
          id: newId(),
          name: saveAsName,
          mode: watermarkMode,
          previewDataUrl: overlayUrl,
          imagePath: watermarkMode === "image" ? watermark ?? undefined : undefined,
          imageWidth: imageWatermarkDims?.width,
          imageHeight: imageWatermarkDims?.height,
          text: watermarkMode === "text" ? text : undefined,
          family: watermarkMode === "text" ? family : undefined,
          bold: watermarkMode === "text" ? bold : undefined,
          italic: watermarkMode === "text" ? italic : undefined,
          textColorHex: watermarkMode === "text" ? textColorHex : undefined,
        };
        saveSavedWatermark(mark);
        setSavedWatermarks(loadSavedWatermarks());
      }
      push("select-photos");
    },
    [push, watermarkMode, watermark, overlayUrl, imageWatermarkDims, text, family, bold, italic, textColorHex],
  );

  const pickInputs = useCallback(async () => {
    const paths = await invoke<string[]>("pick_inputs");
    if (paths.length) {
      setInputs(paths);
      setStatuses({});
      outputPathsRef.current = [];
      setOutputPaths([]);
      setSummary(null);
      setPlacementIndex(0);
    }
  }, []);

  const pickWatermarkImage = useCallback(async () => {
    const path = await invoke<string | null>("pick_watermark");
    if (path) setWatermark(path);
  }, []);

  const runBatch = useCallback(
    async (targets: string[]) => {
      if (!hasWatermark || targets.length === 0) return;
      const watermarkSource: WatermarkSource =
        watermarkMode === "image" ? { Image: watermark as string } : { Text: { text, family, bold, italic, color: textColor } };
      setStatuses((prev) => ({
        ...prev,
        ...Object.fromEntries(targets.map((p) => [p, { status: "queued" as const }])),
      }));
      setStartedAt(Date.now());
      setBatchName(new Date().toLocaleDateString(undefined, { month: "short", day: "numeric" }));
      setSaveState("idle");
      setActionError(null);
      setOpenableBatchId(null);
      push("processing");
      try {
        const result = await invoke<BatchSummary>("run_batch", {
          inputs: targets,
          watermark: watermarkSource,
          outputDir: "",
          placement,
          jpegQuality: DEFAULT_JPEG_QUALITY,
        });
        setSummary(result);
        // Same read_image_preview + fall-back-to-null-then-filter pattern
        // `resultThumbs` below uses for the Batch Complete screen — reused
        // here since Home's "Recent batches" row needs the exact same
        // thing (a few real thumbnails), just computed one screen earlier.
        const thumbDataUrls = (
          await Promise.all(
            outputPathsRef.current
              .slice(0, 3)
              .map((p) => invoke<string>("read_image_preview", { path: p }).catch(() => null)),
          )
        ).filter((u): u is string => Boolean(u));
        const batch: RecentBatch = {
          id: newId(),
          name: `${result.succeeded} photo${result.succeeded === 1 ? "" : "s"}`,
          thumbDataUrls,
          total: result.total,
          succeeded: result.succeeded,
          failed: result.failed,
          dateIso: new Date().toISOString(),
        };
        addRecentBatch(batch);
        setRecentBatches(loadRecentBatches());
        setOpenableBatchId(batch.id);
        // Only auto-advance to the completion screen if the user is still
        // on the processing screen — if they already chose "Run in
        // background" and went back to Home, jumping them into a new
        // screen out of nowhere would be jarring; Home's recent-batches
        // list (just refreshed above) now shows this one as reopenable
        // instead (see `openableBatchId`).
        setStack((st) => (st[st.length - 1] === "processing" ? [...st.slice(0, -1), "complete"] : st));
      } catch {
        setStack((st) => (st[st.length - 1] === "processing" ? st.slice(0, -1) : st));
      }
    },
    [hasWatermark, watermarkMode, watermark, text, family, bold, italic, textColor, placement, push],
  );

  const failedInputs = useMemo(() => inputs.filter((p) => statuses[p]?.status === "failed"), [inputs, statuses]);

  // Only meaningful for the one batch `openableBatchId` actually points
  // at — its results are still sitting in `summary`/`outputPaths` from
  // when `runBatch` just finished, so reopening it is just a screen
  // push, not a re-fetch of anything.
  const openRecentBatch = useCallback(
    (id: string) => {
      if (id === openableBatchId) push("complete");
    },
    [openableBatchId, push],
  );

  const cancelRun = useCallback(() => {
    invoke("cancel_batch");
  }, []);

  // "Save to Photos"/"Share" otherwise give no feedback at all — not even
  // on failure — since they're fire-and-forget native calls with no other
  // UI of their own (unlike Share's system sheet, which *is* its own
  // confirmation once it opens, so only its failures need surfacing here).
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved" | "error">("idle");
  const [actionError, setActionError] = useState<string | null>(null);

  const saveResults = useCallback(async () => {
    setSaveState("saving");
    setActionError(null);
    try {
      await invoke("export_results", { paths: outputPaths });
      setSaveState("saved");
    } catch (e) {
      setSaveState("error");
      setActionError(String(e));
    }
  }, [outputPaths]);

  const shareResults = useCallback(async () => {
    setActionError(null);
    try {
      await invoke("share_results", { paths: outputPaths });
    } catch (e) {
      setActionError(String(e));
    }
  }, [outputPaths]);

  const [resultThumbs, setResultThumbs] = useState<string[]>([]);
  useEffect(() => {
    if (screen !== "complete") return;
    let cancelled = false;
    Promise.all(outputPaths.slice(0, 3).map((p) => invoke<string>("read_image_preview", { path: p }).catch(() => null))).then(
      (urls) => {
        if (!cancelled) setResultThumbs(urls.filter((u): u is string => Boolean(u)));
      },
    );
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [screen]);

  if (screen === "home") {
    return (
      <Home
        savedWatermarks={savedWatermarks}
        recentBatches={recentBatches}
        onNewBatch={startNewBatch}
        onPickSavedWatermark={pickSavedWatermark}
        openableBatchId={openableBatchId}
        onOpenRecentBatch={openRecentBatch}
      />
    );
  }

  if (screen === "watermark") {
    const defaultSaveName =
      watermarkMode === "image" && watermark
        ? (watermarkDisplayName ?? "Watermark").replace(/\.[^.]+$/, "")
        : text.slice(0, 24) || "Watermark";
    return (
      <Watermark
        watermarkMode={watermarkMode}
        setWatermarkMode={setWatermarkMode}
        watermark={watermark}
        watermarkDisplayName={watermarkDisplayName}
        onPickWatermark={pickWatermarkImage}
        imageWatermarkPreviewUrl={imageWatermarkPreview.url}
        imageDims={imageWatermarkDims}
        text={text}
        setText={setText}
        family={family}
        setFamily={setFamily}
        bold={bold}
        setBold={setBold}
        italic={italic}
        setItalic={setItalic}
        textColorHex={textColorHex}
        setTextColorHex={setTextColorHex}
        fontCapabilities={fontCapabilities}
        textWatermarkPreviewUrl={textWatermarkPreviewUrl}
        placement={placement}
        hasWatermark={hasWatermark}
        defaultSaveName={defaultSaveName}
        overlayNaturalAspect={overlayNaturalAspect}
        onContinue={onWatermarkContinue}
        onBack={pop}
      />
    );
  }

  if (screen === "select-photos") {
    return <SelectPhotos inputs={inputs} onPick={pickInputs} onContinue={() => push("placement")} onBack={pop} />;
  }

  if (screen === "placement") {
    return (
      <PlacementScreen
        inputs={inputs}
        currentIndex={placementIndex}
        onIndexChange={setPlacementIndex}
        placement={placement}
        setPlacement={setPlacement}
        overlayUrl={overlayUrl}
        overlayNaturalAspect={overlayNaturalAspect}
        onContinue={() => runBatch(inputs)}
        onBack={pop}
      />
    );
  }

  if (screen === "processing") {
    return (
      <Processing
        inputs={inputs}
        statuses={statuses}
        startedAt={startedAt}
        onCancel={cancelRun}
        onRunInBackground={() => resetTo("home")}
      />
    );
  }

  if (screen === "failed-details") {
    return (
      <FailedDetails
        inputs={inputs}
        statuses={statuses}
        onRetryFailed={() => runBatch(failedInputs)}
        onBack={pop}
      />
    );
  }

  // "complete"
  return (
    <BatchComplete
      summary={summary ?? { total: inputs.length, succeeded: 0, failed: 0, skipped: 0, cancelled: 0 }}
      batchName={batchName}
      resultThumbs={resultThumbs}
      totalResultCount={outputPaths.length}
      onRetryFailed={() => runBatch(failedInputs)}
      onViewFailedDetails={() => push("failed-details")}
      onSave={saveResults}
      onShare={shareResults}
      saveState={saveState}
      actionError={actionError}
      onClose={() => resetTo("home")}
    />
  );
}
