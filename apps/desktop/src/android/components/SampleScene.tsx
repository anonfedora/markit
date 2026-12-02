// A generated stand-in photo (sunset over a hill, matching the mockup's
// placeholder) used wherever a screen needs to show watermark style/
// position before any real photo has been picked yet (Watermark step).
// Once real photos are picked, screens use the actual photo bytes via
// `read_image_preview` instead — this is never shown as the user's data.
export function SampleScene({ height }: { height: string }) {
  return (
    <div
      style={{
        position: "relative",
        height,
        borderRadius: "var(--radius-preview)",
        overflow: "hidden",
        background: "linear-gradient(180deg, #f3a66b 0%, #e2896f 42%, #2f5d42 54%, #1f3f2d 100%)",
      }}
    >
      <div
        aria-hidden="true"
        style={{
          position: "absolute",
          top: "22%",
          right: "24%",
          width: "16%",
          aspectRatio: "1",
          borderRadius: "999px",
          background: "#fbe3a1",
        }}
      />
    </div>
  );
}
