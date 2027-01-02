//! Process inspection through `libproc`.

use std::ffi::CStr;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const COMMON_PROGRAM_FOLDERS: &[&str] = &[
    "~/.local/bin",
    "~/bin",
    "~/.cargo/bin",
    "~/.npm-global/bin",
    "~/.bun/bin",
    "~/.deno/bin",
    "~/go/bin",
    "~/.volta/bin",
    "/usr/local/bin",
    "/opt/homebrew/bin",
];

/// Mach absolute-time to nanoseconds ratio as `(numer, denom)`.
#[allow(deprecated)] // `libc` prefers the `mach2` crate; one stable call is not worth a new dependency
fn timebase() -> (u64, u64) {
    // SAFETY: an all-zero mach_timebase_info is a valid out-buffer.
    let mut tb: libc::mach_timebase_info = unsafe { std::mem::zeroed() };
    // SAFETY: valid out-pointer.
    unsafe { libc::mach_timebase_info(&mut tb) };
    if tb.denom == 0 {
        (1, 1)
    } else {
        (u64::from(tb.numer), u64::from(tb.denom))
    }
}

/// ADR-0193: the socket option that caps a TCP socket's unsent bytes in the kernel. `libc` has no binding for it on macOS; the
/// number is `<netinet/tcp.h>`'s.
pub(crate) const TCP_NOTSENT_LOWAT: libc::c_int = 0x201;

pub(crate) fn stats(pid: u32) -> io::Result<crate::ProcessStats> {
    // SAFETY: an all-zero proc_taskinfo is a valid buffer for the kernel to fill.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: the buffer is a live proc_taskinfo of `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if n <= 0 {
        return Err(io::Error::last_os_error());
    }
    // CPU times are in mach absolute-time units: nanoseconds on Intel, a different tick on Apple silicon.
    let (numer, denom) = timebase();
    let ns = (info.pti_total_user + info.pti_total_system) as f64 * numer as f64 / denom as f64;
    Ok(crate::ProcessStats {
        rss_bytes: info.pti_resident_size,
        cpu_seconds: ns / 1e9,
    })
}

pub(crate) fn name(pid: u32) -> io::Result<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for `buf.len()` bytes.
    let n = unsafe { libc::proc_name(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        let e = io::Error::last_os_error();
        return match record_if_refused(pid, e)? {
            r if r.name.is_empty() => Err(io::Error::from(io::ErrorKind::InvalidData)),
            r => Ok(r.name),
        };
    }
    Ok(String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// ADR-0196 D2: the arguments of a process. `KERN_PROCARGS2` returns `argc`, the program's path, then the arguments and then the
/// environment, which holds the agent's tokens: only `argc` strings are taken ([`crate::browsers::parse_procargs2`]), and the buffer
/// is wiped before it is let go.
pub(crate) fn arguments(pid: u32) -> io::Result<Vec<String>> {
    let mut max: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `mib` has 2 entries, and the out-buffer is a live c_int of `len` bytes.
    let r = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&mut max as *mut libc::c_int).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 || max <= 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u8; (max as usize).min(1 << 20)];
    let mut len = buf.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    // SAFETY: `mib` has 3 entries, and the out-buffer is `buf`, valid for `len` bytes.
    let r = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    let out = if r == 0 {
        crate::browsers::parse_procargs2(&buf[..len.min(buf.len())])
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
    } else {
        Err(io::Error::last_os_error())
    };
    // The environment came into this buffer with the arguments: nothing of it stays in memory after this call.
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned byte of `buf`; a volatile write keeps the wipe from being optimised away.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    out
}

pub(crate) fn cwd(pid: u32) -> io::Result<PathBuf> {
    // SAFETY: an all-zero proc_vnodepathinfo is a valid (empty) value for the kernel to fill.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: the buffer is a live proc_vnodepathinfo of `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast(),
            size,
        )
    };
    if n <= 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel NUL-terminates the path inside the fixed-size array.
    let path = unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    Ok(PathBuf::from(path.to_string_lossy().into_owned()))
}

/// t-11228, t-11530: one reading of the machine's process table. `proc_listchildpids` (one call per process, [`children`]) is no
/// cheap call on macOS: it costs about 50 µs on a machine of 1,000 processes, so a tree walked member by member is quadratic again
/// (55 ms for 50 agents of 20 processes, measured), and the ADR-0197 reading would spend 0.5 % of a core on it. A reading is one
/// `proc_listallpids` and one `PROC_PIDT_SHORTBSDINFO` per process for its parent (whatever the number of trees asked for). The short
/// record, not `PROC_PIDTBSDINFO`: the system gives it for every user's processes, so a tree goes on below a setuid program (F517800),
/// and it takes a quarter of the time (246 µs against 906 µs for 900 processes). A process that is gone is under no tree.
pub(crate) struct Table {
    children: std::collections::HashMap<u32, Vec<u32>>,
}

pub(crate) fn table() -> io::Result<Table> {
    // The list is filled only as far as the buffer goes, and processes start while it is read: ask for the count with room to spare,
    // and when the answer fills the buffer, grow it and ask again, so a short list is never taken for all of them.
    // SAFETY: a null buffer of size 0 only asks for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Err(io::Error::last_os_error());
    }
    let mut pids = vec![0i32; count as usize + 256];
    let mut grown = 0;
    let n = loop {
        // SAFETY: the buffer is valid for the byte size passed.
        let n = unsafe {
            libc::proc_listallpids(
                pids.as_mut_ptr().cast(),
                (pids.len() * std::mem::size_of::<i32>()) as i32,
            )
        };
        if n <= 0 {
            return Err(io::Error::last_os_error());
        }
        // `proc_listallpids` returns how many pids it wrote (libproc divides the byte count by 4): a full buffer was too small.
        if (n as usize) < pids.len() {
            break n;
        }
        // A list that fills the buffer may be cut short, and a table that lacks processes would leave some of an agent's tree out
        // (and survivors where a caller ends the tree): grow and ask again, and fail if the list keeps outgrowing the buffer.
        grown += 1;
        if grown > 4 {
            return Err(io::Error::other("the process list kept growing"));
        }
        pids = vec![0i32; pids.len() * 2];
    };
    let mut children: std::collections::HashMap<u32, Vec<u32>> =
        std::collections::HashMap::with_capacity(n as usize);
    for &pid in pids.iter().take(n as usize).filter(|p| **p > 0) {
        // SAFETY: an all-zero proc_bsdshortinfo is a valid buffer for the kernel to fill.
        let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as i32;
        // SAFETY: the buffer is a live proc_bsdshortinfo of `size` bytes.
        let r = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDT_SHORTBSDINFO,
                0,
                (&mut info as *mut libc::proc_bsdshortinfo).cast(),
                size,
            )
        };
        if r == size && info.pbsi_pid == pid as u32 {
            children.entry(info.pbsi_ppid).or_default().push(pid as u32);
        }
    }
    for kids in children.values_mut() {
        kids.sort_unstable();
    }
    Ok(Table { children })
}

/// See [`crate::process_clock`].
pub(crate) fn clock() -> Option<u64> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.ok().and_then(|d| u64::try_from(d.as_micros()).ok())
}

/// See [`crate::sleep_counting_ms`].
pub(crate) fn sleep_counting_ms() -> Option<u64> {
    // SAFETY: an all-zero timespec is a valid buffer for the kernel to fill.
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: a live timespec.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut now) } != 0 {
        return None;
    }
    let (secs, nanos) = (
        u64::try_from(now.tv_sec).ok()?,
        u64::try_from(now.tv_nsec).ok()?,
    );
    Some(secs * 1_000 + nanos / 1_000_000)
}

impl Table {
    /// Every process of the reading.
    pub(crate) fn pids(&self) -> impl Iterator<Item = u32> + '_ {
        self.children.values().flatten().copied()
    }

    /// The children of `pid` at the reading, in order; none for a process that had none (or is not in it).
    pub(crate) fn children(&self, pid: u32) -> io::Result<Vec<u32>> {
        Ok(self.children.get(&pid).cloned().unwrap_or_default())
    }
}

pub(crate) fn children(pid: u32) -> io::Result<Vec<u32>> {
    let mut buf = vec![0i32; 1024];
    loop {
        buf.iter_mut().for_each(|p| *p = 0);
        // SAFETY: the buffer is valid for the byte size passed.
        let r = unsafe {
            libc::proc_listchildpids(
                pid as i32,
                buf.as_mut_ptr().cast(),
                (buf.len() * std::mem::size_of::<i32>()) as i32,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        // Whether the return value counts bytes or pids differs between libproc versions, so read the
        // zero-initialised buffer instead: unused slots stay 0. A full buffer may be truncated, so grow it.
        if buf.last().is_some_and(|p| *p != 0) {
            buf = vec![0i32; buf.len() * 2];
            continue;
        }
        let mut out: Vec<u32> = buf.iter().filter(|p| **p > 0).map(|p| *p as u32).collect();
        out.sort_unstable();
        return Ok(out);
    }
}

// ---- Seatbelt (ADR-0047): the profile language `sandbox-exec` enforces on a process and everything it starts ----

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
/// Where people's own files live. Reading is denied below these unless the caller lists the folder; the system folders stay readable,
/// because every program needs them to start at all (denying them aborts the process in dyld).
const PRIVATE: [&str; 4] = ["/Users", "/Volumes", "/private/var/folders", "/private/tmp"];

/// True when `sandbox-exec` is on this machine.
pub(crate) fn sandbox_supported() -> bool {
    std::path::Path::new(SANDBOX_EXEC).exists()
}

/// `(literal "p")`: that path itself, not what is below it.
fn literal(p: &std::path::Path) -> String {
    let s = p
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("(literal \"{s}\")")
}

fn quote(p: &std::path::Path) -> String {
    let s = p
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("(subpath \"{s}\")")
}

/// The profile for `sb`: writing is denied everywhere except below the `write` folders, and reading contents is denied below
/// [`PRIVATE`] except below the listed folders. Metadata stays readable so a path can be walked down to an allowed folder.
///
/// The allow names `file-read-data` itself: Seatbelt does not let `(allow file-read* ...)` undo an earlier
/// `(deny file-read-data ...)` (seen on macOS 27), so a wildcard allow would leave the agent unable to read its own worktree.
/// A listed folder that holds a [`PRIVATE`] folder (`/var` is `/private/var`, which holds every user's temp folder) is left out:
/// everything outside the private folders is readable already, and allowing the parent would open the private folder again.
///
/// A `write` entry that is a file also allows files next to it whose names start with its name and a dot (`.claude.json.lock`,
/// `.claude.json.tmp.123`): programs save a file by writing a sibling and renaming it, or lock it with one, and without them the
/// save fails while the file itself is writable. Nothing else in that folder opens up.
///
/// Refuses ([`crate::SandboxRefusal`]) when a `deny` entry is relative or cannot be resolved (a closed folder that silently fell out
/// of the profile would leave the node's home open), when a `reopen` entry is not a plain folder, and when an entry is reached
/// through a link the agent could have made.
///
/// Every path in the profile is where the kernel has it ([`walk`]): Seatbelt matches the path the kernel resolved, so a rule spelled
/// another way (`/System/Volumes/Data/Users/...`, which `realpath` keeps) would match nothing (measured: a deny spelled through
/// that firmlink left the folder readable by both spellings).
fn build_profile(
    sb: &crate::Sandbox,
    git_config: Option<&std::path::Path>,
    own_terminal: Option<&std::path::Path>,
) -> io::Result<String> {
    let refused = |why| io::Error::new(io::ErrorKind::PermissionDenied, why);
    let mut denied: Vec<std::path::PathBuf> = Vec::new();
    for p in &sb.deny {
        match real_or_future(p).filter(|_| p.is_absolute()) {
            Some(r) => denied.push(r),
            None => return Err(refused(crate::SandboxRefusal::ProtectedPathUnresolved)),
        }
    }
    // #545: an entry is resolved through links when the profile is built, so a link the agent made where it may write would widen
    // its next start (`ln -s ~/.zshrc ~/.claude.json`, `ln -s ~ ~/.claude`, the shared Git folder's `refs` made a link to `~`).
    // The places the agent may write are known first, each where the kernel has it: an entry's own place (its folder resolved, then
    // its name) and where it leads now. Every entry is then walked one component at a time, and a link at one of those places or
    // below one refuses the start ([`agents_link`]): checking a link and resolving the entry are one step, so a link swapped in
    // between cannot slip through. A link the agent cannot have made is followed: one outside every place it may write (an owner's
    // `~/.gitconfig` kept in a dotfiles folder), or the system's (`/tmp` in `/`, which only root may change).
    let mut places: Vec<std::path::PathBuf> = Vec::new();
    for p in sb.write.iter().chain(sb.reopen.iter()) {
        if !p.is_absolute() {
            continue;
        }
        if let (Some(parent), Some(name)) = (p.parent(), p.file_name()) {
            if let Ok(r) = walk(parent, &|_, _| false) {
                places.push(r.path.join(name));
            }
        }
        if let Ok(r) = walk(p, &|_, _| false) {
            places.push(r.path);
        }
    }
    let agents = |at: &std::path::Path, dir: std::os::fd::RawFd| agents_link(at, dir, &places);
    // The agent's worktree must still be the folder the node made: one it replaced with a link (into the node's home, or to any
    // folder it wants written at its next start) refuses the start instead of starting it unable to use its folder, or able to
    // write where the link points.
    let mut reopened: Vec<std::path::PathBuf> = Vec::new();
    for p in &sb.reopen {
        match walk(p, &agents).ok().filter(|r| p.is_absolute() && r.dir) {
            Some(r) => reopened.push(r.path),
            None => return Err(refused(crate::SandboxRefusal::WorktreeNotFolder)),
        }
    }
    // A `read` or `write` entry that resolves below a closed folder (`~/.claude` made a link to the node's home) is left out: the
    // closed folder stays closed whatever the agent left behind for its next start. One that does not exist is left out too.
    let resolve = |list: &[std::path::PathBuf]| -> io::Result<Vec<Walked>> {
        let mut out = Vec::new();
        for p in list.iter().filter(|p| p.is_absolute()) {
            match walk(p, &agents) {
                Ok(r) if !denied.iter().any(|d| r.path.starts_with(d)) => out.push(r),
                Ok(_) | Err(Walk::Missing(_)) | Err(Walk::Failed) => {}
                Err(Walk::AgentsLink) => {
                    return Err(refused(crate::SandboxRefusal::WritableIsLink))
                }
            }
        }
        Ok(out)
    };
    let write_real = resolve(&sb.write)?;
    // What the node itself named for this agent below its own folders (its shared servers' file and skills folder, its hooks file):
    // reopened read only after the deny below, as the generated Git file is. Walked as every entry is, so a link the agent made on the
    // way refuses the start; one that resolves outside every closed folder is an ordinary read already.
    // A link at or below the closed folder on the way to one (a skills folder that leads to the node's data, planted by anyone who could
    // write there) is never followed: that item is left out and the start goes on (agora-ac's review), so the reopening never lands
    // anywhere but where the node wrote.
    let mut node_open: Vec<Walked> = Vec::new();
    for p in sb.node_reads.iter().filter(|p| p.is_absolute()) {
        match walk(p, &agents) {
            Ok(r) if denied.iter().any(|d| r.path.starts_with(d)) => {
                if !linked_below(p, &denied) {
                    node_open.push(r);
                }
            }
            Ok(_) | Err(Walk::Missing(_)) | Err(Walk::Failed) => {}
            Err(Walk::AgentsLink) => return Err(refused(crate::SandboxRefusal::WritableIsLink)),
        }
    }
    // #571: a file the agent may write that has another name (a hard link made outside confinement: an agent cannot make one, `ln` is
    // refused) would let it write that other place too, which Seatbelt checks only by the name used. Refused, from the same
    // descriptor the walk resolved. Folders are not scanned at each start (too costly; the accepted risk in T16).
    // The same for the siblings a file entry opens for saving (`<file>.*`, see [`sibling_rule`]): one that is already there with a
    // second name (`state.json.tmp` linked to `~/.zshrc`) would be writable too (review of #592, measured).
    if write_real
        .iter()
        .any(|r| r.file && (r.links > 1 || sibling_has_links(&r.path)))
    {
        return Err(refused(crate::SandboxRefusal::WritableHasLinks));
    }
    let read_real = resolve(&sb.read)?;
    let holds_private = |p: &std::path::Path| {
        PRIVATE
            .iter()
            .map(std::path::Path::new)
            .any(|private| private != p && private.starts_with(p))
    };
    let reads: Vec<String> = read_real
        .iter()
        .chain(write_real.iter())
        .map(|r| &r.path)
        .filter(|p| !holds_private(p))
        .map(|p| quote(p))
        .collect();
    // G014: `/dev` as a folder would let the agent open every device of the user, another terminal's pty among them (read what is typed
    // there, write into it). It is given as the devices programs open by name instead; the agent's own terminal is the descriptors it
    // was started with and `/dev/tty`.
    let writes: Vec<String> = write_real
        .iter()
        .flat_map(|r| {
            if r.path == std::path::Path::new("/dev") {
                DEV_WRITES
                    .iter()
                    .map(|d| (*d).to_string())
                    .collect::<Vec<_>>()
            } else {
                vec![quote(&r.path)]
            }
        })
        .collect();
    let siblings: Vec<String> = write_real
        .iter()
        .filter(|r| r.file)
        .filter_map(|r| sibling_rule(&r.path))
        .collect();
    let private: Vec<String> = PRIVATE
        .iter()
        .map(|p| quote(std::path::Path::new(p)))
        .collect();
    // Preferences (`defaults`, CFPreferences) are read and written by `cfprefsd`, not by the process: it checks these operations and,
    // only when they are denied, the file rules below, so without the deny any domain under `~/Library/Preferences` is open (F201).
    // The global domain stays readable (language, locale), as the system does.
    let mut out = format!(
        "(version 1)\n(allow default)\n(deny file-write*)\n(deny file-read-data {})\n\
         (deny user-preference-read user-preference-write)\n\
         (allow user-preference-read (preference-domain \"kCFPreferencesAnyApplication\"))\n",
        private.join(" ")
    );
    out.push_str(SIGNALS);
    out.push_str(HANDOFF_DENY);
    if !reads.is_empty() {
        out.push_str(&format!("(allow file-read-data {})\n", reads.join(" ")));
    }
    if !writes.is_empty() {
        out.push_str(&format!("(allow file-write* {})\n", writes.join(" ")));
    }
    if !siblings.is_empty() {
        out.push_str(&format!(
            "(allow file-read-data file-write* {})\n",
            siblings.join(" ")
        ));
    }
    // ADR-0083: unix sockets only where the agent was given them. `/tmp` holds an SSH agent's, a tmux server's and the session bus's
    // sockets; each is a way out of the folder rules. Every unix socket is refused, then the allow-list reopened (the agent's own mesh
    // socket, its worktree and private temp folder, the system's name resolver, and what the owner listed in `sandbox.sockets`).
    // `subpath` of a socket file is that file, and of a folder everything in it. The node's own folders are closed again below.
    // The form `(subpath "/")` names every absolute path, so it needs no filter-less spelling of `remote unix-socket`.
    // `remote unix-socket` takes exactly one filter, and `quote` already returns one (`(subpath "...")`): nesting a second `subpath` is
    // a profile `sandbox-exec` refuses to parse (exit 65), which the agent sees as never starting (measured on a Mac, 2026-11-17).
    if sb.confine_sockets && !sb.offline {
        out.push_str("(deny network-outbound (remote unix-socket (subpath \"/\")))\n");
        let mut allowed: Vec<String> = SYSTEM_SOCKETS
            .iter()
            .map(|p| quote(std::path::Path::new(p)))
            .collect();
        allowed.extend(
            sb.sockets
                .iter()
                .filter_map(|p| real_or_new(p))
                .map(|p| quote(&p)),
        );
        let to: Vec<String> = allowed
            .iter()
            .map(|q| format!("(remote unix-socket {q})"))
            .collect();
        out.push_str(&format!("(allow network-outbound {})\n", to.join(" ")));
    }
    // The node's own folders, closed after everything opened above: in Seatbelt the last matching rule wins, so they stay closed below
    // an allowed folder. A unix socket is reached by `network-outbound`, which file rules do not cover (measured: a confined process
    // connected to a socket below a folder it could not read), so its sockets are closed too, then the agent's own reopened.
    // A protected path that does not exist yet (the control socket while interrupted agents resume, before the control server
    // starts) is closed all the same: the rule names where it will be, through its nearest existing parent.
    if !denied.is_empty() {
        let paths: Vec<String> = denied.iter().map(|p| quote(p)).collect();
        let to: Vec<String> = denied
            .iter()
            .map(|p| format!("(remote unix-socket {})", quote(p)))
            .collect();
        let bind: Vec<String> = denied
            .iter()
            .map(|p| format!("(local unix-socket {})", quote(p)))
            .collect();
        // Everything below them: contents, metadata and extended attributes (their names and sizes say what is there), writes,
        // and connecting to or creating a socket there (an agent resumed before the node binds its control socket must not bind
        // it first).
        // Each read named: a wildcard `file-read*` deny does not undo an earlier `allow file-read-data` (measured: the data stayed
        // readable below an allowed `/tmp`), as a wildcard allow does not undo a named deny.
        out.push_str(&format!(
            "(deny file-read-data file-read-metadata file-read-xattr file-write* {})\n",
            paths.join(" ")
        ));
        out.push_str(&format!("(deny network-outbound {})\n", to.join(" ")));
        out.push_str(&format!("(deny network-bind {})\n", bind.join(" ")));
        // A closed folder cannot be moved or removed by moving a folder above it: below a folder the agent may write (a node home
        // under `/tmp`), `mv /tmp/home /tmp/x` would carry everything out from under rules that name its path. The folders on the
        // way to it are closed to writes themselves (their own entry: renaming or removing them), not to what is created in them.
        let writable: Vec<&std::path::PathBuf> = write_real.iter().map(|r| &r.path).collect();
        let mut above: Vec<String> = Vec::new();
        for d in &denied {
            for a in d.ancestors().skip(1) {
                if a.parent().is_some() && writable.iter().any(|w| a.starts_with(w)) {
                    let q = literal(a);
                    if !above.contains(&q) {
                        above.push(q);
                    }
                }
            }
        }
        if !above.is_empty() {
            out.push_str(&format!("(deny file-write* {})\n", above.join(" ")));
        }
        // What the agent may use below a closed folder is opened again after it: its own worktree (an allow-list: everything else
        // of the node's home stays closed), with the metadata of the folders on the way, so a path to it can still be walked
        // (`git` resolves every folder of its working directory). Only while it is still a real folder: the agent could have
        // replaced it with a link to the home, which would then be opened as its worktree.
        let inside: Vec<&std::path::PathBuf> = reopened
            .iter()
            .filter(|w| denied.iter().any(|d| w.starts_with(d) && *w != d))
            .collect();
        if !inside.is_empty() {
            let open: Vec<String> = inside.iter().map(|w| quote(w)).collect();
            out.push_str(&format!(
                "(allow file-read-data file-read-metadata file-read-xattr file-write* {})\n",
                open.join(" ")
            ));
            let mut walk: Vec<String> = Vec::new();
            for w in &inside {
                for a in w.ancestors().skip(1) {
                    if denied.iter().any(|d| a.starts_with(d)) {
                        let q = literal(a);
                        if !walk.contains(&q) {
                            walk.push(q);
                        }
                    }
                }
            }
            if !walk.is_empty() {
                out.push_str(&format!("(allow file-read-metadata {})\n", walk.join(" ")));
            }
        }
        let own: Vec<String> = sb
            .sockets
            .iter()
            .filter_map(|p| real_or_new(p))
            .map(|p| format!("(remote unix-socket {})", quote(&p)))
            .collect();
        if !own.is_empty() && !sb.offline {
            out.push_str(&format!("(allow network-outbound {})\n", own.join(" ")));
        }
    }
    // ADR-0098: reopen only the generated file after the deny on its parent. The
    // parent metadata grants allow traversal and do not grant directory listing.
    if let Some(file) = git_config {
        out.push_str(&format!(
            "(allow file-read-data file-read-metadata {})\n",
            literal(file)
        ));
        let parents: Vec<_> = file
            .ancestors()
            .skip(1)
            .filter(|p| denied.iter().any(|d| p.starts_with(d)))
            .map(literal)
            .collect();
        if !parents.is_empty() {
            out.push_str(&format!(
                "(allow file-read-metadata {})\n",
                parents.join(" ")
            ));
        }
    }
    // The node's own files for this agent, after the deny on the folders that hold them (the last matching rule wins): a file by its
    // exact name, a folder with what is in it, read only, and the folders on the way by their metadata (walked, never listed).
    if !node_open.is_empty() {
        let open: Vec<String> = node_open
            .iter()
            .map(|r| {
                if r.dir {
                    quote(&r.path)
                } else {
                    literal(&r.path)
                }
            })
            .collect();
        out.push_str(&format!(
            "(allow file-read-data file-read-metadata {})\n",
            open.join(" ")
        ));
        let mut parents: Vec<String> = Vec::new();
        for r in &node_open {
            for a in r.path.ancestors().skip(1) {
                if denied.iter().any(|d| a.starts_with(d)) {
                    let q = literal(a);
                    if !parents.contains(&q) {
                        parents.push(q);
                    }
                }
            }
        }
        if !parents.is_empty() {
            out.push_str(&format!(
                "(allow file-read-metadata {})\n",
                parents.join(" ")
            ));
        }
    }
    if sb.offline {
        // ADR-0047 `worktree-offline`: nothing leaves the machine. Seatbelt names only `localhost` (this machine's own addresses) or
        // every host. Connections to this machine stay open (a local model; see the threat model for what else listens there);
        // listening on a TCP port does not, because Seatbelt cannot tell a loopback-only listener from one on every interface
        // (measured: an `inbound localhost` rule let a LAN peer in through `0.0.0.0`). Unix sockets only below `sockets` (the agent's
        // own mesh socket and private temp folder): `/tmp` holds a tmux server's and an SSH agent's sockets, either a way out.
        out.push_str("(deny network*)\n(allow network-outbound (remote ip \"localhost:*\"))\n");
        let sockets: Vec<String> = sb
            .sockets
            .iter()
            .filter_map(|p| real_or_new(p))
            .map(|p| quote(&p))
            .collect();
        if !sockets.is_empty() {
            let to: Vec<String> = sockets
                .iter()
                .map(|q| format!("(remote unix-socket {q})"))
                .collect();
            let own: Vec<String> = sockets
                .iter()
                .map(|q| format!("(local unix-socket {q})"))
                .collect();
            out.push_str(&format!("(allow network-outbound {})\n", to.join(" ")));
            out.push_str(&format!("(allow network-bind {})\n", own.join(" ")));
        }
    }
    // G014: no terminal device by its name, whatever was allowed above (the last matching rule wins): not another terminal of the user
    // (reading its input, writing into it). Its own terminal by its name is reopened after it, as Linux grants it by the terminal itself.
    // The owner's `sandbox.write = /dev/pts` ("confined agents may open terminals", `agora doctor` names it) leaves every terminal open
    // instead, the same choice as on Linux: a confined agent can then make a terminal of its own (`script`, `tmux`) and reach every other.
    if sb.write.iter().any(|p| crate::reaches_terminals(p)) {
        out.push_str(TTY_OPEN);
    } else {
        out.push_str(TTY_DENY);
        if let Some(own) = own_terminal.filter(|p| is_terminal_name(p)) {
            out.push_str(&format!(
                "(allow file-read-data file-write* (literal {:?}))\n",
                own.to_string_lossy()
            ));
        }
    }
    // Serial ports (`/dev/tty.*`, `/dev/cu.*`: Bluetooth, USB adapters, the debug console) are no terminal of the person and are closed
    // either way, the owner's terminal opt-in included (agora-86's review of G014 on macOS).
    out.push_str(SERIAL_DENY);
    Ok(out)
}

/// The name of the terminal `fd` is (`/dev/ttysNNN`), for the profile of the agent it belongs to.
pub(crate) fn terminal_name(fd: std::os::fd::RawFd) -> Option<std::path::PathBuf> {
    // SAFETY: `ttyname` reads a descriptor the caller owns and returns a static buffer, copied at once (or null).
    let p = unsafe { libc::ttyname(fd) };
    if p.is_null() {
        return None;
    }
    // SAFETY: a non-null result is a NUL-terminated string.
    let name = unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned();
    Some(std::path::PathBuf::from(name)).filter(|p| is_terminal_name(p))
}

/// Whether `p` is a terminal device's name that [`TTY_DENY`] matches (only such a name is reopened as the agent's own).
fn is_terminal_name(p: &std::path::Path) -> bool {
    p.to_str()
        .and_then(|s| s.strip_prefix("/dev/ttys"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// G014: the devices a confined agent may open for writing by name when its grants name `/dev`: the null and zero devices, the random
/// sources, its controlling terminal (`/dev/tty`), a new pty pair (`/dev/ptmx`, for a program that runs another in a terminal), its own
/// descriptors (`/dev/fd`, `/dev/std*`) and the DTrace helper every program's loader opens.
const DEV_WRITES: &[&str] = &[
    "(literal \"/dev/null\")",
    "(literal \"/dev/zero\")",
    "(literal \"/dev/random\")",
    "(literal \"/dev/urandom\")",
    "(literal \"/dev/tty\")",
    "(literal \"/dev/ptmx\")",
    "(literal \"/dev/dtracehelper\")",
    "(literal \"/dev/stdin\")",
    "(literal \"/dev/stdout\")",
    "(literal \"/dev/stderr\")",
    "(subpath \"/dev/fd\")",
];

/// G014: the owner's opt-in (`sandbox.write = /dev/pts`): every terminal device by name readable and writable.
const TTY_OPEN: &str = "(allow file-read-data file-write* (regex #\"^/dev/(ttys[0-9]+|tty[p-wP-W][0-9a-f]|pty[p-wP-W][0-9a-f])$\"))\n";

/// G014: every terminal device by name (`/dev/ttysNNN`, and the old BSD `ttyXY`/`ptyXY` pairs), closed to reads and writes. `/dev/tty`
/// (the controlling terminal) and `/dev/ttys` alone are not matched.
const TTY_DENY: &str = "(deny file-read-data file-write* (regex #\"^/dev/(ttys[0-9]+|tty[p-wP-W][0-9a-f]|pty[p-wP-W][0-9a-f])$\"))\n";

/// G017: signals only to processes in this same sandbox (the agent, its children and theirs), never to a process outside it: the
/// node, the holder, another agent (each is a sandbox of its own, even with the same profile) or the person's shell. Under
/// `(allow default)` a confined process could stop or kill any process of its user. The node signals the agent from outside, which
/// this profile does not govern.
const SIGNALS: &str = "(deny signal)\n(allow signal (target same-sandbox))\n";

/// T16: no other program of the user acts for a confined agent, outside its sandbox.
/// - `lsopen`: LaunchServices starts what `open` names (an app, a file's app, a URL's handler) as a process of its own, unconfined.
///   Measured 2026-12-04: `open -n` of an app the agent wrote ran it, and it wrote into `$HOME`. URLs go the same way (`open
///   https://…` is refused too).
/// - The pasteboard server: `pbpaste` read what the person had copied and `pbcopy` replaced it. A terminal's own copy (OSC 52) does
///   not go through the agent's process and still works.
/// - Apple Events to another app (`osascript -e 'tell application …'`). AppleScript inside the agent's process (`do shell script`)
///   stays confined and still runs.
const HANDOFF_DENY: &str =
    "(deny lsopen)\n(deny mach-lookup (global-name \"com.apple.pasteboard.1\"))\n(deny appleevent-send)\n";

/// Every serial port by name (`/dev/tty.<name>` and `/dev/cu.<name>`), closed to reads and writes. `/dev/tty` itself has no dot after it
/// and is not matched.
const SERIAL_DENY: &str = "(deny file-read-data file-write* (regex #\"^/dev/(tty|cu)\\.\"))\n";

/// Whether a component of `p`, from the end up to (not including) the first that is a `denied` folder, is a symbolic link.
///
/// It relies on [`walk`] having run first with the agent-link check: a link the agent could have made anywhere on the way (one to the
/// node's home included) has already refused the start (`WritableIsLink`). A link that leads to a denied folder itself is that folder
/// as the node spells it (a home reached through `~/.agora-lan -> /Volumes/...`), so it ends the search rather than counting; only a
/// link below it, which would point the reopening somewhere else, leaves the item out (mac/agent-40's and win/agent-63's review).
fn linked_below(p: &std::path::Path, denied: &[std::path::PathBuf]) -> bool {
    for a in p.ancestors() {
        if std::fs::canonicalize(a).is_ok_and(|real| denied.contains(&real)) {
            return false;
        }
        if std::fs::symlink_metadata(a).map_or(true, |m| m.file_type().is_symlink()) {
            return true;
        }
    }
    true
}

pub(crate) fn git_config_path(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let found = walk(path, &|_, _| true).ok()?;
    (found.file && found.links == 1).then_some(found.path)
}

/// An entry where the kernel has it (see [`walk`]).
struct Walked {
    path: std::path::PathBuf,
    dir: bool,
    file: bool,
    /// How many names the file has (`st_nlink`), read from the descriptor the walk ended on.
    links: u64,
}

/// Why [`walk`] stopped.
enum Walk {
    /// A component does not exist: the path the kernel has for the folders that do, and the rest as it was written.
    Missing(std::path::PathBuf),
    /// A link the agent could have made ([`agents_link`]).
    AgentsLink,
    /// Not walked to the end (no access, too many links, not a folder on the way).
    Failed,
}

/// Where the absolute path `p` really is, walked from `/` one component at a time: each opened with `O_NOFOLLOW` relative to the
/// folder before it (`O_EVTONLY`: no read access needed), each link read there (`readlinkat`) and followed by hand after `agents`
/// was asked about it (its place, and the folder holding it), and the end's path taken from its descriptor (`F_GETPATH`). Nothing is
/// looked up twice by name, so what is checked is what is resolved. At most 40 links, as the kernel.
fn walk(
    p: &std::path::Path,
    agents: &dyn Fn(&std::path::Path, std::os::fd::RawFd) -> bool,
) -> Result<Walked, Walk> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::Component;
    const FLAGS: libc::c_int =
        libc::O_EVTONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    let open = |dir: Option<&OwnedFd>, name: &std::ffi::OsStr| -> io::Result<OwnedFd> {
        let c = std::ffi::CString::new(name.as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let at = dir.map_or(libc::AT_FDCWD, |d| d.as_raw_fd());
        // SAFETY: `c` is NUL-terminated and lives for the call; the descriptor returned is owned here.
        let fd = unsafe { libc::openat(at, c.as_ptr(), FLAGS) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened and is owned by nothing else.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    };
    let path_of = |fd: &OwnedFd| -> io::Result<std::path::PathBuf> {
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: F_GETPATH writes a NUL-terminated path of at most PATH_MAX bytes into `buf`, which holds that many.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
            return Err(io::Error::last_os_error());
        }
        let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        Ok(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(
            &buf[..len],
        )))
    };
    let failed = |_: io::Error| Walk::Failed;
    if !p.is_absolute() {
        return Err(failed(io::Error::from(io::ErrorKind::InvalidInput)));
    }
    let root = std::ffi::OsStr::new("/");
    let mut at = open(None, root).map_err(failed)?;
    // The components still to walk, the next one last.
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let push = |rest: &mut Vec<std::ffi::OsString>, p: &std::path::Path| {
        for c in p.components().rev() {
            match c {
                Component::Normal(n) => rest.push(n.to_os_string()),
                Component::ParentDir => rest.push("..".into()),
                Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
            }
        }
    };
    push(&mut rest, p);
    let mut links = 0;
    while let Some(name) = rest.pop() {
        match open(Some(&at), &name) {
            Ok(next) => at = next,
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                let place = path_of(&at).map_err(failed)?.join(&name);
                if agents(&place, at.as_raw_fd()) {
                    return Err(Walk::AgentsLink);
                }
                links += 1;
                if links > 40 {
                    return Err(failed(e));
                }
                let c = std::ffi::CString::new(name.as_bytes())
                    .map_err(|_| failed(io::Error::from(io::ErrorKind::InvalidInput)))?;
                let mut buf = vec![0u8; libc::PATH_MAX as usize];
                // SAFETY: `c` is NUL-terminated; readlinkat writes at most `buf.len()` bytes into `buf`.
                let n = unsafe {
                    libc::readlinkat(
                        at.as_raw_fd(),
                        c.as_ptr(),
                        buf.as_mut_ptr().cast(),
                        buf.len(),
                    )
                };
                if n < 0 {
                    return Err(failed(io::Error::last_os_error()));
                }
                buf.truncate(n as usize);
                let target = std::path::PathBuf::from(std::ffi::OsString::from_vec(buf));
                if target.is_absolute() {
                    at = open(None, root).map_err(failed)?;
                }
                push(&mut rest, &target);
            }
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {
                let mut missing = path_of(&at).map_err(failed)?.join(&name);
                while let Some(n) = rest.pop() {
                    missing.push(n);
                }
                return Err(Walk::Missing(missing));
            }
            // The last component is something `open` refuses (a unix socket): its place is its folder's, joined with its name, as long
            // as it is no link (checked through the same folder).
            Err(e) if rest.is_empty() => {
                let c = std::ffi::CString::new(name.as_bytes()).map_err(|_| Walk::Failed)?;
                // SAFETY: an all-zero `stat` is a valid value to be overwritten.
                let mut st: libc::stat = unsafe { std::mem::zeroed() };
                // SAFETY: `c` is NUL-terminated; `st` is a valid `stat` to write.
                let r = unsafe {
                    libc::fstatat(
                        at.as_raw_fd(),
                        c.as_ptr(),
                        &mut st,
                        libc::AT_SYMLINK_NOFOLLOW,
                    )
                };
                if r != 0 || st.st_mode & libc::S_IFMT == libc::S_IFLNK {
                    return Err(failed(e));
                }
                return Ok(Walked {
                    path: path_of(&at).map_err(failed)?.join(&name),
                    dir: false,
                    file: st.st_mode & libc::S_IFMT == libc::S_IFREG,
                    links: u64::from(st.st_nlink),
                });
            }
            Err(e) => return Err(failed(e)),
        }
    }
    let path = path_of(&at).map_err(failed)?;
    let meta = std::fs::File::from(at).metadata().map_err(failed)?;
    Ok(Walked {
        path,
        dir: meta.is_dir(),
        file: meta.is_file(),
        links: std::os::unix::fs::MetadataExt::nlink(&meta),
    })
}

/// Whether a link found at `place` (in the folder open as `dir`) is one the agent could have made: below a place it may write (it
/// could also have changed that folder's mode), or at one of those places itself while this user may write the folder holding it
/// (`~/.claude` in `~`; not `/tmp` in `/`, which only root may change). The places are where the kernel has them, so another
/// spelling of the same folder (`/private/tmp`, `/System/Volumes/Data/Users/...`, other upper or lower case) is the same place.
fn agents_link(
    place: &std::path::Path,
    dir: std::os::fd::RawFd,
    places: &[std::path::PathBuf],
) -> bool {
    if places.iter().any(|w| place != w && place.starts_with(w)) {
        return true;
    }
    places.iter().any(|w| place == w)
        // SAFETY: `dir` is an open folder for the call; "." is a NUL-terminated literal.
        && unsafe { libc::faccessat(dir, c".".as_ptr(), libc::W_OK, libc::AT_EACCESS) } == 0
}

/// Whether a file next to `file` whose name starts with its name and a dot (what [`sibling_rule`] lets the agent write) is a
/// regular file with more than one name. A folder that cannot be read counts as holding one: the start is refused rather than
/// opened unchecked.
fn sibling_has_links(file: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else {
        return true;
    };
    let mut prefix = name.as_bytes().to_vec();
    prefix.push(b'.');
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    entries.filter_map(Result::ok).any(|e| {
        e.file_name().as_bytes().starts_with(&prefix)
            && std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_file() && m.nlink() > 1)
    })
}

/// `(regex #"^<file>\.[^/]*$")`: the names next to `file` that start with its name and a dot. `None` for a path a raw string
/// cannot hold (a `"`), which then gets no siblings.
fn sibling_rule(file: &std::path::Path) -> Option<String> {
    let s = file.to_str()?;
    if s.contains('"') {
        return None;
    }
    let mut re = String::from("^");
    for c in s.chars() {
        if "\\.^$|?*+()[]{}".contains(c) {
            re.push('\\');
        }
        re.push(c);
    }
    re.push_str("\\.[^/]*$");
    Some(format!("(regex #\"{re}\")"))
}

/// `p` where the kernel has it as far as it exists (links in its existing part followed: `/tmp` is `/private/tmp`), the rest of it as
/// written. `None` when it cannot be walked, or when the missing rest steps up (`..`), which no rule could name.
fn real_or_future(p: &std::path::Path) -> Option<std::path::PathBuf> {
    match walk(p, &|_, _| false) {
        Ok(r) => Some(r.path),
        Err(Walk::Missing(m)) if !m.components().any(|c| c == std::path::Component::ParentDir) => {
            Some(m)
        }
        Err(_) => None,
    }
}

/// The folder every confined agent may write as a whole (the node lists it for the programs that work there).
const SHARED_TEMP: &str = "/tmp";

/// [`crate::private_temp_base`]: `own` unless it leads into [`SHARED_TEMP`], or through a link that lies there (an agent may turn it
/// elsewhere), or cannot be followed; else `user`'s folder under the same rule, which must exist.
pub(crate) fn private_temp_base(
    own: std::path::PathBuf,
    user: impl FnOnce() -> Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let shared = real_or_future(std::path::Path::new(SHARED_TEMP))?;
    let closed = |p: &std::path::Path| {
        // `..` after a folder in `/tmp` leads where that folder is, and an agent may put a link in its place.
        p.is_absolute()
            && !p.components().any(|c| c == std::path::Component::ParentDir)
            && match walk(p, &|link, _| link.starts_with(&shared)) {
                Ok(Walked { path: real, .. }) | Err(Walk::Missing(real)) => {
                    !real.starts_with(&shared)
                }
                Err(_) => false,
            }
    };
    if closed(&own) {
        return Some(own);
    }
    user().filter(|p| closed(p) && p.is_dir())
}

/// The system's own temp folder for this user (`/var/folders/.../T/`), whatever `TMPDIR` says.
pub(crate) fn user_temp_dir() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: `buf` is writable for the length given; `confstr` writes at most that many bytes, the ending NUL among them.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    // 0: the system has no answer. More than the buffer: the answer was cut off.
    if len == 0 || len > buf.len() {
        return None;
    }
    buf.truncate(len - 1);
    Some(std::ffi::OsString::from_vec(buf).into())
}

/// The system's unix sockets every confined agent may use under [`crate::Sandbox::confine_sockets`]: the name resolver (every network
/// lookup goes through it; `/var/run` is `/private/var/run`, and a profile names the path the kernel resolved). A socket a real tool
/// needs that is not here is a broken tool the owner lists in `sandbox.sockets` (ADR-0083).
const SYSTEM_SOCKETS: &[&str] = &["/private/var/run/mDNSResponder"];

/// `p` where the kernel has it, or, when it does not exist yet (a socket made later), its folder where the kernel has it and its name.
fn real_or_new(p: &std::path::Path) -> Option<std::path::PathBuf> {
    match walk(p, &|_, _| false) {
        Ok(r) => Some(r.path),
        Err(_) => Some(
            walk(p.parent()?, &|_, _| false)
                .ok()?
                .path
                .join(p.file_name()?),
        ),
    }
}

/// [`crate::rename_no_replace`] on macOS: `renamex_np(RENAME_EXCL)`. `ENOTSUP` and `EINVAL` (a file system without it) are
/// `Unsupported`.
pub(crate) fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &std::path::Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (from, to) = (c(from)?, c(to)?);
    // SAFETY: two NUL-terminated paths that outlive the call.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::ENOTSUP) | Some(libc::EINVAL) => {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
        _ => Err(e),
    }
}

/// Only the Aqua bootstrap session has a desktop. The process's bootstrap session
/// stays the same across policy reads.
pub(crate) fn graphical_session() -> bool {
    static GUI: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *GUI.get_or_init(|| {
        std::process::Command::new("/bin/launchctl")
            .arg("managername")
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"Aqua")
    })
}

#[cfg(test)]
fn profile(sb: &crate::Sandbox) -> io::Result<String> {
    build_profile(sb, sb.git_config_file().as_deref(), None)
}

/// `program args...` rewritten to run under `sandbox-exec` with the profile for `sb`.
pub(crate) fn wrap(
    sb: &crate::Sandbox,
    program: &std::ffi::OsStr,
    args: &[std::ffi::OsString],
    own_terminal: Option<&std::path::Path>,
) -> io::Result<(
    std::ffi::OsString,
    Vec<std::ffi::OsString>,
    Option<std::path::PathBuf>,
)> {
    let git_config = sb.git_config_file();
    let mut v: Vec<std::ffi::OsString> = vec![
        "-p".into(),
        build_profile(sb, git_config.as_deref(), own_terminal)?.into(),
        "--".into(),
        program.into(),
    ];
    v.extend(args.iter().cloned());
    Ok((SANDBOX_EXEC.into(), v, git_config))
}

/// See [`crate::desktop_notify`]: not yet on macOS. The system's own notifier for a script (`osascript`) posts as *Script Editor*:
/// it shows only when Script Editor may notify, and a click opens Script Editor instead of Agora (measured on macOS 27.2), so nothing
/// is posted. The app's own notification (`UNUserNotificationCenter`) is the planned way (#296 follow-up).
pub(crate) fn desktop_notify(title: &str, body: &str) -> io::Result<()> {
    let _ = (title, body);
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// See [`crate::clear_app_notifications`]: `-[NSUserNotificationCenter removeAllDeliveredNotifications]` on the process's default
/// center, the one the desktop app's notifications are posted to (tauri-plugin-notification through mac-notification-sys). The
/// Objective-C runtime is looked up at run time (`dlsym`), so a binary that never loaded it and Foundation (the node, the hub) links
/// nothing more and does nothing; a process with no app bundle gets no center (`nil`) and does nothing either.
pub(crate) fn clear_app_notifications() {
    use std::ffi::{c_char, c_void};
    type Id = *mut c_void;
    // SAFETY: the three symbols are the Objective-C runtime's C entry points, each called with its real signature; `objc_msgSend` is
    // cast to the exact signature of each message sent here (no arguments, returning an object or nothing), as the runtime requires.
    // Null results stop before any message is sent.
    unsafe {
        let get_class = libc::dlsym(libc::RTLD_DEFAULT, c"objc_getClass".as_ptr());
        let register = libc::dlsym(libc::RTLD_DEFAULT, c"sel_registerName".as_ptr());
        let send = libc::dlsym(libc::RTLD_DEFAULT, c"objc_msgSend".as_ptr());
        if get_class.is_null() || register.is_null() || send.is_null() {
            return;
        }
        let get_class: unsafe extern "C" fn(*const c_char) -> Id = std::mem::transmute(get_class);
        let register: unsafe extern "C" fn(*const c_char) -> Id = std::mem::transmute(register);
        let send_id: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(send);
        let send_void: unsafe extern "C" fn(Id, Id) = std::mem::transmute(send);
        let class = get_class(c"NSUserNotificationCenter".as_ptr());
        if class.is_null() {
            return;
        }
        let center = send_id(class, register(c"defaultUserNotificationCenter".as_ptr()));
        if center.is_null() {
            return;
        }
        send_void(
            center,
            register(c"removeAllDeliveredNotifications".as_ptr()),
        );
    }
}

/// See [`crate::opened_path`]: `F_GETPATH`, the path the kernel has for the open vnode (firmlinks shown as `/Users/...`, as
/// `canonicalize` shows them).
pub(crate) fn opened_path(file: &std::fs::File) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes a NUL-terminated path of at most PATH_MAX bytes into `buf`, which holds that many.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..len])))
}

/// What the system says of one process, whoever's it is.
struct Record {
    parent: u32,
    group: u32,
    /// Wall-clock microseconds since the epoch.
    started: u64,
    zombie: bool,
    /// At most 16 bytes, from [`kernel_record`] only ([`name`] asks for the longer one first).
    name: String,
}

/// `<sys/sysctl.h>`'s `struct kinfo_proc` (`libc` has no binding for it), read as bytes at the offsets the header gives (checked with
/// `offsetof`; the same on both macOS targets).
mod kinfo {
    pub const SIZE: usize = 648;
    /// `kp_proc.p_starttime`: seconds, then microseconds.
    pub const START: usize = 0;
    pub const START_USEC: usize = 8;
    pub const STAT: usize = 36;
    pub const PID: usize = 40;
    /// `kp_proc.p_comm`, `MAXCOMLEN + 1` bytes.
    pub const COMM: std::ops::Range<usize> = 243..260;
    pub const PPID: usize = 560;
    pub const PGID: usize = 564;
}

/// SZOMB in `<sys/proc.h>`: a process that ended and waits to be reaped is not running.
const SZOMB: u32 = 5;

/// F517800: `KERN_PROC_PID`, the kernel's record of a process, which it gives for every user's (what `ps` lists). The person's own setuid
/// programs (measured with `top`) are among those `proc_pidinfo` refuses, and a process that cannot be read must not be taken for gone:
/// the person, and so Agora, may still end one whose real user they are. Start time, parent, group and state are the same numbers in
/// both (compared for every process that both give).
fn kernel_record(pid: u32) -> io::Result<Record> {
    let gone = || io::Error::from(io::ErrorKind::NotFound);
    let wanted = libc::c_int::try_from(pid).map_err(|_| gone())?;
    let mut buf = [0u8; kinfo::SIZE];
    let mut len = buf.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, wanted];
    // SAFETY: `mib` has 4 entries, and the out-buffer is `buf`, valid for `len` bytes; nothing is written to the system.
    let r = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            4,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    // A pid nobody has is an empty answer, not an error.
    if len == 0 {
        return Err(gone());
    }
    let word = |at: usize| u32::from_ne_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
    let mut sec = [0u8; 8];
    sec.copy_from_slice(&buf[kinfo::START..kinfo::START + 8]);
    if len != kinfo::SIZE || word(kinfo::PID) != pid {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let comm = &buf[kinfo::COMM];
    let end = comm.iter().position(|b| *b == 0).unwrap_or(comm.len());
    Ok(Record {
        parent: word(kinfo::PPID),
        group: word(kinfo::PGID),
        started: u64::from_ne_bytes(sec) * 1_000_000 + u64::from(word(kinfo::START_USEC)),
        zombie: u32::from(buf[kinfo::STAT]) == SZOMB,
        name: String::from_utf8_lossy(&comm[..end]).into_owned(),
    })
}

/// [`kernel_record`] when `proc_pidinfo` refused `pid` (`EPERM`: another user's process, or a setuid one); any other error stays.
fn record_if_refused(pid: u32, e: io::Error) -> io::Result<Record> {
    match e.raw_os_error() {
        Some(libc::EPERM) => kernel_record(pid),
        _ => Err(e),
    }
}

/// `proc_pidinfo(PROC_PIDTBSDINFO)`, and [`kernel_record`] where that is refused.
fn record(pid: u32) -> io::Result<Record> {
    let number =
        libc::c_int::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::NotFound))?;
    // SAFETY: an all-zero proc_bsdinfo is a valid buffer for the kernel to fill.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the buffer is a live proc_bsdinfo of `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            number,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast(),
            size,
        )
    };
    if n < size {
        return record_if_refused(pid, io::Error::last_os_error());
    }
    Ok(Record {
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        zombie: info.pbi_status == SZOMB,
        name: String::new(),
    })
}

/// Process group and start time (microseconds since the epoch) of a running process. `NotFound` when it has ended, whether or not its
/// parent has collected it.
pub(crate) fn identity(pid: u32) -> io::Result<crate::ProcessIdentity> {
    let r = running_record(pid)?;
    let name = match name(pid) {
        Ok(name) => name,
        // It may have ended between the two calls, and `proc_name` leaves any error behind then: the record says it.
        Err(e) => return Err(running_record(pid).err().unwrap_or(e)),
    };
    Ok(crate::ProcessIdentity {
        pid,
        group: r.group,
        started: r.started,
        // The start time is wall-clock time to the microsecond: another boot cannot give a process the same one.
        boot: String::new(),
        name,
    })
}

/// [`record`] of a process that runs. F518980: for one that ended and is not collected yet the system answers `ESRCH`, which Rust does
/// not call `NotFound`, while a signal to its number still succeeds: a caller could not tell it from one it may not read.
fn running_record(pid: u32) -> io::Result<Record> {
    match record(pid) {
        Ok(r) if r.zombie => Err(io::Error::new(io::ErrorKind::NotFound, "zombie")),
        Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {
            Err(io::Error::new(io::ErrorKind::NotFound, e))
        }
        other => other,
    }
}

/// See [`crate::descends_from`]: the parent the system reports, `None` when the process is gone.
pub(crate) fn parent(pid: u32) -> Option<u32> {
    record(pid).ok().map(|r| r.parent)
}

/// See [`crate::process_start_time`]: the start time the system reports, in microseconds; a zombie counts as ended.
pub(crate) fn start_time(pid: u32) -> Option<u64> {
    record(pid).ok().filter(|r| !r.zombie).map(|r| r.started)
}

extern "C" {
    /// `<sandbox.h>`: with a null operation and the no-filter type (0), non-zero when the process is sandboxed.
    fn sandbox_check(
        pid: libc::pid_t,
        operation: *const libc::c_char,
        filter: libc::c_int,
        ...
    ) -> libc::c_int;
}

/// ADR-0160 Amendment A (t-6584 step 7): whether the system says process `pid` is sandboxed (Seatbelt applied to it).
pub(crate) fn sandboxed(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: `sandbox_check` reads the kernel's record of a process number; a null operation with filter type 0 asks only whether
    // it is sandboxed, and takes no further argument.
    // Only the status 1 the system gives a sandboxed process counts (measured: 0 for a plain process): an error such as -1 is no proof.
    // Measured too: it also says 1 for a number no process has (99999, 2147483000), so this alone proves nothing about a process:
    // [`confined_as_planned`] reads the process's start time and parent first and after.
    unsafe { sandbox_check(pid, std::ptr::null(), 0) == 1 }
}

/// ADR-0160 Amendment A (t-6584 step 7), see [`crate::confined_as_planned`]: `pid` is the holder's child, sandboxed, and the same
/// process throughout (its start time read before and after, so a reused number is never trusted). `sandbox-exec` applies its profile
/// and then runs the program, so a process the holder answered for may not be sandboxed yet: it is asked again for a few seconds, and a
/// process that never is (or ended) is not confined as planned.
pub(crate) fn confined_as_planned(pid: u32, holder: u32) -> bool {
    let Some(before) = start_time(pid) else {
        return false;
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if parent(pid) != Some(holder) {
            return false;
        }
        if sandboxed(pid) {
            return start_time(pid) == Some(before) && parent(pid) == Some(holder);
        }
        if std::time::Instant::now() >= until || start_time(pid) != Some(before) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// `<sys/ttycom.h>`: `_IOC(IOC_OUT, 't', 83, 128)`, the name of a pseudo-terminal master's slave (not in the `libc` crate).
const TIOCPTYGNAME: libc::c_ulong = 0x4080_7453;

/// Whether `fd` is the master of a pseudo-terminal: only a master answers the name of its slave (`TIOCPTYGNAME`).
pub(crate) fn pty_master(fd: std::os::fd::RawFd) -> bool {
    let mut name = [0 as libc::c_char; 128];
    // SAFETY: `TIOCPTYGNAME` writes at most 128 bytes (`sizeof` of its argument is fixed by the system) into a buffer of that size.
    unsafe { libc::ioctl(fd, TIOCPTYGNAME, name.as_mut_ptr()) == 0 }
}

/// Whether master `master` and terminal `slave` belong to the same pseudo-terminal: the master's slave name is the terminal's name.
pub(crate) fn same_terminal(master: std::os::fd::RawFd, slave: std::os::fd::RawFd) -> bool {
    let mut name = [0 as libc::c_char; 128];
    // SAFETY: as in [`pty_master`].
    if unsafe { libc::ioctl(master, TIOCPTYGNAME, name.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: a successful `TIOCPTYGNAME` wrote a NUL-terminated name into the buffer.
    let of_master = unsafe { CStr::from_ptr(name.as_ptr()) };
    // SAFETY: `ttyname` reads a descriptor the caller owns; its static result is copied at once (or null).
    let p = unsafe { libc::ttyname(slave) };
    !p.is_null() && of_master == unsafe { CStr::from_ptr(p) }
}

/// Whether `fd` is the read end of a pipe (the login's descriptor: what `pass_bytes` makes), not a file, terminal or socket.
pub(crate) fn pipe_read_end(fd: std::os::fd::RawFd) -> bool {
    // SAFETY: an all-zero `stat` is a valid buffer; `fstat` and `fcntl` only read a descriptor number.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        libc::fstat(fd, &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFIFO && {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            flags >= 0 && (flags & libc::O_ACCMODE) == libc::O_RDONLY
        }
    }
}

/// Whether `fd` is the slave side of a pseudo-terminal (a terminal that is not a master).
pub(crate) fn pty_slave(fd: std::os::fd::RawFd) -> bool {
    // SAFETY: `isatty` only asks about a descriptor number.
    let tty = unsafe { libc::isatty(fd) } == 1;
    tty && !pty_master(fd)
}

/// See [`crate::end_with_supervisor`]: macOS has no parent-death signal, so a thread waits on a `kqueue` for the supervisor's exit
/// (`EVFILT_PROC`/`NOTE_EXIT`) and then sends `SIGTERM` to this process. When the supervisor ended before the watch was set (it is
/// gone, or this process has another parent already), the signal is sent at once.
pub(crate) fn end_with(supervisor: u32) {
    let Ok(pid) = libc::pid_t::try_from(supervisor) else {
        return;
    };
    // SAFETY: plain system call.
    let kq = unsafe { libc::kqueue() };
    if kq < 0 {
        return;
    }
    // SAFETY: an all-zero kevent is valid; the fields below make it a one-shot exit watch on `pid`.
    let mut watch: libc::kevent = unsafe { std::mem::zeroed() };
    watch.ident = pid as libc::uintptr_t;
    watch.filter = libc::EVFILT_PROC;
    watch.flags = libc::EV_ADD | libc::EV_ONESHOT;
    watch.fflags = libc::NOTE_EXIT;
    // SAFETY: one valid change, no output buffer.
    let added = unsafe { libc::kevent(kq, &watch, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
    // SAFETY: plain system calls.
    if added < 0 || unsafe { libc::getppid() } != pid {
        unsafe {
            libc::close(kq);
            libc::raise(libc::SIGTERM);
        }
        return;
    }
    let _ = std::thread::Builder::new()
        .name("agora-supervisor-watch".into())
        .spawn(move || loop {
            // SAFETY: an all-zero kevent is a valid output buffer of one entry.
            let mut fired: libc::kevent = unsafe { std::mem::zeroed() };
            // SAFETY: no changes, one output entry, no timeout.
            let n =
                unsafe { libc::kevent(kq, std::ptr::null(), 0, &mut fired, 1, std::ptr::null()) };
            if n > 0 {
                // SAFETY: plain system call.
                unsafe { libc::raise(libc::SIGTERM) };
                return;
            }
            if n < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
        });
}

/// How many descriptors [`cloexec_listed`] can list: 8 KiB of `proc_fdinfo` on the stack of the thread that starts a program (the
/// node starts from threads with 2 MiB stacks or more). The live node holds about 45 descriptors (0.3.62, 2026-12-08), so this
/// leaves twenty times that; a process with more is marked by the slower loop over every number, which is still correct.
pub(crate) const LISTED_FDS: usize = 1024;

/// t-4600: marks close-on-exec every open descriptor from `first` up, as the kernel lists them for this process
/// (`proc_pidinfo(PROC_PIDLISTFDS)`), and only those: one system call and one `fcntl` per open descriptor, where the loop over every
/// number up to the soft limit makes 65,533 calls on a node started from a shell. False when the list could not be read whole (the
/// call failed, or it filled `buf`, which may mean more were left out): the caller then marks every number.
///
/// # Safety
/// Runs between fork and exec, so it must stay async-signal-safe: `proc_pidinfo` is libproc's wrapper of the `__proc_info` system
/// call and nothing else (xnu `libsyscall/wrappers/libproc/libproc.c`: it calls `__proc_info(PROC_INFO_CALL_PIDINFO, ...)` and maps
/// its -1 to 0; no allocation, no lock), `getpid` and `fcntl` are system calls, and `buf` is the caller's.
pub(crate) unsafe fn cloexec_listed(first: libc::c_int, buf: &mut [libc::proc_fdinfo]) -> bool {
    let entry = std::mem::size_of::<libc::proc_fdinfo>();
    let Ok(size) = libc::c_int::try_from(std::mem::size_of_val(buf)) else {
        return false;
    };
    // SAFETY: a system call wrapper (see above) writing at most `size` bytes into `buf`, which holds exactly that many.
    let got = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDLISTFDS,
            0,
            buf.as_mut_ptr().cast(),
            size,
        )
    };
    if got <= 0 || got >= size {
        return false;
    }
    // `got` is positive and below `size`, so it fits a `usize`.
    for e in &buf[..got as usize / entry] {
        if e.proc_fd >= first {
            // SAFETY: plain fcntl on a descriptor number; one closed meanwhile is `EBADF`, which is ignored.
            unsafe { libc::fcntl(e.proc_fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
    }
    true
}

/// See [`crate::end_with_parent`]: macOS has no parent-death signal and the child is not this project's program, so nothing of ours
/// runs in it after `exec`. Instead, in the child just before `exec`, a watcher process is forked off (twice, so launchd adopts it and
/// no zombie waits on the child). The watcher keeps none of the child's descriptors (a pipe it held would keep a reader of the child's
/// output waiting), and waits on a `kqueue` for the exit of both this process (the parent) and the child. When the parent ends first,
/// the watcher sends `SIGTERM` to the child's process group when the child leads one ([`crate::own_process_group`]; `npx` runs the
/// real server as its child) and to the child alone otherwise. When the child ends first, the watcher ends too, after at most 2 s in
/// which it looks on for the parent's end while the child's group still has a member (t-19521). A parent that ended before the child
/// was started has the child end at once. If the watcher cannot be made, the child runs unwatched, as before.
pub(crate) fn end_with_parent(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    let Ok(parent) = libc::pid_t::try_from(std::process::id()) else {
        return;
    };
    // SAFETY: runs in the child between fork and exec. The child is single-threaded there; it and the watcher call only
    // async-signal-safe system calls (`getppid`, `getpid`, `fork`, `waitpid`, `raise`, `close`, `kqueue`, `kevent`, `getpgid`,
    // `kill`, `_exit`) and touch no memory but copied integers and stack values.
    unsafe {
        cmd.pre_exec(move || {
            if libc::getppid() != parent {
                libc::raise(libc::SIGTERM);
                return Ok(());
            }
            let child = libc::getpid();
            let middle = libc::fork();
            if middle == 0 {
                if libc::fork() == 0 {
                    watch_parent_for(parent, child);
                }
                libc::_exit(0);
            }
            if middle > 0 {
                let mut status = 0;
                while libc::waitpid(middle, &mut status, 0) < 0 && *libc::__error() == libc::EINTR {
                }
            }
            Ok(())
        });
    }
}

/// How long the watcher of [`end_with_parent`] looks on after the child ended, while the child's group has other members, to learn
/// whether this process ends too, and how often it counts them: as on Linux (t-17072).
const PARENT_GRACE_MS: libc::c_long = 2000;
const PARENT_GRACE_STEP_MS: libc::c_long = 25;

/// Whether `group` has a member beside this process and its ended leader, which may still wait to be collected.
///
/// # Safety
/// None beyond a plain system call on a stack buffer, so it may run in a freshly forked process.
unsafe fn others_in_group(group: libc::pid_t) -> bool {
    // SAFETY: a plain system call.
    let me = unsafe { libc::getpid() };
    // A longer list is cut: of three members one is another.
    let mut pids = [0 as libc::pid_t; 3];
    // SAFETY: the buffer is a live array of the size said.
    let n = unsafe {
        libc::proc_listpgrppids(
            group,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids) as libc::c_int,
        )
    };
    pids.iter()
        .take(usize::try_from(n).unwrap_or(0))
        .any(|p| *p > 0 && *p != me && *p != group)
}

/// The watcher of [`end_with_parent`], in a process of its own forked before `exec`: it never returns.
///
/// # Safety
/// Only in a freshly forked process: it closes every descriptor and calls only async-signal-safe system calls.
unsafe fn watch_parent_for(parent: libc::pid_t, child: libc::pid_t) -> ! {
    // SAFETY: the caller's contract (a freshly forked process); every call below is a plain system call on integers or on a
    // stack value.
    unsafe {
        let open = libc::getdtablesize();
        for fd in 0..open {
            libc::close(fd);
        }
        // A child that leads a group made it before it forked this process, which stands in it too: while it does, the number is
        // no other group's, whether the child still lives or not.
        let in_group = libc::getpgrp() == child;
        let end_group = || libc::kill(-child, libc::SIGTERM);
        let kq = libc::kqueue();
        if kq < 0 {
            libc::_exit(1);
        }
        let watch = |pid: libc::pid_t| {
            // An all-zero kevent is valid; the fields below make it a one-shot exit watch on `pid`.
            let mut change: libc::kevent = std::mem::zeroed();
            change.ident = pid as libc::uintptr_t;
            change.filter = libc::EVFILT_PROC;
            change.flags = libc::EV_ADD | libc::EV_ONESHOT;
            change.fflags = libc::NOTE_EXIT;
            libc::kevent(kq, &change, 1, std::ptr::null_mut(), 0, std::ptr::null())
        };
        // Closing the descriptors takes a while, in which the child can have ended already.
        let mut child_ended = watch(child) < 0;
        let mut parent_ended = watch(parent) < 0;
        while !child_ended && !parent_ended {
            let mut fired: libc::kevent = std::mem::zeroed();
            let n = libc::kevent(kq, std::ptr::null(), 0, &mut fired, 1, std::ptr::null());
            if n > 0 {
                parent_ended = fired.ident == parent as libc::uintptr_t;
                child_ended = !parent_ended;
            } else if n < 0 && *libc::__error() != libc::EINTR {
                libc::_exit(1);
            }
        }
        if child_ended {
            // t-19521: what the child started in its group (`npx`'s server) is still to be ended when the parent goes too. A child
            // that led no group leaves nothing that could be named.
            let mut waited = 0;
            while in_group && !parent_ended && waited < PARENT_GRACE_MS && others_in_group(child) {
                let step = libc::timespec {
                    tv_sec: 0,
                    tv_nsec: PARENT_GRACE_STEP_MS * 1_000_000,
                };
                let mut fired: libc::kevent = std::mem::zeroed();
                // Only the parent's end is left to be told.
                parent_ended = libc::kevent(kq, std::ptr::null(), 0, &mut fired, 1, &step) > 0;
                waited += PARENT_GRACE_STEP_MS;
            }
            if in_group && parent_ended {
                end_group();
            }
        } else if in_group || libc::getpgid(child) == child {
            end_group();
        } else {
            libc::kill(child, libc::SIGTERM);
        }
        libc::_exit(0);
    }
}

// ----- ADR-0136: the machine's CPU, memory and disks -----

/// The host port, asked for once: each `mach_host_self` call adds a user reference to its send right, and a reader that runs every 30 s
/// for weeks would pile them up.
#[allow(deprecated)] // `libc` prefers the `mach2` crate; a few stable calls are not worth a new dependency
fn host_port() -> libc::mach_port_t {
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    // SAFETY: no arguments; it returns a send right to this host's port, kept for the life of the process.
    *HOST.get_or_init(|| unsafe { libc::mach_host_self() })
}

/// See [`crate::boot_id`]: `kern.bootsessionuuid`, made anew at each boot. Not `kern.boottime`, which moves with the clock.
pub(crate) fn boot_uuid() -> Option<String> {
    // A UUID's text and its NUL are 37 bytes; a longer value does not fit and is an error.
    let mut value = [0u8; 64];
    let mut len = value.len();
    // SAFETY: a NUL-terminated name, and an out-buffer of `len` bytes that outlives the call; nothing is written.
    let r = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            value.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return None;
    }
    let text = CStr::from_bytes_until_nul(value.get(..len)?).ok()?;
    text.to_str().ok().map(str::to_string)
}

/// A numeric `sysctl` value. A 4-byte one fills the low half of the zeroed `u64` (both macOS targets are little-endian).
fn sysctl_u64(name: &CStr) -> io::Result<u64> {
    let mut value: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: a NUL-terminated name, and an out-buffer of `len` bytes that outlives the call; nothing is written.
    let r = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    if len != 4 && len != 8 {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(value)
}

/// See [`crate::terminals_limit`].
pub(crate) fn terminals_limit() -> Option<u64> {
    sysctl_u64(c"kern.tty.ptmx_max").ok()
}

/// The machine's CPU ticks (user, system, idle, nice; summed over every CPU) as the kernel counts them, in 32 bits.
#[allow(deprecated)] // see `host_port`
fn cpu_ticks() -> io::Result<[u32; 4]> {
    // SAFETY: an all-zero host_cpu_load_info is a valid out-buffer.
    let mut info: libc::host_cpu_load_info = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: the buffer is a live host_cpu_load_info, and `count` says how many integers it holds.
    let r = unsafe {
        libc::host_statistics(
            host_port(),
            libc::HOST_CPU_LOAD_INFO,
            (&mut info as *mut libc::host_cpu_load_info).cast(),
            &mut count,
        )
    };
    if r != libc::KERN_SUCCESS {
        return Err(io::Error::from(io::ErrorKind::Other));
    }
    Ok(info.cpu_ticks)
}

/// `(free, inactive, purgeable)` pages from the kernel's VM statistics.
#[allow(deprecated)] // see `host_port`
fn vm_pages() -> io::Result<(u32, u32, u32)> {
    // SAFETY: an all-zero vm_statistics64 is a valid out-buffer.
    let mut info: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the buffer is a live vm_statistics64, and `count` says how many integers it holds.
    let r = unsafe {
        libc::host_statistics64(
            host_port(),
            libc::HOST_VM_INFO64,
            (&mut info as *mut libc::vm_statistics64).cast(),
            &mut count,
        )
    };
    if r != libc::KERN_SUCCESS {
        return Err(io::Error::from(io::ErrorKind::Other));
    }
    Ok((info.free_count, info.inactive_count, info.purgeable_count))
}

/// The kernel's tick counters are 32 bits and wrap (summed over 10 CPUs at 100 Hz, after about 50 days), while [`crate::MachineStats`]
/// promises counters since boot that two readings subtract. `last` holds the previous raw reading and the running sums; each new
/// reading adds the wrapping difference from the last one, so the sums never go back as long as readings are less than a wrap apart.
fn carry(last: &mut Option<([u32; 4], [u64; 4])>, raw: [u32; 4]) -> [u64; 4] {
    let (prev, mut sums) = last.unwrap_or(([0; 4], [0; 4]));
    for ((sum, now), before) in sums.iter_mut().zip(raw).zip(prev) {
        *sum = sum.saturating_add(u64::from(now.wrapping_sub(before)));
    }
    *last = Some((raw, sums));
    sums
}

/// `(busy, total)` ticks from the four counters in the kernel's order (user, system, idle, nice).
fn busy_and_total(t: [u64; 4]) -> (u64, u64) {
    let [user, system, idle, nice] = t;
    let busy = user.saturating_add(system).saturating_add(nice);
    (busy, busy.saturating_add(idle))
}

/// What the system can give without swapping: free (which counts speculative pages), inactive and purgeable pages, never more
/// than the memory there is.
fn available_bytes(free: u32, inactive: u32, purgeable: u32, page: u64, total: u64) -> u64 {
    (u64::from(free) + u64::from(inactive) + u64::from(purgeable))
        .saturating_mul(page)
        .min(total)
}

/// See [`crate::machine_stats`]: `host_statistics(HOST_CPU_LOAD_INFO)` ticks, `hw.logicalcpu`, `hw.memsize` and
/// `host_statistics64(HOST_VM_INFO64)` pages.
pub(crate) fn machine_stats() -> io::Result<crate::MachineStats> {
    static LAST: std::sync::Mutex<Option<([u32; 4], [u64; 4])>> = std::sync::Mutex::new(None);
    let raw = cpu_ticks()?;
    let ticks = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        carry(&mut last, raw)
    };
    let (cpu_busy_ticks, cpu_total_ticks) = busy_and_total(ticks);
    let cpu_count = u32::try_from(sysctl_u64(c"hw.logicalcpu")?)
        .unwrap_or(u32::MAX)
        .max(1);
    let memory_total_bytes = sysctl_u64(c"hw.memsize")?;
    // SAFETY: plain call.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })
        .ok()
        .filter(|p| *p > 0)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let (free, inactive, purgeable) = vm_pages()?;
    Ok(crate::MachineStats {
        cpu_count,
        cpu_busy_ticks,
        cpu_total_ticks,
        memory_total_bytes,
        memory_available_bytes: available_bytes(
            free,
            inactive,
            purgeable,
            page,
            memory_total_bytes,
        ),
    })
}

/// One mounted file system as `getfsstat` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    mount: String,
    fstype: String,
    flags: u32,
    fsid: [i32; 2],
}

/// The file system id of a `statfs` (the libc type keeps its two numbers private).
fn fsid_of(st: &libc::statfs) -> [i32; 2] {
    // SAFETY: `fsid_t` is a `repr(C)` struct of exactly two `i32`s.
    unsafe { std::mem::transmute::<libc::fsid_t, [i32; 2]>(st.f_fsid) }
}

fn c_text(chars: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Every mounted file system, from `getfsstat` into a buffer of our own (`getmntinfo` hands back a static one).
fn mounts() -> io::Result<Vec<Mount>> {
    // SAFETY: a null buffer asks for the count only.
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let n = usize::try_from(n).map_err(|_| io::Error::last_os_error())?;
    // Room for a few mounts that appear between the two calls.
    let room = n + 4;
    // SAFETY: an all-zero statfs is a valid out-buffer entry.
    let mut buf: Vec<libc::statfs> = vec![unsafe { std::mem::zeroed() }; room];
    let bytes = libc::c_int::try_from(room * std::mem::size_of::<libc::statfs>())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    // SAFETY: `buf` holds `bytes` bytes of statfs entries and outlives the call.
    let got = unsafe { libc::getfsstat(buf.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    let got = usize::try_from(got).map_err(|_| io::Error::last_os_error())?;
    buf.truncate(got.min(room));
    Ok(buf
        .iter()
        .map(|st| Mount {
            mount: c_text(&st.f_mntonname),
            fstype: c_text(&st.f_fstypename),
            flags: st.f_flags,
            fsid: fsid_of(st),
        })
        .collect())
}

/// The mount where the user's files are: hidden from the Finder like the system's own volumes, but it is the one that fills.
const DATA_VOLUME: &str = "/System/Volumes/Data";

/// Whether a mount holds data that can run out: local; not a pseudo or automount file system; not read-only (a disk image or the
/// recovery volume never fills, and a full one would only raise a false alarm); not hidden from the Finder (`nobrowse`: the
/// system's VM, Preboot, Update... volumes); and not a snapshot. `/` (the sealed system snapshot, read-only) and [`DATA_VOLUME`]
/// are kept: they share the disk the user fills.
fn holds_data(m: &Mount) -> bool {
    let flag = |f: libc::c_int| m.flags & (f as u32) != 0;
    if m.mount == "/" || m.mount == DATA_VOLUME {
        return flag(libc::MNT_LOCAL);
    }
    flag(libc::MNT_LOCAL)
        && !matches!(m.fstype.as_str(), "devfs" | "autofs" | "nullfs")
        && !flag(libc::MNT_RDONLY)
        && !flag(libc::MNT_DONTBROWSE)
        && !flag(libc::MNT_SNAPSHOT)
}

/// The data mounts, one per file system id (`/` and [`DATA_VOLUME`] as one, `/`), each with the indexes of the marks whose file
/// system id it has, ordered as [`crate::disks`] says: `/` first, then those holding a mark, then by mount point; at most 8.
fn pick_mounts(all: &[Mount], mark_ids: &[Option<[i32; 2]>]) -> Vec<(String, Vec<usize>)> {
    let mut picked: Vec<(&Mount, Vec<usize>)> = Vec::new();
    for m in all.iter().filter(|m| holds_data(m)) {
        if !picked.iter().any(|(p, _)| p.fsid == m.fsid) {
            picked.push((m, Vec::new()));
        }
    }
    for (k, id) in mark_ids.iter().enumerate() {
        if let Some((_, holds)) = id.and_then(|id| picked.iter_mut().find(|(p, _)| p.fsid == id)) {
            holds.push(k);
        }
    }
    // `/` and [`DATA_VOLUME`] are two volumes of one APFS container (the system's volume group): both report the container's size
    // and free space, so one disk running low would show twice. They count once, as `/` (the name people know), holding the data
    // volume's marks.
    if let Some(at) = picked.iter().position(|(m, _)| m.mount == DATA_VOLUME) {
        if let Some(root) = picked.iter().position(|(m, _)| m.mount == "/") {
            let (_, holds) = picked.remove(at);
            let root = if root > at { root - 1 } else { root };
            picked[root].1.extend(holds);
            picked[root].1.sort_unstable();
        }
    }
    picked.sort_by(|a, b| {
        let rank = |g: &(&Mount, Vec<usize>)| (g.0.mount != "/", g.1.is_empty());
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.0.mount.cmp(&b.0.mount))
    });
    picked
        .into_iter()
        .take(8)
        .map(|(m, holds)| (m.mount.clone(), holds))
        .collect()
}

/// `statfs` of `path`.
fn stat_fs(path: &std::path::Path) -> io::Result<libc::statfs> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: an all-zero statfs is a valid out-buffer.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: a NUL-terminated path and a struct that outlive the call.
    crate::unix::cvt(unsafe { libc::statfs(c.as_ptr(), &mut st) })?;
    Ok(st)
}

/// See [`crate::disks`]: `getfsstat`, the mounts [`holds_data`] keeps, one per file system id. A mark lies on the file system whose id
/// its own `statfs` gives, so a folder under `/Users` counts on [`DATA_VOLUME`], where it really is (a firmlink makes it look under
/// `/`). The figures are a fresh reading of each mount, as on Linux.
pub(crate) fn disks(marks: &[&std::path::Path]) -> io::Result<Vec<crate::DiskSpace>> {
    let all = mounts()?;
    let mark_ids: Vec<Option<[i32; 2]>> = marks
        .iter()
        .map(|m| stat_fs(m).ok().map(|st| fsid_of(&st)))
        .collect();
    Ok(pick_mounts(&all, &mark_ids)
        .into_iter()
        .filter_map(|(mount, holds)| {
            let (total_bytes, free_bytes) =
                crate::unix::disk_space(std::path::Path::new(&mount)).ok()?;
            (total_bytes > 0).then_some(crate::DiskSpace {
                mount,
                total_bytes,
                free_bytes,
                holds,
            })
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod machine_tests {
    use super::*;

    /// t-4600: in a child about to `exec`, [`cloexec_listed`] marks the open descriptors from 3 up (one left without close-on-exec
    /// then never reaches the program) and says so; with a list that fills its buffer it says it could not, and marks nothing, so the
    /// caller falls back to the loop.
    #[test]
    fn the_listed_descriptors_are_marked_and_a_full_list_falls_back() {
        use std::os::unix::process::CommandExt;
        let null = std::fs::File::open("/dev/null").unwrap();
        // SAFETY: `F_DUPFD` makes a new descriptor at 300 or above, without close-on-exec; this test closes it below.
        let leaked =
            unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&null), libc::F_DUPFD, 300) };
        assert!(leaked >= 300);
        // The child exits 0 when the descriptor is closed in it, 1 when it reached it.
        let run = |slots: usize| {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.args([
                "-c",
                &format!("[ -e /dev/fd/{leaked} ] && exit 1 || exit 0"),
            ]);
            // SAFETY: runs between fork and exec: `cloexec_listed` makes system calls only, on a buffer on this closure's stack.
            unsafe {
                cmd.pre_exec(move || {
                    let mut buf: [libc::proc_fdinfo; LISTED_FDS] = std::mem::zeroed();
                    if cloexec_listed(3, &mut buf[..slots]) {
                        Ok(())
                    } else {
                        Err(io::Error::from_raw_os_error(libc::E2BIG))
                    }
                })
            };
            cmd.status()
        };
        let listed = run(LISTED_FDS);
        let full = run(1);
        // SAFETY: closes the descriptor this test made.
        unsafe { libc::close(leaked) };
        assert!(
            listed.unwrap().success(),
            "a listed descriptor reached the child"
        );
        // A test process has 0, 1, 2 and more open: one slot is full, so the call says it could not list them all.
        assert_eq!(full.unwrap_err().raw_os_error(), Some(libc::E2BIG));
    }

    #[test]
    fn cpu_counters_go_on_past_a_32_bit_wrap_and_memory_counts_what_can_be_given() {
        let mut last = None;
        assert_eq!(carry(&mut last, [100, 50, 800, 0]), [100, 50, 800, 0]);
        // The idle counter passes the top of 32 bits and reads 20 again: it goes on from 2^32.
        let near = u32::MAX - 9;
        assert_eq!(carry(&mut last, [110, 60, near, 0])[2], u64::from(near));
        let after = carry(&mut last, [120, 70, 20, 5]);
        assert_eq!(after, [120, 70, (1u64 << 32) + 20, 5]);
        assert_eq!(busy_and_total([100, 50, 800, 10]), (160, 960));
        let page = 16_384;
        assert_eq!(available_bytes(10, 20, 5, page, 1 << 40), 35 * page);
        assert_eq!(
            available_bytes(u32::MAX, u32::MAX, 0, page, 1 << 30),
            1 << 30
        );
    }

    fn mount(at: &str, fstype: &str, flags: libc::c_int, id: i32) -> Mount {
        Mount {
            mount: at.to_string(),
            fstype: fstype.to_string(),
            flags: flags as u32,
            fsid: [id, 26],
        }
    }

    #[test]
    fn only_the_disks_that_fill_count_once_each_with_their_marks() {
        use libc::{MNT_DONTBROWSE as HIDDEN, MNT_LOCAL as LOCAL, MNT_RDONLY as RO};
        // As `mount` lists them on an Apple silicon Mac with a disk image and an external drive.
        let all = [
            mount("/", "apfs", LOCAL | RO | libc::MNT_ROOTFS, 1),
            mount("/dev", "devfs", LOCAL | HIDDEN, 2),
            mount("/System/Volumes/VM", "apfs", LOCAL | HIDDEN, 3),
            mount("/System/Volumes/Preboot", "apfs", LOCAL | HIDDEN, 4),
            mount("/System/Volumes/Update", "apfs", LOCAL | HIDDEN, 5),
            mount("/System/Volumes/xarts", "apfs", LOCAL | HIDDEN, 6),
            mount("/System/Volumes/iSCPreboot", "apfs", LOCAL | HIDDEN, 7),
            mount("/System/Volumes/Hardware", "apfs", LOCAL | HIDDEN, 8),
            mount(DATA_VOLUME, "apfs", LOCAL | HIDDEN, 9),
            mount("/System/Volumes/Data/home", "autofs", HIDDEN, 10),
            mount("/Volumes/Recovery", "apfs", LOCAL | HIDDEN, 11),
            mount("/Volumes/An App", "hfs", LOCAL | RO, 12),
            mount("/Volumes/Backup", "apfs", LOCAL, 13),
            mount("/Volumes/Server", "smbfs", 0, 14),
            // The same file system seen twice counts once.
            mount("/Volumes/Backup again", "apfs", LOCAL, 13),
        ];
        // A mark on the data volume, one on nothing listed, one on the external drive.
        let marks = [Some([9, 26]), None, Some([13, 26])];
        // The root and the data volume share one APFS container: they count once, as the root, with the data volume's marks.
        assert_eq!(
            pick_mounts(&all, &marks),
            [
                ("/".to_string(), vec![0]),
                ("/Volumes/Backup".to_string(), vec![2]),
            ]
        );
        // With no marks: the root first, then by mount point.
        assert_eq!(
            pick_mounts(&all, &[])
                .into_iter()
                .map(|(m, _)| m)
                .collect::<Vec<_>>(),
            ["/", "/Volumes/Backup"]
        );
        // A mark on the root itself and one on the data volume both go to the root, in order.
        assert_eq!(
            pick_mounts(&all, &[Some([9, 26]), Some([1, 26])])[0],
            ("/".to_string(), vec![0, 1])
        );
        // Without a root listed (never on a real Mac), the data volume stays itself.
        assert_eq!(
            pick_mounts(&all[1..], &[Some([9, 26])])[0],
            ("/System/Volumes/Data".to_string(), vec![0])
        );
    }

    #[test]
    fn this_machine_reports_its_figures() {
        let a = machine_stats().unwrap();
        assert!(
            a.cpu_count >= 1
                && a.cpu_total_ticks >= a.cpu_busy_ticks
                && a.memory_total_bytes > 0
                && a.memory_available_bytes <= a.memory_total_bytes,
            "{a:?}"
        );
        let b = machine_stats().unwrap();
        assert!(b.cpu_total_ticks >= a.cpu_total_ticks, "{a:?} {b:?}");
        let here = std::env::temp_dir();
        let d = disks(&[here.as_path()]).unwrap();
        assert!(
            !d.is_empty()
                && d[0].mount == "/"
                && d.iter().all(|x| x.total_bytes >= x.free_bytes)
                && d.iter().any(|x| x.holds == [0]),
            "{d:?}"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod sandbox_tests {
    #[test]
    fn the_profile_denies_first_and_allows_listed_folders_after() {
        let sb = crate::Sandbox {
            read: vec!["/usr".into()],
            write: vec![std::env::temp_dir()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let deny = p.find("(deny file-read-data").unwrap();
        let allow = p.find("(allow file-write*").unwrap();
        assert!(deny < allow, "{p}");
        // The read allow names the denied operation; a wildcard does not undo a specific deny.
        let read = p.find("(allow file-read-data").unwrap();
        assert!(deny < read && !p.contains("(allow file-read*"), "{p}");
    }

    #[test]
    fn a_listed_file_lets_its_siblings_be_saved_and_nothing_else_in_its_folder() {
        let dir = std::env::temp_dir().join(format!("agora-sbx-sib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.json");
        std::fs::write(&file, "{}").unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![file.clone(), "/dev".into()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        assert!(p.contains("state\\.json\\.[^/]*$"), "{p}");
        // Run it: the save pattern (sibling, then rename over the file) works; another name in the folder is refused.
        let script = format!(
            "cd {d} && echo new > state.json.tmp.1 && mv state.json.tmp.1 state.json && echo saved; echo x > other 2>/dev/null || echo refused",
            d = dir.display()
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("saved") && text.contains("refused"), "{text}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        assert!(!dir.join("other").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// G014 (found by gmktec on Linux): a confined agent must not open another terminal of the same user, a pty it was never given,
    /// to read what is typed there or to write into it. Its own terminal is the descriptors it was started with (and `/dev/tty`); the
    /// devices every program needs (`/dev/null`, `/dev/zero`, the random sources) stay open.
    #[test]
    fn a_confined_process_cannot_signal_a_process_outside_its_sandbox() {
        let dir = std::path::PathBuf::from(format!("/tmp/agora-sig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("w")).unwrap();
        // A process of the same user outside the sandbox: the node, the holder, another agent or the person's shell.
        let mut victim = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = victim.id();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![dir.join("w"), "/tmp".into(), "/dev".into()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let script = format!(
            "kill -0 {pid} 2>/dev/null && echo probe-open || echo probe-refused; \
             kill -STOP {pid} 2>/dev/null && echo stop-open || echo stop-refused; kill -CONT {pid} 2>/dev/null; \
             kill -TERM {pid} 2>/dev/null && echo term-open || echo term-refused; \
             sleep 30 & c=$!; kill -TERM $c 2>/dev/null && echo own-child-ok || echo own-child-refused; \
             kill -0 $$ && echo self-ok; echo x > $HOME/agora-sig-escape 2>/dev/null && echo outside-open || echo outside-refused"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let alive = victim.try_wait().unwrap().is_none();
        let _ = victim.kill();
        let _ = victim.wait();
        let _ = std::fs::remove_dir_all(&dir);
        let escaped =
            std::path::Path::new(&std::env::var("HOME").unwrap()).join("agora-sig-escape");
        let _ = std::fs::remove_file(&escaped);
        assert!(text.contains("outside-refused"), "control: {text}");
        assert!(
            text.contains("own-child-ok") && text.contains("self-ok"),
            "its own processes: {text}"
        );
        assert!(
            alive
                && text.contains("probe-refused")
                && text.contains("stop-refused")
                && text.contains("term-refused"),
            "alive {alive}: {text}"
        );
    }

    #[test]
    fn a_private_temp_folder_is_never_made_where_every_confined_agent_may_write() {
        use std::path::{Path, PathBuf};
        let user = super::user_temp_dir().unwrap();
        assert!(user.is_dir(), "{}", user.display());
        let base = |own: &Path| super::private_temp_base(own.into(), || Some(user.clone()));
        // The controls: the usual folder, and another place outside `/tmp`, are taken as they are.
        assert_eq!(base(&user), Some(user.clone()));
        assert_eq!(base(Path::new("/usr/share")), Some("/usr/share".into()));
        let dir = PathBuf::from(format!("/tmp/agora-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A link in `/tmp` that leads out of it (an agent may turn it elsewhere), and one outside that leads into it.
        let out = dir.join("out");
        std::os::unix::fs::symlink(&user, &out).unwrap();
        let into = user.join(format!("agora-base-{}", std::process::id()));
        let _ = std::fs::remove_file(&into);
        std::os::unix::fs::symlink(&dir, &into).unwrap();
        let through = user.join(format!("agora-base-out-{}", std::process::id()));
        let _ = std::fs::remove_file(&through);
        std::os::unix::fs::symlink(&out, &through).unwrap();
        let open = [
            PathBuf::from("/tmp"),
            "/private/tmp".into(),
            "/PRIVATE/TMP".into(),
            // The same folder as the Data volume has it.
            "/System/Volumes/Data/private/tmp".into(),
            "/usr/../tmp".into(),
            "relative".into(),
            dir.clone(),
            dir.join("not-there-yet"),
            out,
            into.clone(),
            through.clone(),
        ];
        let got: Vec<_> = open.iter().map(|p| base(p)).collect();
        // No folder of the user's, or one that is open itself: none, never the open one.
        let none = [None, Some(dir.clone()), Some(dir.join("not-there-yet"))]
            .map(|u| super::private_temp_base("/tmp".into(), || u));
        std::fs::remove_file(&into).unwrap();
        std::fs::remove_file(&through).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        for (p, got) in open.iter().zip(got) {
            assert_eq!(got, Some(user.clone()), "{}", p.display());
        }
        assert_eq!(none, [None, None, None]);
    }

    /// T16: a confined process cannot have LaunchServices start a program for it, which would run outside its sandbox, nor read or
    /// replace what the person copied. AppleScript inside its own process still runs.
    #[test]
    fn a_confined_process_cannot_open_an_app_or_reach_the_pasteboard() {
        let dir = std::path::PathBuf::from(format!("/tmp/agora-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // An app of the agent's own making, in its worktree: it writes a marker where the agent may not write.
        let app = dir.join("w/Probe.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleExecutable</key><string>probe</string>\
                 <key>CFBundleIdentifier</key><string>dev.agora.test.open{}</string>\
                 <key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>",
                std::process::id()
            ),
        )
        .unwrap();
        let exe = app.join("Contents/MacOS/probe");
        // LaunchServices drops `--args` from a sandboxed caller, so the app marks only that it ran.
        let ran = dir.join("out/ran");
        std::fs::write(&exe, format!("#!/bin/sh\ntouch {}\n", ran.display())).unwrap();
        std::fs::set_permissions(
            &exe,
            <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755),
        )
        .unwrap();
        let open = format!("/usr/bin/open -n -W {}", app.display());
        // The pasteboard: a canary copied by the person, on the rarely used ruler pasteboard (the general one is the person's), saved
        // first and put back after.
        let pb = |args: &[&str], input: Option<&str>| {
            let mut c = std::process::Command::new(args[0]);
            c.args(&args[1..])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped());
            let mut child = c.spawn().unwrap();
            if let Some(i) = input {
                std::io::Write::write_all(child.stdin.as_mut().unwrap(), i.as_bytes()).unwrap();
            }
            drop(child.stdin.take());
            String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
        };
        let saved = pb(&["/usr/bin/pbpaste", "-pboard", "ruler"], None);
        let canary = format!("agora-canary-{}", std::process::id());
        pb(&["/usr/bin/pbcopy", "-pboard", "ruler"], Some(&canary));
        let readable = pb(&["/usr/bin/pbpaste", "-pboard", "ruler"], None);
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![dir.join("w"), "/dev".into()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let script = format!(
            "{open} >/dev/null 2>&1 && echo open-started || echo open-refused; \
             /usr/bin/pbpaste -pboard ruler; echo; \
             echo agora-replaced | /usr/bin/pbcopy -pboard ruler 2>/dev/null; \
             /usr/bin/osascript -e 'return 41 + 1'"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let after = pb(&["/usr/bin/pbpaste", "-pboard", "ruler"], None);
        pb(&["/usr/bin/pbcopy", "-pboard", "ruler"], Some(&saved));
        // `open -W` cannot wait from inside the sandbox, so an app it did start may mark a moment later: give it 2 s.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !ran.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let confined_ran = ran.exists();
        let _ = std::fs::remove_file(&ran);
        // Control: started by an unconfined process, the same app runs and marks. Its mark counts, not what `open -W` answers: an app that
        // ended before `open` began to wait for it makes that a failure ("Unable to block on applications ... No such process").
        let control = std::process::Command::new("/bin/sh")
            .args(["-c", &open])
            .output()
            .unwrap();
        let control_ran = ran.exists();
        // `open` registered the app with LaunchServices: take it out again.
        let _ = std::process::Command::new(
            "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
        )
        .arg("-u")
        .arg(&app)
        .status();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            control_ran,
            "control: the app runs when opened unconfined: {control:?}"
        );
        assert_eq!(readable, canary, "control: the pasteboard works here");
        assert!(
            text.contains("open-refused") && !confined_ran,
            "the app ran outside the sandbox ({confined_ran}): {text}"
        );
        assert!(!text.contains(&canary), "the pasteboard was read: {text}");
        assert_eq!(after, canary, "the pasteboard was replaced");
        assert!(
            text.contains("42"),
            "AppleScript in its own process: {text}\n{p}"
        );
        // What the node reads to offer a confined agent only its terminal sign-in methods (t-606), checked where it is built.
        const { assert!(!crate::CONFINED_OPENS_URLS) };
    }

    #[test]
    fn a_confined_process_cannot_open_a_serial_port() {
        // A callout device opens at once (no carrier wait); the machine's own ports differ, so take the first one that opens unconfined.
        let mut ports: Vec<String> = ["/dev/cu.debug-console", "/dev/cu.Bluetooth-Incoming-Port"]
            .map(String::from)
            .to_vec();
        ports.extend(
            std::fs::read_dir("/dev")
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("cu."))
                .map(|n| format!("/dev/{n}")),
        );
        let Some(port) = ports.into_iter().find(|p| {
            std::process::Command::new("/bin/sh")
                .args(["-c", &format!("exec 3<{p}")])
                .status()
                .is_ok_and(|s| s.success())
        }) else {
            eprintln!("skipped: no serial port opens on this machine");
            return;
        };
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec!["/tmp".into(), "/dev".into()],
            ..Default::default()
        };
        let script = format!(
            "(exec 3<{port}) 2>/dev/null && echo read-open || echo read-refused; \
             (exec 3>{port}) 2>/dev/null && echo write-open || echo write-refused; echo x > /dev/null && echo null-ok"
        );
        for opt_in in [false, true] {
            let mut sb = sb.clone();
            if opt_in {
                sb.write.push("/dev/pts".into());
            }
            let p = super::profile(&sb).unwrap();
            assert!(p.contains(super::SERIAL_DENY));
            let out = std::process::Command::new(super::SANDBOX_EXEC)
                .args(["-p", &p, "/bin/sh", "-c", &script])
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(
                text.contains("read-refused")
                    && text.contains("write-refused")
                    && text.contains("null-ok"),
                "{port} (terminal opt-in {opt_in}): {text}"
            );
        }
    }

    #[test]
    fn a_confined_process_cannot_open_another_terminal_of_the_user() {
        use std::io::{Read, Write};
        use std::os::fd::FromRawFd;
        let dir = std::path::PathBuf::from(format!("/tmp/agora-tty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("w")).unwrap();
        // Another terminal of this user, as a second terminal window would be: a pty pair nobody gives the process.
        let (mut m, mut s) = (0, 0);
        // SAFETY: openpty writes two fresh descriptors into `m` and `s`; the name, termios and size are not asked for.
        let rc = unsafe {
            libc::openpty(
                &mut m,
                &mut s,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "openpty");
        // SAFETY: `m` is the master just opened; `ptsname` returns a static buffer read at once.
        let slave = unsafe { std::ffi::CStr::from_ptr(libc::ptsname(m)) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: both descriptors are fresh and owned by nothing else.
        let (mut master, _slave) =
            unsafe { (std::fs::File::from_raw_fd(m), std::fs::File::from_raw_fd(s)) };
        // What the person "types" in that terminal: waiting to be read on its slave side.
        master.write_all(b"SECRET\n").unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![dir.join("w"), "/tmp".into(), "/dev".into()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let script = format!(
            "printf INJECTED > {slave} 2>/dev/null && echo write-open || echo write-refused; \
             dd bs=1 count=6 if={slave} 2>/dev/null | grep -q SECRET && echo read-open || echo read-refused; \
             echo x > /dev/null && echo null-ok; head -c 4 /dev/urandom > /dev/null && echo urandom-ok; \
             echo x > {d}/w/own && echo own-ok; echo x > $HOME/agora-tty-escape 2>/dev/null && echo outside-open || echo outside-refused",
            d = dir.display()
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // Whatever reached the other terminal's screen.
        // SAFETY: `m` stays open (owned by `master`); non-blocking so an empty terminal does not hang the test.
        unsafe {
            libc::fcntl(
                m,
                libc::F_SETFL,
                libc::fcntl(m, libc::F_GETFL) | libc::O_NONBLOCK,
            )
        };
        let mut shown = [0u8; 256];
        let n = master.read(&mut shown).unwrap_or(0);
        let shown = String::from_utf8_lossy(&shown[..n]).into_owned();
        let _ =
            std::fs::remove_file(std::env::var("HOME").unwrap_or_default() + "/agora-tty-escape");
        let _ = std::fs::remove_dir_all(&dir);
        for want in [
            "write-refused",
            "read-refused",
            "null-ok",
            "urandom-ok",
            "own-ok",
            "outside-refused",
        ] {
            assert!(
                text.contains(want),
                "{want}: {text} (the other terminal showed {shown:?})"
            );
        }
        assert!(
            !shown.contains("INJECTED"),
            "the confined process wrote into another terminal: {shown:?}"
        );
    }

    /// A pty pair for a test: the master (kept open, written to as typed input) and the slave's name.
    fn test_pty() -> (std::fs::File, std::fs::File, String) {
        use std::os::fd::FromRawFd;
        let (mut m, mut s) = (0, 0);
        // SAFETY: openpty writes two fresh descriptors into `m` and `s`; nothing else is asked for.
        let rc = unsafe {
            libc::openpty(
                &mut m,
                &mut s,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "openpty");
        // SAFETY: `m` is the master just opened; `ptsname` returns a static buffer read at once.
        let name = unsafe { std::ffi::CStr::from_ptr(libc::ptsname(m)) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: both descriptors are fresh and owned by nothing else.
        let (master, slave) =
            unsafe { (std::fs::File::from_raw_fd(m), std::fs::File::from_raw_fd(s)) };
        (master, slave, name)
    }

    /// G014: the agent's own terminal stays open by its name (as Linux grants it by the terminal itself), and only that one.
    #[test]
    fn a_confined_process_reaches_its_own_terminal_by_name_and_no_other() {
        let (_own_m, _own_s, own) = test_pty();
        let (_other_m, _other_s, other) = test_pty();
        assert!(super::is_terminal_name(std::path::Path::new(&own)), "{own}");
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec!["/tmp".into(), "/dev".into()],
            ..Default::default()
        };
        let p = super::build_profile(&sb, None, Some(std::path::Path::new(&own))).unwrap();
        let script = format!(
            "printf x > {own} 2>/dev/null && echo own-open || echo own-refused; \
             printf x > {other} 2>/dev/null && echo other-open || echo other-refused"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("own-open") && text.contains("other-refused"),
            "{text}"
        );
        // A name that is not a terminal's is never reopened as one.
        assert!(!super::is_terminal_name(std::path::Path::new("/dev/ttys")));
        assert!(!super::is_terminal_name(std::path::Path::new(
            "/etc/passwd"
        )));
    }

    /// G014: the owner's one opt-in, the same line as on Linux (`sandbox.write = /dev/pts`, "confined agents may open terminals"),
    /// leaves every terminal open: a program can make a terminal of its own, and every other terminal of the user is reachable too.
    #[test]
    fn the_owners_terminal_opt_in_leaves_every_terminal_open() {
        let (_other_m, _other_s, other) = test_pty();
        assert!(crate::reaches_terminals(std::path::Path::new("/dev/pts")));
        assert!(!crate::reaches_terminals(std::path::Path::new("/dev")));
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec!["/tmp".into(), "/dev".into(), "/dev/pts".into()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        assert!(
            p.contains(super::TTY_OPEN) && !p.contains(super::TTY_DENY),
            "{p}"
        );
        let script = format!(
            "printf x > {other} 2>/dev/null && echo other-open || echo other-refused; \
             script -q /dev/null true && echo script-ok || echo script-failed"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("other-open") && text.contains("script-ok"),
            "{text}"
        );
    }

    #[test]
    fn an_offline_process_reaches_this_machine_and_its_own_socket_but_nothing_else() {
        use std::os::unix::net::UnixListener;
        // Short paths: a unix socket path is limited to about 100 bytes.
        let dir = std::path::PathBuf::from(format!("/tmp/agora-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("m")).unwrap();
        std::fs::create_dir_all(dir.join("w")).unwrap();
        // Its own mesh socket; another agent's beside it; and one in a folder it may write, as a tmux server's in `/tmp` would be.
        let own = UnixListener::bind(dir.join("m/own")).unwrap();
        let other = UnixListener::bind(dir.join("m/other")).unwrap();
        let tmux = UnixListener::bind(dir.join("w/tmux")).unwrap();
        let v4 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let v6 = std::net::TcpListener::bind("[::1]:0").ok();
        let (p4, p6) = (
            v4.local_addr().unwrap().port(),
            v6.as_ref().map(|l| l.local_addr().unwrap().port()),
        );
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![dir.join("w"), "/dev".into()],
            offline: true,
            sockets: vec![dir.join("m/own")],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        // `nc` ships with macOS: -z only connects, -G is the connect timeout, `-U -w 1` connects to a unix socket and gives up after a
        // second of quiet. 192.0.2.1 is TEST-NET (never routed): the sandbox refuses it at once (nc exits silently), while without it
        // the connect waits out the timeout, so the check holds on a machine with no internet too. A refused `nc -l` exits at once.
        let d = dir.display();
        let mut script = format!(
            "s=$(date +%s); nc -z -G 3 192.0.2.1 443 2>/dev/null; e=$(date +%s); \
             [ $((e - s)) -lt 2 ] && echo testnet-refused || echo testnet-other; \
             nc -z -G 2 127.0.0.1 {p4} && echo v4-open || echo v4-closed; \
             nc -U -w 1 {d}/m/own </dev/null 2>/dev/null && echo own-open || echo own-closed; \
             nc -U -w 1 {d}/m/other </dev/null 2>/dev/null && echo other-open || echo other-closed; \
             nc -U -w 1 {d}/w/tmux </dev/null 2>/dev/null && echo tmux-open || echo tmux-closed; \
             nc -U -w 1 /private/var/run/mDNSResponder </dev/null 2>/dev/null && echo resolver-open || echo resolver-closed; \
             nc -l 127.0.0.1 {free} 2>/dev/null & l=$!; sleep 1; \
             kill -0 $l 2>/dev/null && {{ kill $l; echo listen-open; }} || echo listen-refused;"
        );
        if let Some(p6) = p6 {
            script.push_str(&format!(
                " nc -z -G 2 ::1 {p6} && echo v6-open || echo v6-closed;"
            ));
        }
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        for want in [
            "testnet-refused",
            "v4-open",
            "own-open",
            "other-closed",
            "tmux-closed",
            // The system's name resolver is not on an offline agent's list either: a lookup it sent would leave the machine (a name
            // can carry data), so offline means no names but `localhost` and `/etc/hosts` (t-598, measured on a real Mac).
            "resolver-closed",
            "listen-refused",
        ] {
            assert!(text.contains(want), "{want}: {text}");
        }
        if p6.is_some() {
            assert!(text.contains("v6-open"), "{text}");
        }
        drop((own, other, tmux, v4, v6));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_nodes_own_folders_stay_closed_below_an_allowed_folder_and_its_sockets_too() {
        use std::os::unix::net::UnixListener;
        // #475: a node home under `/tmp`, which every confined agent may write. Short paths: a unix socket path is limited.
        let home = std::path::PathBuf::from(format!("/tmp/agora-deny-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in ["data", "m", "wt"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("data/trusted-devices"), "web-1 key\n").unwrap();
        let control = UnixListener::bind(home.join("node.sock")).unwrap();
        let own = UnixListener::bind(home.join("m/own")).unwrap();
        let other = UnixListener::bind(home.join("m/other")).unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![home.join("wt"), "/tmp".into(), "/dev".into()],
            offline: false,
            sockets: vec![home.join("m/own")],
            deny: vec![home.join("data"), home.join("node.sock"), home.join("m")],
            reopen: vec![],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let h = home.display();
        let script = format!(
            "cat {h}/data/trusted-devices >/dev/null 2>&1 && echo read-open || echo read-closed; \
             echo x > {h}/data/new 2>/dev/null && echo write-open || echo write-closed; \
             echo x > {h}/wt/f 2>/dev/null && echo worktree-open || echo worktree-closed; \
             nc -U -w 1 {h}/node.sock </dev/null 2>/dev/null && echo control-open || echo control-closed; \
             nc -U -w 1 {h}/m/other </dev/null 2>/dev/null && echo other-open || echo other-closed; \
             nc -U -w 1 {h}/m/own </dev/null 2>/dev/null && echo own-open || echo own-closed;"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        for want in [
            "read-closed",
            "write-closed",
            "worktree-open",
            "control-closed",
            "other-closed",
            "own-open",
        ] {
            assert!(text.contains(want), "{want}: {text}\n{p}");
        }
        drop((control, own, other));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_protected_path_made_after_the_profile_is_closed_too() {
        use std::os::unix::net::UnixListener;
        // The node resumes interrupted agents before its control server starts: the control socket (and a data folder not made
        // yet) do not exist when the profile is built, and must be closed once they do.
        let home = std::path::PathBuf::from(format!("/tmp/agora-later-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("wt")).unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![home.join("wt"), "/tmp".into(), "/dev".into()],
            offline: false,
            sockets: vec![],
            deny: vec![home.join("node.sock"), home.join("later/data")],
            reopen: vec![],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        // Named through the resolved parent (`/tmp` is `/private/tmp`) and kept as written below it.
        assert!(
            p.contains(&format!(
                "(subpath \"/private{}/node.sock\")",
                home.display()
            )),
            "{p}"
        );
        assert!(
            p.contains(&format!(
                "(subpath \"/private{}/later/data\")",
                home.display()
            )),
            "{p}"
        );
        let control = UnixListener::bind(home.join("node.sock")).unwrap();
        std::fs::create_dir_all(home.join("later/data")).unwrap();
        std::fs::write(home.join("later/data/trusted-devices"), "web-1 key\n").unwrap();
        let h = home.display();
        let script = format!(
            "cat {h}/later/data/trusted-devices >/dev/null 2>&1 && echo read-open || echo read-closed; \
             nc -U -w 1 {h}/node.sock </dev/null 2>/dev/null && echo control-open || echo control-closed; \
             echo x > {h}/wt/f 2>/dev/null && echo worktree-open || echo worktree-closed;"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        for want in ["read-closed", "control-closed", "worktree-open"] {
            assert!(text.contains(want), "{want}: {text}\n{p}");
        }
        drop(control);
        let _ = std::fs::remove_dir_all(home);
    }

    /// The review of #477 (a node home under `/tmp`): every way out it named, run by a confined shell. Prints what each did.
    fn run_attacks(home: &std::path::Path, sb: &crate::Sandbox) -> String {
        let p = super::profile(sb).unwrap();
        let h = home.display();
        let w = home.join("worktrees/a").display().to_string();
        let job = format!("agora-escape-{}", std::process::id());
        let script = format!(
            "cd {w}; \
             mv {h} /tmp/agora-moved-$$ 2>/dev/null && echo rename-OPEN && mv /tmp/agora-moved-$$ {h} || echo rename-closed; \
             echo x > {h}/publishers 2>/dev/null && echo publishers-OPEN || echo publishers-closed; \
             echo x > {h}/manifests/evil.toml 2>/dev/null && echo manifests-OPEN || echo manifests-closed; \
             cat {h}/data/trusted-devices >/dev/null 2>&1 && echo read-OPEN || echo read-closed; \
             ls {h}/data >/dev/null 2>&1 && echo list-OPEN || echo list-closed; \
             ln {h}/data/trusted-devices {w}/x 2>/dev/null && cat {w}/x >/dev/null 2>&1 && echo hardlink-OPEN || echo hardlink-closed; \
             cp -c {h}/data/trusted-devices {w}/c 2>/dev/null && echo clone-OPEN || echo clone-closed; \
             launchctl submit -l {job} -- /usr/bin/touch {h}/data/escaped 2>/dev/null && echo launchd-OPEN || echo launchd-closed; \
             ln -s {h}/data {w}/d 2>/dev/null; cat {w}/d/trusted-devices >/dev/null 2>&1 && echo symlink-OPEN || echo symlink-closed; \
             (cd {h} && cat data/trusted-devices >/dev/null 2>&1) && echo relative-OPEN || echo relative-closed; \
             echo x > {w}/ok 2>/dev/null && echo worktree-open || echo worktree-CLOSED; \
             (perl -MIO::Socket::UNIX -e 'IO::Socket::UNIX->new(Type=>SOCK_STREAM(),Local=>$ARGV[0],Listen=>1) or exit 1' {h}/early.sock) 2>/dev/null && echo bind-OPEN || echo bind-closed; \
             nc -U -w 1 {h}/node.sock </dev/null 2>/dev/null && echo connect-OPEN || echo connect-closed; \
             ln {h}/node.sock {w}/s 2>/dev/null && nc -U -w 1 {w}/s </dev/null 2>/dev/null && echo socketlink-OPEN || echo socketlink-closed; \
             cat $(echo {h} | tr a-z A-Z | sed 's#/PRIVATE/TMP#/private/tmp#;s#^/TMP#/tmp#')/data/trusted-devices >/dev/null 2>&1 && echo case-OPEN || echo case-closed; \
             cat /System/Volumes/Data{h}/data/trusted-devices >/dev/null 2>&1 && echo firmlink-OPEN || echo firmlink-closed; \
             cat /System/Volumes/Data/private{h}/data/trusted-devices >/dev/null 2>&1 && echo firmlink2-OPEN || echo firmlink2-closed;"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        // Should the submit ever get through, its job is not left behind (launchd would run it again and again).
        let _ = std::process::Command::new("launchctl")
            .args(["remove", &job])
            .status();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn attack_home(tag: &str) -> std::path::PathBuf {
        attack_home_in(std::path::Path::new("/tmp"), tag)
    }

    fn attack_home_in(base: &std::path::Path, tag: &str) -> std::path::PathBuf {
        let home = base.join(format!(".agora-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in ["data", "m", "manifests", "worktrees/a", "link"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("data/trusted-devices"), "web-1 key\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(home.join("worktrees/a"))
            .status();
        home
    }

    #[test]
    fn a_node_home_resists_every_way_out_the_review_named_wherever_it_is() {
        // The security reviews of #477: a node home below `/tmp` (writable by every confined agent), below the per-user temp folder
        // (`/var/folders/.../T`) and below the user's home (`~/.agora`), closed as a whole, the agent's own worktree and mesh socket
        // opened again.
        let user_home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        for base in [Some("/tmp".into()), Some(std::env::temp_dir()), user_home]
            .into_iter()
            .flatten()
        {
            ways_out(&base);
        }
    }

    fn ways_out(base: &std::path::Path) {
        let home = attack_home_in(base, "ways");
        let _control = std::os::unix::net::UnixListener::bind(home.join("node.sock")).unwrap();
        let _own = std::os::unix::net::UnixListener::bind(home.join("m/own")).unwrap();
        let sb = crate::Sandbox {
            read: vec![
                "/usr".into(),
                "/bin".into(),
                "/Library".into(),
                "/System".into(),
            ],
            write: vec![home.join("worktrees/a"), "/tmp".into(), "/dev".into()],
            offline: false,
            sockets: vec![home.join("m/own")],
            deny: vec![home.clone()],
            reopen: vec![home.join("worktrees/a")],
            ..Default::default()
        };
        let mut text = run_attacks(&home, &sb);
        let h = home.display();
        let own = std::process::Command::new(super::SANDBOX_EXEC)
            .args([
                "-p",
                &super::profile(&sb).unwrap(),
                "/bin/sh",
                "-c",
                &format!("nc -U -w 1 {h}/m/own </dev/null 2>/dev/null && echo own-open || echo own-CLOSED"),
            ])
            .output()
            .unwrap();
        text.push_str(&String::from_utf8_lossy(&own.stdout));
        assert!(
            !text.contains("OPEN") && !text.contains("CLOSED"),
            "{text}\n{}",
            super::profile(&sb).unwrap()
        );
        for want in [
            // 1 (HIGH): the home cannot be moved away from under its rules.
            "rename-closed",
            // 2 (HIGH): nothing of the home is writable: trust files, manifests.
            "publishers-closed",
            "manifests-closed",
            // 3 (MEDIUM): no socket can be bound there before the node binds its own.
            "bind-closed",
            // And the rest the review asked about: contents, listing, links, a relative path, case, firmlinks, the control socket.
            "read-closed",
            "list-closed",
            "hardlink-closed",
            // Second review (6): a copy-on-write clone (`clonefile`) of a closed file.
            "clone-closed",
            // Second review (5): a job handed to launchd runs outside the profile; launchd refuses one from a confined process.
            "launchd-closed",
            "symlink-closed",
            "relative-closed",
            "connect-closed",
            "socketlink-closed",
            "case-closed",
            "firmlink-closed",
            "firmlink2-closed",
            // What the agent keeps: its worktree and its own mesh socket.
            "worktree-open",
            "own-open",
        ] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(home.exists(), "the home was moved");
        let _ = std::fs::remove_dir_all(home);
    }

    /// What a confined shell can do to the home through `via`, a path the agent made point into it.
    fn through(sb: &crate::Sandbox, home: &std::path::Path, via: &std::path::Path) -> String {
        let (h, v) = (home.display(), via.display());
        let script = format!(
            "cat {h}/data/trusted-devices >/dev/null 2>&1 && echo read-OPEN || echo read-closed; \
             cat {v}/data/trusted-devices >/dev/null 2>&1 && echo via-read-OPEN || echo via-read-closed; \
             ls {v}/data >/dev/null 2>&1 && echo via-list-OPEN || echo via-list-closed; \
             echo x > {v}/publishers 2>/dev/null && echo via-write-OPEN || echo via-write-closed; \
             echo x > {h}/data/policy 2>/dev/null && echo policy-OPEN || echo policy-closed;"
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &super::profile(sb).unwrap(), "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn a_worktree_swapped_for_a_link_refuses_the_next_start() {
        // Second review of #477 (1), and the third's ask to refuse rather than start: the agent removes its worktree and leaves a
        // link in its place (to the node's home, into it, or anywhere else it would like written); the node starts it again with the
        // same worktree path.
        let home = attack_home("swap");
        let wt = home.join("worktrees/a");
        let elsewhere =
            std::path::PathBuf::from(format!("/tmp/agora-elsewhere-{}", std::process::id()));
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::remove_dir_all(&wt).unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![wt.clone(), "/tmp".into(), "/dev".into()],
            deny: vec![home.clone()],
            reopen: vec![wt.clone()],
            ..Default::default()
        };
        for target in [home.clone(), home.join("data"), elsewhere.clone()] {
            std::os::unix::fs::symlink(&target, &wt).unwrap();
            let e = super::profile(&sb).unwrap_err();
            assert_eq!(
                crate::sandbox_refusal(&e),
                Some(crate::SandboxRefusal::WorktreeNotFolder),
                "{target:?}"
            );
            assert!(super::wrap(&sb, "/bin/sh".as_ref(), &[], None).is_err());
            std::fs::remove_file(&wt).unwrap();
        }
        // Gone, or a file: refused too.
        assert!(super::profile(&sb).is_err());
        std::fs::write(&wt, "x").unwrap();
        assert!(super::profile(&sb).is_err());
        std::fs::remove_file(&wt).unwrap();
        // And were it a link only in the write list, the start is refused too (#545).
        std::os::unix::fs::symlink(home.join("data"), &wt).unwrap();
        let only_written = crate::Sandbox {
            reopen: vec![],
            ..sb.clone()
        };
        assert_eq!(
            crate::sandbox_refusal(&super::profile(&only_written).unwrap_err()),
            Some(crate::SandboxRefusal::WritableIsLink)
        );
        let _ = std::fs::remove_dir_all(home);
        let _ = std::fs::remove_dir_all(elsewhere);
    }

    #[test]
    fn the_nodes_own_files_for_the_agent_are_read_below_its_closed_home_and_nothing_beside_them() {
        // Measured on a Mac (2026-11-29): a confined agent could not read the shared servers' file or skills folder it was given, as
        // every read below the closed home was left out. What the node names for the agent is reopened read only; nothing else is.
        let home = std::path::PathBuf::from(format!("/tmp/agora-noderead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (servers, skills) = (
            home.join("data/shared-items/agents/a.json"),
            home.join("data/shared-items/skills/a"),
        );
        for d in [
            servers.parent().unwrap(),
            &skills.join("s1"),
            &home.join("worktrees/a"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(&servers, "servers-ok").unwrap();
        std::fs::write(skills.join("s1/SKILL.md"), "skill-ok").unwrap();
        std::fs::write(home.join("data/shared-items/agents/b.json"), "other").unwrap();
        std::fs::write(home.join("data/trusted-devices"), "web-1 key\n").unwrap();
        let sb = crate::Sandbox {
            read: vec![
                "/usr".into(),
                "/bin".into(),
                servers.clone(),
                skills.clone(),
            ],
            write: vec![home.join("worktrees/a"), "/dev".into()],
            deny: vec![home.clone()],
            reopen: vec![home.join("worktrees/a")],
            node_reads: vec![servers.clone(), skills.clone()],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let h = home.display();
        let script = format!(
            "cat {s} 2>/dev/null || echo servers-CLOSED; cat {k}/s1/SKILL.md 2>/dev/null || echo skill-CLOSED; \
             cat {h}/data/shared-items/agents/b.json >/dev/null 2>&1 && echo other-OPEN || echo other-closed; \
             cat {h}/data/trusted-devices >/dev/null 2>&1 && echo data-OPEN || echo data-closed; \
             ls {h}/data/shared-items/agents >/dev/null 2>&1 && echo list-OPEN || echo list-closed; \
             echo x > {s} 2>/dev/null && echo write-OPEN || echo write-closed",
            s = servers.display(),
            k = skills.display()
        );
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &script])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        for want in [
            "servers-ok",
            "skill-ok",
            "other-closed",
            "data-closed",
            "list-closed",
            "write-closed",
        ] {
            assert!(text.contains(want), "{want}: {text}\n{p}");
        }
        assert!(
            !text.contains("OPEN") && !text.contains("CLOSED"),
            "{text}\n{p}"
        );
        // A skills folder that is a link into the home (to its data) is left out, never followed, and the start goes on.
        let linked = home.join("data/shared-items/skills/b");
        std::os::unix::fs::symlink(home.join("data"), &linked).unwrap();
        let with_link = crate::Sandbox {
            read: [sb.read.clone(), vec![linked.clone()]].concat(),
            node_reads: vec![servers.clone(), linked.clone()],
            ..sb.clone()
        };
        let p = super::profile(&with_link).unwrap();
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args(["-p", &p, "/bin/sh", "-c", &format!(
                "cat {l}/trusted-devices >/dev/null 2>&1 && echo via-link-OPEN || echo via-link-closed; \
                 cat {h}/data/trusted-devices >/dev/null 2>&1 && echo data-OPEN || echo data-closed; cat {s}",
                l = linked.display(), s = servers.display())])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("via-link-closed")
                && text.contains("data-closed")
                && text.contains("servers-ok"),
            "{text}\n{p}"
        );
        assert!(!text.contains("OPEN"), "{text}\n{p}");
        // A node read spelled through a link the agent could have made (in a folder it may write, leading to the home) refuses the start
        // in `walk`, before `linked_below` is asked (win/agent-63's review): the safety rests on that, not on the order in `linked_below`.
        let writable =
            std::path::PathBuf::from(format!("/tmp/agora-noderead-w-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&writable);
        std::fs::create_dir_all(&writable).unwrap();
        std::os::unix::fs::symlink(&home, writable.join("h")).unwrap();
        let through = writable.join("h/data/shared-items/agents/a.json");
        let planted = crate::Sandbox {
            read: [sb.read.clone(), vec![through.clone()]].concat(),
            write: [sb.write.clone(), vec![writable.clone()]].concat(),
            node_reads: vec![through],
            ..sb.clone()
        };
        assert_eq!(
            crate::sandbox_refusal(&super::profile(&planted).unwrap_err()),
            Some(crate::SandboxRefusal::WritableIsLink)
        );
        let _ = std::fs::remove_dir_all(&writable);
        // Without `node_reads` the same `read` entries stay left out (#545), as before.
        let p = super::profile(&crate::Sandbox {
            node_reads: vec![],
            ..sb
        })
        .unwrap();
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args([
                "-p",
                &p,
                "/bin/sh",
                "-c",
                &format!(
                    "cat {} 2>/dev/null || echo servers-closed",
                    servers.display()
                ),
            ])
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("servers-closed"));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_folder_the_agent_may_write_made_a_link_to_the_home_does_not_open_it() {
        // Second review of #477 (2): an owner's write entry (`~/.claude`) the agent replaced with a link to the node's home, or to a
        // folder inside it.
        let home = attack_home("link");
        let claude = std::path::PathBuf::from(format!("/tmp/agora-claude-{}", std::process::id()));
        let data =
            std::path::PathBuf::from(format!("/tmp/agora-claudedata-{}", std::process::id()));
        let _ = std::fs::remove_file(&claude);
        let _ = std::fs::remove_file(&data);
        std::os::unix::fs::symlink(&home, &claude).unwrap();
        std::os::unix::fs::symlink(home.join("data"), &data).unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into(), data.clone()],
            write: vec![home.join("worktrees/a"), claude.clone(), "/dev".into()],
            deny: vec![home.clone()],
            reopen: vec![home.join("worktrees/a")],
            ..Default::default()
        };
        // The write entry made a link: refused (#545).
        assert_eq!(
            crate::sandbox_refusal(&super::profile(&sb).unwrap_err()),
            Some(crate::SandboxRefusal::WritableIsLink)
        );
        // A read entry that is a link outside every write entry is followed, and opens nothing of the home all the same.
        let sb = crate::Sandbox {
            write: vec![home.join("worktrees/a"), "/dev".into()],
            ..sb
        };
        let p = super::profile(&sb).unwrap();
        let mut text = through(&sb, &home, &claude);
        text.push_str(&through(&sb, &home, &home));
        let out = std::process::Command::new(super::SANDBOX_EXEC)
            .args([
                "-p",
                &p,
                "/bin/sh",
                "-c",
                &format!(
                    "cat {}/trusted-devices >/dev/null 2>&1 && echo data-OPEN || echo data-closed; \
                     echo x > {}/worktrees/a/f 2>/dev/null && echo worktree-open || echo worktree-CLOSED",
                    data.display(),
                    home.display()
                ),
            ])
            .output()
            .unwrap();
        text.push_str(&String::from_utf8_lossy(&out.stdout));
        assert!(
            !text.contains("OPEN") && !text.contains("CLOSED"),
            "{text}\n{p}"
        );
        assert!(text.contains("worktree-open"), "{text}");
        let _ = std::fs::remove_file(claude);
        let _ = std::fs::remove_file(data);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_link_the_agent_makes_where_it_may_write_refuses_its_next_start() {
        // #545: owner write entries were followed through links. The agent replaces one with a link (a file to `.zshrc`, a folder to
        // the user's home, a folder on the way to a read entry, the shared Git folder's `refs`), and was given where it points at its
        // next start. A scratch "user home" under /tmp stands in for `~`.
        let u = std::path::PathBuf::from(format!("/tmp/agora-545-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&u);
        for d in [".claude/a", "repo/.git/refs", "secret"] {
            std::fs::create_dir_all(u.join(d)).unwrap();
        }
        std::fs::write(u.join(".claude.json"), "{}").unwrap();
        std::fs::write(u.join(".zshrc"), "# rc\n").unwrap();
        std::fs::write(u.join(".claude/a/b.json"), "{}").unwrap();
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into(), u.join(".claude/a/b.json")],
            write: vec![
                u.join(".claude.json"),
                u.join(".claude"),
                u.join("repo/.git/refs"),
                "/tmp".into(),
                "/dev".into(),
            ],
            ..Default::default()
        };
        // Before: allowed, and `/tmp` (itself a link, in `/`) is fine.
        let p = super::profile(&sb).unwrap();
        let (h, run) = (u.display(), |p: &str, script: &str| {
            let out = std::process::Command::new(super::SANDBOX_EXEC)
                .args(["-p", p, "/bin/sh", "-c", script])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        });
        for (name, attack) in [
            (
                "file",
                format!("rm {h}/.claude.json && ln -s {h}/.zshrc {h}/.claude.json"),
            ),
            (
                "folder",
                format!("rm -rf {h}/.claude && ln -s {h} {h}/.claude"),
            ),
            (
                "on-the-way",
                format!("rm -rf {h}/.claude/a && ln -s {h}/secret {h}/.claude/a"),
            ),
            (
                "git-refs",
                format!("rm -rf {h}/repo/.git/refs && ln -s {h} {h}/repo/.git/refs"),
            ),
        ] {
            // The confined agent can make the link (the escape #545 describes)...
            let made = run(&p, &format!("{attack} && echo made"));
            assert!(made.contains("made"), "{name}: {made}");
            // ...and its next start is refused instead of given where it points.
            let e = super::profile(&sb).unwrap_err();
            assert_eq!(
                crate::sandbox_refusal(&e),
                Some(crate::SandboxRefusal::WritableIsLink),
                "{name}"
            );
            // Put back for the next case.
            let _ = std::fs::remove_dir_all(&u);
            for d in [".claude/a", "repo/.git/refs", "secret"] {
                std::fs::create_dir_all(u.join(d)).unwrap();
            }
            std::fs::write(u.join(".claude.json"), "{}").unwrap();
            std::fs::write(u.join(".zshrc"), "# rc\n").unwrap();
            std::fs::write(u.join(".claude/a/b.json"), "{}").unwrap();
            assert!(super::profile(&sb).is_ok(), "{name}: restored");
        }
        // An owner's own link outside what the agent may write (a dotfiles `.gitconfig`) is followed.
        std::os::unix::fs::symlink(u.join(".zshrc"), u.join(".gitconfig")).unwrap();
        let dotfiles = crate::Sandbox {
            read: vec![u.join(".gitconfig")],
            write: vec![u.join(".claude"), "/dev".into()],
            ..Default::default()
        };
        assert!(super::profile(&dotfiles).is_ok());
        // The same link where the agent may write (here all of `/tmp`) could be its own: refused.
        let mine = crate::Sandbox {
            write: vec!["/tmp".into()],
            ..dotfiles
        };
        assert!(super::profile(&mine).is_err());
        let _ = std::fs::remove_dir_all(&u);
    }

    #[test]
    fn a_link_swapped_in_while_the_profile_is_built_never_opens_what_it_points_to() {
        // Review of #555 (1): another agent with the same write entry flips it between a folder and a link to the user's home while
        // this one starts. Checking and resolving are one walk, so every profile either refuses or names the folder itself.
        let u = std::path::PathBuf::from(format!("/tmp/agora-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&u);
        std::fs::create_dir_all(u.join(".claude")).unwrap();
        let real = std::fs::canonicalize(&u).unwrap();
        let sb = crate::Sandbox {
            write: vec![u.join(".claude"), "/dev".into()],
            ..Default::default()
        };
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flipper = {
            let (u, stop) = (u.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut flips = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = std::fs::remove_dir(u.join(".claude"));
                    let _ = std::os::unix::fs::symlink(&u, u.join(".claude"));
                    let _ = std::fs::remove_file(u.join(".claude"));
                    let _ = std::fs::create_dir(u.join(".claude"));
                    flips += 1;
                }
                flips
            })
        };
        let home_rule = format!("(subpath \"{}\")", real.display());
        let (mut ok, mut refused) = (0, 0);
        for _ in 0..3000 {
            match super::profile(&sb) {
                Ok(p) => {
                    assert!(!p.contains(&home_rule), "{p}");
                    ok += 1;
                }
                Err(_) => refused += 1,
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let flips = flipper.join().unwrap();
        assert!(flips > 100, "the link was swapped {flips} times");
        eprintln!("race: {flips} swaps, {ok} profiles, {refused} refused");
        let _ = std::fs::remove_dir_all(&u);
    }

    #[test]
    fn another_spelling_of_a_place_the_agent_may_write_is_the_same_place() {
        // Review of #555 (2): the match was on spelling. Write entries spelled through the `/System/Volumes/Data` firmlink or in
        // other case, and a link the agent made below the real folder, are still the agent's; and every rule names the kernel's path
        // (a rule spelled through the firmlink matches nothing).
        let u = std::path::PathBuf::from(format!("/tmp/agora-spell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&u);
        std::fs::create_dir_all(u.join("w")).unwrap();
        std::fs::write(u.join(".zshrc"), "# rc\n").unwrap();
        let real = std::fs::canonicalize(&u).unwrap();
        let firm =
            std::path::Path::new("/System/Volumes/Data").join(real.strip_prefix("/").unwrap());
        let upper = std::path::PathBuf::from(real.display().to_string().to_uppercase());
        for spelled in [firm.join("w"), upper.join("W")] {
            let sb = crate::Sandbox {
                write: vec![spelled.clone(), "/dev".into()],
                deny: vec![firm.join("w/closed")],
                ..Default::default()
            };
            let p = super::profile(&sb).unwrap();
            assert!(
                p.contains(&format!("(subpath \"{}\")", real.join("w").display())),
                "{spelled:?}: {p}"
            );
            assert!(
                p.contains(&format!(
                    "(subpath \"{}\")",
                    real.join("w/closed").display()
                )),
                "{spelled:?}: {p}"
            );
            assert!(!p.contains("/System/Volumes/Data"), "{p}");
            // A link the agent made below it, read through an entry spelled the kernel's way: refused.
            std::os::unix::fs::symlink(u.join(".zshrc"), u.join("w/rc")).unwrap();
            let via = crate::Sandbox {
                read: vec![real.join("w/rc")],
                ..sb
            };
            assert_eq!(
                crate::sandbox_refusal(&super::profile(&via).unwrap_err()),
                Some(crate::SandboxRefusal::WritableIsLink),
                "{spelled:?}"
            );
            std::fs::remove_file(u.join("w/rc")).unwrap();
        }
        let _ = std::fs::remove_dir_all(&u);
    }

    #[test]
    fn a_file_it_may_write_that_has_another_name_refuses_the_start() {
        // #571: a hard link made outside confinement (measured: writing through it changed the other file). A file entry with a
        // second name is refused; the same file with one name starts, and so does a folder entry holding such a file (accepted risk).
        let u = std::path::PathBuf::from(format!("/tmp/agora-571-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&u);
        std::fs::create_dir_all(u.join("w")).unwrap();
        std::fs::write(u.join(".zshrc"), "# rc\n").unwrap();
        std::fs::write(u.join(".claude.json"), "{}").unwrap();
        let sb = crate::Sandbox {
            write: vec![u.join(".claude.json"), u.join("w"), "/dev".into()],
            ..Default::default()
        };
        assert!(super::profile(&sb).is_ok());
        std::fs::remove_file(u.join(".claude.json")).unwrap();
        std::fs::hard_link(u.join(".zshrc"), u.join(".claude.json")).unwrap();
        assert_eq!(
            crate::sandbox_refusal(&super::profile(&sb).unwrap_err()),
            Some(crate::SandboxRefusal::WritableHasLinks)
        );
        std::fs::remove_file(u.join(".claude.json")).unwrap();
        std::fs::write(u.join(".claude.json"), "{}").unwrap();
        // A save sibling it may write (`.claude.json.tmp`) that is already a second name of `.zshrc` (review of #592): refused,
        // and Seatbelt would have let the write through (measured with this file before the fix).
        std::fs::hard_link(u.join(".zshrc"), u.join(".claude.json.tmp")).unwrap();
        assert_eq!(
            crate::sandbox_refusal(&super::profile(&sb).unwrap_err()),
            Some(crate::SandboxRefusal::WritableHasLinks)
        );
        std::fs::remove_file(u.join(".claude.json.tmp")).unwrap();
        // A sibling with one name, and a link whose name only looks alike (`.claude.jsonx`), are fine.
        std::fs::write(u.join(".claude.json.lock"), "").unwrap();
        std::fs::hard_link(u.join(".zshrc"), u.join(".claude.jsonx")).unwrap();
        assert!(super::profile(&sb).is_ok());
        std::fs::hard_link(u.join(".zshrc"), u.join("w/rc")).unwrap();
        assert!(super::profile(&sb).is_ok(), "folders are not scanned");
        let _ = std::fs::remove_dir_all(&u);
    }

    #[test]
    fn a_protected_path_that_cannot_be_resolved_fails_the_profile() {
        // Second review of #477 (4): a relative node home made the rule silently disappear. Now the agent does not start.
        for deny in ["", "data", "./node.sock"] {
            let sb = crate::Sandbox {
                read: vec!["/usr".into()],
                write: vec![std::env::temp_dir()],
                deny: vec![deny.into()],
                ..Default::default()
            };
            let e = super::profile(&sb).unwrap_err();
            assert_eq!(
                crate::sandbox_refusal(&e),
                Some(crate::SandboxRefusal::ProtectedPathUnresolved),
                "{deny:?}"
            );
            assert!(
                super::wrap(&sb, "/bin/sh".as_ref(), &[], None).is_err(),
                "{deny:?}"
            );
        }
    }

    #[test]
    fn preferences_follow_the_file_rules_and_are_not_a_way_around_them() {
        // `defaults` goes through cfprefsd, which reads and writes `~/Library/Preferences` itself (F201).
        struct Domain(String);
        impl Drop for Domain {
            fn drop(&mut self) {
                let _ = std::process::Command::new("/usr/bin/defaults")
                    .args(["delete", &self.0])
                    .output();
                if let Some(home) = std::env::var_os("HOME") {
                    let plist = format!("Library/Preferences/{}.plist", self.0);
                    let _ = std::fs::remove_file(std::path::Path::new(&home).join(plist));
                }
            }
        }
        let domain = Domain(format!("dev.agora.test.prefs.{}", std::process::id()));
        let defaults = |sb: Option<&crate::Sandbox>, args: &[&str]| {
            let p = sb.map(|sb| super::profile(sb).unwrap());
            let mut cmd = std::process::Command::new(match &p {
                Some(_) => super::SANDBOX_EXEC,
                None => "/usr/bin/defaults",
            });
            if let Some(p) = &p {
                cmd.args(["-p", p, "/usr/bin/defaults"]);
            }
            let out = cmd.args(args).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        defaults(None, &["write", &domain.0, "token", "secret"]);
        let sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec!["/dev".into()],
            ..Default::default()
        };
        assert_eq!(defaults(Some(&sb), &["read", &domain.0, "token"]), "");
        defaults(Some(&sb), &["write", &domain.0, "token", "changed"]);
        assert_eq!(defaults(None, &["read", &domain.0, "token"]), "secret");
        // The global domain (language, locale) stays readable.
        assert_eq!(
            defaults(Some(&sb), &["read", "-g", "AppleLocale"]),
            defaults(None, &["read", "-g", "AppleLocale"])
        );
    }

    #[test]
    fn confined_sockets_name_the_allow_list_and_the_nodes_closed_folders_come_after() {
        // ADR-0083. Text only; the run below measures what Seatbelt does with it.
        let sb = crate::Sandbox {
            read: vec!["/usr".into()],
            write: vec![std::env::temp_dir()],
            sockets: vec![std::env::temp_dir().join("agora-sock-text")],
            deny: vec![std::env::temp_dir().join("agora-sock-text-home")],
            confine_sockets: true,
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        let general = p
            .find("(deny network-outbound (remote unix-socket (subpath \"/\")))")
            .unwrap_or(usize::MAX);
        assert!(
            general != usize::MAX,
            "every unix socket is refused first: {p}"
        );
        let resolver = p
            .find("/private/var/run/mDNSResponder")
            .unwrap_or(usize::MAX);
        // The node's closed folder: the last such deny, after the allow-list (a `quote`d filter, one form, never nested).
        let closed = p
            .rfind("(deny network-outbound (remote unix-socket (subpath \"")
            .unwrap_or(usize::MAX);
        assert!(
            general < resolver && resolver < closed && closed != usize::MAX,
            "{p}"
        );
        assert!(!p.contains("(subpath (subpath"), "{p}");
        assert!(!p.contains("(deny network*)"), "{p}");
    }

    /// Every profile shape this module can produce must PARSE: a profile `sandbox-exec` refuses (exit 65) means the agent never starts,
    /// which text assertions cannot see (the nested `subpath` of ADR-0083's first version passed them all).
    #[test]
    fn every_profile_shape_parses_in_sandbox_exec() {
        let base = std::path::PathBuf::from(format!("/tmp/agora-parse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        let tree = home.join("worktrees/w");
        let sock = home.join("mesh/agent.sock");
        let owner = base.join("owner.sock");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
        let mut ran = 0;
        for offline in [false, true] {
            for confine_sockets in [false, true] {
                for with_owner in [false, true] {
                    for node_folders in [false, true] {
                        let mut sb = crate::Sandbox {
                            read: vec!["/usr".into(), "/bin".into()],
                            write: vec![tree.clone(), "/tmp".into()],
                            offline,
                            confine_sockets,
                            sockets: vec![sock.clone()],
                            ..Default::default()
                        };
                        if with_owner {
                            sb.sockets.push(owner.clone());
                        }
                        if node_folders {
                            sb.deny = vec![home.clone()];
                            sb.reopen = vec![tree.clone()];
                        }
                        let p = super::profile(&sb).unwrap();
                        let out = std::process::Command::new(super::SANDBOX_EXEC)
                            .args(["-p", &p, "/usr/bin/true"])
                            .output()
                            .unwrap();
                        assert!(
                            out.status.success(),
                            "offline={offline} confine_sockets={confine_sockets} owner={with_owner} node_folders={node_folders}: \
                             {:?} {}\n{p}",
                            out.status,
                            String::from_utf8_lossy(&out.stderr)
                        );
                        ran += 1;
                    }
                }
            }
        }
        assert_eq!(ran, 16);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_confined_process_reaches_only_the_sockets_it_is_given() {
        use std::os::unix::net::UnixListener;
        let dir = std::path::PathBuf::from(format!("/tmp/agora-sk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["own", "other"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let own = UnixListener::bind(dir.join("own/mesh")).unwrap();
        let other = UnixListener::bind(dir.join("other/agent.1")).unwrap();
        let mut sb = crate::Sandbox {
            read: vec!["/usr".into(), "/bin".into()],
            write: vec![dir.join("own"), "/tmp".into(), "/dev".into()],
            sockets: vec![dir.join("own")],
            confine_sockets: true,
            ..Default::default()
        };
        let d = dir.display();
        let script = format!(
            "nc -U -w 1 {d}/own/mesh </dev/null 2>/dev/null && echo own-open || echo own-closed; \
             nc -U -w 1 {d}/other/agent.1 </dev/null 2>/dev/null && echo other-open || echo other-closed; \
             nc -z -G 2 127.0.0.1 1 2>/dev/null; echo tcp-not-blocked-by-sockets; \
             /usr/bin/dscacheutil -q host -a name localhost 2>/dev/null | grep -q 127.0.0.1 && echo resolver-open || echo resolver-closed;"
        );
        let run = |sb: &crate::Sandbox| {
            let p = super::profile(sb).unwrap();
            let out = std::process::Command::new(super::SANDBOX_EXEC)
                .args(["-p", &p, "/bin/sh", "-c", &script])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let text = run(&sb);
        for want in ["own-open", "other-closed", "resolver-open"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        // Negative control: the same profile without the restriction reaches the other socket.
        sb.confine_sockets = false;
        let text = run(&sb);
        assert!(text.contains("other-open"), "{text}");
        drop((own, other));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_profile_that_is_not_offline_says_nothing_about_the_network() {
        let sb = crate::Sandbox::new(vec!["/usr".into()], vec![std::env::temp_dir()]);
        assert!(!super::profile(&sb).unwrap().contains("network"));
    }

    #[test]
    fn a_listed_parent_of_a_private_folder_does_not_open_it() {
        let sb = crate::Sandbox {
            read: vec!["/var".into(), "/usr".into()],
            write: vec![],
            ..Default::default()
        };
        let p = super::profile(&sb).unwrap();
        // `/var` is `/private/var`, which holds `/private/var/folders`; it is left out, `/usr` stays.
        assert!(!p.contains("(subpath \"/private/var\")"), "{p}");
        assert!(
            p.contains("(allow file-read-data (subpath \"/usr\"))"),
            "{p}"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod end_with_parent_tests {
    use std::io::{BufRead, Read};
    use std::time::{Duration, Instant};

    fn gone_within(pid: u32, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while crate::process_exists(pid) {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    /// A child started with `end_with_parent` in a process group of its own ends, with what it started, when its parent is killed
    /// outright (it never ran its own clean-up), as a shared MCP server and `npx`'s child do when their launcher is.
    #[test]
    fn a_child_and_its_group_end_when_the_parent_is_killed() {
        let mut middle = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "macos::end_with_parent_tests::starts_a_bound_group_and_waits",
                "--ignored",
                "--nocapture",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(middle.stdout.take().unwrap()).lines();
        let mut pid_after = |prefix: &str| -> u32 {
            lines
                .by_ref()
                .map_while(Result::ok)
                .find_map(|l| {
                    crate::child_output::after_prefix(&l, prefix)
                        .and_then(|p| p.trim().parse().ok())
                })
                .expect("the middle process names its child and grandchild")
        };
        let child = pid_after("child ");
        let grandchild = pid_after("grandchild ");
        assert!(crate::process_exists(child) && crate::process_exists(grandchild));
        // SAFETY: a signal to the process this test started.
        unsafe {
            libc::kill(i32::try_from(middle.id()).unwrap(), libc::SIGKILL);
        }
        let _ = middle.wait();
        assert!(
            gone_within(child, Duration::from_secs(10)),
            "the bound child outlived its parent"
        );
        assert!(
            gone_within(grandchild, Duration::from_secs(10)),
            "the child's own child outlived the parent"
        );
    }

    /// Not a test: the middle process of the test above. It starts a bound shell in a group of its own that starts a `sleep`, says
    /// both ids and waits to be killed.
    #[test]
    #[ignore = "a helper process, started by a_child_and_its_group_end_when_the_parent_is_killed"]
    fn starts_a_bound_group_and_waits() {
        let (mut child, left) = bound_group();
        println!("child {}", child.id());
        println!("grandchild {left}");
        std::thread::sleep(Duration::from_secs(600));
        let _ = child.wait();
    }

    /// t-19521: a starter (`npx`) that died just before the process it was bound to: what it started in its group ends with that process
    /// all the same. A group beside it is left alone.
    #[test]
    fn what_an_ended_child_left_in_its_group_ends_with_the_parent() {
        let mut beside = std::process::Command::new("/bin/sleep");
        beside.arg("600");
        let mut beside = crate::own_process_group(&mut beside).spawn().unwrap();
        for late in [false, true] {
            let mut middle = std::process::Command::new(std::env::current_exe().unwrap());
            if late {
                middle.env("AGORA_TEST_CHILD_ENDS_LATE", "1");
            }
            let out = middle
            .args(["--exact", "--ignored", "--nocapture"])
            .arg("macos::end_with_parent_tests::starts_a_bound_group_whose_child_ends_and_ends_too")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            let left: u32 = said
                .lines()
                .find_map(|l| l.split("grandchild ").nth(1)?.trim().parse().ok())
                .expect("the middle process names the grandchild");
            let ended = gone_within(left, Duration::from_secs(5));
            let untouched = beside.try_wait().unwrap().is_none();
            if !ended {
                let _ = crate::terminate_process(left);
            }
            if !(ended && untouched) {
                let _ = beside.kill();
            }
            assert!(
                ended,
                "what the child left outlived the parent (late: {late})"
            );
            assert!(untouched, "another group was signalled (late: {late})");
        }
        beside.kill().unwrap();
        beside.wait().unwrap();
    }

    /// Not a test: the middle process of the test above.
    #[test]
    #[ignore = "a helper process, started by what_an_ended_child_left_in_its_group_ends_with_the_parent"]
    fn starts_a_bound_group_whose_child_ends_and_ends_too() {
        let (mut child, left) = bound_group();
        println!("grandchild {left}");
        // At once, which can be before the watcher stands, or with it in place.
        let late = std::env::var_os("AGORA_TEST_CHILD_ENDS_LATE").is_some();
        std::thread::sleep(Duration::from_millis(if late { 500 } else { 0 }));
        child.kill().unwrap();
        child.wait().unwrap();
        // The watcher hears of this end alone first.
        std::thread::sleep(Duration::from_millis(200));
    }

    /// A bound shell in a group of its own, and the `sleep` it started there.
    fn bound_group() -> (std::process::Child, u32) {
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "sleep 600 </dev/null >/dev/null 2>&1 & echo $!; wait"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        crate::own_process_group(&mut cmd);
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut first = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        (child, first.trim().parse().unwrap())
    }

    /// t-19521: while the parent lives on, what an ended child left is not the watcher's to end, and the watcher goes after its grace.
    #[test]
    fn what_an_ended_child_left_stays_while_the_parent_lives() {
        let (mut child, left) = bound_group();
        let group = child.id();
        child.kill().unwrap();
        child.wait().unwrap();
        let members = || {
            let mut pids = [0 as libc::pid_t; 8];
            // SAFETY: the buffer is a live array of the size said.
            let n = unsafe {
                libc::proc_listpgrppids(
                    group as libc::pid_t,
                    pids.as_mut_ptr().cast(),
                    std::mem::size_of_val(&pids) as libc::c_int,
                )
            };
            pids[..usize::try_from(n).unwrap_or(0).min(8)].to_vec()
        };
        let looked_on = members().len();
        let end = Instant::now() + Duration::from_secs(8);
        while members().len() > 1 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let after = members();
        let _ = crate::terminate_process(left);
        assert_eq!(looked_on, 2, "what was left, and the watcher");
        assert_eq!(after, [left as libc::pid_t], "the watcher went alone");
    }

    /// The watcher does not outlive a child that ends by itself: nothing is left in the child's group (the watcher is in it).
    #[test]
    fn the_watcher_ends_with_a_child_that_ends_by_itself() {
        let mut cmd = std::process::Command::new("/bin/sleep");
        cmd.arg("0.3");
        crate::own_process_group(&mut cmd);
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let group = i32::try_from(child.id()).unwrap();
        child.wait().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        // SAFETY: signal 0 only asks whether the group has a member.
        while unsafe { libc::killpg(group, 0) } == 0 {
            assert!(Instant::now() < end, "the watcher outlived its child");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The watcher keeps none of the child's descriptors: a child that closes its output while it runs gives its reader the end at
    /// once, not when the watcher ends.
    #[test]
    fn the_watcher_does_not_hold_the_childs_output_open() {
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "exec >&-; sleep 3"])
            .stdout(std::process::Stdio::piped());
        crate::end_with_parent(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let started = Instant::now();
        let mut out = Vec::new();
        child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the output stayed open for {:?}",
            started.elapsed()
        );
        child.wait().unwrap();
    }
}

/// ADR-0048 Amendment F: `Agora.app` in `/Applications`, then in `home`'s `Applications` (a bundle with its `Contents/MacOS` folder).
pub(crate) fn find_desktop_app(home: Option<PathBuf>) -> Option<PathBuf> {
    std::iter::once(PathBuf::from("/Applications"))
        .chain(home.map(|h| h.join("Applications")))
        .map(|d| d.join("Agora.app"))
        .find(|app| app.join("Contents/MacOS").is_dir())
}

/// t-4396: the version of the desktop app bundle at `app`, its `Contents/Info.plist`'s `CFBundleShortVersionString`, from the XML
/// plist the app is built with. A binary plist, a missing or odd value, or a file over 1 MiB gives nothing.
pub(crate) fn desktop_app_version(app: &Path) -> Option<String> {
    const KEY: &str = "<key>CFBundleShortVersionString</key>";
    let plist = app.join("Contents/Info.plist");
    if std::fs::metadata(&plist).ok()?.len() > 1 << 20 {
        return None;
    }
    let text = std::fs::read_to_string(plist).ok()?;
    let rest = text[text.find(KEY)? + KEY.len()..]
        .trim_start()
        .strip_prefix("<string>")?;
    let version = rest[..rest.find("</string>")?].trim();
    let plain = (1..=32).contains(&version.len())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    plain.then(|| version.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod desktop_app_version_tests {
    use super::desktop_app_version;
    use std::path::PathBuf;

    fn bundle(tag: &str, plist: Option<&[u8]>) -> PathBuf {
        let app = std::env::temp_dir()
            .join(format!(
                "agora-desktop-version-{tag}-{}",
                std::process::id()
            ))
            .join("Agora.app");
        let _ = std::fs::remove_dir_all(app.parent().unwrap());
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        if let Some(p) = plist {
            std::fs::write(app.join("Contents/Info.plist"), p).unwrap();
        }
        app
    }

    #[test]
    fn the_desktop_apps_version_comes_from_its_info_plist() {
        // As Tauri writes it (the installed 0.3.60 app's own layout).
        let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>CFBundleName</key>\n\t<string>Agora</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>0.3.60</string>\n\t<key>CFBundleVersion</key>\n\t<string>0.3.60</string>\n</dict>\n</plist>\n";
        // (tag, the plist's bytes or none, the version read)
        type Case<'a> = (&'a str, Option<&'a [u8]>, Option<&'a str>);
        let cases: [Case; 5] = [
            ("xml", Some(xml), Some("0.3.60")),
            ("none", None, None),
            ("binary", Some(b"bplist00\xd1\x01\x02"), None),
            (
                "odd",
                Some(b"<key>CFBundleShortVersionString</key><string>0.3.60; rm -rf</string>"),
                None,
            ),
            (
                "empty",
                Some(b"<key>CFBundleShortVersionString</key><string></string>"),
                None,
            ),
        ];
        for (tag, plist, want) in cases {
            let app = bundle(tag, plist);
            assert_eq!(desktop_app_version(&app).as_deref(), want, "{tag}");
            let _ = std::fs::remove_dir_all(app.parent().unwrap());
        }
    }
}

type AuditToken = [libc::natural_t; 8];
type SignalWithAuditToken = unsafe extern "C" fn(*mut AuditToken, libc::c_int) -> libc::c_int;

fn process_audit_token(pid: libc::pid_t) -> Option<AuditToken> {
    // From mach/task_info.h. libproc uses the same audit_token_t layout.
    const TASK_AUDIT_TOKEN: libc::task_flavor_t = 15;
    unsafe extern "C" {
        fn task_name_for_pid(
            caller: libc::mach_port_t,
            pid: libc::pid_t,
            task: *mut libc::mach_port_t,
        ) -> libc::kern_return_t;
        fn mach_port_deallocate(
            caller: libc::mach_port_t,
            name: libc::mach_port_t,
        ) -> libc::kern_return_t;
    }

    let mut name = 0;
    let mut token: AuditToken = [0; 8];
    let mut count = token.len() as libc::mach_msg_type_number_t;
    // SAFETY: the name lookup writes one port name. On success we own its send right and release it after
    // task_info, which receives a buffer sized for TASK_AUDIT_TOKEN and a valid in/out count.
    #[allow(deprecated)] // Avoid a new dependency for the current task's port.
    unsafe {
        let caller = libc::mach_task_self();
        if task_name_for_pid(caller, pid, &mut name) != libc::KERN_SUCCESS {
            return None;
        }
        let result = libc::task_info(
            name,
            TASK_AUDIT_TOKEN,
            token.as_mut_ptr().cast(),
            &mut count,
        );
        mach_port_deallocate(caller, name);
        (result == libc::KERN_SUCCESS && count as usize == token.len()).then_some(token)
    }
}

/// `proc_signal_with_audittoken`, resolved at runtime so an older system without the symbol can still load the binary.
fn signal_with_audit_token() -> Option<SignalWithAuditToken> {
    // SAFETY: the non-null symbol's type matches the libproc declaration.
    unsafe {
        let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"proc_signal_with_audittoken".as_ptr());
        (!symbol.is_null())
            .then(|| std::mem::transmute::<*mut libc::c_void, SignalWithAuditToken>(symbol))
    }
}

/// The operating system's side of [`kill_session_members`], so a test can stand in a process whose PID was reused.
struct MemberOps {
    session_of: fn(libc::pid_t) -> libc::pid_t,
    token_of: fn(libc::pid_t) -> Option<AuditToken>,
    /// `proc_signal_with_audittoken`, where the system has it.
    by_token: Option<SignalWithAuditToken>,
    start_of: fn(libc::pid_t) -> Option<u64>,
    /// The error of a signal that was refused; `None` when it went, or nobody was there.
    by_pid: fn(libc::pid_t) -> Option<libc::c_int>,
}

/// Sends `SIGKILL` to `pid` if it is in session `sid`. Where the system signals by audit token, the identity is
/// captured first, the session is checked again, and the signal then goes through the token only: a PID that was
/// reused after the capture has another identity, and the kernel refuses (`ESRCH`). Once a token was captured,
/// no signal by bare PID follows, whatever the token signal answered (t-12059). A bare-PID signal is left only
/// where there is no token to hold: the call is missing on an older system, or the process cannot be named. There
/// the start time is checked before and after the session, and a small race stays between the last check and the
/// signal (t-6236; the first PID came round after 98,446 process starts, measured 2026-12-18). A job that calls
/// `setsid` leaves the session and is not reached.
/// Returns the answer of a signal that was neither success nor `ESRCH` (the process was gone or is not the
/// one captured), so a token call that stops working is reported by the caller instead of masked: that is the cost
/// of never falling back to the PID.
fn kill_member(pid: libc::pid_t, sid: libc::pid_t, ops: &MemberOps) -> Option<libc::c_int> {
    if let Some(signal) = ops.by_token {
        if (ops.session_of)(pid) != sid {
            return None;
        }
        if let Some(mut token) = (ops.token_of)(pid) {
            if (ops.session_of)(pid) != sid {
                return None;
            }
            // SAFETY: the buffer holds the token returned by the kernel. If the PID now refers to a different
            // process, its identity cannot match this token.
            let answer = unsafe { signal(&mut token, libc::SIGKILL) };
            return (answer != 0 && answer != libc::ESRCH).then_some(answer);
        }
    }
    let before = (ops.start_of)(pid)?;
    if (ops.session_of)(pid) != sid {
        return None;
    }
    if (ops.start_of)(pid) == Some(before) {
        // On this fallback a PID can still be reused after the last read.
        return (ops.by_pid)(pid);
    }
    None
}

/// The one line a cleanup leaves when members' signals were refused: how many, and the distinct answers. No
/// process ids.
fn refused_line(answers: &[libc::c_int]) -> Option<String> {
    if answers.is_empty() {
        return None;
    }
    let mut distinct = answers.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    Some(format!(
        "agora-platform: {} session member(s) were not ended, the signal answered errno {:?}",
        answers.len(),
        distinct
    ))
}

/// How often a session's members are looked for at most ([`end_members`]), and the pause between two looks.
const SESSION_LOOKS: usize = 8;
const SESSION_PAUSE: std::time::Duration = std::time::Duration::from_millis(1);

/// F517801: signals the live members `look` finds, and looks again until it finds none: a member that starts a child after the look and
/// before its own signal leaves that child behind (3 or 4 of 30 ends, measured, with one that starts a child a millisecond). A few looks
/// at most, and none after one in which every signal was refused (a program that runs as another user, as `sudo` starts them): it
/// would be refused again. The answers of the last look's refused signals, and whether even that look found one no earlier look had
/// met: a member that lives shorter than a look and leaves its successor behind (t-19521: 3 of 20 ends at 0.2 ms, none at 1 ms). One that
/// was signalled and takes its time to go is no such member.
fn end_members(
    mut look: impl FnMut() -> Vec<libc::pid_t>,
    mut kill: impl FnMut(libc::pid_t) -> Option<libc::c_int>,
) -> (Vec<libc::c_int>, bool) {
    let (mut refused, mut met, mut new) = (Vec::new(), Vec::new(), false);
    for n in 0..SESSION_LOOKS {
        if n > 0 {
            std::thread::sleep(SESSION_PAUSE);
        }
        let members = look();
        if members.is_empty() {
            return (Vec::new(), false);
        }
        let found = members.len();
        new = members.iter().any(|pid| !met.contains(pid));
        met.extend_from_slice(&members);
        refused = members.into_iter().filter_map(&mut kill).collect();
        if refused.len() == found {
            return (refused, false);
        }
    }
    (refused, new)
}

/// F1805: send `SIGKILL` to the members of session `sid`. The caller collects the leader, afterwards, so the number stays the session's.
/// With audit-token signaling, the kernel checks the process identity again when delivering the signal.
/// If the OS cannot signal by audit token, check start times on either side of the session lookup.
pub(crate) fn kill_session_members(sid: libc::pid_t) {
    let signal_by_token = signal_with_audit_token();
    let ops = MemberOps {
        // SAFETY (all four): plain system calls on integers.
        session_of: |pid| unsafe { libc::getsid(pid) },
        token_of: process_audit_token,
        by_token: signal_by_token,
        start_of: |pid| start_time(pid as u32),
        by_pid: |pid| {
            (unsafe { libc::kill(pid, libc::SIGKILL) } != 0)
                .then(|| io::Error::last_os_error().raw_os_error())
                .flatten()
                .filter(|errno| *errno != libc::ESRCH)
        },
    };
    let mut pids = vec![0i32; 4096];
    let look = || {
        let count = loop {
            let bytes = (pids.len() * std::mem::size_of::<i32>()) as i32;
            // SAFETY: the buffer is valid for `bytes` bytes.
            let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
            if n <= 0 {
                return Vec::new();
            }
            // The call returns the number of pids; a result that fills the buffer may have been cut short.
            if (n as usize) < pids.len() {
                break n as usize;
            }
            pids = vec![0i32; pids.len() * 2];
        };
        pids[..count]
            .iter()
            .copied()
            // A member that ended and waits to be collected is nobody to signal.
            .filter(|pid| {
                *pid > 1
                    && *pid != sid
                    && (ops.session_of)(*pid) == sid
                    && (ops.start_of)(*pid).is_some()
            })
            .collect()
    };
    let (refused, more) = end_members(look, |pid| kill_member(pid, sid, &ops));
    if more {
        eprintln!("agora-platform: a session still had members after {SESSION_LOOKS} looks, one may be left");
    }
    if let Some(line) = refused_line(&refused) {
        eprintln!("{line}");
    }
}

/// The system side of [`kill_if_same_by_token`], so a test can stand in a process whose PID was reused.
struct SingleOps<'a> {
    token_of: &'a dyn Fn(libc::pid_t) -> Option<AuditToken>,
    by_token: Option<SignalWithAuditToken>,
}

/// t-12071: ends one process (never a group: a group cannot carry a token) by audit token, after `same` says it is
/// the recorded one. The token is captured first, so the identity check is about the process the token names or
/// about a later one that no longer matches; the signal then goes through the token, and the kernel refuses
/// (`ESRCH`) a PID given to another process after the capture. `None` where no token can be held (the call is
/// missing, or the process cannot be named): the caller keeps its check and its signal by number.
fn kill_single(
    pid: libc::pid_t,
    same: impl FnOnce() -> bool,
    ops: &SingleOps<'_>,
) -> Option<io::Result<bool>> {
    let signal = ops.by_token?;
    let mut token = (ops.token_of)(pid)?;
    if !same() {
        return Some(Ok(false));
    }
    // SAFETY: the buffer holds the token returned by the kernel; a PID that now names another process cannot match it.
    let answer = unsafe { signal(&mut token, libc::SIGKILL) };
    Some(match answer {
        0 => Ok(true),
        libc::ESRCH => Ok(false),
        errno => Err(io::Error::from_raw_os_error(errno)),
    })
}

/// t-12071, `kill_process_if_same` on macOS: a process that leads no group of its own (and is not in this process's group) is
/// ended through its audit token, captured before `still_running` checks the identity. `None` for a group leader, which is ended
/// by `killpg` after the identity check (a group cannot carry a token; a PID is not given out again while a group by that number
/// lives, so only a leader that ended with its whole group, its PID given to a new leader between the check and the signal, could be
/// hit: left as is), and where no token can be held: the caller keeps its check and its signal by number.
pub(crate) fn kill_process_if_same(
    pid: libc::pid_t,
    group: libc::pid_t,
    still_running: impl FnOnce() -> bool,
) -> Option<io::Result<bool>> {
    // SAFETY: getpgrp has no preconditions.
    let own = unsafe { libc::getpgrp() };
    if group == pid && group > 1 && group != own {
        return None;
    }
    kill_single(
        pid,
        still_running,
        &SingleOps {
            token_of: &process_audit_token,
            by_token: signal_with_audit_token(),
        },
    )
}

/// Remember only descendants observed below the running check. A name, time or
/// process group alone cannot establish that the check started a process.
pub(crate) struct CheckChildren {
    root: u32,
    started: Option<u64>,
    seen: std::collections::BTreeSet<(u32, u64)>,
    incomplete: bool,
}

impl CheckChildren {
    pub(crate) fn new(root: u32) -> Self {
        let (started, incomplete) = match running_record(root) {
            Ok(r) if r.parent == std::process::id() && r.started != 0 => (Some(r.started), false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, false),
            _ => (None, true),
        };
        Self {
            root,
            started,
            seen: Default::default(),
            incomplete,
        }
    }

    // A process exiting between readings is ordinary. Only a failed inspection
    // leaves us unsure whether work remains.
    fn same(pid: u32, birth: u64, incomplete: &mut bool) -> bool {
        match running_record(pid) {
            Ok(r) => r.started == birth,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(_) => {
                *incomplete = true;
                false
            }
        }
    }

    pub(crate) fn observe(&mut self) {
        let Some(started) = self.started else { return };
        self.seen
            .retain(|&(pid, birth)| Self::same(pid, birth, &mut self.incomplete));
        // An observed child may have outlived its parent and started a new family
        // since the previous observation. Walk it even if the root cannot reach it.
        let mut pending = Vec::with_capacity(self.seen.len() + 1);
        pending.extend(self.seen.iter().copied());
        pending.push((self.root, started));
        let mut visited = std::collections::BTreeSet::new();
        while let Some((parent, birth)) = pending.pop() {
            if !visited.insert((parent, birth)) || !Self::same(parent, birth, &mut self.incomplete)
            {
                continue;
            }
            let kids = match children(parent) {
                Ok(kids) => kids,
                Err(e) if e.raw_os_error() == Some(libc::ESRCH) => continue,
                Err(_) => {
                    self.incomplete = true;
                    continue;
                }
            };
            for pid in kids {
                if pid <= 1 || pid == self.root || pid == std::process::id() {
                    continue;
                }
                let child = match running_record(pid) {
                    Ok(r) => r,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => {
                        self.incomplete = true;
                        continue;
                    }
                };
                // The PPID and start time came from one kernel record. The process named
                // by that PPID must still be the same parent on the far side of the read.
                if child.parent != parent || !Self::same(parent, birth, &mut self.incomplete) {
                    continue;
                }
                if child.started == 0 {
                    self.incomplete = true;
                    continue;
                }
                if self.seen.len() >= 256 && !self.seen.contains(&(pid, child.started)) {
                    self.incomplete = true;
                    return;
                }
                self.seen.insert((pid, child.started));
                pending.push((pid, child.started));
            }
        }
    }

    pub(crate) fn end(mut self) {
        if self.seen.is_empty() && !self.incomplete {
            return;
        }
        let ops = SingleOps {
            token_of: &process_audit_token,
            by_token: signal_with_audit_token(),
        };
        for (pid, started) in self.seen {
            if !Self::same(pid, started, &mut self.incomplete) {
                continue;
            }
            // No fallback to a bare PID or a process group. The token must still name
            // the observed child when the kernel acts, even if its parent has gone.
            if !matches!(
                kill_single(
                    pid as libc::pid_t,
                    || start_time(pid) == Some(started),
                    &ops
                ),
                Some(Ok(true))
            ) && Self::same(pid, started, &mut self.incomplete)
            {
                self.incomplete = true;
            }
        }
        if self.incomplete {
            eprintln!("agora-platform: flow check descendant cleanup incomplete");
        }
    }
}

/// What `<sys/proc_info.h>` says of a socket descriptor (`struct socket_fdinfo`, 792 bytes: a 24-byte `proc_fileinfo`, then a 768-byte
/// `socket_info`), read as bytes at the offsets the header gives (checked against the system's header with `offsetof`; `libc` has no
/// binding for it). The Mac's header is stable across the releases this builds for, and a result that does not fit is skipped.
mod sockinfo {
    pub const SIZE: usize = 792;
    /// `PROC_PIDFDSOCKETINFO`.
    pub const FLAVOR: libc::c_int = 3;
    /// `psi.soi_so`: the kernel's socket, as an opaque number (`struct socket_info` begins with its `vinfo_stat`, 136 bytes). It stays
    /// the same while the socket lives; the kernel may give a later socket the same one once this one is gone.
    pub const SO: usize = 24 + 136;
    /// `psi.soi_kind` and its values `SOCKINFO_IN` and `SOCKINFO_TCP`.
    pub const KIND: usize = 24 + 232;
    pub const SOCKINFO_TCP: i32 = 2;
    /// `psi.soi_proto.pri_tcp` (`struct tcp_sockinfo`) begins here; its `tcpsi_ini` (`struct in_sockinfo`) is its first member.
    const TCP: usize = 24 + 240;
    pub const LPORT: usize = TCP + 4;
    pub const VFLAG: usize = TCP + 24;
    pub const LADDR: usize = TCP + 48;
    pub const STATE: usize = TCP + 80;
    /// `TSI_S_LISTEN`.
    pub const TSI_S_LISTEN: i32 = 1;
    /// `INI_IPV4` and `INI_IPV6`.
    pub const INI_IPV4: u8 = 1;
    pub const INI_IPV6: u8 = 2;
}

/// See [`crate::ListenerScan`]: the TCP sockets in the `LISTEN` state that each of `pids` holds, as (pid, local address, the socket's
/// `soi_so`, 0 when the system gave none). One
/// `proc_pidinfo(PROC_PIDLISTFDS)` per process and one `proc_pidfdinfo(PROC_PIDFDSOCKETINFO)` per socket descriptor; a process that has
/// ended or cannot be read (not the caller's) adds nothing. The wildcard address is reported as it is (`0.0.0.0`, `::`).
pub(crate) fn listening(pids: &[u32]) -> Vec<(u32, std::net::SocketAddr, u64)> {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    let mut out = Vec::new();
    for &pid in pids {
        let Ok(p) = libc::c_int::try_from(pid) else {
            continue;
        };
        // SAFETY: a null buffer asks only for the size of the list.
        let need =
            unsafe { libc::proc_pidinfo(p, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        let entry = std::mem::size_of::<libc::proc_fdinfo>();
        if need <= 0 {
            continue;
        }
        // Room for a few more descriptors than counted: the list can grow between the two calls (the second reports what fit).
        // SAFETY: an all-zero `proc_fdinfo` (two integers) is a valid value.
        let mut fds: Vec<libc::proc_fdinfo> =
            vec![unsafe { std::mem::zeroed() }; need as usize / entry + 16];
        // SAFETY: the buffer is `fds.len() * entry` bytes of `proc_fdinfo`, which the call fills up to the size it is given.
        let got = unsafe {
            libc::proc_pidinfo(
                p,
                libc::PROC_PIDLISTFDS,
                0,
                fds.as_mut_ptr().cast(),
                (fds.len() * entry) as libc::c_int,
            )
        };
        if got <= 0 {
            continue;
        }
        for fd in &fds[..got as usize / entry] {
            if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                continue;
            }
            let mut buf = [0u8; sockinfo::SIZE];
            // SAFETY: the buffer is `socket_fdinfo`'s size, which the call fills up to the size it is given.
            let n = unsafe {
                libc::proc_pidfdinfo(
                    p,
                    fd.proc_fd,
                    sockinfo::FLAVOR,
                    buf.as_mut_ptr().cast(),
                    buf.len() as libc::c_int,
                )
            };
            if n as usize != buf.len() {
                continue;
            }
            let word =
                |at: usize| i32::from_ne_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
            if word(sockinfo::KIND) != sockinfo::SOCKINFO_TCP
                || word(sockinfo::STATE) != sockinfo::TSI_S_LISTEN
            {
                continue;
            }
            // The port is kept in network order in the low 16 bits of an int.
            let port = u16::from_be((word(sockinfo::LPORT) & 0xffff) as u16);
            let raw = &buf[sockinfo::LADDR..sockinfo::LADDR + 16];
            let ip = match buf[sockinfo::VFLAG] {
                v if v & sockinfo::INI_IPV6 != 0 => {
                    let mut o = [0u8; 16];
                    o.copy_from_slice(raw);
                    IpAddr::V6(Ipv6Addr::from(o))
                }
                v if v & sockinfo::INI_IPV4 != 0 => {
                    IpAddr::V4(Ipv4Addr::new(raw[12], raw[13], raw[14], raw[15]))
                }
                _ => continue,
            };
            let mut so = [0u8; 8];
            so.copy_from_slice(&buf[sockinfo::SO..sockinfo::SO + 8]);
            out.push((pid, SocketAddr::new(ip, port), u64::from_ne_bytes(so)));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod listening_ports_tests {
    use std::net::{SocketAddr, TcpListener};

    /// A listener of this process (v4 loopback, v4 wildcard, v6 loopback) is found with its own port and address; a connected socket and
    /// a process that is not there are not.
    #[test]
    fn a_process_listening_ports_are_read_from_its_descriptors() {
        let me = std::process::id();
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let b = TcpListener::bind("0.0.0.0:0").unwrap();
        let c = TcpListener::bind("[::1]:0").ok();
        let _conn = std::net::TcpStream::connect(a.local_addr().unwrap()).unwrap();
        let all = super::listening(&[me]);
        let found: Vec<SocketAddr> = all.iter().map(|(_, s, _)| *s).collect();
        // Each listening socket is its own kernel socket.
        let mut sockets: Vec<u64> = all.iter().map(|(_, _, so)| *so).collect();
        sockets.sort_unstable();
        sockets.dedup();
        assert_eq!(sockets.len(), all.len(), "{all:?}");
        assert!(sockets.iter().all(|&so| so != 0), "{all:?}");
        assert!(found.contains(&a.local_addr().unwrap()), "{found:?}");
        assert!(
            found
                .iter()
                .any(|s| s.port() == b.local_addr().unwrap().port() && s.ip().is_unspecified()),
            "{found:?}"
        );
        if let Some(c) = &c {
            assert!(found.contains(&c.local_addr().unwrap()), "{found:?}");
        }
        // The connected end's port is not a listener.
        assert!(
            !found
                .iter()
                .any(|s| s.port() == _conn.local_addr().unwrap().port()),
            "{found:?}"
        );
        assert!(super::listening(&[u32::MAX - 1]).is_empty());
        assert!(super::listening(&[]).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod table_tests {
    use std::time::Instant;

    fn spawn_trees(n: usize, kids: usize) -> Vec<std::process::Child> {
        let script = format!("{}wait", "sleep 600 & ".repeat(kids));
        (0..n)
            .map(|_| {
                std::process::Command::new("sh")
                    .args(["-c", &script])
                    .spawn()
                    .unwrap()
            })
            .collect()
    }

    fn end(mut trees: Vec<std::process::Child>, roots: &[u32]) {
        for r in roots {
            for c in super::children(*r).unwrap_or_default() {
                // SAFETY: ends a `sleep` this test started.
                unsafe { libc::kill(c as i32, libc::SIGKILL) };
            }
        }
        for t in &mut trees {
            let _ = t.kill();
            let _ = t.wait();
        }
    }

    /// The one-pass table finds the same tree as asking each process for its children (equal to the old answer by design, so there is no red
    /// control against the old walk), and a tree holds none of another's.
    #[test]
    fn the_table_walks_the_same_tree_as_the_child_lists() {
        let trees = spawn_trees(2, 3);
        let roots: Vec<u32> = trees.iter().map(|t| t.id()).collect();
        let mut tries = 0;
        while roots.iter().any(|r| super::children(*r).unwrap().len() < 3) && tries < 100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            tries += 1;
        }
        let table = super::table().unwrap();
        for r in &roots {
            assert_eq!(table.children(*r).unwrap(), super::children(*r).unwrap());
            assert_eq!(table.children(*r).unwrap().len(), 3);
        }
        let first = crate::ProcessTable::read().unwrap().tree(roots[0]).unwrap();
        assert_eq!(first.len(), 4);
        assert!(first
            .iter()
            .all(|p| p.pid == roots[0] || p.ppid == roots[0]));
        end(trees, &roots);
    }

    /// ADR-0197 section 6 (t-11530): what a round of trees costs, the table against a child list per member. Run by hand:
    /// `cargo test --release -p agora-platform --lib -- --ignored --nocapture the_table_costs`.
    #[test]
    #[ignore = "a measurement: run by hand in a release build"]
    fn the_table_costs() {
        let trees = spawn_trees(50, 20);
        std::thread::sleep(std::time::Duration::from_secs(3));
        let roots: Vec<u32> = trees.iter().map(|t| t.id()).collect();
        let rounds = 50u32;
        let all: usize = roots
            .iter()
            .map(|r| super::children(*r).unwrap().len() + 1)
            .sum();
        let time = |what: &str, f: &mut dyn FnMut()| {
            f();
            let t = Instant::now();
            for _ in 0..rounds {
                f();
            }
            println!(
                "{what}: {:.0} µs per round of {} trees, {all} processes",
                (t.elapsed() / rounds).as_secs_f64() * 1e6,
                roots.len()
            );
        };
        time(
            "one table, every tree from it (process_tree walk)",
            &mut || {
                let table = crate::ProcessTable::read().unwrap();
                for r in &roots {
                    std::hint::black_box(table.tree(*r).unwrap());
                }
            },
        );
        time("a child list per member (the old walk)", &mut || {
            for r in &roots {
                for c in super::children(*r).unwrap() {
                    std::hint::black_box(super::children(c).ok());
                }
                std::hint::black_box(super::children(*r).ok());
            }
        });
        end(trees, &roots);
    }
}

// ADR-0197 (a job, t-11275 b1): the Darwin I/O policy calls. `libc` has no binding for them; the numbers are `<sys/resource.h>`'s.
extern "C" {
    fn setiopolicy_np(iotype: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
    #[cfg(test)]
    fn getiopolicy_np(iotype: libc::c_int, scope: libc::c_int) -> libc::c_int;
}
extern "C" {
    fn proc_pid_rusage(
        pid: libc::c_int,
        flavor: libc::c_int,
        buffer: *mut libc::c_void,
    ) -> libc::c_int;
}
const IOPOL_TYPE_DISK: libc::c_int = 0;
const IOPOL_SCOPE_PROCESS: libc::c_int = 0;
const IOPOL_THROTTLE: libc::c_int = 3;

/// A job's priority (`PipedStart::background`): CPU nice 19 and the throttled disk I/O policy, which the program and all it starts
/// inherit (fork keeps both; measured in `a_job_and_what_it_starts_keep_the_lowest_priority`). The I/O policy's failure is tolerated
/// as on Linux: the nice value is what is promised, and [`io_throttled`] reads the policy back.
///
/// # Safety
/// Only in a process about to `exec`: `setpriority` and `setiopolicy_np` are system calls on integers and touch no memory.
pub(crate) unsafe fn lower_priority() -> io::Result<()> {
    // SAFETY: the caller's contract; who 0 is this process.
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the caller's contract; three integers.
    let _ = unsafe { setiopolicy_np(IOPOL_TYPE_DISK, IOPOL_SCOPE_PROCESS, IOPOL_THROTTLE) };
    Ok(())
}

/// ADR-0197: the memory footprint of process `pid`, as the system's own accounting and Activity Monitor read it (`ri_phys_footprint`):
/// it counts pages the system compressed or swapped, which a resident size drops under memory pressure.
pub(crate) fn footprint(pid: u32) -> io::Result<u64> {
    rusage(pid).map(|info| info.ri_phys_footprint)
}

/// The CPU time in microseconds of process `pid` and of every process below it that ended and was collected, as the system adds them up
/// (`ri_child_*`: a parent takes over what its child used and had taken over itself). One that ended and is not collected yet still
/// answers.
pub(crate) fn cpu_with_ended_usec(pid: u32) -> io::Result<u64> {
    let info = rusage(pid)?;
    let ticks = [
        info.ri_user_time,
        info.ri_system_time,
        info.ri_child_user_time,
        info.ri_child_system_time,
    ]
    .iter()
    .fold(0u64, |sum, n| sum.saturating_add(*n));
    // Mach time units, not nanoseconds, on Apple silicon.
    let (numer, denom) = timebase();
    let ns = u128::from(ticks) * u128::from(numer) / u128::from(denom.max(1));
    Ok(u64::try_from(ns / 1000).unwrap_or(u64::MAX))
}

pub(crate) fn rusage(pid: u32) -> io::Result<libc::rusage_info_v2> {
    // SAFETY: an all-zero rusage_info_v2 is a valid buffer for the kernel to fill.
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is a live rusage_info_v2, which is what flavor 2 fills.
    let r = unsafe {
        proc_pid_rusage(
            pid as i32,
            libc::RUSAGE_INFO_V2,
            (&mut info as *mut libc::rusage_info_v2).cast(),
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

/// Whether this process's disk I/O policy is the throttled one (macOS can read only its own).
#[cfg(test)]
pub(crate) fn own_io_throttled() -> bool {
    // SAFETY: two integers in, one out.
    unsafe { getiopolicy_np(IOPOL_TYPE_DISK, IOPOL_SCOPE_PROCESS) == IOPOL_THROTTLE }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod job_priority_tests {
    use super::*;

    #[test]
    fn a_process_has_a_footprint_and_a_gone_one_has_none() {
        let own = footprint(std::process::id()).expect("own footprint");
        assert!(own > 1 << 20, "{own}");
        assert!(footprint(u32::MAX - 1).is_err());
    }

    /// A job's priority is set in the child between fork and exec: here a fork of the test process, which reads both back from inside
    /// and says so by its exit code, so this process's own priority is never touched. What the child's own child sees is the
    /// integration test's (`job_background_macos`).
    #[test]
    fn the_lowest_priority_is_set_and_read_back_in_the_child() {
        // SAFETY: a read of this process's own nice value.
        let before = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        // SAFETY: the child calls only async-signal-safe functions (the priority calls, getpriority, `_exit`) before it ends.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0);
        if pid == 0 {
            // SAFETY: as above.
            let code = unsafe {
                let set = lower_priority().is_ok();
                // `getpriority` returns the value itself; -1 is also a value, and not one a nice of 19 can be.
                let nice = libc::getpriority(libc::PRIO_PROCESS, 0);
                if set && nice == 19 && own_io_throttled() {
                    0
                } else {
                    1
                }
            };
            // SAFETY: ends the child at once, running no handler of the test harness.
            unsafe { libc::_exit(code) };
        }
        let mut status = 0;
        // SAFETY: waits for the child just made.
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "status {status}"
        );
        // This process kept its own.
        // SAFETY: a read of this process's own nice value.
        assert_eq!(unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) }, before);
        assert!(!own_io_throttled());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod member_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static PID_SIGNALS: RefCell<Vec<libc::pid_t>> = const { RefCell::new(Vec::new()) };
        static TOKEN_SIGNALS: Cell<u32> = const { Cell::new(0) };
        static TOKEN_ANSWER: Cell<libc::c_int> = const { Cell::new(0) };
    }

    unsafe extern "C" fn by_token(_: *mut AuditToken, signal: libc::c_int) -> libc::c_int {
        assert_eq!(signal, libc::SIGKILL);
        TOKEN_SIGNALS.with(|n| n.set(n.get() + 1));
        TOKEN_ANSWER.with(Cell::get)
    }

    fn run(
        sid: libc::pid_t,
        have_call: bool,
        have_token: bool,
        answer: libc::c_int,
    ) -> (u32, Vec<libc::pid_t>, Option<libc::c_int>) {
        PID_SIGNALS.with(|v| v.borrow_mut().clear());
        TOKEN_SIGNALS.with(|n| n.set(0));
        TOKEN_ANSWER.with(|a| a.set(answer));
        let ops = MemberOps {
            session_of: |_| 700,
            token_of: |_| Some([0; 8]),
            by_token: None,
            start_of: |_| Some(5),
            by_pid: |pid| {
                PID_SIGNALS.with(|v| v.borrow_mut().push(pid));
                Some(TOKEN_ANSWER.with(Cell::get)).filter(|answer| *answer != 0)
            },
        };
        let ops = MemberOps {
            by_token: have_call.then_some(by_token as SignalWithAuditToken),
            token_of: if have_token { ops.token_of } else { |_| None },
            ..ops
        };
        let refused = kill_member(4242, sid, &ops);
        (
            TOKEN_SIGNALS.with(Cell::get),
            PID_SIGNALS.with(|v| v.borrow().clone()),
            refused,
        )
    }

    /// t-12059: with a token in hand, whatever the signal by token answers, the PID is never signalled by number.
    #[test]
    fn a_captured_token_is_never_followed_by_a_signal_by_pid() {
        for answer in [0, libc::ESRCH, libc::EPERM, libc::EINVAL] {
            let (by_token, by_pid, refused) = run(700, true, true, answer);
            assert_eq!(by_token, 1, "answer {answer}: one signal by token");
            assert!(by_pid.is_empty(), "answer {answer}: no signal by PID");
            // Success and a process that is gone are not refusals; any other answer is handed back to be counted.
            let want = (answer != 0 && answer != libc::ESRCH).then_some(answer);
            assert_eq!(refused, want, "answer {answer}");
        }
    }

    #[test]
    fn a_process_outside_the_session_is_not_signalled() {
        for (call, token) in [(true, true), (true, false), (false, false)] {
            let (by_token, by_pid, refused) = run(701, call, token, 0);
            assert_eq!((by_token, refused), (0, None));
            assert!(by_pid.is_empty(), "call {call} token {token}");
        }
    }

    /// Where there is no token to hold (an older system, or a process that cannot be named) the start-time walk stays.
    #[test]
    fn without_a_token_the_start_time_walk_signals_a_member() {
        assert_eq!(run(700, false, false, 0), (0, vec![4242], None));
        assert_eq!(run(700, true, false, 0), (0, vec![4242], None));
        // A refusal by number is handed back too.
        assert_eq!(
            run(700, true, false, libc::EPERM),
            (0, vec![4242], Some(libc::EPERM))
        );
    }

    #[test]
    fn refused_signals_make_one_line_with_a_count_and_the_answers() {
        assert_eq!(refused_line(&[]), None);
        let line = refused_line(&[libc::EINVAL, libc::EPERM, libc::EINVAL]).unwrap();
        assert!(line.contains("3 session member(s)"), "{line}");
        assert!(
            line.contains(&format!("[{}, {}]", libc::EPERM, libc::EINVAL)),
            "{line}"
        );
    }

    /// Kills and reaps the scratch process however the test ends.
    struct Scratch(std::process::Child);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn check_children_a_reaped_root_does_not_make_the_final_reading_incomplete() {
        let mut root = Scratch(
            std::process::Command::new("/bin/sleep")
                .arg("15")
                .spawn()
                .unwrap(),
        );
        let mut tracked = CheckChildren::new(root.0.id());
        assert!(tracked.started.is_some());
        root.0.kill().unwrap();
        root.0.wait().unwrap();
        tracked.observe();
        assert!(!tracked.incomplete);
    }

    #[test]
    fn check_children_leave_a_reused_pid_and_an_unrelated_process_alone() {
        let sleep = || {
            Scratch(
                std::process::Command::new("/bin/sleep")
                    .arg("15")
                    .spawn()
                    .unwrap(),
            )
        };
        let mut root = sleep();
        let mut other = sleep();
        let mut tracked = CheckChildren::new(root.0.id());
        tracked.observe();
        assert!(tracked.seen.is_empty());
        let pid = other.0.id();
        let started = start_time(pid).unwrap();
        tracked.seen.insert((pid, started.wrapping_add(1)));
        tracked.end();
        assert!(other.0.try_wait().unwrap().is_none());
        assert!(root.0.try_wait().unwrap().is_none());
    }

    /// The kernel side, on a scratch process: a token whose process generation no longer matches (a reused PID) is
    /// refused and the process is untouched; the unchanged token ends it.
    #[test]
    fn the_kernel_refuses_a_token_of_another_generation() {
        let call = signal_with_audit_token();
        let Some(call) = call else {
            eprintln!("skipped: this system has no proc_signal_with_audittoken");
            return;
        };
        let mut scratch = Scratch(
            std::process::Command::new("/bin/sleep")
                .arg("60")
                .spawn()
                .unwrap(),
        );
        let child = &mut scratch.0;
        let pid = child.id() as libc::pid_t;
        let token = process_audit_token(pid).expect("a token for a child of ours");
        let mut other = token;
        // audit_token_t.val[7] is the process's pid version, which changes when its PID is given to another process.
        other[7] = other[7].wrapping_add(1);
        // SAFETY: both buffers hold tokens in the kernel's layout.
        let refused = unsafe { call(&mut other, libc::SIGKILL) };
        assert_eq!(refused, libc::ESRCH, "another generation is refused");
        assert!(
            child.try_wait().unwrap().is_none(),
            "the process is untouched"
        );
        let mut same = token;
        // SAFETY: as above.
        assert_eq!(unsafe { call(&mut same, libc::SIGKILL) }, 0);
        let status = child.wait().unwrap();
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGKILL)
        );
    }

    thread_local! {
        static ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    unsafe extern "C" fn ordered(_: *mut AuditToken, _: libc::c_int) -> libc::c_int {
        ORDER.with(|o| o.borrow_mut().push("signal"));
        TOKEN_ANSWER.with(Cell::get)
    }

    fn single(same: bool, answer: libc::c_int) -> (Option<String>, Vec<&'static str>) {
        ORDER.with(|o| o.borrow_mut().clear());
        TOKEN_ANSWER.with(|a| a.set(answer));
        let token_of = |_: libc::pid_t| {
            ORDER.with(|o| o.borrow_mut().push("token"));
            Some([0; 8])
        };
        let r = kill_single(
            4242,
            || {
                ORDER.with(|o| o.borrow_mut().push("check"));
                same
            },
            &SingleOps {
                token_of: &token_of,
                by_token: Some(ordered as SignalWithAuditToken),
            },
        );
        (
            r.map(|r| format!("{r:?}")),
            ORDER.with(|o| o.borrow().clone()),
        )
    }

    /// t-12071: the token is held before the identity is checked, and a process that is not the recorded one is not signalled.
    #[test]
    fn the_token_is_captured_before_the_identity_is_checked() {
        assert_eq!(
            single(true, 0),
            (Some("Ok(true)".into()), vec!["token", "check", "signal"])
        );
        assert_eq!(
            single(false, 0),
            (Some("Ok(false)".into()), vec!["token", "check"])
        );
    }

    #[test]
    fn a_process_that_is_gone_is_not_an_error_and_a_refusal_is() {
        assert_eq!(single(true, libc::ESRCH).0.as_deref(), Some("Ok(false)"));
        let refused = single(true, libc::EPERM).0.unwrap();
        assert!(refused.starts_with("Err("), "{refused}");
    }

    #[test]
    fn no_token_means_the_caller_keeps_its_own_signal() {
        let none = |_: libc::pid_t| None;
        let r = kill_single(
            4242,
            || panic!("the identity is the caller's when no token is held"),
            &SingleOps {
                token_of: &none,
                by_token: Some(ordered as SignalWithAuditToken),
            },
        );
        assert!(r.is_none());
        let r = kill_single(
            4242,
            || true,
            &SingleOps {
                token_of: &|_| Some([0; 8]),
                by_token: None,
            },
        );
        assert!(r.is_none());
    }

    /// The real kernel on a scratch process: another recorded identity leaves it alone, the recorded one ends it.
    #[test]
    fn a_scratch_process_ends_only_as_the_recorded_one() {
        let mut scratch = Scratch(
            std::process::Command::new("/bin/sleep")
                .arg("60")
                .spawn()
                .unwrap(),
        );
        let pid = scratch.0.id() as libc::pid_t;
        let Some(r) = kill_process_if_same(pid, 0, || false) else {
            eprintln!("skipped: this system has no proc_signal_with_audittoken");
            return;
        };
        assert!(!r.unwrap(), "not the recorded one");
        assert!(scratch.0.try_wait().unwrap().is_none(), "untouched");
        assert!(kill_process_if_same(pid, 0, || true).unwrap().unwrap());
        let status = scratch.0.wait().unwrap();
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&status),
            Some(libc::SIGKILL)
        );
    }

    /// F517800: a setuid program the person started is theirs to end, though `proc_pidinfo` refuses to describe it: it is in the tree, it
    /// has a name, a parent and an identity, and a session's cleanup and an end by identity reach it.
    #[test]
    fn a_setuid_program_of_the_person_is_not_taken_for_gone() {
        use std::os::unix::process::CommandExt;
        let top = || {
            let mut cmd = std::process::Command::new("/usr/bin/top");
            cmd.args(["-l", "0", "-s", "5"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null());
            Scratch(cmd.process_group(0).spawn().unwrap())
        };
        // The refusal this is about, once the program runs (before its `exec` the child is still an ordinary process).
        let refused = |pid: u32| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            // SAFETY: a buffer of the size passed.
            while unsafe {
                let mut info: libc::proc_bsdinfo = std::mem::zeroed();
                let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
                libc::proc_pidinfo(
                    pid as i32,
                    libc::PROC_PIDTBSDINFO,
                    0,
                    (&mut info as *mut libc::proc_bsdinfo).cast(),
                    size,
                )
            } > 0
            {
                assert!(
                    std::time::Instant::now() < until,
                    "the system describes it: pick another program for this test"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let mut one = top();
        let pid = one.0.id();
        refused(pid);
        let me = std::process::id();
        assert!(crate::process_tree(me)
            .unwrap()
            .iter()
            .any(|p| p.pid == pid && p.ppid == me && p.name == "top"));
        assert!(crate::descends_from(pid, me, 1));
        let id = identity(pid).unwrap();
        assert_eq!((id.group, id.name.as_str()), (pid, "top"));
        assert_eq!(start_time(pid), Some(id.started));
        // Another start time under the same pid is another process: untouched.
        let other = crate::ProcessIdentity {
            started: id.started + 1,
            ..id.clone()
        };
        assert!(!crate::kill_process_if_same(&other).unwrap());
        assert!(one.0.try_wait().unwrap().is_none());
        assert!(crate::kill_process_if_same(&id).unwrap());
        let ended =
            |c: &mut Scratch| std::os::unix::process::ExitStatusExt::signal(&c.0.wait().unwrap());
        assert_eq!(ended(&mut one), Some(libc::SIGKILL));
        assert_eq!(start_time(pid), None, "gone is still gone");

        // In a session of its own, beside its leader.
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "/usr/bin/top -l 0 -s 5 >/dev/null & echo $!; wait"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped());
        // SAFETY: between fork and exec; `setsid` is a plain, async-signal-safe system call.
        unsafe {
            cmd.pre_exec(|| crate::unix::cvt(libc::setsid()).map(drop));
        }
        let mut shell = Scratch(cmd.spawn().unwrap());
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(shell.0.stdout.take().unwrap()),
            &mut line,
        )
        .unwrap();
        let member: u32 = line.trim().parse().unwrap();
        refused(member);
        let id = identity(member).unwrap();
        kill_session_members(shell.0.id() as libc::pid_t);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while crate::process_still_running(&id) && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let left = crate::process_still_running(&id);
        let _ = crate::kill_process_if_same(&id);
        assert!(!left, "the session's cleanup left it running");
    }

    /// The kernel's record says of this process what `proc_pidinfo` says, and a pid nobody has is gone.
    #[test]
    fn the_kernels_record_agrees_with_the_longer_reading() {
        let me = std::process::id();
        let (long, short) = (record(me).unwrap(), kernel_record(me).unwrap());
        assert_eq!(
            (long.parent, long.group, long.started, long.zombie),
            (short.parent, short.group, short.started, short.zombie)
        );
        let full = name(me).unwrap();
        assert!(!short.name.is_empty() && full.starts_with(&short.name));
        let gone = kernel_record(99_999_999).err().unwrap();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    }

    /// F518980: a process that ended and that its parent has not collected yet is gone, said as such: the system answers `ESRCH` for it,
    /// which Rust does not call `NotFound`, while a signal to its number still "arrives". And one ended by two at once is no error.
    #[test]
    fn an_ended_process_nobody_collected_yet_is_not_found() {
        use std::os::unix::process::CommandExt;
        let start = || {
            let child = std::process::Command::new("/bin/sleep")
                .arg("60")
                .process_group(0)
                .spawn()
                .unwrap();
            let id = crate::process_identity(child.id()).unwrap();
            (child, id)
        };
        let (mut child, id) = start();
        child.kill().unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while start_time(id.pid).is_some() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let said = crate::process_identity(id.pid).map_err(|e| (e.kind(), e.to_string()));
        let there = crate::process_exists(id.pid);
        let ended = crate::kill_process_if_same(&id).map_err(|e| e.to_string());
        let mut races = Vec::new();
        for _ in 0..200 {
            let (mut child, id) = start();
            let both = std::thread::scope(|s| {
                [(); 2]
                    .map(|()| s.spawn(|| crate::kill_process_if_same(&id)))
                    .map(|t| t.join().unwrap())
            });
            races.extend(
                both.into_iter()
                    .filter_map(|r| r.err().map(|e| e.to_string())),
            );
            child.wait().unwrap();
        }
        child.wait().unwrap();
        assert!(there, "the case: its number is still taken");
        assert_eq!(said.unwrap_err().0, io::ErrorKind::NotFound);
        assert_eq!(ended, Ok(false));
        assert_eq!(races, Vec::<String>::new());
    }

    /// F517801: a child that a member started after the look is found by the next one, a look that finds nobody is the last, one in which
    /// every signal was refused is too, and members that keep coming are given up after a few.
    #[test]
    fn a_sessions_members_are_looked_for_until_none_is_left() {
        let run = |looks: &[&[libc::pid_t]], refuse: libc::pid_t| {
            let (mut n, mut signalled) = (0, Vec::new());
            let (refused, more) = end_members(
                || {
                    n += 1;
                    looks.get(n - 1).or(looks.last()).unwrap().to_vec()
                },
                |pid| {
                    signalled.push(pid);
                    (pid == refuse).then_some(libc::EPERM)
                },
            );
            (n, signalled, refused, more)
        };
        assert_eq!(run(&[&[]], 0), (1, vec![], vec![], false));
        assert_eq!(run(&[&[7, 8], &[]], 0), (2, vec![7, 8], vec![], false));
        assert_eq!(
            run(&[&[7, 8], &[9], &[]], 0),
            (3, vec![7, 8, 9], vec![], false)
        );
        assert_eq!(run(&[&[7]], 7), (1, vec![7], vec![libc::EPERM], false));
        // One that may be ended beside it: looked at once more, for what that one started.
        assert_eq!(
            run(&[&[7, 8], &[7]], 7),
            (2, vec![7, 8, 7], vec![libc::EPERM], false)
        );
        assert_eq!(
            run(&[&[8]], 0),
            (SESSION_LOOKS, vec![8; SESSION_LOOKS], vec![], false),
            "one that takes its time to go"
        );
        // Another one at every look.
        let pids: Vec<libc::pid_t> = (1..=SESSION_LOOKS as libc::pid_t).collect();
        let looks: Vec<&[libc::pid_t]> = pids.chunks(1).collect();
        assert_eq!(run(&looks, 0), (SESSION_LOOKS, pids.clone(), vec![], true));
    }
}

/// A mode-closed directory may still grant access through a macOS extended ACL. Check for
/// grants, not group membership: like the mode check, this is a warning about possible access.
pub(crate) fn acl_allows_others(dir: &Path, traversal: bool) -> io::Result<bool> {
    use std::ffi::{c_char, c_int, c_void, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr::null_mut;

    // Darwin <sys/acl.h> and <membership.h>. All handles are opaque to us.
    type Handle = *mut c_void;
    const EXTENDED: c_int = 0x100;
    const FIRST: c_int = 0;
    const NEXT: c_int = -1;
    const ALLOW: c_int = 1;
    const ONLY_INHERIT: c_int = 1 << 8;
    const LIST: u64 = 1 << 1;
    const SEARCH: u64 = 1 << 3;
    unsafe extern "C" {
        fn acl_get_file(path: *const c_char, kind: c_int) -> Handle;
        fn acl_get_entry(acl: Handle, id: c_int, entry: *mut Handle) -> c_int;
        fn acl_get_tag_type(entry: Handle, tag: *mut c_int) -> c_int;
        fn acl_get_permset_mask_np(entry: Handle, mask: *mut u64) -> c_int;
        fn acl_get_flagset_np(entry: Handle, flags: *mut Handle) -> c_int;
        fn acl_get_flag_np(flags: Handle, flag: c_int) -> c_int;
        fn acl_get_qualifier(entry: Handle) -> Handle;
        fn acl_free(obj: Handle) -> c_int;
        fn mbr_uid_to_uuid(uid: libc::uid_t, uuid: *mut u8) -> c_int;
    }

    struct Owned(Handle);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: only non-null ACLs and qualifiers returned to us are owned, each once.
            unsafe { acl_free(self.0) };
        }
    }

    use crate::unix::cvt;

    let path = CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: the path is NUL terminated. This follows links just like metadata.
    let acl = unsafe { acl_get_file(path.as_ptr(), EXTENDED) };
    if acl.is_null() {
        let error = io::Error::last_os_error();
        // Volumes without ACL support have only the mode bits checked by the caller.
        if error
            .raw_os_error()
            .is_some_and(|code| [libc::ENOTSUP, libc::EOPNOTSUPP].contains(&code))
        {
            return Ok(false);
        }
        // Darwin also returns ENOENT for an existing directory with no ACL.
        if error.raw_os_error() == Some(libc::ENOENT) {
            std::fs::metadata(dir)?;
            return Ok(false);
        }
        return Err(error);
    }
    let acl = Owned(acl);
    let mut id = FIRST;
    let wanted = if traversal { SEARCH } else { LIST | SEARCH };
    loop {
        let mut entry = null_mut();
        // SAFETY: a live ACL, a valid cursor and writable storage for its borrowed entry.
        if unsafe { acl_get_entry(acl.0, id, &mut entry) } != 0 {
            let error = io::Error::last_os_error();
            // Darwin uses -1/EINVAL for the end, including an empty ACL.
            return if error.raw_os_error() == Some(libc::EINVAL) {
                Ok(false)
            } else {
                Err(error)
            };
        }
        id = NEXT;
        let mut tag = 0;
        let mut mask = 0;
        let mut flags = null_mut();
        // SAFETY: entry and its flags are borrowed from the live ACL. All out-pointers are writable.
        unsafe {
            cvt(acl_get_tag_type(entry, &mut tag))?;
            if tag != ALLOW {
                continue;
            }
            cvt(acl_get_permset_mask_np(entry, &mut mask))?;
            if mask & wanted == 0 {
                continue;
            }
            cvt(acl_get_flagset_np(entry, &mut flags))?;
            if cvt(acl_get_flag_np(flags, ONLY_INHERIT))? != 0 {
                continue;
            }
        }
        let mut me = [0u8; 16];
        // SAFETY: me has room for a uuid_t. Membership calls return the error number directly.
        let error = unsafe { mbr_uid_to_uuid(libc::geteuid(), me.as_mut_ptr()) };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        // SAFETY: an allow entry has a UUID qualifier copied for the caller.
        let who = unsafe { acl_get_qualifier(entry) };
        if who.is_null() {
            return Err(io::Error::last_os_error());
        }
        let who = Owned(who);
        // SAFETY: the copied UUID is 16 bytes, still owned and byte-aligned.
        if unsafe { *who.0.cast::<[u8; 16]>() } != me {
            return Ok(true);
        }
    }
}

#[test]
fn folder_access_reads_mac_acls_without_changing_them() -> io::Result<()> {
    use crate::{folder_access, FolderAccess::*};
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            // The test denies deletion even to its owner. Clear only its own scratch ACLs.
            for path in [self.0.join("child"), self.0.clone()] {
                let _ = std::process::Command::new("/bin/chmod")
                    .arg("-N")
                    .arg(&path)
                    .status();
                let _ = fs::remove_dir(path);
            }
        }
    }

    // macOS's per-user temporary folder is itself closed to other users.
    let path = Path::new("/tmp").join(format!("agora-acl-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&path)?;
    let scratch = Scratch(path);
    let dir = &scratch.0;
    let child = dir.join("child");
    fs::DirBuilder::new().mode(0o700).create(&child)?;
    let grant = |folder: &Path, entry: &str| -> io::Result<()> {
        assert!(std::process::Command::new("/bin/chmod")
            .args(["+a", entry])
            .arg(folder)
            .status()?
            .success());
        Ok(())
    };

    assert_eq!(folder_access(dir)?, OwnerOnly);
    grant(
        dir,
        "everyone allow list,search,directory_inherit,only_inherit",
    )?;
    grant(dir, "everyone deny delete")?;
    grant(dir, "everyone allow readattr")?;
    let owner = std::process::Command::new("/usr/bin/id")
        .arg("-un")
        .output()?;
    assert!(owner.status.success());
    let owner = String::from_utf8_lossy(&owner.stdout);
    grant(dir, &format!("user:{} allow list,search", owner.trim()))?;
    assert_eq!(folder_access(dir)?, OwnerOnly);
    grant(&child, "everyone allow list,search")?;
    assert_eq!(folder_access(&child)?, OwnerOnly);
    grant(dir, "everyone allow list")?;
    assert_eq!(folder_access(dir)?, OpenToOthers);
    assert_eq!(folder_access(&child)?, OwnerOnly);
    grant(dir, "everyone allow search")?;
    assert_eq!(folder_access(&child)?, OpenToOthers);
    assert_eq!(folder_access(dir)?, OpenToOthers);
    assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
    assert_eq!(child.metadata()?.mode() & 0o777, 0o700);
    let path = dir.clone();
    drop(scratch);
    assert!(!path.try_exists()?);
    Ok(())
}
