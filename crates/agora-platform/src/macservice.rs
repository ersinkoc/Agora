//! macOS half of `agora service` (ADR-0062 item 6): a LaunchAgent for the current user, in `~/Library/LaunchAgents`, loaded by
//! launchd into the user's login session (`gui/<uid>`). No administrator rights and nothing outside the user's own folder.
//! - Every operation first asks launchd for this user's login session (`launchctl print gui/<uid>`): over SSH while the user is not
//!   logged in at the screen there is none, and nothing is written ([`crate::ServiceProblem::NoUserManager`]).
//! - `install` writes the job's file (owner-only, renamed into place, never through a planted link) and, when the job was turned off
//!   (`launchctl disable`), turns it on again; one the user turned off in System Settings > Login Items is refused and named there
//!   ([`crate::ServiceProblem::TurnedOffInSettings`]: only the user can turn it on), and `status` reads it as off; when that fails, what was at the file's place before is put back. launchd reads the
//!   file at the next login. `start` loads it now (`launchctl bootstrap`, or `kickstart` when it is loaded already). A job that is
//!   already registered and on is not written again: a changed spec (Agora moved, another `PATH`) needs `remove`, then `install`.
//! - The job gets one variable, `PATH`, with only the full-path entries of the installing shell's ([`crate::service_path_variable`]).
//! - Every file Agora writes starts with [`MARKER`]. A file at the job's place without it (a LaunchAgent made by hand or by another
//!   tool), a link or a folder there, or a job of the same label that launchd loaded from another file, is never replaced, stopped
//!   nor removed: [`crate::ServiceProblem::NotOurs`] / [`crate::ServiceProblem::InTheWay`]. A job macOS loaded itself at login names
//!   no file; it is Agora's when Agora's file is in place and the command is the one in it ([`loaded_at_login`]).
//! - `RunAtLoad`: it starts at login. `KeepAlive = { SuccessfulExit = false }` when asked: launchd starts the supervisor again after
//!   it failed (a non-zero exit, or killed by any signal: `kill -9` and the out-of-memory killer too). Under a service the supervisor
//!   exits 0 for every end it decides itself (a give-up, a refusal, a clean stop), so those are not restarted. launchd waits its
//!   default 10 s (`ThrottleInterval`) between starts.
//! - `AbandonProcessGroup` stays false (launchd's default): when the job is unloaded, its process group is ended with it. The node's
//!   agents are not in it (each runs in its own terminal session), so they outlive the service, as they outlive a node started by
//!   `agora` (measured: a child in its own session kept running after `bootout`).
//! - `remove` unloads it (`launchctl bootout`) and deletes the file, renamed aside first and checked there, so a file put in its place
//!   meanwhile is never deleted. The caller stops the role through its lock first.
//! - Refused as root ([`crate::ServiceProblem::Root`]): `sudo` would write root's job, or root's file into the user's folder.
//! - Nothing is written to standard output or error: the supervisor writes its own log (`--log`).
//!
//! `launchctl` is run by its full path, never looked up on `PATH`. Every value in the file is XML-escaped; a value a property list
//! cannot carry (not Unicode, a control character) and a program or folder that is not a full path are refused.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::{ServiceProblem, ServiceRefusal, ServiceSpec, ServiceState};

const LAUNCHCTL: &str = "/bin/launchctl";

/// The first two lines of every job file Agora writes. A file at the same place without them is not Agora's.
const MARKER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
    <!-- Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept. -->\n";

fn uid() -> u32 {
    // SAFETY: getuid cannot fail and has no preconditions.
    unsafe { libc::getuid() }
}

/// `gui/<uid>`: this user's login session, where LaunchAgents run.
fn domain() -> String {
    format!("gui/{}", uid())
}

fn target(name: &str) -> String {
    format!("{}/{name}", domain())
}

/// This user's home folder, from the user database (not `HOME`, which a caller's environment could point elsewhere).
fn home() -> io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: getpwuid returns a pointer into static storage or null; the fields are read at once, before any other call.
    unsafe {
        let pw = libc::getpwuid(uid());
        if pw.is_null() || (*pw).pw_dir.is_null() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let dir = std::ffi::CStr::from_ptr((*pw).pw_dir);
        Ok(PathBuf::from(OsStr::from_bytes(dir.to_bytes())))
    }
}

/// This user's login session (`gui/<uid>`) as launchd has it: none over SSH while the user is not logged in at the screen, and then
/// nothing can be loaded into it. [`ServiceProblem::NoUserManager`], asked before anything is written or read.
fn session() -> io::Result<()> {
    if launchctl(&["print", &domain()])?.status.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotConnected,
            ServiceProblem::NoUserManager,
        ))
    }
}

/// See [`crate::service_precheck`]: not as root (effective or real).
pub(crate) fn precheck() -> io::Result<()> {
    // SAFETY: plain call.
    if unsafe { libc::geteuid() } == 0 || uid() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            ServiceProblem::Root,
        ));
    }
    Ok(())
}

/// Where the job's file is: `~/Library/LaunchAgents/<name>.plist`.
fn plist_path(name: &str) -> io::Result<PathBuf> {
    valid_name(name)?;
    Ok(launch_agents()?.join(format!("{name}.plist")))
}

/// This user's `~/Library/LaunchAgents`. A test seam, in debug builds only: `AGORA_LAUNCH_AGENTS` naming a folder by its full path
/// replaces it, so the standby e2e tests reach a scratch folder and never the LaunchAgents of the Mac they run on (t-6052; the home
/// folder comes from the user database, so a test's `HOME` does not move it). A release build ignores it.
fn launch_agents() -> io::Result<PathBuf> {
    match seam_path(
        cfg!(debug_assertions),
        std::env::var_os("AGORA_LAUNCH_AGENTS"),
    ) {
        Some(folder) => Ok(folder),
        None => Ok(home()?.join("Library/LaunchAgents")),
    }
}

/// The program behind every `launchctl` call: `/bin/launchctl`. A test seam, in debug builds only: `AGORA_LAUNCHCTL` naming a program
/// by its full path replaces it, so the standby e2e tests reach a fake and never this user's launchd (t-6052, as `AGORA_SCHTASKS` on
/// Windows). A release build ignores it.
fn launchctl_program() -> PathBuf {
    seam_path(cfg!(debug_assertions), std::env::var_os("AGORA_LAUNCHCTL"))
        .unwrap_or_else(|| PathBuf::from(LAUNCHCTL))
}

/// A test seam's value: taken only where the seam is on (debug builds) and it is a full path.
fn seam_path(seam: bool, given: Option<std::ffi::OsString>) -> Option<PathBuf> {
    given.map(PathBuf::from).filter(|p| seam && p.is_absolute())
}

/// A label launchd and a file name both carry unchanged.
fn valid_name(name: &str) -> io::Result<()> {
    let ok = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.starts_with('.');
    if ok {
        Ok(())
    } else {
        Err(io::Error::from(io::ErrorKind::InvalidInput))
    }
}

fn launchctl(args: &[&str]) -> io::Result<Output> {
    Command::new(launchctl_program())
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
}

/// What `launchctl` said when it failed, passed on as the reason (never parsed).
fn failed(out: &Output) -> io::Error {
    let said = String::from_utf8_lossy(if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    })
    .trim()
    .to_string();
    if said.is_empty() {
        return io::Error::other(format!("launchctl: {}", out.status));
    }
    io::Error::other(said)
}

fn checked(args: &[&str]) -> io::Result<()> {
    let out = launchctl(args)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(failed(&out))
    }
}

fn not_ours(path: PathBuf) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, ServiceProblem::NotOurs(path))
}

fn in_the_way(path: PathBuf) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, ServiceProblem::InTheWay(path))
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Why `s` cannot go into a property list as it is: not valid Unicode, or a control character (XML 1.0 cannot carry most of them,
/// and a line break in a path is never meant).
fn carry(s: &OsStr) -> Result<&str, ServiceRefusal> {
    let t = s.to_str().ok_or(ServiceRefusal::CannotCarry)?;
    if t.chars().any(char::is_control) {
        return Err(ServiceRefusal::ControlCharacter);
    }
    // U+FFFE and U+FFFF are not control characters, but XML 1.0 cannot carry them (the file would not parse).
    if t.chars().any(crate::is_noncharacter) {
        return Err(ServiceRefusal::CannotCarry);
    }
    Ok(t)
}

/// See [`crate::service_refusal`]: every value must be Unicode without control characters or noncharacters; the program and the
/// working directory must be full paths. `PATH` is filtered instead ([`crate::service_path_variable`]).
pub(crate) fn refusal(spec: &ServiceSpec) -> Option<(std::ffi::OsString, ServiceRefusal)> {
    for p in [&spec.program, &spec.work_dir] {
        if !p.is_absolute() {
            return Some((p.as_os_str().to_owned(), ServiceRefusal::NotAbsolute));
        }
    }
    std::iter::once(spec.program.as_os_str())
        .chain(spec.args.iter().map(std::ffi::OsString::as_os_str))
        .chain(std::iter::once(spec.work_dir.as_os_str()))
        .chain(std::iter::once(OsStr::new(&spec.description)))
        .find_map(|a| carry(a).err().map(|why| (a.to_owned(), why)))
}

fn text(s: &OsStr) -> io::Result<String> {
    carry(s)
        .map(xml_escape)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

/// The job's property list for `spec`.
pub(crate) fn plist(spec: &ServiceSpec) -> io::Result<String> {
    valid_name(&spec.name)?;
    if refusal(spec).is_some() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut args = format!("\t\t<string>{}</string>\n", text(spec.program.as_os_str())?);
    for a in &spec.args {
        args.push_str(&format!("\t\t<string>{}</string>\n", text(a)?));
    }
    // Only `PATH`, and only its full-path entries: an empty or relative one would mean the folder launchd runs it from.
    let env = match crate::service_path_variable(&spec.env) {
        Some(path) => format!(
            "\t\t<key>PATH</key>\n\t\t<string>{}</string>\n",
            xml_escape(&path)
        ),
        None => String::new(),
    };
    let keep_alive = if spec.restart_supervisor_on_failure {
        "\t<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>\n"
    } else {
        "\t<key>KeepAlive</key>\n\t<false/>\n"
    };
    Ok(format!(
        "{MARKER}\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{label}</string>\n\
         \t<key>Comment</key>\n\t<string>{comment}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n{args}\t</array>\n\
         \t<key>WorkingDirectory</key>\n\t<string>{dir}</string>\n\
         \t<key>EnvironmentVariables</key>\n\t<dict>\n{env}\t</dict>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         {keep_alive}\
         \t<key>AbandonProcessGroup</key>\n\t<false/>\n\
         \t<key>ProcessType</key>\n\t<string>Standard</string>\n\
         </dict>\n</plist>\n",
        label = xml_escape(&spec.name),
        comment = text(OsStr::new(&spec.description))?,
        dir = text(spec.work_dir.as_os_str())?,
    ))
}

/// What is at the job file's place: nothing, Agora's own file (with its text), or something Agora must leave alone. A link is never
/// followed: the file is opened with `O_NOFOLLOW` after it was seen to be a plain file.
enum AtPlace {
    Absent,
    Ours(Vec<u8>),
    /// A plain file without the marker.
    Theirs,
    /// A link, a folder or anything but a plain file.
    InTheWay,
}

fn at_place(path: &Path) -> io::Result<AtPlace> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Ok(AtPlace::InTheWay),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AtPlace::Absent),
        Err(e) => return Err(e),
    }
    let mut f = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Ok(AtPlace::InTheWay),
        Err(e) => return Err(e),
    };
    if !f.metadata()?.is_file() {
        return Ok(AtPlace::InTheWay);
    }
    let mut was = Vec::new();
    f.read_to_end(&mut was)?;
    Ok(if was.starts_with(MARKER.as_bytes()) {
        AtPlace::Ours(was)
    } else {
        AtPlace::Theirs
    })
}

/// The file launchd loaded the job `name` from, when it has it loaded in this user's session (`path = ...` of `launchctl print`).
/// `Some(None)` when it is loaded but `print` names no file.
fn loaded_from(name: &str) -> io::Result<Option<Option<PathBuf>>> {
    Ok(listing(name)?.map(|l| read_print_path(&l)))
}

/// What `launchctl print` says of the job `name`; `None` when launchd does not have it loaded.
fn listing(name: &str) -> io::Result<Option<String>> {
    let out = launchctl(&["print", &target(name)])?;
    Ok(out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// The job's own `path = ...` line of `launchctl print` (at one tab: nested blocks are indented further).
pub(crate) fn read_print_path(listing: &str) -> Option<PathBuf> {
    listing.lines().find_map(|l| {
        let rest = l.strip_prefix('\t')?;
        if rest.starts_with('\t') {
            return None;
        }
        rest.strip_prefix("path = ").map(PathBuf::from)
    })
}

/// The words of the job's command after its program, the first two (`supervise node`), as `launchctl print` lists them.
fn read_print_command(listing: &str) -> Vec<&str> {
    listing
        .lines()
        .skip_while(|l| *l != "\targuments = {")
        .skip(1)
        .map_while(|l| l.strip_prefix("\t\t"))
        .skip(1)
        .take(2)
        .collect()
}

/// The same two words in a job file Agora wrote (still XML-escaped, as [`plist`] writes them).
fn read_file_command(body: &str) -> Vec<&str> {
    body.lines()
        .skip_while(|l| *l != "\t<key>ProgramArguments</key>")
        .skip(2)
        .map_while(|l| l.strip_prefix("\t\t<string>")?.strip_suffix("</string>"))
        .skip(1)
        .take(2)
        .collect()
}

/// See [`crate::service_home`]: the `WorkingDirectory` of the job file Agora wrote, which [`plist`] sets to the folder it passes as
/// `--home`. `None` for a file that is missing or not Agora's.
pub(crate) fn service_home(name: &str) -> Option<PathBuf> {
    match at_place(&plist_path(name).ok()?).ok()? {
        AtPlace::Ours(body) => working_directory(std::str::from_utf8(&body).ok()?),
        _ => None,
    }
}

/// The folder in a job file [`plist`] wrote; only an absolute one.
fn working_directory(body: &str) -> Option<PathBuf> {
    let raw = body
        .lines()
        .skip_while(|l| *l != "\t<key>WorkingDirectory</key>")
        .nth(1)?
        .strip_prefix("\t<string>")?
        .strip_suffix("</string>")?;
    // `&amp;` last, so an escaped `&lt;` in the name itself is not read as `<`.
    let folder = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    Some(PathBuf::from(folder)).filter(|p| p.is_absolute())
}

/// Whether `listing` is the job macOS itself loaded at login from the file `body`. ServiceManagement hands launchd the user's
/// LaunchAgents then, and `print` names no file for them, only `path = (submitted by smd.<pid>)` (seen on macOS 27.2.1). An app can
/// register an agent of its own the same way, so the command has to be the one in Agora's file as well; the program and the folder
/// may differ, since the file can have been written anew after the login.
fn loaded_at_login(listing: &str, body: &str) -> bool {
    let by_macos = read_print_path(listing)
        .is_some_and(|p| p.to_string_lossy().starts_with("(submitted by smd."))
        && listing
            .lines()
            .any(|l| l == "\tmanaged_by = com.apple.xpc.ServiceManagement");
    let loaded: Vec<String> = read_print_command(listing)
        .into_iter()
        .map(xml_escape)
        .collect();
    by_macos && loaded.len() == 2 && loaded == read_file_command(body)
}

/// Whether launchd has the job loaded from a file other than `ours`; that file is named (the label, when `print` names none).
fn loaded_elsewhere(name: &str, ours: &Path) -> io::Result<Option<PathBuf>> {
    let same = |a: &Path| {
        a == ours
            || fs::canonicalize(a)
                .ok()
                .is_some_and(|a| fs::canonicalize(ours).ok() == Some(a))
    };
    let Some(listing) = listing(name)? else {
        return Ok(None);
    };
    Ok(match read_print_path(&listing) {
        Some(p) if same(&p) => None,
        Some(p) => match at_place(ours)? {
            AtPlace::Ours(body) if loaded_at_login(&listing, &String::from_utf8_lossy(&body)) => {
                None
            }
            _ => Some(p),
        },
        None => Some(PathBuf::from(name)),
    })
}

/// See [`crate::service_foreign`].
pub(crate) fn foreign(name: &str) -> io::Result<Option<PathBuf>> {
    session()?;
    let path = plist_path(name)?;
    match at_place(&path)? {
        AtPlace::Theirs | AtPlace::InTheWay => return Ok(Some(path)),
        AtPlace::Absent | AtPlace::Ours(_) => {}
    }
    loaded_elsewhere(name, &path)
}

pub(crate) fn install(spec: &ServiceSpec) -> io::Result<()> {
    precheck()?;
    session()?;
    let body = plist(spec)?;
    let path = plist_path(&spec.name)?;
    if let Some(theirs) = loaded_elsewhere(&spec.name, &path)? {
        return Err(not_ours(theirs));
    }
    // Switched off in System Settings: only the user can turn it on there, so nothing is written or turned on, and they are told where.
    if off_in_settings(&path) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            ServiceProblem::TurnedOffInSettings,
        ));
    }
    // What was there before, put back when a later step fails: nothing is left half-registered.
    let before = match at_place(&path)? {
        AtPlace::InTheWay => return Err(in_the_way(path)),
        AtPlace::Theirs => return Err(not_ours(path)),
        AtPlace::Ours(was) if was == body.as_bytes() => None,
        AtPlace::Ours(was) => Some(Some(was)),
        AtPlace::Absent => Some(None),
    };
    if before.is_some() {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Written beside it (exclusive, 0600 from its creation) and renamed over it: `rename` replaces the name, never a link's
        // target.
        crate::write_private(&path, body.as_bytes())?;
    }
    // Turned off in System Settings: only the user can turn it on there, so nothing is registered and they are told where.
    let turned_on = turn_on(&spec.name);
    if turned_on.is_err() {
        match before {
            Some(None) => {
                let _ = fs::remove_file(&path);
            }
            Some(Some(was)) => {
                let _ = crate::write_private(&path, &was);
            }
            None => {}
        }
    }
    turned_on
}

/// Turned off (`launchctl disable`): turned on again, and read back, so `install` never claims a job launchd skips.
fn turn_on(name: &str) -> io::Result<()> {
    if disabled(name)? {
        checked(&["enable", &target(name)])?;
        if disabled(name)? {
            return Err(io::Error::other(format!(
                "launchctl enable {} did not turn it on",
                target(name)
            )));
        }
    }
    Ok(())
}

pub(crate) fn start(name: &str) -> io::Result<()> {
    precheck()?;
    session()?;
    let path = plist_path(name)?;
    match at_place(&path)? {
        AtPlace::Ours(_) => {}
        AtPlace::Absent => return Err(io::Error::from(io::ErrorKind::NotFound)),
        AtPlace::Theirs => return Err(not_ours(path)),
        AtPlace::InTheWay => return Err(in_the_way(path)),
    }
    if let Some(theirs) = loaded_elsewhere(name, &path)? {
        return Err(not_ours(theirs));
    }
    if loaded_from(name)?.is_some() {
        return checked(&["kickstart", &target(name)]);
    }
    let p = path
        .to_str()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    checked(&["bootstrap", &domain(), p])
}

pub(crate) fn remove(name: &str) -> io::Result<bool> {
    precheck()?;
    session()?;
    let path = plist_path(name)?;
    let place = at_place(&path)?;
    // Only a job Agora wrote is unloaded and deleted; one made by hand under the same label is left exactly as it is.
    match place {
        AtPlace::Theirs => return Err(not_ours(path)),
        AtPlace::InTheWay => return Err(in_the_way(path)),
        AtPlace::Absent | AtPlace::Ours(_) => {}
    }
    if let Some(theirs) = loaded_elsewhere(name, &path)? {
        return Err(not_ours(theirs));
    }
    let was_loaded = loaded_from(name)?.is_some();
    if was_loaded {
        // Ends what it still runs too (the caller stopped the role through its lock already).
        checked(&["bootout", &target(name)])?;
    }
    if matches!(place, AtPlace::Absent) {
        return Ok(was_loaded);
    }
    delete_ours(&path)?;
    Ok(true)
}

/// Deletes the job file at `path` only if what is there when it is taken away is still Agora's: it is first renamed aside (one step,
/// which takes whatever is at the name, never a link's target) and checked there; anything else put in its place meanwhile is
/// renamed back and named. Both renames refuse to replace an existing name (`RENAME_EXCL`), so neither a file that appeared at the
/// aside name nor one that appeared at the job's place meanwhile is overwritten.
fn delete_ours(path: &Path) -> io::Result<()> {
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".remove-{}", std::process::id()));
    let aside = PathBuf::from(aside);
    match rename_new(path, &aside) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    match at_place(&aside) {
        Ok(AtPlace::Ours(_)) => fs::remove_file(&aside),
        other => {
            // Put back; when something new is at the job's place now, the moved file stays at the aside name and is named.
            let back = rename_new(&aside, path);
            let named = if back.is_ok() {
                path.to_path_buf()
            } else {
                aside
            };
            match other {
                Ok(AtPlace::Theirs) => Err(not_ours(named)),
                Ok(_) => Err(in_the_way(named)),
                Err(e) => Err(e),
            }
        }
    }
}

/// `rename(from, to)` that fails with `AlreadyExists` instead of replacing an existing `to` (`renamex_np` with `RENAME_EXCL`).
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let (f, t) = (c(from)?, c(to)?);
    // SAFETY: both are NUL-terminated paths that live for the call.
    if unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// See [`crate::services_available`]: a login session to load a LaunchAgent into (none over SSH while nobody is logged in at the
/// screen), so the first run does not offer what `install` would then refuse.
pub(crate) fn available() -> bool {
    session().is_ok()
}

/// Whether `name` is turned off for this user with `launchctl disable` (not System Settings: [`off_in_settings`]), from
/// `launchctl print-disabled`'s `"<label>" => disabled` (or `=> true` on older systems) lines.
pub(crate) fn disabled_in(listing: &str, name: &str) -> bool {
    let quoted = format!("\"{name}\"");
    listing.lines().any(|l| {
        let l = l.trim();
        l.starts_with(&quoted)
            && l[quoted.len()..]
                .trim_start()
                .strip_prefix("=>")
                .is_some_and(|v| matches!(v.trim(), "disabled" | "true"))
    })
}

fn disabled(name: &str) -> io::Result<bool> {
    let out = launchctl(&["print-disabled", &domain()])?;
    if !out.status.success() {
        return Err(failed(&out));
    }
    Ok(disabled_in(&String::from_utf8_lossy(&out.stdout), name))
}

/// `SMAppService` statuses ([`login_items_status`]): `requiresApproval` is a job the user turned off in System Settings > General >
/// Login Items & Extensions. Measured on macOS 27.2: switching a LaunchAgent off there unloads it at once and keeps it from loading
/// at login, but `launchctl print-disabled` does not show it and `launchctl enable` does not undo it (a `bootstrap` still loads it
/// for this session only).
const SM_REQUIRES_APPROVAL: isize = 2;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const libc::c_char) -> *mut libc::c_void;
    fn sel_registerName(name: *const libc::c_char) -> *mut libc::c_void;
    fn class_getClassMethod(cls: *mut libc::c_void, sel: *mut libc::c_void) -> *mut libc::c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut libc::c_void;
    fn objc_autoreleasePoolPop(pool: *mut libc::c_void);
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {}

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}

/// `+[SMAppService statusForLegacyURL:]` (macOS 13 and later) for the job file at `path`: whether the user allowed it in System
/// Settings. `None` where the call does not exist or the path is not Unicode (then only launchd's own list is read).
fn login_items_status(path: &Path) -> Option<isize> {
    type ClassStr = unsafe extern "C" fn(
        *mut libc::c_void,
        *mut libc::c_void,
        *const libc::c_char,
    ) -> *mut libc::c_void;
    type ClassObj = unsafe extern "C" fn(
        *mut libc::c_void,
        *mut libc::c_void,
        *mut libc::c_void,
    ) -> *mut libc::c_void;
    type ClassObjInt =
        unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void, *mut libc::c_void) -> isize;
    let c_path = std::ffi::CString::new(path.to_str()?).ok()?;
    // SAFETY: Objective-C runtime calls with classes and selectors looked up by their C names; each method is checked to exist
    // before `objc_msgSend` is called through the exact signature of that method (arm64 and x86_64 pass these the same way as a
    // plain C call). The objects made are autoreleased inside a pool pushed and popped here.
    unsafe {
        let sm = objc_getClass(c"SMAppService".as_ptr());
        let url_class = objc_getClass(c"NSURL".as_ptr());
        let string_class = objc_getClass(c"NSString".as_ptr());
        let status_sel = sel_registerName(c"statusForLegacyURL:".as_ptr());
        let url_sel = sel_registerName(c"fileURLWithPath:".as_ptr());
        let string_sel = sel_registerName(c"stringWithUTF8String:".as_ptr());
        if sm.is_null()
            || url_class.is_null()
            || string_class.is_null()
            || class_getClassMethod(sm, status_sel).is_null()
            || class_getClassMethod(url_class, url_sel).is_null()
            || class_getClassMethod(string_class, string_sel).is_null()
        {
            return None;
        }
        let pool = objc_autoreleasePoolPush();
        let send = objc_msgSend as unsafe extern "C" fn();
        let string = std::mem::transmute::<unsafe extern "C" fn(), ClassStr>(send)(
            string_class,
            string_sel,
            c_path.as_ptr(),
        );
        let status = if string.is_null() {
            None
        } else {
            let url = std::mem::transmute::<unsafe extern "C" fn(), ClassObj>(send)(
                url_class, url_sel, string,
            );
            (!url.is_null()).then(|| {
                std::mem::transmute::<unsafe extern "C" fn(), ClassObjInt>(send)(
                    sm, status_sel, url,
                )
            })
        };
        objc_autoreleasePoolPop(pool);
        status
    }
}

/// Whether the user turned the job at `path` off in System Settings (see [`SM_REQUIRES_APPROVAL`]).
fn off_in_settings(path: &Path) -> bool {
    login_items_status(path) == Some(SM_REQUIRES_APPROVAL)
}

/// Registered when a file is at the job's place (Agora's or not: the caller asks [`foreign`]) or launchd has the job loaded.
pub(crate) fn status(name: &str) -> io::Result<ServiceState> {
    session()?;
    let path = plist_path(name)?;
    let file = !matches!(at_place(&path)?, AtPlace::Absent);
    if !file && loaded_from(name)?.is_none() {
        return Ok(ServiceState::NotInstalled);
    }
    Ok(ServiceState::Installed {
        enabled: !disabled(name)? && !off_in_settings(&path),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn spec() -> ServiceSpec {
        ServiceSpec {
            name: "agora-node".into(),
            description: "Agora node <for you> & me".into(),
            program: "/Users/a b/.local/bin/agora".into(),
            args: vec![
                "supervise".into(),
                "node".into(),
                "--home".into(),
                "/Users/a&b <c>/.agora".into(),
                "--log".into(),
            ],
            env: vec![
                (
                    "PATH".into(),
                    "/usr/bin::.:bin:/Users/a b/.cargo/bin".into(),
                ),
                ("HOME".into(), "/Users/a b".into()),
            ],
            work_dir: "/Users/a&b <c>/.agora".into(),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: false,
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-macsvc-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn lint(p: &str) -> bool {
        let d = scratch("lint");
        let f = d.join("job.plist");
        fs::write(&f, p).unwrap();
        let ok = Command::new("/usr/bin/plutil")
            .args(["-lint", "-s"])
            .arg(&f)
            .status()
            .unwrap()
            .success();
        let _ = fs::remove_dir_all(&d);
        ok
    }

    /// t-6052: `AGORA_LAUNCH_AGENTS` and `AGORA_LAUNCHCTL` are taken only by a debug build and only as full paths. A release build
    /// (`seam` false) always reaches the real folder and `/bin/launchctl`.
    #[test]
    fn the_launchd_test_seams_are_taken_only_in_debug_builds_and_only_as_full_paths() {
        let given = || Some(std::ffi::OsString::from("/tmp/fake/launchctl"));
        assert_eq!(
            seam_path(true, given()),
            Some(PathBuf::from("/tmp/fake/launchctl"))
        );
        assert_eq!(seam_path(false, given()), None);
        assert_eq!(seam_path(true, Some("fake/launchctl".into())), None);
        assert_eq!(seam_path(true, Some("".into())), None);
        assert_eq!(seam_path(true, None), None);
        // This build is a test build, so it takes the seam; without one, the real program.
        assert_eq!(
            seam_path(cfg!(debug_assertions), None).unwrap_or_else(|| PathBuf::from(LAUNCHCTL)),
            PathBuf::from("/bin/launchctl")
        );
    }

    #[test]
    fn the_job_runs_the_supervisor_at_login_and_is_restarted_only_after_it_failed() {
        let p = plist(&spec()).unwrap();
        assert!(p.starts_with(MARKER), "{p}");
        for want in [
            "<key>Label</key>\n\t<string>agora-node</string>",
            "<string>/Users/a b/.local/bin/agora</string>\n\t\t<string>supervise</string>\n\t\t<string>node</string>",
            "<string>--home</string>\n\t\t<string>/Users/a&amp;b &lt;c&gt;/.agora</string>\n\t\t<string>--log</string>",
            "<key>WorkingDirectory</key>\n\t<string>/Users/a&amp;b &lt;c&gt;/.agora</string>",
            // Only the full-path entries of `PATH` (the empty, `.` and `bin` ones would mean launchd's own folder), and no other variable.
            "<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>PATH</key>\n\t\t<string>/usr/bin:/Users/a b/.cargo/bin</string>\n\t</dict>",
            "<key>RunAtLoad</key>\n\t<true/>",
            "<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>",
            "<key>AbandonProcessGroup</key>\n\t<false/>",
            "Agora node &lt;for you&gt; &amp; me",
        ] {
            assert!(p.contains(want), "{want}\n{p}");
        }
        // No log redirection: the supervisor writes its own.
        assert!(!p.contains("StandardOutPath") && !p.contains("StandardErrorPath"));
        let mut s = spec();
        s.restart_supervisor_on_failure = false;
        let off = plist(&s).unwrap();
        assert!(off.contains("<key>KeepAlive</key>\n\t<false/>"));
        // `plutil` agrees both are property lists, the marker comment included, and reads the escaped folder back unchanged.
        assert!(lint(&p), "{p}");
        assert!(lint(&off), "{off}");
        let d = scratch("read");
        let f = d.join("job.plist");
        fs::write(&f, &p).unwrap();
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", "WorkingDirectory", "raw", "-o", "-"])
            .arg(&f)
            .output()
            .unwrap();
        let _ = fs::remove_dir_all(&d);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "/Users/a&b <c>/.agora"
        );
    }

    #[test]
    fn a_value_the_file_cannot_carry_or_a_name_launchd_would_change_is_refused() {
        let mut s = spec();
        s.args.push("a\nb".into());
        assert_eq!(
            refusal(&s).map(|(_, w)| w),
            Some(ServiceRefusal::ControlCharacter)
        );
        assert_eq!(plist(&s).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let mut s = spec();
        s.work_dir = "relative/.agora".into();
        assert_eq!(
            refusal(&s).map(|(_, w)| w),
            Some(ServiceRefusal::NotAbsolute)
        );
        let mut s = spec();
        s.program = "agora".into();
        assert_eq!(
            refusal(&s).map(|(_, w)| w),
            Some(ServiceRefusal::NotAbsolute)
        );
        for name in ["", "../x", "a/b", ".hidden", "a b"] {
            let mut s = spec();
            s.name = name.into();
            assert_eq!(
                plist(&s).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{name:?}"
            );
        }
        // Not valid Unicode.
        use std::os::unix::ffi::OsStringExt;
        let mut s = spec();
        s.program = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff]));
        assert_eq!(
            refusal(&s).map(|(_, w)| w),
            Some(ServiceRefusal::CannotCarry)
        );
        assert_eq!(plist(&s).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        // U+FFFE and U+FFFF are no control characters, but a property list cannot carry them.
        for bad in ["/a\u{fffe}", "/a\u{ffff}", "/a\u{fdd0}"] {
            let mut s = spec();
            s.work_dir = bad.into();
            assert_eq!(
                refusal(&s).map(|(_, w)| w),
                Some(ServiceRefusal::CannotCarry),
                "{bad:?}"
            );
        }
        // `%` means nothing to launchd: kept.
        let mut s = spec();
        s.args.push("100%".into());
        assert_eq!(refusal(&s), None);
    }

    #[test]
    fn turned_off_is_read_from_the_disabled_list() {
        let listing = "disabled services = {\n\t\"com.apple.x\" => enabled\n\t\"agora-node\" => disabled\n\t\"agora-hub\" => enabled\n}\n";
        assert!(disabled_in(listing, "agora-node"));
        assert!(!disabled_in(listing, "agora-hub"));
        assert!(!disabled_in(listing, "agora"));
        assert!(disabled_in("\t\"agora-node\" => true\n", "agora-node"));
    }

    #[test]
    fn the_loaded_file_is_the_jobs_own_path_line() {
        let listing = "gui/501/agora-node = {\n\tactive count = 1\n\tpath = /Users/a b/Library/LaunchAgents/agora-node.plist\n\
                       \ttype = LaunchAgent\n\tendpoints = {\n\t\t\"x\" = {\n\t\t\tpath = /elsewhere\n\t\t}\n\t}\n}\n";
        assert_eq!(
            read_print_path(listing),
            Some(PathBuf::from(
                "/Users/a b/Library/LaunchAgents/agora-node.plist"
            ))
        );
        assert_eq!(
            read_print_path("gui/501/x = {\n\tstate = running\n}\n"),
            None
        );
    }

    #[test]
    fn the_folder_is_read_back_from_agoras_own_file() {
        for folder in ["/Users/a&b <c>/.agora", "/Users/a &lt; \"b\" 'c'/.agora"] {
            let mut s = spec();
            s.work_dir = folder.into();
            assert_eq!(
                working_directory(&plist(&s).unwrap()),
                Some(PathBuf::from(folder))
            );
        }
        assert_eq!(working_directory(MARKER), None);
    }

    /// As macOS 27.2.1 lists a LaunchAgent it loaded itself at login.
    fn at_login(command: &str) -> String {
        format!(
            "gui/501/agora-node = {{\n\tactive count = 0\n\tpath = (submitted by smd.343)\n\ttype = Submitted\n\
             \tmanaged_by = com.apple.xpc.ServiceManagement\n\tstate = not running\n\n\
             \tprogram = /Users/a b/.local/bin/agora\n\targuments = {{\n\t\t/Users/a b/.local/bin/agora\n{command}\t}}\n\n\
             \tworking directory = /Users/a&b <c>/.agora\n}}\n"
        )
    }

    #[test]
    fn a_job_macos_loaded_at_login_is_agoras_only_with_agoras_command() {
        let ours = plist(&spec()).unwrap();
        let same =
            at_login("\t\tsupervise\n\t\tnode\n\t\t--home\n\t\t/Users/a&b <c>/.agora\n\t\t--log\n");
        assert!(loaded_at_login(&same, &ours));
        // The file was written anew for another folder since the login: still the same service.
        assert!(loaded_at_login(
            &at_login("\t\tsupervise\n\t\tnode\n\t\t--home\n\t\t/elsewhere\n"),
            &ours
        ));
        // Another role's command, an app's own agent of the same label, and one with no arguments.
        for other in [
            "\t\tsupervise\n\t\thub\n",
            "\t\t--agent\n\t\tnode\n",
            "\t\tsupervise\n",
            "",
        ] {
            assert!(!loaded_at_login(&at_login(other), &ours), "{other:?}");
        }
        // Not handed over by macOS: a file elsewhere, and a job submitted by hand.
        assert!(!loaded_at_login(
            &same.replace("(submitted by smd.343)", "/elsewhere/agora-node.plist"),
            &ours
        ));
        assert!(!loaded_at_login(
            &same.replace("(submitted by smd.343)", "(submitted by launchctl.77)"),
            &ours
        ));
        assert!(!loaded_at_login(
            &same.replace("\tmanaged_by = com.apple.xpc.ServiceManagement\n", ""),
            &ours
        ));
        // A file without a command proves nothing.
        assert!(!loaded_at_login(&at_login(""), MARKER));
    }

    #[test]
    fn remove_deletes_only_the_file_that_is_still_agoras_when_it_is_taken_away() {
        let d = scratch("delete");
        let f = d.join("job.plist");
        fs::write(&f, plist(&spec()).unwrap()).unwrap();
        delete_ours(&f).unwrap();
        assert!(!f.exists());
        // Swapped for one made by hand after it was checked: renamed back, named, and kept.
        let by_hand = plist(&spec())
            .unwrap()
            .replacen(MARKER, "<?xml version=\"1.0\"?>\n", 1);
        fs::write(&f, &by_hand).unwrap();
        let e = delete_ours(&f).unwrap_err();
        assert!(matches!(
            crate::service_problem(&e),
            Some(ServiceProblem::NotOurs(_))
        ));
        assert_eq!(fs::read_to_string(&f).unwrap(), by_hand);
        // A link: renamed back, the file it points to untouched.
        let real = d.join("real.plist");
        fs::write(&real, plist(&spec()).unwrap()).unwrap();
        fs::remove_file(&f).unwrap();
        std::os::unix::fs::symlink(&real, &f).unwrap();
        assert!(delete_ours(&f).is_err());
        assert!(fs::symlink_metadata(&f).unwrap().file_type().is_symlink() && real.exists());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2, "nothing left aside");
        // A file already at the aside name is never overwritten: the removal stops and the job file stays.
        fs::remove_file(&f).unwrap();
        fs::write(&f, plist(&spec()).unwrap()).unwrap();
        let mut aside = f.as_os_str().to_owned();
        aside.push(format!(".remove-{}", std::process::id()));
        fs::write(&aside, "someone else's").unwrap();
        assert!(delete_ours(&f).is_err());
        assert!(f.exists());
        assert_eq!(fs::read_to_string(&aside).unwrap(), "someone else's");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_system_settings_switch_is_read_through_service_management() {
        // A job file that launchd never saw is not registered (0) and not turned off; the call exists on every supported macOS.
        let d = scratch("sm");
        assert_eq!(login_items_status(&d.join("never.plist")), Some(0));
        assert!(!off_in_settings(&d.join("never.plist")));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_plain_file_with_the_marker_is_agoras() {
        let d = scratch("place");
        let f = d.join("job.plist");
        assert!(matches!(at_place(&f).unwrap(), AtPlace::Absent));
        fs::write(&f, plist(&spec()).unwrap()).unwrap();
        assert!(matches!(at_place(&f).unwrap(), AtPlace::Ours(_)));
        // Made by hand: the same job without the marker.
        let by_hand = plist(&spec())
            .unwrap()
            .replacen(MARKER, "<?xml version=\"1.0\"?>\n", 1);
        fs::write(&f, by_hand).unwrap();
        assert!(matches!(at_place(&f).unwrap(), AtPlace::Theirs));
        // A link to a file that has the marker is still not Agora's file.
        let real = d.join("real.plist");
        fs::write(&real, plist(&spec()).unwrap()).unwrap();
        fs::remove_file(&f).unwrap();
        std::os::unix::fs::symlink(&real, &f).unwrap();
        assert!(matches!(at_place(&f).unwrap(), AtPlace::InTheWay));
        fs::remove_file(&f).unwrap();
        fs::create_dir(&f).unwrap();
        assert!(matches!(at_place(&f).unwrap(), AtPlace::InTheWay));
        let _ = fs::remove_dir_all(&d);
    }

    /// The real launchd, with a scratch label (`agora-handcheck-<pid>`), a scratch folder and `/bin/sh` as the program: install,
    /// start, a `kill -9` restarted, an exit 0 not restarted, a job turned off turned on by `install`, a file made by hand left alone,
    /// remove. It registers a LaunchAgent for a minute, so it runs only when asked: `AGORA_LAUNCHD_HANDCHECK=1 cargo test -p
    /// agora-platform -- --ignored launchd`. launchd keeps a `"<label>" => enabled` line in its override list afterwards.
    #[test]
    #[ignore = "registers a LaunchAgent with launchd"]
    fn launchd_restarts_a_failed_job_but_not_one_that_exited_0_and_leaves_a_hand_made_job_alone() {
        use std::time::{Duration, Instant};
        if std::env::var_os("AGORA_LAUNCHD_HANDCHECK").is_none() {
            return;
        }
        let name = format!("agora-handcheck-{}", std::process::id());
        let d = scratch("launchd");
        let d = fs::canonicalize(&d).unwrap();
        struct Clean(String, PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = launchctl(&["bootout", &target(&self.0)]);
                if let Ok(p) = plist_path(&self.0) {
                    let _ = fs::remove_file(p);
                }
                let _ = fs::remove_dir_all(&self.1);
            }
        }
        let _clean = Clean(name.clone(), d.clone());
        let starts = d.join("starts");
        // Two children like the node's: one in the job's process group, one in its own session (as an agent in its terminal).
        let script = format!(
            "echo $$ >> '{s}'; if [ -e '{e}' ]; then exit 0; fi; \
             if [ -e '{d}/spawn' ]; then /bin/sleep 600 & echo $! > '{d}/group'; \
             /usr/bin/perl -MPOSIX -e 'POSIX::setsid(); exec \"/bin/sleep\", 600' & echo $! > '{d}/session'; fi; \
             exec /bin/sleep 600",
            s = starts.display(),
            e = d.join("exit0").display(),
            d = d.display()
        );
        let spec = ServiceSpec {
            name: name.clone(),
            description: "Agora launchd hand check".into(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            work_dir: d.clone(),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: false,
        };
        let pids = || -> Vec<i32> {
            fs::read_to_string(&starts)
                .unwrap_or_default()
                .lines()
                .filter_map(|l| l.trim().parse().ok())
                .collect()
        };
        let wait_for = |n: usize, within: Duration| {
            let t = Instant::now();
            while pids().len() < n && t.elapsed() < within {
                std::thread::sleep(Duration::from_millis(100));
            }
            pids().len()
        };
        assert_eq!(status(&name).unwrap(), ServiceState::NotInstalled);
        install(&spec).unwrap();
        assert!(matches!(
            at_place(&plist_path(&name).unwrap()).unwrap(),
            AtPlace::Ours(_)
        ));
        assert_eq!(
            status(&name).unwrap(),
            ServiceState::Installed { enabled: true }
        );
        assert_eq!(foreign(&name).unwrap(), None);
        start(&name).unwrap();
        assert_eq!(wait_for(1, Duration::from_secs(5)), 1, "started");
        // Killed by SIGKILL (as by the out-of-memory killer): started again after launchd's throttle.
        let t = Instant::now();
        // SAFETY: plain call on a pid this test's job wrote.
        unsafe { libc::kill(pids()[0], libc::SIGKILL) };
        assert_eq!(
            wait_for(2, Duration::from_secs(15)),
            2,
            "restarted after kill -9"
        );
        eprintln!("restart after SIGKILL: {:?}", t.elapsed());
        // An exit 0 (an end the supervisor decided) is not restarted: killed once more, it starts, exits 0 and stays ended.
        fs::write(d.join("exit0"), "").unwrap();
        // SAFETY: as above.
        unsafe { libc::kill(pids()[1], libc::SIGKILL) };
        assert_eq!(
            wait_for(3, Duration::from_secs(15)),
            3,
            "restarted once more"
        );
        assert_eq!(
            wait_for(4, Duration::from_secs(15)),
            3,
            "an exit 0 is not restarted"
        );
        // Turned off: `status` says so, `install` turns it on again.
        checked(&["disable", &target(&name)]).unwrap();
        assert_eq!(
            status(&name).unwrap(),
            ServiceState::Installed { enabled: false }
        );
        install(&spec).unwrap();
        assert_eq!(
            status(&name).unwrap(),
            ServiceState::Installed { enabled: true }
        );
        let alive = |f: &str| {
            let pid: i32 = fs::read_to_string(d.join(f))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            // SAFETY: signal 0 only asks whether the process exists.
            (pid, unsafe { libc::kill(pid, 0) } == 0)
        };
        // Started once more, now with the two children, then removed.
        fs::remove_file(d.join("exit0")).unwrap();
        fs::write(d.join("spawn"), "").unwrap();
        start(&name).unwrap();
        let t = Instant::now();
        while !d.join("session").exists() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(200));
        assert!(alive("group").1 && alive("session").1, "children started");
        assert!(remove(&name).unwrap());
        std::thread::sleep(Duration::from_millis(500));
        let (group, session) = (alive("group"), alive("session"));
        eprintln!(
            "after bootout: group child alive {}, own-session child alive {}",
            group.1, session.1
        );
        for (pid, alive) in [group, session] {
            if alive {
                // SAFETY: a child this test's job started.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        assert!(!group.1, "a child in the job's process group ends with it");
        assert_eq!(status(&name).unwrap(), ServiceState::NotInstalled);
        assert!(!remove(&name).unwrap());
        // A job file of the same label made by hand: neither replaced, started nor removed.
        let path = plist_path(&name).unwrap();
        let by_hand = plist(&spec).unwrap().replacen(
            MARKER,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            1,
        );
        fs::write(&path, &by_hand).unwrap();
        assert_eq!(foreign(&name).unwrap(), Some(path.clone()));
        for e in [
            install(&spec).unwrap_err(),
            start(&name).unwrap_err(),
            remove(&name).unwrap_err(),
        ] {
            assert!(
                matches!(crate::service_problem(&e), Some(ServiceProblem::NotOurs(_))),
                "{e}"
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), by_hand);
        assert!(loaded_from(&name).unwrap().is_none());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn f458_macservice_refusal_checks_description() {
        let spec = crate::ServiceSpec {
            name: "agora".into(),
            description: "bad\nline".into(),
            program: "/usr/bin/agora".into(),
            args: vec![],
            env: vec![],
            work_dir: "/tmp".into(),
            restart_supervisor_on_failure: true,
            keep_children_on_stop: false,
        };
        assert!(refusal(&spec).is_some());
        assert!(plist(&spec).is_err());
    }
}
