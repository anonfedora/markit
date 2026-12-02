import { useEffect, useRef, useState } from "react";

// Mirrors App.tsx's inline ResizeObserver usage for the desktop preview box
// — needed here too since watermark placement is positioned in pixels
// derived from the *rendered* size of its container, not a fixed constant.
export function useBoxSize<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      setSize({ width, height });
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  return [ref, size] as const;
}
