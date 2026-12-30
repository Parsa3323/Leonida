// The home page's moving parts: the earth and its slider, the tour of the app,
// and everything that follows the scroll.
(() => {
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const $ = (s, e = document) => e.querySelector(s);
  const mix = (a, b, t) => a + (b - a) * t;
  const clamp = (n, a = 0, b = 1) => Math.min(b, Math.max(a, n));

  // ---- The earth ----
  const PLACES = [
    { id: "us", name: "the United States", at: [-98, 39], flag: "us-C73uVeEr", ms: 112 },
    { id: "de", name: "Germany", at: [10.4, 51.1], flag: "de-C_OVVCjL", ms: 33 },
    { id: "jp", name: "Japan", at: [137.5, 37.5], flag: "jp-BIMmfxpO", ms: 238 },
    { id: "fi", name: "Finland", at: [26, 64.5], flag: "fi-DWUIkfjL", ms: 57 },
    { id: "gb", name: "the United Kingdom", at: [-2.8, 54.4], flag: "gb-DUhWlZHU", ms: 48 },
    { id: "fr", name: "France", at: [2.4, 46.6], flag: "fr-B66ExMN0", ms: 41 },
    { id: "nl", name: "the Netherlands", at: [5.5, 52.2], flag: "nl-BnOa6UiA", ms: 35 },
  ];
  for (const p of PLACES) {
    p.img = new Image();
    p.img.src = `demo/assets/${p.flag}.svg`;
  }
  const sky = $("#sky"), ctx = sky.getContext("2d"), hero = $("#hero");
  const RAD = Math.PI / 180, BELOW = 480;
  // Where it looks, how close, how much of the flag and the green shows.
  const view = { lon: 10, lat: 22, zoom: 1, flag: 0 };
  let place = null, last = PLACES[0], since = 0, from = null, moved = 0;
  let W = 0, H = 0, cx = 0, cy = 0, R = 0, phone = false;
  const size = () => {
    const dpr = Math.min(devicePixelRatio || 1, 2);
    W = sky.clientWidth;
    // The canvas goes on below the hero, where the earth sinks to.
    H = Math.max(0, sky.clientHeight - BELOW);
    sky.width = W * dpr;
    sky.height = (H + BELOW) * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    phone = W <= 760;
    R = phone ? Math.min(W * 0.36, H * 0.385) : Math.min(H * 0.36, W * 0.2);
    cx = phone ? W / 2 : W / 2 + Math.min(W * 0.25, 330);
    cy = phone ? H * 0.53 : H / 2;
  };
  // Land that goes over the edge is cut along it, so it never flips across the earth.
  const globe = GEO.geoOrthographic().clipAngle(90).precision(0.5), path = GEO.geoPath(globe, ctx);
  const shape = (rings) => ({
    type: "MultiPolygon",
    coordinates: rings.map((r) => {
      const pts = [];
      for (let i = 0; i < r.length; i += 2) pts.push([r[i], r[i + 1]]);
      const [f, l] = [pts[0], pts[pts.length - 1]];
      if (f[0] !== l[0] || f[1] !== l[1]) pts.push([...f]);
      return [pts];
    }),
  });
  const LAND = shape(WORLD.land), LANDS = {};
  for (const [id, rings] of Object.entries(WORLD.countries))
    LANDS[id] = { all: shape(rings), main: shape([rings.reduce((a, b) => (b.length > a.length ? b : a))]) };
  const smooth = (t) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);
  // The ring, the same as the app's: a line a second for the last minute, longer
  // when it was faster. Each grows out of its gray mark, and once the circle is
  // full the oldest fade and shrink back, well before the new ones come around.
  const BARS = 60, GAP = 4, FADING = 14, TAKES = 700;
  const bars = Array.from({ length: BARS }, () => ({ len: 0, green: 0, from: [0, 0], to: [0, 0], at: -1e9 }));
  let newest = -1;
  // The app's own curve: cubic-bezier(0.22, 1, 0.36, 1).
  const ease = (x) => {
    let lo = 0, hi = 1;
    for (let i = 0; i < 14; i++) {
      const t = (lo + hi) / 2;
      if (3 * (1 - t) ** 2 * t * 0.22 + 3 * (1 - t) * t * t * 0.36 + t ** 3 < x) lo = t;
      else hi = t;
    }
    return 1 - (1 - lo) ** 3;
  };
  const speedAt = (n) => {
    const r = Math.sin((n + 1) * 12.9898) * 43758.5453;
    return clamp(0.5 + 0.3 * Math.sin(n / 5) + 0.45 * (r - Math.floor(r) - 0.5), 0.06, 1);
  };
  const minute = (now) => {
    const n = on ? Math.floor((now - since) / 1000) - 1 : -1;
    if (n !== newest) {
      newest = n;
      const full = n >= BARS - 1;
      bars.forEach((b, i) => {
        const age = (((n - i) % BARS) + BARS) % BARS, has = n >= 0 && n - age >= 0;
        const left = !has ? 0 : full ? clamp((BARS - GAP - age) / FADING) : 1;
        const green = left < 1 ? left * (1 - (0.6 * age) / BARS) : 1 - (0.6 * Math.floor(age / 5) * 5) / BARS;
        const to = [has ? Math.sqrt(speedAt(n - age)) * left : 0, green];
        if (to[0] === b.to[0] && to[1] === b.to[1]) return;
        b.from = [b.len, b.green];
        b.to = to;
        // As the circle fills up, the first few go one by one too.
        b.at = now + (has && n < BARS + 1 && left < 1 ? (BARS - 1 - age) * 60 : 0);
      });
    }
    const u = R / 80;
    ctx.lineCap = "round";
    ctx.lineWidth = 2.5 * u;
    bars.forEach((b, i) => {
      const t = still ? 1 : clamp((now - b.at) / TAKES);
      b.len = mix(b.from[0], b.to[0], ease(t));
      b.green = mix(b.from[1], b.to[1], t);
      const g = (i / BARS) * 2 * Math.PI - Math.PI / 2, c = Math.cos(g), s = Math.sin(g), r0 = 74 * u, r1 = (78 + 18 * b.len) * u;
      ctx.strokeStyle = `rgb(${mix(56, 76, b.green)},${mix(56, 195, b.green)},${mix(60, 138, b.green)})`;
      ctx.beginPath();
      ctx.moveTo(cx + c * r0, cy + s * r0);
      ctx.lineTo(cx + c * r1, cy + s * r1);
      ctx.stroke();
    });
  };
  const draw = (now, dt) => {
    if (from) {
      const t = still ? 1 : clamp((now - moved) / 1600), e = smooth(t);
      const to = place ? { lon: place.at[0], lat: place.at[1], zoom: 2.3 } : { lon: from.lon, lat: 22, zoom: 1 };
      let turn = ((to.lon - from.lon + 540) % 360) - 180;
      if (turn < -180) turn += 360;
      view.lon = from.lon + turn * e;
      view.lat = mix(from.lat, to.lat, e);
      // It draws back a little on the way to a country far away.
      view.zoom = Math.max(1, mix(from.zoom, to.zoom, e) * (1 - 0.35 * Math.sin(Math.PI * t) * clamp(Math.abs(turn) / 90)));
      if (t === 1) from = null;
    } else if (!place && !still) view.lon += dt * 0.006;
    // The last country's flag is gone before the next one's comes.
    const mine = place === last;
    view.flag = clamp(view.flag + (place && mine && (!from || now - moved > 900) ? dt : -dt) / 350);
    if (place && !mine && view.flag === 0) last = place;

    ctx.clearRect(0, 0, W, H + BELOW);
    // It sinks and grows as the page moves on.
    const away = phone ? 0 : clamp(-hero.getBoundingClientRect().top / (H || 1));
    ctx.save();
    ctx.globalAlpha = 1 - away * 0.9;
    ctx.translate(cx, cy);
    ctx.scale(1 + away * 0.5, 1 + away * 0.5);
    ctx.translate(-cx, -cy + away * H * 0.35);

    // The background's dots make room for the lines around it. Drawn here, so
    // the room can never trail behind when the page scrolls fast.
    const near = R * 1.2, far = near + clamp(H / 2 - near, 12, 70), room = ctx.createRadialGradient(cx, cy, near, cx, cy, far);
    room.addColorStop(0, "#0e0e0f");
    room.addColorStop(1, "rgba(14, 14, 15, 0)");
    ctx.globalAlpha = 1 - away;
    ctx.fillStyle = room;
    ctx.beginPath();
    ctx.arc(cx, cy, far, 0, 7);
    ctx.fill();
    ctx.globalAlpha = 1 - away * 0.9;

    const inner = R * 0.8, r = inner * view.zoom;
    globe.scale(r).translate([cx, cy]).rotate([-view.lon, -view.lat]);
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, inner, 0, 7);
    ctx.fillStyle = "#1c1c20";
    ctx.fill();
    ctx.clip();
    ctx.beginPath();
    path(LAND);
    ctx.fillStyle = "#4a4a50";
    ctx.fill();
    if (view.flag > 0) {
      const box = path.bounds(LANDS[last.id].main).flat();
      ctx.save();
      ctx.beginPath();
      path(LANDS[last.id].all);
      ctx.clip();
      ctx.globalAlpha *= view.flag;
      const w = Math.max(box[2] - box[0], ((box[3] - box[1]) * 4) / 3), h = w * 0.75;
      if (last.img.complete && w > 0 && w < 1e6) {
        // Under the flag, so parts far from the mainland aren't left gray.
        ctx.fillStyle = "#6a6a70";
        ctx.fill();
        ctx.drawImage(last.img, (box[0] + box[2] - w) / 2, (box[1] + box[3] - h) / 2, w, h);
      }
      ctx.restore();
    }
    ctx.restore();

    minute(now);
    ctx.restore();
  };

  // ---- Its slider ----
  const slide = $("#slide"), knob = $("#knob"), label = $(".slide-label"), where = $("#where"), next = $("#next");
  const ARROW = knob.innerHTML, BACK = ARROW.replace("M5 12h14", "M19 12H5").replace("m12 5 7 7-7 7", "m12 19-7-7 7-7");
  const WAIT = ARROW.replace(/<path.*<\/svg>/s, '<path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>');
  // As in the app: it waits at the end until the server answers.
  let on = false, x = 0, hold = null, wait = 0;
  const reach = () => slide.clientWidth - 64;
  const put = (v) => {
    x = v;
    slide.style.setProperty("--x", `${v}px`);
    // The words slide out of the way, as they do in the app.
    const p = clamp(v / (reach() || 1));
    label.style.opacity = wait ? 1 : on ? p : 1 - p;
    label.style.transform = wait ? "none" : `translateX(${(on ? p - 1 : p) * 24}px)`;
  };
  const go = (p) => {
    from = { ...view };
    moved = performance.now();
    place = p;
  };
  const show = () => {
    slide.classList.toggle("on", on);
    slide.classList.toggle("wait", !!wait);
    knob.setAttribute("aria-checked", on);
    knob.innerHTML = wait ? WAIT : on ? BACK : ARROW;
    label.textContent = wait ? "Connecting" : on ? "Slide to disconnect" : "Slide to connect";
    next.hidden = !on;
    put(on || wait ? reach() : 0);
    say();
  };
  const turn = (v) => {
    clearTimeout(wait);
    wait = 0;
    if (v && !on) {
      go(PLACES[0]);
      wait = setTimeout(() => {
        wait = 0;
        on = true;
        since = performance.now();
        show();
      }, still ? 0 : 1100);
    } else if (!v) {
      if (place) go(null);
      on = false;
    }
    show();
  };
  const say = () => {
    where.textContent = on ? `${place.name[0].toUpperCase()}${place.name.slice(1)}, ${place.ms} ms` : "";
  };
  next.addEventListener("click", () => {
    go(PLACES[(PLACES.indexOf(place) + 1) % PLACES.length]);
    say();
  });
  slide.addEventListener("pointerdown", (e) => {
    if (e.button) return;
    hold = { id: e.pointerId, at: e.clientX - x, start: e.clientX, far: 0 };
    slide.setPointerCapture(e.pointerId);
  });
  slide.addEventListener("pointermove", (e) => {
    if (!hold) return;
    hold.far = Math.max(hold.far, Math.abs(e.clientX - hold.start));
    if (hold.far < 4) return;
    slide.classList.add("held");
    put(clamp(e.clientX - hold.at, 0, reach()));
  });
  const drop = (e) => {
    if (!hold) return;
    const tapped = hold.far < 4 && e.type === "pointerup";
    hold = null;
    slide.classList.remove("held");
    turn(tapped ? !(on || wait) : on || wait ? x > reach() * 0.4 : x > reach() * 0.6);
  };
  slide.addEventListener("pointerup", drop);
  slide.addEventListener("pointercancel", drop);
  // A key press; taps are handled above.
  knob.addEventListener("click", (e) => e.detail === 0 && turn(!(on || wait)));

  // ---- The tour ----
  const tour = $("#tour"), win = $("#window"), frame = $("#app"), steps = [...$("#steps").children];
  // Phones get the phone app, in a phone.
  let small = innerWidth <= 760, AW = 900, AH = 620;
  const pick = () => {
    small = innerWidth <= 760;
    [AW, AH] = small ? [384, 800] : [900, 620];
    tour.classList.toggle("on-phone", small);
    const src = small ? frame.dataset.phone : frame.dataset.src;
    if (frame.getAttribute("src") && frame.src === new URL(src, location.href).href) return;
    frame.style.cssText = `width:${AW}px;height:${AH}px`;
    frame.src = src;
  };
  // What the camera looks at, in the app's own 900 by 620: left, top, width, height.
  const ALL = [0, 0, 900, 620];
  const SHOTS = [ALL, [340, 40, 560, 580], [340, 412, 560, 208], [0, 40, 340, 580], ALL, ALL];
  const PHONE = [0, 0, 384, 800], SMALL = SHOTS.map(() => PHONE);
  const aim = ([l, t, w, h]) => {
    const bw = win.clientWidth, bh = win.clientHeight, k = Math.min(bw / w, bh / h);
    const fit = (box, full, at, len) => {
      const v = box / 2 - (at + len / 2) * k;
      return full * k <= box + 0.5 ? (box - full * k) / 2 : clamp(v, box - full * k, 0);
    };
    return [k, fit(bw, AW, l, w), fit(bh, AH, t, h)];
  };
  const rig = $("#rig"), floats = [...$("#floats").children], pings = [...document.querySelectorAll(".pings div")].map((d) => ({ d, n: $("u", d), ms: +d.dataset.ms }));
  const big = $(".bigslide"), ways = [...document.querySelectorAll(".way")].map((w) => ({ line: $("i", w), chips: [...w.querySelectorAll("b")] }));
  // Where each piece comes from, across and down, and how far out it stands.
  const FROM = [[-0.7, -0.3, 90], [0.7, -0.2, 170], [-0.8, 0.1, 130], [0.8, 0.2, 60], [-0.6, 0.4, 200], [0, 0.5, 90], [-0.5, 0.1, 150], [0, 0.6, 100]];
  // How the window leans at each step: back, and to the side.
  const LEAN = [[0, 0], [7, -15], [9, 13], [12, 0], [6, -11], [0, 0]];
  let linked = false, U = 1;
  let step = -1, at = null, speed = 0, drawn = "";
  const app = (s) => frame.contentDocument?.querySelector(s);
  let again = 0;
  /** Puts the app where a step needs it: connected or not, settings open or not. */
  const act = () => {
    const k = app(".slider-knob");
    // While it's connecting, another press would cancel that.
    clearTimeout(again);
    if (app(".slider.pending")) again = setTimeout(act, 250);
    else if (k && !k.disabled && (k.getAttribute("aria-label") === "Slide to disconnect") !== linked)
      k.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    // The phone app has a page for each.
    if (small) {
      const page = ["connection", "profiles", "profiles", "connection", "settings", "connection"][step];
      const tab = app(`nav.pages [data-page="${page}"]`);
      if (tab && tab.getAttribute("aria-selected") !== "true") tab.click();
    }
    const e = small ? null : app("button.expand");
    if (e && (e.getAttribute("aria-expanded") === "true") !== (step === 4)) e.click();
    // The latencies come in while the camera looks at them.
    if (step === 2 && !small) [...frame.contentDocument.querySelectorAll(".panel-head button")].find((b) => b.textContent === "Test")?.click();
  };
  // Twice the size, shrunk back by the camera: it stays sharp close up, and
  // moving it needs no redrawing.
  let sharp = 1;
  const sharpen = () => {
    sharp = 1;
    if (small) {
      // It is smaller than itself there.
      drawn = "";
      return;
    }
    frame.style.zoom = "2";
    sharp = 2;
    drawn = "";
    // Not every browser zooms what's inside a frame.
    setTimeout(() => {
      if (frame.contentWindow?.innerWidth === 900 && frame.contentWindow.innerHeight === 620) {
        frame.style.willChange = "transform";
        return;
      }
      frame.style.zoom = "";
      sharp = 1;
      drawn = "";
    }, 300);
  };
  const LAST = steps.length - 1;
  const ease5 = (t) => t * t * t * (t * (t * 6 - 15) + 10);
  const follow = (dt) => {
    const box = tour.getBoundingClientRect();
    if (box.bottom < 0 || box.top > innerHeight) {
      at = null;
      return;
    }
    // Steps are whole numbers; the first and the last get some extra room.
    const run = box.height - innerHeight + 68;
    const want = clamp(clamp((68 - box.top) / run) * (LAST + 0.7) - 0.25, 0, LAST);
    if (at === null || still) {
      at = still ? Math.round(want) : want;
      speed = 0;
    } else {
      // A spring that never overshoots, so a mouse wheel's jumps become one move.
      const w = 11;
      for (let left = dt / 1000; left > 0; left -= 0.008) {
        const h = Math.min(left, 0.008);
        speed += (w * w * (want - at) - 2 * w * speed) * h;
        at += speed * h;
      }
      if (Math.abs(want - at) < 0.0003 && Math.abs(speed) < 0.001) at = want;
    }
    const i = Math.round(at);
    const link = at > 2.96;
    if (i !== step || link !== linked) {
      step = i;
      if (link !== linked) swept = performance.now();
      linked = link;
      steps.forEach((s, n) => s.setAttribute("aria-hidden", n !== i));
      act();
    }
    tour.classList.toggle("live", want > LAST - 0.3);
    const rise = still ? 1 : clamp(1 - (box.top - 68) / (innerHeight * 0.8));
    const key = `${at.toFixed(4)} ${rise.toFixed(4)} ${win.clientWidth} ${win.clientHeight}`;
    ring(dt, rise);
    if (key === drawn) return;
    drawn = key;
    // The words come and go with the scroll.
    steps.forEach((s, n) => {
      const d = at - n;
      s.style.filter = still || small ? "" : `blur(${(clamp((Math.abs(d) - 0.15) / 0.3) * 8).toFixed(1)}px)`;
      s.style.opacity = clamp(1 - (Math.abs(d) - 0.2) / 0.22);
      s.style.transform = `translateY(${clamp(-d, -1, 1) * 56}px)`;
    });
    // It holds on each view for a moment around its step, and glides between.
    const shots = small ? SMALL : SHOTS, f = Math.min(LAST - 1, Math.max(0, Math.floor(at)));
    const t = ease5(clamp((at - f - 0.12) / 0.76));
    const a = aim(shots[f]), b = aim(shots[f + 1]);
    // The zoom changes by the same share each moment, around one fixed point.
    const k = a[0] * (b[0] / a[0]) ** t, q = Math.abs(b[0] - a[0]) < 0.001 ? t : (k - a[0]) / (b[0] - a[0]);
    frame.style.transform = `translate(${mix(a[1], b[1], q) / sharp}px, ${mix(a[2], b[2], q) / sharp}px) scale(${k / sharp})`;
    pieces();
    // The window lies back as it comes in, stands up, then leans as you go.
    const g = clamp(at - Math.floor(at)), e = ease5(g), lean = LEAN[Math.floor(at)], then = LEAN[Math.min(LAST, Math.floor(at) + 1)];
    const up = 1 - ease5(rise), calm = still ? 0 : small ? 0.8 : 1;
    const rx = (mix(lean[0], then[0], e) + up * 46) * calm, ry = mix(lean[1], then[1], e) * calm;
    // It steps back between two views, and comes close again.
    const back = Math.sin(Math.PI * g) * -110 * calm - up * 160;
    rig.style.transform = rx || ry || back < -0.01 ? `translateZ(${back}px) rotateX(${rx}deg) rotateY(${ry}deg)` : "none";
  };
  /** The pieces in front of the app, each around its own step. */
  const pieces = () => {
    const w = rig.clientWidth, h = rig.clientHeight;
    let most = 0;
    floats.forEach((f, n) => {
      const d = at - f.dataset.step, near = clamp((0.62 - Math.abs(d)) / 0.42), e = still ? +(near > 0.9) : ease5(near);
      most = Math.max(most, e);
      f.style.visibility = e > 0 ? "visible" : "hidden";
      if (!e) return;
      const [fx, fy, z] = FROM[n], side = d > 0 ? -1 : 1;
      // It drifts on a little while it's there, the nearer the faster.
      f.style.transform = `translate3d(${fx * w * (1 - e)}px, ${side * fy * h * (1 - e) - d * z * 0.6}px, ${z * e}px) rotateZ(${fx * 14 * (1 - e)}deg)`;
      f.style.opacity = clamp(e * 1.4);
    });
    win.style.setProperty("--dim", most * 0.72);
    // They count up together, and each stops at its own: the closest first.
    const ms = Math.round(clamp((at - 1.66) / 0.3) * 238);
    pings.forEach(({ d, n, ms: own }, i) => {
      const v = String(Math.min(ms, own));
      if (n.textContent !== v) n.textContent = v;
      d.classList.toggle("here", ms >= own);
      d.classList.toggle("best", i === 0 && ms === 238);
    });
    // Your scroll is the finger on the slider.
    const pull = clamp((at - 2.62) / 0.34);
    big.style.setProperty("--r", pull);
    big.style.setProperty("--k", `${pull * (big.clientWidth - 124 * U)}px`);
    big.classList.toggle("on", linked);
    big.children[1].style.opacity = linked ? 1 : 1 - pull;
    big.children[1].style.transform = linked ? "none" : `translateX(${pull * 46 * U}px)`;
    big.children[1].textContent = linked ? "Slide to disconnect" : "Slide to connect";
    const ride = clamp((at - 3.5) / 0.95);
    for (const { line, chips } of ways) {
      // They ride along the line in a row, and stop at its end.
      const room = line.clientWidth, all = chips.reduce((t, c) => t + (c.offsetWidth ? c.offsetWidth + 10 * U : 0), 0);
      let x = ease5(ride) * Math.max(0, room - all);
      for (const c of chips) {
        c.style.setProperty("--x", `${x}px`);
        x += c.offsetWidth ? c.offsetWidth + 10 * U : 0;
      }
    }
  };
  // Lines all around the window, like the ring in the app: they rise with your
  // scroll, and turn green one after another once it's connected.
  const ticks = $("#ticks"), pen = ticks.getContext("2d");
  let swept = -1e9, beat = 0, energy = 0, marks = [];
  const lay = () => {
    const w = rig.clientWidth, h = rig.clientHeight, dpr = Math.min(devicePixelRatio || 1, 2);
    U = small ? Math.min(innerWidth * 0.76, 300) / 454 : w / 900;
    rig.style.setProperty("--u", U);
    ticks.width = (w + 180) * dpr;
    ticks.height = (h + 180) * dpr;
    ticks.style.width = `${w + 180}px`;
    ticks.style.height = `${h + 180}px`;
    pen.setTransform(dpr, 0, 0, dpr, 0, 0);
    marks = [];
    const bend = small ? 32 : 16;
    const c = small ? 40 : 28, gap = 13, side = (x, y, dx, dy, len, nx, ny) => {
      const n = Math.round((len - c * 2) / gap);
      for (let i = 0; i <= n; i++) {
        const t = c + ((len - c * 2) * i) / n;
        marks.push([90 + x + dx * t, 90 + y + dy * t, nx, ny]);
      }
      // And around the corner that comes next.
      for (const a of [22.5, 45, 67.5]) {
        const p = Math.cos(a * RAD), q = Math.sin(a * RAD), ex = x + dx * len, ey = y + dy * len;
        marks.push([90 + ex - (dx + nx) * bend + (nx * p + dx * q) * bend, 90 + ey - (dy + ny) * bend + (ny * p + dy * q) * bend, nx * p + dx * q, ny * p + dy * q]);
      }
    };
    side(0, 0, 1, 0, w, 0, -1);
    side(w, 0, 0, 1, h, 1, 0);
    side(w, h, -1, 0, w, 0, 1);
    side(0, h, 0, -1, h, -1, 0);
    drawn = "";
  };
  const ring = (dt, rise) => {
    energy += (clamp(Math.abs(speed) * 1.1) - energy) * (1 - Math.exp(-dt / 160));
    beat += dt * (0.0012 + energy * 0.004);
    pen.clearRect(0, 0, ticks.width, ticks.height);
    const n = marks.length, sweep = clamp((performance.now() - swept) / 1100);
    pen.lineCap = "round";
    pen.lineWidth = 2;
    marks.forEach(([x, y, nx, ny], i) => {
      const u = i / n, wave = Math.sin(u * 41 + beat * 2.1) * Math.sin(u * 23 - beat * 1.3) * Math.sin(u * 9 + beat);
      const green = linked ? clamp((sweep * 1.12 - u) * 14) : 1 - clamp((sweep * 1.12 - u) * 14);
      const crest = sweep < 1 ? Math.exp(-(((sweep * 1.12 - u) * 16) ** 2)) : 0;
      const len = 4 + Math.abs(wave) * (9 + energy * 34) * (0.45 + green * 0.55) + crest * 26;
      pen.strokeStyle = `rgba(${mix(120, 76, green)},${mix(120, 195, green)},${mix(126, 138, green)},${(0.35 + green * 0.5) * rise})`;
      pen.beginPath();
      pen.moveTo(x + nx * 9, y + ny * 9);
      pen.lineTo(x + nx * (9 + len), y + ny * (9 + len));
      pen.stroke();
    });
  };
  new ResizeObserver(lay).observe(rig);
  frame.addEventListener("load", () => {
    sharpen();
    setTimeout(() => step >= 0 && act(), 600);
  });
  pick();
  addEventListener("resize", () => tour.closest("[data-away]") || pick());
  addEventListener("home", pick);
  if (frame.contentDocument?.readyState === "complete" && frame.contentDocument.URL !== "about:blank") sharpen();

  // ---- What follows the scroll: 0 as it enters at the bottom, 1 as it leaves ----
  const scrubs = [...document.querySelectorAll("[data-scrub]")];
  const scrub = () => {
    for (const s of scrubs) {
      const b = s.getBoundingClientRect();
      if (b.bottom < -100 || b.top > innerHeight + 100) continue;
      s.style.setProperty("--p", still ? 0.6 : clamp((innerHeight - b.top) / (innerHeight + b.height)).toFixed(4));
    }
  };
  // Long enough for wide screens.
  document.querySelectorAll(".stream p").forEach((p) => (p.textContent = `${p.textContent}   `.repeat(3)));
  document.querySelectorAll(".rows li").forEach((li, i) => li.style.setProperty("--i", i));

  let before = performance.now(), painted = false, power = 1, lead = 1;
  // While the docs are open in its place, the home page rests.
  let resting = false;
  const away = () => hero.closest("[data-away]") !== null;
  addEventListener("home", () => {
    if (!resting) return;
    resting = false;
    before = performance.now();
    requestAnimationFrame(tick);
  });
  const tick = (now) => {
    if (away()) return void (resting = true);
    const dt = Math.min(64, now - before);
    before = now;
    const top = hero.getBoundingClientRect();
    if (top.bottom > 0 && W) draw(now, dt);
    follow(dt);
    if (window.FIELD && (!still || !painted)) {
      painted = true;
      // The currents gather around the earth, then around the app.
      const b = tour.getBoundingClientRect(), f = rig.getBoundingClientRect(), inTour = small || top.bottom < innerHeight * 0.45;
      const hot = b.bottom > innerHeight * 0.3 && b.top < innerHeight;
      const focus = !inTour ? [cx, top.top + cy, R * 1.15] : hot ? [f.left + f.width / 2, f.top + f.height / 2, Math.min(f.width, f.height) * 0.62] : [innerWidth / 2, -innerHeight, 0.5];
      const wish = !inTour ? 1 : hot ? 0.75 : 0.6;
      power += (wish - power) * (1 - Math.exp(-dt / 300));
      lead += ((inTour ? 0 : 1) - lead) * (1 - Math.exp(-dt / 300));
      window.FIELD(now, dt, { focus, connected: inTour ? hot && linked : on, power, hero: lead });
    }
    scrub();
    requestAnimationFrame(tick);
  };
  // A new size wipes the canvas, so it is drawn again before anyone sees it empty.
  new ResizeObserver(() => {
    if (sky.clientWidth === W && sky.clientHeight === H + BELOW) return;
    size();
    if (W) draw(performance.now(), 0);
  }).observe(sky);
  new ResizeObserver(() => put(on || wait ? reach() : 0)).observe(slide);
  size();
  requestAnimationFrame(tick);

  // ---- The small scenes ----
  const once = (el, run) => new IntersectionObserver((es, o) => {
    if (es.some((e) => e.isIntersecting)) {
      o.disconnect();
      run();
    }
  }, { threshold: 0.6 }).observe(el);

  // Before and after: the line sweeps across once, then it's yours.
  const both = $("#compare"), split = $("input", both);
  let touched = still;
  const cut = (v) => both.style.setProperty("--c", `${v}%`);
  split.addEventListener("input", () => {
    touched = true;
    cut(split.value);
  });
  once(both, () => {
    const start = performance.now();
    const sweep = (now) => {
      if (touched) return;
      const t = clamp((now - start) / 1600), v = t < 0.5 ? mix(50, 88, smooth(t * 2)) : mix(88, 34, smooth(t * 2 - 1));
      split.value = v;
      cut(v);
      if (t < 1) requestAnimationFrame(sweep);
    };
    requestAnimationFrame(sweep);
  });

  const apps = $("#apps"), inside = new Set(["Browser", "Telegram", "Discord"]);
  const NAMES = ["Browser", "Telegram", "Discord", "Steam", "Spotify", "Mail"];
  const list = (focus) => {
    apps.replaceChildren(...[["in", "Through the tunnel", true], ["out", "Straight to the internet", false]].map(([c, title, yes]) => {
      const d = document.createElement("div"), s = document.createElement("small");
      d.className = c;
      s.textContent = title;
      d.append(s, ...NAMES.filter((n) => inside.has(n) === yes).map((n) => {
        const b = document.createElement("button");
        b.type = "button";
        b.textContent = n;
        b.setAttribute("aria-label", `${n}: move it ${yes ? "out of" : "into"} the tunnel`);
        b.onclick = () => {
          yes ? inside.delete(n) : inside.add(n);
          list(n);
        };
        return b;
      }));
      return d;
    }));
    if (focus) [...apps.querySelectorAll("button")].find((b) => b.textContent === focus)?.focus({ preventScroll: true });
  };
  list();

  const race = $("#race"), RUN = [["jp", "Tokyo"], ["us", "New York"], ["gb", "London"], ["de", "Frankfurt"]];
  const rows = RUN.map(([id, name], i) => {
    const p = PLACES.find((q) => q.id === id), d = document.createElement("div"), b = document.createElement("b"), img = new Image(24, 18);
    img.src = p.img.src;
    img.alt = "";
    b.textContent = "Testing";
    d.style.setProperty("--at", i);
    d.append(img, name, b);
    race.append(d);
    return { d, b, ms: p.ms };
  });
  once(race, () => {
    const by = [...rows].sort((a, b) => a.ms - b.ms);
    by.forEach((r, i) => setTimeout(() => {
      r.b.textContent = `${r.ms} ms`;
      r.d.classList.add("done");
    }, 400 + i * 260));
    setTimeout(() => by.forEach((r, i) => r.d.style.setProperty("--at", i)), 1700);
  });

  const gb = $("#gb"), bar = $(".left .bar i");
  once(gb, () => {
    const start = performance.now();
    const count = (now) => {
      const t = still ? 1 : clamp((now - start) / 1400), v = 100 - 29.3 * (1 - (1 - t) ** 3);
      gb.textContent = v.toFixed(1);
      bar.style.setProperty("--w", v / 100);
      if (t < 1) requestAnimationFrame(count);
    };
    requestAnimationFrame(count);
  });
})();
