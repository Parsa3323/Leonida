// The docs' search, made like the panel's: every part of the docs, the home
// page, the changelog and the links, in a box over the page.
(() => {
  const root = new URL(document.currentScript.dataset.root || "./", location.href).href;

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
  docIds(document);
  addEventListener("docs", () => docIds(document));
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
      out.push({ group: "Docs", title, place: "Docs", text: text(s), url: `${root}docs/${s.dataset.page}/`, icon: ICON.doc });
      heads(s).forEach((h) => {
        const name = clean(h.firstChild?.textContent || h.textContent).replace(/^"|"$/g, "").replace(/\.$/, "");
        // A heading's text runs to the next heading; a setting's or a paragraph's is its own.
        let t = "";
        if (h.tagName !== "H3") t = text(h.parentElement);
        else for (let n = h.nextElementSibling; n && n.tagName !== "H3"; n = n.nextElementSibling) t += " " + text(n);
        out.push({ group: "Docs", title: name, place: title, text: clean(t), url: `${root}docs/${s.dataset.page}/#${h.id}`, icon: ICON.doc });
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

  // Shown before anything is typed.
  const start = [
    ...[["Install", "install"], ["Add servers", "add"], ["Connect", "connect"], ["Leonida on Android", "android"], ["Settings", "settings"], ["Leonida Panel", "panel"], ["When something goes wrong", "problems"]]
      .map(([title, page]) => ({ group: "Go to", title, url: `${root}docs/${page}/`, icon: ICON.doc })),
    ...fixed.filter((r) => r.group === "Links"),
  ];

  let all = null;
  const load = async () => {
    if (all) return;
    // Every page of the docs is read from the one that has them all.
    const read = (url, from) => page(url).then(from).catch(() => []);
    const [home, docs] = await Promise.all([read(root, fromHome), read(`${root}docs/all/`, fromDocs)]);
    all = [...fixed, ...home, ...docs];
    draw();
  };

  // How well `q` matches `t`: higher is better, 0 is no match.
  const score = (q, t) => {
    t = t.toLowerCase();
    if (!t || !q) return 0;
    if (t === q) return 100;
    if (t.startsWith(q)) return 80 - Math.min(t.length - q.length, 30) / 10;
    if (t.split(/[\s\-_.@/()]+/).some((w) => w.startsWith(q))) return 60;
    if (t.includes(q)) return 40;
    return 0;
  };
  // A word, also found as its plural or without one: "server" finds "servers".
  const forms = (w) => [w, w.endsWith("s") && w.length > 3 ? w.slice(0, -1) : `${w}s`];
  const has = (body, w) => forms(w).some((f) => body.includes(f));
  // Letters in order, like "hystra" for Hysteria, for slips while typing.
  const loose = (q, t) => {
    if (q.length < 4) return false;
    let i = 0;
    for (const ch of t.toLowerCase()) if (ch === q[i]) i++;
    return i === q.length;
  };
  const rank = (r, q, words) => {
    const named = Math.max(score(q, r.title), score(q, r.words ?? "") * 0.6, score(q, r.place ?? "") * 0.3);
    if (named) return named + (r.place === "Docs" ? 2 : 0);
    // Every word somewhere in its name or text.
    const body = `${r.title} ${r.words ?? ""} ${r.text ?? ""}`.toLowerCase();
    if (words.length && words.every((w) => has(body, w))) {
      const inTitle = words.filter((w) => has(r.title.toLowerCase(), w)).length;
      return 12 + inTitle * 4 + (body.includes(q) ? 6 : 0) - (r.place === "Docs" ? 1 : 0) - (r.group === "Changelog" ? 3 : 0);
    }
    return loose(q.replace(/\s+/g, ""), r.title) ? 8 : 0;
  };

  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const bold = (s, words) => {
    let out = esc(s);
    const any = words.filter((w) => w.length > 1).map((w) => esc(w).replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (any.length) out = out.replace(new RegExp(`(${any.join("|")})`, "gi"), "<b>$1</b>");
    return out;
  };

  const find = (value) => {
    const q = value.trim().toLowerCase();
    const words = q.split(/\s+/).filter(Boolean);
    if (!q) return { q, words, shown: start };
    let shown = (all ?? fixed)
      .map((r) => ({ r, s: rank(r, q, words) }))
      .filter((x) => x.s > 0)
      .sort((a, b) => b.s - a.s)
      .slice(0, 12)
      .map((x) => x.r);
    // After the best match, results stay together in their groups.
    if (shown.length > 2) {
      const order = [...new Set(shown.slice(1).map((r) => r.group))];
      shown = [shown[0], ...order.flatMap((g) => shown.slice(1).filter((r) => r.group === g))];
    }
    return { q, words, shown };
  };

  const go = (r) => {
    const url = new URL(r.url, location.href);
    if (url.origin !== location.origin) { location.href = url.href; return; }
    if (window.GO?.(url.href, true)) return;
    if (url.pathname === location.pathname && url.hash) {
      history.pushState(null, "", url.hash);
      document.getElementById(decodeURIComponent(url.hash.slice(1)))?.scrollIntoView({ behavior: "smooth" });
      dispatchEvent(new HashChangeEvent("hashchange"));
    } else location.href = url.href;
  };

  const opener = document.querySelector(".search-open");
  const mac = /Mac|iPhone|iPad/.test(navigator.platform);
  if (mac) opener.querySelector("kbd").textContent = "⌘K";
  const box = document.createElement("dialog");
  box.className = "search-box";
  box.setAttribute("aria-label", "Search");
  box.innerHTML = `<div class="search-input">${ICON.search}<span class="search-field"><span class="search-ghost" aria-hidden="true"><span></span></span><input placeholder="Search pages, settings and versions" aria-label="Search" spellcheck="false" autocomplete="off" role="combobox" aria-expanded="true" aria-controls="search-results"></span><kbd class="key" hidden>Tab</kbd></div>
    <ul class="search-results" id="search-results" role="listbox" aria-label="Results"></ul>
    <footer class="search-foot"><span><kbd class="key">↑</kbd><kbd class="key">↓</kbd> Move</span><span><kbd class="key">Enter</kbd> Open</span><span><kbd class="key">Tab</kbd> Complete</span><span><kbd class="key">Esc</kbd> Close</span></footer>`;
  document.body.append(box);
  const input = box.querySelector("input"), list = box.querySelector("ul"), ghost = box.querySelector(".search-ghost"), tab = box.querySelector(".search-input .key");
  let shown = [], at = 0, rest = "";

  const pick = (i, scroll = true) => {
    at = i;
    list.querySelectorAll("[role=option]").forEach((li, k) => li.setAttribute("aria-selected", String(k === at)));
    const li = document.getElementById(`search-${at}`);
    if (scroll) li?.scrollIntoView({ block: "nearest" });
    if (li) input.setAttribute("aria-activedescendant", li.id);
    else input.removeAttribute("aria-activedescendant");
  };
  const draw = () => {
    const found = find(input.value);
    shown = found.shown;
    const best = shown[0];
    // The rest of the best match's name, shown faintly after what's typed.
    rest = input.value && best && best.title.toLowerCase().startsWith(input.value.toLowerCase()) ? best.title.slice(input.value.length) : "";
    ghost.firstChild.textContent = input.value;
    while (ghost.childNodes.length > 1) ghost.lastChild.remove();
    ghost.append(rest);
    tab.hidden = !rest;
    let html = "", group = "";
    shown.forEach((r, i) => {
      const g = found.q && i === 0 ? "Best match" : r.group;
      if (g !== group) html += `<li class="search-group" role="presentation">${g}</li>`;
      group = g;
      // Where in its text it matched, when the name alone doesn't say.
      let sub = r.place && r.place !== r.title ? esc(r.place) : "";
      const title = r.title.toLowerCase();
      if (r.text && !found.words.every((w) => has(title, w))) {
        const lower = r.text.toLowerCase();
        const hit = found.words.map((w) => lower.indexOf(w)).filter((x) => x >= 0).sort((a, b) => a - b)[0] ?? 0;
        const from = hit > 24 ? r.text.indexOf(" ", hit - 24) + 1 : 0;
        sub += `${sub ? " · " : ""}${bold((from ? "…" : "") + r.text.slice(from, from + 110), found.words)}`;
      }
      html += `<li role="option" id="search-${i}" aria-selected="false"><a href="${esc(r.url)}" data-i="${i}" tabindex="-1">${r.icon}<span class="search-name"><span>${esc(r.title)}</span>${sub ? `<small>${sub}</small>` : ""}</span>${ICON.enter.replace("<svg", '<svg class="search-enter"')}</a></li>`;
    });
    list.innerHTML = html || `<li class="search-none">${all ? `Nothing matches “${esc(input.value.trim())}”` : "Loading…"}</li>`;
    pick(Math.min(at, Math.max(shown.length - 1, 0)), false);
  };
  const open = () => {
    if (box.open) return;
    input.value = "";
    at = 0;
    box.showModal();
    input.focus();
    draw();
    list.scrollTop = 0;
    load();
  };
  const run = (r) => {
    if (!r) return;
    box.close();
    go(r);
  };

  opener.addEventListener("click", open);
  input.addEventListener("input", () => { at = 0; draw(); list.scrollTop = 0; });
  input.addEventListener("keydown", (e) => {
    const n = shown.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (n) pick((at + (e.key === "ArrowDown" ? 1 : -1) + n) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(shown[at]);
    } else if (e.key === "Tab" || (e.key === "ArrowRight" && rest && input.selectionStart === input.value.length)) {
      e.preventDefault();
      if (!rest) return;
      input.value = shown[0].title;
      at = 0;
      draw();
    }
  });
  list.addEventListener("mousemove", (e) => {
    const a = e.target.closest("a[data-i]");
    if (a && +a.dataset.i !== at) pick(+a.dataset.i, false);
  });
  list.addEventListener("click", (e) => {
    const a = e.target.closest("a[data-i]");
    if (!a || e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    run(shown[+a.dataset.i]);
  });
  // The dark around the box closes it.
  box.addEventListener("mousedown", (e) => {
    if (e.target !== box) return;
    const b = box.getBoundingClientRect();
    if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) box.close();
  });

  document.addEventListener("keydown", (e) => {
    // The home page has no search.
    if (!opener.isConnected) return;
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) || document.activeElement?.isContentEditable;
    if ((e.key.toLowerCase() === "k" && (e.ctrlKey || e.metaKey)) || (e.key === "/" && !typing)) {
      e.preventDefault();
      open();
    }
  });
})();
