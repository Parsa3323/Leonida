// Name the downloads, and bring sections in.
(() => {
  const ua = navigator.userAgent;
  const os = /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "macOS" : /Linux|X11/.test(ua) ? "Linux" : "Windows";
  // The button downloads this system's installer itself, from the newest
  // release. The release workflow names them after the version.
  const names = (v, os) => ({
    Windows: `Leonida_${v}_x64-setup.exe`,
    macOS: `Leonida_${v}_universal.dmg`,
    Linux: `Leonida_${v}_amd64.AppImage`,
    Android: `Leonida-${v}-android.apk`,
  })[os];
  const link = (v, system) => `https://github.com/Parsa3323/Leonida/releases/download/v${v}/${names(v, system)}`;
  const point = (v) => {
    for (const id of ["download", "download-top"]) document.getElementById(id).href = /iPhone|iPad/.test(ua) ? "#get" : link(v, os);
    document.querySelectorAll("[data-os]").forEach((a) => {
      a.href = link(v, a.dataset.os);
      a.classList.toggle("mine", a.dataset.os === os && !/iPhone|iPad/.test(ua));
    });
  };
  point("0.9.2");
  // There's no app for iPhones, so their button leads to the others.
  const apple = /iPhone|iPad/.test(ua);
  // A newer release counts once this system's installer is on it.
  fetch("https://api.github.com/repos/Parsa3323/Leonida/releases/latest")
    .then((r) => (r.ok ? r.json() : null))
    .then((r) => {
      const v = r?.tag_name?.match(/^v(\d+\.\d+\.\d+)$/)?.[1];
      if (v && r.assets.some((a) => a.name === names(v, os))) point(v);
    })
    .catch(() => {});
  document.getElementById("download").textContent = apple ? "Get Leonida" : `Download for ${os}`;
  document.getElementById("other").textContent =
    os === "Windows" ? "macOS, Linux and Android" : os === "macOS" ? "Windows, Linux and Android" : os === "Linux" ? "Windows, macOS and Android" : "Windows, macOS and Linux";

  const seen = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { e.target.classList.add("in"); seen.unobserve(e.target); }
  }, { rootMargin: "0px 0px -10% 0px" });
  document.querySelectorAll(".reveal").forEach((s) => seen.observe(s));
})();
