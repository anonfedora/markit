import { useEffect, useState } from "react";
import { TopBar, StepProgress, ScreenBody, BottomBar, PrimaryButton, SegmentedControl, Chip } from "../components/shared";
import { ImageIcon, TextIcon } from "../components/icons";
import { SampleScene } from "../components/SampleScene";
import { WatermarkOverlay } from "../components/WatermarkOverlay";
import { useBoxSize } from "../useBoxSize";
import { FONT_OPTIONS, type FontFamily, type FontCapability, type Placement } from "../../App";

type Props = {
  watermarkMode: "image" | "text";
  setWatermarkMode: (m: "image" | "text") => void;
  watermark: string | null;
  watermarkDisplayName: string | null;
  onPickWatermark: () => void;
  imageWatermarkPreviewUrl: string | null;
  imageDims: { width: number; height: number } | null;
  text: string;
  setText: (t: string) => void;
  family: FontFamily;
  setFamily: (f: FontFamily) => void;
  bold: boolean;
  setBold: (b: boolean) => void;
  italic: boolean;
  setItalic: (b: boolean) => void;
  textColorHex: string;
  setTextColorHex: (hex: string) => void;
  fontCapabilities: Record<FontFamily, { bold: boolean; italic: boolean }>;
  textWatermarkPreviewUrl: string | null;
  placement: Placement;
  hasWatermark: boolean;
  defaultSaveName: string;
  overlayNaturalAspect: number | null;
  onContinue: (saveAs: string | null) => void;
  onBack: () => void;
};

const SWATCHES = ["#ffffff", "#211d3d", "#a97e2f"];

// FONT_OPTIONS labels are "Sans (Roboto)", "Sans (Libre Franklin)", "Sans
// (Raleway)", etc. — three of the six share "Sans" as their first word, so
// a chip needs the parenthesized font name instead to stay distinct.
function chipLabel(label: string) {
  const match = label.match(/\(([^)]+)\)/);
  return match ? match[1] : label;
}

export function Watermark(props: Props) {
  const {
    watermarkMode, setWatermarkMode, watermark, watermarkDisplayName, onPickWatermark, imageWatermarkPreviewUrl, imageDims,
    text, setText, family, setFamily, bold, setBold, italic, setItalic, textColorHex, setTextColorHex,
    fontCapabilities, textWatermarkPreviewUrl, placement, hasWatermark, defaultSaveName, overlayNaturalAspect,
    onContinue, onBack,
  } = props;

  const [saveAs, setSaveAs] = useState(true);
  const [saveName, setSaveName] = useState(defaultSaveName);
  useEffect(() => setSaveName(defaultSaveName), [defaultSaveName]);

  const currentFontCapability: FontCapability | undefined = fontCapabilities[family]
    ? { family, ...fontCapabilities[family] }
    : undefined;

  const overlayUrl = watermarkMode === "image" ? imageWatermarkPreviewUrl : textWatermarkPreviewUrl;
  const [sceneRef, sceneSize] = useBoxSize<HTMLDivElement>();

  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <TopBar title="Watermark" onBack={onBack} stepLabel="1 of 3" />
      <StepProgress fraction={1 / 3} />
      <ScreenBody>
        <div ref={sceneRef} style={{ position: "relative", overflow: "hidden", borderRadius: "var(--radius-preview)" }}>
          <SampleScene height="var(--size-watermark-preview-h)" />
          <WatermarkOverlay
            box={{ left: 0, top: 0, width: sceneSize.width, height: sceneSize.height }}
            placement={placement}
            overlayUrl={overlayUrl}
            overlayNaturalAspect={overlayNaturalAspect}
          />
        </div>

        <SegmentedControl
          value={watermarkMode}
          onChange={setWatermarkMode}
          options={[
            { value: "image", label: "Image", icon: <ImageIcon width={18} height={18} /> },
            { value: "text", label: "Text", icon: <TextIcon width={18} height={18} /> },
          ]}
        />

        {watermarkMode === "image" ? (
          <div className="card" style={{ display: "flex", alignItems: "center", gap: "var(--space-inline-gap)" }}>
            {watermark ? (
              <>
                {imageWatermarkPreviewUrl && (
                  <img
                    src={imageWatermarkPreviewUrl}
                    alt=""
                    style={{
                      width: "var(--size-file-thumb)",
                      height: "var(--size-file-thumb)",
                      borderRadius: "var(--radius-thumb)",
                      objectFit: "contain",
                      background: "var(--tint2)",
                    }}
                  />
                )}
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="type-file-name" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {watermarkDisplayName ?? "…"}
                  </div>
                  <div className="type-meta">
                    {imageDims ? `${imageDims.width} × ${imageDims.height} · ` : ""}transparent
                  </div>
                </div>
                <button onClick={onPickWatermark} className="type-button-small" style={{ background: "none", border: "none", color: "var(--accent)" }}>
                  Replace
                </button>
              </>
            ) : (
              <button onClick={onPickWatermark} className="btn btn-outline type-button" style={{ height: "var(--size-button-small)" }}>
                Choose a PNG
              </button>
            )}
          </div>
        ) : (
          <>
            <div className="input" style={{ height: "auto", minHeight: "var(--size-input)", display: "flex", alignItems: "center" }}>
              <input
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="© Your name 2027"
                className="type-input"
                style={{ border: "none", background: "none", width: "100%", outline: "none", color: "var(--text)" }}
              />
            </div>
            <div style={{ display: "flex", gap: "var(--space-inline-gap)", overflowX: "auto" }}>
              {FONT_OPTIONS.map((f) => (
                <Chip key={f.value} label={chipLabel(f.label)} selected={family === f.value} onClick={() => setFamily(f.value)} />
              ))}
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: "var(--space-inline-gap)" }}>
              <button
                onClick={() => setBold(!bold)}
                disabled={currentFontCapability ? !currentFontCapability.bold : false}
                aria-pressed={bold}
                className="type-button"
                style={{
                  width: "var(--size-style-toggle)",
                  height: "var(--size-style-toggle)",
                  borderRadius: "var(--radius-chip)",
                  border: "1px solid var(--outline)",
                  background: bold ? "var(--accent)" : "transparent",
                  color: bold ? "var(--on-accent)" : "var(--text)",
                  fontWeight: 700,
                }}
              >
                B
              </button>
              <button
                onClick={() => setItalic(!italic)}
                disabled={currentFontCapability ? !currentFontCapability.italic : false}
                aria-pressed={italic}
                className="type-button"
                style={{
                  width: "var(--size-style-toggle)",
                  height: "var(--size-style-toggle)",
                  borderRadius: "var(--radius-chip)",
                  border: "1px solid var(--outline)",
                  background: italic ? "var(--accent)" : "transparent",
                  color: italic ? "var(--on-accent)" : "var(--text)",
                  fontStyle: "italic",
                }}
              >
                I
              </button>
              <div style={{ flex: 1 }} />
              {SWATCHES.map((hex) => (
                <button
                  key={hex}
                  aria-label={`Colour ${hex}`}
                  aria-pressed={textColorHex === hex}
                  onClick={() => setTextColorHex(hex)}
                  style={{
                    width: "var(--size-color-swatch)",
                    height: "var(--size-color-swatch)",
                    borderRadius: "999px",
                    background: hex,
                    border: textColorHex === hex ? "2px solid var(--accent)" : "1px solid var(--outline)",
                  }}
                />
              ))}
            </div>
          </>
        )}

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <span className="type-body">Save as &ldquo;{saveName || "watermark"}&rdquo;</span>
          <button
            role="switch"
            aria-checked={saveAs}
            onClick={() => setSaveAs(!saveAs)}
            style={{
              width: "var(--size-switch-w)",
              height: "var(--size-switch-h)",
              borderRadius: "999px",
              border: "none",
              background: saveAs ? "var(--accent)" : "var(--outline)",
              position: "relative",
              flexShrink: 0,
            }}
          >
            <span
              style={{
                position: "absolute",
                top: 2,
                left: saveAs ? "calc(100% - 18px)" : 2,
                width: 16,
                height: 16,
                borderRadius: "999px",
                background: saveAs ? "var(--on-accent)" : "var(--surface)",
                transition: "left 0.15s ease",
              }}
            />
          </button>
        </div>
      </ScreenBody>
      <BottomBar>
        <PrimaryButton disabled={!hasWatermark} onClick={() => onContinue(saveAs ? saveName : null)}>
          Continue
        </PrimaryButton>
      </BottomBar>
    </div>
  );
}
