/**
 * Results that come one by one, like pings, shown a few times a second
 * instead of drawing the whole list again for each.
 */
export function together<T>(show: (some: Record<string, T>) => void, every = 120) {
  let some: Record<string, T> = {};
  let timer = 0;
  const now = () => {
    clearTimeout(timer);
    timer = 0;
    if (!Object.keys(some).length) return;
    const all = some;
    some = {};
    show(all);
  };
  return {
    add(id: string, value: T) {
      some[id] = value;
      timer ||= window.setTimeout(now, every);
    },
    now,
  };
}
