// Makes the docs' pages out of docs.html, where all of their text is.
// Run after changing it: node docs/_src/build.mjs
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const DOCS = join(dirname(fileURLToPath(import.meta.url)), ".."), SITE = join(DOCS, "..");
const V = { style: 10, docs: 24, js: 19, search: 5, go: 1 };
const source = readFileSync(join(DOCS, "_src/docs.html"), "utf8").replace(/\r\n/g, "\n");
const plain = (h) => h.replace(/<[^>]+>/g, "").replace(/\s+/g, " ").trim();
const attr = (s) => s.replace(/"/g, "&quot;");
const slugOf = (id) => id.replace(/^a-/, "android-").replace(/^s-/, "settings-");

// The contents: groups, and the pages in each.
const groups = [];
for (const m of source.match(/<ol id="toc-list">([\s\S]*?)<\/ol>/)[1].matchAll(/<li class="toc-group">(.*?)<\/li>|<li><a href="#(.*?)">(.*?)<\/a><\/li>/g)) {
  if (m[1]) groups.push({ name: m[1], pages: [] });
  else groups.at(-1).pages.push({ id: m[2], slug: slugOf(m[2]), label: m[3], group: groups.at(-1).name });
}
const pages = groups.flatMap((g) => g.pages), bySection = new Map(pages.map((p) => [p.id, p]));
const where = new Map(); // which page every other id is on
for (const [, id, cls, body] of source.matchAll(/<section id="([^"]+)"([^>]*)>\n?([\s\S]*?)<\/section>/g)) {
  const p = bySection.get(id);
  if (!p) throw new Error(`${id} isn't in the contents`);
  p.cls = cls;
  p.title = body.match(/<h2>([\s\S]*?)<\/h2>/)[1];
  p.heads = [];
  const used = new Set();
  p.body = body.replace(/<h3([^>]*)>([\s\S]*?)<\/h3>/g, (_, rest, text) => {
    let h = rest.match(/ id="([^"]+)"/)?.[1] ?? plain(text).toLowerCase().replace(/&amp;/g, "and").replace(/&\w+;|['’]/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
    while (used.has(h)) h += "-2";
    used.add(h);
    p.heads.push({ id: h, text });
    return `<h3 id="${h}"${rest.replace(/ id="[^"]+"/, "")}>${text}</h3>`;
  });
  for (const [, other] of p.body.matchAll(/ id="([^"]+)"/g)) if (!where.has(other)) where.set(other, p);
  const say = plain(p.body.match(/<p>([\s\S]*?)<\/p>/)?.[1] ?? p.title);
  p.about = say.length <= 155 ? say : `${say.slice(0, 155).replace(/\s+\S*$/, "")}…`;
}
for (const p of pages) if (!p.body) throw new Error(`${p.id} has no text`);

/** The text's links and pictures, as seen from docs/<page>/. */
const moved = (html, me) =>
  html.replace(/(src|href)="\.\.\/(?!\.)/g, '$1="../../').replace(/href="#([^"]+)"/g, (_, id) => {
    const p = bySection.get(id) ?? where.get(id);
    if (!p) throw new Error(`nothing is called ${id}`);
    const hash = bySection.has(id) ? "" : `#${id}`;
    return `href="${p === me && hash ? hash : `../${p.slug}/${hash}`}"`;
  });

const CHEVRON = '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6"/></svg>';
const contents = (me, up) =>
  groups.map((g) => `        <details open>
          <summary>${g.name}${CHEVRON}</summary>
          <ol>
${g.pages.map((p) => `            <li><a href="${up}${p.slug}/"${p === me ? ' class="current" aria-current="page"' : ""}>${p.label}</a></li>`).join("\n")}
          </ol>
        </details>`).join("\n");

const HEAD = source.slice(0, source.indexOf("<body"));
const page = ({ me, up, url, title, about, article, rail = "", index = true, extra = "" }) => {
  const site = `${up}../`;
  let head = HEAD
    .replace(/<title>.*?<\/title>/, `<title>${title}</title>`)
    .replace(/(<meta (?:name|property)="(?:description|og:description|twitter:description)" content=")[^"]*/g, `$1${attr(about)}`)
    .replace(/(<meta (?:name|property)="(?:og:title|twitter:title)" content=")[^"]*/g, `$1${attr(plain(title))}`)
    .replace(/(<link rel="canonical" href="|<meta property="og:url" content=")[^"]*/g, `$1${url}`)
    .replace(/<link rel="stylesheet"[^>]*>\n\s*<link rel="stylesheet"[^>]*>/, `<link rel="stylesheet" href="${site}style.css?v=${V.style}">\n  <link rel="stylesheet" href="${up}docs.css?v=${V.docs}">`)
    .replace('href="../fonts/', `href="${site}fonts/`);
  head = head.replace(/<meta name="robots"[^>]*>/, `<meta name="robots" content="${index ? "index, follow, max-image-preview:large" : "noindex, follow"}">`);
  const trail = [{ name: "Leonida", item: "https://leonidaclient.cv/" }, { name: "Docs", item: "https://leonidaclient.cv/docs/" }, ...(me ? [{ name: plain(me.title), item: url }] : [])];
  const data = {
    "@context": "https://schema.org",
    "@graph": [
      { "@type": "TechArticle", headline: plain(title), description: about, url, image: "https://leonidaclient.cv/img/share.jpg", isPartOf: { "@id": "https://leonidaclient.cv/#site" } },
      { "@type": "BreadcrumbList", itemListElement: trail.map((t, i) => ({ "@type": "ListItem", position: i + 1, ...t })) },
    ],
  };
  head = head.replace(/<script type="application\/ld\+json">[\s\S]*?<\/script>/, () => `<script type="application/ld+json">${JSON.stringify(data)}</script>${extra}`);
  return `${head}<body class="docs-page">
  <header class="nav">
    <a class="brand" href="${site}" aria-label="Leonida, home">
      <span class="mark" aria-hidden="true"></span>Leonida
    </a>
    <a class="crumb" href="${up || "./"}">Docs</a>
    <nav aria-label="Sections">
      <a href="${site}#features">Features</a>
      <a href="${site}#changelog">Changelog</a>
      <a href="${up || "./"}" aria-current="${me ? "true" : "page"}">Docs</a>
      <a href="https://github.com/Parsa3323/Leonida">GitHub</a>
    </nav>
    <a class="button small" href="https://github.com/Parsa3323/Leonida/releases/latest">Download</a>
  </header>

  <div class="docs">
    <aside class="toc" aria-label="Docs">
      <button class="search-open" type="button" aria-haspopup="dialog" aria-label="Search the docs">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
        <span>Search</span>
        <kbd class="key">Ctrl K</kbd>
      </button>
      <button class="toc-toggle" aria-expanded="false" aria-controls="toc-list">${me ? `${me.group} <span class="here">${me.label}</span>` : "All pages"}</button>
      <nav class="toc-list" id="toc-list" aria-label="Pages">
${contents(me, up)}
      </nav>
    </aside>

    <article class="doc${me || !index ? "" : " front"}">
${article}
      <footer class="foot">
        <span class="brand small"><span class="mark" aria-hidden="true"></span>Leonida</span>
        <span class="muted">Free, with its source on GitHub</span>
        <a href="https://github.com/Parsa3323/Leonida">Parsa3323/Leonida</a>
      </footer>
    </article>
${rail}  </div>
  <script src="${up}docs.js?v=${V.js}"></script>
  <script src="${site}search.js?v=${V.search}" data-root="${site}"></script>
  <script src="${site}go.js?v=${V.go}"></script>
</body>
</html>
`;
};
const put = (path, html) => {
  mkdirSync(dirname(join(DOCS, path)), { recursive: true });
  writeFileSync(join(DOCS, path), html);
};

// A page for each topic.
const made = new Set(["_src", "all"]);
pages.forEach((p, i) => {
  made.add(p.slug);
  const before = pages[i - 1], after = pages[i + 1];
  const list = p.heads.map((h) => `<li><a href="#${h.id}">${h.text}</a></li>`).join("");
  const step = (q, dir, name) => (q ? `<a class="${dir}" href="../${q.slug}/" rel="${dir}"><small>${name}</small><b>${q.label}</b></a>` : "<span></span>");
  const body = moved(p.body, p).replace(/<h2>[\s\S]*?<\/h2>/, `<h1>${p.title}</h1>${p.heads.length > 1 ? `\n        <details class="onpage-small" open><summary>On this page${CHEVRON}</summary><ol>${list}</ol></details>` : ""}`);
  put(`${p.slug}/index.html`, page({
    me: p, up: "../", url: `https://leonidaclient.cv/docs/${p.slug}/`, about: p.about,
    title: `${p.title}${p.id.startsWith("s-") ? " settings" : ""} · ${p.group === "Leonida Panel" && p.title !== p.group ? "Leonida Panel" : "Leonida"} docs`,
    article: `      <p class="crumbs"><a href="../">Docs</a><span aria-hidden="true">/</span>${p.group}</p>
      <section id="${p.id}"${p.cls}>
${body}</section>
      <nav class="steps-nav" aria-label="Previous and next page">${step(before, "prev", "Previous")}${step(after, "next", "Next")}</nav>
      <p class="report">Something wrong or missing here? <a href="https://github.com/Parsa3323/Leonida/issues">Tell us on GitHub</a></p>`,
    rail: p.heads.length > 1 ? `    <aside class="onpage" aria-label="On this page">\n      <p>On this page</p>\n      <ol>${list}</ol>\n    </aside>\n` : "",
  }));
});

// Everything on one page: what the search reads, and handy for printing.
put("all/index.html", page({
  up: "../", url: "https://leonidaclient.cv/docs/", index: false, title: "All of Leonida's docs on one page", about: "Every page of Leonida's docs, one after another.",
  article: `      <p class="crumbs"><a href="../">Docs</a><span aria-hidden="true">/</span>All on one page</p>
      <header class="doc-head"><h1>All on one page</h1></header>
${pages.map((p) => `      <section id="${p.id}"${p.cls} data-page="${p.slug}">\n${moved(p.body, p)}</section>`).join("\n")}`,
}));

// The front page. Links from before each topic had its page are sent on.
const START = [["install", "Get Leonida", "Pick the file for your system and open it"], ["add", "Add a server", "Paste a link, open a file, or scan a QR code"], ["connect", "Slide to connect", "Choose a server and turn it on"]];
const MORE = [["android", "On a phone"], ["settings", "Every setting"], ["panel", "Run servers for people"], ["problems", "Something went wrong"]];
const map = JSON.stringify(Object.fromEntries([...pages.map((p) => [p.id, p.slug]), ...[...where].filter(([id, p]) => source.includes(`href="#${id}"`)).map(([id, p]) => [id, `${p.slug}/#${id}`])]));
put("index.html", page({
  up: "", url: "https://leonidaclient.cv/docs/", title: "Leonida docs: the VPN client and Leonida Panel",
  about: source.match(/<meta name="description" content="([^"]*)/)[1],
  extra: `\n  <script>{ const id = decodeURIComponent(location.hash.slice(1)), at = ${map}, to = at[id] ?? at[id.replace(/-\\d+$/, "")]; if (to) location.replace(to.includes("#") ? to : to + "/"); }</script>`,
  article: `      <header class="doc-head">
        <h1>Leonida docs</h1>
        <p class="lede">Everything Leonida does, from the first install to every switch in Settings.</p>
      </header>
      <h2>Start here</h2>
      <ol class="start">
${START.map(([id, name, say]) => `        <li><a href="${slugOf(id)}/"><b>${name}</b><span>${say}</span></a></li>`).join("\n")}
      </ol>
      <p class="also">${MORE.map(([id, name]) => `<a href="${slugOf(id)}/">${name}</a>`).join("")}</p>
      <h2>All pages</h2>
      <div class="map">
${groups.map((g) => `        <div><h3>${g.name}</h3><ul>${g.pages.map((p) => `<li><a href="${p.slug}/">${p.label}</a></li>`).join("")}</ul></div>`).join("\n")}
      </div>
      <p class="report">Prefer one long page? <a href="all/">All on one page</a></p>`,
}));

// Pages whose topic is gone go too.
for (const d of readdirSync(DOCS, { withFileTypes: true })) if (d.isDirectory() && !made.has(d.name) && existsSync(join(DOCS, d.name, "index.html"))) rmSync(join(DOCS, d.name), { recursive: true });

const day = process.argv[2] ?? new Date().toISOString().slice(0, 10);
writeFileSync(join(SITE, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${["", "docs/", ...pages.map((p) => `docs/${p.slug}/`)].map((u) => `  <url><loc>https://leonidaclient.cv/${u}</loc><lastmod>${day}</lastmod></url>`).join("\n")}
</urlset>
`);
const llms = join(SITE, "llms.txt"), text = readFileSync(llms, "utf8").replace(/\r\n/g, "\n").replace(/\n## Docs pages\n[\s\S]*?(?=\n## |$)/, "").trimEnd();
writeFileSync(llms, `${text}\n\n## Docs pages\n\n${pages.map((p) => `- [${plain(p.title)}](https://leonidaclient.cv/docs/${p.slug}/): ${p.about}`).join("\n")}\n`);
console.log(`${pages.length} pages`);
