//! Stands between Android's tunnel and OpenVPN or xray, so the tunnel can be
//! swapped while they run.
//!
//! Android only changes which apps its VPN takes in by making a new tunnel,
//! and they only take a new one by connecting to the server again. So they get
//! one end of a socket pair in place of the tunnel, and packets pass between
//! the other end and whichever tunnel is the current one. Below, OpenVPN is
//! whichever of the two it is.

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// The largest packet a tunnel can carry.
const PACKET: usize = 65536;

type Tun = Arc<Mutex<Option<Arc<OwnedFd>>>>;

pub struct Relay {
    /// This end of the pair. OpenVPN has the other.
    ours: Arc<OwnedFd>,
    tun: Tun,
    reader: Option<Reader>,
    writer: Option<JoinHandle<()>>,
}

/// Passes one tunnel's packets to OpenVPN, until it's told to stop.
struct Reader {
    stop: OwnedFd,
    thread: JoinHandle<()>,
}

impl Reader {
    fn stop(self) {
        let one = 1u64;
        unsafe { libc::write(self.stop.as_raw_fd(), (&raw const one).cast(), 8) };
        let _ = self.thread.join();
    }
}

impl Relay {
    /// Start on a tunnel, which is duplicated. Gives the end for OpenVPN.
    pub fn start(tun: RawFd) -> io::Result<(Relay, OwnedFd)> {
        let mut pair = [-1; 2];
        // Each write stays one packet, and the end of either side is seen.
        let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
        if unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, pair.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let [ours, theirs] = pair.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
        let size: libc::c_int = 1 << 20;
        for fd in [&ours, &theirs] {
            // As much as the system allows; the default works too.
            unsafe {
                libc::setsockopt(
                    fd.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    (&raw const size).cast(),
                    size_of_val(&size) as libc::socklen_t,
                )
            };
        }
        // Like the tunnel itself, OpenVPN's end never blocks.
        if unsafe { libc::fcntl(theirs.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let ours = Arc::new(ours);
        let first = Arc::new(copy(tun)?);
        let current: Tun = Arc::new(Mutex::new(Some(first.clone())));
        let reader = read_from(first, ours.clone())?;
        let writer = {
            let (ours, current) = (ours.clone(), current.clone());
            std::thread::spawn(move || write_to(&ours, &current))
        };
        let relay = Relay {
            ours,
            tun: current,
            reader: Some(reader),
            writer: Some(writer),
        };
        Ok((relay, theirs))
    }

    /// Go on with another tunnel.
    pub fn swap(&mut self, tun: RawFd) -> io::Result<()> {
        let next = Arc::new(copy(tun)?);
        let reader = read_from(next.clone(), self.ours.clone())?;
        {
            let mut current = self.tun.lock().unwrap();
            if current.is_none() {
                // OpenVPN ended.
                drop(current);
                reader.stop();
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            *current = Some(next);
        }
        if let Some(old) = self.reader.replace(reader) {
            old.stop();
        }
        Ok(())
    }
}

impl Drop for Relay {
    /// Every copy of the tunnel is closed after this, or the VPN would stay on.
    fn drop(&mut self) {
        unsafe { libc::shutdown(self.ours.as_raw_fd(), libc::SHUT_RDWR) };
        if let Some(r) = self.reader.take() {
            r.stop();
        }
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

fn copy(fd: RawFd) -> io::Result<OwnedFd> {
    unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()
}

fn read_from(tun: Arc<OwnedFd>, ours: Arc<OwnedFd>) -> io::Result<Reader> {
    let stop = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
    if stop < 0 {
        return Err(io::Error::last_os_error());
    }
    let stop = unsafe { OwnedFd::from_raw_fd(stop) };
    let told = stop.try_clone()?;
    let thread = std::thread::spawn(move || {
        let mut packet = vec![0u8; PACKET];
        loop {
            let n = unsafe { libc::read(tun.as_raw_fd(), packet.as_mut_ptr().cast(), PACKET) };
            if n > 0 {
                if !send(&ours, &packet[..n as usize], &told) {
                    return;
                }
                continue;
            }
            // Nothing to read now, or the tunnel is gone and only the end is left.
            let wait = n < 0 && again();
            let events = if wait { libc::POLLIN } else { 0 };
            let fd = if wait { tun.as_raw_fd() } else { -1 };
            if !poll([
                (fd, events),
                (told.as_raw_fd(), libc::POLLIN),
                (ours.as_raw_fd(), 0),
            ]) {
                return;
            }
        }
    });
    Ok(Reader { stop, thread })
}

/// Give OpenVPN a packet. While it's behind, the rest wait in the tunnel.
/// False once this should stop.
fn send(ours: &OwnedFd, packet: &[u8], told: &OwnedFd) -> bool {
    loop {
        let flags = libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL;
        let fd = ours.as_raw_fd();
        if unsafe { libc::send(fd, packet.as_ptr().cast(), packet.len(), flags) } >= 0 {
            return true;
        }
        if !again() {
            return false;
        }
        if !poll([
            (fd, libc::POLLOUT),
            (told.as_raw_fd(), libc::POLLIN),
            (-1, 0),
        ]) {
            return false;
        }
    }
}

/// Wait for the first one. False once another has something, or any ended.
fn poll(fds: [(RawFd, libc::c_short); 3]) -> bool {
    let mut fds = fds.map(|(fd, events)| libc::pollfd {
        fd,
        events,
        revents: 0,
    });
    loop {
        if unsafe { libc::poll(fds.as_mut_ptr(), 3, -1) } >= 0 {
            return fds[1].revents == 0 && fds[2].revents == 0;
        }
        if !again() {
            return false;
        }
    }
}

/// OpenVPN's packets go to whichever tunnel is in use, until it ends.
fn write_to(ours: &OwnedFd, tun: &Tun) {
    let mut packet = vec![0u8; PACKET];
    loop {
        let n = unsafe { libc::recv(ours.as_raw_fd(), packet.as_mut_ptr().cast(), PACKET, 0) };
        if n < 0 && again() {
            continue;
        }
        if n <= 0 {
            break;
        }
        let current = tun.lock().unwrap().clone();
        if let Some(to) = current {
            // A tunnel that's full or closing drops it, as networks do.
            unsafe { libc::write(to.as_raw_fd(), packet.as_ptr().cast(), n as usize) };
        }
    }
    *tun.lock().unwrap() = None;
}

fn again() -> bool {
    matches!(
        io::Error::last_os_error().kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

#[cfg(target_os = "android")]
mod kotlin {
    use super::{Mutex, Relay};
    use jni::{JNIEnv, objects::JObject, sys::jint};
    use std::os::fd::IntoRawFd;

    static RELAY: Mutex<Option<Relay>> = Mutex::new(None);

    /// The descriptor for OpenVPN, which the caller closes, or -1.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_leonida_app_Native_relay(
        _: JNIEnv,
        _: JObject,
        tun: jint,
    ) -> jint {
        let mut relay = RELAY.lock().unwrap();
        *relay = None;
        match Relay::start(tun) {
            Ok((started, theirs)) => {
                *relay = Some(started);
                theirs.into_raw_fd()
            }
            Err(_) => -1,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_leonida_app_Native_swap(
        _: JNIEnv,
        _: JObject,
        tun: jint,
    ) -> jni::sys::jboolean {
        let mut relay = RELAY.lock().unwrap();
        relay.as_mut().is_some_and(|r| r.swap(tun).is_ok()).into()
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_com_leonida_app_Native_unrelay(_: JNIEnv, _: JObject) {
        *RELAY.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for a tunnel: what the system has, and what the app has.
    fn tunnel() -> (OwnedFd, OwnedFd) {
        let mut pair = [-1; 2];
        let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
        assert_eq!(
            unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, pair.as_mut_ptr()) },
            0
        );
        let [a, b] = pair.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
        (a, b)
    }

    fn put(fd: &OwnedFd, what: &[u8]) {
        let n = unsafe { libc::write(fd.as_raw_fd(), what.as_ptr().cast(), what.len()) };
        assert_eq!(n, what.len() as isize);
    }

    /// A packet, or None when the other side is closed.
    fn get(fd: &OwnedFd) -> Option<Vec<u8>> {
        let mut p = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        assert_eq!(unsafe { libc::poll(&mut p, 1, 3000) }, 1, "nothing came");
        let mut b = vec![0u8; PACKET];
        let n = unsafe { libc::read(fd.as_raw_fd(), b.as_mut_ptr().cast(), b.len()) };
        (n > 0).then(|| b[..n as usize].to_vec())
    }

    #[test]
    fn passes_packets_and_swaps() {
        let (system, app) = tunnel();
        let (mut relay, openvpn) = Relay::start(app.as_raw_fd()).unwrap();
        drop(app);
        put(&system, b"out");
        assert_eq!(get(&openvpn).unwrap(), b"out");
        put(&openvpn, &[7; 1500]);
        assert_eq!(get(&system).unwrap(), [7; 1500]);

        let (system2, app2) = tunnel();
        relay.swap(app2.as_raw_fd()).unwrap();
        drop(app2);
        // Nothing holds the first one anymore, and OpenVPN noticed nothing.
        assert_eq!(get(&system), None);
        put(&system2, b"out again");
        assert_eq!(get(&openvpn).unwrap(), b"out again");
        put(&openvpn, b"in again");
        assert_eq!(get(&system2).unwrap(), b"in again");

        drop(relay);
        assert_eq!(get(&system2), None);
        assert_eq!(get(&openvpn), None);
    }

    #[test]
    fn swaps_and_stops_while_openvpn_is_busy() {
        let (system, app) = tunnel();
        let (mut relay, openvpn) = Relay::start(app.as_raw_fd()).unwrap();
        drop(app);
        // More than fits, and OpenVPN reads none of it.
        let mut sent = 0;
        while sent < 20_000 {
            let n = unsafe { libc::write(system.as_raw_fd(), [1u8; 1400].as_ptr().cast(), 1400) };
            if n < 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let n =
                    unsafe { libc::write(system.as_raw_fd(), [1u8; 1400].as_ptr().cast(), 1400) };
                if n < 0 {
                    break;
                }
            }
            sent += 1;
        }
        assert!(sent < 20_000);
        let (system2, app2) = tunnel();
        relay.swap(app2.as_raw_fd()).unwrap();
        drop(app2);
        assert_eq!(get(&system), None);
        drop(relay);
        assert_eq!(get(&system2), None);
        drop(openvpn);
    }

    #[test]
    fn lets_go_when_openvpn_ends() {
        let (system, app) = tunnel();
        let (mut relay, openvpn) = Relay::start(app.as_raw_fd()).unwrap();
        drop(app);
        drop(openvpn);
        assert_eq!(get(&system), None);
        let (_system2, app2) = tunnel();
        assert!(relay.swap(app2.as_raw_fd()).is_err());
    }

    #[test]
    fn keeps_up() {
        let (system, app) = tunnel();
        let (_relay, openvpn) = Relay::start(app.as_raw_fd()).unwrap();
        let count = 300_000;
        let start = std::time::Instant::now();
        let from = std::thread::spawn(move || {
            for _ in 0..count {
                loop {
                    let p = [1u8; 1400];
                    let n = unsafe { libc::write(system.as_raw_fd(), p.as_ptr().cast(), 1400) };
                    if n > 0 {
                        break;
                    }
                    std::thread::yield_now();
                }
            }
            system
        });
        for _ in 0..count {
            assert_eq!(get(&openvpn).unwrap().len(), 1400);
        }
        let bits = count as f64 * 1400.0 * 8.0;
        println!("{:.0} Mbit/s", bits / start.elapsed().as_secs_f64() / 1e6);
        drop(from.join());
    }
}
