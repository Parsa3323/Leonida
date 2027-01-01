// Really updates Leonida: installs an old version, lets it find the new one
// the way it does for everyone, and waits until the new one has taken over.
//
// Only for a computer that's thrown away afterwards, like GitHub's: this one
// plays github.com itself, with a certificate it trusts for the occasion. So
// an update can be tried before it's out, by versions that already are.
//
// Usage: node try-update.mjs old-version new-version folder small|whole
// The folder has each version's files in a folder named after it, and the new
// one's latest.json.
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, chmodSync, copyFileSync, createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import https from "node:https";
import { homedir, tmpdir } from "node:os";
import path from "node:path";

const [old, version, dir, kind] = process.argv.slice(2);
if (!process.env.GITHUB_ACTIONS) throw new Error("This changes the computer's certificates and hosts, so it only runs on GitHub");
const windows = process.platform === "win32";
const MINUTES = 15;
const file = (v, end) => path.resolve(dir, v, readdirSync(path.join(dir, v)).find((n) => n.endsWith(end)));
const run = (cmd, ...args) => execFileSync(cmd, args, { stdio: ["ignore", "pipe", "inherit"] }).toString();
const hash = (f) => createHash("sha256").update(readFileSync(f)).digest("hex");

// How it went is also said where it can be read without opening the log.
const note = (kind, text) => console.log(`::${kind}::${String(text).replaceAll("%", "%25").replaceAll("\r", "").replaceAll("\n", "%0A")}`);
for (const e of ["uncaughtException", "unhandledRejection"]) {
  process.on(e, (why) => {
    note("error", `The test itself broke: ${why?.stack ?? why}`);
    process.exit(1);
  });
}

// A github.com of our own.
const keys = path.join(tmpdir(), "github-here");
mkdirSync(keys, { recursive: true });
const at = (n) => path.join(keys, n);
const openssl = windows ? "C:/Program Files/Git/usr/bin/openssl.exe" : "openssl";
writeFileSync(at("ca.cnf"), "[req]\ndistinguished_name=d\nx509_extensions=e\nprompt=no\n[d]\nCN=Update test\n[e]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n");
writeFileSync(at("leaf.ext"), "basicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:github.com\nauthorityKeyIdentifier=keyid\n");
run(openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", at("ca.cnf"), "-keyout", at("ca.key"), "-out", at("ca.crt"));
writeFileSync(at("leaf.cnf"), "[req]\ndistinguished_name=d\nprompt=no\n[d]\nCN=github.com\n");
run(openssl, "req", "-newkey", "rsa:2048", "-nodes", "-config", at("leaf.cnf"), "-keyout", at("leaf.key"), "-out", at("leaf.csr"));
run(openssl, "x509", "-req", "-in", at("leaf.csr"), "-CA", at("ca.crt"), "-CAkey", at("ca.key"), "-CAcreateserial", "-days", "2", "-extfile", at("leaf.ext"), "-out", at("leaf.crt"));
if (windows) {
  run("certutil", "-addstore", "-f", "Root", at("ca.crt"));
  appendFileSync("C:/Windows/System32/drivers/etc/hosts", "\r\n127.0.0.1 github.com\r\n");
  run("ipconfig", "/flushdns");
} else {
  run("sudo", "cp", at("ca.crt"), "/usr/local/share/ca-certificates/update-test.crt");
  run("sudo", "update-ca-certificates");
  run("sudo", "sh", "-c", "echo '127.0.0.1 github.com' >> /etc/hosts; sysctl -w net.ipv4.ip_unprivileged_port_start=443");
}

const latest = JSON.parse(readFileSync(path.join(dir, version, "latest.json"), "utf8"));
if (kind === "whole") delete latest.deltas;
const asked = [];
const heard = [];
const releases = "/Parsa3323/Leonida/releases";
https
  .createServer({ key: readFileSync(at("leaf.key")), cert: readFileSync(at("leaf.crt")) }, (req, res) => {
    asked.push(req.url);
    console.log(`Asked for ${req.method} ${req.url}`);
    const name = req.url.startsWith(`${releases}/download/v${version}/`) && path.join(dir, version, path.basename(req.url));
    if ([`${releases}/latest/download/latest.json`, `${releases}/download/v${version}/latest.json`].includes(req.url)) {
      res.setHeader("content-type", "application/json").end(JSON.stringify(latest));
    } else if (req.url === `${releases}.atom`) {
      res.end(`<link href="https://github.com${releases}/tag/v${version}"/>`);
    } else if (name && existsSync(name)) {
      res.setHeader("content-length", statSync(name).size);
      createReadStream(name).pipe(res);
    } else res.writeHead(404).end();
  })
  .on("tlsClientError", (e) => asked.push(`(refused: ${e.code ?? e.message})`))
  .listen(443);

// An early one is only for those who asked for it.
const data = windows ? path.join(process.env.APPDATA, "com.leonida.app") : path.join(homedir(), ".local/share/com.leonida.app");
if (version.includes("-") || old.includes("-")) {
  mkdirSync(data, { recursive: true });
  writeFileSync(path.join(data, "state.json"), JSON.stringify({ settings: { early: true } }));
}

let app, wanted;
if (windows) {
  run(file(old, "-setup.exe"), "/S");
  app = path.join(process.env.LOCALAPPDATA, "Leonida", "leonida.exe");
  const to = path.join(tmpdir(), "unpacked");
  run("7z", "x", "-y", `-o${to}`, file(version, "-setup.exe"));
  wanted = hash(path.join(to, "leonida.exe"));
} else {
  app = path.join(homedir(), "Leonida.AppImage");
  copyFileSync(file(old, ".AppImage"), app);
  chmodSync(app, 0o755);
  wanted = hash(file(version, ".AppImage"));
}
const first = hash(app);
if (first === wanted) throw new Error("The old one is the new one already");
console.log(`${old} is installed. Waiting for it to become ${version}`);
const log = (d) => {
  heard.push(String(d));
  process.stdout.write(`  ${d}`);
};
const child = spawn(app, ["--hidden"], { env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: "1" }, detached: true });
child.stdout.on("data", log);
child.stderr.on("data", log);
child.on("error", (e) => heard.push(`didn't start: ${e.message}`));
child.on("exit", (code, signal) => heard.push(`ended with ${code ?? signal}`));
/** Everything there is to find out why it's stuck. */
const state = () => {
  const running = windows ? run("tasklist", "/fi", "imagename eq leonida.exe", "/fo", "csv", "/nh") : run("sh", "-c", "pgrep -fa -i leonida || true");
  const counts = Object.entries(Object.groupBy(asked, (u) => u)).map(([u, all]) => `${all.length}x ${u}`);
  let files = [];
  for (const d of [data, path.dirname(app)]) {
    try {
      files.push(`${d}: ${readdirSync(d).join(", ")}`);
    } catch {
      files.push(`${d}: not there`);
    }
  }
  return `Asked for:\n${counts.join("\n") || "nothing"}\nSaid:\n${heard.join("").slice(-1500) || "nothing"}\nRunning:\n${running.trim().slice(0, 500)}\n${files.join("\n").slice(0, 900)}`;
};
setTimeout(() => note("notice", `After 3 minutes. ${state()}`), 3 * 60_000).unref();

// Up to 0.9.2, one that started hidden on Windows took itself for the window
// in use until another one was. Someone at the computer does that; here this does.
if (windows && /^0\.([0-8]\.|9\.[0-2]$)/.test(old)) {
  const look = `Add-Type -Name U -Namespace W -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);'
function Front { $h = [W.U]::GetForegroundWindow(); $p = 0; [void][W.U]::GetWindowThreadProcessId($h, [ref]$p); "$((Get-Process -Id $p -ErrorAction SilentlyContinue).ProcessName), visible: $([W.U]::IsWindowVisible($h))" }
"In front before: $(Front)"
$n = Start-Process notepad -PassThru; Start-Sleep 5
$s = New-Object -ComObject WScript.Shell; $s.SendKeys('%'); [void]$s.AppActivate($n.Id); Start-Sleep 2
"In front after: $(Front)"`;
  setTimeout(() => note("notice", run("powershell", "-NoProfile", "-Command", look)), 60_000).unref();
}

const end = Date.now() + MINUTES * 60_000;
const timer = setInterval(() => {
  let now = first;
  try {
    now = hash(app);
  } catch {
    // It's being replaced right now.
  }
  if (now !== wanted && Date.now() < end) return;
  clearInterval(timer);
  const small = asked.some((u) => u.endsWith(".delta"));
  if (now !== wanted) {
    note("error", `${old} didn't update to ${version} in ${MINUTES} minutes. ${state()}`);
    process.exit(1);
  }
  if (small !== (kind === "small")) {
    console.log(`::error::${old} updated, but not the ${kind} way`);
    process.exit(1);
  }
  // The new one has to come up by itself, too.
  setTimeout(() => {
    const running = windows ? run("tasklist", "/fi", "imagename eq leonida.exe") : run("sh", "-c", "pgrep -fa -i leonida || true");
    const up = windows ? /leonida\.exe/i.test(running) : running.trim() !== "";
    console.log(up ? `${old} updated itself to ${version}, and it runs` : `::error::${version} is installed but doesn't run`);
    process.exit(up ? 0 : 1);
  }, 20_000);
}, 3000);
