//! ADR-0088 Amendment B: the TCP ports that a set of processes listens on, for the node's own preview suggestions.
//!
//! [`ListenerScan::round`] answers which of the given processes hold a TCP socket in the listening state on an address a preview
//! forward reaches (`127.0.0.1`, `::1`, or every address). It keeps what it learnt between rounds, so a round that finds nothing new
//! asks the system for one table only, never for every process's descriptors:
//! - Linux: the kernel's socket diagnostics (`NETLINK_SOCK_DIAG`, as `ss` asks) give every listening TCP socket's address, port and
//!   inode, and only those: the kernel filters by state, so the cost follows the machine's listeners, not its connections
//!   (`/proc/net/tcp` lists every connection and took about 3 ms for 700 of them; it stays the fallback). Only a socket inode the
//!   last round did not have makes the scan read the processes' `fd` links to find its owner.
//! - macOS: no socket table lists the owners, so every round walks the given processes' descriptors (`proc_pidinfo(PROC_PIDLISTFDS)`,
//!   then `proc_pidfdinfo(PROC_PIDFDSOCKETINFO)` for each socket) and keeps the TCP sockets in the listening state: about 0.05 ms for
//!   eight processes of 150 open files each (release build, an M-series Mac), so [`ListenerScan::looked`] stays false and the node's
//!   back-off follows the round's cost. Nothing is remembered between rounds.
//! - Windows: `GetExtendedTcpTable(TCP_TABLE_OWNER_MODULE_LISTENER)` lists every listening TCP socket with its owning pid and the
//!   time it was made, one call per family, so no process is opened. A (pid, port) pair takes the place of Linux's inode: only a pair
//!   the last round did not have asks for the processes, and it is theirs when its pid is one of them and the process under that pid
//!   started no later than the socket was made, so a pid the system gave to another program since never names that program's
//!   listener.
//! - Elsewhere: unsupported (`Unsupported`).
//!
//! Each [`Listener`] names its sockets too (`socket`, t-12344), so a caller can tell a server that closed its port and opened it
//! again from one that kept listening: Linux the socket's inode, Windows when its latest socket was made (the system clock's, about
//! 16 ms a tick, so two sockets made within one tick look the same), macOS the kernel's socket (`soi_so`, which the kernel may give a
//! later socket once this one is gone). A port held by several sockets (IPv4 and IPv6) gets
//! one number for all of them ([`sockets_id`]).

use std::collections::HashMap;
use std::io;

/// A TCP port in the listening state, held by process `pid`, one per (pid, port).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Listener {
    pub pid: u32,
    pub port: u16,
    /// Which sockets hold the port (see the module's notes): a server that closes the port and opens it again gets another number,
    /// one that keeps listening keeps it. 0 when the system did not say.
    pub socket: u64,
    /// Which loopback addresses the port is held on.
    pub reach: Reach,
}

/// Which loopback addresses a listening socket answers on (t-12639): a connection to `localhost` tries both, and two programs can hold
/// one port, each on its own address.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Reach {
    /// `127.0.0.1` (or every IPv4 address).
    pub v4: bool,
    /// `::1` (or every IPv6 address).
    pub v6: bool,
}

impl Reach {
    /// Of a socket on `ip`, one of the addresses this module keeps. `::` is taken for both: whether it leaves IPv4 out is not read.
    fn of(ip: std::net::IpAddr) -> Self {
        match ip {
            std::net::IpAddr::V4(_) => Self {
                v4: true,
                v6: false,
            },
            std::net::IpAddr::V6(v6) => Self {
                v4: v6.is_unspecified() || v6.to_ipv4_mapped().is_some(),
                v6: v6.to_ipv4_mapped().is_none(),
            },
        }
    }

    fn and(self, other: Self) -> Self {
        Self {
            v4: self.v4 || other.v4,
            v6: self.v6 || other.v6,
        }
    }
}

/// One number for the sockets that hold one (pid, port): the socket's own when there is one, else a mix of them all in order, so a
/// change of any of them changes it (so one of two sockets closing makes it start over: a later card, never a false one). Unknown
/// sockets (0) are left out; none known gives 0.
fn sockets_id(mut ids: Vec<u64>) -> u64 {
    ids.retain(|&id| id != 0);
    ids.sort_unstable();
    ids.dedup();
    match ids.as_slice() {
        [] => 0,
        [one] => *one,
        many => many.iter().fold(0xcbf2_9ce4_8422_2325, |h: u64, id| {
            (h ^ id).wrapping_mul(0x0000_0100_0000_01b3)
        }),
    }
}

/// The listeners of (pid, port, socket, reach) rows: one per (pid, port), sorted, with [`sockets_id`] of its sockets.
fn by_port(rows: impl IntoIterator<Item = (u32, u16, u64, Reach)>) -> Vec<Listener> {
    let mut by: std::collections::BTreeMap<(u32, u16), (Vec<u64>, Reach)> =
        std::collections::BTreeMap::new();
    for (pid, port, socket, reach) in rows {
        let e = by.entry((pid, port)).or_default();
        e.0.push(socket);
        e.1 = e.1.and(reach);
    }
    by.into_iter()
        .map(|((pid, port), (sockets, reach))| Listener {
            pid,
            port,
            socket: sockets_id(sockets),
            reach,
        })
        .collect()
}

/// What one round learns, kept for the next ([`ListenerScan::round`]).
#[derive(Debug, Default)]
pub struct ListenerScan {
    /// A listening socket seen in an earlier round (Linux: its inode; Windows: its owner and port, [`pair_key`]), with its port and
    /// its owner among the processes asked about then (`None`: none of them held it, or it could not be told).
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    known: HashMap<u64, (u16, Option<u32>)>,
    /// Whether the last round read the processes' descriptors (it found a listening socket it had not seen).
    looked: bool,
}

impl ListenerScan {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the listening sockets no given process held when they were first seen, so the next round looks for their owners again.
    /// The node calls it when the set of agents changes: a process may listen before the node knows it as an agent's (an agent's
    /// process is started without the supervisor's lock and put in its place after, t-6088), and its socket would otherwise stay
    /// no-one's while it listens.
    pub fn forget_unowned(&mut self) {
        self.known.retain(|_, (_, owner)| owner.is_some());
    }

    /// Whether the last round looked for owners among the processes (a new listening socket): such a round costs in proportion to
    /// their descriptors, and the others in proportion to the machine's listeners.
    pub fn looked(&self) -> bool {
        self.looked
    }

    /// The listening TCP ports on a reachable address (`127.0.0.1`, `::1`, `0.0.0.0`, `::`) held by one of the processes
    /// `pids` names, sorted. `pids` is asked only in a round that found a listening socket the last rounds had not seen; a socket
    /// none of those processes held then is not looked at again while it listens (a process cannot take over another's socket
    /// except by inheriting it, and an inherited socket is still the one the parent made).
    pub fn round(&mut self, pids: impl FnOnce() -> Vec<u32>) -> io::Result<Vec<Listener>> {
        #[cfg(target_os = "linux")]
        {
            let table = match diag::listening() {
                Ok(table) => table,
                Err(_) => proc_listening()?,
            };
            // The inode is the socket.
            Ok(self.settle(table, |inode| inode, pids, linux_owners))
        }
        #[cfg(target_os = "macos")]
        {
            self.looked = false;
            Ok(by_port(
                crate::macos::listening(&pids())
                    .into_iter()
                    .filter(|(_, addr, _)| reachable_ip(addr.ip()))
                    .map(|(pid, addr, so)| (pid, addr.port(), so, Reach::of(addr.ip()))),
            ))
        }
        #[cfg(windows)]
        {
            let mut made: HashMap<u64, u64> = HashMap::new();
            let mut table = Vec::new();
            for (pid, addr, at) in crate::windows::tcp_listeners()? {
                if !reachable_ip(addr.ip()) {
                    continue;
                }
                let key = pair_key(pid, addr.port());
                // A pair's latest socket (an IPv4 and an IPv6 one): its owner started before every one of them.
                let latest = made.entry(key).or_insert(0);
                *latest = (*latest).max(at);
                table.push((key, addr.port(), Reach::of(addr.ip())));
            }
            let socket_of = |key: u64| made.get(&key).copied().unwrap_or(0);
            Ok(self.settle(table, socket_of, pids, |pids, new| {
                new.iter()
                    .filter_map(|&key| {
                        let pid = (key >> 16) as u32;
                        // `process_start_time` promises only equality across systems, but on Windows it is the process's creation
                        // FILETIME (`winproc::start_time`), the clock and unit of the row's `liCreateTimestamp`, so the order holds.
                        let started = pids
                            .contains(&pid)
                            .then(|| crate::process_start_time(pid))
                            .flatten();
                        born_before(started, made.get(&key).copied().unwrap_or(0))
                            .then_some((key, pid))
                    })
                    .collect()
            }))
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            let _ = pids;
            Err(crate::unsupported())
        }
    }

    /// One round over a socket table (`(inode, port, reach)` of every reachable listening socket): what is no longer listening is
    /// forgotten; what is new is given an owner by `owners(pids, new inodes)`; the answer is every known socket with an owner, with
    /// `socket_of(inode)` as its socket.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))] // macOS walks every round
    fn settle(
        &mut self,
        table: Vec<(u64, u16, Reach)>,
        socket_of: impl Fn(u64) -> u64,
        pids: impl FnOnce() -> Vec<u32>,
        owners: impl FnOnce(&[u32], &[u64]) -> HashMap<u64, u32>,
    ) -> Vec<Listener> {
        let mut now: HashMap<u64, (u16, Reach)> = HashMap::with_capacity(table.len());
        for (inode, port, reach) in table {
            // Windows: one key for a pair's IPv4 and IPv6 sockets.
            let e = now.entry(inode).or_insert((port, reach));
            e.1 = e.1.and(reach);
        }
        self.known.retain(|inode, _| now.contains_key(inode));
        let new: Vec<u64> = now
            .keys()
            .filter(|i| !self.known.contains_key(*i))
            .copied()
            .collect();
        self.looked = !new.is_empty();
        if self.looked {
            let found = owners(&pids(), &new);
            for inode in new {
                self.known
                    .insert(inode, (now[&inode].0, found.get(&inode).copied()));
            }
        }
        by_port(self.known.iter().filter_map(|(inode, (port, pid))| {
            pid.map(|pid| (pid, *port, socket_of(*inode), now[inode].1))
        }))
    }
}

/// Windows: a listening socket's key in [`ListenerScan`]'s memory, its owner and port (the system's table names no inode).
#[cfg_attr(not(windows), allow(dead_code))]
fn pair_key(pid: u32, port: u16) -> u64 {
    (u64::from(pid) << 16) | u64::from(port)
}

/// Windows: whether the process now under a listener's pid can be the one that made the socket: it runs (`started`, its start time)
/// and started no later than the socket was made (`made`, same clock and unit, 0 when the system did not say, which is not held
/// against it). A later start means the pid was given to another program after the socket's owner ended.
#[cfg_attr(not(windows), allow(dead_code))]
fn born_before(started: Option<u64>, made: u64) -> bool {
    started.is_some_and(|s| made == 0 || s <= made)
}

/// Every reachable listening socket as `/proc/net/tcp{,6}` lists it (the fallback when the socket diagnostics cannot be asked).
#[cfg(target_os = "linux")]
fn proc_listening() -> io::Result<Vec<(u64, u16, Reach)>> {
    let mut table = Vec::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        match std::fs::read_to_string(file) {
            Ok(text) => table.extend(listening_rows(&text)),
            // A system without IPv6 has no `tcp6`.
            Err(e) if e.kind() == io::ErrorKind::NotFound && file.ends_with('6') => {}
            Err(e) => return Err(e),
        }
    }
    Ok(table)
}

/// Linux's socket diagnostics over netlink (`linux/inet_diag.h`, `linux/sock_diag.h`): one dump request per address family for TCP
/// sockets in the listening state. The structures are the kernel's stable ABI, declared here because `libc` does not have them.
#[cfg(target_os = "linux")]
mod diag {
    use std::io;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::{reachable_ip, Reach};

    const NETLINK_SOCK_DIAG: libc::c_int = 4;
    const SOCK_DIAG_BY_FAMILY: u16 = 20;
    const TCP_LISTEN: u32 = 10;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SockId {
        sport: [u8; 2],
        dport: [u8; 2],
        src: [u8; 16],
        dst: [u8; 16],
        interface: u32,
        cookie: [u32; 2],
    }

    #[repr(C)]
    struct Request {
        header: libc::nlmsghdr,
        family: u8,
        protocol: u8,
        ext: u8,
        pad: u8,
        states: u32,
        id: SockId,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Message {
        family: u8,
        state: u8,
        timer: u8,
        retrans: u8,
        id: SockId,
        expires: u32,
        rqueue: u32,
        wqueue: u32,
        uid: u32,
        inode: u32,
    }

    /// A netlink socket, closed when dropped.
    struct Socket(libc::c_int);

    impl Drop for Socket {
        fn drop(&mut self) {
            // SAFETY: a descriptor this value opened and owns; closed once.
            unsafe { libc::close(self.0) };
        }
    }

    /// `(inode, port, reach)` of every TCP socket listening on a reachable address, IPv4 and IPv6.
    pub(super) fn listening() -> io::Result<Vec<(u64, u16, Reach)>> {
        // SAFETY: plain socket creation; the descriptor is checked and owned by `Socket`.
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
                NETLINK_SOCK_DIAG,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let sock = Socket(fd);
        let mut out = Vec::new();
        for (family, seq) in [(libc::AF_INET, 1u32), (libc::AF_INET6, 2u32)] {
            // Both are small constants (2 and 10).
            dump(&sock, family as u8, seq, &mut out)?;
        }
        Ok(out)
    }

    fn dump(
        sock: &Socket,
        family: u8,
        seq: u32,
        out: &mut Vec<(u64, u16, Reach)>,
    ) -> io::Result<()> {
        let len = std::mem::size_of::<Request>();
        let req = Request {
            header: libc::nlmsghdr {
                // 72 bytes.
                nlmsg_len: len as u32,
                nlmsg_type: SOCK_DIAG_BY_FAMILY,
                // NLM_F_REQUEST | NLM_F_DUMP: 0x301.
                nlmsg_flags: (libc::NLM_F_REQUEST | libc::NLM_F_DUMP) as u16,
                nlmsg_seq: seq,
                nlmsg_pid: 0,
            },
            family,
            // 6.
            protocol: libc::IPPROTO_TCP as u8,
            ext: 0,
            pad: 0,
            states: 1 << TCP_LISTEN,
            id: SockId::default(),
        };
        // SAFETY: the kernel's address (all zero but the family) and a request of `len` bytes that lives for the call.
        let sent = unsafe {
            let mut to: libc::sockaddr_nl = std::mem::zeroed();
            to.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            libc::sendto(
                sock.0,
                (&req as *const Request).cast(),
                len,
                0,
                (&to as *const libc::sockaddr_nl).cast(),
                std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if sent < 0 {
            return Err(io::Error::last_os_error());
        }
        // u32-aligned, as netlink messages are.
        let mut buf = vec![0u32; 8192];
        loop {
            // SAFETY: receives at most the buffer's size in bytes into it.
            let got = unsafe { libc::recv(sock.0, buf.as_mut_ptr().cast(), buf.len() * 4, 0) };
            if got < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            // SAFETY: the u32 buffer seen as the bytes the kernel wrote (`got` of them, at most its size).
            let bytes =
                unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), got as usize) };
            if parse(bytes, seq, out)? {
                return Ok(());
            }
        }
    }

    /// Reads the messages of one `recv`; true once the dump is done.
    fn parse(mut bytes: &[u8], seq: u32, out: &mut Vec<(u64, u16, Reach)>) -> io::Result<bool> {
        let head = std::mem::size_of::<libc::nlmsghdr>();
        while bytes.len() >= head {
            // SAFETY: at least a header's bytes are there; read unaligned.
            let h: libc::nlmsghdr = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast()) };
            let len = h.nlmsg_len as usize;
            if len < head || len > bytes.len() {
                return Err(io::Error::other("a short netlink message"));
            }
            if h.nlmsg_seq == seq {
                match i32::from(h.nlmsg_type) {
                    libc::NLMSG_DONE => return Ok(true),
                    libc::NLMSG_ERROR => {
                        return Err(io::Error::other("the socket diagnostics refused"))
                    }
                    _ if h.nlmsg_type == SOCK_DIAG_BY_FAMILY
                        && len >= head + std::mem::size_of::<Message>() =>
                    {
                        // SAFETY: the message's bytes hold at least a `Message` after its header; read unaligned.
                        let m: Message =
                            unsafe { std::ptr::read_unaligned(bytes[head..].as_ptr().cast()) };
                        if let Some(entry) = entry(&m) {
                            out.push(entry);
                        }
                    }
                    _ => {}
                }
            }
            // Messages are 4-byte aligned.
            let next = (len + 3) & !3;
            bytes = bytes.get(next..).unwrap_or(&[]);
        }
        Ok(false)
    }

    /// A listening socket's `(inode, port, reach)` when its address is one a forward reaches.
    fn entry(m: &Message) -> Option<(u64, u16, Reach)> {
        let port = u16::from_be_bytes(m.id.sport);
        let a = m.id.src;
        let ip = match i32::from(m.family) {
            libc::AF_INET => IpAddr::V4(Ipv4Addr::new(a[0], a[1], a[2], a[3])),
            libc::AF_INET6 => IpAddr::V6(Ipv6Addr::from(a)),
            _ => return None,
        };
        (reachable_ip(ip) && m.inode != 0).then(|| (u64::from(m.inode), port, Reach::of(ip)))
    }
}

/// The rows of `/proc/net/tcp` or `/proc/net/tcp6` in the listening state (`0A`) on a reachable address: `(inode, port, reach)`.
/// A row that does not parse is skipped.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // Windows and macOS follow (ADR-0088 Amendment B)
fn listening_rows(text: &str) -> Vec<(u64, u16, Reach)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let local = cols.nth(1)?;
            let state = cols.nth(1)?;
            if state != "0A" {
                return None;
            }
            // uid, timeout, then the inode: columns 7, 8 and 9 of the row.
            let inode: u64 = cols.nth(5)?.parse().ok()?;
            let (addr, port) = local.split_once(':')?;
            let port = u16::from_str_radix(port, 16).ok()?;
            let ip = reachable(addr)?;
            (inode != 0).then(|| (inode, port, Reach::of(ip)))
        })
        .collect()
}

/// A local address of `/proc/net/tcp{,6}` (hex, each 32-bit word in the machine's byte order as the kernel prints it), when it is
/// one a forward reaches: `127.0.0.1`, `0.0.0.0`, `::1`, `::`, or IPv4 `127.0.0.1` or `0.0.0.0` mapped into IPv6.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // Windows and macOS follow (ADR-0088 Amendment B)
fn reachable(hex: &str) -> Option<std::net::IpAddr> {
    let words: Option<Vec<u32>> = (0..hex.len() / 8)
        .map(|i| {
            hex.get(i * 8..i * 8 + 8)
                .and_then(|w| u32::from_str_radix(w, 16).ok())
        })
        .collect();
    let words = words.filter(|_| hex.len().is_multiple_of(8))?;
    // Each word as the kernel holds it: the first address byte is the word's lowest on a little-endian machine.
    let bytes: Vec<u8> = words
        .iter()
        .flat_map(|w| {
            if cfg!(target_endian = "little") {
                w.to_le_bytes()
            } else {
                w.to_be_bytes()
            }
        })
        .collect();
    let ip = if let Ok(v4) = <[u8; 4]>::try_from(bytes.as_slice()) {
        std::net::IpAddr::from(v4)
    } else {
        std::net::IpAddr::from(<[u8; 16]>::try_from(bytes.as_slice()).ok()?)
    };
    reachable_ip(ip).then_some(ip)
}

/// An address a preview forward reaches: `127.0.0.1`, `0.0.0.0`, and what [`reachable_v6`] accepts.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    allow(dead_code)
)]
fn reachable_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.octets() == [127, 0, 0, 1] || v4.is_unspecified(),
        std::net::IpAddr::V6(v6) => reachable_v6(v6.octets()),
    }
}

/// Whether an IPv6 address (network order) is one a forward reaches: `::1`, `::`, or `127.0.0.1` or `0.0.0.0` mapped.
fn reachable_v6(octets: [u8; 16]) -> bool {
    let v6 = std::net::Ipv6Addr::from(octets);
    v6.is_loopback()
        || v6.is_unspecified()
        || v6
            .to_ipv4_mapped()
            .is_some_and(|v4| v4.octets() == [127, 0, 0, 1] || v4.is_unspecified())
}

/// Which of `pids` holds each socket inode of `wanted` (`/proc/<pid>/fd/*` links that read `socket:[<inode>]`). A process that is
/// gone or not ours to read holds none.
#[cfg(target_os = "linux")]
fn linux_owners(pids: &[u32], wanted: &[u64]) -> HashMap<u64, u32> {
    let mut out = HashMap::new();
    for pid in pids {
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(link) = std::fs::read_link(fd.path()) else {
                continue;
            };
            let Some(inode) = link
                .to_str()
                .and_then(|l| l.strip_prefix("socket:["))
                .and_then(|l| l.strip_suffix(']'))
                .and_then(|l| l.parse::<u64>().ok())
            else {
                continue;
            };
            if wanted.contains(&inode) {
                out.entry(inode).or_insert(*pid);
            }
        }
        if out.len() == wanted.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const V4: Reach = Reach {
        v4: true,
        v6: false,
    };
    const V6: Reach = Reach {
        v4: false,
        v6: true,
    };
    const BOTH: Reach = Reach { v4: true, v6: true };

    /// A row of `/proc/net/tcp` as the kernel prints it on a little-endian machine.
    fn row(local: &str, state: &str, inode: u64) -> String {
        format!(
            "   0: {local} 00000000:0000 {state} 00000000:00000000 00:00000000 00000000  1000        0 {inode} 1 0000000000000000 100 0 0 10 0"
        )
    }

    const HEAD: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";

    #[cfg(target_endian = "little")]
    #[test]
    fn only_listening_rows_on_a_reachable_address_count() {
        let text = [
            HEAD.to_string(),
            row("0100007F:0BB8", "0A", 11), // 127.0.0.1:3000, listening
            row("00000000:1F90", "0A", 12), // 0.0.0.0:8080
            row("0200007F:1F91", "0A", 13), // 127.0.0.2: no forward reaches it
            row("0101A8C0:1F92", "0A", 14), // 192.168.1.1
            row("0100007F:0BB9", "01", 15), // established, not listening
            row("0100007F:0BBA", "0A", 0),  // no inode (a socket being torn down)
            "garbage".to_string(),
        ]
        .join("\n");
        assert_eq!(listening_rows(&text), [(11, 3000, V4), (12, 8080, V4)]);
        let six = [
            HEAD.to_string(),
            row("00000000000000000000000001000000:0BB8", "0A", 21), // ::1
            row("00000000000000000000000000000000:0BB9", "0A", 22), // ::
            row("0000000000000000FFFF00000100007F:0BBA", "0A", 23), // ::ffff:127.0.0.1
            row("0000000000000000FFFF00000200007F:0BBB", "0A", 24), // ::ffff:127.0.0.2
            row("B80D0120000000000000000001000000:0BBC", "0A", 25), // 2001:db8::1
        ]
        .join("\n");
        assert_eq!(
            listening_rows(&six),
            [(21, 3000, V6), (22, 3001, BOTH), (23, 3002, V4)]
        );
    }

    /// A round asks for the processes and their sockets only when a listening socket is new; one no asked process held is not
    /// looked at again; a socket that stops listening is forgotten, and comes back as new.
    #[test]
    fn owners_are_looked_for_only_when_a_socket_is_new() {
        let mut scan = ListenerScan::new();
        let asked = std::cell::Cell::new(0);
        let mut round = |table: Vec<(u64, u16)>, owners: HashMap<u64, u32>| {
            scan.settle(
                table.into_iter().map(|(i, p)| (i, p, V4)).collect(),
                |inode| inode,
                || {
                    asked.set(asked.get() + 1);
                    vec![7, 8]
                },
                |pids, wanted| {
                    assert_eq!(pids, [7, 8]);
                    owners
                        .into_iter()
                        .filter(|(i, _)| wanted.contains(i))
                        .collect()
                },
            )
        };
        let l = |pid, port, socket| Listener {
            pid,
            port,
            socket,
            reach: V4,
        };
        assert_eq!(
            round(vec![(1, 3000), (2, 22)], HashMap::from([(1, 7)])),
            [l(7, 3000, 1)]
        );
        assert_eq!(asked.get(), 1);
        // Nothing new: no process is asked about, and what was found stays.
        assert_eq!(
            round(vec![(1, 3000), (2, 22)], HashMap::new()),
            [l(7, 3000, 1)]
        );
        assert_eq!(asked.get(), 1);
        // A new socket of process 8.
        assert_eq!(
            round(vec![(1, 3000), (2, 22), (3, 5173)], HashMap::from([(3, 8)])),
            [l(7, 3000, 1), l(8, 5173, 3)]
        );
        assert_eq!(asked.get(), 2);
        // 3000 stopped; when it listens again (a new inode) it is looked for again, and is another socket (t-12344).
        assert_eq!(
            round(vec![(2, 22), (3, 5173)], HashMap::new()),
            [l(8, 5173, 3)]
        );
        assert_eq!(
            round(vec![(2, 22), (3, 5173), (4, 3000)], HashMap::from([(4, 7)])),
            [l(7, 3000, 4), l(8, 5173, 3)]
        );
        assert_eq!(asked.get(), 3);
    }

    /// Windows' memory key keeps an owner and a port apart, and a listener's owner must have started no later than its socket.
    #[test]
    fn a_windows_pair_names_its_owner_only_if_it_started_before_the_socket() {
        assert_eq!(pair_key(7, 3000) >> 16, 7);
        assert_eq!(pair_key(7, 3000) & 0xffff, 3000);
        assert_ne!(pair_key(7, 3000), pair_key(3000, 7));
        assert_eq!(pair_key(u32::MAX, u16::MAX) >> 16, u64::from(u32::MAX));
        assert!(born_before(Some(100), 200), "started before the socket");
        assert!(born_before(Some(200), 200), "in the same tick");
        assert!(
            !born_before(Some(300), 200),
            "a pid reused after the socket's owner ended"
        );
        assert!(!born_before(None, 200), "no process under the pid now");
        assert!(
            born_before(Some(300), 0),
            "the system did not say when the socket was made"
        );
    }

    /// On this machine: the system's table names a listener this test makes, for this process, made after this process started.
    #[cfg(windows)]
    #[test]
    fn the_windows_table_names_a_listener_with_its_owner_and_when_it_was_made() {
        let v4 = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let v6 = std::net::TcpListener::bind(("::1", 0)).ok();
        let me = std::process::id();
        let started = crate::process_start_time(me).unwrap();
        let rows = crate::windows::tcp_listeners().unwrap();
        for l in std::iter::once(&v4).chain(v6.as_ref()) {
            let addr = l.local_addr().unwrap();
            let row = rows.iter().find(|(_, a, _)| *a == addr);
            let (pid, _, made) = row.unwrap_or_else(|| panic!("{addr} not in {rows:?}"));
            assert_eq!(*pid, me);
            // A row without its creation time voids the pid-reuse check (agent-249): said here so a run on Windows shows it.
            if *made == 0 {
                eprintln!("{addr}: the system gave no creation time");
            }
            assert!(*made == 0 || *made >= started, "{made} before {started}");
        }
    }

    /// A socket first seen with no owner among the processes asked about is looked at again after `forget_unowned`, and found then.
    #[test]
    fn an_unowned_socket_is_looked_at_again_once_forgotten() {
        let mut scan = ListenerScan::new();
        let table = || vec![(7u64, 5173u16, V4)];
        let asked = std::cell::Cell::new(0);
        let owners = |pids: &[u32], wanted: &[u64]| {
            asked.set(asked.get() + 1);
            wanted
                .iter()
                .filter(|_| pids.contains(&42))
                .map(|i| (*i, 42))
                .collect::<HashMap<u64, u32>>()
        };
        // The agent is not known yet: the socket is no-one's, and is not looked at again.
        let id = |inode| inode;
        assert!(scan.settle(table(), id, Vec::new, owners).is_empty());
        assert!(scan.settle(table(), id, || vec![42], owners).is_empty());
        assert_eq!(asked.get(), 1);
        scan.forget_unowned();
        assert_eq!(
            scan.settle(table(), id, || vec![42], owners),
            [Listener {
                pid: 42,
                port: 5173,
                socket: 7,
                reach: V4,
            }]
        );
        assert!(scan.looked());
        // An owned socket is kept: forgetting the unowned ones asks nothing again.
        scan.forget_unowned();
        assert_eq!(scan.settle(table(), id, || vec![42], owners).len(), 1);
        assert_eq!(asked.get(), 2);
    }

    /// On this machine the kernel's socket diagnostics and `/proc/net/tcp{,6}` name the same listeners: a loopback one (and an IPv6
    /// one where the machine has IPv6) with the same inode, and neither a listener on another address.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_socket_diagnostics_and_proc_name_the_same_listeners() {
        let v4 = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let v6 = std::net::TcpListener::bind(("::1", 0)).ok();
        let elsewhere = std::net::TcpListener::bind(("127.0.0.2", 0)).ok();
        let ports: Vec<u16> = std::iter::once(&v4)
            .chain(v6.as_ref())
            .map(|l| l.local_addr().unwrap().port())
            .collect();
        let pick = |t: Vec<(u64, u16, Reach)>| {
            let mut t: Vec<_> = t
                .into_iter()
                .filter(|(_, p, _)| ports.contains(p))
                .collect();
            t.sort();
            t
        };
        let from_diag = pick(diag::listening().unwrap());
        assert_eq!(from_diag.len(), ports.len(), "{from_diag:?}");
        assert_eq!(from_diag, pick(proc_listening().unwrap()));
        if let Some(l) = elsewhere {
            // By its socket, not its port: another program may listen on the same number on 127.0.0.1.
            use std::os::fd::AsRawFd;
            let link = std::fs::read_link(format!("/proc/self/fd/{}", l.as_raw_fd())).unwrap();
            let link = link.to_string_lossy().into_owned();
            let inode: u64 = link["socket:[".len()..link.len() - 1].parse().unwrap();
            assert!(!diag::listening()
                .unwrap()
                .iter()
                .any(|(i, _, _)| *i == inode));
        }
    }

    /// t-12344, on this machine: a port this process closes and opens again is held through another socket, and a port that keeps
    /// listening keeps its number. On macOS the kernel may give the new socket the freed one's number, so there it is only shown.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn a_port_opened_again_is_held_through_another_socket() {
        let me = std::process::id();
        let mut scan = ListenerScan::new();
        let socket = |scan: &mut ListenerScan, port: u16| {
            let found = scan.round(|| vec![me]).unwrap();
            found
                .iter()
                .find(|l| l.pid == me && l.port == port)
                .unwrap_or_else(|| panic!("port {port} not in {found:?}"))
                .socket
        };
        let first = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        let before = socket(&mut scan, port);
        assert_eq!(
            socket(&mut scan, port),
            before,
            "the same socket keeps its number"
        );
        drop(first);
        // Past a tick of Windows' clock (about 16 ms), whose time names its sockets there.
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Another test of this binary may take the freed port first: then this one says so and checks nothing more.
        let Ok(again) = std::net::TcpListener::bind(("127.0.0.1", port)) else {
            eprintln!("port {port} was taken before it could be opened again");
            return;
        };
        let after = socket(&mut scan, port);
        drop(again);
        if cfg!(windows) && before == 0 {
            // As in the table test: a row without its creation time names no socket (said so a run on Windows shows it).
            eprintln!("the system gave no creation time for port {port}");
        } else if cfg!(target_os = "macos") {
            eprintln!("macOS: socket {before:#x} then {after:#x} on port {port}");
            assert!(before != 0 && after != 0, "{before} {after}");
        } else {
            assert!(before != 0 && after != before, "{before} then {after}");
        }
    }

    /// On this machine: a listener this test makes is found for this process, and not for another.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn a_listener_is_found_for_the_process_that_holds_it() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = std::process::id();
        let mut scan = ListenerScan::new();
        let found = scan.round(|| vec![me]).unwrap();
        assert!(
            found.iter().any(|l| l.pid == me && l.port == port),
            "{found:?}"
        );
        let mut other = ListenerScan::new();
        assert!(!other
            .round(|| vec![1])
            .unwrap()
            .iter()
            .any(|l| l.port == port));
        drop(listener);
        // This binary's tests run in parallel in this one process: another of them may be given the freed port at once and hold it for
        // a moment, which is again a listener of this pid. So the port must be gone within a short while, not at the very next round.
        let gone = (0..40).any(|_| {
            let gone = !scan
                .round(|| vec![me])
                .unwrap()
                .iter()
                .any(|l| l.port == port);
            if !gone {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            gone
        });
        assert!(
            gone,
            "port {port} still listened on by this process 2 s after its listener was dropped"
        );
    }

    /// On this machine (t-12639): a listener is said with the loopback address it is on, and one port held on both is one listener on both.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn a_listener_says_which_loopback_address_it_is_on() {
        let me = std::process::id();
        let reach = |port: u16| {
            let found = ListenerScan::new().round(|| vec![me]).unwrap();
            let mine: Vec<Reach> = found
                .iter()
                .filter(|l| l.port == port)
                .map(|l| l.reach)
                .collect();
            assert_eq!(mine.len(), 1, "{port}: {found:?}");
            mine[0]
        };
        let v4 = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = v4.local_addr().unwrap().port();
        assert_eq!(reach(port), V4);
        let Ok(v6) = std::net::TcpListener::bind(("::1", port)) else {
            eprintln!("no IPv6 loopback here, or {port} is taken on it");
            return;
        };
        assert_eq!(reach(port), BOTH);
        drop(v4);
        assert_eq!(reach(port), V6);
        drop(v6);
    }

    /// Measurement for ADR-0088 Amendment B on Windows (run by hand: `--ignored --nocapture`): the two table reads, a round with
    /// nothing new (the tables only), and a round with one new listener of this process (the tables, then its start time).
    #[cfg(windows)]
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_a_windows_round() {
        let me = vec![std::process::id()];
        let median = |mut v: Vec<std::time::Duration>| {
            v.sort();
            v[v.len() / 2]
        };
        let table = crate::windows::tcp_listeners().unwrap();
        let rows = table.len();
        // agent-249's question: a row without its creation time (0) leaves only "the pid is in an agent's tree" against a reused pid.
        let untimed = table.iter().filter(|(_, _, made)| *made == 0).count();
        let mut scan = ListenerScan::new();
        scan.round(|| me.clone()).unwrap();
        let quiet: Vec<_> = (0..200)
            .map(|_| {
                let t = std::time::Instant::now();
                scan.round(|| me.clone()).unwrap();
                t.elapsed()
            })
            .collect();
        let fresh: Vec<_> = (0..50)
            .map(|_| {
                let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
                let port = l.local_addr().unwrap().port();
                let t = std::time::Instant::now();
                let found = scan.round(|| me.clone()).unwrap();
                let took = t.elapsed();
                assert!(found.iter().any(|l| l.pid == me[0] && l.port == port));
                drop(l);
                took
            })
            .collect();
        eprintln!(
            "listening sockets {rows} ({untimed} without a creation time): nothing new p50 {:?} max {:?}; one new listener p50 {:?} max {:?}",
            median(quiet.clone()),
            quiet.iter().max().unwrap(),
            median(fresh.clone()),
            fresh.iter().max().unwrap()
        );
    }

    /// Measurement for ADR-0088 Amendment B (run by hand: `--ignored --nocapture`): a round with nothing new (the socket tables
    /// only) and a round with one new listener (the tables, then every given process's descriptors), given every process of this
    /// user, far more than eight agents' trees.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_a_round() {
        let me = std::fs::metadata("/proc/self").map(|m| {
            use std::os::unix::fs::MetadataExt;
            m.uid()
        });
        let pids: Vec<u32> = std::fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
            .filter(|p| {
                use std::os::unix::fs::MetadataExt;
                std::fs::metadata(format!("/proc/{p}"))
                    .is_ok_and(|m| me.as_ref().is_ok_and(|u| *u == m.uid()))
            })
            .collect();
        let timed = |f: &dyn Fn()| {
            let mut v: Vec<_> = (0..100)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed()
                })
                .collect();
            v.sort();
            v[50]
        };
        eprintln!(
            "listeners read: socket diagnostics p50 {:?}, /proc/net/tcp{{,6}} p50 {:?}",
            timed(&|| {
                diag::listening().unwrap();
            }),
            timed(&|| {
                proc_listening().unwrap();
            })
        );
        let rows: usize = ["/proc/net/tcp", "/proc/net/tcp6"]
            .iter()
            .map(|f| std::fs::read_to_string(f).map_or(0, |t| t.lines().count().saturating_sub(1)))
            .sum();
        let mut scan = ListenerScan::new();
        scan.round(|| pids.clone()).unwrap();
        let median = |mut v: Vec<std::time::Duration>| {
            v.sort();
            v[v.len() / 2]
        };
        let quiet: Vec<_> = (0..200)
            .map(|_| {
                let t = std::time::Instant::now();
                scan.round(|| pids.clone()).unwrap();
                t.elapsed()
            })
            .collect();
        let fresh: Vec<_> = (0..50)
            .map(|_| {
                let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
                let t = std::time::Instant::now();
                scan.round(|| pids.clone()).unwrap();
                let took = t.elapsed();
                drop(l);
                took
            })
            .collect();
        eprintln!(
            "tcp rows {rows}, processes {}: nothing new p50 {:?} max {:?}; one new listener p50 {:?} max {:?}",
            pids.len(),
            median(quiet.clone()),
            quiet.iter().max().unwrap(),
            median(fresh.clone()),
            fresh.iter().max().unwrap()
        );
    }
}
