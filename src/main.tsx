import React from "react";
import ReactDOM from "react-dom/client";
import { flushSync } from "react-dom";
import App, { type Initial } from "./App";
import { api } from "./api";
import { backCloses, dropHovers, isPhone, tickOnTaps, watchKeyboard } from "./haptics";
import { intro, type Splash } from "./intro";
import { fadeLeaving } from "./leaving";
import "@fontsource-variable/geist";
import "./styles.css";

// The window stays hidden until the first full frame: saved profiles and the
// font are loaded, so nothing pops in or changes after it appears.
/**
 * Phones: the intro, the very first time Leonida opens, or every time in a
 * build made with VITE_INTRO_ALWAYS=1. Gives what to call once the page is there.
 */
function opening() {
  if (!isPhone || (localStorage.getItem("opened") && import.meta.env.VITE_INTRO_ALWAYS !== "1")) return () => {};
  localStorage.setItem("opened", "1");
  const shown = intro();
  if (!shown) return () => {};
  // The opening screen goes, as there's something to see under it, and says
  // where its helmet was. Older phones have none, and never say.
  let started = false;
  const start = (from: Splash | null) => {
    if (!started) shown.play(from);
    started = true;
  };
  (window as unknown as { leonidaSplash?: (from: Splash | null) => void }).leonidaSplash = start;
  void api.ready().catch(() => {}).then(() => setTimeout(() => start(null), 900));
  return shown.loaded;
}

async function boot() {
  const loaded = opening();
  const font = document.fonts.load('14px "Geist Variable"').catch(() => {});
  const initial: Initial | null = await Promise.all([api.getState(), api.status(), api.getSettings()])
    .then(([state, status, settings]) => ({ state, status, settings }))
    .catch(() => null);
  // Drawing before the font lands shows the plain system font for a moment,
  // so it waits a little; the splash screen or the hidden window covers that.
  await Promise.race([font, new Promise((r) => setTimeout(r, 800))]);
  dropHovers();
  const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
  flushSync(() =>
    root.render(
      <React.StrictMode>
        <App initial={initial} />
      </React.StrictMode>,
    ),
  );
  const app = document.querySelector<HTMLElement>(".app");
  if (isPhone && app) fadeLeaving(app);
  loaded();
  await api.ready();
}

tickOnTaps();
watchKeyboard();
backCloses();
void boot();
