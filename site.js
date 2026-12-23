// Scale the app to its frame, follow its connection, and name the download.
(() => {
  const win = document.getElementById("window");
  const frame = document.getElementById("app");
  const caption = document.querySelector(".demo figcaption");
  const fit = () => {
    const scale = win.clientWidth / 900;
    win.style.setProperty("--scale", scale);
    // Below this, the app's text gets too small to use.
    const small = scale < 0.6;
    win.classList.toggle("small", small);
    caption.textContent = small
      ? "Leonida, connected through a server in Frankfurt. Open this page on a computer to try it."
      : "The real interface, running here with sample servers. Slide to connect, test the servers, open the settings.";
  };
  new ResizeObserver(fit).observe(win);
  fit();

  // The route above the headline follows the app's own.
  const route = document.querySelector(".hero .route");
  const server = route.querySelector(".server");
  const follow = () => {
    const doc = frame.contentDocument;
    const theirs = doc && doc.querySelector(".route");
    if (!theirs) return;
    const on = theirs.classList.contains("on");
    route.classList.toggle("on", on);
    const name = theirs.querySelectorAll("li bdi")[0]?.textContent;
    server.textContent = on && name ? name : "Your server";
  };
  frame.addEventListener("load", () => {
    const doc = frame.contentDocument;
    if (!doc) return;
    new MutationObserver(follow).observe(doc.body, { subtree: true, attributes: true, childList: true, characterData: true });
    follow();
  });

  const ua = navigator.userAgent;
  const os = /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "macOS" : /Linux|X11/.test(ua) ? "Linux" : "Windows";
  // The button downloads this system's installer itself, from the newest
  // release. The release workflow names them after the version.
  const names = (v) => ({
    Windows: `Leonida_${v}_x64-setup.exe`,
    macOS: `Leonida_${v}_universal.dmg`,
    Linux: `Leonida_${v}_amd64.AppImage`,
    Android: `Leonida-${v}-android.apk`,
  })[os];
  const point = (v) => {
    const direct = `https://github.com/Parsa3323/Leonida/releases/download/v${v}/${names(v)}`;
    document.getElementById("download").href = direct;
    document.getElementById("download-top").href = direct;
  };
  point("0.7.5");
  // A newer release counts once this system's installer is on it.
  fetch("https://api.github.com/repos/Parsa3323/Leonida/releases/latest")
    .then((r) => (r.ok ? r.json() : null))
    .then((r) => {
      const v = r?.tag_name?.match(/^v(\d+\.\d+\.\d+)$/)?.[1];
      if (v && r.assets.some((a) => a.name === names(v))) point(v);
    })
    .catch(() => {});
  document.getElementById("download").textContent = `Download for ${os}`;
  document.getElementById("other").textContent =
    os === "Windows" ? "macOS, Linux and Android" : os === "macOS" ? "Windows, Linux and Android" : os === "Linux" ? "Windows, macOS and Android" : "Windows, macOS and Linux";

  const seen = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { e.target.classList.add("in"); seen.unobserve(e.target); }
  }, { rootMargin: "0px 0px -10% 0px" });
  document.querySelectorAll(".reveal").forEach((s) => seen.observe(s));
})();
