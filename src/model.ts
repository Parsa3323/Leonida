import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type ModelState } from "./api";

/** Kept, so a page that opens later starts with it. */
let last: ModelState | null = null;

/** How far Leo-v1.5 is. Null until that's known. */
export function useModel() {
  const [now, setNow] = useState(last);
  useEffect(() => {
    let left = false;
    const know = (s: ModelState | null) => {
      last = s ?? last;
      if (!left) setNow(last);
    };
    const told = listen<ModelState>("model", (e) => know(e.payload));
    void told.then(() => api.modelState()).then(know, () => {});
    return () => {
      left = true;
      void told.then((off) => off());
    };
  }, []);
  return now;
}
