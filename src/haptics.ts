import { invoke } from "@tauri-apps/api/core";

/** Only phones have something to feel. */
export const isPhone = /Android|iPhone|iPad/i.test(navigator.userAgent);

export const feel = (kind: string) => {
  if (isPhone) void invoke("feel", { kind }).catch(() => {});
};

/** The same, and settles once the phone has it, for a picture that has to move with it. */
export const felt = (kind: string) =>
  isPhone ? Promise.race([invoke("feel", { kind }).catch(() => {}), new Promise((r) => setTimeout(r, 150))]) : Promise.resolve();

/**
 * How long a vibration takes from being asked for until it's felt, less how
 * long a picture takes to reach the screen. Measured on this phone, in seconds.
 */
export async function hapticLead() {
  if (!isPhone) return 0;
  let best = 60;
  for (let i = 0; i < 3; i++) {
    const t = performance.now();
    await felt("none");
    best = Math.min(best, performance.now() - t);
  }
  // The motor itself takes some 28 ms to start, a picture some 16 to show.
  return (best + 12) / 1000;
}

/** A light tick, for taps and for passing a step. */
export const tick = () => feel("tick");
/** A firmer tick, for changing page or tab. */
export const step = () => feel("step");
/** A soft press, for picking something up. */
export const press = () => feel("press");
/** A firm click, for committing to something. */
export const thud = () => feel("thud");
export const success = () => feel("success");
/** Android's own feel for a switch turning on or off. */
export const toggled = (on: boolean) => feel(on ? "on" : "off");
/** A tick for every swing, in time with the screen's own shake. */
export const shake = () => feel("shake");

/**
 * While the keyboard is up the page is much shorter, so the connection and
 * the slider make way for what's being typed, and the field stays in sight.
 */
export function watchKeyboard() {
  if (!isPhone) return;
  const tall = { h: window.innerHeight };
  const check = () => {
    tall.h = Math.max(tall.h, window.innerHeight);
    const typing = window.innerHeight < tall.h * 0.8;
    document.documentElement.classList.toggle("typing", typing);
    if (typing) show(document.activeElement);
  };
  window.addEventListener("resize", check);
  // From one field to the next, with the keyboard already up
  document.addEventListener("focusin", (e) => {
    if (document.documentElement.classList.contains("typing")) show(e.target as Element);
  });
}

/** Brings a field that's typed into to where it can be seen, clear of the headers above it. */
function show(field: Element | null) {
  if (!field?.matches("input, textarea")) return;
  const dialog = field.closest(".dialog");
  // A dialog that fits is shown whole, with its buttons.
  if (dialog && dialog.clientHeight < window.innerHeight - 24) return dialog.scrollIntoView({ block: "center" });
  const { top, bottom } = field.getBoundingClientRect();
  if (top < 170 || bottom > window.innerHeight - 24) field.scrollIntoView({ block: "center" });
}

/**
 * Android's back gesture closes whatever is open on top, a dialog, a menu or
 * the settings, as Escape does. With nothing open, the app goes to the
 * background. The app's Kotlin side asks this first.
 */
export function backCloses() {
  if (!isPhone) return;
  (window as unknown as { leonidaBack: () => boolean }).leonidaBack = () => {
    // The camera covers the page while a QR code is scanned: back stops it.
    const stopScan = (window as unknown as { leonidaStopScan?: () => void }).leonidaStopScan;
    if (stopScan) {
      stopScan();
      return true;
    }
    if (!document.querySelector(".backdrop:not(.leaving), .settings, .menu:not(.leaving)")) {
      // Back from another page goes to the connection page first.
      const home = document.querySelector<HTMLButtonElement>('.pages [data-page="connection"][aria-selected="false"]');
      home?.click();
      return !!home;
    }
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    return true;
  };
}

/**
 * A finger leaves a hover behind on whatever it last touched, so a phone
 * drops the page's hover looks. Pressed looks stay.
 */
export function dropHovers() {
  if (!isPhone) return;
  for (const sheet of Array.from(document.styleSheets)) {
    let rules: CSSRuleList;
    try {
      rules = sheet.cssRules;
    } catch {
      continue;
    }
    for (let i = rules.length - 1; i >= 0; i--) {
      const rule = rules[i];
      if (!(rule instanceof CSSStyleRule) || !rule.selectorText.includes(":hover")) continue;
      const kept = rule.selectorText.split(",").filter((s) => !s.includes(":hover"));
      if (kept.length) rule.selectorText = kept.join(",");
      else sheet.deleteRule(i);
    }
  }
}

/** Every tap on a button or a row ticks, once. */
export function tickOnTaps() {
  if (!isPhone) return;
  // On a real tap only: a finger that lands on a row to scroll the list
  // shouldn't tick.
  document.addEventListener(
    "click",
    (e) => {
      const el = (e.target as Element | null)?.closest("button, [role=button], [role=menuitem], label, .item");
      if (!el || el.classList.contains("slider-knob") || el.getAttribute("role") === "switch" || (el as HTMLButtonElement).disabled || el.getAttribute("aria-disabled") === "true") return;
      // Changing page or Settings tab gets a firmer step. Picking a server,
      // a choice or a menu entry gets a light tap, which phones without crisp
      // haptics skip. Plain buttons, like Add, stay silent.
      if (el.closest(".pages, .tabs")) feel("step");
      else if (el.matches("[data-profile], .item, label, [role=menuitem]")) feel("tap");
    },
    { capture: true, passive: true },
  );
}
