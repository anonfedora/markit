import { CheckIcon, WarningIcon, DownloadIcon, ShareIcon, CloseIcon } from "../components/icons";
import { PrimaryButton, OutlineButton } from "../components/shared";
import type { BatchSummary } from "../../App";

export function BatchComplete({
  summary,
  batchName,
  resultThumbs,
  totalResultCount,
  onRetryFailed,
  onViewFailedDetails,
  onSave,
  onShare,
  saveState,
  actionError,
  onClose,
}: {
  summary: BatchSummary;
  batchName: string;
  resultThumbs: string[];
  totalResultCount: number;
  onRetryFailed: () => void;
  onViewFailedDetails: () => void;
  onSave: () => void;
  onShare: () => void;
  saveState: "idle" | "saving" | "saved" | "error";
  actionError: string | null;
  onClose: () => void;
}) {
  const extra = totalResultCount - resultThumbs.length;

  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <div
        style={{
          height: "calc(var(--size-top-bar) + env(safe-area-inset-top))",
          boxSizing: "border-box",
          display: "flex",
          alignItems: "center",
          gap: 8,
          padding: "env(safe-area-inset-top) var(--space-screen-padding) 0",
          flexShrink: 0,
        }}
      >
        <button
          onClick={onClose}
          aria-label="Close"
          style={{ background: "none", border: "none", color: "var(--text)", minWidth: 48, minHeight: 48 }}
        >
          <CloseIcon />
        </button>
        <span className="type-top-bar-title">Batch complete</span>
      </div>

      <div
        style={{
          flex: 1,
          minHeight: 0,
          overflowY: "auto",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: "var(--space-block-gap)",
          padding: "var(--space-block-gap) var(--space-screen-padding)",
          textAlign: "center",
        }}
      >
        <div
          style={{
            width: "var(--size-success-badge)",
            height: "var(--size-success-badge)",
            borderRadius: "999px",
            background: "var(--success-bg)",
            color: "var(--success-fg)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <CheckIcon width={28} height={28} />
        </div>
        <h1 className="type-display" style={{ margin: 0 }}>
          {summary.succeeded} file{summary.succeeded === 1 ? "" : "s"} ready
        </h1>
        <p className="type-body" style={{ margin: 0, color: "var(--text2)" }}>
          {batchName}
          {summary.failed > 0 ? ` · ${summary.failed} need attention` : ""}
        </p>

        {resultThumbs.length > 0 && (
          <div style={{ display: "flex", gap: "var(--space-strip-gap)" }}>
            {resultThumbs.map((url, i) => (
              <img
                key={i}
                src={url}
                alt=""
                style={{ width: 56, height: 56, borderRadius: "var(--radius-tile)", objectFit: "cover" }}
              />
            ))}
            {extra > 0 && (
              <div
                className="type-list-title"
                style={{
                  width: 56,
                  height: 56,
                  borderRadius: "var(--radius-tile)",
                  background: "var(--tint2)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                }}
              >
                +{extra}
              </div>
            )}
          </div>
        )}

        {summary.failed > 0 && (
          <div
            className="card"
            style={{
              width: "100%",
              background: "var(--error-bg)",
              borderColor: "transparent",
              display: "flex",
              flexDirection: "column",
              gap: 6,
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: "var(--space-inline-gap)" }}>
              <WarningIcon width={18} height={18} style={{ color: "var(--error-fg)", flexShrink: 0 }} />
              <span className="type-body" style={{ color: "var(--error-fg)", flex: 1, textAlign: "left" }}>
                {summary.failed} couldn&rsquo;t be read
              </span>
              <button onClick={onRetryFailed} className="type-button-small" style={{ background: "none", border: "none", color: "var(--error-fg)", textDecoration: "underline" }}>
                Retry
              </button>
            </div>
            <button
              onClick={onViewFailedDetails}
              className="type-button-small"
              style={{ background: "none", border: "none", color: "var(--error-fg)", textDecoration: "underline", alignSelf: "flex-start" }}
            >
              View details
            </button>
          </div>
        )}

        <p className="type-meta" style={{ margin: 0 }}>
          Kept privately in Markit until you save or share.
        </p>
      </div>

      <div
        style={{
          flexShrink: 0,
          display: "flex",
          flexDirection: "column",
          gap: 8,
          padding: "12px var(--space-screen-padding) calc(12px + env(safe-area-inset-bottom))",
        }}
      >
        {saveState === "saved" && (
          <p className="type-body" style={{ margin: 0, color: "var(--success-fg)", textAlign: "center" }}>
            Saved to Photos.
          </p>
        )}
        {(saveState === "error" || actionError) && (
          <p className="type-body" style={{ margin: 0, color: "var(--error-fg)", textAlign: "center" }}>
            {actionError ?? "Something went wrong — try again."}
          </p>
        )}
        <PrimaryButton onClick={onSave} disabled={saveState === "saving"}>
          <DownloadIcon width={18} height={18} />
          {saveState === "saving" ? "Saving…" : saveState === "saved" ? "Saved" : "Save to Photos"}
        </PrimaryButton>
        <OutlineButton onClick={onShare}>
          <ShareIcon width={18} height={18} /> Share…
        </OutlineButton>
      </div>
    </div>
  );
}
