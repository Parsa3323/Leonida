// Films the devices guide for phones, into src/guide.mp4. Run it after
// changing the guide's scene, with `npx vite --port 1423` running:
//   node scripts/film-guide.mjs [part of every n-th picture, to look at]
// Needs ffmpeg, Edge or Chrome, and playwright-core (PLAYWRIGHT, its folder).
import { spawnSync } from "node:child_process";
import { mkdirSync, renameSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { chromium } = createRequire(join(process.env.PLAYWRIGHT ?? process.cwd(), "x.js"))("playwright-core");
const every = Number(process.argv[2] ?? 1);
const FPS = 120;
/** In how many pictures one step fades into the next. */
const MELT = 36;
const LONG = [6, 8.4, 10.4];
const PARTS = [[0], [0, 1], [0, 1, 2], [0, 1, 2, 0]];
const [W, H, BIG] = [380, 320, 5];
const dir = join(tmpdir(), "leonida-film");
rmSync(dir, { recursive: true, force: true });
mkdirSync(dir, { recursive: true });
const jobs = [];
let first = 0;
for (const steps of PARTS) {
  const count = Math.round(LONG[steps.at(-1)] * FPS);
  // In halves, so several can work at once.
  for (const half of [0, 1]) jobs.push({ steps, first, from: Math.round((count * half) / 2), to: Math.round((count * (half + 1)) / 2) });
  first += count;
}
const browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL ?? "msedge",
  // No picture before all of it is drawn sharp.
  args: [`--force-device-scale-factor=${BIG}`, `--window-size=${W + 32},1000`, "--force-gpu-mem-available-mb=4096", "--run-all-compositor-stages-before-draw", "--disable-low-res-tiling", "--disable-new-content-rendering-timeout", "--default-tile-width=2048", "--default-tile-height=2048"],
});
await Promise.all(
  jobs.map(async ({ steps, first, from, to }) => {
    const page = await (await browser.newContext({ viewport: null })).newPage();
    await page.goto("http://localhost:1423/scripts/film-guide.html");
    await page.waitForSelector(".g-stage.ready");
    // What lies over it comes on top of the film. Without layers of their own, pieces are drawn at the size they're seen.
    await page.addStyleTag({ content: ".g-stage::after, .g-words, .g-steps, .guide > .primary { visibility: hidden } .g-stage * { will-change: auto !important } .dialog.guide { border-radius: 0 !important; box-shadow: none !important }" });
    await page.evaluate(() => window.begin());
    const box = await page.locator(".g-stage").boundingBox();
    const shoot = async (name, steps, ms, shown) => {
      await page.evaluate(([steps, ms, shown]) => (window.show(steps, ms, shown), new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))), [steps, ms, shown]);
      await page.screenshot({ path: join(dir, `${name}.jpg`), type: "jpeg", quality: 96, clip: { x: box.x, y: box.y, width: W, height: H } });
    };
    for (const [n, step] of steps.slice(1).entries()) {
      const before = LONG[steps[n]] * 1000;
      // What the screens showed until now fades into the new step, seen by the same camera.
      if (n === steps.length - 2 && !from && every === 1)
        for (let i = 0; i < MELT; i++) await shoot(`was${first}-${String(i).padStart(3, "0")}`, steps, (i * 1000) / FPS, before + (i * 1000) / FPS);
      // As if all of the step before had been.
      await page.evaluate((ms) => window.show([0], ms), before);
      // Stopped at once, before anything in it has moved on.
      await page.evaluate((n) => (document.querySelectorAll(".g-steps button")[n].click(), new Promise((r) => queueMicrotask(() => r(window.begin())))), step);
    }
    for (let i = from; i < to; i++) {
      if ((first + i) % every) continue;
      await shoot(String(Math.round((first + i) / every)).padStart(5, "0"), steps, (i * 1000) / FPS);
    }
    await page.close();
  }),
);
await browser.close();
if (every > 1) console.log(dir);
else {
  for (const { first, from } of jobs) {
    if (!first || from) continue;
    const mixed = join(dir, `mix${first}-%03d.jpg`);
    spawnSync("ffmpeg", ["-y", "-loglevel", "error", "-i", join(dir, `was${first}-%03d.jpg`), "-start_number", String(first), "-i", join(dir, "%05d.jpg"), "-filter_complex",
      `[0][1]blend=all_expr='A+(B-A)*(N+1)/${MELT + 1}':shortest=1`, "-frames:v", String(MELT), "-start_number", "0", "-q:v", "2", "-qmin", "1", mixed], { stdio: "inherit" });
    for (let i = 0; i < MELT; i++) renameSync(join(dir, `mix${first}-${String(i).padStart(3, "0")}.jpg`), join(dir, `${String(first + i).padStart(5, "0")}.jpg`));
  }
  const made = spawnSync("ffmpeg", ["-y", "-loglevel", "error", "-framerate", String(FPS), "-i", join(dir, "%05d.jpg"),
    "-vf", "scale=1140:960:flags=area:in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p", "-c:v", "libx264", "-preset", "veryslow", "-crf", "24", "-g", "120", "-bf", "2",
    "-force_key_frames", "0,6,14.4,24.8", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-movflags", "+faststart", "-an", "src/guide.mp4"], { stdio: "inherit" });
  process.exit(made.status ?? 1);
}
