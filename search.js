// One search for the whole site, like the panel's: the home page, every part
// of the docs, the changelog and the links, from either page.
(() => {
  const root = document.currentScript.dataset.root || "./";
  const onDocs = document.body.classList.contains("docs-page");
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

  const svg = (d) => `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
  const ICON = {
    search: svg('<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>'),
    home: svg('<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>'),
    doc: svg('<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M16 13H8"/><path d="M16 17H8"/><path d="M10 9H8"/>'),
    hash: svg('<path d="M4 9h16"/><path d="M4 15h16"/><path d="M10 3 8 21"/><path d="M16 3l-2 18"/>'),
    version: svg('<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>'),
    download: svg('<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/><path d="M12 15V3"/>'),
    out: svg('<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h3"/>'),
    enter: svg('<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>'),
  };

  const clean = (s) => s.replace(/\s+/g, " ").trim();
  // Text with a space between blocks, so "links.Leonida" stays two words.
  const text = (el) => {
    const out = [];
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) out.push(walk.currentNode.nodeValue);
    return clean(out.join(" "));
  };

  // A section's headings: its h3s, settings, notes, and paragraphs that start
  // with a bold name ending in a period, like "Core settings."
  const heads = (s) => [...s.querySelectorAll("h3, .rows dt, .note strong, p > b:first-child")].filter(
    (h) => h.tagName !== "B" || (h.parentElement.firstChild === h && /\.$/.test(h.textContent.trim())),
  );
  // Headings get ids here, the same way on both pages, so a result can link to them.
  const docIds = (doc) => {
    doc.querySelectorAll(".doc section").forEach((s) => {
      heads(s).forEach((h, i) => { if (!h.id) h.id = `${s.id}-${i}`; });
    });
  };
  const versionIds = (doc) => {
    doc.querySelectorAll(".versions > li").forEach((li) => {
      const v = clean(li.querySelector("h3")?.textContent ?? "");
      if (v && !li.id) li.id = `v${v.replace(/\./g, "-")}`;
    });
  };
  if (onDocs) docIds(document);
  else versionIds(document);
  // A link from the other page may point at an id that only exists now.
  if (location.hash) document.getElementById(decodeURIComponent(location.hash.slice(1)))?.scrollIntoView();

  const page = async (url) => new DOMParser().parseFromString(await (await fetch(url)).text(), "text/html");

  const fromHome = (doc) => {
    const out = [];
    doc.querySelectorAll(".features .grid li").forEach((li) => {
      const title = clean(li.querySelector("strong")?.textContent ?? "");
      if (title) out.push({ group: "Leonida", title, place: "Features", text: text(li.querySelector("p") ?? li), url: `${root}#features`, icon: ICON.hash });
    });
    for (const [sel, url] of [[".screens", "#screens"], [".connects", "#connects"]]) {
      const s = doc.querySelector(sel);
      if (s) out.push({ group: "Leonida", title: clean(s.querySelector("h2").textContent), place: "Home", text: text(s), url: root + url, icon: ICON.hash });
    }
    versionIds(doc);
    doc.querySelectorAll(".versions > li").forEach((li, i) => {
      const v = clean(li.querySelector("h3")?.textContent ?? "");
      // The page shows the newest three; older ones open on GitHub.
      const url = i < 3 ? `${root}#${li.id}` : `https://github.com/Parsa3323/Leonida/releases/tag/v${v}`;
      if (v) out.push({ group: "Changelog", title: `Leonida ${v}`, place: "Changelog", text: text(li.querySelector("ul") ?? li), url, icon: ICON.version });
    });
    return out;
  };

  const fromDocs = (doc) => {
    docIds(doc);
    const out = [];
    for (const s of doc.querySelectorAll(".doc section")) {
      const h2 = s.querySelector("h2");
      if (!h2) continue;
      const title = clean(h2.textContent);
      out.push({ group: "Docs", title, place: "Docs", text: text(s), url: `${root}docs/#${s.id}`, icon: ICON.doc });
      heads(s).forEach((h) => {
        const name = clean(h.firstChild?.textContent || h.textContent).replace(/^"|"$/g, "").replace(/\.$/, "");
        // A heading's text runs to the next heading; a setting's or a paragraph's is its own.
        let t = "";
        if (h.tagName !== "H3") t = text(h.parentElement);
        else for (let n = h.nextElementSibling; n && n.tagName !== "H3"; n = n.nextElementSibling) t += " " + text(n);
        out.push({ group: "Docs", title: name, place: title, text: clean(t), url: `${root}docs/#${h.id}`, icon: ICON.doc });
      });
    }
    return out;
  };

  const download = document.getElementById("download-top")?.href || "https://github.com/Parsa3323/Leonida/releases/latest";
  const fixed = [
    { group: "Go to", title: "Home", words: "leonida start", url: root, icon: ICON.home },
    { group: "Go to", title: "Features", words: "what it does", url: `${root}#features`, icon: ICON.hash },
    { group: "Go to", title: "Changelog", words: "versions new release", url: `${root}#changelog`, icon: ICON.version },
    { group: "Go to", title: "Docs", words: "help guide how", url: `${root}docs/`, icon: ICON.doc },
    { group: "Links", title: "Download Leonida", words: "install windows macos linux android apk exe dmg appimage", url: download, icon: ICON.download },
    { group: "Links", title: "All releases", words: "versions download older", url: "https://github.com/Parsa3323/Leonida/releases", icon: ICON.out },
    { group: "Links", title: "GitHub", words: "source code repository issues", url: "https://github.com/Parsa3323/Leonida", icon: ICON.out },
  ];

  let all = null;
  const load = async () => {
    if (all) return;
    const here = onDocs ? fromDocs(document) : fromHome(document);
    let there = [];
    try {
      there = onDocs ? fromHome(await page(root)) : fromDocs(await page(`${root}docs/`));
    } catch {
      // Offline or opened from a file: this page alone is still searched.
    }
    all = [...fixed, ...here, ...there];
    draw();
  };

  // How well `query` matches `t`: higher is better, 0 is no match.
  const score = (q, t) => {
    t = t.toLowerCase();
    if (!t) return 0;
    if (t === q) return 100;
    if (t.startsWith(q)) return 80 - Math.min(t.length - q.length, 30) / 10;
    if (t.split(/[\s\-_.@/]+/).some((w) => w.startsWith(q))) return 60;
    if (t.includes(q)) return 40;
    return 0;
  };
  const rank = (r, q, words) => {
    const named = Math.max(score(q, r.title), score(q, r.words ?? "") * 0.6, score(q, r.place ?? "") * 0.3);
    if (named) return named + (r.group === "Docs" && r.place === "Docs" ? 2 : 0);
    // Every word somewhere in the text.
    const body = `${r.title} ${r.text ?? ""}`.toLowerCase();
    if (!words.length || !words.every((w) => body.includes(w))) return 0;
    return 12 + words.filter((w) => r.title.toLowerCase().includes(w)).length * 4 + (body.includes(q) ? 6 : 0) - (r.place === "Docs" ? 1 : 0) - (r.group === "Changelog" ? 3 : 0);
  };

  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const bold = (s, words) => {
    let out = esc(s);
    for (const w of words) out = out.replace(new RegExp(`(${esc(w).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})`, "gi"), "<b>$1</b>");
    return out;
  };

  // The window, made once.
  const box = document.createElement("div");
  box.className = "palette-backdrop";
  box.hidden = true;
  box.innerHTML = `
    <div class="palette" role="dialog" aria-modal="true" aria-label="Search">
      <div class="palette-input">
        ${ICON.search}
        <span class="palette-field">
          <span class="palette-ghost" aria-hidden="true"><span></span></span>
          <input type="text" placeholder="Search the site and the docs" spellcheck="false" autocomplete="off" role="combobox" aria-expanded="true" aria-controls="palette-results">
        </span>
        <kbd class="key palette-tab" hidden>Tab</kbd>
      </div>
      <ul class="palette-results" id="palette-results" role="listbox"></ul>
      <footer class="palette-foot">
        <span><kbd class="key">↑</kbd><kbd class="key">↓</kbd> Move</span>
        <span><kbd class="key">Enter</kbd> Open</span>
        <span><kbd class="key">Tab</kbd> Complete</span>
        <span><kbd class="key">Esc</kbd> Close</span>
      </footer>
    </div>`;
  document.body.append(box);
  const input = box.querySelector("input");
  const list = box.querySelector(".palette-results");
  const ghost = box.querySelector(".palette-ghost");
  const tab = box.querySelector(".palette-tab");

  let shown = [];
  let at = 0;
  let rest = "";

  const draw = () => {
    const q = input.value.trim().toLowerCase();
    const words = q.split(/\s+/).filter(Boolean);
    const pool = all ?? fixed;
    shown = !q
      ? pool.filter((r) => r.group === "Go to" || r.group === "Links")
      : pool
          .map((r) => ({ r, s: rank(r, q, words) }))
          .filter((x) => x.s > 0)
          .sort((a, b) => b.s - a.s)
          .slice(0, 12)
          .map((x) => x.r);
    // After the best match, results stay together in their groups.
    if (q && shown.length > 2) {
      const order = [...new Set(shown.slice(1).map((r) => r.group))];
      shown = [shown[0], ...order.flatMap((g) => shown.slice(1).filter((r) => r.group === g))];
    }
    at = Math.min(at, Math.max(shown.length - 1, 0));

    const best = shown[0];
    rest = input.value && best && best.title.toLowerCase().startsWith(input.value.toLowerCase()) ? best.title.slice(input.value.length) : "";
    ghost.firstChild.textContent = input.value;
    ghost.lastChild !== ghost.firstChild && ghost.lastChild.remove();
    ghost.append(rest);
    tab.hidden = !rest;

    let html = "";
    let group = "";
    shown.forEach((r, i) => {
      const g = q ? (i === 0 ? "Best match" : r.group) : r.group;
      if (g !== group) {
        html += `${group ? "</ul></li>" : ""}<li role="presentation"><span class="palette-group">${g}</span><ul role="presentation">`;
        group = g;
      }
      // Where in its text it matched, when the name alone doesn't say.
      let snip = "";
      if (q && r.text && !words.every((w) => r.title.toLowerCase().includes(w))) {
        const lower = r.text.toLowerCase();
        const hit = words.map((w) => lower.indexOf(w)).filter((n) => n >= 0).sort((a, b) => a - b)[0] ?? 0;
        const from = Math.max(0, hit - 40);
        snip = `<span class="palette-snip">${bold((from ? "…" : "") + r.text.slice(from, from + 140), words)}…</span>`;
      }
      const place = r.place && r.place !== r.title ? `<small>${esc(r.place)}</small>` : "";
      html += `<li role="presentation"><a class="palette-item" href="${esc(r.url)}" role="option" id="palette-${i}" data-i="${i}" aria-selected="${i === at}" tabindex="-1">
        ${r.icon}<span class="palette-name"><span>${bold(r.title, q ? words : [])}</span>${place}${snip}</span>${ICON.enter}</a></li>`;
    });
    if (group) html += "</ul></li>";
    if (!shown.length) html = `<li class="palette-none">${all ? `Nothing matches “${esc(input.value.trim())}”` : "Loading the docs…"}</li>`;
    list.innerHTML = html;
    input.setAttribute("aria-activedescendant", shown.length ? `palette-${at}` : "");
  };

  const select = (i) => {
    at = i;
    list.querySelectorAll(".palette-item").forEach((a) => a.setAttribute("aria-selected", String(+a.dataset.i === at)));
    list.querySelector(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" });
    input.setAttribute("aria-activedescendant", `palette-${at}`);
  };

  let before = null;
  const open = () => {
    if (!box.hidden) return;
    before = document.activeElement;
    box.hidden = false;
    document.documentElement.classList.add("palette-open");
    input.value = "";
    at = 0;
    draw();
    input.focus();
    load();
  };
  const close = () => {
    if (box.hidden) return;
    box.hidden = true;
    document.documentElement.classList.remove("palette-open");
    before?.focus?.();
  };
  const go = (r) => {
    if (!r) return;
    close();
    const url = new URL(r.url, location.href);
    if (url.origin !== location.origin) { location.href = url.href; return; }
    if (url.pathname === location.pathname && url.hash) {
      history.pushState(null, "", url.hash);
      document.getElementById(decodeURIComponent(url.hash.slice(1)))?.scrollIntoView({ behavior: "smooth" });
      dispatchEvent(new HashChangeEvent("hashchange"));
    } else location.href = url.href;
  };

  input.addEventListener("input", () => { at = 0; draw(); });
  input.addEventListener("keydown", (e) => {
    const n = shown.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (n) select((at + (e.key === "ArrowDown" ? 1 : -1) + n) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      go(shown[at]);
    } else if ((e.key === "Tab" || (e.key === "ArrowRight" && input.selectionStart === input.value.length)) && rest) {
      e.preventDefault();
      input.value = shown[0].title;
      draw();
    } else if (e.key === "Tab") {
      e.preventDefault();
    } else if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  });
  list.addEventListener("mousemove", (e) => {
    const a = e.target.closest(".palette-item");
    if (a && +a.dataset.i !== at) select(+a.dataset.i);
  });
  list.addEventListener("click", (e) => {
    const a = e.target.closest(".palette-item");
    if (!a || e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    go(shown[+a.dataset.i]);
  });
  box.addEventListener("mousedown", (e) => { if (e.target === box) close(); });

  document.querySelectorAll(".search-open").forEach((b) => {
    b.querySelector(".key")?.replaceChildren(isMac ? "⌘K" : "Ctrl K");
    b.addEventListener("click", open);
  });
  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) || document.activeElement?.isContentEditable;
    if ((e.key === "k" || e.key === "K") && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      box.hidden ? open() : close();
    } else if (e.key === "/" && !typing && box.hidden) {
      e.preventDefault();
      open();
    }
  });
})();
