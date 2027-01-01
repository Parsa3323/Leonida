import { createElement } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/geist";
import "../src/styles.css";
import DeviceGuide, { filmed } from "../src/DeviceGuide";

// Only film-guide.mjs moves it: no timers that turn the page, and no camera of its own.
const later = window.setTimeout.bind(window);
window.setTimeout = ((f: () => void, ms = 0) => (ms >= 1000 ? 0 : later(f, ms))) as typeof window.setTimeout;
Element.prototype.animate = (() => ({ cancel() {} })) as never;
let moving: Animation[] = [];
Object.assign(window, {
  /** A step has begun: everything that moves in it stands still at its start. */
  begin() {
    void document.body.offsetWidth;
    const all = document.getAnimations();
    moving = all.filter((a) => (a.effect as KeyframeEffect).target?.closest(".g-stage"));
    // The window around it has long opened.
    all.forEach((a) => moving.includes(a) || a.finish());
    moving.forEach((a) => a.pause());
  },
  /** `shown`: what's on the screens is that far instead. */
  show(steps: number[], ms: number, shown = ms) {
    const stage = document.querySelector<HTMLElement>(".g-stage")!;
    filmed(steps, ms, stage.clientWidth).forEach((t, i) => ((stage.querySelector(".g-world")!.children[i] as HTMLElement).style.transform = t));
    moving.forEach((a) => (a.currentTime = shown));
  },
});
await document.fonts.load('14px "Geist Variable"');
createRoot(document.getElementById("root")!).render(createElement(DeviceGuide, { open: true, scene: true, onClose: () => {} }));
