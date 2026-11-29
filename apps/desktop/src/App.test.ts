import { describe, expect, it, beforeEach } from "vitest";
import { clamp, containedRect, fileName, hexToRgb, isImage, loadSettings, SETTINGS_KEY } from "./App";

describe("hexToRgb", () => {
  it("converts a hex color to an RGB triple", () => {
    expect(hexToRgb("#ffffff")).toEqual([255, 255, 255]);
    expect(hexToRgb("#000000")).toEqual([0, 0, 0]);
    expect(hexToRgb("#ff0080")).toEqual([255, 0, 128]);
  });

  it("works without the leading #", () => {
    expect(hexToRgb("00ff00")).toEqual([0, 255, 0]);
  });
});

describe("fileName", () => {
  it("extracts the final path segment", () => {
    expect(fileName("/Users/ew/photos/sunset.jpg")).toBe("sunset.jpg");
  });

  it("handles Windows-style backslash paths", () => {
    expect(fileName("C:\\Users\\ew\\photos\\sunset.jpg")).toBe("sunset.jpg");
  });

  it("returns the input unchanged if there's no separator", () => {
    expect(fileName("sunset.jpg")).toBe("sunset.jpg");
  });
});

describe("isImage", () => {
  it("recognizes supported image extensions case-insensitively", () => {
    expect(isImage("photo.png")).toBe(true);
    expect(isImage("photo.PNG")).toBe(true);
    expect(isImage("photo.jpeg")).toBe(true);
    expect(isImage("animation.gif")).toBe(true);
    expect(isImage("photo.heic")).toBe(true);
  });

  it("rejects video extensions and files with no extension", () => {
    expect(isImage("clip.mp4")).toBe(false);
    expect(isImage("noextension")).toBe(false);
  });
});

describe("clamp", () => {
  it("passes values already in range through unchanged", () => {
    expect(clamp(0.5, 0, 1)).toBe(0.5);
  });

  it("clamps to the bounds", () => {
    expect(clamp(-1, 0, 1)).toBe(0);
    expect(clamp(5, 0, 1)).toBe(1);
  });
});

describe("containedRect", () => {
  it("fills the box exactly when aspect ratios match", () => {
    expect(containedRect({ width: 400, height: 300 }, { width: 800, height: 600 })).toEqual({
      left: 0,
      top: 0,
      width: 400,
      height: 300,
    });
  });

  it("letterboxes top/bottom when the media is wider than the box", () => {
    // 400x400 box, 2:1 media — fills the width, 100px bars top and bottom.
    const rect = containedRect({ width: 400, height: 400 }, { width: 800, height: 400 });
    expect(rect).toEqual({ left: 0, top: 100, width: 400, height: 200 });
  });

  it("letterboxes left/right when the media is taller than the box", () => {
    // 400x400 box, 1:2 media (portrait) — fills the height, 100px bars left/right.
    const rect = containedRect({ width: 400, height: 400 }, { width: 400, height: 800 });
    expect(rect).toEqual({ left: 100, top: 0, width: 200, height: 400 });
  });

  it("falls back to filling the whole box when there's no natural size yet", () => {
    expect(containedRect({ width: 400, height: 300 }, null)).toEqual({
      left: 0,
      top: 0,
      width: 400,
      height: 300,
    });
  });
});

describe("loadSettings", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("returns an empty object when nothing is stored", () => {
    expect(loadSettings()).toEqual({});
  });

  it("round-trips whatever was saved under the settings key", () => {
    const saved = { watermarkMode: "text" as const, jpegQuality: 80 };
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(saved));
    expect(loadSettings()).toEqual(saved);
  });

  it("falls back to an empty object on corrupt JSON instead of throwing", () => {
    localStorage.setItem(SETTINGS_KEY, "{not valid json");
    expect(loadSettings()).toEqual({});
  });
});
