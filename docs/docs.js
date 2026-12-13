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
