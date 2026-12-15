// One search for the whole site, ranked like the panel's: the home page, every
// part of the docs, the changelog and the links, from the search box on either page.
(() => {
  const root = document.currentScript.dataset.root || "./";
  const onDocs = document.body.classList.contains("docs-page");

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
    boxes.forEach((b) => b.draw());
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
    if (!q) return { q, words, shown: [] };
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
    if (url.pathname === location.pathname && url.hash) {
      history.pushState(null, "", url.hash);
      document.getElementById(decodeURIComponent(url.hash.slice(1)))?.scrollIntoView({ behavior: "smooth" });
      dispatchEvent(new HashChangeEvent("hashchange"));
    } else location.href = url.href;
  };

  // Each search box on the page: an input with the list under it.
  const boxes = [...document.querySelectorAll(".search")].map((wrap, n) => {
    const input = wrap.querySelector("input");
    const results = wrap.querySelector(".results");
    const toc = wrap.closest(".toc");
    // The rest of the best match's name, shown faintly after what's typed.
    const ghost = document.createElement("span");
    ghost.className = "search-ghost";
    ghost.setAttribute("aria-hidden", "true");
    ghost.innerHTML = "<span></span>";
    input.after(ghost);
    let shown = [];
    let at = 0;
    let rest = "";

    const draw = () => {
      if (document.activeElement !== input && !wrap.contains(document.activeElement)) return;
      const found = find(input.value);
      shown = found.shown;
      at = Math.min(at, Math.max(shown.length - 1, 0));
      const best = shown[0];
      rest = input.value && best && best.title.toLowerCase().startsWith(input.value.toLowerCase()) ? best.title.slice(input.value.length) : "";
      ghost.firstChild.textContent = input.value;
      while (ghost.childNodes.length > 1) ghost.lastChild.remove();
      ghost.append(rest);
      wrap.classList.toggle("completing", !!rest);
      if (!found.q) { close(false); return; }

      let html = "";
      let group = "";
      shown.forEach((r, i) => {
        const g = i === 0 ? "Best match" : r.group;
        if (g !== group) { html += `<li class="r-group" role="presentation">${g}</li>`; group = g; }
        // Where in its text it matched, when the name alone doesn't say.
        let snip = "";
        const title = r.title.toLowerCase();
        if (r.text && !found.words.every((w) => has(title, w))) {
          const lower = r.text.toLowerCase();
          const hit = found.words.map((w) => lower.indexOf(w)).filter((x) => x >= 0).sort((a, b) => a - b)[0] ?? 0;
          const from = Math.max(0, hit - 40);
          snip = `<span class="r-text">${bold((from ? "…" : "") + r.text.slice(from, from + 140), found.words)}…</span>`;
        }
        const place = r.place && r.place !== r.title ? `<span class="r-place">${esc(r.place)}</span>` : "";
        html += `<li role="option" id="r${n}-${i}" aria-selected="${i === at}"><a href="${esc(r.url)}" data-i="${i}" tabindex="-1">${r.icon}<span class="r-body"><span class="r-title">${bold(r.title, found.words)}</span>${place}${snip}</span></a></li>`;
      });
      if (!shown.length) html = `<li class="r-none">${all ? `Nothing matches “${esc(input.value.trim())}”` : "Loading…"}</li>`;
      else html += `<li class="r-keys" role="presentation"><span><kbd>↑</kbd><kbd>↓</kbd> Move</span><span><kbd>Enter</kbd> Open</span>${rest ? "<span><kbd>Tab</kbd> Complete</span>" : ""}<span><kbd>Esc</kbd> Close</span></li>`;
      results.innerHTML = html;
      results.hidden = false;
      results.scrollTop = 0;
      input.setAttribute("aria-expanded", "true");
      input.setAttribute("aria-activedescendant", shown.length ? `r${n}-${at}` : "");
    };

    const pick = (i) => {
      if (!shown.length) return;
      at = (i + shown.length) % shown.length;
      results.querySelectorAll("[role=option]").forEach((li, k) => li.setAttribute("aria-selected", String(k === at)));
      results.querySelector(`#r${n}-${at}`)?.scrollIntoView({ block: "nearest" });
      input.setAttribute("aria-activedescendant", `r${n}-${at}`);
    };

    const close = (leave = true) => {
      results.hidden = true;
      input.setAttribute("aria-expanded", "false");
      if (leave) {
        wrap.classList.remove("open");
        toc?.classList.remove("searching");
      }
    };

    input.addEventListener("input", () => { at = 0; draw(); });
    input.addEventListener("focus", () => {
      wrap.classList.add("open");
      toc?.classList.add("searching");
      toc?.classList.remove("open");
      load();
      if (input.value) draw();
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") { e.preventDefault(); pick(at + 1); }
      else if (e.key === "ArrowUp") { e.preventDefault(); pick(at - 1); }
      else if (e.key === "Enter" && shown[at]) { e.preventDefault(); const r = shown[at]; close(); input.blur(); go(r); }
      else if ((e.key === "Tab" || (e.key === "ArrowRight" && input.selectionStart === input.value.length)) && rest) {
        e.preventDefault();
        input.value = shown[0].title;
        at = 0;
        draw();
      } else if (e.key === "Escape") { input.value = ""; draw(); close(); input.blur(); }
    });
    results.addEventListener("mousemove", (e) => {
      const a = e.target.closest("a[data-i]");
      if (a && +a.dataset.i !== at) pick(+a.dataset.i);
    });
    results.addEventListener("click", (e) => {
      const a = e.target.closest("a[data-i]");
      if (!a || e.ctrlKey || e.metaKey || e.shiftKey) return;
      e.preventDefault();
      close();
      input.blur();
      go(shown[+a.dataset.i]);
    });
    // The list keeps focus inside while it's used, and closes when you leave.
    results.addEventListener("mousedown", (e) => e.preventDefault());
    input.addEventListener("blur", () => setTimeout(() => { if (!wrap.contains(document.activeElement)) close(); }, 0));
    return { draw, input };
  });

  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement?.tagName) || document.activeElement?.isContentEditable;
    if (((e.key === "k" || e.key === "K") && (e.ctrlKey || e.metaKey)) || (e.key === "/" && !typing)) {
      // The box people can see: the sidebar's in the docs, the bar's at home.
      const b = boxes.find((x) => x.input.offsetParent !== null) ?? boxes[0];
      if (!b) return;
      e.preventDefault();
      b.input.focus();
      b.input.select();
    }
  });
})();
