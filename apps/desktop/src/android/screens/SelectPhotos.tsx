import { TopBar, StepProgress, ScreenBody, BottomBar, PrimaryButton, OutlineButton } from "../components/shared";
import { fileName } from "../../App";
import { useAndroidImagePreview } from "../useImagePreview";

// `content://` URIs from the system picker rarely carry a real extension
// (the display name is usually just a numeric id) — only show the badge
// when the name actually ends in a recognized image extension, rather
// than showing that numeric id as if it meant something.
const KNOWN_IMAGE_EXTS = new Set(["png", "jpg", "jpeg", "bmp", "tiff", "tif", "webp", "gif", "heic", "heif"]);

function extBadge(path: string): string | null {
  const ext = (fileName(path).split(".").pop() ?? "").toLowerCase();
  return KNOWN_IMAGE_EXTS.has(ext) ? ext.toUpperCase() : null;
}

function Thumb({ path }: { path: string }) {
  const { url } = useAndroidImagePreview(path);
  const badge = extBadge(path);
  return (
    <div style={{ position: "relative", aspectRatio: "1", borderRadius: "var(--radius-tile)", overflow: "hidden", background: "var(--tint2)" }}>
      {url && <img src={url} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} />}
      {badge && (
        <span
          className="type-photo-badge"
          style={{
            position: "absolute",
            left: 4,
            bottom: 4,
            padding: "1px 5px",
            borderRadius: 4,
            background: "var(--badge-on-photo-bg)",
            color: "var(--badge-on-photo-fg)",
          }}
        >
          {badge}
        </span>
      )}
    </div>
  );
}

export function SelectPhotos({
  inputs,
  onPick,
  onContinue,
  onBack,
}: {
  inputs: string[];
  onPick: () => void;
  onContinue: () => void;
  onBack: () => void;
}) {
  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <TopBar title="Select files" onBack={onBack} stepLabel="2 of 3" />
      <StepProgress fraction={2 / 3} />
      <ScreenBody>
        {inputs.length === 0 ? (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 12, padding: "40px 0" }}>
            <p className="type-body" style={{ color: "var(--muted)", textAlign: "center" }}>
              Choose the photos or videos you want to watermark.
            </p>
            <PrimaryButton onClick={onPick}>Choose files</PrimaryButton>
          </div>
        ) : (
          <>
            <div style={{ display: "flex", justifyContent: "flex-end" }}>
              <button onClick={onPick} className="type-button-small" style={{ background: "none", border: "none", color: "var(--accent)" }}>
                Change selection
              </button>
            </div>
            <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: "var(--space-grid-gap)" }}>
              {inputs.map((path) => (
                <Thumb key={path} path={path} />
              ))}
            </div>
          </>
        )}
      </ScreenBody>
      <BottomBar>
        {inputs.length === 0 ? (
          <OutlineButton disabled>Continue</OutlineButton>
        ) : (
          <PrimaryButton onClick={onContinue}>Continue with {inputs.length}</PrimaryButton>
        )}
      </BottomBar>
    </div>
  );
}
