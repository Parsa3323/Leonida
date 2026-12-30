// Shows the panel's notifications, also while the panel isn't open. A push
// only wakes this up: what to say is asked of the panel itself, with the
// owner's sign-in, so nothing about the panel passes through anyone else.
const TAG = "critical";

const panel = async (method, path, body) => {
  const r = await fetch(`/api${path}`, {
    method,
    credentials: "same-origin",
    headers: body ? { "content-type": "application/json" } : {},
    body: body && JSON.stringify(body),
  });
  return { status: r.status, ok: r.ok, data: await r.json().catch(() => ({})) };
};
const show = (title, body, more = {}) => self.registration.showNotification(title, { body, icon: "/icon.svg", tag: TAG, ...more });

const ask = async () => {
  let r = null;
  for (let i = 0; i < 3 && !r; i++) r = await panel("GET", "/update").catch(() => new Promise((d) => setTimeout(() => d(null), 2000)));
  // A push has to show something, also when the panel doesn't answer.
  if (!r?.ok) return show("Leonida Panel needs you", "Open the panel to see what it is", { requireInteraction: true });
  const { ask, critical } = r.data.care;
  if (ask)
    return show("Critical update for Leonida Panel", `Version ${ask.version} fixes something important. Update now?`, {
      requireInteraction: true,
      renotify: true,
      data: { id: ask.id },
      actions: [
        { action: "yes", title: "Update" },
        { action: "no", title: "Not now" },
      ],
    });
  return show("Leonida Panel", critical ? "The panel's critical update was answered" : "Notifications from this panel reach you here");
};
const open = async () => {
  const all = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const one = all.find((c) => !new URL(c.url).pathname.startsWith("/sub/"));
  return one ? one.focus() : self.clients.openWindow("/");
};
const answer = async (id, update) => {
  const r = await panel("POST", "/update/answer", { id, update }).catch(() => null);
  if (r?.ok) return update ? show("Updating Leonida Panel", "It restarts by itself in a moment") : undefined;
  if (r?.status === 409) return show("Leonida Panel", "This was already answered");
  // Signed out, or the panel can't be reached: it has to be answered there.
  return open();
};

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("push", (e) => e.waitUntil(ask()));
// The open panel asks for the same, where pushes can't come.
self.addEventListener("message", (e) => e.data === "ask" && e.waitUntil(ask()));
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const id = e.notification.data?.id;
  e.waitUntil(id && e.action ? answer(id, e.action === "yes") : open());
});
