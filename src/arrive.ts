/**
 * Phones: what's added to the Profiles page moves into place instead of being
 * there all at once.
 */
const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";
const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** The form above the list opened, changed or closed: what's under it slides from where it was. */
export function makeRoom(list: HTMLElement, before: number) {
  const form = list.querySelector<HTMLElement>(".import");
  const height = form?.offsetHeight ?? 0;
  if (height !== before && !calm()) {
    for (const el of list.querySelectorAll<HTMLElement>(":scope > .group, :scope > .empty")) {
      el.animate([{ transform: `translateY(${before - height}px)` }, { transform: "none" }], { duration: 420, easing: EASE });
    }
  }
  return height;
}

/** A new subscription comes in from its name down, and its page scrolls to it. New single servers come in on their own. */
export function arrive(list: HTMLElement, subs: string[], servers: string[]) {
  const parts: Element[] = [];
  // Further down, they wait for the page to get there.
  let wait = 40;
  for (const id of subs) {
    const group = list.querySelector(`[data-sub="${CSS.escape(id)}"]`)?.closest(".group");
    if (group) parts.push(...group.querySelectorAll(":scope > *"), ...[...group.querySelectorAll("[data-profile]")].slice(0, 12));
    if (group && group.getBoundingClientRect().top > list.getBoundingClientRect().bottom - 120) wait = 480;
    // Once the form that added it has closed, which moves everything.
    if (group) setTimeout(() => group.scrollIntoView({ block: "start", behavior: calm() ? "auto" : "smooth" }), 60);
  }
  for (const id of servers.slice(0, 12)) {
    const row = list.querySelector(`[data-profile="${CSS.escape(id)}"]`);
    if (row) parts.push(row);
  }
  if (calm()) return;
  parts.forEach((el, i) =>
    el.animate([{ opacity: 0, transform: "translateY(20px) scale(0.97)" }, { opacity: 1, transform: "none" }], { duration: 460, delay: wait + i * 35, easing: EASE, fill: "backwards" }),
  );
}
