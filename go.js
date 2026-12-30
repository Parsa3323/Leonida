// Moves between the site's pages without loading the whole page again: the new
// page's text is fetched and put in place of the old one's. The home page stays
// as it is behind the docs, so coming back to it is instant. If anything goes
// wrong, or without this script, links work the way they always do.
(() => {
  const root = new URL(".", document.currentScript.src), here = () => document.body.classList.contains("docs-page");
  const mine = (u) => u.origin === root.origin && u.pathname.startsWith(root.pathname) && /^(docs\/([\w-]+\/)?)?(index\.html)?$/.test(u.pathname.slice(root.pathname.length));
  const plain = (u) => u.pathname.replace(/index\.html$/, "");
  const isHome = (u) => plain(u) === root.pathname;
  const PARTS = ":scope > .nav, :scope > main, :scope > .foot, :scope > #field, :scope > .docs";

  // Which styles belong to which kind of page. Both may be loaded at once.
  const styles = { home: null, docs: null };
  const theirs = (doc) => doc.querySelector('link[rel=stylesheet][href*="home.css"], link[rel=stylesheet][href*="docs.css"]');
  styles[here() ? "docs" : "home"] = theirs(document);
  let home = here() ? null : [...document.body.querySelectorAll(PARTS)], docs = here() ? [...document.body.querySelectorAll(PARTS)] : null;
  // Links are written as seen from their own page, so they're made whole.
  const whole = (nodes, base) => {
    for (const n of nodes)
      for (const [sel, a] of [["[href]", "href"], ["[src]", "src"], ["[data-src]", "data-src"], ["[data-phone]", "data-phone"]])
        for (const e of [...(n.matches(sel) ? [n] : []), ...n.querySelectorAll(sel)]) {
          const v = e.getAttribute(a);
          if (v && !/^[a-z]+:|^#/i.test(v)) e.setAttribute(a, new URL(v, base).href);
        }
  };

  // A link made whole still reads the same to the scripts that look for it.
  whole([...(home ?? docs)].filter((n) => !n.matches("#field")), location.href);

  const kept = new Map();
  const load = (url) => {
    const key = plain(url);
    if (!kept.has(key)) {
      const got = fetch(url.origin + key, { signal: AbortSignal.timeout(10000) })
        .then((r) => {
          if (!r.ok) throw new Error(r.status);
          return r.text();
        })
        .then((text) => new DOMParser().parseFromString(text, "text/html"));
      kept.set(key, got);
      got.catch(() => kept.delete(key));
    }
    return kept.get(key);
  };
  const style = (kind, doc, base) =>
    styles[kind] ? Promise.resolve() : new Promise((done, fail) => {
      const l = document.createElement("link");
      l.rel = "stylesheet";
      l.href = new URL(theirs(doc).getAttribute("href"), base).href;
      l.media = "not all";
      l.onload = done;
      l.onerror = fail;
      document.head.append(l);
      styles[kind] = l;
      setTimeout(fail, 10000);
    }).catch((e) => {
      styles[kind]?.remove();
      styles[kind] = null;
      throw e ?? new Error("no style");
    });
  // Noted now, as an address written from one page means another from the next.
  // The deferred ones below this are in the text already too.
  const ran = new Set();
  const note = () => document.querySelectorAll("script[src]").forEach((s) => ran.add(new URL(s.getAttribute("src"), begun).href));
  const begun = location.href;
  note();
  addEventListener("DOMContentLoaded", note);
  const scripts = (doc, base) => {
    for (const s of doc.querySelectorAll("body > script[src]")) {
      const src = new URL(s.getAttribute("src"), base).href;
      if (ran.has(src)) continue;
      ran.add(src);
      const n = document.createElement("script");
      n.async = false;
      Object.assign(n.dataset, s.dataset);
      if (s.dataset.root) n.dataset.root = root.href;
      n.src = src;
      document.body.append(n);
    }
  };

  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const appear = (e) => still.matches || e?.animate?.([{ opacity: 0 }, { opacity: 1 }], { duration: 180, easing: "ease-out" });
  const show = (kind) => {
    document.body.classList.toggle("docs-page", kind === "docs");
    if (styles.home) styles.home.media = kind === "home" ? "all" : "not all";
    if (styles.docs) styles.docs.media = kind === "docs" ? "all" : "not all";
    home?.forEach((n) => n.toggleAttribute("data-away", kind !== "home"));
  };

  /** Puts a fetched page on screen. The address has changed already. */
  const put = (url, doc) => {
    const title = doc.title, canonical = doc.querySelector("link[rel=canonical]")?.href;
    if (isHome(url)) {
      docs?.forEach((n) => n.remove());
      const first = !home;
      if (first) {
        home = [...doc.body.querySelectorAll(PARTS)].map((n) => document.importNode(n, true));
        whole(home, url);
        document.body.prepend(...home);
      }
      show("home");
      if (first) scripts(doc, url);
      dispatchEvent(new Event("home"));
      appear(document.querySelector("main"));
    } else {
      const from = !here();
      if (!docs) {
        docs = [...doc.body.querySelectorAll(PARTS)].map((n) => document.importNode(n, true));
        whole(docs, url);
        document.body.prepend(...docs);
        show("docs");
        scripts(doc, url);
      } else {
        // The contents beside the text stay, with this page marked in them.
        const box = docs.find((n) => n.matches(".docs"));
        const next = [doc.querySelector(".doc"), doc.querySelector(".onpage"), doc.querySelector(".nav")].map((n) => n && document.importNode(n, true));
        whole(next.filter(Boolean), url);
        box.querySelector(".doc").replaceWith(next[0]);
        box.querySelector(".onpage")?.remove();
        if (next[1]) box.append(next[1]);
        const bar = docs.findIndex((n) => n.matches(".nav"));
        docs[bar].replaceChildren(...next[2].childNodes);
        box.querySelector(".toc-toggle").innerHTML = doc.querySelector(".toc-toggle").innerHTML;
        box.querySelectorAll(".toc-list a").forEach((a) => {
          const on = new URL(a.href).pathname === plain(url);
          a.classList.toggle("current", on);
          on ? a.setAttribute("aria-current", "page") : a.removeAttribute("aria-current");
        });
        if (from) document.body.prepend(...docs);
        show("docs");
        window.DOCS?.();
      }
      appear(document.querySelector(from ? ".docs" : ".doc"));
    }
    document.title = title;
    const c = document.querySelector("link[rel=canonical]");
    if (c && canonical) c.href = canonical;
  };

  // A thin line on top, when the network takes a moment.
  const line = document.createElement("div");
  line.className = "going";
  document.body.append(line);

  // Where each page was scrolled to, for back and forward.
  let entry = history.state?.go ?? String(Math.random()), turn = 0, at = plain(location);
  const places = new Map(), mark = () => places.set(entry, scrollY);
  const lookAt = (url, y) => {
    const id = decodeURIComponent(url.hash.slice(1));
    const el = id && y === undefined && (document.querySelector(`body > :not([data-away]) [id="${CSS.escape(id)}"], body > :not([data-away])[id="${CSS.escape(id)}"]`));
    if (el) el.scrollIntoView({ behavior: "instant" });
    else scrollTo({ top: y ?? 0, behavior: "instant" });
    return el;
  };
  const move = async (url, back) => {
    const n = ++turn, y = back ? places.get(entry) ?? 0 : undefined;
    const slow = setTimeout(() => line.classList.add("on"), 120);
    try {
      const have = isHome(url) && home;
      const doc = have && first ? first : await load(url);
      if (!have) await style(isHome(url) ? "home" : "docs", doc, url);
      if (n !== turn) return;
      if (!back) {
        mark();
        entry = String(Math.random());
        history.pushState({ go: entry }, "", url.href);
      }
      at = plain(url);
      put(url, doc);
      const el = lookAt(url, y);
      // People who can't see the page change are told, and Tab goes on from there.
      const h = el || document.querySelector("body > :not([data-away]) h1");
      if (h && !back) {
        if (!h.hasAttribute("tabindex")) h.tabIndex = -1;
        h.focus({ preventScroll: true });
      }
    } catch {
      if (n === turn) back ? location.reload() : (location.href = url.href);
    } finally {
      clearTimeout(slow);
      if (n === turn) line.classList.remove("on");
    }
  };
  // The home page it started on needs no fetching to come back to.
  const first = here() ? null : { title: document.title, querySelector: () => ({ href: root.href }) };

  /** Goes to a page of the site, or gives false when it can't. */
  window.GO = (href, smooth) => {
    const url = new URL(href, location.href);
    if (!mine(url)) return false;
    if (history.scrollRestoration !== "manual") {
      history.scrollRestoration = "manual";
      history.replaceState({ ...history.state, go: entry }, "");
    }
    if (plain(url) !== at) return move(url), true;
    turn++;
    mark();
    if (url.hash !== location.hash) {
      entry = String(Math.random());
      history.pushState({ go: entry }, "", url.href);
    }
    const id = decodeURIComponent(url.hash.slice(1)), el = id && document.getElementById(id);
    if (el && smooth && !still.matches) el.scrollIntoView({ behavior: "smooth" });
    else lookAt(url);
    dispatchEvent(new Event("hashchange"));
    return true;
  };
  const linkOf = (e) => {
    const a = e.target.closest?.("a[href]");
    return a && !a.target && !a.hasAttribute("download") && a.closest(".search-box") === null && mine(new URL(a.href)) ? a : null;
  };
  addEventListener("click", (e) => {
    if (e.defaultPrevented || e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    const a = linkOf(e);
    if (a && window.GO(a.href)) e.preventDefault();
  });
  // Fetched as soon as it looks like it'll be opened.
  const soon = (e) => {
    const a = linkOf(e), u = a && new URL(a.href);
    if (u && plain(u) !== at && !(isHome(u) && home)) load(u).catch(() => {});
  };
  let over = 0;
  addEventListener("pointerover", (e) => {
    clearTimeout(over);
    if (e.pointerType === "mouse" && linkOf(e)) over = setTimeout(() => soon(e), 60);
  });
  addEventListener("pointerdown", soon);
  addEventListener("focusin", soon);

  addEventListener("popstate", (e) => {
    const url = new URL(location.href);
    if (!mine(url)) return;
    mark();
    entry = e.state?.go ?? `old ${url.href}`;
    if (plain(url) !== at) return void move(url, true);
    turn++;
    line.classList.remove("on");
    lookAt(url, places.get(entry));
  });
  // A reload is the browser's to put back where it was.
  addEventListener("pagehide", () => (history.scrollRestoration = "auto"));
})();
