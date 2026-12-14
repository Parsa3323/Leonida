// Mark the section being read in the contents, and fold the contents on phones.
const links = [...document.querySelectorAll(".toc a")];
const byId = new Map(links.map((a) => [a.getAttribute("href").slice(1), a]));
const sections = [...document.querySelectorAll(".doc section")];
// The section being read is the last one whose heading has passed the bars at the top.
const mark = () => {
  const line = window.innerWidth > 900 ? 120 : 160;
  const end = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4;
  const top = end ? sections.at(-1) : sections.filter((s) => s.getBoundingClientRect().top <= line).pop();
  links.forEach((a) => a.classList.toggle("current", !!top && byId.get(top.id) === a));
  // On phones the contents bar names the section.
  const here = document.querySelector(".toc-toggle .here");
  if (here) here.textContent = top ? byId.get(top.id)?.textContent ?? "" : "";
};
addEventListener("scroll", mark, { passive: true });
addEventListener("resize", mark);
mark();

const toc = document.querySelector(".toc");
document.addEventListener("click", (e) => {
  if (toc.classList.contains("open") && !toc.contains(e.target)) {
    toc.classList.remove("open");
    toggle.setAttribute("aria-expanded", "false");
  }
});
const toggle = document.querySelector(".toc-toggle");
toggle.addEventListener("click", () => {
  const open = toc.classList.toggle("open");
  toggle.setAttribute("aria-expanded", String(open));
});
links.forEach((a) => a.addEventListener("click", () => {
  toc.classList.remove("open");
  toggle.setAttribute("aria-expanded", "false");
}));

// Search: every section and heading of the page, matched word by word.
const input = document.getElementById("search");
const results = document.getElementById("results");
const clean = (s) => s.replace(/\s+/g, " ").trim();
const entries = [];
for (const s of sections) {
  const h2 = s.querySelector("h2");
  if (!h2) continue;
  const title = clean(h2.textContent);
  entries.push({ id: s.id, title, place: "", text: clean(s.innerText) });
  s.querySelectorAll("h3, .rows dt, .note strong").forEach((h, i) => {
    const name = clean(h.firstChild?.textContent || h.textContent).replace(/^"|"$/g, "");
    if (!h.id) h.id = `${s.id}-${i}`;
    // A heading's text runs to the next heading; a setting's is its own row.
    let text = "";
    if (h.tagName === "DT" || h.tagName === "STRONG") text = h.parentElement.innerText;
    else for (let n = h.nextElementSibling; n && n.tagName !== "H3"; n = n.nextElementSibling) text += " " + n.innerText;
    entries.push({ id: h.id, title: name, place: title, text: clean(text) });
  });
}
const escape = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const highlight = (s, words) => {
  let out = escape(s);
  for (const w of words) out = out.replace(new RegExp(`(${escape(w).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})`, "gi"), "<mark>$1</mark>");
  return out;
};
let picked = 0;
let found = [];
const show = () => {
  const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) {
    results.hidden = true;
    input.setAttribute("aria-expanded", "false");
    return;
  }
  found = entries
    .map((e) => {
      const t = e.title.toLowerCase();
      const all = `${t} ${e.text.toLowerCase()}`;
      if (!words.every((w) => all.includes(w))) return null;
      const score = words.reduce((n, w) => n + (t.startsWith(w) ? 6 : t.includes(w) ? 4 : 0), 0) + (e.place ? 0 : 1);
      return { e, score };
    })
    .filter(Boolean)
    .sort((a, b) => b.score - a.score)
    .slice(0, 8)
    .map((r) => r.e);
  picked = 0;
  results.innerHTML = found.length
    ? found
        .map((e, i) => {
          const at = Math.max(0, e.text.toLowerCase().indexOf(words[0]) - 40);
          const bit = (at ? "…" : "") + e.text.slice(at, at + 120) + "…";
          const place = e.place ? `<span class="r-place">${escape(e.place)}</span>` : "";
          return `<li role="option" aria-selected="${i === 0}"><a href="#${e.id}"><span class="r-title">${highlight(e.title, words)}</span>${place}<span class="r-text">${highlight(bit, words)}</span></a></li>`;
        })
        .join("")
    : `<li class="r-none">Nothing matches “${escape(input.value.trim())}”</li>`;
  results.hidden = false;
  input.setAttribute("aria-expanded", "true");
};
const pick = (i) => {
  const items = [...results.querySelectorAll("[role=option]")];
  if (!items.length) return;
  picked = (i + items.length) % items.length;
  items.forEach((li, n) => li.setAttribute("aria-selected", String(n === picked)));
  items[picked].scrollIntoView({ block: "nearest" });
};
const close = () => {
  results.hidden = true;
  input.setAttribute("aria-expanded", "false");
  toc.classList.remove("searching");
};
input.addEventListener("input", show);
input.addEventListener("focus", () => {
  toc.classList.add("searching");
  toc.classList.remove("open");
  if (input.value) show();
});
input.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") { e.preventDefault(); pick(picked + 1); }
  else if (e.key === "ArrowUp") { e.preventDefault(); pick(picked - 1); }
  else if (e.key === "Enter" && found[picked]) { e.preventDefault(); location.hash = found[picked].id; close(); input.blur(); }
  else if (e.key === "Escape") { input.value = ""; close(); input.blur(); }
});
results.addEventListener("click", (e) => {
  if (e.target.closest("a")) { close(); input.blur(); }
});
document.addEventListener("click", (e) => {
  if (!e.target.closest(".search")) close();
});
document.addEventListener("keydown", (e) => {
  if ((e.key === "/" || (e.key === "k" && (e.ctrlKey || e.metaKey))) && document.activeElement !== input) {
    e.preventDefault();
    input.focus();
  }
});
