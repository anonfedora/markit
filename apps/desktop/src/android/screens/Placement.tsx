import { useCallback, useRef } from "react";
import {
  TopBar, StepProgress, ScreenBody, BottomBar, PrimaryButton, LabeledSlider,
} from "../components/shared";
import { PositionGrid } from "../components/PositionGrid";
import { WatermarkOverlay } from "../components/WatermarkOverlay";
import { useBoxSize } from "../useBoxSize";
import { useAndroidImagePreview } from "../useImagePreview";
import { useDisplayName } from "../useDisplayName";
import { useNaturalSize, containedRect, clamp, type Placement as PlacementT } from "../../App";

export function PlacementScreen({
  inputs,
  currentIndex,
  onIndexChange,
  placement,
  setPlacement,
  overlayUrl,
  overlayNaturalAspect,
  onContinue,
  onBack,
}: {
  inputs: string[];
  currentIndex: number;
  onIndexChange: (i: number) => void;
  placement: PlacementT;
  setPlacement: (updater: (p: PlacementT) => PlacementT) => void;
  overlayUrl: string | null;
  overlayNaturalAspect: number | null;
  onContinue: () => void;
  onBack: () => void;
}) {
  const path = inputs[currentIndex] ?? null;
  const { url } = useAndroidImagePreview(path);
  const natural = useNaturalSize(url);
  const displayName = useDisplayName(path);
  const [boxRef, boxSize] = useBoxSize<HTMLDivElement>();
  const content = containedRect(boxSize, natural);
  const draggingRef = useRef(false);

  const moveTo = useCallback(
    (clientX: number, clientY: number, rect: DOMRect) => {
      if (!content.width || !content.height) return;
      const x = clamp((clientX - rect.left - content.left) / content.width, 0, 1);
      const y = clamp((clientY - rect.top - content.top) / content.height, 0, 1);
      setPlacement((p) => ({ ...p, x, y }));
    },
    [content, setPlacement],
  );

  const onPointerDown = useCallback(
    (e: React.PointerEvent) => {
      e.preventDefault();
      const boxEl = boxRef.current;
      if (!boxEl) return;
      const rect = boxEl.getBoundingClientRect();
      draggingRef.current = true;
      moveTo(e.clientX, e.clientY, rect);
      const onMove = (ev: PointerEvent) => draggingRef.current && moveTo(ev.clientX, ev.clientY, rect);
      const onUp = () => {
        draggingRef.current = false;
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    },
    [moveTo, boxRef],
  );

  const onSwipe = useCallback(
    (dir: -1 | 1) => {
      const next = clamp(currentIndex + dir, 0, inputs.length - 1);
      onIndexChange(next);
    },
    [currentIndex, inputs.length, onIndexChange],
  );

  return (
    <div className="markit-android" style={{ display: "flex", flexDirection: "column", height: "100%" }}>
      <TopBar title="Placement" onBack={onBack} stepLabel="3 of 3" />
      <StepProgress fraction={3 / 3} />
      <ScreenBody>
        <div
          ref={boxRef}
          style={{
            position: "relative",
            height: "var(--size-placement-preview-h)",
            borderRadius: "var(--radius-preview)",
            overflow: "hidden",
            background: "var(--tint2)",
            touchAction: "none",
          }}
          onTouchStart={(e) => {
            (e.currentTarget as HTMLElement).dataset.touchStartX = String(e.touches[0].clientX);
          }}
          onTouchEnd={(e) => {
            const startX = Number((e.currentTarget as HTMLElement).dataset.touchStartX ?? 0);
            const dx = (e.changedTouches[0]?.clientX ?? startX) - startX;
            if (Math.abs(dx) > 48) onSwipe(dx < 0 ? 1 : -1);
          }}
        >
          {url && (
            <img
              src={url}
              alt=""
              draggable={false}
              style={{
                position: "absolute",
                left: content.left,
                top: content.top,
                width: content.width,
                height: content.height,
                objectFit: "fill",
              }}
            />
          )}
          <WatermarkOverlay
            box={content}
            placement={placement}
            overlayUrl={overlayUrl}
            overlayNaturalAspect={overlayNaturalAspect}
            onPointerDown={onPointerDown}
          />
        </div>

        {inputs.length > 1 && (
          <div style={{ display: "flex", alignItems: "center", justifyContent: "center", gap: 6 }}>
            {inputs.map((_, i) => (
              <span
                key={i}
                style={{
                  width: i === currentIndex ? 14 : 6,
                  height: 6,
                  borderRadius: 3,
                  background: i === currentIndex ? "var(--accent)" : "var(--divider)",
                  transition: "width 0.15s ease",
                }}
              />
            ))}
            <span className="type-meta" style={{ marginLeft: 6 }}>
              {currentIndex + 1} of {inputs.length}
            </span>
          </div>
        )}
        {displayName && (
          <p className="type-meta" style={{ textAlign: "center", margin: 0 }}>
            {displayName}
          </p>
        )}

        <div style={{ display: "flex", gap: "var(--space-block-gap)" }}>
          <div>
            <span className="type-label">Position</span>
            <div style={{ marginTop: 6 }}>
              <PositionGrid x={placement.x} y={placement.y} onChange={({ x, y }) => setPlacement((p) => ({ ...p, x, y }))} />
            </div>
          </div>
          <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: "var(--space-block-gap)" }}>
            <LabeledSlider
              label="Size"
              valueLabel={`${Math.round(placement.scale * 100)}%`}
              min={0.1}
              max={0.4}
              step={0.01}
              value={placement.scale}
              onChange={(v) => setPlacement((p) => ({ ...p, scale: v }))}
            />
            <LabeledSlider
              label="Opacity"
              valueLabel={`${Math.round(placement.opacity * 100)}%`}
              min={0.2}
              max={1}
              step={0.01}
              value={placement.opacity}
              onChange={(v) => setPlacement((p) => ({ ...p, opacity: v }))}
            />
          </div>
        </div>
      </ScreenBody>
      <BottomBar>
        <PrimaryButton onClick={onContinue}>Watermark {inputs.length} photo{inputs.length === 1 ? "" : "s"}</PrimaryButton>
      </BottomBar>
    </div>
  );
}
