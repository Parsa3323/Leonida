// Mark the section being read in the contents, and fold the contents on phones.
const links = [...document.querySelectorAll(".toc a")];
const byId = new Map(links.map((a) => [a.getAttribute("href").slice(1), a]));
const seen = new Set();
const mark = () => {
  const top = [...document.querySelectorAll(".doc section")].find((s) => seen.has(s.id));
  links.forEach((a) => a.classList.toggle("current", top && byId.get(top.id) === a));
};
const io = new IntersectionObserver(
  (entries) => {
    entries.forEach((e) => (e.isIntersecting ? seen.add(e.target.id) : seen.delete(e.target.id)));
    mark();
  },
  { rootMargin: "-72px 0px -60% 0px" },
);
document.querySelectorAll(".doc section").forEach((s) => io.observe(s));

const toc = document.querySelector(".toc");
const toggle = document.querySelector(".toc-toggle");
toggle.addEventListener("click", () => {
  const open = toc.classList.toggle("open");
  toggle.setAttribute("aria-expanded", String(open));
});
links.forEach((a) => a.addEventListener("click", () => {
  toc.classList.remove("open");
  toggle.setAttribute("aria-expanded", "false");
}));
