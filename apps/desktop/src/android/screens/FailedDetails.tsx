import { TopBar, ScreenBody, BottomBar, PrimaryButton } from "../components/shared";
import { fileName, type FileStatus } from "../../App";

export function FailedDetails({
  inputs,
  statuses,
  onRetryFailed,
  onBack,
}: {
  inputs: string[];
  statuses: Record<string, FileStatus>;
  onRetryFailed: () => void;
  onBack: () => void;
}) {
  const failed = inputs
    .map((path) => ({ path, status: statuses[path] }))
    .filter((f): f is { path: string; status: FileStatus & { status: "failed" | "skipped" } } =>
      f.status?.status === "failed" || f.status?.status === "skipped",
    );
  // Only genuine failures are worth retrying — a "skipped" file (an
  // unsupported format, say) will be skipped again for the same reason,
  // so it's shown here for visibility but left out of the retry count.
  const retryableCount = failed.filter((f) => f.status.status === "failed").length;

  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <TopBar title="Failed photos" onBack={onBack} />
      <ScreenBody>
        <p className="type-meta" style={{ margin: 0 }}>
          {failed.length} photo{failed.length === 1 ? "" : "s"} couldn&rsquo;t be watermarked. The reason
          from each one is below — retrying runs just these again.
        </p>
        <div className="card" style={{ width: "100%", padding: 0 }}>
          {failed.map(({ path, status }, i) => (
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
                <span className="type-file-name" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {fileName(path)}
                </span>
                <span
                  className="type-meta"
                  style={{ color: status.status === "failed" ? "var(--error-fg)" : "var(--text2)" }}
                >
                  {status.detail}
                </span>
              </div>
            </div>
          ))}
        </div>
      </ScreenBody>
      <BottomBar>
        <PrimaryButton onClick={onRetryFailed} disabled={retryableCount === 0}>
          Retry {retryableCount} photo{retryableCount === 1 ? "" : "s"}
        </PrimaryButton>
      </BottomBar>
    </div>
  );
}
