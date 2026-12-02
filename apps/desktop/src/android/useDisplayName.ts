import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { fileName } from "../App";

// A `content://` URI's own last path segment is usually just an opaque
// numeric id (confirmed on-device: a picked photo shows as "19", a picked
// watermark image as "37") — real filesystem paths (e.g. already-staged
// output files) already have a usable name via plain `fileName()`. Only
// content URIs need the native display-name lookup.
export function useDisplayName(path: string | null) {
  const [name, setName] = useState<string | null>(path && !path.startsWith("content://") ? fileName(path) : null);

  useEffect(() => {
    if (!path) {
      setName(null);
      return;
    }
    if (!path.startsWith("content://")) {
      setName(fileName(path));
      return;
    }
    let cancelled = false;
    invoke<string>("content_display_name", { uri: path })
      .then((n) => {
        if (!cancelled) setName(n);
      })
      .catch(() => {
        if (!cancelled) setName(fileName(path));
      });
    return () => {
      cancelled = true;
    };
  }, [path]);

  return name;
}
