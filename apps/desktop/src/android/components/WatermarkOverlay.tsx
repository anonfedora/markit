import { clamp, type Placement } from "../../App";

// Renders the watermark image/text over a content rect at `placement`'s
// percentage position, clamped to stay fully inside `box` — mirroring
// `markit_core::composite()`'s own clamping exactly (center position,
// then nudge the top-left corner back inside [0, box - target]) so the
// preview never shows the watermark overflowing outside the photo when
// the real compositor would have kept it fully on-canvas. Without this,
// a corner position (x/y near 0 or 1) combined with a non-trivial size
// visually "spills" off the edge in the preview even though the actual
// watermarked output is always fully contained.
export function WatermarkOverlay({
  box,
  placement,
  overlayUrl,
  overlayNaturalAspect,
  onPointerDown,
}: {
  box: { left: number; top: number; width: number; height: number };
  placement: Placement;
  overlayUrl: string | null;
  /** height / width of the overlay's natural size, if known. */
  overlayNaturalAspect?: number | null;
  onPointerDown?: (e: React.PointerEvent) => void;
}) {
  if (!overlayUrl || !box.width || !box.height) return null;

  const targetW = placement.scale * box.width;
  const targetH = targetW * (overlayNaturalAspect ?? 1);
  const centerX = box.left + placement.x * box.width;
  const centerY = box.top + placement.y * box.height;
  const left = clamp(centerX - targetW / 2, box.left, Math.max(box.left, box.left + box.width - targetW));
  const top = clamp(centerY - targetH / 2, box.top, Math.max(box.top, box.top + box.height - targetH));

  return (
    <img
      src={overlayUrl}
      alt=""
      draggable={false}
      onPointerDown={onPointerDown}
      style={{
        position: "absolute",
        left: `${left}px`,
        top: `${top}px`,
        width: `${targetW}px`,
        opacity: placement.opacity,
        touchAction: onPointerDown ? "none" : undefined,
        cursor: onPointerDown ? "grab" : undefined,
      }}
    />
  );
}
