import React from "react";
import ReactDOM from "react-dom/client";
import { flushSync } from "react-dom";
import App, { type Initial } from "./App";
import { api } from "./api";
import { backCloses, dropHovers, tickOnTaps, watchKeyboard } from "./haptics";
import "@fontsource-variable/geist";
import "./styles.css";

// The window stays hidden until the first full frame: saved profiles and the
// font are loaded, so nothing pops in or changes after it appears.
async function boot() {
  const font = document.fonts.load('14px "Geist Variable"').catch(() => {});
  const initial: Initial | null = await Promise.all([api.getState(), api.status(), api.getSettings()])
    .then(([state, status, settings]) => ({ state, status, settings }))
    .catch(() => null);
  await Promise.race([font, new Promise((r) => setTimeout(r, 500))]);
  dropHovers();
  const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
  flushSync(() =>
    root.render(
      <React.StrictMode>
        <App initial={initial} />
      </React.StrictMode>,
    ),
  );
  await api.ready();
}

tickOnTaps();
watchKeyboard();
backCloses();
void boot();
