//! Runs xray as admin, so it can create a network adapter that apps can't
//! avoid. Leonida itself stays a normal program: it starts a second copy of
//! itself as admin (`helper`), which only starts and stops the xray next to
//! it. They talk over a local connection, and when that closes, because
//! Leonida quit or crashed, the helper stops xray and exits. It stays around
//! between connects, so there's one admin prompt per run.

use crate::barrier::{self, Lookup, Plan};
use crate::child;
use crate::engine::{lists_dir, xray_path};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const ARG: &str = "--tunnel-helper";
const DECLINED: &str = "Tunneling apps needs admin rights. The prompt was declined";

/// Leonida's side: the connection to the running helper.
pub struct Helper {
    stream: TcpStream,
    replies: Receiver<String>,
}

/// What stopped without being asked.
pub enum Ended {
    /// With its last error, which can be empty.
    Xray(String),
    Helper,
}

pub enum Failed {
    /// The helper isn't running any more.
    Gone,
    /// It didn't answer, so whatever it says next can't be trusted.
    Stuck,
    Refused(String),
}

impl Helper {
    /// Ask for admin and start the helper. `on_end` runs when xray stops by
    /// itself, or the helper does.
    pub fn launch(on_end: impl Fn(Ended) + Send + 'static) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = token()?;
        let mut prompt = spawn_elevated(&port.to_string(), &token)?;

        // On Linux the prompt may still be open.
        let deadline = Instant::now() + Duration::from_secs(90);
        let (stream, reader) = loop {
            if let Ok((s, _)) = listener.accept()
                && let Some(reader) = check_token(&s, &token)
            {
                break (s, reader);
            }
            if let Some(p) = &mut prompt
                && let Ok(Some(status)) = p.try_wait()
                && !status.success()
            {
                return Err(DECLINED.into());
            }
            if Instant::now() > deadline {
                return Err("Leonida's tunnel didn't start".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        };

        Ok(Self::listen(stream, reader, on_end))
    }

    fn listen(
        stream: TcpStream,
        reader: BufReader<TcpStream>,
        on_end: impl Fn(Ended) + Send + 'static,
    ) -> Self {
        let (tx, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if let Some(why) = line.strip_prefix("ended ") {
                    on_end(Ended::Xray(why.to_string()));
                } else {
                    let _ = tx.send(line);
                }
            }
            drop(tx);
            on_end(Ended::Helper);
        });
        Helper { stream, replies }
    }

    fn ask(&mut self, request: &str, wait: u64) -> Result<String, Failed> {
        while self.replies.try_recv().is_ok() {}
        writeln!(self.stream, "{request}").map_err(|_| Failed::Gone)?;
        match self.replies.recv_timeout(Duration::from_secs(wait)) {
            Ok(r) if r == "ok" => Ok(String::new()),
            Ok(r) if r.starts_with("ok ") => Ok(r[3..].to_string()),
            Ok(r) => Err(Failed::Refused(
                r.strip_prefix("error ").unwrap_or(&r).to_string(),
            )),
            Err(RecvTimeoutError::Timeout) => Err(Failed::Stuck),
            Err(RecvTimeoutError::Disconnected) => Err(Failed::Gone),
        }
    }

    pub fn start(&mut self, config: &serde_json::Value) -> Result<(), Failed> {
        self.ask(&format!("start {config}"), 45).map(drop)
    }

    /// Done once xray is gone.
    pub fn stop(&mut self) -> Result<(), Failed> {
        self.ask("stop", 20).map(drop)
    }

    /// Let nothing out but this, until `unblock`.
    pub fn block(&mut self, plan: &Plan) -> Result<(), Failed> {
        let plan = serde_json::json!(plan);
        self.ask(&format!("block {plan}"), 20).map(drop)
    }

    pub fn unblock(&mut self) -> Result<(), Failed> {
        self.ask("unblock", 20).map(drop)
    }

    /// Servers' addresses, while everything is blocked.
    pub fn find(&mut self, ask: &Lookup) -> Result<HashMap<String, Ipv4Addr>, Failed> {
        let ask = serde_json::json!(ask);
        let found = self.ask(&format!("find {ask}"), 15)?;
        serde_json::from_str(&found).map_err(|e| Failed::Refused(e.to_string()))
    }

    /// End the helper and wait until it's gone, so an update can replace it.
    pub fn close(self) {
        let _ = self.stream.shutdown(Shutdown::Write);
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if self.replies.recv_timeout(Duration::from_secs(1))
                == Err(RecvTimeoutError::Disconnected)
            {
                std::thread::sleep(Duration::from_millis(200));
                break;
            }
        }
    }
}

impl Drop for Helper {
    /// The helper ends when the connection does.
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// So no other program can pass for the helper and receive the profile.
fn token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| format!("This computer gave no random numbers: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Takes as long whatever is wrong, so a guess learns nothing from the time.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

fn check_token(s: &TcpStream, token: &str) -> Option<BufReader<TcpStream>> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut reader = BufReader::new(s.try_clone().ok()?);
    let mut line = String::new();
    // No more than a token, as anyone may connect here.
    let mut start = (&mut reader).take(256);
    start.read_line(&mut line).ok()?;
    // On Windows the reader's copy of the connection has its own timeout.
    s.set_read_timeout(None).ok()?;
    reader.get_ref().set_read_timeout(None).ok()?;
    same(line.trim(), token).then_some(reader)
}

/// Returns the prompt's process where it can still be open.
fn spawn_elevated(port: &str, token: &str) -> Result<Option<Child>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        let ps = format!(
            "Start-Process -FilePath '{}' -ArgumentList '{ARG}','{port}','{token}' -Verb RunAs -WindowStyle Hidden -ErrorAction Stop",
            exe.display().to_string().replace('\'', "''")
        );
        let out = crate::openvpn::powershell(&ps)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(DECLINED.into());
        }
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        let path = exe.display().to_string().replace('\'', r"'\''");
        let line = format!("'{path}' {ARG} {port} {token} > /dev/null 2>&1 &");
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            line.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let out = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(DECLINED.into());
        }
        Ok(None)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // An AppImage's own files can't be read by root, but the image can.
        let exe = std::env::var_os("APPIMAGE").map_or(exe, Into::into);
        Command::new("pkexec")
            .arg(exe)
            .args([ARG, port, token])
            .spawn()
            .map(Some)
            .map_err(|e| format!("pkexec: {e}"))
    }
}

// --- the helper's side ---

/// Act as the helper if that's how we were started.
pub fn run_helper() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some(ARG) {
        return false;
    }
    if let (Some(port), Some(token)) = (args.get(2).and_then(|p| p.parse().ok()), args.get(3)) {
        let _ = helper(port, token);
    }
    true
}

fn helper(port: u16, token: &str) -> std::io::Result<()> {
    child::heed_ctrl_c();
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    writeln!(stream, "{token}")?;
    // Left by a helper that was killed.
    names_back();
    let mut core: Option<Core> = None;
    for line in BufReader::new(stream.try_clone()?).lines() {
        let Ok(line) = line else { break };
        let mut reply = "ok".to_string();
        let (what, with) = line.split_once(' ').unwrap_or((&line, ""));
        // These leave the tunnel as it is.
        if let Some(done) = barred(what, with) {
            reply = done.unwrap_or_else(|e| format!("error {}", e.replace('\n', " ")));
        } else if core.as_mut().is_some_and(|c| !c.stop()) {
            reply = "error The last tunnel is still closing. Try again in a moment".into();
        } else if what == "start" {
            match Core::start(with, stream.try_clone()?) {
                Ok(c) => core = Some(c),
                Err(e) => {
                    core = None;
                    reply = format!("error {e}");
                }
            }
        }
        if writeln!(stream, "{reply}").is_err() {
            break;
        }
    }
    if let Some(mut c) = core {
        c.stop();
    }
    Ok(())
}

/// What Leonida asks for its kill switch. None if this is something else.
fn barred(what: &str, with: &str) -> Option<Result<String, String>> {
    let ok = |()| "ok".to_string();
    Some(match what {
        "block" => serde_json::from_str(with)
            .map_err(|e| e.to_string())
            .and_then(|plan| barrier::raise(&plan))
            .map(ok),
        "unblock" => barrier::lower().map(ok),
        "find" => serde_json::from_str(with)
            .map_err(|e| e.to_string())
            .map(|ask| format!("ok {}", serde_json::json!(barrier::find(&ask)))),
        _ => return None,
    })
}

/// Have the system ask its own name servers again.
fn names_back() {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    crate::names::back();
}

struct Core {
    child: Child,
    /// Still meant to run.
    wanted: Arc<AtomicBool>,
}

impl Core {
    fn start(config: &str, mut notify: TcpStream) -> Result<Self, String> {
        let bin = xray_path()?;
        let mut cmd = Command::new(&bin);
        cmd.args(["run", "-c", "stdin:"])
            .current_dir(bin.parent().ok_or("No executable directory")?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(lists) = lists_dir() {
            cmd.env("XRAY_LOCATION_ASSET", lists);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        // The kill switch knows it by its group. Only an admin may set that.
        #[cfg(target_os = "macos")]
        if unsafe { libc::geteuid() } == 0 {
            use std::os::unix::process::CommandExt;
            cmd.gid(barrier::GROUP);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Leonida couldn't start the connection: {e}"))?;
        child::tie(&child);
        // Dropped right after, so xray sees the end of it.
        let written = child
            .stdin
            .take()
            .map(|mut s| s.write_all(config.as_bytes()));
        let out = child.stdout.take();
        let mut core = Core {
            child,
            wanted: Arc::new(AtomicBool::new(true)),
        };
        let (Some(Ok(())), Some(out)) = (written, out) else {
            core.stop();
            return Err("This server's settings can't be used. Check the link, or ask your provider for a new one".into());
        };
        let (tx, lines) = mpsc::channel();
        let wanted = core.wanted.clone();
        std::thread::spawn(move || {
            // Keeps reading once nobody listens, so xray never blocks.
            let mut error = String::new();
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if ["[Error]", "Failed", "panic:"]
                    .iter()
                    .any(|w| line.contains(w))
                {
                    error = line.rsplit(" > ").next().unwrap_or("").trim().to_string();
                }
                let _ = tx.send(line);
            }
            drop(tx);
            if wanted.swap(false, Ordering::SeqCst) {
                names_back();
                let _ = writeln!(notify, "ended {error}");
            }
        });
        let until = Instant::now() + Duration::from_secs(20);
        let mut last = String::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match lines.recv_timeout(left) {
                Ok(l) if l.contains("Xray") && l.trim_end().ends_with(" started") => {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    if let Err(e) = crate::names::point() {
                        core.stop();
                        return Err(format!(
                            "Leonida couldn't keep name lookups inside the tunnel. {e}"
                        ));
                    }
                    return Ok(core);
                }
                Ok(l) if l.trim().is_empty() => {}
                Ok(l) => last = l,
                Err(e) => {
                    core.stop();
                    let why = last.rsplit(" > ").next().unwrap_or("").trim();
                    return Err(match e {
                        RecvTimeoutError::Timeout => "The connection took too long to start".into(),
                        RecvTimeoutError::Disconnected => format!("The connection stopped: {why}"),
                    });
                }
            }
        }
    }

    /// False if xray is still running.
    fn stop(&mut self) -> bool {
        self.wanted.store(false, Ordering::SeqCst);
        names_back();
        // Asked, xray takes its routes away. Killed, it leaves them, and with
        // nothing behind them the PC has no internet.
        child::ask_to_end(&mut self.child);
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return true;
        }
        let _ = self.child.kill();
        let ended = child::ended(&mut self.child, 10);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    "Remove-NetRoute -InterfaceAlias Leonida -Confirm:$false",
                ])
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .status();
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The helper says nothing for as long as the tunnel is up.
    #[test]
    fn a_quiet_helper_stays() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let side = std::thread::spawn(move || helper(port, "t"));
        let (s, _) = listener.accept().unwrap();
        let mut reader = check_token(&s, "t").unwrap();
        let mut s = s;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            writeln!(s, "stop").unwrap();
            let _ = s.shutdown(Shutdown::Write);
        });
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "ok");
        side.join().unwrap().unwrap();
    }

    /// A tunnel that stays up, then one that stops, with the real programs
    /// but without admin: `LEONIDA_TEST_EXE` is a built Leonida.
    #[test]
    #[ignore = "needs a built Leonida"]
    fn a_tunnel_stays_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut process = Command::new(std::env::var("LEONIDA_TEST_EXE").unwrap())
            .args([ARG, &port.to_string(), "t"])
            .spawn()
            .unwrap();
        let (s, _) = listener.accept().unwrap();
        let reader = check_token(&s, "t").unwrap();
        let (tx, ends) = mpsc::channel();
        let mut h = Helper::listen(s, reader, move |e| {
            let _ = tx.send(e);
        });
        let config = serde_json::json!({
            "log": { "loglevel": "warning" },
            "inbounds": [{ "listen": "127.0.0.1", "port": 18809, "protocol": "socks" }],
            "outbounds": [{ "protocol": "freedom" }],
        });
        let up = || TcpStream::connect("127.0.0.1:18809").is_ok();
        for _ in 0..2 {
            assert!(h.start(&config).is_ok());
            assert!(ends.recv_timeout(Duration::from_secs(15)).is_err() && up());
            let asked = Instant::now();
            assert!(h.stop().is_ok());
            // Not killed: then xray would leave a tunnel's routes behind.
            assert!(
                asked.elapsed() < Duration::from_secs(3),
                "{:?}",
                asked.elapsed()
            );
            assert!(ends.recv_timeout(Duration::from_secs(5)).is_err() && !up());
        }
        assert!(h.start(&config).is_ok());
        let _ = process.kill();
        let _ = process.wait();
        assert!(matches!(
            ends.recv_timeout(Duration::from_secs(5)),
            Ok(Ended::Helper)
        ));
        std::thread::sleep(Duration::from_secs(1));
        assert!(!up());
    }

    /// Names are looked up inside the tunnel, and as before once it's gone,
    /// whether it was stopped or killed. Needs root and tcpdump, with xray next
    /// to the test program.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "needs root, and changes the system's DNS"]
    fn names_stay_inside() {
        let sh = |line: &str| {
            let out = Command::new("sh").args(["-c", line]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let outside = sh(if cfg!(target_os = "macos") {
            "route -n get default | awk '/interface:/ {print $2}'"
        } else {
            "ip route show default | sed 's/.* dev //; s/ .*//' | head -1"
        });
        let look_up = |name: &str| {
            sh(&if cfg!(target_os = "macos") {
                format!("dscacheutil -q host -a name {name}")
            } else {
                // The second asks systemd-resolved directly, where there is one.
                format!("getent ahosts {name}; resolvectl query {name} 2>/dev/null")
            })
        };
        // The lookups seen on the way out, around the tunnel.
        let leaks = |n: u32| {
            let mut dump = Command::new("tcpdump")
                .args(["-n", "-l", "-i", &outside, "udp port 53"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            std::thread::sleep(Duration::from_secs(2));
            let name = format!("leonida-{n}-{}.example.com", std::process::id());
            look_up(&name);
            std::thread::sleep(Duration::from_secs(2));
            let _ = Command::new("kill").arg(dump.id().to_string()).status();
            let _ = dump.wait();
            let seen = std::io::read_to_string(dump.stdout.take().unwrap()).unwrap();
            let ours: Vec<_> = seen.lines().filter(|l| l.contains(&name)).collect();
            ours.join("\n")
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = crate::settings::Settings::default();
        let mut config = crate::xray::config("socks://127.0.0.1:9#t", &settings).unwrap();
        // Straight out, in place of a server.
        config["outbounds"][0] = serde_json::json!({ "tag": "proxy", "protocol": "freedom" });
        // A real one only connects to its server, which the tunnel leaves out.
        // This one connects to everything, so on a Mac it's kept out by hand.
        #[cfg(target_os = "macos")]
        {
            let route = Command::new("route")
                .args(["-n", "get", "default"])
                .output()
                .unwrap();
            let route = String::from_utf8_lossy(&route.stdout).to_string();
            let name = route
                .lines()
                .find_map(|l| l.trim().strip_prefix("interface: "));
            config["outbounds"][0]["streamSettings"]["sockopt"]["interface"] =
                name.unwrap().trim().into();
        }
        crate::xray::tunnel(&mut config, &settings, None);
        let start = || {
            let notify = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            Core::start(&config.to_string(), notify).unwrap()
        };

        assert!(
            !leaks(1).is_empty(),
            "nothing seen on {outside} without a tunnel"
        );
        let mut core = start();
        let found = look_up("one.one.one.one");
        let leaked = leaks(2);
        assert!(core.stop());
        assert!(
            found.contains("1.1.1.1") || found.contains("1.0.0.1"),
            "{found}"
        );
        assert!(leaked.is_empty(), "went around the tunnel: {leaked}");
        assert!(!leaks(3).is_empty(), "the system's DNS didn't come back");

        let mut core = start();
        let _ = core.child.kill();
        let _ = core.child.wait();
        std::thread::sleep(Duration::from_secs(2));
        assert!(
            !leaks(4).is_empty(),
            "the system's DNS didn't come back after a crash"
        );
    }

    /// The kill switch around a real tunnel: with it up everything goes
    /// through, and once it's gone, however that happened, nothing goes at all.
    /// Needs admin, with xray next to the test program.
    #[test]
    #[ignore = "needs admin, and blocks this computer's internet for a moment"]
    fn nothing_gets_out_without_it() {
        struct Lower;
        impl Drop for Lower {
            fn drop(&mut self) {
                let _ = barrier::lower();
            }
        }
        let open = || {
            let to = "1.1.1.1:443".parse().unwrap();
            TcpStream::connect_timeout(&to, Duration::from_secs(5)).is_ok()
        };
        // Loads a page, as what's in the tunnel answers a connect by itself.
        let loads = || {
            let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
            Command::new("curl")
                .args(["-s", "-m", "10", "-o", null, "https://1.1.1.1/"])
                .status()
                .unwrap()
                .success()
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = crate::settings::Settings::default();
        let mut config = crate::xray::config("socks://127.0.0.1:9#t", &settings).unwrap();
        // Straight out, in place of a server.
        config["outbounds"][0] = serde_json::json!({ "tag": "proxy", "protocol": "freedom" });
        crate::xray::tunnel(&mut config, &settings, None);
        barrier::mark(&mut config);
        let start = || {
            let notify = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            Core::start(&config.to_string(), notify).unwrap()
        };
        assert!(open() && loads(), "no internet to begin with");
        let _end = Lower;
        let mut plan = Plan::default();
        for killed in [false, true] {
            plan.tunnels.clear();
            barrier::raise(&plan).unwrap();
            assert!(!open(), "it got out before the tunnel");
            let mut core = start();
            plan.tunnels = vec![barrier::OWN];
            barrier::raise(&plan).unwrap();
            assert!(loads(), "nothing goes through the tunnel");
            if killed {
                let _ = core.child.kill();
                let _ = core.child.wait();
                std::thread::sleep(Duration::from_secs(2));
            }
            assert!(core.stop());
            assert!(!open() && !loads(), "it got out without the tunnel");
        }
        barrier::lower().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert!(open() && loads(), "still blocked");
    }

    /// A tunnel for apps that comes beside a running proxy, with the kill
    /// switch after it: apps go through the proxy, and what was downloading
    /// through that never stops. Needs admin, with xray next to the test
    /// program.
    #[test]
    #[ignore = "needs admin, and changes this computer's routes for a moment"]
    fn apps_join_a_running_proxy() {
        use crate::settings::{Mode, Settings};
        use std::net::{IpAddr, ToSocketAddrs};
        struct End(Child);
        impl Drop for End {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = barrier::lower();
            }
        }
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let loads = || {
            Command::new("curl")
                .args(["-s", "-m", "10", "-o", null, "https://1.1.1.1/"])
                .status()
                .unwrap()
                .success()
        };
        let settings = Settings {
            mode: Mode::All,
            ..Settings::default()
        };
        let mut config = crate::xray::config("socks://127.0.0.1:9#t", &settings).unwrap();
        // Straight out, in place of a server.
        config["outbounds"][0] = serde_json::json!({ "tag": "proxy", "protocol": "freedom" });
        let ports = crate::xray::free_ports(&settings);
        crate::xray::listen(&mut config, ports);
        let door = crate::xray::door(&mut config).unwrap();
        let dir = std::env::temp_dir().join("leonida-joins");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.json");
        std::fs::write(&file, config.to_string()).unwrap();
        let mut main = End(Command::new(xray_path().unwrap())
            .args(["run", "-c"])
            .arg(&file)
            .stdout(Stdio::null())
            .spawn()
            .unwrap());
        std::thread::sleep(Duration::from_secs(2));

        // About 25 seconds, from what stands in for the server.
        let server = "speed.cloudflare.com";
        let size = 5_000_000;
        let download = Command::new("curl")
            .args(["-s", "-S", "-4", "-m", "90", "--limit-rate", "200k"])
            .args(["-w", "%{size_download}", "-o", null, "-x"])
            .arg(format!(
                "socks5h://leonida:{}@127.0.0.1:{}",
                door.password, door.port
            ))
            .arg(format!("https://{server}/__down?bytes={size}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_secs(3));

        let servers: Vec<(String, Ipv4Addr)> = (server, 0)
            .to_socket_addrs()
            .unwrap()
            .filter_map(|a| match a.ip() {
                IpAddr::V4(ip) => Some((server.to_string(), ip)),
                IpAddr::V6(_) => None,
            })
            .collect();
        let mut beside = crate::xray::beside(&settings, &door, &servers, &serde_json::Value::Null);
        barrier::mark(&mut beside);
        let api = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = api.local_addr().unwrap().port();
        drop(api);
        crate::xray::count(&mut beside, &format!("127.0.0.1:{port}"), true);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let notify = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut core = Core::start(&beside.to_string(), notify).unwrap();
        if !loads() {
            let said = |bin: &str, args: &[&str]| {
                let out = Command::new(bin).args(args).output().unwrap();
                let all = [out.stdout, out.stderr].concat();
                String::from_utf8_lossy(&all)
                    .replace('\r', "")
                    .replace('\n', " | ")
            };
            let door = format!(
                "socks5h://leonida:{}@127.0.0.1:{}",
                door.password, door.port
            );
            panic!(
                "nothing goes through the tunnel. Itself: {} Through the proxy: {} Routes: {}",
                said("curl", &["-sSv", "-m", "5", "-o", null, "https://1.1.1.1/"]),
                said(
                    "curl",
                    &[
                        "-sS",
                        "-m",
                        "5",
                        "-o",
                        null,
                        "-x",
                        &door,
                        "https://1.1.1.1/"
                    ]
                ),
                said("netstat", &["-rn"]),
            );
        }

        // Browsers only, then apps again.
        let rules = |mode| {
            let mut all = beside["routing"]["rules"].as_array().unwrap().clone();
            let settings = Settings {
                mode,
                ..Settings::default()
            };
            all.extend(crate::xray::app_rules(&settings));
            crate::engine::set_rules(port, &all, &dir).unwrap();
        };
        rules(Mode::Proxy);
        assert!(loads(), "apps have no internet without the tunnel");
        rules(Mode::All);

        let plan = Plan {
            servers: servers.iter().map(|(_, ip)| IpAddr::V4(*ip)).collect(),
            lan: false,
            tunnels: vec![barrier::OWN],
        };
        barrier::raise(&plan).unwrap();
        assert!(loads(), "nothing goes through with the kill switch on");

        let done = download.wait_with_output().unwrap();
        let got = String::from_utf8_lossy(&done.stdout).to_string();
        let why = String::from_utf8_lossy(&done.stderr).to_string();
        assert!(
            done.status.success(),
            "the download stopped at {got}: {why}"
        );
        assert_eq!(got.trim(), size.to_string());

        // It really was the proxy that everything went through.
        let _ = main.0.kill();
        let _ = main.0.wait();
        assert!(!loads(), "it went around the proxy");
        assert!(core.stop());
        barrier::lower().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert!(loads(), "no internet afterwards");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Leonida's and the helper's side together, without admin or xray.
    #[test]
    fn talks_to_the_helper() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let t = token().unwrap();
        assert_eq!(t.len(), 64);
        assert_ne!(t, token().unwrap());
        assert!(same(&t, &t) && !same(&t, &t[1..]) && !same("ab", "ac"));
        let t2 = t.clone();
        let side = std::thread::spawn(move || helper(port, &t2));
        let (s, _) = listener.accept().unwrap();
        let reader = check_token(&s, &t).unwrap();
        let (tx, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for l in reader.lines().map_while(Result::ok) {
                let _ = tx.send(l);
            }
        });
        let mut h = Helper { stream: s, replies };
        assert!(h.ask("stop", 5).is_ok());
        let ask = Lookup {
            hosts: vec!["192.0.2.4".into()],
            dns: Vec::new(),
        };
        let found = h.find(&ask).ok().unwrap();
        assert_eq!(found["192.0.2.4"], Ipv4Addr::new(192, 0, 2, 4));
        assert!(matches!(h.ask("block {}", 5), Err(Failed::Refused(_))));
        h.close();
        side.join().unwrap().unwrap();
    }
}
