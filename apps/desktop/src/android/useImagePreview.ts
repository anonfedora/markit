import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

// Always calls the same command regardless of media type, unlike
// desktop's `useMediaPreview` (which branches on `isImage(path)`, an
// extension sniff) — `content://` URIs from Android's system photo
// picker (e.g. ".../picker_get_content/.../media/19") usually have no
// extension at all, so that check would guess wrong here. The Kotlin
// side's `previewContentUri` branches on the file's real MIME type
// instead (via `ContentResolver.getType`), extracting a video frame via
// `MediaMetadataRetriever` when needed — so there's nothing for this
// hook itself to decide between two different Tauri commands for.
export function useAndroidImagePreview(path: string | null) {
  const [state, setState] = useState<{ url: string | null; error: string | null }>({
    url: null,
    error: null,
  });

  useEffect(() => {
    if (!path) {
      setState({ url: null, error: null });
      return;
    }
    let cancelled = false;
    invoke<string>("read_image_preview", { path })
      .then((dataUrl) => {
        if (!cancelled) setState({ url: dataUrl, error: null });
      })
      .catch((e) => {
        if (!cancelled) setState({ url: null, error: String(e) });
      });
    return () => {
      cancelled = true;
    };
  }, [path]);

  return state;
}
