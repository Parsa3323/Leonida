/**
 * Phones: menus and dialogs also move away when they close. React takes them
 * off the page at once, so what it took off is put back for that moment, out
 * of reach of taps, and then removed.
 */
const MS = 200;
const GOES = ".menu, .menu-scrim, .backdrop";

export function fadeLeaving(app: HTMLElement) {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const seen = new MutationObserver((changes) => {
    if (calm.matches || app.classList.contains("saving")) return;
    for (const { target, removedNodes } of changes) {
      for (const node of removedNodes) {
        if (!(node instanceof HTMLElement) || !node.matches(GOES) || node.matches(".leaving, .closing")) continue;
        if (!target.isConnected) continue;
        // One dialog taking another's place: the new one covers it.
        if (node.matches(".backdrop") && app.querySelector(".backdrop:not(.leaving)")) continue;
        node.classList.add("leaving");
        node.inert = true;
        node.setAttribute("aria-hidden", "true");
        target.appendChild(node);
        setTimeout(() => node.remove(), MS);
      }
    }
  });
  seen.observe(app, { childList: true, subtree: true });
  return () => seen.disconnect();
}
