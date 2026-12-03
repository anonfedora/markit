import { ImageIcon, TextIcon } from "../components/icons";
import { Card, ListRow, StatusPill } from "../components/shared";
import { FONT_OPTIONS, type FontFamily } from "../../App";
import type { RecentBatch, SavedWatermark } from "../store";

function fontLabel(family: FontFamily) {
  const label = FONT_OPTIONS.find((f) => f.value === family)?.label ?? family;
  const match = label.match(/\(([^)]+)\)/);
  return match ? match[1] : label;
}

function StackedThumbs({ urls }: { urls: string[] }) {
  return (
    <div style={{ display: "flex" }}>
      {urls.slice(0, 3).map((url, i) => (
        <img
          key={i}
          src={url}
          alt=""
          style={{
            width: "var(--size-stacked-thumb)",
            height: "var(--size-stacked-thumb)",
            borderRadius: "var(--radius-thumb)",
            objectFit: "cover",
            border: "2px solid var(--bg)",
            marginLeft: i === 0 ? 0 : -10,
          }}
        />
      ))}
    </div>
  );
}

export function Home({
  savedWatermarks,
  recentBatches,
  onNewBatch,
  onPickSavedWatermark,
  openableBatchId,
  onOpenRecentBatch,
}: {
  savedWatermarks: SavedWatermark[];
  recentBatches: RecentBatch[];
  onNewBatch: () => void;
  onPickSavedWatermark: (mark: SavedWatermark) => void;
  openableBatchId: string | null;
  onOpenRecentBatch: (id: string) => void;
}) {
  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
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
        <span className="type-wordmark" style={{ flex: 1 }}>
          markit
        </span>
        {/* No settings screen exists yet for v1 — a gear icon with nowhere
            to go was confusing in testing, so it's removed rather than
            left as a dead button until there's real settings content. */}
      </div>

      <div
        style={{
          flex: 1,
          minHeight: 0,
          overflowY: "auto",
          display: "flex",
          flexDirection: "column",
          gap: "var(--space-block-gap)",
          padding: "0 var(--space-screen-padding) var(--space-block-gap)",
        }}
      >
        <div
          style={{
            position: "relative",
            background: "var(--accent)",
            color: "var(--on-accent)",
            borderRadius: "var(--radius-hero)",
            padding: 20,
            overflow: "hidden",
          }}
        >
          <div
            aria-hidden="true"
            style={{
              position: "absolute",
              top: -20,
              right: -20,
              width: 72,
              height: 72,
              borderRadius: "999px",
              background: "var(--seal-gradient)",
            }}
          />
          <h1 className="type-hero-title" style={{ margin: 0, maxWidth: "70%" }}>
            Watermark a batch
          </h1>
          <p className="type-body" style={{ color: "var(--on-accent-muted)", margin: "4px 0 16px", maxWidth: "70%" }}>
            Up to 100 files at once, all on your phone.
          </p>
          <button
            onClick={onNewBatch}
            className="type-button"
            style={{
              height: "var(--size-hero-button)",
              padding: "0 18px",
              borderRadius: "var(--radius-pill)",
              border: "none",
              background: "var(--on-accent)",
              color: "var(--accent)",
            }}
          >
            + New batch
          </button>
        </div>

        {savedWatermarks.length > 0 && (
          <section>
            <h2 className="type-label" style={{ margin: "0 0 8px" }}>
              Saved watermarks
            </h2>
            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "var(--space-inline-gap)" }}>
              {savedWatermarks.map((mark) => (
                <Card key={mark.id} onClick={() => onPickSavedWatermark(mark)}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    {mark.previewDataUrl ? (
                      <img
                        src={mark.previewDataUrl}
                        alt=""
                        style={{
                          width: "var(--size-saved-mark-thumb)",
                          height: "var(--size-saved-mark-thumb)",
                          borderRadius: "var(--radius-thumb)",
                          objectFit: "contain",
                          background: "var(--tint2)",
                        }}
                      />
                    ) : (
                      <div
                        style={{
                          width: "var(--size-saved-mark-thumb)",
                          height: "var(--size-saved-mark-thumb)",
                          borderRadius: "var(--radius-thumb)",
                          background: "var(--tint2)",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                          color: "var(--muted)",
                        }}
                      >
                        {mark.mode === "image" ? <ImageIcon width={16} height={16} /> : <TextIcon width={16} height={16} />}
                      </div>
                    )}
                    <div style={{ minWidth: 0 }}>
                      <div className="type-list-title" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {mark.name}
                      </div>
                      <div className="type-meta">
                        {mark.mode === "image" ? "Image" : `Text · ${fontLabel(mark.family ?? "Sans")}`}
                      </div>
                    </div>
                  </div>
                </Card>
              ))}
            </div>
          </section>
        )}

        {recentBatches.length > 0 && (
          <section>
            <h2 className="type-label" style={{ margin: "0 0 8px" }}>
              Recent batches
            </h2>
            <div className="card" style={{ padding: 0 }}>
              {recentBatches.slice(0, 3).map((batch, i) => {
                const openable = batch.id === openableBatchId;
                const row = (
                  <ListRow
                    thumb={<StackedThumbs urls={batch.thumbDataUrls} />}
                    title={batch.name}
                    meta={`${batch.total} file${batch.total === 1 ? "" : "s"} · ${new Date(batch.dateIso).toLocaleDateString(undefined, { weekday: "short" })}`}
                    trailing={
                      batch.failed > 0 ? (
                        <StatusPill variant="failed" label={`${batch.failed} failed`} />
                      ) : (
                        <StatusPill variant="success" label={openable ? "Ready" : "Saved"} />
                      )
                    }
                  />
                );
                return (
                  <div key={batch.id}>
                    {i > 0 && <hr className="divider-line" />}
                    {openable ? (
                      <button
                        onClick={() => onOpenRecentBatch(batch.id)}
                        style={{ display: "block", width: "100%", background: "none", border: "none", padding: 0, textAlign: "left" }}
                      >
                        {row}
                      </button>
                    ) : (
                      row
                    )}
                  </div>
                );
              })}
            </div>
          </section>
        )}
      </div>
    </div>
  );
}
