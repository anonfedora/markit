import { useEffect, useState } from "react";
import { OutlineButton, StatusPill, ConfirmDialog } from "../components/shared";
import { fileName, type FileStatus } from "../../App";

const RING_SIZE = 132;
const STROKE = 10;
const RADIUS = (RING_SIZE - STROKE) / 2;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

function ProgressRing({ fraction }: { fraction: number }) {
  return (
    <svg width={RING_SIZE} height={RING_SIZE} style={{ transform: "rotate(-90deg)" }}>
      <circle cx={RING_SIZE / 2} cy={RING_SIZE / 2} r={RADIUS} stroke="var(--divider)" strokeWidth={STROKE} fill="none" />
      <circle
        cx={RING_SIZE / 2}
        cy={RING_SIZE / 2}
        r={RADIUS}
        stroke="var(--accent)"
        strokeWidth={STROKE}
        fill="none"
        strokeLinecap="round"
        strokeDasharray={CIRCUMFERENCE}
        strokeDashoffset={CIRCUMFERENCE * (1 - fraction)}
        style={{ transition: "stroke-dashoffset 0.2s ease" }}
      />
    </svg>
  );
}

function formatEta(seconds: number) {
  if (!Number.isFinite(seconds) || seconds <= 0) return null;
  if (seconds < 60) return `About ${Math.ceil(seconds)} seconds left.`;
  return `About ${Math.ceil(seconds / 60)} minute${seconds >= 120 ? "s" : ""} left.`;
}

function statusPillFor(status: FileStatus | undefined) {
  if (!status) return <StatusPill variant="queued" label="Queued" />;
  switch (status.status) {
    case "queued":
      return <StatusPill variant="queued" label="Queued" />;
    case "processing":
      return (
        <StatusPill
          variant="running"
          label={status.fraction !== undefined ? `${Math.round(status.fraction * 100)}%` : "Running"}
        />
      );
    case "done":
      return <StatusPill variant="success" label="Done" />;
    case "failed":
      return <StatusPill variant="failed" label="Failed" />;
    case "skipped":
      return <StatusPill variant="queued" label="Skipped" />;
    case "cancelled":
      return <StatusPill variant="queued" label="Cancelled" />;
  }
}

export function Processing({
  inputs,
  statuses,
  startedAt,
  onCancel,
  onRunInBackground,
}: {
  inputs: string[];
  statuses: Record<string, FileStatus>;
  startedAt: number;
  onCancel: () => void;
  onRunInBackground: () => void;
}) {
  const [confirmingCancel, setConfirmingCancel] = useState(false);
  const [, forceTick] = useState(0);

  // Re-render once a second so the ETA stays roughly live without a new
  // backend progress channel — all inputs here (`statuses`, `startedAt`)
  // are already real.
  useEffect(() => {
    const id = setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, []);

  const done = inputs.filter((p) => {
    const s = statuses[p]?.status;
    return s === "done" || s === "failed" || s === "skipped" || s === "cancelled";
  }).length;
  const total = inputs.length;
  const elapsedSeconds = (Date.now() - startedAt) / 1000;
  const etaText =
    done > 0 && done < total
      ? formatEta((elapsedSeconds / done) * (total - done))
      : null;

  const ordered = [...inputs].sort((a, b) => {
    const rank = (p: string) => {
      const s = statuses[p]?.status;
      if (s === "processing") return 0;
      if (s === "done" || s === "failed" || s === "skipped" || s === "cancelled") return 1;
      return 2;
    };
    return rank(a) - rank(b);
  });

  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%", position: "relative" }}>
      <div
        style={{
          height: "calc(var(--size-top-bar) + env(safe-area-inset-top))",
          boxSizing: "border-box",
          display: "flex",
          alignItems: "center",
          padding: "env(safe-area-inset-top) var(--space-screen-padding) 0",
          flexShrink: 0,
        }}
      >
        <span className="type-top-bar-title" style={{ flex: 1 }}>
          Processing
        </span>
        <button
          onClick={() => setConfirmingCancel(true)}
          className="type-button-small"
          style={{ background: "none", border: "none", color: "var(--accent)", minHeight: 48 }}
        >
          Cancel
        </button>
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
        }}
      >
        <div style={{ position: "relative", width: RING_SIZE, height: RING_SIZE }}>
          <ProgressRing fraction={total > 0 ? done / total : 0} />
          <div
            style={{
              position: "absolute",
              inset: 0,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <span className="type-progress-count">
              {done}/{total}
            </span>
          </div>
        </div>
        <div style={{ textAlign: "center" }}>
          {etaText && <p className="type-body" style={{ margin: 0 }}>{etaText}</p>}
          <p className="type-meta" style={{ margin: "4px 0 0" }}>
            Safe to leave — progress shows in your notifications.
          </p>
        </div>

        <div className="card" style={{ width: "100%", padding: 0 }}>
          {ordered.map((path, i) => {
            const status = statuses[path];
            const detail = status?.status === "failed" || status?.status === "skipped" ? status.detail : undefined;
            return (
              <div key={path}>
                {i > 0 && <hr className="divider-line" />}
                <div
                  style={{
                    display: "flex",
                    flexDirection: "column",
                    gap: 2,
                    padding: "var(--space-row-padding-v) var(--space-row-padding-h)",
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "var(--space-inline-gap)" }}>
                    <span className="type-file-name" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {fileName(path)}
                    </span>
                    {statusPillFor(status)}
                  </div>
                  {detail && (
                    <span
                      title={detail}
                      className="type-meta"
                      style={{
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                        color: status?.status === "failed" ? "var(--error-fg)" : "var(--text2)",
                      }}
                    >
                      {detail}
                    </span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      <div style={{ flexShrink: 0, padding: "12px var(--space-screen-padding) calc(12px + env(safe-area-inset-bottom))" }}>
        <OutlineButton onClick={onRunInBackground}>Run in background</OutlineButton>
      </div>

      {confirmingCancel && (
        <ConfirmDialog
          title="Cancel this batch?"
          body="Photos already finished will keep their watermark. The rest will be skipped."
          confirmLabel="Cancel batch"
          onConfirm={() => {
            setConfirmingCancel(false);
            onCancel();
          }}
          onDismiss={() => setConfirmingCancel(false)}
        />
      )}
    </div>
  );
}
