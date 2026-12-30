import { api } from "./api";

/** Whether this browser can show notifications at all. Without https:// it can't, except on the same computer. */
export const canNotify = () => window.isSecureContext && "Notification" in window && "serviceWorker" in navigator;
export const notifying = () => canNotify() && Notification.permission === "granted";

const bytes = (text: string) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

/**
 * Asks to show notifications, and has the panel send them here while it's
 * closed too. Gives "closed" when that works, "open" when they only come
 * while the panel is open, and "no" when they weren't allowed.
 */
export async function allowNotifications(): Promise<"closed" | "open" | "no"> {
  if (!canNotify()) return "no";
  if ((await Notification.requestPermission()) !== "granted") return "no";
  return subscribe();
}

export async function subscribe(): Promise<"closed" | "open"> {
  try {
    await navigator.serviceWorker.register("/sw.js");
    const reg = await navigator.serviceWorker.ready;
    const { key } = await api.pushKey();
    let sub = await reg.pushManager.getSubscription();
    const known = sub?.options.applicationServerKey;
    // From a panel that was here before, with another key.
    if (sub && known && btoa(String.fromCharCode(...new Uint8Array(known))) !== btoa(String.fromCharCode(...bytes(key)))) {
      await sub.unsubscribe();
      sub = null;
    }
    sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes(key) });
    await api.addPush(sub.endpoint);
    return "closed";
  } catch {
    return "open";
  }
}

let shown = "";
/** From the open panel, for browsers pushes can't reach. */
export async function notifyHere(id: string) {
  if (!notifying() || shown === id) return;
  shown = id;
  const reg = await navigator.serviceWorker.getRegistration();
  if ((await reg?.getNotifications({ tag: "critical" }))?.some((n) => n.data?.id === id)) return;
  reg?.active?.postMessage("ask");
}
