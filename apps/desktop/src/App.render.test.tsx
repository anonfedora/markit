import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

// Picker renders its label and its button as siblings, not parent/child, so
// the button has to be found via its labeled container rather than by its
// own (shared, ambiguous) "Click to choose…" text.
function pickerButton(labelText: string | RegExp) {
  const label = screen.getByText(labelText);
  return within(label.parentElement as HTMLElement).getByRole("button");
}

// Mock every Tauri API surface the component touches — there's no real
// Tauri runtime in a jsdom test environment, so `invoke`/`listen`/drag-drop
// are all faked here and asserted against directly.
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

type EventCallback = (event: { payload: unknown }) => void;
let batchEventCallback: EventCallback | null = null;
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((_name: string, cb: EventCallback) => {
    batchEventCallback = cb;
    return Promise.resolve(() => {});
  }),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (_cb: EventCallback) => Promise.resolve(() => {}),
  }),
}));

// Imported after the mocks above so App.tsx picks up the mocked modules.
const { default: App } = await import("./App");

function mockInvokeDefaults() {
  invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
    switch (cmd) {
      case "font_capabilities":
        return Promise.resolve([
          { family: "Sans", bold: true, italic: true },
          { family: "Mono", bold: true, italic: false },
        ]);
      case "pick_watermark":
        return Promise.resolve("/fake/logo.png");
      case "pick_inputs":
        return Promise.resolve(["/fake/photo1.jpg", "/fake/photo2.jpg"]);
      case "pick_output_dir":
        return Promise.resolve("/fake/out");
      case "read_image_preview":
        return Promise.resolve("data:image/png;base64,AAAA");
      case "render_text_preview":
        return Promise.resolve("data:image/png;base64,BBBB");
      case "run_batch":
        return Promise.resolve({
          total: (args?.inputs as string[]).length,
          succeeded: (args?.inputs as string[]).length,
          failed: 0,
          skipped: 0,
          cancelled: 0,
        });
      default:
        return Promise.resolve(undefined);
    }
  });
}

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  batchEventCallback = null;
  mockInvokeDefaults();
});

afterEach(() => {
  cleanup();
});

describe("App", () => {
  it("disables the run button until a watermark, inputs, and an output folder are all chosen", async () => {
    const user = userEvent.setup();
    render(<App />);

    const runButton = () => screen.getByRole("button", { name: /watermark \d* ?files?/i });
    expect(runButton()).toBeDisabled();

    await user.click(pickerButton("PNG, transparent background"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("pick_watermark"));
    expect(runButton()).toBeDisabled();

    await user.click(pickerButton(/Input files or drop them here/));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("pick_inputs"));
    expect(runButton()).toBeDisabled();

    await user.click(pickerButton("Output folder"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("pick_output_dir"));

    await waitFor(() => expect(runButton()).toBeEnabled());
  });

  it("switches to the Text watermark panel and back without losing the Image panel's picked file", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(pickerButton("PNG, transparent background"));
    await waitFor(() => screen.getByText("logo.png"));

    await user.click(screen.getByRole("button", { name: "Text" }));
    expect(screen.getByPlaceholderText(/Your name/)).toBeInTheDocument();
    expect(screen.queryByText("logo.png")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Image logo" }));
    expect(screen.getByText("logo.png")).toBeInTheDocument();
  });

  it("disables the italic toggle for a font with no italic file, per font_capabilities", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Text" }));

    const fontSelect = screen.getByRole("combobox");
    await user.selectOptions(fontSelect, "Mono");

    await waitFor(() => expect(screen.getByRole("button", { name: "I" })).toBeDisabled());
    expect(screen.getByRole("button", { name: "B" })).toBeEnabled();
  });

  it("reflects a batch-event Done notification as a per-file status", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(pickerButton("PNG, transparent background"));
    await user.click(pickerButton(/Input files or drop them here/));
    await user.click(pickerButton("Output folder"));
    await waitFor(() => expect(screen.getByRole("button", { name: /watermark \d* ?files?/i })).toBeEnabled());

    await user.click(screen.getByRole("button", { name: /watermark \d* ?files?/i }));

    await waitFor(() => expect(batchEventCallback).not.toBeNull());
    batchEventCallback!({ payload: { type: "Done", path: "/fake/photo1.jpg", output_path: "/fake/out/photo1.jpg" } });

    await waitFor(() => expect(screen.getByText("done")).toBeInTheDocument());
  });
});
