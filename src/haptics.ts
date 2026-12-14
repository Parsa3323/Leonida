import { impactFeedback, notificationFeedback, selectionFeedback } from "@tauri-apps/plugin-haptics";

/** Only phones have something to feel. */
export const isPhone = /Android|iPhone|iPad/i.test(navigator.userAgent);

const safe = (f: () => Promise<unknown>) => {
  if (isPhone) void f().catch(() => {});
};

/** A light tick, for taps and for passing a step. */
export const tick = () => safe(() => selectionFeedback());
/** A soft press, for picking something up. */
export const press = () => safe(() => impactFeedback("soft"));
/** A firm click, for committing to something. */
export const thud = () => safe(() => impactFeedback("rigid"));
export const success = () => safe(() => notificationFeedback("success"));
export const failure = () => safe(() => notificationFeedback("error"));

/** Every tap on a button or a row ticks, once, on the way down. */
export function tickOnTaps() {
  if (!isPhone) return;
  document.addEventListener(
    "pointerdown",
    (e) => {
      const el = (e.target as Element | null)?.closest("button, [role=button], [role=menuitem], label, .item");
      if (!el || el.classList.contains("slider-knob") || (el as HTMLButtonElement).disabled) return;
      tick();
    },
    { capture: true, passive: true },
  );
}
