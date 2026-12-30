(() => {
  // The docs' contents on phones, the heading being read, and buttons that copy.
  const toc = document.querySelector(".toc"), toggle = document.querySelector(".toc-toggle");
  const open = (v) => {
    toc.classList.toggle("open", v);
    toggle.setAttribute("aria-expanded", String(v));
    if (v) find();
  };
  toggle.addEventListener("click", () => open(!toc.classList.contains("open")));
  document.addEventListener("click", (e) => !toc.contains(e.target) && open(false));
  document.addEventListener("keydown", (e) => e.key === "Escape" && open(false));

  // The contents stay where they were from page to page, with this page in sight.
  const list = document.querySelector(".toc-list"), now = () => list.querySelector(".current");
  const find = () => {
    const here = now();
    if (!here) return;
    const a = here.getBoundingClientRect(), b = list.getBoundingClientRect();
    if (a.top < b.top + 40 || a.bottom > b.bottom - 40) list.scrollTop += a.top - b.top - b.height / 2;
  };
  try {
    list.scrollTop = sessionStorage.getItem("contents") ?? 0;
    addEventListener("pagehide", () => sessionStorage.setItem("contents", list.scrollTop));
  } catch {
    // Storage is off: it starts from the top.
  }
  find();

  // What each page needs, and again when go.js brings in another one.
  let stop;
  const page = () => {
    stop?.abort();
    stop = new AbortController();
    const { signal } = stop;
    open(false);
    dispatchEvent(new Event("docs"));
    // Mark the heading being read: the last one that has passed the bar at the top.
    const links = [...document.querySelectorAll(".onpage a")];
    const heads = links.map((a) => document.getElementById(decodeURIComponent(a.hash.slice(1))));
    const mark = () => {
      const end = scrollY > 0 && innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
      let at = heads.findLastIndex((h) => h.getBoundingClientRect().top <= 130);
      // At the very end, the last ones may be too low to ever get there.
      if (end && location.hash) at = Math.max(at, heads.findIndex((h) => `#${h.id}` === location.hash));
      links.forEach((a, i) => a.classList.toggle("current", i === Math.max(0, at)));
    };
    if (links.length) {
      addEventListener("scroll", mark, { passive: true, signal });
      addEventListener("resize", mark, { signal });
      mark();
    }

    // A link to each heading.
    document.querySelectorAll(".doc h3[id]").forEach((h) => {
      const a = document.createElement("a");
      a.className = "anchor";
      a.href = `#${h.id}`;
      a.setAttribute("aria-label", `Link to ${h.textContent.trim()}`);
      h.append(a);
    });

    document.querySelectorAll(".doc pre").forEach((pre) => {
      const box = document.createElement("div"), b = document.createElement("button");
      box.className = "code";
      b.type = "button";
      b.textContent = "Copy";
      b.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(pre.innerText.trimEnd());
          b.textContent = "Copied";
        } catch {
          getSelection().selectAllChildren(pre);
          b.textContent = "Selected";
        }
        setTimeout(() => (b.textContent = "Copy"), 1600);
      });
      pre.replaceWith(box);
      box.append(pre, b);
    });
    find();
  };
  window.DOCS = page;
  page();
})();
