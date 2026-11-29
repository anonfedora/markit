import "@testing-library/jest-dom/vitest";

// jsdom has no ResizeObserver — App.tsx uses one to track the preview
// box's size, which is irrelevant to anything these tests assert on.
if (typeof globalThis.ResizeObserver === "undefined") {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}
