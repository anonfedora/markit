import type { FontFamily } from "../App";

// New persisted data the Android wizard needs that doesn't exist anywhere
// else in the app (desktop only ever persists one "current" watermark
// config — see `PersistedSettings` in App.tsx). Separate localStorage keys,
// so this never touches desktop's `markit:settings:v1`.

export type SavedWatermark = {
  id: string;
  name: string;
  mode: "image" | "text";
  previewDataUrl: string | null;
  // image mode
  imagePath?: string;
  imageWidth?: number;
  imageHeight?: number;
  // text mode
  text?: string;
  family?: FontFamily;
  bold?: boolean;
  italic?: boolean;
  textColorHex?: string;
};

export type RecentBatch = {
  id: string;
  name: string;
  thumbDataUrls: string[];
  total: number;
  succeeded: number;
  failed: number;
  dateIso: string;
};

const SAVED_WATERMARKS_KEY = "markit:android:savedWatermarks:v1";
const RECENT_BATCHES_KEY = "markit:android:recentBatches:v1";
const RECENT_BATCHES_LIMIT = 10;

function loadList<T>(key: string): T[] {
  try {
    const raw = localStorage.getItem(key);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveList<T>(key: string, list: T[]) {
  try {
    localStorage.setItem(key, JSON.stringify(list));
  } catch {
    // Persistence is a convenience, not required for the app to function.
  }
}

export function loadSavedWatermarks(): SavedWatermark[] {
  return loadList<SavedWatermark>(SAVED_WATERMARKS_KEY);
}

export function saveSavedWatermark(mark: SavedWatermark) {
  const list = loadSavedWatermarks().filter((m) => m.id !== mark.id);
  list.unshift(mark);
  saveList(SAVED_WATERMARKS_KEY, list);
}

export function deleteSavedWatermark(id: string) {
  saveList(
    SAVED_WATERMARKS_KEY,
    loadSavedWatermarks().filter((m) => m.id !== id),
  );
}

export function loadRecentBatches(): RecentBatch[] {
  return loadList<RecentBatch>(RECENT_BATCHES_KEY);
}

export function addRecentBatch(batch: RecentBatch) {
  const list = [batch, ...loadRecentBatches()].slice(0, RECENT_BATCHES_LIMIT);
  saveList(RECENT_BATCHES_KEY, list);
}

export function newId(): string {
  return crypto.randomUUID();
}
