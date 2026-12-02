import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

// App.tsx's `useMediaPreview` branches on `isImage(path)`, which sniffs
// the file extension — `content://` URIs from Android's system photo
// picker (e.g. ".../picker_get_content/.../media/19") usually have no
// extension at all, so that check picks `read_video_preview` by mistake
// and the preview silently never loads. Android v1 is images-only, so
// this always calls `read_image_preview` instead of guessing.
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
