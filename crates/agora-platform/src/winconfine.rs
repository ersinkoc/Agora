//! Windows agent confinement (ADR-0050): a restricted token with one restricting SID per agent.
//!
//! Windows grants an access to a process with a restricted token only when the normal check **and** the check against the restricting
//! SIDs both pass. The restricting list is this agent's own random SID plus `Everyone` and `Users` (t-817 (b): not the logon SID). The
//! node adds an ACL entry for the agent's SID to exactly the folders the agent may use, so everything the user alone can reach (the
//! profile, the node's keys, another agent's folders, the user's registry hive, the user's other processes) is refused, while system
//! folders that every user can read stay readable. It adds one on the window station and desktop too, which refuse a program that loads
//! user32 without it.
//!
//! The entries (the window station's and desktop's too) are recorded in a ledger file *before* they are added and removed when the agent ends; [`recover_stale`] undoes what a
//! crashed node left behind. The feature stays off ([`enabled`]) until the maintainer switches it on after real-machine checks.

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, FILETIME, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    BuildTrusteeWithSidW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    GetNamedSecurityInfoW, GetSecurityInfo, SetEntriesInAclW, SetNamedSecurityInfoW,
    SetSecurityInfo, EXPLICIT_ACCESS_W, GRANT_ACCESS, REVOKE_ACCESS, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, EqualSid, GetAce, GetSecurityDescriptorControl,
    GetSecurityDescriptorSacl, GetTokenInformation, InitializeSecurityDescriptor, SetFileSecurityW,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetTokenInformation,
    TokenIntegrityLevel, TokenLogonSid, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
    DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE, LABEL_SECURITY_INFORMATION, PSID,
    SECURITY_DESCRIPTOR, SID_AND_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_GROUPS,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_READ_ATTRIBUTES, FILE_TRAVERSE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::{Sandbox, SandboxRefusal};

fn refused(why: SandboxRefusal) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why)
}

/// [`refused`] with the file or folder the check found it at (t-12416), for the refusal the person is shown.
fn refused_at(why: SandboxRefusal, path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        crate::SandboxRefusedAt {
            why,
            path: path.to_path_buf(),
        },
    )
}

/// The switch. Off until the maintainer enables it (ADR-0050 asks for real-machine checks first); `AGORA_WINDOWS_CONFINEMENT=1`
/// turns it on for one run so those checks can be made without a build.
const ENABLED: bool = false;

pub(crate) fn enabled() -> bool {
    ENABLED || std::env::var_os("AGORA_WINDOWS_CONFINEMENT").is_some_and(|v| v == "1")
}

/// `OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE`: the entry covers the folder and everything below it.
const INHERIT_ALL: u32 = 0x3;
const READ_MASK: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
const WRITE_MASK: u32 =
    FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE | FILE_DELETE_CHILD;
/// What a folder above a granted one gets (Amendment B, 3): its attributes can be read (`stat`) and it can be passed through, on that
/// folder only. git `stat`s every folder above a ref it locks. `SYNCHRONIZE` (0x0010_0000) comes with every open.
const ANCESTOR_MASK: u32 = FILE_READ_ATTRIBUTES | FILE_TRAVERSE | 0x0010_0000;
/// `WRITE_OWNER`: needed to set a mandatory label. Granted for a while to the node's logon SID where the user lacks it (Amendment B, 2).
const WRITE_OWNER: u32 = 0x0008_0000;
/// The groups whose *write* grant on an allowed folder is refused before start (Amendment B, 4, decision (A)). Adding
/// `Authenticated Users` (`S-1-5-11`) here is decision (B).
const REFUSED_WRITERS: [&str; 2] = ["S-1-5-32-545", "S-1-1-0"];
/// The SIDs whose write grant on an allowed folder or an owner-listed socket refuses it ([`REFUSED_WRITERS`]): the groups every
/// confined token holds in its restricting list, so a write grant to one of them, once the folder is labelled Low, would open it to
/// every confined agent. Not the logon SID any more (t-3040): the restricting list held it until t-817 (b); since then a confined
/// token passes the restricting check only through its own SID, `Everyone` or `Users`, so a grant to the logon SID alone opens nothing
/// to it (`a_folder_only_the_logon_sid_may_write_is_closed_to_a_confined_token`), and refusing it only blocked starts.
fn refused_writers() -> io::Result<Vec<Sid>> {
    REFUSED_WRITERS
        .iter()
        .map(|s| Sid::from_string(s))
        .collect()
}

/// Access bits that let a group change or add files.
const ANY_WRITE: u32 = 0x2 /* FILE_WRITE_DATA / ADD_FILE */
    | 0x4 /* FILE_APPEND_DATA / ADD_SUBDIRECTORY */
    | 0x40 /* FILE_DELETE_CHILD */
    | 0x0001_0000 /* DELETE */
    | 0x0004_0000 /* WRITE_DAC */
    | WRITE_OWNER
    | 0x1000_0000 /* GENERIC_ALL */
    | 0x4000_0000 /* GENERIC_WRITE */;
/// #898: whether a read grant left out on `path` is said for the first time by this process. The same folders (`System32`, `Program
/// Files`) were said at every confined start; each is now said once, whatever the agent can still read there (that is not decided here).
fn first_time_left_out(path: &Path) -> bool {
    static SAID: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    let said = SAID.get_or_init(Default::default);
    // A poisoned lock only loses the deduplication: say it again rather than never.
    match said.lock() {
        Ok(mut seen) => seen.insert(path.to_path_buf()),
        Err(_) => true,
    }
}
/// For a folder whose label the user cannot set (a data volume's default ACL, Modify through `Authenticated Users` only). `false`, as
/// accepted ADR-0050 Amendment B, decision 2 reads: such a folder is refused before start (`label_failed`). `true` would give the
/// node's logon SID `WRITE_OWNER` there while the label is needed (so a checkout on `D:` works); that path is kept and was measured, but
/// switching it on needs a maintainer-accepted amendment first.
const SELF_GRANT_WRITE_OWNER: bool = false;

fn self_grant_enabled() -> bool {
    SELF_GRANT_WRITE_OWNER
}

/// Whether `p` names a named pipe (`\\.\pipe\...`, also spelled with `/` or `?`), which a confinement never grants (ADR-0083
/// Amendment A).
pub(crate) fn pipe_path(p: &Path) -> bool {
    let s = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

/// Ledger line markers.
const HERE_MARK: &str = "here";
const LABEL_LINE: &str = "#label";
const WO_LINE: &str = "#wo";
/// `#socket\t<path>\t<agent SID>`: the agent's entry on an owner-listed socket file (ADR-0083 Amendment A); `#socketlabel\t<path>`:
/// that file's Low label, shared by the agents given it. Both are changed only through a handle to the socket itself ([`open_socket`]),
/// never by its path, and the lines come after every other line so a ledger an older node reads is undone as before.
const SOCKET_LINE: &str = "#socket";
const SOCKET_LABEL_LINE: &str = "#socketlabel";

fn socket_line(path: &Path, sid: &str) -> String {
    format!("{SOCKET_LINE}\t{}\t{sid}", ledger_path(path))
}

fn socket_label_line(path: &Path) -> String {
    format!("{SOCKET_LABEL_LINE}\t{}", ledger_path(path))
}
/// The owner line of a ledger whose spawn has ended with entries it could not take back: no live process, so it is stale.
const ENDED_OWNER: &str = "#owner\t0\t0";
/// A ledger folder whose name is not valid Unicode is written as this mark followed by its UTF-16 units in hex. A lossy spelling would
/// name a folder that does not exist, and recovery takes a missing folder as gone, so its label and entries would stay for good. No
/// real path starts with `?`, so ledgers written before this read the same.
const WIDE_MARK: &str = "?wide:";

/// A folder as ledger lines spell it.
fn ledger_path(p: &Path) -> std::borrow::Cow<'_, str> {
    use std::os::windows::ffi::OsStrExt;
    match p.to_str() {
        Some(s) => s.into(),
        None => {
            let hex: String = p
                .as_os_str()
                .encode_wide()
                .map(|u| format!("{u:04x}"))
                .collect();
            format!("{WIDE_MARK}{hex}").into()
        }
    }
}

/// The folder a ledger line names (the reverse of [`ledger_path`]).
fn path_from_ledger(s: &str) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    if let Some(hex) = s.strip_prefix(WIDE_MARK) {
        let units: Option<Vec<u16>> = (0..hex.len())
            .step_by(4)
            .map(|i| {
                hex.get(i..i + 4)
                    .and_then(|h| u16::from_str_radix(h, 16).ok())
            })
            .collect();
        if let Some(units) = units {
            return PathBuf::from(std::ffi::OsString::from_wide(&units));
        }
    }
    PathBuf::from(s)
}

fn last_error() -> io::Error {
    // SAFETY: plain call.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// A SID the system allocated, freed on drop.
pub(crate) struct Sid(PSID);

impl Sid {
    pub(crate) fn from_string(s: &str) -> io::Result<Self> {
        let w = wide(std::ffi::OsStr::new(s));
        let mut sid: PSID = null_mut();
        // SAFETY: `w` is a NUL-terminated string; `sid` receives a LocalAlloc'd SID.
        if unsafe { ConvertStringSidToSidW(w.as_ptr(), &mut sid) } == 0 {
            return Err(last_error());
        }
        Ok(Self(sid))
    }

    fn bytes(&self) -> &[u8] {
        use windows_sys::Win32::Security::GetLengthSid;
        // SAFETY: the conversion allocated a valid SID that lives for this borrow.
        unsafe { std::slice::from_raw_parts(self.0.cast(), GetLengthSid(self.0) as usize) }
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSidToSidW and freed once.
        unsafe { LocalFree(self.0) };
    }
}

pub(crate) struct Token(pub(crate) HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// A fresh SID that belongs to nothing else: four random 32-bit numbers below the domain authority.
pub(crate) fn random_sid_string() -> io::Result<String> {
    let n = random_numbers()?;
    Ok(format!("S-1-5-21-{}-{}-{}-{}", n[0], n[1], n[2], n[3]))
}

pub(crate) fn random_numbers() -> io::Result<[u32; 4]> {
    let mut n = [0u32; 4];
    // SAFETY: a 16-byte buffer and the system RNG.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            n.as_mut_ptr().cast(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(io::Error::other("no random numbers"));
    }
    Ok(n)
}

/// Adds (`grant`) or removes the SID's entry on `path`'s DACL.
fn change_acl(path: &Path, sid: PSID, mask: u32, grant: bool) -> io::Result<()> {
    let name = wide(path.as_os_str());
    let mut dacl = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: a NUL-terminated path; the out pointers receive memory we free below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    // SAFETY: an all-zero EXPLICIT_ACCESS_W is a valid start.
    let mut access: EXPLICIT_ACCESS_W = unsafe { std::mem::zeroed() };
    access.grfAccessPermissions = mask;
    access.grfAccessMode = if grant { GRANT_ACCESS } else { REVOKE_ACCESS };
    access.grfInheritance = INHERIT_ALL;
    // SAFETY: `sid` is a valid SID that outlives the call.
    unsafe { BuildTrusteeWithSidW(&mut access.Trustee, sid) };
    let mut new_acl = null_mut();
    // SAFETY: one entry, the existing DACL (kept alive by `descriptor`).
    let err = unsafe { SetEntriesInAclW(1, &access, dacl, &mut new_acl) };
    let result = if err != 0 {
        Err(io::Error::from_raw_os_error(err as i32))
    } else {
        // SAFETY: a NUL-terminated path and a valid ACL.
        let err = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr().cast_mut(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new_acl,
                null(),
            )
        };
        if err == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(err as i32))
        }
    };
    // SAFETY: both were allocated by the calls above and are freed once.
    unsafe {
        if !new_acl.is_null() {
            LocalFree(new_acl.cast());
        }
        LocalFree(descriptor);
    }
    result
}

/// The plain files directly in `dir` (not folders, links or other reparse points), in no particular order.
fn direct_files(dir: &Path) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            std::fs::symlink_metadata(e.path()).is_ok_and(|m| {
                m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            })
        })
        .map(|e| e.path())
        .collect()
}

/// The folders above `paths`, without the drive root and without the paths themselves, each once.
fn ancestors_of(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        for a in p.ancestors().skip(1) {
            if a.parent().is_none() || a.as_os_str().is_empty() {
                continue;
            }
            let a = a.to_path_buf();
            if !paths.contains(&a) && !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}

/// Adds (`grant`) or removes the SID's entry on `path` itself, not inherited, written with `SetFileSecurityW`, which does not walk
/// the folder's children. The descriptor keeps the folder's own DACL control bits (`SE_DACL_AUTO_INHERITED`, `SE_DACL_PROTECTED`),
/// so the folder's inheritance state is unchanged.
fn change_acl_here(path: &Path, sid: PSID, mask: u32, grant: bool) -> io::Result<()> {
    let name = wide(path.as_os_str());
    let mut dacl = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: a NUL-terminated path; the out pointers receive memory we free below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    // SAFETY: an all-zero EXPLICIT_ACCESS_W is a valid start.
    let mut access: EXPLICIT_ACCESS_W = unsafe { std::mem::zeroed() };
    access.grfAccessPermissions = mask;
    access.grfAccessMode = if grant { GRANT_ACCESS } else { REVOKE_ACCESS };
    access.grfInheritance = 0;
    // SAFETY: `sid` is a valid SID that outlives the call.
    unsafe { BuildTrusteeWithSidW(&mut access.Trustee, sid) };
    let mut new_acl = null_mut();
    // SAFETY: one entry, the existing DACL (kept alive by `descriptor`).
    let err = unsafe { SetEntriesInAclW(1, &access, dacl, &mut new_acl) };
    let result = if err != 0 {
        Err(io::Error::from_raw_os_error(err as i32))
    } else {
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: `descriptor` is a valid descriptor from the call above.
        unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) };
        // SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED | SE_DACL_PROTECTED
        let keep = 0x0100 | 0x0400 | 0x1000;
        // SAFETY: an all-zero descriptor is initialized by the call before use.
        let mut sd: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
        let sd_ptr = (&mut sd as *mut SECURITY_DESCRIPTOR).cast();
        // SAFETY: `sd` lives until the end of this block; `new_acl` stays valid until freed below.
        let ok = unsafe {
            InitializeSecurityDescriptor(sd_ptr, 1) != 0
                && SetSecurityDescriptorDacl(sd_ptr, 1, new_acl, 0) != 0
                && SetSecurityDescriptorControl(sd_ptr, keep, control & keep) != 0
                && SetFileSecurityW(name.as_ptr(), DACL_SECURITY_INFORMATION, sd_ptr) != 0
        };
        if ok {
            Ok(())
        } else {
            Err(last_error())
        }
    };
    // SAFETY: both were allocated by the calls above and are freed once.
    unsafe {
        if !new_acl.is_null() {
            LocalFree(new_acl.cast());
        }
        LocalFree(descriptor);
    }
    result
}

/// The logon SID of this process's token (the node's), as owned bytes.
struct LogonSid(Vec<u8>);

impl LogonSid {
    fn of_this_process() -> io::Result<Self> {
        let mut own: HANDLE = null_mut();
        // SAFETY: the pseudo handle of this process and an out pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut own) } == 0 {
            return Err(last_error());
        }
        let own = Token(own);
        let mut needed = 0u32;
        // SAFETY: the documented size query.
        unsafe { GetTokenInformation(own.0, TokenLogonSid, null_mut(), 0, &mut needed) };
        let mut buf = vec![0u8; (needed as usize).max(16)];
        // SAFETY: `buf` is `needed` bytes.
        if unsafe {
            GetTokenInformation(
                own.0,
                TokenLogonSid,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(last_error());
        }
        // SAFETY: a TOKEN_GROUPS at the start of `buf`.
        let groups = unsafe { &*(buf.as_ptr().cast::<TOKEN_GROUPS>()) };
        if groups.GroupCount == 0 {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        Ok(Self(buf))
    }

    fn psid(&self) -> PSID {
        // SAFETY: checked in `of_this_process`: one group, whose SID points into `self.0`.
        unsafe { (*(self.0.as_ptr().cast::<TOKEN_GROUPS>())).Groups[0].Sid }
    }

    /// `S-1-5-5-x-y`, for the ledger: after a reboot the node runs in another logon session, and recovery must undo the old one's grant.
    fn text(&self) -> io::Result<String> {
        let mut s: *mut u16 = null_mut();
        // SAFETY: a valid SID and an out pointer to a LocalAlloc'd string.
        if unsafe { ConvertSidToStringSidW(self.psid(), &mut s) } == 0 {
            return Err(last_error());
        }
        // SAFETY: a NUL-terminated string from the call above.
        let len = (0..).take_while(|&i| unsafe { *s.add(i) } != 0).count();
        // SAFETY: `len` u16s are valid at `s`.
        let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(s, len) });
        // SAFETY: allocated by ConvertSidToStringSidW.
        unsafe { LocalFree(s.cast()) };
        Ok(text)
    }
}

/// Puts (`low`) or removes the inheritable Low mandatory label (no write up) on `path`. Windows passes it on to the files below.
fn set_low_label(path: &Path, low: bool) -> io::Result<()> {
    let sddl: &std::ffi::OsStr = if low {
        "S:(ML;OICI;NW;;;LW)".as_ref()
    } else {
        "S:".as_ref()
    };
    let mut sd = null_mut();
    // SAFETY: a valid NUL-terminated string and an out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    let (mut present, mut defaulted, mut sacl) = (0i32, 0i32, null_mut::<ACL>());
    // SAFETY: `sd` is valid until freed below.
    unsafe { GetSecurityDescriptorSacl(sd, &mut present, &mut sacl, &mut defaulted) };
    let name = wide(path.as_os_str());
    // SAFETY: a NUL-terminated path and a valid (possibly empty) SACL.
    let err = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr().cast_mut(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null(),
            sacl,
        )
    };
    // SAFETY: allocated by the conversion above.
    unsafe { LocalFree(sd) };
    if err == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(err as i32))
    }
}

/// Whether `path` carries an explicit (not inherited) *Low* mandatory label: what Windows gives an object a Low process creates where no
/// label is inherited.
fn has_explicit_low_label(path: &Path) -> bool {
    let name = wide(path.as_os_str());
    let (mut sacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a NUL-terminated path; out pointers freed below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sacl,
            &mut descriptor,
        )
    };
    let mut found = false;
    if err == 0 && !sacl.is_null() {
        if let Ok(low) = Sid::from_string("S-1-16-4096") {
            // SAFETY: a valid ACL from the call above.
            let count = unsafe { (*sacl).AceCount };
            for i in 0..u32::from(count) {
                let mut ace = null_mut();
                // SAFETY: index within AceCount.
                if unsafe { GetAce(sacl, i, &mut ace) } == 0 {
                    continue;
                }
                // SAFETY: every ACE starts with an ACE_HEADER; a mandatory label ACE (type 0x11) has the ACCESS_ALLOWED_ACE layout.
                let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
                if header.AceType != 0x11 || header.AceFlags & 0x10 != 0 {
                    continue;
                }
                // SAFETY: as above.
                let label = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
                let sid: PSID = (&label.SidStart as *const u32).cast_mut().cast();
                // SAFETY: both are valid SIDs.
                if unsafe { EqualSid(sid, low.0) } != 0 {
                    found = true;
                }
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor) };
    }
    found
}

/// Whether the kernel object behind `handle` (opened with `READ_CONTROL`) carries a mandatory label below Medium: what Windows gives
/// an object a Low process (a confined agent) creates, and what such a process cannot raise. `true` too when the label cannot be read, so
/// a caller that trusts only an object of this user's level trusts nothing it could not check. M2.6: a stop event a confined agent made
/// under another process's name is refused this way (`windows::request_stop`).
pub(crate) fn kernel_object_labelled_below_medium(handle: HANDLE) -> bool {
    use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows_sys::Win32::Security::{GetSidSubAuthority, GetSidSubAuthorityCount};
    let (mut sacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a live handle; out pointers freed below.
    let err = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sacl,
            &mut descriptor,
        )
    };
    let mut below = err != 0;
    if err == 0 && !sacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*sacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(sacl, i, &mut ace) } == 0 {
                below = true;
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER; a mandatory label ACE (type 0x11) has the ACCESS_ALLOWED_ACE layout.
            let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
            if header.AceType != 0x11 {
                continue;
            }
            // SAFETY: as above.
            let label = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
            let sid: PSID = (&label.SidStart as *const u32).cast_mut().cast();
            // SAFETY: a valid SID; its last sub-authority is the integrity level (0x2000 Medium).
            let rid = unsafe {
                let n = *GetSidSubAuthorityCount(sid);
                if n == 0 {
                    0
                } else {
                    *GetSidSubAuthority(sid, u32::from(n) - 1)
                }
            };
            if rid < 0x2000 {
                below = true;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(descriptor) };
    }
    below
}

/// Removes the explicit Low labels below `root` one object at a time (`SetFileSecurityW`, no walk of its own). Called after the folder's
/// own label is gone: anything a Low agent created where no label was inherited got an explicit one, which taking back the folder's label
/// does not reach, and which would leave it writable to later Low processes.
fn clear_explicit_low_labels(root: &Path) -> bool {
    // An empty SACL: no label, so the object is Medium again (or inherits what is above it).
    let mut acl_buf = [0u32; 4];
    let acl = acl_buf.as_mut_ptr().cast::<ACL>();
    // SAFETY: an all-zero descriptor is initialized by the call below before use.
    let mut sd: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let sd_ptr = (&mut sd as *mut SECURITY_DESCRIPTOR).cast();
    // SAFETY: a 16-byte buffer holds an empty ACL; `acl_buf` and `sd` outlive every use below.
    let ready = unsafe {
        windows_sys::Win32::Security::InitializeAcl(acl, 16, 2) != 0
            && InitializeSecurityDescriptor(sd_ptr, 1) != 0
            && windows_sys::Win32::Security::SetSecurityDescriptorSacl(sd_ptr, 1, acl, 0) != 0
    };
    if !ready {
        return false;
    }
    let mut clean = true;
    let mut stack = vec![root.to_path_buf()];
    while let Some(p) = stack.pop() {
        if p != root && has_explicit_low_label(&p) {
            let name = wide(p.as_os_str());
            // SAFETY: a NUL-terminated path and the descriptor built above.
            if unsafe { SetFileSecurityW(name.as_ptr(), LABEL_SECURITY_INFORMATION, sd_ptr) } == 0 {
                clean = false;
            }
        }
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() && !meta.file_type().is_symlink() {
            if let Ok(entries) = std::fs::read_dir(&p) {
                stack.extend(entries.flatten().map(|e| e.path()));
            }
        }
    }
    clean
}

/// Takes the Low label of an allowed folder back, and the explicit Low labels below it. A folder whose own label was never set (the
/// start was refused on it, or failed before) has nothing of its own to undo: removing a label it does not carry would need the very
/// `WRITE_OWNER` that may be missing, and would keep its ledger forever.
fn take_label_back(path: &Path) -> bool {
    if has_explicit_low_label(path) && set_low_label(path, false).is_err() {
        return false;
    }
    clear_explicit_low_labels(path)
}

/// Whether `path` carries an explicit (not inherited) mandatory label already.
fn has_explicit_label(path: &Path) -> bool {
    let name = wide(path.as_os_str());
    let (mut sacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a NUL-terminated path; out pointers freed below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sacl,
            &mut descriptor,
        )
    };
    let mut explicit = false;
    if err == 0 && !sacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*sacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(sacl, i, &mut ace) } != 0 {
                // SAFETY: every ACE starts with an ACE_HEADER; INHERITED_ACE is 0x10.
                let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
                if header.AceFlags & 0x10 == 0 {
                    explicit = true;
                }
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor) };
    }
    explicit
}

/// Folders below a worktree whose hard links are made on purpose and are not checked for them (#571): package stores link every
/// package file into `node_modules` (pnpm: about 85 % of a checkout's files), and git hard-links objects in a `--local` clone.
const LINKS_NOT_CHECKED: &[&str] = &["node_modules", "target", ".git"];

/// Whether `path` is a regular file with more than one name (a hard link): asked of a handle opened for its attributes only, without
/// following a link, so nothing is read.
fn has_other_names(path: &Path) -> io::Result<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let (links, reparse) = crate::windows::link_facts(&file)?;
    Ok(!reparse && links > 1)
}

/// `IO_REPARSE_TAG_AF_UNIX`: the reparse tag Windows gives an AF_UNIX socket file.
const IO_REPARSE_TAG_AF_UNIX: u32 = 0x8000_0023;

/// Whether the open `file` is an AF_UNIX socket file itself (a reparse point tagged `IO_REPARSE_TAG_AF_UNIX`), asked of the handle.
fn is_af_unix(file: &std::fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_TAG_INFO,
    };
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut info: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: a live handle owned by `file`, and an out-buffer of the size given.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle() as HANDLE,
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    ok != 0
        && info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && info.ReparseTag == IO_REPARSE_TAG_AF_UNIX
}

/// Whether `meta` (of a file opened without following it) is a reparse point of any kind.
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// `path` opened as itself, never followed (a link or junction there is opened, not its target), with `access`.
fn open_unfollowed(path: &Path, access: u32) -> Option<std::fs::File> {
    open_unfollowed_or_why(path, access).ok()
}

/// [`open_unfollowed`] with the reason it could not open: a take-back tells "gone" (not found, its drive there) from "cannot reach it
/// now" (access denied, held without sharing, a drive that is away), agent-305's M2 of the F517902 read.
fn open_unfollowed_or_why(path: &Path, access: u32) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    std::fs::OpenOptions::new()
        .access_mode(access)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// Whether a socket that could not be opened (`e`) is gone: not found, with its drive or share there ([`folder_place`]). Anything else
/// is not done: its entry and label may still be on it.
fn socket_gone(path: &Path, e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound && folder_place(path) == FolderPlace::Gone
}

/// What an owner-listed socket file gets (ADR-0083 Amendment A): only what a connection asks for, `FILE_WRITE_DATA` and `SYNCHRONIZE`
/// (measured on WHITE: the connection works with these two). No `DELETE`, so the agent cannot remove or replace the socket, and no
/// `FILE_WRITE_ATTRIBUTES` or `FILE_WRITE_EA`: a user's own process strips the socket's reparse tag with `fsutil reparsepoint delete`,
/// and the take-back must find the socket as it left it.
const SOCKET_MASK: u32 = 0x2 /* FILE_WRITE_DATA */ | 0x0010_0000 /* SYNCHRONIZE */;
/// `READ_CONTROL | WRITE_DAC | WRITE_OWNER` (the label needs `WRITE_OWNER`) and the attributes, to check and change a socket file's
/// security through one handle.
const SOCKET_HANDLE_ACCESS: u32 = 0x0002_0000 | 0x0004_0000 | WRITE_OWNER | FILE_READ_ATTRIBUTES;

/// The AF_UNIX socket file at `path`, opened as itself for changing its DACL and label, or `None` when `path` is not one now (also when
/// it was swapped for a link or a junction). Every change to an owner-listed socket goes through such a handle, never through the path
/// again: a name swapped after the check reaches nothing, and nothing is ever walked as a tree.
fn open_socket(path: &Path) -> Option<std::fs::File> {
    open_unfollowed(path, SOCKET_HANDLE_ACCESS).filter(is_af_unix)
}

/// What the socket's DACL says, asked of its handle: whether `Users` or `Everyone` may write it (or it has no DACL at all), and whether
/// `sid` has an entry of its own there. `None` when the DACL cannot be read.
fn socket_dacl_facts(file: &std::fs::File, sid: PSID) -> Option<(bool, bool)> {
    use std::os::windows::io::AsRawHandle;
    let refused = refused_writers().ok()?;
    let (mut dacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a live handle; out pointers freed below.
    let err = unsafe {
        GetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if err != 0 {
        return None;
    }
    let (mut broad, mut own) = (dacl.is_null(), false);
    if !dacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*dacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
            // An allow entry (type 0) that applies to this object (not INHERIT_ONLY, 0x08).
            if header.AceType != 0 || header.AceFlags & 0x08 != 0 {
                continue;
            }
            // SAFETY: type 0 is an ACCESS_ALLOWED_ACE; its SID starts at `SidStart`.
            let allowed = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
            let ace_sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
            // SAFETY: valid SIDs.
            if allowed.Mask & ANY_WRITE != 0
                && refused
                    .iter()
                    .any(|s| unsafe { EqualSid(ace_sid, s.0) } != 0)
            {
                broad = true;
            }
            // SAFETY: valid SIDs. INHERITED_ACE is 0x10.
            if header.AceFlags & 0x10 == 0 && unsafe { EqualSid(ace_sid, sid) } != 0 {
                own = true;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(descriptor) };
    }
    Some((broad, own))
}

/// Whether the socket carries a mandatory label of its own (not inherited), asked of its handle; `None` when it cannot be read.
fn socket_has_explicit_label(file: &std::fs::File) -> Option<bool> {
    use std::os::windows::io::AsRawHandle;
    let (mut sacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a live handle; out pointers freed below.
    let err = unsafe {
        GetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sacl,
            &mut descriptor,
        )
    };
    if err != 0 {
        return None;
    }
    let mut explicit = false;
    if !sacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*sacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount; every ACE starts with an ACE_HEADER; INHERITED_ACE is 0x10.
            if unsafe { GetAce(sacl, i, &mut ace) } != 0
                && unsafe { &*(ace.cast::<ACE_HEADER>()) }.AceFlags & 0x10 == 0
            {
                explicit = true;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(descriptor) };
    }
    Some(explicit)
}

/// Update one validated object by its held handle. The caller must durably
/// record the object IDs before applying any grants.
#[allow(dead_code)] // The grant is dormant until the confined launch path is wired.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HookAclOp {
    CheckGrant,
    Grant,
    Cleanup,
}

/// Open the one journal shared by launches of confined Windows agents on this
/// node. Its parent is in the protected node home and it is separate from the
/// settings tree and from every allowed workspace.
#[allow(dead_code)]
struct HookGrantJournal {
    path: PathBuf,
    _directory: std::fs::File,
    _lock: std::fs::File,
}

#[allow(dead_code)]
impl HookGrantJournal {
    fn lock(directory: &Path) -> io::Result<Self> {
        let held = crate::windows::hold_hook_journal(directory)?;
        let lock = crate::open_lock_private(&directory.join("hook-settings.lock"))?;
        lock.lock()?;
        Ok(Self {
            path: directory.to_owned(),
            _directory: held,
            _lock: lock,
        })
    }

    fn record_path(&self, sid: &str) -> PathBuf {
        self.path.join(format!("{sid}.hook-grant"))
    }

    fn read(&self, sid: &str) -> io::Result<Option<crate::hook_grant_record::Record>> {
        use crate::hook_grant_record::{Record, MAX_BYTES};
        let path = self.record_path(sid);
        let bytes = match crate::read_private_file(&path, MAX_BYTES) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let text = std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        let record = Record::decode(text)?;
        if record.sid != sid {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(record))
    }

    fn write(&self, record: &crate::hook_grant_record::Record) -> io::Result<()> {
        crate::write_private_durable(&self.record_path(&record.sid), record.encode()?.as_bytes())
    }

    fn clear(&self, sid: &str) -> io::Result<()> {
        std::fs::remove_file(self.record_path(sid))
    }
}

#[allow(dead_code)]
struct HookSettingsGrant {
    journal_dir: PathBuf,
    record: crate::hook_grant_record::Record,
    objects: crate::windows::HookSettingsHandles,
    job: std::sync::Arc<std::os::windows::io::OwnedHandle>,
}

#[allow(dead_code)]
impl HookSettingsGrant {
    /// The caller has assigned the still-suspended child to this launch's
    /// dedicated job. Resume the child only after success. On error, end that
    /// job before any fallback and use a fresh SID for the fallback. The node
    /// alone can assign a process to the job and dedicates it to this launch.
    fn install(
        root: &crate::windows::HookSettingsRoot,
        journal_dir: &Path,
        names: Vec<String>,
        sid_text: &str,
        process: std::os::windows::io::BorrowedHandle<'_>,
        job: std::sync::Arc<std::os::windows::io::OwnedHandle>,
    ) -> io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        // t-10581 S2: this process holds the job; once it is gone, so is the job (the sweep's proof).
        // SAFETY: the pseudo handle of this process.
        let holder_start =
            start_time(unsafe { GetCurrentProcess() }).ok_or(io::ErrorKind::InvalidData)?;
        let (record, objects) = install_record(
            root,
            journal_dir,
            names,
            sid_text,
            process.as_raw_handle(),
            job.as_raw_handle(),
            (std::process::id(), holder_start),
        )?;
        Ok(Self {
            journal_dir: journal_dir.to_owned(),
            record,
            objects,
            job,
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        let job = self.job.as_raw_handle();
        finish_record(&self.journal_dir, &self.record, &self.objects, || {
            Ok(hook_job_active_processes(job)? == 0)
        })
    }
}

/// The grant of `names` for `sid_text` (the body of [`HookSettingsGrant::install`]): `job` must hold exactly the still suspended
/// `process` (`check_hook_job`), and the record names `holder` (pid, creation time) as the process that holds the job: the node itself
/// for its own start, the terminal holder for a kept one (t-11636 slice 4b), whose end the startup sweep takes as the job's end.
fn install_record(
    root: &crate::windows::HookSettingsRoot,
    journal_dir: &Path,
    names: Vec<String>,
    sid_text: &str,
    process: HANDLE,
    job: HANDLE,
    holder: (u32, u64),
) -> io::Result<(
    crate::hook_grant_record::Record,
    crate::windows::HookSettingsHandles,
)> {
    use crate::hook_grant_record::{valid_sid, Record};
    if !valid_sid(sid_text) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    check_hook_job(job, process)?;
    let sid = Sid::from_string(sid_text)?;
    let journal = HookGrantJournal::lock(journal_dir)?;
    if let Some(previous) = journal.read(sid_text)? {
        // A missing process or closed job handle is not proof of job end.
        if !previous.job_ended {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let objects = hold_recorded_hook_settings(root, &previous.names)?;
        cleanup_hook_settings(&previous, &sid, &objects)?;
    }

    let objects = hold_recorded_hook_settings(root, &names)?;
    let launch = random_numbers()?
        .into_iter()
        .fold(0u128, |value, part| (value << 32) | u128::from(part));
    let record = Record {
        sid: sid_text.to_owned(),
        launch,
        job_ended: false,
        holder: Some(holder),
        names,
        objects: hook_object_ids(&objects),
    };
    for (object, directory) in hook_objects(&objects) {
        change_hook_acl(object, &sid, directory, HookAclOp::CheckGrant)?;
    }
    // Keep the journal locked across preflight, durable intent and DACL
    // writes. Another node process updating an ancestor uses this lock too.
    journal.write(&record)?;
    let applied = crate::hook_acl::apply(hook_objects(&objects), |(object, directory), grant| {
        let operation = if grant {
            HookAclOp::Grant
        } else {
            HookAclOp::Cleanup
        };
        change_hook_acl(object, &sid, directory, operation)
    });
    if let Err(failure) = applied {
        if failure.rollback_complete {
            for (object, directory) in hook_objects(&objects) {
                change_hook_acl(object, &sid, directory, HookAclOp::CheckGrant)?;
            }
            journal.clear(sid_text)?;
        }
        return Err(failure.error);
    }
    Ok((record, objects))
}

/// The take-back of a grant (the body of [`HookSettingsGrant::finish`]): only the same launch's record over the same objects, and only
/// once `over` proves its job has no process left (`WouldBlock` while it has). The mark is written before anything changes.
fn finish_record(
    journal_dir: &Path,
    record: &crate::hook_grant_record::Record,
    objects: &crate::windows::HookSettingsHandles,
    over: impl FnOnce() -> io::Result<bool>,
) -> io::Result<()> {
    let journal = HookGrantJournal::lock(journal_dir)?;
    let mut current = journal.read(&record.sid)?.ok_or(io::ErrorKind::NotFound)?;
    if current.launch != record.launch || current.objects != record.objects {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if !over()? {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    current.job_ended = true;
    // An interruption after this point can safely retry cleanup, provided
    // all of the recorded object identities still match.
    journal.write(&current)?;
    let sid = Sid::from_string(&current.sid)?;
    cleanup_hook_settings(&current, &sid, objects)?;
    journal.clear(&current.sid)
}

/// t-11636 slice 4b (ADR-0160 Amendment C decision 4, ADR-0050 Amendment D): the hook settings grant of a kept start, whose job the
/// terminal holder made and holds. Its journal record is version 2 with the holder (pid, creation time) as the job's holder, so every
/// node's startup sweep keeps it while the holder runs and takes it back once the holder is gone, when the job (kill-on-close, the
/// holder's alone once the node closed its copy) has ended with it. A node from before record version 2 cannot read it and keeps it
/// too. It keeps no job handle (agent-249's S1 N4) and its drop changes nothing: a node that stops leaves the grant to the agent it
/// keeps. [`Self::take_back`] is the node's own take-back once the agent ended, proven through the job's recorded name.
pub(crate) struct KeptStartGrant {
    journal_dir: PathBuf,
    record: crate::hook_grant_record::Record,
    objects: crate::windows::HookSettingsHandles,
    job_name: String,
}

/// t-11636 slice 4b: [`grant_hook_settings`] for a kept start. `process` and `job` are the node's query-only copies of the suspended
/// agent and its job (`check_hook_job` needs no more), checked by kind already; `holder` is the terminal holder (the link's pinned pid
/// and start time); `job_name` the kept job's name from `SpawnedKept`. The caller keeps the agent suspended until this succeeded, and
/// on an error ends the start through the holder (`Stop`), never through the job: its copy cannot end it.
pub(crate) fn grant_hook_settings_kept(
    sid_text: &str,
    request: &crate::HookSettings,
    process: HANDLE,
    job: HANDLE,
    holder: (u32, u64),
    job_name: &str,
) -> io::Result<KeptStartGrant> {
    let (_parent, root) = hook_settings_root(request)?;
    let (record, objects) = install_record(
        &root,
        &request.journal,
        request.names.clone(),
        sid_text,
        process,
        job,
        holder,
    )?;
    Ok(KeptStartGrant {
        journal_dir: request.journal.clone(),
        record,
        objects,
        job_name: job_name.to_owned(),
    })
}

impl KeptStartGrant {
    /// The node's take-back once the kept agent ended while it runs (agent-249's S4b point 4): only when the job is proven over by
    /// [`kept_job_state`]; `WouldBlock` while a process is left in it (a child that outlived the agent: asked again later), and the
    /// kind that stopped the reading when it cannot be told (`PermissionDenied`, `InvalidData` for a job that is not a kept one): the
    /// grant stays then, for the sweep at the holder's end. Only `WouldBlock` is worth asking again: every other kind, `PermissionDenied`
    /// included (which also answers a record that no longer matches), means the node gives up and leaves the grant to the sweep.
    pub(crate) fn take_back(&self) -> io::Result<()> {
        finish_record(
            &self.journal_dir,
            &self.record,
            &self.objects,
            || match kept_job_state(&self.job_name) {
                KeptJobState::Ended => Ok(true),
                KeptJobState::Running => Ok(false),
                KeptJobState::Unknown(kind) => Err(io::Error::new(kind, "kept job")),
            },
        )
    }
}

/// What the node can tell of a kept job by its recorded name ([`kept_job_state`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum KeptJobState {
    /// No object has the name (the holder let the job go, so it ended), or ours has no process left.
    Ended,
    /// Ours, with a process in it.
    Running,
    /// Cannot be told: the open failed otherwise than "not found" (denied, for one), or the object under the name is not a kept job.
    Unknown(io::ErrorKind),
}

/// t-11636 slice 4b (agent-249's read of the 4b plan): whether the kept job named `name` is over, opened by that name with
/// `JOB_OBJECT_QUERY` (the node holds no handle to it). The proof is in two parts:
/// - **The name is gone** (`ERROR_FILE_NOT_FOUND` or `ERROR_PATH_NOT_FOUND`): a named job exists while any handle to it is open, and
///   the holder holds ours until it lets the job go, which a kill-on-close job does not survive. Any other failure (denied, for one,
///   which a squatter's job under the name could give) tells nothing: `Unknown`, and the grant stays.
/// - **The object under the name is plausibly ours** (kill-on-close, no breakaway, as decision 2 and decision 5 read it) **and has no
///   process left**. Different limits: `Unknown`. A job made under the name after ours ended is the only other way to read 0 here, and
///   taking the grant back then is harmless: it names a random SID no running token holds (ADR-0050 decision 5).
#[allow(dead_code)]
pub(crate) fn kept_job_state(name: &str) -> KeptJobState {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows_sys::Win32::System::JobObjects::{
        JobObjectExtendedLimitInformation, OpenJobObjectW, QueryInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    /// `JOB_OBJECT_QUERY` (winnt.h).
    const JOB_OBJECT_QUERY: u32 = 0x0004;
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated name; the handle is owned below.
    let job = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, wide.as_ptr()) };
    if job.is_null() {
        let e = last_error();
        return match e.raw_os_error().map(|c| c as u32) {
            Some(ERROR_FILE_NOT_FOUND) | Some(ERROR_PATH_NOT_FOUND) => KeptJobState::Ended,
            _ => KeptJobState::Unknown(e.kind()),
        };
    }
    let job = crate::conpty::Handle(job);
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: a live job handle with JOB_OBJECT_QUERY and the structure of this information class.
    if unsafe {
        QueryInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
            null_mut(),
        )
    } == 0
    {
        return KeptJobState::Unknown(last_error().kind());
    }
    let flags = info.BasicLimitInformation.LimitFlags;
    if flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE == 0
        || flags & (JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK) != 0
    {
        return KeptJobState::Unknown(io::ErrorKind::InvalidData);
    }
    match hook_job_active_processes(job.0) {
        Ok(0) => KeptJobState::Ended,
        Ok(_) => KeptJobState::Running,
        Err(e) => KeptJobState::Unknown(e.kind()),
    }
}

/// ADR-0050 Amendment D (t-10581): a confined run's hook settings grant while its job lives. Dropped with the run's terminal: it ends
/// the job at once (the grant holds a handle of its own to it, so closing the terminal's handle no longer ends it by itself), then, on a
/// thread of its own so a drop under a caller's lock never waits, waits until no process is left in it and takes the grant back by the
/// held handles. Anything that cannot be proven or undone keeps its journal record, so that SID gets no new grant until a later sweep
/// proves the job ended. A confined Windows run is always the node's own terminal (the holder starts none, `ConfinedStart`), so this is
/// dropped only when the run itself ends.
pub(crate) struct HookGrantLive(Option<HookSettingsGrant>);

impl Drop for HookGrantLive {
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        let Some(mut grant) = self.0.take() else {
            return;
        };
        // SAFETY: a live job handle this grant owns.
        unsafe { TerminateJobObject(grant.job.as_raw_handle(), 1) };
        let ended = move || {
            let job = grant.job.as_raw_handle();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while matches!(hook_job_active_processes(job), Ok(n) if n > 0)
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if let Err(e) = grant.finish() {
                // Operational log, not UI text: the record stays, and the run's SID gets no new settings grant until it is proven over.
                eprintln!(
                    "agora-platform: confinement: hook settings grant of {} kept: {e}",
                    grant.record.sid
                );
            }
        };
        // No thread to be had: the record stays (fail closed) rather than wait here.
        let _ = std::thread::Builder::new()
            .name("agora-hook-grant-end".into())
            .spawn(ended);
    }
}

/// t-10581 S2: whether the process that holds a grant's job may still run: same pid, same creation time, not exited. A process this
/// user may not open is never taken for gone (fail closed: its record is kept).
fn holder_alive(pid: u32, start: u64) -> bool {
    use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
    // SAFETY: opening a process for a limited query; the handle is closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        // SAFETY: plain call right after the failed one.
        return unsafe { GetLastError() } != ERROR_INVALID_PARAMETER;
    }
    let mut code = 0u32;
    // SAFETY: a live handle and an out value.
    let running = unsafe { GetExitCodeProcess(handle, &mut code) } != 0 && code == 259;
    let same = start_time(handle) == Some(start);
    // SAFETY: opened above and closed once.
    unsafe { CloseHandle(handle) };
    running && same
}

/// t-10581 S3: the records the journal in `journal_dir` keeps, for `agora doctor`, read without its lock (a record is written whole,
/// through a rename) and changing nothing.
pub(crate) fn hook_grants_kept(journal_dir: &Path) -> Vec<crate::KeptHookGrant> {
    use crate::hook_grant_record::{Record, MAX_BYTES};
    let Ok(entries) = std::fs::read_dir(journal_dir) else {
        return Vec::new();
    };
    let mut kept: Vec<crate::KeptHookGrant> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name();
            let sid = name.to_str()?.strip_suffix(".hook-grant")?.to_owned();
            let record = crate::read_private_file(&e.path(), MAX_BYTES)
                .ok()
                .and_then(|bytes| Record::decode(std::str::from_utf8(&bytes).ok()?).ok())
                .filter(|r| r.sid == sid);
            let (holder, reason) = match &record {
                None => (None, "unreadable"),
                Some(r) if r.job_ended => (None, "objects-changed"),
                Some(Record { holder: None, .. }) => (None, "version-1"),
                Some(Record {
                    holder: Some((pid, start)),
                    ..
                }) if holder_alive(*pid, *start) => (Some(*pid), "holder-running"),
                Some(Record {
                    holder: Some((pid, _)),
                    ..
                }) => (Some(*pid), "awaiting-sweep"),
            };
            Some(crate::KeptHookGrant {
                sid,
                holder,
                reason,
            })
        })
        .collect();
    kept.sort_by(|a, b| a.sid.cmp(&b.sid));
    kept
}

/// t-10581 S2 (ADR-0050 Amendment D): the startup sweep of the hook settings grant journal in `journal_dir`, for the hooks folder
/// `root`. A record whose job is proven over (marked ended, or its holding process gone: [`holder_alive`]) has exactly its recorded
/// entries taken back from the objects that still are the recorded ones, and is removed; the mark is written before anything changes,
/// so a crash in between leaves a record the next sweep takes back. Everything else is kept unchanged: a live grant of this process or
/// another, a version 1 record still pending, a record that cannot be read, an object replaced or gone. A kept record keeps its SID
/// from a new grant (`install` refuses a pending one). Each record is one operational log line.
pub(crate) fn sweep_hook_grants(root: &Path, journal_dir: &Path) -> io::Result<crate::HookSweep> {
    let mut sweep = crate::HookSweep::default();
    if !journal_dir.exists() {
        return Ok(sweep);
    }
    let journal = HookGrantJournal::lock(journal_dir)?;
    let mut sids: Vec<String> = std::fs::read_dir(journal_dir)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".hook-grant")
                .map(str::to_owned)
        })
        .collect();
    sids.sort();
    let held_root = root
        .parent()
        .zip(root.file_name())
        .and_then(|(parent, name)| {
            let parent = crate::windows::open_dir_held(parent).ok()?;
            crate::windows::open_hook_settings_root(&parent, name).ok()
        });
    for sid_text in sids {
        let kept = |why: &str| {
            eprintln!("agora-platform: confinement: hook settings grant of {sid_text} kept: {why}");
        };
        let mut record = match journal.read(&sid_text) {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            Err(e) => {
                kept(&format!("unreadable record ({e})"));
                sweep.kept += 1;
                continue;
            }
        };
        if !record.job_ended {
            match record.holder {
                None => {
                    kept("a version 1 record whose job cannot be proven over");
                    sweep.kept += 1;
                    continue;
                }
                Some((pid, start)) if holder_alive(pid, start) => {
                    kept(&format!("its job's holder (process {pid}) still runs"));
                    sweep.kept += 1;
                    continue;
                }
                Some(_) => {
                    record.job_ended = true;
                    if let Err(e) = journal.write(&record) {
                        kept(&format!("could not mark it ended ({e})"));
                        sweep.kept += 1;
                        continue;
                    }
                }
            }
        }
        let taken_back = (|| {
            let root = held_root.as_ref().ok_or(io::ErrorKind::NotFound)?;
            let objects = hold_recorded_hook_settings(root, &record.names)?;
            let sid = Sid::from_string(&record.sid)?;
            cleanup_hook_settings(&record, &sid, &objects)?;
            drop(objects);
            journal.clear(&record.sid)
        })();
        match taken_back {
            Ok(()) => {
                eprintln!(
                    "agora-platform: confinement: hook settings grant of {sid_text} taken back"
                );
                sweep.cleaned += 1;
            }
            Err(e) => {
                kept(&format!("its objects could not be taken back ({e})"));
                sweep.kept += 1;
            }
        }
    }
    Ok(sweep)
}

/// The hooks folder a grant of `request` is made in, opened from its parent held by handle, and the grant journal's folder, made
/// owner-only when missing: the one prologue of [`grant_hook_settings`] and [`grant_hook_settings_kept`]. The parent is returned so it
/// stays held while the grant is made.
fn hook_settings_root(
    request: &crate::HookSettings,
) -> io::Result<(std::fs::File, crate::windows::HookSettingsRoot)> {
    let (Some(parent), Some(name)) = (request.root.parent(), request.root.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let parent = crate::windows::open_dir_held(parent)?;
    let root = crate::windows::open_hook_settings_root(&parent, name)?;
    if !request.journal.exists() {
        crate::windows::create_dir_owner_only(&request.journal)?;
    }
    Ok((parent, root))
}

/// ADR-0050 Amendment D (t-10581): grants `confinement`'s run the settings file `request` names, for the still suspended `process`
/// alone in its new `job` (`check_hook_job`). The caller resumes the process only after this succeeded, and on an error ends the
/// process and its job before anything ran.
pub(crate) fn grant_hook_settings(
    confinement: &Confinement,
    request: &crate::HookSettings,
    process: HANDLE,
    job: HANDLE,
) -> io::Result<HookGrantLive> {
    use std::os::windows::io::{BorrowedHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let (_parent, root) = hook_settings_root(request)?;
    let mut own: HANDLE = null_mut();
    // SAFETY: duplicates a live job handle into this process, not inheritable; `own` receives it.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            job,
            GetCurrentProcess(),
            &mut own,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: a fresh handle this process owns from here on.
    let job = std::sync::Arc::new(unsafe { OwnedHandle::from_raw_handle(own) });
    // SAFETY: the caller's process handle outlives this call.
    let process = unsafe { BorrowedHandle::borrow_raw(process) };
    HookSettingsGrant::install(
        &root,
        &request.journal,
        request.names.clone(),
        &confinement.sid_text,
        process,
        job,
    )
    .map(|g| HookGrantLive(Some(g)))
}

#[allow(dead_code)]
fn hold_recorded_hook_settings(
    root: &crate::windows::HookSettingsRoot,
    names: &[String],
) -> io::Result<crate::windows::HookSettingsHandles> {
    use std::ffi::OsStr;
    if names.len() > crate::MAX_TREE_DEPTH || !names.iter().all(|n| crate::portable_component(n)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (leaf, folders) = names.split_last().ok_or(io::ErrorKind::InvalidInput)?;
    let folders: Vec<_> = folders.iter().map(OsStr::new).collect();
    crate::windows::hold_hook_settings(root, &folders, OsStr::new(leaf))
}

#[allow(dead_code)]
fn hook_objects(
    objects: &crate::windows::HookSettingsHandles,
) -> impl DoubleEndedIterator<Item = (&crate::windows::HookSettingsObject, bool)> {
    objects
        .ancestors
        .iter()
        .map(|object| (object, true))
        .chain(std::iter::once((&objects.leaf, false)))
}

#[allow(dead_code)]
fn hook_object_ids(
    objects: &crate::windows::HookSettingsHandles,
) -> Vec<crate::hook_grant_record::ObjectId> {
    hook_objects(objects)
        .map(|(object, _)| (object.volume, object.file_id))
        .collect()
}

#[allow(dead_code)]
fn cleanup_hook_settings(
    record: &crate::hook_grant_record::Record,
    sid: &Sid,
    objects: &crate::windows::HookSettingsHandles,
) -> io::Result<()> {
    if !record.permits_cleanup(&hook_object_ids(objects)) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    for (object, directory) in hook_objects(objects).rev() {
        change_hook_acl(object, sid, directory, HookAclOp::Cleanup)?;
    }
    Ok(())
}

#[allow(dead_code)]
fn check_hook_job(job: HANDLE, process: HANDLE) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    let mut in_job = 0;
    let mut handle_flags = 0;
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: live handles and valid out parameters.
    if unsafe {
        GetHandleInformation(job, &mut handle_flags) == 0
            || IsProcessInJob(process, job, &mut in_job) == 0
            || QueryInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
                null_mut(),
            ) == 0
    } {
        return Err(last_error());
    }
    let relevant = JOB_OBJECT_LIMIT_BREAKAWAY_OK
        | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if in_job == 0
        || handle_flags & HANDLE_FLAG_INHERIT != 0
        || info.BasicLimitInformation.LimitFlags & relevant != JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        || hook_job_active_processes(job)? != 1
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn hook_job_active_processes(job: HANDLE) -> io::Result<u32> {
    use windows_sys::Win32::System::JobObjects::{
        JobObjectBasicAccountingInformation, QueryInformationJobObject,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    };
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: a live job handle and the out-structure matching the information class.
    if unsafe {
        QueryInformationJobObject(
            job,
            JobObjectBasicAccountingInformation,
            (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(info.ActiveProcesses)
}

#[allow(dead_code)]
fn change_hook_acl(
    object: &crate::windows::HookSettingsObject,
    sid: &Sid,
    directory: bool,
    operation: HookAclOp,
) -> io::Result<()> {
    use crate::hook_acl::{self, Edit};
    use crate::hook_grant_record::{ANCESTOR_MASK as HOOK_ANCESTOR_MASK, LEAF_MASK};
    use std::os::windows::io::AsRawHandle;
    use std::sync::Mutex;
    use windows_sys::Wdk::Storage::FileSystem::NtSetSecurityObject;
    use windows_sys::Win32::Foundation::{RtlNtStatusToDosError, STATUS_SUCCESS};
    use windows_sys::Win32::Security::{
        AddAccessAllowedAceEx, AddAce, GetSecurityDescriptorDacl, InitializeAcl, IsValidAcl,
        PSECURITY_DESCRIPTOR, SE_DACL_AUTO_INHERITED, SE_DACL_AUTO_INHERIT_REQ, SE_DACL_PROTECTED,
    };

    struct Descriptor(PSECURITY_DESCRIPTOR);
    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: GetSecurityInfo allocated the descriptor and this guard owns it.
            unsafe { LocalFree(self.0) };
        }
    }
    // Install and recovery also hold the shared journal lock across every
    // mutation. The protected settings tree has one writer, the node.
    static ACL_UPDATE: Mutex<()> = Mutex::new(());
    let _guard = ACL_UPDATE.lock().map_err(|_| io::ErrorKind::Other)?;
    let handle = object.handle.as_raw_handle();
    let (mut dacl, mut descriptor) = (null_mut(), null_mut());
    // SAFETY: a live handle with READ_CONTROL and valid out parameters.
    let error = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let descriptor = Descriptor(descriptor);
    let (mut present, mut defaulted, mut control, mut revision) = (0, 0, 0, 0);
    // SAFETY: a valid descriptor from the successful query and valid out parameters.
    let described = unsafe {
        GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) != 0
            && GetSecurityDescriptorControl(descriptor.0, &mut control, &mut revision) != 0
    };
    if !described {
        return Err(last_error());
    }
    // SAFETY: the non-null pointer, if present, refers to the ACL in the live descriptor.
    if present == 0 || dacl.is_null() || unsafe { IsValidAcl(dacl) } == 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    // SAFETY: a validated DACL kept alive by descriptor.
    let original = unsafe { &*dacl };
    let acl_revision = u32::from(original.AclRevision);
    let mut entries = Vec::with_capacity(usize::from(original.AceCount));
    for index in 0..u32::from(original.AceCount) {
        let mut ace = null_mut();
        // SAFETY: index is within the validated ACL.
        if unsafe { GetAce(dacl, index, &mut ace) } == 0 {
            return Err(last_error());
        }
        // SAFETY: the validated ACL bounds the ACE and its header's reported size.
        let size = usize::from(unsafe { (*ace.cast::<ACE_HEADER>()).AceSize });
        entries.push(unsafe { std::slice::from_raw_parts(ace.cast::<u8>(), size) });
    }
    let mask = if directory {
        HOOK_ANCESTOR_MASK
    } else {
        LEAF_MASK
    };
    let shared = refused_writers()?;
    let shared_sid_bytes: Vec<_> = shared.iter().map(Sid::bytes).collect();
    let grant = operation != HookAclOp::Cleanup;
    let edit = hook_acl::edit(&entries, sid.bytes(), &shared_sid_bytes, mask, grant)?;
    if grant && !directory && crate::windows::link_facts(&object.handle)? != (1, false) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if edit == Edit::Unchanged || operation == HookAclOp::CheckGrant {
        return Ok(());
    }
    let extra = if grant { 8 + sid.bytes().len() } else { 0 };
    let len = usize::from(original.AclSize) + extra;
    let len = u16::try_from(len).map_err(|_| io::ErrorKind::InvalidData)?;
    // ACL and ACE headers require DWORD alignment.
    let mut storage = vec![0u32; usize::from(len).div_ceil(4)];
    let replacement = storage.as_mut_ptr().cast::<ACL>();
    // SAFETY: an aligned buffer of at least len bytes.
    if unsafe { InitializeAcl(replacement, u32::from(len), acl_revision) } == 0 {
        return Err(last_error());
    }
    for index in 0..=entries.len() {
        if edit == Edit::Insert(index) {
            // SAFETY: initialized ACL with capacity and a valid SID. Zero flags makes the ACE exact-object only.
            if unsafe { AddAccessAllowedAceEx(replacement, acl_revision, 0, mask, sid.0) } == 0 {
                return Err(last_error());
            }
        }
        if let Some(entry) = entries.get(index).filter(|_| edit != Edit::Remove(index)) {
            // SAFETY: the source is a complete validated ACE. Append it byte for byte.
            if unsafe {
                AddAce(
                    replacement,
                    acl_revision,
                    u32::MAX,
                    entry.as_ptr().cast(),
                    entry.len() as u32,
                )
            } == 0
            {
                return Err(last_error());
            }
        }
    }
    let mut sd = SECURITY_DESCRIPTOR::default();
    let sd = (&mut sd as *mut SECURITY_DESCRIPTOR).cast();
    let keep = SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ | SE_DACL_PROTECTED;
    // SAFETY: the descriptor and replacement ACL are live through the set below.
    if unsafe {
        InitializeSecurityDescriptor(sd, 1) == 0
            || SetSecurityDescriptorDacl(sd, 1, replacement, defaulted) == 0
            || SetSecurityDescriptorControl(sd, keep, control & keep) == 0
    } {
        return Err(last_error());
    }
    if grant && !directory && crate::windows::link_facts(&object.handle)? != (1, false) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: the held file handle has WRITE_DAC and the descriptor contains the DACL.
    // Use the object-level call so the file system sees a change to this object alone.
    // The DACL-only update leaves the integrity label and the owner untouched.
    let status = unsafe { NtSetSecurityObject(handle, DACL_SECURITY_INFORMATION, sd) };
    if status != STATUS_SUCCESS {
        // SAFETY: this conversion takes an NTSTATUS value and touches no memory.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    Ok(())
}

/// Adds (`grant`) or removes `sid`'s entry on the socket through its handle, inheriting nothing (a file has no children).
fn change_socket_acl(file: &std::fs::File, sid: PSID, grant: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let handle = file.as_raw_handle() as HANDLE;
    let (mut dacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a live handle; out pointers freed below.
    let err = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    // SAFETY: an all-zero EXPLICIT_ACCESS_W is a valid start.
    let mut access: EXPLICIT_ACCESS_W = unsafe { std::mem::zeroed() };
    access.grfAccessPermissions = SOCKET_MASK;
    access.grfAccessMode = if grant { GRANT_ACCESS } else { REVOKE_ACCESS };
    access.grfInheritance = 0;
    // SAFETY: `sid` is a valid SID that outlives the call.
    unsafe { BuildTrusteeWithSidW(&mut access.Trustee, sid) };
    let mut new_acl = null_mut();
    // SAFETY: one entry, the existing DACL (kept alive by `descriptor`).
    let err = unsafe { SetEntriesInAclW(1, &access, dacl, &mut new_acl) };
    let result = if err != 0 {
        Err(io::Error::from_raw_os_error(err as i32))
    } else {
        // SAFETY: a live handle opened with `WRITE_DAC` and a valid ACL.
        let err = unsafe {
            SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new_acl,
                null(),
            )
        };
        if err == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(err as i32))
        }
    };
    // SAFETY: both were allocated by the calls above and are freed once.
    unsafe {
        if !new_acl.is_null() {
            LocalFree(new_acl.cast());
        }
        LocalFree(descriptor);
    }
    result
}

/// Puts the Low label on the socket (`low`), or takes its label away, through its handle; the label inherits nothing.
fn set_socket_label(file: &std::fs::File, low: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let sddl: &std::ffi::OsStr = if low {
        "S:(ML;;NW;;;LW)".as_ref()
    } else {
        "S:".as_ref()
    };
    let mut sd = null_mut();
    // SAFETY: a valid NUL-terminated string and an out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    let (mut present, mut defaulted, mut sacl) = (0i32, 0i32, null_mut::<ACL>());
    // SAFETY: `sd` is valid until freed below.
    unsafe { GetSecurityDescriptorSacl(sd, &mut present, &mut sacl, &mut defaulted) };
    // SAFETY: a live handle opened with `WRITE_OWNER` and a valid (possibly empty) SACL.
    let err = unsafe {
        SetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            LABEL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null(),
            sacl,
        )
    };
    // SAFETY: allocated by the conversion above.
    unsafe { LocalFree(sd) };
    if err == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(err as i32))
    }
}

/// Takes back what one agent got on an owner-listed socket: its entry, and the label when `label` (no live agent uses it any more).
/// Reopened as itself, never followed. An AF_UNIX socket file is taken back, and so is a plain file: the same socket with its reparse
/// tag stripped, which must not keep the agent's entry. Anything else at that name (gone, a folder, a link or a junction swapped in)
/// is left alone, and nothing is walked as a tree. Whether all of it is gone.
fn take_socket_back(path: &Path, sid: PSID, label: bool) -> bool {
    let file = match open_unfollowed_or_why(path, SOCKET_HANDLE_ACCESS) {
        Ok(file) => file,
        // Gone has nothing to undo; one that cannot be reached now is not done (M2).
        Err(e) => return socket_gone(path, &e),
    };
    // Another thing at that name now (not a socket, not the plain file a stripped socket is): nothing of the agent's to undo there.
    if !(is_af_unix(&file)
        || file
            .metadata()
            .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink() && !is_reparse(&m)))
    {
        return true;
    }
    let mut done = true;
    if matches!(socket_dacl_facts(&file, sid), Some((_, true)))
        && change_socket_acl(&file, sid, false).is_err()
    {
        done = false;
    }
    if label && set_socket_label(&file, false).is_err() {
        done = false;
    }
    done
}

/// The first file or folder at or below `root` whose own DACL lets `Users` or `Everyone` write (Amendment B, 4). Walks the whole tree:
/// a single child with such a grant would let any confined agent write there through the Low label.
///
/// With `check_links` (the agent's worktree), also the first regular file with another name elsewhere (#571): the agent's ACE and the
/// Low label are propagated to the file object itself, so a hard link made outside confinement would let the agent write the file's
/// other place too. [`LINKS_NOT_CHECKED`] folders are walked for grants but not for links.
fn broad_writer_below(
    root: &Path,
    check_links: bool,
) -> io::Result<Option<(PathBuf, SandboxRefusal)>> {
    let refused = refused_writers()?;
    let need_owner = !self_grant_enabled();
    let mut stack = vec![(root.to_path_buf(), check_links)];
    while let Some((p, links)) = stack.pop() {
        // A DACL that cannot be read is refused as one that lets everyone write, naming the file itself (F517830 round): "cannot tell"
        // is never "grants nothing". A child that vanished since its folder was listed (builds and editors delete files all the time)
        // is skipped; the root itself gone stays an error.
        match grants_write_checked(&p, &refused) {
            Ok(false) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound && p != root => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e),
            Ok(true) | Err(_) => return Ok(Some((p, SandboxRefusal::BroadWriteGrant))),
        }
        // Without the self-grant, a file or folder whose label the user cannot set is refused here, before anything changes. A child
        // that vanished since is skipped, as above.
        if need_owner && !may_write_owner(&p) {
            if p != root
                && matches!(std::fs::symlink_metadata(&p), Err(e) if e.kind() == io::ErrorKind::NotFound)
            {
                continue;
            }
            return Ok(Some((p, SandboxRefusal::LabelFailed)));
        }
        // A reparse point (junction, link) is not followed: its target is not part of the allowed folder.
        let meta = match std::fs::symlink_metadata(&p) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && p != root => continue,
            m => m?,
        };
        if meta.is_dir() && !meta.file_type().is_symlink() {
            let entries = match std::fs::read_dir(&p) {
                Err(e) if e.kind() == io::ErrorKind::NotFound && p != root => continue,
                d => d?,
            };
            for e in entries {
                // An entry that could not be listed is not left out: anything but "not found" refuses, naming its folder.
                let e = match e {
                    Ok(e) => e,
                    Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => return Ok(Some((p, SandboxRefusal::BroadWriteGrant))),
                };
                // Only a real folder of such a name is exempt: a file named `node_modules` (or a link, a junction) is checked as any
                // other (#591 review).
                let exempt_folder = e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink())
                    && LINKS_NOT_CHECKED
                        .iter()
                        .any(|n| e.file_name().eq_ignore_ascii_case(n));
                stack.push((e.path(), links && !exempt_folder));
            }
        } else if links && meta.is_file() && has_other_names(&p)? {
            return Ok(Some((p, SandboxRefusal::WritableHasLinks)));
        }
    }
    Ok(None)
}

/// Whether this process may change `path`'s owner and label (`WRITE_OWNER`): an open asking for just that right says so.
fn may_write_owner(path: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let name = wide(path.as_os_str());
    // SAFETY: a NUL-terminated path; the handle is closed below.
    let h = unsafe {
        CreateFileW(
            name.as_ptr(),
            WRITE_OWNER,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return false;
    }
    // SAFETY: opened above, closed once.
    unsafe { CloseHandle(h) };
    true
}

/// Whether `path`'s DACL has an explicit (not inherited) allow entry for `sid`.
fn has_explicit_ace_for(path: &Path, sid: PSID) -> bool {
    let name = wide(path.as_os_str());
    let (mut dacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a NUL-terminated path; out pointers freed below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    let mut found = false;
    if err == 0 && !dacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*dacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER; INHERITED_ACE is 0x10.
            let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
            if header.AceType != 0 || header.AceFlags & 0x10 != 0 {
                continue;
            }
            // SAFETY: type 0 is an ACCESS_ALLOWED_ACE.
            let allowed = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
            let ace_sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
            // SAFETY: both are valid SIDs.
            if unsafe { EqualSid(ace_sid, sid) } != 0 {
                found = true;
                break;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor) };
    }
    found
}

/// Whether `path`'s own DACL lets any of `sids` write (an allow entry with a write right that applies to the object itself; a NULL
/// DACL lets everyone). A DACL that cannot be read is the error it is (F517830 round): no caller takes "cannot tell" for "grants
/// nothing".
fn grants_write_checked(path: &Path, sids: &[Sid]) -> io::Result<bool> {
    let name = wide(path.as_os_str());
    let (mut dacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a NUL-terminated path; out pointers freed below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    // A NULL DACL (or none) lets everyone do everything: the broadest grant there is.
    let mut found = err == 0 && dacl.is_null();
    if err == 0 && !dacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*dacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
            // An allow entry (type 0) that applies to this object (not INHERIT_ONLY, 0x08).
            if header.AceType != 0 || header.AceFlags & 0x08 != 0 {
                continue;
            }
            // SAFETY: type 0 is an ACCESS_ALLOWED_ACE; its SID starts at `SidStart`.
            let allowed = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
            if allowed.Mask & ANY_WRITE == 0 {
                continue;
            }
            let ace_sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
            // SAFETY: both are valid SIDs.
            if sids.iter().any(|s| unsafe { EqualSid(ace_sid, s.0) } != 0) {
                found = true;
                break;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetNamedSecurityInfoW.
        unsafe { LocalFree(descriptor) };
    }
    if err != 0 {
        // The Win32 error GetNamedSecurityInfoW returned (all of them fit in an i32).
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    Ok(found)
}

/// Amendment B, 4: refuses a profile whose writable folders (or anything below them) let `Users` or `Everyone` write, and (#571) a
/// worktree (`Sandbox::reopen`) holding a file with another name elsewhere, or a write entry that is itself such a file (a manifest's
/// or the policy's `sandbox.write` file, granted like a folder). Returns the first such path.
pub(crate) fn preflight(sandbox: &Sandbox) -> Result<(), (PathBuf, SandboxRefusal)> {
    for p in sandbox.write.iter().filter(|p| p.exists()) {
        match broad_writer_below(p, sandbox.reopen.contains(p) || p.is_file()) {
            Ok(None) => {}
            Ok(Some(hit)) => return Err(hit),
            // A folder whose permissions cannot be read cannot be promised either.
            Err(_) => return Err((p.clone(), SandboxRefusal::BroadWriteGrant)),
        }
    }
    Ok(())
}

/// t-2858: what a confined start would refuse at or below the folder `path`, by the same walk [`preflight`] runs for a write grant
/// (without the hard-link check, which only an agent's worktree gets). `None`: it fits. A tree whose permissions cannot be read is
/// refused as `preflight` refuses it.
pub(crate) fn folder_refusal(path: &Path) -> Option<(PathBuf, SandboxRefusal)> {
    broad_writer_below(path, false)
        .unwrap_or_else(|_| Some((path.to_path_buf(), SandboxRefusal::BroadWriteGrant)))
}

/// t-2858, for `agora doctor`: whether a confined start would refuse the folder `path` itself for its label (`label_failed`): this
/// user may not change its owner and label there, and Agora gives itself no such right ([`SELF_GRANT_WRITE_OWNER`]).
pub(crate) fn label_refused_here(path: &Path) -> bool {
    !self_grant_enabled() && plain_folder(path) && !may_write_owner(path)
}

/// t-2858: the folders `agora confinement prepare-folder` never changes, as this system names them. This user's profile comes from the
/// process's own token (`GetUserProfileDirectoryW`), never from `%USERPROFILE%`, which a caller can point anywhere. Each is resolved and
/// spelled plainly when it exists. One the system does not name is left out (the check still refuses the others).
pub(crate) fn kept_places() -> crate::KeptPlaces {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Shell::{
        GetProfilesDirectoryW, GetUserProfileDirectoryW, SHGetFolderPathW, CSIDL_COMMON_APPDATA,
        CSIDL_PROGRAM_FILES, CSIDL_PROGRAM_FILESX86, CSIDL_WINDOWS,
    };
    fn plain(buf: &[u16]) -> Option<PathBuf> {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (n > 0).then(|| {
            let p = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
            crate::canonicalize_plain(&p).unwrap_or(p)
        })
    }
    // A buffer filled by a call that says how long it must be (`len`, in characters with the NUL).
    fn sized(call: impl Fn(*mut u16, &mut u32) -> bool) -> Option<PathBuf> {
        let mut len = 0u32;
        call(null_mut(), &mut len);
        if len == 0 || len > 32_768 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        call(buf.as_mut_ptr(), &mut len)
            .then(|| plain(&buf))
            .flatten()
    }
    let profile = (|| {
        let mut token: HANDLE = null_mut();
        // SAFETY: this process's own token, queried only and closed by `Token`.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        let token = Token(token);
        // SAFETY: a valid token; the buffer is `len` characters long, or null to ask for the length.
        sized(|buf, len| unsafe { GetUserProfileDirectoryW(token.0, buf, len) } != 0)
    })();
    // SAFETY: the buffer is `len` characters long, or null to ask for the length.
    let profiles = sized(|buf, len| unsafe { GetProfilesDirectoryW(buf, len) } != 0);
    let system = [
        CSIDL_WINDOWS,
        CSIDL_PROGRAM_FILES,
        CSIDL_PROGRAM_FILESX86,
        CSIDL_COMMON_APPDATA,
    ]
    .into_iter()
    .filter_map(|csidl| {
        let mut buf = [0u16; 260];
        // SAFETY: a MAX_PATH buffer, as the call requires; no window, the folder as it is now (`SHGFP_TYPE_CURRENT`, 0).
        let hr =
            unsafe { SHGetFolderPathW(null_mut(), csidl as i32, null_mut(), 0, buf.as_mut_ptr()) };
        (hr == 0).then(|| plain(&buf)).flatten()
    })
    .collect();
    crate::KeptPlaces {
        profile,
        profiles,
        system,
    }
}

/// t-2858: whether `path` is a folder of its own: not a link, a junction or any other reparse point (never followed: the ACL that
/// `agora confinement prepare-folder` changes is the named folder's, not a link target's).
pub(crate) fn plain_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_reparse(&m))
}

/// t-2858: the DACL `agora confinement prepare-folder` gives a folder, as SDDL: full control for the user `user` (a SID string),
/// SYSTEM and Administrators, inherited by everything below, nothing inherited from above. The layout measured on WHITE (t-799):
/// a folder cut to these three can be labelled for confined agents, where a data volume's default ACL cannot (`label_failed`).
pub(crate) fn fitted_dacl(user: &str) -> String {
    format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")
}

/// t-2858: `path`'s DACL as SDDL (`D:` and its flags: `P` when nothing is inherited from above).
pub(crate) fn folder_dacl(path: &Path) -> io::Result<String> {
    use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
    let name = wide(path.as_os_str());
    let mut descriptor = null_mut();
    // SAFETY: a NUL-terminated path; `descriptor` receives memory freed below.
    let err = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    let mut text: windows_sys::core::PWSTR = null_mut();
    // SAFETY: a descriptor from the call above; `text` receives a LocalAlloc'd NUL-terminated string.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            null_mut(),
        )
    };
    let result = if ok == 0 {
        Err(last_error())
    } else {
        // SAFETY: a NUL-terminated string the call allocated.
        let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: `len` characters were just counted at `text`.
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
        Ok(s)
    };
    // SAFETY: both were allocated by the calls above and are freed once.
    unsafe {
        if !text.is_null() {
            LocalFree(text.cast());
        }
        LocalFree(descriptor);
    }
    result
}

/// t-2858: gives the folder `path` the DACL `sddl` describes, as `agora confinement prepare-folder` asks (and its `--undo`). A
/// protected DACL (`D:P`) is set as it is. Otherwise its inherited entries are dropped and inheritance is turned back on, so the folder
/// gets again what its parent gives it, with its own entries as they were. A folder that took its parent's entries the usual way comes
/// back exactly; one whose DACL another tool rewrote (its parent's entries copied as its own, seen on WHITE's `D:`) comes back with its
/// own entries and its parent's inherited ones both, the same access in another layout. Either way the change reaches everything below
/// that inherits (the system propagates it). A link or junction at `path` is refused, never followed.
pub(crate) fn set_folder_dacl(path: &Path, sddl: &str) -> io::Result<()> {
    use windows_sys::Win32::Security::{
        DeleteAce, GetSecurityDescriptorDacl, INHERITED_ACE, PROTECTED_DACL_SECURITY_INFORMATION,
        SE_DACL_PROTECTED, UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    // A quick refusal before anything is parsed; the change itself goes through a handle checked again (below).
    if !plain_folder(path) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let text = wide(std::ffi::OsStr::new(sddl));
    let mut descriptor = null_mut();
    // SAFETY: a NUL-terminated string; `descriptor` receives a LocalAlloc'd descriptor, freed below.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    let set = || -> io::Result<()> {
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: a valid descriptor; the DACL pointer points into it.
        if unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) }
            == 0
        {
            return Err(last_error());
        }
        if present == 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: a valid descriptor and two out values.
        if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0 {
            return Err(last_error());
        }
        let protected = control & SE_DACL_PROTECTED != 0;
        if !protected && !dacl.is_null() {
            // Windows 11 drops them itself when inheritance is turned back on (measured on WHITE); they are dropped here too, so the
            // folder's own entries are only the ones it had, whatever a system version does with inherited ones passed in.
            // SAFETY: a valid ACL inside the descriptor this function owns; entries are read, then removed from the last.
            let count = u32::from(unsafe { (*dacl).AceCount });
            for i in (0..count).rev() {
                let mut ace = null_mut();
                // SAFETY: `i` is below the entry count.
                if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                    return Err(last_error());
                }
                // SAFETY: every entry starts with an ACE_HEADER.
                let flags = u32::from(unsafe { (*(ace as *const ACE_HEADER)).AceFlags });
                // SAFETY: `i` is below the entry count; removing it shifts only the entries after it, already read.
                if flags & INHERITED_ACE != 0 && unsafe { DeleteAce(dacl, i) } == 0 {
                    return Err(last_error());
                }
            }
        }
        let info = DACL_SECURITY_INFORMATION
            | if protected {
                PROTECTED_DACL_SECURITY_INFORMATION
            } else {
                UNPROTECTED_DACL_SECURITY_INFORMATION
            };
        // The folder is opened once, never followed (a link or junction there is opened as itself), checked on that handle, and
        // changed through it: a junction swapped in after the check above cannot be followed (t-2858 review N1). The system still
        // propagates the change to what is below (measured: the tests read the folders below), and never through a junction below.
        use std::os::windows::io::AsRawHandle;
        let file = open_unfollowed(
            path,
            0x0002_0000 /* READ_CONTROL */ | 0x0004_0000, /* WRITE_DAC */
        )
        .ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))?;
        let meta = file.metadata()?;
        if !meta.is_dir() || is_reparse(&meta) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        // SAFETY: an open handle with WRITE_DAC and an ACL (or none: a null DACL, as recorded) that outlives the call.
        let err = unsafe {
            SetSecurityInfo(
                file.as_raw_handle() as HANDLE,
                SE_FILE_OBJECT,
                info,
                null_mut(),
                null_mut(),
                dacl,
                null(),
            )
        };
        if err == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(err as i32))
        }
    };
    let result = set();
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW and freed once.
    unsafe { LocalFree(descriptor) };
    result
}

/// Serializes every decision about a shared folder's label (planning and labelling at start, removal at stop and in recovery) across
/// all nodes of this user: otherwise an agent ending while another starts in the same folder can remove a label the starting agent
/// has just counted on.
struct LedgerLock(HANDLE);

impl LedgerLock {
    fn acquire() -> Option<Self> {
        use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject, INFINITE};
        let name = wide("Local\\agora-acl-ledger".as_ref());
        // SAFETY: a NUL-terminated name; no security attributes.
        let h = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if h.is_null() {
            return None;
        }
        // SAFETY: a valid mutex handle. WAIT_ABANDONED (a crashed holder) also grants ownership.
        unsafe { WaitForSingleObject(h, INFINITE) };
        Some(Self(h))
    }
}

impl Drop for LedgerLock {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        // SAFETY: owned since `acquire`, released and closed once.
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Whether another ledger whose node still runs lists exactly `line` (a shared folder's label or self-grant is still in use).
/// t-11636 slice 4b: the pid of the process that wrote `path`, when it is the file a ledger's owner change is written to
/// (`<ledger>.acl.tmp-<pid>[-<seq>]`, [`Confinement::set_owner`]) and not a ledger. Its ledger still lists everything it does, so no
/// reader of the folder counts it as one.
fn owner_change_writer(path: &Path) -> Option<u32> {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(crate::split_temporary)
        .filter(|(base, _)| base.ends_with(".acl"))
        .map(|(_, pid)| pid)
}

fn line_in_use_elsewhere(line: &str, own: &Path) -> bool {
    // The other ledgers sit next to this one.
    let Some(dir) = own.parent() else {
        return false;
    };
    let entries = match ledger_entries(dir) {
        Ok(Some(entries)) => entries,
        Ok(None) => return false,
        // A ledger folder that cannot be listed may hold a ledger that lists this line (M1).
        Err(()) => return true,
    };
    for path in entries {
        // Not a ledger: one left by a node that ended before its rename would otherwise keep a stale ledger's labels on for good.
        if path == own || owner_change_writer(&path).is_some() {
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            // Removed or renamed away since the folder was listed: it lists nothing.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            // F517902: there but unreadable (held open, permissions changed): it may be a running agent's and list this line, so
            // the line counts as in use and nothing is taken back on a guess.
            Err(e) => {
                unreadable_ledger(&path, &e);
                return true;
            }
        };
        let wanted = line_key(line);
        if text.lines().next().is_some_and(owner_alive)
            && text.lines().any(|l| line_key(l) == wanted)
        {
            return true;
        }
    }
    false
}

/// A ledger line in the form two spellings of one folder share: paths compare without case and without the `\\?\` prefix. (8.3 short
/// names are not resolved: the node writes every path the same way.)
fn line_key(line: &str) -> String {
    line.replace("\\\\?\\", "").to_lowercase()
}

/// Where the ledgers live: one `<sid>-<spawn>.acl` file per running agent process.
fn ledger_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("agora")
        .join("acl-ledger")
}

/// A process's creation time as one number (two processes never share a pid *and* a start time).
fn start_time(process: HANDLE) -> Option<u64> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: a live handle with query access and four out structures.
    let ok = unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
    (ok != 0).then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// The first line of a ledger: the node process that owns it, so another node's recovery leaves it alone while that process lives.
fn owner_line() -> String {
    // SAFETY: plain calls on this process.
    let (pid, started) = unsafe {
        (
            GetCurrentProcessId(),
            start_time(GetCurrentProcess()).unwrap_or(0),
        )
    };
    format!("#owner\t{pid}\t{started}\n")
}

/// True while the process named by a ledger's `#owner` line is still running (same pid and same start time).
fn owner_alive(line: &str) -> bool {
    let mut parts = line.split('\t');
    let (Some("#owner"), Some(pid), Some(started)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (Ok(pid), Ok(started)) = (pid.parse::<u32>(), started.parse::<u64>()) else {
        return false;
    };
    // SAFETY: opening a process for a limited query; the handle is closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut code = 0u32;
    // SAFETY: a live handle and an out value.
    let running = unsafe { GetExitCodeProcess(handle, &mut code) } != 0 && code == 259;
    let same = start_time(handle) == Some(started);
    // SAFETY: opened above and closed once.
    unsafe { CloseHandle(handle) };
    running && same
}

/// t-817 (b): what the agent's SID is given on the window station its process starts in, for as long as it runs: `READ_CONTROL`,
/// `WINSTA_ACCESSGLOBALATOMS` and `WINSTA_EXITWINDOWS`, the least a program that loads user32 (`node`, `git`) starts with (measured bit
/// by bit on a Windows machine, 2026-12-03: dropping any one of the three fails the start; `cmd` needs none). Not the clipboard, the
/// screen, the list of desktops, nor the right to change the station's own permissions.
const WINSTA_MASK: u32 = 0x0002_0060;
/// The same on its desktop: `DESKTOP_READOBJECTS` and `DESKTOP_WRITEOBJECTS` (the least to start) and `DESKTOP_CREATEWINDOW` (a
/// message-only window, which COM and many libraries make). No hooks, journals, switching or listing windows of other desktops.
const DESKTOP_MASK: u32 = 0x0000_0083;
/// `#window\t<session>\t<station>\t<desktop>\t<agent SID>`: the agent's entries on the window station and desktop of the node's logon
/// session (t-817 (b)). After every other line, so a ledger an older node reads is undone as before (that node leaves these entries
/// until the session ends, as they always ended at logoff).
const WINDOW_LINE: &str = "#window";
/// `READ_CONTROL | WRITE_DAC`: enough to read and change the DACL of a window station or desktop, nothing else.
const WINDOW_DACL_ACCESS: u32 = 0x0002_0000 | 0x0004_0000;

fn window_line(session: u32, station: &str, desktop: &str, sid: &str) -> String {
    format!("{WINDOW_LINE}\t{session}\t{station}\t{desktop}\t{sid}")
}

/// The id of this process's logon session (Terminal Services), which window stations belong to; `u32::MAX` if it cannot be read.
fn this_session() -> u32 {
    use windows_sys::Win32::Security::TokenSessionId;
    let mut token: HANDLE = null_mut();
    // SAFETY: the pseudo handle of this process and an out pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return u32::MAX;
    }
    let token = Token(token);
    let (mut session, mut needed) = (u32::MAX, 0u32);
    // SAFETY: a token opened for query and a buffer of the size given.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenSessionId,
            (&mut session as *mut u32).cast(),
            4,
            &mut needed,
        )
    } == 0
    {
        return u32::MAX;
    }
    session
}

/// The name of a window station or desktop handle.
fn user_object_name(handle: HANDLE) -> io::Result<String> {
    use windows_sys::Win32::System::StationsAndDesktops::{GetUserObjectInformationW, UOI_NAME};
    let mut buf = [0u16; 256];
    let mut needed = 0u32;
    // SAFETY: a live handle, a buffer of the size given and an out pointer.
    if unsafe {
        GetUserObjectInformationW(
            handle,
            UOI_NAME,
            buf.as_mut_ptr().cast(),
            (buf.len() * 2) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Ok(String::from_utf16_lossy(&buf[..len]))
}

/// The window station and desktop an agent this process starts runs on: its own (a child started with no desktop named inherits them).
fn own_window_names() -> io::Result<(String, String)> {
    use windows_sys::Win32::System::StationsAndDesktops::{
        GetProcessWindowStation, GetThreadDesktop,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    // SAFETY: plain calls; neither handle is closed (the system owns them).
    let station = unsafe { GetProcessWindowStation() };
    if station.is_null() {
        return Err(last_error());
    }
    // SAFETY: as above.
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
    if desktop.is_null() {
        return Err(last_error());
    }
    Ok((
        user_object_name(station as HANDLE)?,
        user_object_name(desktop as HANDLE)?,
    ))
}

/// A window station or desktop of this session opened to read and change its DACL, closed when dropped.
struct WindowObject {
    handle: HANDLE,
    desktop: bool,
}

impl WindowObject {
    /// The window station `name` of this session.
    fn station(name: &str) -> io::Result<Self> {
        use windows_sys::Win32::System::StationsAndDesktops::OpenWindowStationW;
        // SAFETY: a NUL-terminated name.
        let h = unsafe { OpenWindowStationW(wide(name.as_ref()).as_ptr(), 0, WINDOW_DACL_ACCESS) };
        if h.is_null() {
            return Err(last_error());
        }
        Ok(Self {
            handle: h as HANDLE,
            desktop: false,
        })
    }

    /// The desktop `name` of this process's window station.
    fn desktop(name: &str) -> io::Result<Self> {
        use windows_sys::Win32::System::StationsAndDesktops::OpenDesktopW;
        // SAFETY: a NUL-terminated name.
        let h = unsafe { OpenDesktopW(wide(name.as_ref()).as_ptr(), 0, 0, WINDOW_DACL_ACCESS) };
        if h.is_null() {
            return Err(last_error());
        }
        Ok(Self {
            handle: h as HANDLE,
            desktop: true,
        })
    }

    /// Adds (`grant`, with `mask`) or removes every entry of `sid`, on this object only (window objects do not pass entries on).
    fn change(&self, sid: PSID, mask: u32, grant: bool) -> io::Result<()> {
        use windows_sys::Win32::Security::Authorization::SE_WINDOW_OBJECT;
        let mut sd = null_mut();
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: a handle opened with READ_CONTROL and out pointers; `sd` is freed below.
        let rc = unsafe {
            GetSecurityInfo(
                self.handle,
                SE_WINDOW_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            )
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        // SAFETY: a zeroed EXPLICIT_ACCESS_W is a valid start; its trustee is set to `sid` below.
        let mut ea: EXPLICIT_ACCESS_W = unsafe { std::mem::zeroed() };
        ea.grfAccessPermissions = mask;
        ea.grfAccessMode = if grant { GRANT_ACCESS } else { REVOKE_ACCESS };
        // NO_INHERITANCE: window objects do not pass entries on.
        ea.grfInheritance = 0;
        // SAFETY: `sid` outlives the call that reads the trustee.
        unsafe { BuildTrusteeWithSidW(&mut ea.Trustee, sid) };
        let mut new_dacl: *mut ACL = null_mut();
        // SAFETY: one entry, the old DACL (valid while `sd` lives) and an out pointer.
        let rc = unsafe { SetEntriesInAclW(1, &ea, dacl, &mut new_dacl) };
        if rc != 0 {
            // SAFETY: allocated by GetSecurityInfo.
            unsafe { LocalFree(sd) };
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        // SAFETY: a handle opened with WRITE_DAC and the DACL made above.
        let rc = unsafe {
            SetSecurityInfo(
                self.handle,
                SE_WINDOW_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new_dacl,
                null(),
            )
        };
        // SAFETY: allocated by SetEntriesInAclW and GetSecurityInfo.
        unsafe {
            LocalFree(new_dacl.cast());
            LocalFree(sd);
        }
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        Ok(())
    }

    /// Whether the DACL holds an entry for `sid` (one that could not be read counts as held, so it is tried again).
    fn has_entry(&self, sid: PSID) -> bool {
        use windows_sys::Win32::Security::Authorization::SE_WINDOW_OBJECT;
        let mut sd = null_mut();
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: as in `change`.
        let rc = unsafe {
            GetSecurityInfo(
                self.handle,
                SE_WINDOW_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            )
        };
        if rc != 0 {
            return true;
        }
        let found = acl_names(dacl, sid);
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(sd) };
        found
    }
}

impl Drop for WindowObject {
    fn drop(&mut self) {
        use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, CloseWindowStation};
        // SAFETY: opened by `station`/`desktop`, closed once.
        unsafe {
            if self.desktop {
                CloseDesktop(self.handle as _);
            } else {
                CloseWindowStation(self.handle as _);
            }
        }
    }
}

/// Whether the access-allowed entries of `dacl` (none when it is null) name `sid`.
fn acl_names(dacl: *const ACL, sid: PSID) -> bool {
    if dacl.is_null() {
        return false;
    }
    // SAFETY: a valid ACL from GetSecurityInfo.
    let count = unsafe { (*dacl).AceCount };
    for i in 0..u32::from(count) {
        let mut ace: *mut core::ffi::c_void = null_mut();
        // SAFETY: an index below AceCount and an out pointer.
        if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
            continue;
        }
        // SAFETY: GetAce returned an entry; its header says its type.
        let header = unsafe { &*(ace as *const ACE_HEADER) };
        if header.AceType != 0 {
            continue; // ACCESS_ALLOWED_ACE_TYPE only
        }
        // SAFETY: an ACCESS_ALLOWED_ACE, whose SID starts at `SidStart`.
        let ace_sid = unsafe { std::ptr::addr_of!((*(ace as *const ACCESS_ALLOWED_ACE)).SidStart) };
        // SAFETY: two valid SIDs.
        if unsafe { EqualSid(ace_sid as PSID, sid) } != 0 {
            return true;
        }
    }
    false
}

/// The agent's entries on its window station and desktop (t-817 (b)), taken back when the confinement ends.
struct WindowGrant {
    line: String,
    objects: Vec<WindowObject>,
}

/// Takes the entries of `sid` back from the window objects a `#window` line names (`rest`: what follows the mark). A line of another
/// session or of another window station than this process's is gone with its session, or out of reach and gone when that session
/// ends: counted as done. On this session's own station, an object that cannot be opened or changed counts as not done, so the
/// ledger is kept and tried again.
fn recover_window_line(rest: &str) -> bool {
    let mut parts = rest.split('\t');
    let (Some(session), Some(station), Some(desktop), Some(sid), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return true;
    };
    if session.parse::<u32>().ok() != Some(this_session()) {
        return true;
    }
    if own_window_names()
        .map(|(own, _)| own != station)
        .unwrap_or(true)
    {
        return true;
    }
    let Ok(sid) = Sid::from_string(sid) else {
        return true;
    };
    let mut done = true;
    for object in [
        WindowObject::station(station),
        WindowObject::desktop(desktop),
    ] {
        match object {
            Ok(object) => {
                if object.has_entry(sid.0) && object.change(sid.0, 0, false).is_err() {
                    done = false;
                }
            }
            Err(_) => done = false,
        }
    }
    done
}

/// What one agent changes, written to its ledger *before* any of it is done.
struct Plan<'a> {
    sid: &'a str,
    grants: &'a [PathBuf],
    above: &'a [PathBuf],
    labels: &'a [PathBuf],
    /// The node's logon SID, which may get `WRITE_OWNER` on the labelled folders.
    logon: &'a str,
    /// Owner-listed socket files, each with whether this agent labels it.
    sockets: &'a [(PathBuf, bool)],
    /// The `#window` line of the agent's entries on its window station and desktop (t-817 (b)), when their names could be read.
    window: Option<&'a str>,
}

fn wo_line(path: &Path, logon: &str) -> String {
    format!("{WO_LINE}\t{}\t{logon}", ledger_path(path))
}

fn write_ledger(file: &Path, plan: &Plan) -> io::Result<()> {
    let mut text = owner_line();
    for p in plan.grants {
        text.push_str(&format!("{}\t{}\n", plan.sid, ledger_path(p)));
    }
    for p in plan.above {
        text.push_str(&format!("{}\t{}\t{HERE_MARK}\n", plan.sid, ledger_path(p)));
    }
    // A label (and the self-grant that may be needed to set it) is per folder, shared by the agents that use it.
    for p in plan.labels {
        text.push_str(&wo_line(p, plan.logon));
        text.push('\n');
        text.push_str(&format!("{LABEL_LINE}\t{}\n", ledger_path(p)));
    }
    for (p, label) in plan.sockets {
        text.push_str(&socket_line(p, plan.sid));
        text.push('\n');
        if *label {
            text.push_str(&socket_label_line(p));
            text.push('\n');
        }
    }
    if let Some(line) = plan.window {
        text.push_str(line);
        text.push('\n');
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}

#[cfg(test)]
thread_local! {
    /// Tests only: fail a start right after a folder's label went on, like a change that went through and still reported an error.
    static FAIL_AFTER_LABEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// One agent's confinement: its SID, the folders that carry it, and the token to start the process with. Dropping it removes the
/// entries again.
pub(crate) struct Confinement {
    sid: Sid,
    sid_text: String,
    granted: Vec<PathBuf>,
    /// Folders above the granted ones, each with an entry on that folder only.
    granted_here: Vec<PathBuf>,
    /// Folders this agent labelled Low (or found labelled by a live agent and shares).
    labelled: Vec<PathBuf>,
    /// Owner-listed socket files this agent was given, each with whether it labelled the file (ADR-0083 Amendment A).
    sockets: Vec<(PathBuf, bool)>,
    logon: Option<LogonSid>,
    logon_text: String,
    /// The agent's entries on its window station and desktop (t-817 (b)).
    window: Option<WindowGrant>,
    ledger: PathBuf,
    token: Token,
    git_config: Option<PathBuf>,
    /// ADR-0050 Amendment F: the program trees this run reads through the program readers SID; never taken back at its end.
    #[cfg_attr(not(test), allow(dead_code))]
    kept_programs: Vec<PathBuf>,
    /// The program readers SID in the token's restricting list, when this run reads a kept program tree (ADR-0050 Amendment F).
    readers_text: Option<String>,
    /// t-11636 slice 4b: the grants belong to a kept agent the holder runs ([`Self::keep`]): dropping this takes nothing back, and the
    /// ledger stays, owned by the holder (`#owner`), for the recovery at the holder's end or the node's own take-back.
    kept: bool,
}

impl Confinement {
    /// `identity` is the agent's SID from [`crate::new_agent_identity`], made before its mesh endpoint so both name the same SID; `None`
    /// makes a fresh one.
    pub(crate) fn new(sandbox: &Sandbox, identity: Option<&str>) -> io::Result<Self> {
        Self::in_ledger_dir(sandbox, &ledger_dir(), identity)
    }

    pub(crate) fn in_ledger_dir(
        sandbox: &Sandbox,
        dir: &Path,
        identity: Option<&str>,
    ) -> io::Result<Self> {
        let sid_text = match identity {
            Some(s) => s.to_string(),
            None => random_sid_string()?,
        };
        let sid = Sid::from_string(&sid_text)?;
        // Held until every label of this agent is in place (see `LedgerLock`), and over the check below, so no other agent's start or
        // end changes these folders in between.
        let _lock = LedgerLock::acquire();
        // Amendment B, 4: refused before anything changes, so there is nothing to roll back. The caller maps `PermissionDenied` to
        // `agent.sandbox_unavailable`.
        if let Err((path, why)) = preflight(sandbox) {
            return Err(refused_at(why, &path));
        }
        // One ledger per spawn: a relaunch keeps the agent's SID (its mesh endpoint admits exactly that SID), and must neither
        // overwrite a ledger an earlier spawn kept after a failed removal nor have its own deleted when that spawn ends.
        let spawn = random_numbers()?;
        let ledger = dir.join(format!("{sid_text}-{:08x}{:08x}.acl", spawn[0], spawn[1]));
        let git_config = sandbox.git_config_file();
        // ADR-0050 Amendment F: program trees read through the machine's program readers SID, granted once and kept, so they are no
        // part of this run's own grants (nor of its ledger). One that cannot be kept is granted to the run, as before.
        // A folder this run writes never lies in, or holds, a kept tree, whoever kept it: it would take the tree's entry and be read by
        // every confined agent that reads programs, or let this agent change the programs they run. Refused before anything changes.
        let listed = match sandbox
            .program_readers
            .as_ref()
            .map(|f| ProgramReaders::read(f))
        {
            // Fails closed (the follow-up to cab9bbb88): a file that cannot be read may list a tree this run would write in.
            Some(Err(_)) => return Err(refused(SandboxRefusal::ProgramFolderOverlap)),
            Some(Ok(listed)) => listed,
            None => None,
        };
        if let Some(listed) = listed {
            // Only folders that exist are compared: a folder made later is made by the node below one checked here (the worktree, its
            // temp folder under %TEMP%), and a kept tree can never hold %TEMP% (`program_folder_opened` refuses it).
            if sandbox
                .write
                .iter()
                .any(|w| may_exist(w) && listed.roots.iter().any(|root| nested(w, &root.path)))
            {
                return Err(refused(SandboxRefusal::ProgramFolderOverlap));
            }
        }
        let mut readers = match (&sandbox.program_readers, sandbox.programs.is_empty()) {
            (Some(file), false) => match ProgramReaders::open(file) {
                Ok(r) => Some(r),
                Err(e) => {
                    if first_time_left_out(file) {
                        eprintln!(
                            "agora-platform: confinement: program readers file {} unusable, trees granted per run: {e}",
                            file.display()
                        );
                    }
                    None
                }
            },
            _ => None,
        };
        let kept: Vec<PathBuf> = match readers.as_mut() {
            Some(r) => match live_writes(dir) {
                Some(writes) => keepable_programs(sandbox, &writes)
                    .into_iter()
                    .filter(|p| p.exists() && r.keep(p))
                    .collect(),
                // A ledger that cannot be read: the trees are granted per run this time.
                None => Vec::new(),
            },
            None => Vec::new(),
        };
        // Folders that exist, read ones first; a folder that is also writable keeps the stronger entry.
        let mut wanted: Vec<(PathBuf, u32)> = Vec::new();
        for p in &sandbox.read {
            if p.exists() && !sandbox.write.contains(p) && !kept.contains(p) {
                wanted.push((p.clone(), READ_MASK));
            }
        }
        for p in &sandbox.write {
            if p.exists() {
                wanted.push((p.clone(), WRITE_MASK));
            }
        }
        // ADR-0083 Amendment A: an AF_UNIX socket file the owner listed (`sandbox.sockets`) gets the agent's entry (what a connection
        // asks for, no `DELETE`) and the Low label, recorded in the ledger and taken back with the rest. Only a socket file that exists
        // at the start: a folder (the worktree and the private temp folder are write grants already; an owner's folder is not opened),
        // a regular file listed by mistake and a path not made yet are left out. A named pipe is never granted: that would change
        // another program's own ACL (`agora doctor` names one it ignores). A socket whose own ACL lets `Users` or `Everyone` write is
        // left out too, as such a folder is refused (`preflight`): labelled Low it would be open to every Low process on the machine.
        // Each is opened as itself once, here, and checked and changed through that handle only: a name swapped for a link or a
        // junction after the check changes nothing but the socket, and nothing is walked as a tree. One the user labelled on purpose
        // keeps its label (as a folder does).
        let mut socket_paths: Vec<&PathBuf> = Vec::new();
        for p in &sandbox.sockets {
            if !pipe_path(p) && !wanted.iter().any(|(w, _)| w == p) && !socket_paths.contains(&p) {
                socket_paths.push(p);
            }
        }
        let sockets: Vec<(PathBuf, bool, std::fs::File)> = socket_paths
            .into_iter()
            .filter_map(|p| {
                let file = open_socket(p)?;
                if !matches!(socket_dacl_facts(&file, sid.0), Some((false, _))) {
                    return None;
                }
                let label = match socket_has_explicit_label(&file)? {
                    false => true,
                    true => line_in_use_elsewhere(&socket_label_line(p), &ledger),
                };
                Some((p.clone(), label, file))
            })
            .collect();
        let socket_plan: Vec<(PathBuf, bool)> =
            sockets.iter().map(|(p, l, _)| (p.clone(), *l)).collect();
        // Recorded before anything is changed: a crash between the two leaves a ledger that recovery can undo.
        let all: Vec<PathBuf> = wanted.iter().map(|(p, _)| p.clone()).collect();
        // Folders read on themselves and their direct files only (`Sandbox::read_here`): an entry of its own on each of these objects,
        // none inherited, so no tree is walked. A folder granted whole already is not one of them.
        let here_folders: Vec<PathBuf> = sandbox
            .read_here
            .iter()
            .filter(|p| p.is_dir() && !all.contains(p) && !kept.contains(p))
            .fold(Vec::new(), |mut v, p| {
                if !v.contains(p) {
                    v.push(p.clone());
                }
                v
            });
        let here_reads: Vec<(PathBuf, Vec<PathBuf>)> = here_folders
            .iter()
            .map(|dir| (dir.clone(), direct_files(dir)))
            .collect();
        let mut destinations = all.clone();
        // A kept tree's folders above it still get this run's traverse entries, as every granted folder's do.
        destinations.extend(kept.iter().cloned());
        destinations.extend(git_config.iter().cloned());
        // ADR-0050 Amendment D (t-10581): the folders above the node's hooks folder get traversal only, recorded in this ledger as every
        // ancestor is; the hooks folder and the file below it get the run's settings grant by handle (`grant_hook_settings`).
        destinations.extend(
            sandbox
                .hook_settings
                .as_ref()
                .filter(|h| h.root.is_absolute())
                .map(|h| h.root.clone()),
        );
        destinations.extend(here_folders.iter().cloned());
        let mut above = ancestors_of(&destinations);
        above.retain(|a| !here_folders.contains(a));
        above.extend(git_config.iter().cloned());
        let mut planned_here = above.clone();
        for (dir, files) in &here_reads {
            planned_here.push(dir.clone());
            planned_here.extend(files.iter().cloned());
        }
        // A folder the user labelled on purpose is left as it is (and not undone later). One that a live agent labelled (a shared
        // `objects`, `refs`) is recorded here too, so the label stays until the last agent using it has ended.
        let label_line = |p: &Path| format!("{LABEL_LINE}\t{}", ledger_path(p));
        let mut shared: Vec<PathBuf> = Vec::new();
        let labels: Vec<PathBuf> = wanted
            .iter()
            .filter(|(_, m)| *m == WRITE_MASK)
            .filter_map(|(p, _)| {
                if !has_explicit_label(p) {
                    Some(p.clone())
                } else if line_in_use_elsewhere(&label_line(p), &ledger) {
                    shared.push(p.clone());
                    Some(p.clone())
                } else {
                    None
                }
            })
            .collect();
        let logon = LogonSid::of_this_process().ok();
        let logon_text = logon
            .as_ref()
            .and_then(|l| l.text().ok())
            .unwrap_or_default();
        // t-817 (b): the window station and desktop the agent starts on. Names that cannot be read (no window station) refuse the
        // start before anything is changed: the agent's programs that load user32 could not start there.
        let (station, desktop) = own_window_names().map_err(|e| {
            if first_time_left_out(Path::new("<window station>")) {
                eprintln!("agora-platform: confinement: window station not found: {e}");
            }
            refused(SandboxRefusal::WindowStationRefused)
        })?;
        let window_text = window_line(this_session(), &station, &desktop, &sid_text);
        write_ledger(
            &ledger,
            &Plan {
                sid: &sid_text,
                grants: &all,
                above: &planned_here,
                labels: &labels,
                logon: &logon_text,
                sockets: &socket_plan,
                window: Some(&window_text),
            },
        )?;
        let mut confinement = Self {
            sid,
            sid_text: sid_text.clone(),
            granted: Vec::new(),
            granted_here: Vec::new(),
            labelled: Vec::new(),
            sockets: Vec::new(),
            logon,
            logon_text,
            window: None,
            ledger,
            token: Token(null_mut()),
            git_config: None,
            kept_programs: Vec::new(),
            readers_text: None,
            kept: false,
        };
        // Every path is recorded in `confinement` *before* it is changed: on failure `confinement` is dropped, which undoes whatever was
        // added so far, including a change that went half through.
        for (path, mask) in wanted {
            confinement.granted.push(path.clone());
            match change_acl(&path, confinement.sid.0, mask, true) {
                Ok(()) => {}
                // A folder to read whose permissions the user may not change (`System32`, where `cmd.exe` lives, or `Program Files`):
                // it is left out instead of failing the start. That gives the agent less, never more: such a folder is read through
                // `Users`/`Everyone` in the restricting list, as the `above` folders are, and one that does not grant them stays closed.
                // A folder to write still fails the start.
                // It stays in `granted`: `drop` and recovery take back only an entry that is there, so should the call ever have written
                // part of it before failing, that part is still taken back.
                Err(e) if mask == READ_MASK && e.kind() == io::ErrorKind::PermissionDenied => {
                    if first_time_left_out(&path) {
                        eprintln!(
                            "agora-platform: confinement: read grant on {} left out: {e}",
                            path.display()
                        );
                    }
                }
                Err(e) => return Err(e),
            }
        }
        for path in above {
            if git_config.as_ref() == Some(&path) {
                // Only this file is readable. Its ancestors get traversal rights.
                confinement.granted_here.push(path.clone());
                if change_acl_here(&path, confinement.sid.0, FILE_GENERIC_READ, true).is_ok() {
                    confinement.git_config = Some(path);
                }
                continue;
            }
            // A folder whose permissions the user may not change (`C:\Users`) is left alone: `Users` in the restricting list covers it.
            match change_acl_here(&path, confinement.sid.0, ANCESTOR_MASK, true) {
                Ok(()) => confinement.granted_here.push(path),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                Err(e) => return Err(e),
            }
        }
        for (dir, files) in here_reads {
            // As a folder to read: one the user may not change (`System32`) is left out, and its files with it, since they are read
            // through `Users` as the folder is.
            match change_acl_here(&dir, confinement.sid.0, READ_MASK, true) {
                Ok(()) => confinement.granted_here.push(dir),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => continue,
                Err(e) => return Err(e),
            }
            for file in files {
                match change_acl_here(&file, confinement.sid.0, READ_MASK, true) {
                    Ok(()) => confinement.granted_here.push(file),
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                    Err(e) => return Err(e),
                }
            }
        }
        for path in labels {
            // Recorded first (see above): the label, and the self-grant that may come with it, are taken back by `drop`.
            confinement.labelled.push(path.clone());
            if shared.contains(&path) {
                // Already labelled by a live agent: share it, do not walk the tree again.
                continue;
            }
            if set_low_label(&path, true).is_err() {
                if !self_grant_enabled() {
                    return Err(refused_at(SandboxRefusal::LabelFailed, &path));
                }
                // The owner may change the DACL but not the owner/label (a data volume's default ACL): give the node's logon SID
                // `WRITE_OWNER` on the tree for as long as the label is there, then label again.
                let logon = confinement
                    .logon
                    .as_ref()
                    .ok_or_else(|| refused(SandboxRefusal::LabelFailed))?;
                change_acl(&path, logon.psid(), WRITE_OWNER, true)?;
                // A folder that cannot be labelled even so is refused (Amendment B, 2).
                set_low_label(&path, true).map_err(|_| refused(SandboxRefusal::LabelFailed))?;
            }
            #[cfg(test)]
            if FAIL_AFTER_LABEL.with(std::cell::Cell::get) {
                return Err(refused(SandboxRefusal::LabelFailed));
            }
        }
        for (path, label, file) in sockets {
            // Recorded first (see above). One that cannot be changed is left out, never a reason to refuse the start: `drop` takes
            // back what went on.
            confinement.sockets.push((path, label));
            if !(label && set_socket_label(&file, true).is_err()) {
                let _ = change_socket_acl(&file, confinement.sid.0, true);
            }
        }
        // t-817 (b): the token holds no logon SID, so the window station and desktop, which grant the logon SID, would refuse the
        // agent's programs that load user32 (`node`, `git`; `cmd` starts all the same). Its own SID gets the least they need there, for
        // as long as it runs. One that cannot be opened or changed refuses the start (`window_station_refused`), said once per object:
        // started without it, those programs would die at start.
        let sid = confinement.sid.0;
        let grant = confinement.window.insert(WindowGrant {
            line: window_text,
            objects: Vec::new(),
        });
        for (object, mask, place) in [
            (
                WindowObject::station(&station),
                WINSTA_MASK,
                station.clone(),
            ),
            (
                WindowObject::desktop(&desktop),
                DESKTOP_MASK,
                format!("{station}\\{desktop}"),
            ),
        ] {
            // Recorded before it is changed, so `drop` takes back a change that went half through.
            let changed = object.and_then(|o| {
                grant.objects.push(o);
                grant
                    .objects
                    .last()
                    .map_or(Ok(()), |o| o.change(sid, mask, true))
            });
            if let Err(e) = changed {
                if first_time_left_out(Path::new(&place)) {
                    eprintln!(
                        "agora-platform: confinement: no entry could be added on {place}: {e}"
                    );
                }
                return Err(refused(SandboxRefusal::WindowStationRefused));
            }
        }
        let readers_used = readers.as_ref().filter(|_| !kept.is_empty());
        confinement.token = restricted_token(&confinement.sid, readers_used.map(|r| &r.sid))?;
        confinement.readers_text = readers_used.map(|r| r.sid_text.clone());
        confinement.kept_programs = kept;
        Ok(confinement)
    }

    /// The primary token to start the agent's process with.
    pub(crate) fn token(&self) -> HANDLE {
        self.token.0
    }

    pub(crate) fn git_config(&self) -> Option<&Path> {
        self.git_config.as_deref()
    }

    /// ADR-0160 Amendment C, decision 1: the agent's token made again from `process`'s primary token (the holder's, which assigns
    /// it: a restricted copy of another process's token cannot be assigned by that process, T1), with the same restricting list.
    /// `process` needs `PROCESS_QUERY_LIMITED_INFORMATION`. Called by [`crate::winkeep::KeptConfinement::new`] on the holder's pinned
    /// handle.
    pub(crate) fn token_from(&mut self, process: HANDLE) -> io::Result<()> {
        let readers = self
            .readers_text
            .as_deref()
            .map(Sid::from_string)
            .transpose()?;
        self.token = restricted_token_from(process, &self.sid, readers.as_ref())?;
        Ok(())
    }

    /// The agent's SID as text.
    pub(crate) fn sid_text(&self) -> &str {
        &self.sid_text
    }

    /// t-11636 slice 4b (Amendment C decision 4): rewrites this run's ledger's `#owner` line under the ledger lock: to `owner` (the
    /// holder's pid and creation time, the link's pinned pair) before `Keep`, or back to this process with `None` when the kept start
    /// failed after it. The rest of the ledger is unchanged. All or nothing (agent-249's read of part A): the new text is written to an
    /// owner-only file beside the ledger and renamed over it (`write_private_durable`), so a node killed or a full disk leaves the old
    /// ledger whole, never a torn one that recovery could not read. Every other reader of the ledger folder holds the same lock, so none
    /// sees the file beside it.
    pub(crate) fn set_owner(&self, owner: Option<(u32, u64)>) -> io::Result<()> {
        let _lock = LedgerLock::acquire();
        let text = std::fs::read_to_string(&self.ledger)?;
        let (first, rest) = text.split_once('\n').ok_or(io::ErrorKind::InvalidData)?;
        if !first.starts_with("#owner\t") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let line = match owner {
            Some((pid, started)) => format!("#owner\t{pid}\t{started}\n"),
            None => owner_line(),
        };
        crate::write_private_durable(&self.ledger, format!("{line}{rest}").as_bytes())
    }

    /// t-11636 slice 4b: the grants now belong to the kept agent (`Keep` succeeded): dropping this takes nothing back. Undone by
    /// [`Self::release`], once the node has proven the agent's job over.
    pub(crate) fn keep(&mut self) {
        self.kept = true;
    }

    /// t-11636 slice 4b: the kept agent's job is over; dropping this takes the grants back as for the node's own start.
    pub(crate) fn release(&mut self) {
        self.kept = false;
    }

    /// The token's restricting SIDs as text, in the order [`restricted_token`] lists them: what decision 2's check expects.
    pub(crate) fn restricting_sids(&self) -> Vec<String> {
        let mut sids = vec![self.sid_text.clone()];
        sids.extend(self.readers_text.clone());
        sids.extend([EVERYONE.to_string(), USERS.to_string()]);
        sids
    }
}

impl Drop for Confinement {
    fn drop(&mut self) {
        // t-11636 slice 4b: a kept agent's grants outlive this value; its ledger names the holder, whose end recovery waits for.
        if self.kept {
            return;
        }
        let mut all_removed = true;
        let _lock = LedgerLock::acquire();
        // The window station and desktop entries (t-817 (b)), unless a relaunch of the same agent (same SID) still uses them.
        // When an object could not be opened at the start (its entry may have gone on all the same), it is taken back by name.
        if let Some(window) = &self.window {
            if !line_in_use_elsewhere(&window.line, &self.ledger) {
                if window.objects.len() == 2 {
                    for object in &window.objects {
                        if object.has_entry(self.sid.0)
                            && object.change(self.sid.0, 0, false).is_err()
                        {
                            all_removed = false;
                        }
                    }
                } else if let Some((_, rest)) = window.line.split_once('\t') {
                    if !recover_window_line(rest) {
                        all_removed = false;
                    }
                }
            }
        }
        // Labels first (setting them may need the self-grant), each only when no other live agent still uses that folder.
        for path in &self.labelled {
            let line = format!("{LABEL_LINE}\t{}", ledger_path(path));
            if !line_in_use_elsewhere(&line, &self.ledger) && !take_label_back(path) {
                all_removed = false;
            }
        }
        // The self-grant belongs to the folder, like the label: whichever agent ends last takes it back, also when another agent added it.
        if let Some(logon) = &self.logon {
            for path in &self.labelled {
                let line = wo_line(path, &self.logon_text);
                if !line_in_use_elsewhere(&line, &self.ledger)
                    && has_explicit_ace_for(path, logon.psid())
                    && change_acl(path, logon.psid(), 0, false).is_err()
                {
                    all_removed = false;
                }
            }
        }
        // Owner-listed sockets, through a handle to each (see `open_socket`): the entry unless a relaunch still uses it, the label unless
        // another live agent does.
        for (path, label) in &self.sockets {
            let entry = !line_in_use_elsewhere(&socket_line(path, &self.sid_text), &self.ledger);
            let label = *label && !line_in_use_elsewhere(&socket_label_line(path), &self.ledger);
            if entry && !take_socket_back(path, self.sid.0, label) {
                all_removed = false;
            }
        }
        // A relaunch of the same agent keeps its SID; while that spawn's ledger lists the same entry, it is still in use. The line names
        // no access level: if two spawns of one agent got the same folder at different levels (a policy change between them), the
        // merged, stronger entry stays until the last of them ends. It belongs to the same agent, never to another one.
        let sid_line = |p: &Path| format!("{}\t{}", self.sid_text, ledger_path(p));
        for path in &self.granted {
            // A path recorded but never changed (the start failed on it) has no entry to take back.
            if !line_in_use_elsewhere(&sid_line(path), &self.ledger)
                && has_explicit_ace_for(path, self.sid.0)
                && change_acl(path, self.sid.0, 0, false).is_err()
            {
                all_removed = false;
            }
        }
        for path in &self.granted_here {
            let line = format!("{}\t{HERE_MARK}", sid_line(path));
            if !line_in_use_elsewhere(&line, &self.ledger)
                && change_acl_here(path, self.sid.0, 0, false).is_err()
            {
                all_removed = false;
            }
        }
        // A failed removal keeps the ledger so recovery retries; the SID dies with the agent either way. Its owner line is marked ended:
        // this spawn no longer uses any of it, so a later spawn of the same agent does not count these entries as in use (and takes
        // them back when it ends), and recovery treats the ledger as stale.
        if all_removed {
            let _ = std::fs::remove_file(&self.ledger);
        } else if let Ok(text) = std::fs::read_to_string(&self.ledger) {
            let rest = text.split_once('\n').map_or("", |(_, rest)| rest);
            let _ = std::fs::write(&self.ledger, format!("{ENDED_OWNER}\n{rest}"));
        }
    }
}

/// The SID of the user this process runs as, as text.
pub(crate) fn current_user_sid_text() -> io::Result<String> {
    // SAFETY: the pseudo handle of this process needs no closing.
    user_sid_text_of(unsafe { GetCurrentProcess() })
}

/// Whether process `pid` may be taken for this user's own (M2.6, T79: the node checks that the pipe it reached is served by its own
/// user's holder): [`trusted_as_this_user`] on both tokens. A process whose token cannot be read (another user's, as a rule) is not.
/// [`process_runs_as_this_user`] for a process already opened (a handle with PROCESS_QUERY_LIMITED_INFORMATION): the check runs on that
/// handle, so it cannot reach another process than the one the handle names (review of M2.6, finding 3a).
pub(crate) fn handle_runs_as_this_user(process: HANDLE) -> bool {
    // SAFETY: the pseudo handle of this process needs no closing.
    let mine = token_facts_of(unsafe { GetCurrentProcess() });
    match (token_facts_of(process), mine) {
        (Ok(theirs), Ok(mine)) => trusted_as_this_user(&theirs, &mine),
        _ => false,
    }
}

pub(crate) fn process_runs_as_this_user(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: plain call; the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    let theirs = token_facts_of(process);
    // SAFETY: opened above, closed once.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(process) };
    // SAFETY: the pseudo handle of this process needs no closing.
    let mine = token_facts_of(unsafe { GetCurrentProcess() });
    match (theirs, mine) {
        (Ok(theirs), Ok(mine)) => trusted_as_this_user(&theirs, &mine),
        _ => false,
    }
}

/// What the holder check needs to know of a process's token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TokenFacts {
    /// The user's SID, as text.
    pub(crate) user: String,
    /// A restricted token (one with restricting SIDs, as a confined agent's: ADR-0050).
    pub(crate) restricted: bool,
    /// The mandatory integrity level's RID (Low 0x1000, Medium 0x2000, High 0x3000, System 0x4000).
    pub(crate) integrity: u32,
    /// An AppContainer token.
    pub(crate) app_container: bool,
}

/// M2.6 (T79): a process the node may take for this user's own holder: the same user, not restricted, not in an AppContainer, and at
/// this process's integrity level or higher. A confined agent runs as the same user but restricted and at Low integrity (ADR-0050
/// Amendment B), so it can never pass for the holder even when it creates the holder's pipe first.
pub(crate) fn trusted_as_this_user(theirs: &TokenFacts, mine: &TokenFacts) -> bool {
    theirs.user == mine.user
        && !theirs.restricted
        && !theirs.app_container
        && theirs.integrity >= mine.integrity
}

/// The [`TokenFacts`] of `process` (a handle with PROCESS_QUERY_LIMITED_INFORMATION, or this process's pseudo handle).
fn token_facts_of(process: HANDLE) -> io::Result<TokenFacts> {
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, TokenIsAppContainer, TokenRestrictedSids,
        TOKEN_GROUPS,
    };
    let mut token: HANDLE = null_mut();
    // SAFETY: a process handle as above and an out pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(last_error());
    }
    let token = Token(token);
    let user = token_user_sid_text(token.0)?;
    // Restricted: the token has restricting SIDs. Read as a list, so a query that fails is an error (the process does not pass),
    // where `IsTokenRestricted` would answer "not restricted".
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(token.0, TokenRestrictedSids, null_mut(), 0, &mut needed) };
    let bytes = (needed as usize).max(std::mem::size_of::<TOKEN_GROUPS>());
    let mut groups = vec![0u64; bytes.div_ceil(8)];
    // SAFETY: `groups` is at least `needed` bytes, pointer-aligned.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenRestrictedSids,
            groups.as_mut_ptr().cast(),
            (groups.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: GetTokenInformation(TokenRestrictedSids) wrote a TOKEN_GROUPS at the start of `groups`.
    let restricted = unsafe { (*(groups.as_ptr().cast::<TOKEN_GROUPS>())).GroupCount } != 0;
    let mut container = 0u32;
    let mut got = 0u32;
    // SAFETY: a u32 out-buffer of the size given (TokenIsAppContainer answers a DWORD).
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenIsAppContainer,
            (&mut container as *mut u32).cast(),
            4,
            &mut got,
        )
    } == 0
    {
        return Err(last_error());
    }
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(token.0, TokenIntegrityLevel, null_mut(), 0, &mut needed) };
    let bytes = (needed as usize).max(std::mem::size_of::<TOKEN_MANDATORY_LABEL>());
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    // SAFETY: `buf` is at least `needed` bytes, pointer-aligned.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: GetTokenInformation(TokenIntegrityLevel) wrote a TOKEN_MANDATORY_LABEL at the start of `buf`; its SID's last
    // sub-authority is the level's RID.
    let integrity = unsafe {
        let label = &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>());
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        if count == 0 {
            return Err(io::Error::other("integrity label"));
        }
        *GetSidSubAuthority(label.Label.Sid, u32::from(count) - 1)
    };
    Ok(TokenFacts {
        user,
        restricted,
        integrity,
        app_container: container != 0,
    })
}

/// The user SID of `token` (TOKEN_QUERY), as text.
pub(crate) fn token_user_sid_text(token: HANDLE) -> io::Result<String> {
    use windows_sys::Win32::Security::{TokenUser, TOKEN_USER};
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed) };
    let bytes = (needed as usize).max(std::mem::size_of::<TOKEN_USER>());
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    // SAFETY: `buf` is at least `needed` bytes, pointer-aligned.
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: GetTokenInformation(TokenUser) wrote a TOKEN_USER at the start of `buf`.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    sid_text(user.User.Sid)
}

/// The SID of the user `process` runs as, as text.
fn user_sid_text_of(process: HANDLE) -> io::Result<String> {
    use windows_sys::Win32::Security::{TokenUser, TOKEN_USER};
    let mut own: HANDLE = null_mut();
    // SAFETY: a process handle with PROCESS_QUERY_LIMITED_INFORMATION (or this process's pseudo handle) and an out pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut own) } == 0 {
        return Err(last_error());
    }
    let own = Token(own);
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(own.0, TokenUser, null_mut(), 0, &mut needed) };
    // u64 units: the structure read from it needs pointer alignment, which a byte vector does not promise.
    let bytes = (needed as usize).max(std::mem::size_of::<TOKEN_USER>());
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    // SAFETY: `buf` is `needed` bytes.
    if unsafe {
        GetTokenInformation(
            own.0,
            TokenUser,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: GetTokenInformation(TokenUser) wrote a TOKEN_USER at the start of `buf`.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    sid_text(user.User.Sid)
}

/// The SID that owns what this process creates (its token's default owner: the user, or the Administrators group when the process runs
/// elevated), as text.
pub(crate) fn current_owner_sid_text() -> io::Result<String> {
    use windows_sys::Win32::Security::{TokenOwner, TOKEN_OWNER};
    let mut own: HANDLE = null_mut();
    // SAFETY: the pseudo handle of this process and an out pointer.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut own) } == 0 {
        return Err(last_error());
    }
    let own = Token(own);
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(own.0, TokenOwner, null_mut(), 0, &mut needed) };
    // u64 units: the structure read from it needs pointer alignment, which a byte vector does not promise.
    let bytes = (needed as usize).max(std::mem::size_of::<TOKEN_OWNER>());
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    // SAFETY: `buf` is `needed` bytes.
    if unsafe {
        GetTokenInformation(
            own.0,
            TokenOwner,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    // SAFETY: GetTokenInformation(TokenOwner) wrote a TOKEN_OWNER at the start of `buf`.
    let owner = unsafe { &*(buf.as_ptr().cast::<TOKEN_OWNER>()) };
    sid_text(owner.Owner)
}

/// `S-1-...` for a SID.
pub(crate) fn sid_text(sid: PSID) -> io::Result<String> {
    let mut s: *mut u16 = null_mut();
    // SAFETY: a valid SID and an out pointer to a LocalAlloc'd string.
    if unsafe { ConvertSidToStringSidW(sid, &mut s) } == 0 {
        return Err(last_error());
    }
    // SAFETY: a NUL-terminated string from the call above.
    let len = (0..).take_while(|&i| unsafe { *s.add(i) } != 0).count();
    // SAFETY: `len` u16s are valid at `s`.
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(s, len) });
    // SAFETY: allocated by ConvertSidToStringSidW.
    unsafe { LocalFree(s.cast()) };
    Ok(text)
}

/// Sets `token`'s default DACL (for objects its process creates without one) from an SDDL `D:` string.
fn set_default_dacl(token: HANDLE, sddl: &str) -> io::Result<()> {
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, TokenDefaultDacl, TOKEN_DEFAULT_DACL,
    };
    let mut sd = null_mut();
    // SAFETY: a valid NUL-terminated string and an out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl.as_ref()).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    let (mut present, mut defaulted, mut dacl) = (0i32, 0i32, null_mut::<ACL>());
    // SAFETY: `sd` is valid until freed below.
    unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) };
    let info = TOKEN_DEFAULT_DACL { DefaultDacl: dacl };
    // SAFETY: a token we own with default-adjust access; `dacl` lives until `sd` is freed.
    let ok = unsafe {
        SetTokenInformation(
            token,
            TokenDefaultDacl,
            (&info as *const TOKEN_DEFAULT_DACL).cast(),
            std::mem::size_of::<TOKEN_DEFAULT_DACL>() as u32,
        )
    };
    // SAFETY: allocated by the conversion above.
    unsafe { LocalFree(sd) };
    if ok == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

// ADR-0050 Amendment F (t-10854): one lasting "program readers" SID per machine. A program tree (a path-named program's folder, an
// npm shim's one package: `Sandbox::programs`) is granted to it once and kept, so the walk over the tree is paid at the first confined
// start only, not at every start and end. The SID is in a confined token's restricting list only while that run reads such a tree; no
// default DACL, window station, socket, label or mesh object ever names it.

/// The first line of the program readers file: the SID.
const READERS_SID_LINE: &str = "sid";
/// A tree whose grant went through.
const READERS_KEPT_LINE: &str = "kept";
/// A tree whose grant was started and not yet seen through (a crash in the walk): granted again at the next start, taken back by
/// `forget-programs` all the same.
const READERS_PENDING_LINE: &str = "pending";

/// One tree on the program readers list: whether its grant went through, the folder's identity when it was granted (volume serial,
/// file ID), and its path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeptRoot {
    done: bool,
    id: (u64, u128),
    path: PathBuf,
}

/// The machine's program readers SID and its list of kept trees, in one owner-only file the node names
/// (`Sandbox::program_readers`), so the two never part.
struct ProgramReaders {
    file: PathBuf,
    sid_text: String,
    sid: Sid,
    roots: Vec<KeptRoot>,
}

impl ProgramReaders {
    /// The file as it is; `None` when there is none.
    fn read(file: &Path) -> io::Result<Option<Self>> {
        match std::fs::read_to_string(file) {
            Ok(text) => Self::parse(file, &text).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The file, made with a fresh SID and no tree when there is none.
    fn open(file: &Path) -> io::Result<Self> {
        if let Some(r) = Self::read(file)? {
            return Ok(r);
        }
        let sid_text = random_sid_string()?;
        let made = Self {
            file: file.to_path_buf(),
            sid: Sid::from_string(&sid_text)?,
            sid_text,
            roots: Vec::new(),
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        made.save()?;
        Ok(made)
    }

    fn parse(file: &Path, text: &str) -> io::Result<Self> {
        let mut sid_text = None;
        let mut roots = Vec::new();
        for line in text.lines() {
            let mut fields = line.splitn(3, '\t');
            match (fields.next(), fields.next(), fields.next()) {
                (Some(READERS_SID_LINE), Some(sid), None) if sid_text.is_none() => {
                    sid_text = Some(sid.to_string());
                }
                (
                    Some(state @ (READERS_KEPT_LINE | READERS_PENDING_LINE)),
                    Some(id),
                    Some(path),
                ) => {
                    let id = parse_object_id(id).ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "a program readers line")
                    })?;
                    roots.push(KeptRoot {
                        done: state == READERS_KEPT_LINE,
                        id,
                        path: path_from_ledger(path),
                    });
                }
                (Some(""), None, None) => {}
                // A line not understood makes the whole file unreadable, so the next save never drops a tree that may still carry the
                // SID's entry: starts are refused (the guard fails closed) and the doctor names the file.
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "a program readers line",
                    ))
                }
            }
        }
        let sid_text = sid_text
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no program readers SID"))?;
        Ok(Self {
            file: file.to_path_buf(),
            sid: Sid::from_string(&sid_text)?,
            sid_text,
            roots,
        })
    }

    fn save(&self) -> io::Result<()> {
        let mut text = format!("{READERS_SID_LINE}\t{}\n", self.sid_text);
        for r in &self.roots {
            let state = if r.done {
                READERS_KEPT_LINE
            } else {
                READERS_PENDING_LINE
            };
            text.push_str(&format!(
                "{state}\t{:x}:{:x}\t{}\n",
                r.id.0,
                r.id.1,
                ledger_path(&r.path)
            ));
        }
        crate::write_private(&self.file, text.as_bytes())
    }

    fn position(&self, path: &Path) -> Option<usize> {
        let key = line_key(&ledger_path(path));
        self.roots
            .iter()
            .position(|r| line_key(&ledger_path(&r.path)) == key)
    }

    /// Records `path` (with `id`) as granted (`done`) or being granted, in the file at once.
    fn record(&mut self, path: &Path, id: (u64, u128), done: bool) -> io::Result<()> {
        let root = KeptRoot {
            done,
            id,
            path: path.to_path_buf(),
        };
        match self.position(path) {
            Some(i) => self.roots[i] = root,
            None => self.roots.push(root),
        }
        self.save()
    }

    fn drop_root(&mut self, path: &Path) -> io::Result<()> {
        if let Some(i) = self.position(path) {
            self.roots.remove(i);
            self.save()?;
        }
        Ok(())
    }

    /// Grants the tree at `path` to the SID and keeps it, unless it carries the grant already. `true` when the tree is (now) read
    /// through this SID; `false` sends it back to the run's own grant (a tree whose permissions the user may not change, a link, a
    /// folder that cannot be opened as itself, or a grant that failed).
    fn keep(&mut self, path: &Path) -> bool {
        // Held over the check and the walk: the folder cannot be renamed or replaced under the grant (no FILE_SHARE_DELETE).
        let Some((root, id)) = open_kept_root(path) else {
            return false;
        };
        let listed = self
            .position(path)
            .is_some_and(|i| self.roots[i].done && self.roots[i].id == id);
        if listed && has_kept_read(&root, self.sid.0) {
            return true;
        }
        // Journalled before the walk, so a crash in it leaves a tree that the next start grants again and that forget takes back.
        if self.record(path, id, false).is_err() {
            return false;
        }
        match change_acl(path, self.sid.0, READ_MASK, true) {
            Ok(()) => self.record(path, id, true).is_ok(),
            Err(e) => {
                if first_time_left_out(path) {
                    eprintln!(
                        "agora-platform: confinement: program read grant on {} left to the run: {e}",
                        path.display()
                    );
                }
                // The walk may have written the root (and some of the tree) before it was refused further down (agent-249's read):
                // the line is dropped only when the root, looked at through the handle still held, carries no entry of the SID.
                // Otherwise it stays listed as pending, so the next start grants it again and forget takes it back.
                if !has_kept_read(&root, self.sid.0) {
                    let _ = self.drop_root(path);
                }
                drop(root);
                false
            }
        }
    }
}

fn parse_object_id(text: &str) -> Option<(u64, u128)> {
    let (volume, file) = text.split_once(':')?;
    Some((
        u64::from_str_radix(volume, 16).ok()?,
        u128::from_str_radix(file, 16).ok()?,
    ))
}

/// The folder at `path` opened as itself (never a link or junction followed), shared for reading and writing but not for deleting, so
/// it cannot be renamed or replaced while the handle is open, with its identity. `None` for anything that is not a plain folder.
fn open_kept_root(path: &Path) -> Option<(std::fs::File, (u64, u128))> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    // READ_CONTROL and WRITE_DAC (a folder whose permissions the user may not change, `Program Files`, is never kept, and costs no
    // journal write at each start) and the attributes.
    let file = std::fs::OpenOptions::new()
        .access_mode(0x0002_0000 | 0x0004_0000 | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let info = crate::windows::file_info(&file).ok()?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return None;
    }
    let id = crate::windows::volume_file_id(&file).ok()?;
    Some((file, id))
}

/// Whether the folder open as `root` carries the SID's own read entry, passed to everything below it (not inherited from above).
fn has_kept_read(root: &std::fs::File, sid: PSID) -> bool {
    use std::os::windows::io::AsRawHandle;
    let (mut dacl, mut descriptor) = (null_mut::<ACL>(), null_mut());
    // SAFETY: a live handle with READ_CONTROL; out pointers freed below.
    let err = unsafe {
        GetSecurityInfo(
            root.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    let mut found = false;
    if err == 0 && !dacl.is_null() {
        // SAFETY: a valid ACL from the call above.
        let count = unsafe { (*dacl).AceCount };
        for i in 0..u32::from(count) {
            let mut ace = null_mut();
            // SAFETY: index within AceCount.
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                continue;
            }
            // SAFETY: every ACE starts with an ACE_HEADER. Type 0 is allowed; flags: OBJECT_INHERIT 0x1, CONTAINER_INHERIT 0x2,
            // INHERITED 0x10.
            let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
            if header.AceType != 0 || header.AceFlags & 0x10 != 0 || header.AceFlags & 0x3 != 0x3 {
                continue;
            }
            // SAFETY: type 0 is an ACCESS_ALLOWED_ACE.
            let allowed = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
            let ace_sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
            // SAFETY: both are valid SIDs.
            if allowed.Mask & READ_MASK == READ_MASK && unsafe { EqualSid(ace_sid, sid) } != 0 {
                found = true;
                break;
            }
        }
    }
    if !descriptor.is_null() {
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(descriptor) };
    }
    found
}

/// Whether `a` and `b` are the same folder or one holds the other, as written or once resolved.
fn nested(a: &Path, b: &Path) -> bool {
    let near = |x: &Path, y: &Path| {
        let (x, y) = (line_key(&ledger_path(x)), line_key(&ledger_path(y)));
        let (x, y) = (x.trim_end_matches('\\'), y.trim_end_matches('\\'));
        x == y || x.starts_with(&format!("{y}\\")) || y.starts_with(&format!("{x}\\"))
    };
    near(a, b)
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if near(&x, &y)
        )
}

/// Whether `dir` lies in a git checkout (a `.git` in it or a folder above it) or holds one directly below it: a project's own program
/// (`node_modules\.bin`, a tool in the project) is never kept, so no project folder is opened to every confined agent.
fn in_or_holds_checkout(dir: &Path) -> bool {
    // A `.git` that cannot be looked at may be one: such a tree is not kept.
    dir.ancestors().any(|a| may_exist(&a.join(".git")))
        || std::fs::read_dir(dir)
            .is_ok_and(|entries| entries.flatten().any(|e| may_exist(&e.path().join(".git"))))
}

/// The program trees of `sandbox` that may be kept: each listed once, read (not written) by this run, and neither at, below nor above
/// a folder the run may write (its worktree, its private temp folder): a program inside a worktree must never give every confined agent
/// a lasting read of that worktree, nor in or holding a git checkout. The node has already judged each by `program_folder_opened`'s
/// refusals.
fn keepable_programs(sandbox: &Sandbox, live_writes: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in &sandbox.programs {
        if !sandbox.read.contains(p)
            || out.contains(p)
            || !p.is_absolute()
            || sandbox.write.iter().any(|w| nested(p, w))
            || live_writes.iter().any(|w| nested(p, w))
            || in_or_holds_checkout(p)
        {
            continue;
        }
        out.push(p.clone());
    }
    out
}

/// ADR-0050 Amendment F, 4: takes the program readers SID's entry off every tree on its list, each opened as itself and checked to be
/// the folder recorded, and empties the list. Refused (`WouldBlock`) while a node's confined agent runs: its reads would go from under
/// it.
pub(crate) fn forget_program_reads(file: &Path) -> io::Result<crate::ProgramReadsForgotten> {
    let _lock = LedgerLock::acquire();
    if live_ledgers(&ledger_dir()) {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "confined agents are running",
        ));
    }
    forget_in(file)
}

fn forget_in(file: &Path) -> io::Result<crate::ProgramReadsForgotten> {
    let mut done = crate::ProgramReadsForgotten::default();
    let Some(mut readers) = ProgramReaders::read(file)? else {
        return Ok(done);
    };
    let mut left = Vec::new();
    for root in std::mem::take(&mut readers.roots) {
        match open_kept_root(&root.path) {
            None => match std::fs::symlink_metadata(&root.path) {
                Err(_) => done.gone.push(root.path),
                // A link, a junction or a file under the name now: not the folder granted.
                Ok(m) if !m.is_dir() || is_reparse(&m) => done.replaced.push(root.path),
                // The folder is there but cannot be opened to change it: kept on the list.
                Ok(_) => {
                    done.failed.push(root.path.clone());
                    left.push(root);
                }
            },
            // Another folder under the recorded name (moved, replaced): its permissions are not ours to change.
            Some((_, id)) if id != root.id => done.replaced.push(root.path),
            Some((held, _)) => match change_acl(&root.path, readers.sid.0, READ_MASK, false) {
                Ok(()) => done.forgotten.push(root.path),
                Err(_) => {
                    drop(held);
                    done.failed.push(root.path.clone());
                    left.push(root);
                }
            },
        }
    }
    readers.roots = left;
    readers.save()?;
    Ok(done)
}

/// ADR-0050 Amendment F: the trees the program readers file lists, read only, for `agora doctor`. Empty where there is no file.
pub(crate) fn program_reads_kept(file: &Path) -> io::Result<Vec<crate::KeptProgramRead>> {
    Ok(ProgramReaders::read(file)?
        .map(|r| {
            r.roots
                .into_iter()
                .map(|root| crate::KeptProgramRead {
                    path: root.path,
                    complete: root.done,
                })
                .collect()
        })
        .unwrap_or_default())
}

/// The folders that running agents write (each live ledger's labelled folders, in `dir`): a tree holding or inside one is never kept,
/// or a running agent's worktree would take the tree's entry for every confined agent (the guard checks only the starting run's).
/// None when a ledger there cannot be read (F517902): what it lists is unknown, so no tree is kept for this run.
fn live_writes(dir: &Path) -> Option<Vec<PathBuf>> {
    let entries = match ledger_entries(dir) {
        Ok(Some(entries)) => entries,
        Ok(None) => return Some(Vec::new()),
        Err(()) => return None,
    };
    let mut out = Vec::new();
    for path in entries {
        if !path.extension().is_some_and(|x| x == "acl") {
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                unreadable_ledger(&path, &err);
                return None;
            }
        };
        if !text.lines().next().is_some_and(owner_alive) {
            continue;
        }
        out.extend(text.lines().filter_map(|l| {
            l.strip_prefix(LABEL_LINE)
                .and_then(|rest| rest.strip_prefix('\t'))
                .map(path_from_ledger)
        }));
    }
    Some(out)
}

/// Whether a ledger in `dir` belongs to a node that still runs (a confined agent of it may run).
fn live_ledgers(dir: &Path) -> bool {
    let entries = match ledger_entries(dir) {
        Ok(Some(entries)) => entries,
        Ok(None) => return false,
        // M1: a ledger folder that cannot be listed may hold a running node's ledger.
        Err(()) => return true,
    };
    // F517902: a ledger there that cannot be read (but was not removed since the listing) may be a running node's: it counts as live.
    entries.into_iter().any(|path| {
        path.extension().is_some_and(|x| x == "acl")
            && match std::fs::read_to_string(&path) {
                Ok(t) => t.lines().next().is_some_and(owner_alive),
                Err(err) if err.kind() == io::ErrorKind::NotFound => false,
                Err(err) => {
                    unreadable_ledger(&path, &err);
                    true
                }
            }
    })
}

/// The current process's token, restricted: every privilege dropped, and the restricting list is the agent's SID, `Everyone` and
/// `Users`. Not the logon SID (t-817 (b)): every normally started process of the user grants it `PROCESS_TERMINATE` (`0x121411`), so
/// an agent holding it could end the node, the holder and the person's shell (T100), and the session's `Local\` namespace lets it make
/// objects there. Nor `RESTRICTED` (`S-1-5-12`, ADR-0050 Amendment C as first written): the user's registry hive grants it read. The
/// window station and desktop, which needed the logon SID, give the agent's own SID what it needs instead (`WINSTA_MASK`).
fn restricted_token(agent: &Sid, readers: Option<&Sid>) -> io::Result<Token> {
    // SAFETY: the pseudo handle of this process needs no closing.
    restricted_token_from(unsafe { GetCurrentProcess() }, agent, readers)
}

/// `Everyone` and `Users`: the two restricting SIDs every confined agent's token lists after its own.
pub(crate) const EVERYONE: &str = "S-1-1-0";
pub(crate) const USERS: &str = "S-1-5-32-545";

/// [`restricted_token`] made from `source`'s primary token (ADR-0160 Amendment C: the holder's), with the same recipe. `source`: a
/// process handle with `PROCESS_QUERY_LIMITED_INFORMATION`, or this process's pseudo handle.
pub(crate) fn restricted_token_from(
    source: HANDLE,
    agent: &Sid,
    readers: Option<&Sid>,
) -> io::Result<Token> {
    let mut own: HANDLE = null_mut();
    // SAFETY: a process handle as above and an out pointer.
    if unsafe {
        OpenProcessToken(
            source,
            // TOKEN_ADJUST_DEFAULT (0x80): the restricted copy's integrity level is lowered below.
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | 0x80,
            &mut own,
        )
    } == 0
    {
        return Err(last_error());
    }
    let own = Token(own);

    let everyone = Sid::from_string(EVERYONE)?;
    let users = Sid::from_string(USERS)?;
    // ADR-0050 Amendment F: the machine's program readers SID, only for a run that reads a kept program tree.
    let mut sids = vec![agent.0];
    sids.extend(readers.map(|r| r.0));
    sids.extend([everyone.0, users.0]);
    let list: Vec<SID_AND_ATTRIBUTES> = sids
        .into_iter()
        .map(|sid| SID_AND_ATTRIBUTES {
            Sid: sid,
            Attributes: 0,
        })
        .collect();
    let mut restricted: HANDLE = null_mut();
    // SAFETY: `list` and the SIDs it points to outlive the call.
    let ok = unsafe {
        CreateRestrictedToken(
            own.0,
            DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            list.len() as u32,
            list.as_ptr(),
            &mut restricted,
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    let restricted = Token(restricted);
    // Amendment B, 2: Low integrity, so anything labelled Medium (everything not labelled) refuses writes whatever its ACL says.
    let low = Sid::from_string("S-1-16-4096")?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: low.0,
            Attributes: 0x20, // SE_GROUP_INTEGRITY
        },
    };
    // Objects the agent creates itself (its own process and threads, the pipes `cmd` makes for `a | b`, events) get the token's default
    // DACL. The user's default names the user and SYSTEM, and the user alone does not pass the restricting check, so the agent could
    // not open what it just made ("Not enough memory resources" from `cmd`). The user's SID passes the first check and the agent's SID
    // the second; no other confined agent holds both, so none can open this agent's process (review of #273, 1: no group that every
    // confined agent holds, such as `Everyone`, is named).
    let agent_text = sid_text(agent.0)?;
    // The source's user (the same as this process's wherever the caller checked it: decision 2 compares them again on the process).
    let user_text = token_user_sid_text(own.0)?;
    set_default_dacl(
        restricted.0,
        &format!("D:(A;;GA;;;SY)(A;;GA;;;{user_text})(A;;GA;;;{agent_text})"),
    )?;
    // The size covers the structure and the 12-byte Low SID it points to.
    let size = (std::mem::size_of::<TOKEN_MANDATORY_LABEL>() + 12) as u32;
    // SAFETY: a token we own with default-adjust access; `label` and `low` outlive the call.
    if unsafe {
        SetTokenInformation(
            restricted.0,
            TokenIntegrityLevel,
            (&label as *const TOKEN_MANDATORY_LABEL).cast(),
            size,
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(restricted)
}

#[cfg(test)]
/// Runs `f` on a thread that wears the token every confined agent gets (a fresh agent SID), so what `f` opens meets the agent's own
/// access check (t-11529: a job's name).
pub(crate) fn as_confined<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> io::Result<T> {
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TokenImpersonation,
        TOKEN_IMPERSONATE,
    };
    use windows_sys::Win32::System::Threading::SetThreadToken;
    let agent = Sid::from_string(&random_sid_string()?)?;
    let token = restricted_token(&agent, None)?;
    let mut imp: HANDLE = null_mut();
    // SAFETY: a token made by CreateRestrictedToken (full access) and an out pointer.
    if unsafe {
        DuplicateTokenEx(
            token.0,
            TOKEN_IMPERSONATE | TOKEN_QUERY,
            null(),
            SecurityImpersonation,
            TokenImpersonation,
            &mut imp,
        )
    } == 0
    {
        return Err(last_error());
    }
    let imp = Token(imp);
    let raw = imp.0 as usize;
    let out = std::thread::spawn(move || {
        // SAFETY: an impersonation token that outlives this thread (joined below), set on this thread only.
        if unsafe { SetThreadToken(null(), raw as HANDLE) } == 0 {
            return Err(last_error());
        }
        let out = f();
        // SAFETY: undoes this thread's impersonation.
        unsafe { RevertToSelf() };
        Ok(out)
    })
    .join()
    .map_err(|_| io::Error::other("confined thread"))?;
    drop(imp);
    out
}

#[cfg(test)]
/// T100, t-817: whether a confined agent's token may open the process `pid` for ending (`PROCESS_TERMINATE`). The token every confined
/// agent gets is worn by one thread, which asks the kernel for that process: the same access check the agent's own `OpenProcess` meets.
/// Since t-817 (b) the answer is no for every process the user started the normal way (their DACL grants the logon SID, which the
/// token no longer holds); the Medium label alone never refused it.
fn confined_can_end(pid: u32) -> io::Result<bool> {
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TokenImpersonation,
        TOKEN_IMPERSONATE,
    };
    use windows_sys::Win32::System::Threading::{SetThreadToken, PROCESS_TERMINATE};
    let agent = Sid::from_string(&random_sid_string()?)?;
    let token = restricted_token(&agent, None)?;
    let mut imp: HANDLE = null_mut();
    // SAFETY: a token made by CreateRestrictedToken (full access) and an out pointer.
    if unsafe {
        DuplicateTokenEx(
            token.0,
            TOKEN_IMPERSONATE | TOKEN_QUERY,
            null(),
            SecurityImpersonation,
            TokenImpersonation,
            &mut imp,
        )
    } == 0
    {
        return Err(last_error());
    }
    let imp = Token(imp);
    let raw = imp.0 as usize;
    let out = std::thread::spawn(move || {
        // SAFETY: an impersonation token that outlives this thread (joined below), set on this thread only.
        if unsafe { SetThreadToken(null(), raw as HANDLE) } == 0 {
            return Err(last_error());
        }
        // SAFETY: a plain open; the handle, if any, is closed at once.
        let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        let opened = !h.is_null();
        if opened {
            // SAFETY: opened above, closed once.
            unsafe { CloseHandle(h) };
        }
        // SAFETY: undoes this thread's impersonation.
        unsafe { RevertToSelf() };
        Ok(opened)
    })
    .join()
    .map_err(|_| io::Error::other("probe thread"))?;
    drop(imp);
    out
}

/// Removes the entries a crashed node left behind. Call it once when the node starts, before any agent is running.
pub(crate) fn recover_stale() {
    recover_in(&ledger_dir());
}

fn recover_in(ledgers: &Path) {
    let Ok(dir) = std::fs::read_dir(ledgers) else {
        return;
    };
    for entry in dir.flatten() {
        let path = entry.path();
        // Where its folders are, looked up before the lock (a share that does not answer can take many seconds); a ledger that changes
        // meanwhile has its new folders looked up under the lock.
        let places = match std::fs::read_to_string(&path) {
            Ok(text)
                if owner_change_writer(&path).is_none()
                    && !text.lines().next().is_some_and(owner_alive) =>
            {
                ledger_places(&text)
            }
            _ => std::collections::HashMap::new(),
        };
        // One stale ledger at a time under the lock, so a starting agent never counts on a label this is removing.
        let _lock = LedgerLock::acquire();
        // t-11636 slice 4b: the file a ledger's owner change was being written to (`Confinement::set_owner`, renamed over the ledger
        // when whole) is never read as a ledger: the ledger itself still lists everything. Left by a node that ended before the rename,
        // it is removed; one whose writer still runs (or whose pid now names another process) is left alone.
        if let Some(writer) = owner_change_writer(&path) {
            if crate::process_start_time(writer).is_none() {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        // A ledger renamed away or removed since the folder was listed: nothing to do for it, and the others go on.
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // A ledger of a node that is still running belongs to agents that need their permissions.
        if text.lines().next().is_some_and(owner_alive) {
            continue;
        }
        recover_one_with(&path, &text, &places);
    }
}

/// The entries of the ledger folder `dir` (agent-305's M1 of the F517902 read): `Ok(None)` only when it is not there (no agent ever
/// ran); a folder that cannot be listed, or an entry that fails, is said once in the log and answers `Err`: its ledgers may be running
/// agents' and are not taken for none.
fn ledger_entries(dir: &Path) -> Result<Option<Vec<PathBuf>>, ()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            unreadable_ledger(dir, &e);
            return Err(());
        }
    };
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => out.push(entry.path()),
            Err(e) => {
                unreadable_ledger(dir, &e);
                return Err(());
            }
        }
    }
    Ok(Some(out))
}

/// F517902: a ledger that is there but cannot be read is taken as a running agent's (nothing it may list is taken back), and said once
/// in the log, naming the file, so a stray one that stays unreadable is found rather than silently holding its lines for good.
fn unreadable_ledger(path: &Path, e: &io::Error) {
    if first_time_left_out(path) {
        eprintln!(
            "agora-platform: confinement: ledger {} cannot be read, counted as a running agent's: {e}",
            path.display()
        );
    }
}

/// Whether `path` may be there: anything but the system's "not found" (access denied, a share answering with an error) counts as
/// there. For checks that refuse or withhold when a folder is there, where `exists()` (false for every error) would let an unreadable
/// one through (the F517830 round).
fn may_exist(path: &Path) -> bool {
    !matches!(std::fs::metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

/// A ledger kept because a folder (or socket) it names cannot be reached: said once per run, naming both (agent-305's S of the F517902
/// read), so a drive that never returns is seen rather than silently looked up at each start.
fn away_once(ledger: &Path, folder: &Path) {
    if first_time_left_out(folder) {
        eprintln!(
            "agora-platform: confinement: ledger {} kept: {} cannot be reached now",
            ledger.display(),
            folder.display()
        );
    }
}

/// F517903: where a folder a ledger names is. `Gone` only when the system says it is not found and its root (drive or share) is
/// there. `Away` for everything else that is not `Here`: a root that is not there (a drive taken out, a share that does not answer),
/// or a folder that cannot be looked at (access denied, a share answering with an error). Its entries are not gone, so the ledger
/// is kept for a later recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderPlace {
    Here,
    Gone,
    Away,
}

fn folder_place(folder: &Path) -> FolderPlace {
    match std::fs::metadata(folder) {
        Ok(_) => FolderPlace::Here,
        Err(e) if e.kind() == io::ErrorKind::NotFound => match folder.ancestors().last() {
            Some(root) if !root.as_os_str().is_empty() && std::fs::metadata(root).is_err() => {
                FolderPlace::Away
            }
            _ => FolderPlace::Gone,
        },
        Err(_) => FolderPlace::Away,
    }
}

/// The folders a ledger names (its label, self-grant and agent lines), each with where it is. Looked up before the ledger lock is taken:
/// a share that does not answer takes its time (21 s measured on WHITE for an address nobody answers), and a starting confined agent
/// waits on the same lock (agent-305's read of F517903).
fn ledger_places(text: &str) -> std::collections::HashMap<PathBuf, FolderPlace> {
    let mut places = std::collections::HashMap::new();
    for line in text.lines() {
        let Some((mark, rest)) = line.split_once('\t') else {
            continue;
        };
        let folder = if mark == LABEL_LINE {
            rest
        } else if mark == WO_LINE {
            match rest.rsplit_once('\t') {
                Some((folder, _)) => folder,
                None => continue,
            }
        } else if mark.starts_with('#') || Sid::from_string(mark).is_err() {
            continue;
        } else {
            match rest.rsplit_once('\t') {
                Some((folder, HERE_MARK)) => folder,
                _ => rest,
            }
        };
        let folder = path_from_ledger(folder);
        let at = folder_place(&folder);
        places.insert(folder, at);
    }
    places
}

/// The recovery of one ledger whose owner no longer runs (or, t-11636 slice 5, a kept agent's ledger whose job the caller proved over,
/// [`take_back_kept_ledger`]): every entry it lists is taken back unless another live ledger still lists it, and the file is removed
/// when all of them went. Answers whether all went. The caller holds the ledger lock and has looked the folders' places up before it
/// ([`ledger_places`]); a folder not among them (the ledger changed since) is looked up here.
fn recover_one_with(
    path: &Path,
    text: &str,
    places: &std::collections::HashMap<PathBuf, FolderPlace>,
) -> bool {
    let place = |p: &Path| places.get(p).copied().unwrap_or_else(|| folder_place(p));
    let mut clean = true;
    // Labels and self-grants first (the label may need the self-grant), each only if no live agent still uses the folder.
    for line in text.lines() {
        let Some((mark, folder)) = line.split_once('\t') else {
            continue;
        };
        if mark == SOCKET_LABEL_LINE {
            // Through a handle to the socket itself; one that is gone or no longer a socket is left alone.
            if line_in_use_elsewhere(line, path) {
                continue;
            }
            let socket = path_from_ledger(folder);
            match open_unfollowed_or_why(&socket, SOCKET_HANDLE_ACCESS) {
                Ok(f) if is_af_unix(&f) => {
                    if set_socket_label(&f, false).is_err() {
                        clean = false;
                    }
                }
                // No longer a socket: left alone, as before.
                Ok(_) => {}
                Err(e) if socket_gone(&socket, &e) => {}
                // Cannot be reached now (M2): the ledger stays for a later recovery.
                Err(_) => {
                    away_once(path, &socket);
                    clean = false;
                }
            }
            continue;
        }
        // Only label lines are undone here; the others (an owner line, a self-grant, a window line) hold more fields after the tab.
        if mark != LABEL_LINE {
            continue;
        }
        let folder_path = &path_from_ledger(folder);
        match place(folder_path) {
            FolderPlace::Here => {}
            FolderPlace::Gone => continue,
            FolderPlace::Away => {
                away_once(path, folder_path);
                clean = false;
                continue;
            }
        }
        if line_in_use_elsewhere(line, path) {
            continue;
        }
        if !take_label_back(folder_path) {
            clean = false;
        }
    }
    for line in text.lines() {
        let Some((mark, folder)) = line.split_once('\t') else {
            continue;
        };
        if mark == WO_LINE {
            // `<path>\t<logon SID of the node that granted it>`: after a reboot that is not this node's logon SID.
            let Some((folder, granter)) = folder.rsplit_once('\t') else {
                continue;
            };
            let folder_path = &path_from_ledger(folder);
            if place(folder_path) == FolderPlace::Away {
                away_once(path, folder_path);
                clean = false;
                continue;
            }
            if let Ok(granter) = Sid::from_string(granter) {
                if folder_path.exists()
                    && !line_in_use_elsewhere(line, path)
                    && has_explicit_ace_for(folder_path, granter.0)
                    && change_acl(folder_path, granter.0, 0, false).is_err()
                {
                    clean = false;
                }
            }
            continue;
        }
        if mark == SOCKET_LINE {
            // `<path>\t<agent SID>`, taken back through a handle to the socket itself (the label above).
            let Some((socket, sid)) = folder.rsplit_once('\t') else {
                continue;
            };
            if let Ok(sid) = Sid::from_string(sid) {
                if !line_in_use_elsewhere(line, path)
                    && !take_socket_back(&path_from_ledger(socket), sid.0, false)
                {
                    clean = false;
                }
            }
            continue;
        }
        if mark == WINDOW_LINE {
            // t-817 (b): the agent's entries on the window station and desktop of the node's session, unless a live relaunch of
            // the same agent still uses them.
            if !line_in_use_elsewhere(line, path) && !recover_window_line(folder) {
                clean = false;
            }
            continue;
        }
        if mark.starts_with('#') {
            continue;
        }
        let Ok(sid) = Sid::from_string(mark) else {
            continue;
        };
        // A live relaunch of the same agent (same SID) still uses this entry.
        if line_in_use_elsewhere(line, path) {
            continue;
        }
        let (folder, here) = match folder.rsplit_once('\t') {
            Some((f, HERE_MARK)) => (f, true),
            _ => (folder, false),
        };
        let folder = &path_from_ledger(folder);
        // A folder that is gone has nothing to undo; one the user may not change was skipped when granting. One on a drive that is
        // away keeps its ledger (F517903).
        match place(folder) {
            FolderPlace::Here => {}
            FolderPlace::Gone => continue,
            FolderPlace::Away => {
                away_once(path, folder);
                clean = false;
                continue;
            }
        }
        let undone = if here {
            change_acl_here(folder, sid.0, 0, false).or_else(|e| {
                (e.kind() == io::ErrorKind::PermissionDenied)
                    .then_some(())
                    .ok_or(e)
            })
        } else if has_explicit_ace_for(folder, sid.0) {
            change_acl(folder, sid.0, 0, false)
        } else {
            // As `drop` does: a read grant left out at the start (`System32`) has no entry, and asking to remove it is refused.
            // Nor is a tree walked again whose entry an earlier recovery already took back.
            Ok(())
        };
        if undone.is_err() {
            clean = false;
        }
    }
    if clean {
        let _ = std::fs::remove_file(path);
    }
    clean
}

/// t-11636 slice 5: why a kept agent's ACL ledgers do not check out at its take-up ([`kept_ledgers_in`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeptLedgerRefusal {
    /// No ledger in the folder names the agent's SID with this holder as its owner.
    NoLedger,
    /// A ledger of the agent lists an entry the node would not make for this agent now (agent-249's M1 of the slice 5 plan).
    Wider,
    /// The folder, a ledger or a granted path's entry could not be read.
    Unreadable,
}

/// The `#owner` line of a ledger that the holder `(pid, start time)` owns ([`Confinement::set_owner`]).
fn holder_owner_line(holder: (u32, u64)) -> String {
    format!("#owner\t{}\t{}", holder.0, holder.1)
}

/// t-11636 slice 5 (ADR-0160 Amendment C decision 5): the ACL ledgers in `dir` that name `sid` and whose `#owner` is `holder`, each
/// checked against what the node would make for this agent now (`profile`, [`ledger_within_plan`]). The agent's SID is random per run,
/// so the node cannot make it again: what attests it is a ledger the node wrote for that SID and handed to this holder (4b), in the
/// node's ledger folder, which confined agents cannot open. The session ledger's words are not read here. Under the ledger lock, so no
/// start, end or recovery changes a ledger meanwhile.
pub(crate) fn kept_ledgers_in(
    dir: &Path,
    sid: &str,
    holder: (u32, u64),
    profile: &Sandbox,
) -> Result<Vec<PathBuf>, KeptLedgerRefusal> {
    let _lock = LedgerLock::acquire();
    let owner = holder_owner_line(holder);
    let prefix = format!("{sid}-").to_lowercase();
    let entries = std::fs::read_dir(dir).map_err(|_| KeptLedgerRefusal::Unreadable)?;
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.map_err(|_| KeptLedgerRefusal::Unreadable)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let name = name.to_lowercase();
        if !name.starts_with(&prefix)
            || !name.ends_with(".acl")
            || owner_change_writer(&path).is_some()
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|_| KeptLedgerRefusal::Unreadable)?;
        if text.lines().next() != Some(owner.as_str()) {
            continue;
        }
        if !ledger_within_plan(&text, sid, profile)? {
            return Err(KeptLedgerRefusal::Wider);
        }
        found.push(path);
    }
    if found.is_empty() {
        return Err(KeptLedgerRefusal::NoLedger);
    }
    Ok(found)
}

/// Whether every entry of one kept agent's ledger is one the node would make for that agent now (agent-249's M1 of the slice 5 plan):
/// - a whole grant (`<sid>\t<path>`) only on a folder `profile` reads or writes, and one that lets the agent write only on a folder it
///   writes (the ledger does not record the access, so the entry itself is read);
/// - an entry on one object (`<sid>\t<path>\there`) only on a folder above one of the profile's destinations, a folder it reads on
///   itself or one of that folder's files, or its Git file, and never one that lets the agent write;
/// - a label and its self-grant only on a folder it writes, a socket entry and label only on a socket it lists, the window line only for
///   this session's window station and desktop and this SID;
/// - any other line (another SID's, an unknown mark) is refused.
///
/// A path that is gone is checked by name only: no entry is left on it.
fn ledger_within_plan(text: &str, sid: &str, profile: &Sandbox) -> Result<bool, KeptLedgerRefusal> {
    let agent = Sid::from_string(sid).map_err(|_| KeptLedgerRefusal::Unreadable)?;
    let key = |p: &Path| line_key(&ledger_path(p));
    let keys = |ps: &[PathBuf]| ps.iter().map(|p| key(p)).collect::<Vec<_>>();
    let writes = keys(&profile.write);
    let mut grants = keys(&profile.read);
    grants.extend(writes.iter().cloned());
    let read_here = keys(&profile.read_here);
    let git_file = profile.git_config_file().map(|p| key(&p));
    let sockets = keys(&profile.sockets);
    // Ancestry and parents are judged on the paths themselves, read back from the ledger's spelling (`path_from_ledger`): a name that is
    // not valid Unicode is written as `?wide:` and its hex, which no text comparison of prefixes can see through.
    let mut destinations: Vec<PathBuf> = profile.read.clone();
    destinations.extend(profile.write.iter().cloned());
    destinations.extend(profile.read_here.iter().cloned());
    destinations.extend(profile.programs.iter().cloned());
    destinations.extend(profile.git_config_file());
    destinations.extend(
        profile
            .hook_settings
            .as_ref()
            .filter(|h| h.root.is_absolute())
            .map(|h| h.root.clone()),
    );
    let above = |p: &str| {
        let folder = path_from_ledger(p);
        destinations.iter().any(|d| strictly_below(d, &folder))
    };
    let in_read_here = |p: &str| {
        let path = path_from_ledger(p);
        read_here.contains(&key(&path))
            || path
                .parent()
                .is_some_and(|dir| read_here.contains(&key(dir)))
    };
    // A path the ledger names is written as `ledger_path` wrote it; read back the same way.
    // Asked only once a line passed its check by name, so a line refused by name stays `Wider`. A path that is not there was checked
    // by name only, as before; one that cannot be looked at (a drive that is away, a DACL that cannot be read) is `Unreadable`: whether
    // it is wider is not known (F517830 round, agent-305's read).
    let lets_write = |p: &str| -> Result<bool, KeptLedgerRefusal> {
        let path = path_from_ledger(p);
        match folder_place(&path) {
            FolderPlace::Gone => Ok(false),
            FolderPlace::Away => Err(KeptLedgerRefusal::Unreadable),
            FolderPlace::Here => grants_write_checked(&path, std::slice::from_ref(&agent))
                .map_err(|_| KeptLedgerRefusal::Unreadable),
        }
    };
    let window = match own_window_names() {
        Ok((station, desktop)) => Some(window_line(this_session(), &station, &desktop, sid)),
        Err(_) => None,
    };
    for line in text.lines().skip(1) {
        let Some((mark, rest)) = line.split_once('\t') else {
            return Ok(false);
        };
        let ok = match mark {
            LABEL_LINE => writes.contains(&line_key(rest)),
            WO_LINE => rest
                .rsplit_once('\t')
                .is_some_and(|(path, _)| writes.contains(&line_key(path))),
            SOCKET_LINE => rest.rsplit_once('\t').is_some_and(|(path, owner)| {
                owner.eq_ignore_ascii_case(sid) && sockets.contains(&line_key(path))
            }),
            SOCKET_LABEL_LINE => sockets.contains(&line_key(rest)),
            WINDOW_LINE => window.as_deref() == Some(line),
            m if m.eq_ignore_ascii_case(sid) => match rest.rsplit_once('\t') {
                Some((path, HERE_MARK)) => {
                    let k = line_key(path);
                    (above(path) || in_read_here(path) || git_file.as_deref() == Some(k.as_str()))
                        && !lets_write(path)?
                }
                Some(_) => false,
                None => {
                    let k = line_key(rest);
                    grants.contains(&k) && (writes.contains(&k) || !lets_write(rest)?)
                }
            },
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `inner` lies strictly below `outer` (equal is not below), component by component, each compared as its UTF-16 units with ASCII
/// letters folded (agent-249's S1 of 5a r2: a name that is not valid Unicode keeps its own units, never the replacement character).
fn strictly_below(inner: &Path, outer: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let units = |c: std::path::Component| -> Vec<u16> {
        c.as_os_str()
            .encode_wide()
            .map(|u| {
                if (0x41..=0x5A).contains(&u) {
                    u + 0x20
                } else {
                    u
                }
            })
            .collect()
    };
    let (mut i, mut o) = (inner.components(), outer.components());
    loop {
        match (o.next(), i.next()) {
            (None, Some(_)) => return true,
            (None, None) | (Some(_), None) => return false,
            (Some(x), Some(y)) if units(x) == units(y) => {}
            _ => return false,
        }
    }
}

/// t-11636 slice 5 (ADR-0160 Amendment C decision 4): takes back the grants of one kept agent's ledger at `path` once the caller has
/// proven its job over ([`kept_job_state`] answered `Ended`), as recovery does for a ledger whose owner ended. Only while the ledger's
/// `#owner` is still exactly `holder`: one another node took over, or one already gone, is left alone (`Ok(false)`). Answers whether
/// every entry went (the file is then removed); a ledger left whole names the holder still, and recovery at the holder's end retries.
pub(crate) fn take_back_kept_ledger(path: &Path, holder: (u32, u64)) -> io::Result<bool> {
    take_back_kept_ledger_looking(path, holder, ledger_places)
}

/// [`take_back_kept_ledger`] with how the folders' places are looked up (its test gives its own): before the ledger lock is taken, as
/// recovery does. A ledger being rewritten in place at the first read, without the lock, can show half an owner line: that is not `holder`'s
/// then (`Ok(false)`), and recovery takes it later.
fn take_back_kept_ledger_looking(
    path: &Path,
    holder: (u32, u64),
    places: impl FnOnce(&str) -> std::collections::HashMap<PathBuf, FolderPlace>,
) -> io::Result<bool> {
    let owner = holder_owner_line(holder);
    // The ledger's text, `None` when it is gone or another owner's.
    let ours = || match std::fs::read_to_string(path) {
        Ok(text) if text.lines().next() == Some(owner.as_str()) => Ok(Some(text)),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let Some(text) = ours()? else {
        return Ok(false);
    };
    let places = places(&text);
    let _lock = LedgerLock::acquire();
    // Read again under the lock: it may have changed hands meanwhile.
    let Some(text) = ours()? else {
        return Ok(false);
    };
    Ok(recover_one_with(path, &text, &places))
}

/// t-11636 slice 5: a SID as text in the one form the kept take-up compares (agent-249's S3 of 5a): a ledger's file name and a
/// token's list may spell the `S` prefix differently; the rest is digits and dashes.
pub(crate) fn sid_key(sid: &str) -> String {
    sid.to_ascii_uppercase()
}

/// t-11636 slice 5 (agent-249's M3 of the slice 5 plan): the ledgers in `dir` whose `#owner` is `holder`, each with the agent SID its
/// file name starts with (`<sid>-<spawn>.acl`), as [`sid_key`]. Under the ledger lock. A folder or a ledger that cannot be read lists
/// nothing of it.
pub(crate) fn ledgers_owned_by(dir: &Path, holder: (u32, u64)) -> Vec<(String, PathBuf)> {
    let _lock = LedgerLock::acquire();
    let owner = holder_owner_line(holder);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if owner_change_writer(&path).is_some() {
            continue;
        }
        let Some(sid) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".acl"))
            .and_then(|n| n.rsplit_once('-'))
            .map(|(sid, _)| sid_key(sid))
        else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.lines().next() == Some(owner.as_str()) {
            found.push((sid, path));
        }
    }
    found
}

/// The ledger folder ([`ledger_dir`]), for the kept take-up's callers in this crate.
pub(crate) fn kept_ledger_dir() -> PathBuf {
    ledger_dir()
}

/// t-11636 slice 5: this machine's program readers SID as the node reads it now (`profile.program_readers`), or `None` when the
/// profile names no file or there is none yet. A file that cannot be read is an error: the caller refuses.
pub(crate) fn readers_sid_now(profile: &Sandbox) -> io::Result<Option<String>> {
    match &profile.program_readers {
        Some(file) => Ok(ProgramReaders::read(file)?.map(|r| r.sid_text)),
        None => Ok(None),
    }
}

/// Whether `sid` has the shape [`random_sid_string`] gives an agent: `S-1-5-21-` and four 32-bit numbers.
pub(crate) fn agent_sid_shape(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-5-21-") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('-').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok()
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn explicit_low_labels_below_a_folder_are_cleared() {
        let root = std::env::temp_dir().join(format!("agora-clear-low-{}", std::process::id()));
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("f.txt");
        std::fs::write(&file, "x").unwrap();
        for p in [&sub, &file] {
            let ok = std::process::Command::new("icacls")
                .arg(p)
                .args(["/setintegritylevel", "L"])
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok);
            assert!(has_explicit_low_label(p));
        }
        assert!(clear_explicit_low_labels(&root));
        assert!(!has_explicit_low_label(&sub) && !has_explicit_low_label(&file));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn icacls(args: &[&str]) -> String {
        let out = std::process::Command::new("icacls")
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("agora-wc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ledgers")).unwrap();
        root
    }

    #[test]
    fn hook_settings_acl_opens_the_exact_file_to_its_restricted_sid() {
        use super::stop_event_tests::wearing;
        use crate::windows::{
            create_dir_owner_only, hold_hook_settings, open_dir_held, open_hook_settings_root,
        };
        use std::ffi::OsStr;
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::WRITE_DAC;

        assert_eq!(crate::hook_grant_record::ANCESTOR_MASK, ANCESTOR_MASK);
        assert_eq!(crate::hook_grant_record::LEAF_MASK, FILE_GENERIC_READ);
        let root = scratch("hook-settings");
        let settings = root.join("hooks");
        create_dir_owner_only(&settings).unwrap();
        let path = settings.join("settings.json");
        let sibling = settings.join("credentials");
        crate::write_private(&path, b"{}").unwrap();
        std::fs::write(&sibling, b"synthetic").unwrap();
        let before = folder_dacl(&sibling).unwrap();
        let parent = open_dir_held(&root).unwrap();
        let root_handle = open_hook_settings_root(&parent, OsStr::new("hooks")).unwrap();
        let objects = hold_hook_settings(&root_handle, &[], OsStr::new("settings.json")).unwrap();
        let identity = random_sid_string().unwrap();
        let sid = Sid::from_string(&identity).unwrap();
        let other_identity = random_sid_string().unwrap();
        let other_sid = Sid::from_string(&other_identity).unwrap();
        let token = restricted_token(&sid, None).unwrap();
        let probe = || {
            let (path, settings, sibling) = (path.clone(), settings.clone(), sibling.clone());
            wearing(&token, move || {
                let file = std::fs::read(&path);
                assert!(std::fs::OpenOptions::new()
                    .access_mode(WRITE_DAC)
                    .open(&path)
                    .is_err());
                assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
                assert!(std::fs::rename(&path, path.with_extension("moved")).is_err());
                assert!(std::fs::remove_file(&path).is_err());
                assert!(std::fs::read_dir(settings).is_err());
                assert!(std::fs::read(sibling).is_err());
                file
            })
        };
        assert!(probe().is_err());
        for (object, directory) in hook_objects(&objects) {
            change_hook_acl(object, &sid, directory, HookAclOp::Grant).unwrap();
        }
        change_hook_acl(&objects.ancestors[0], &other_sid, true, HookAclOp::Grant).unwrap();
        assert_eq!(probe().unwrap(), b"{}");
        assert_eq!(folder_dacl(&sibling).unwrap(), before);
        for (object, directory) in hook_objects(&objects).rev() {
            change_hook_acl(object, &sid, directory, HookAclOp::Cleanup).unwrap();
            change_hook_acl(object, &sid, directory, HookAclOp::Cleanup).unwrap();
        }
        assert!(probe().is_err());
        assert!(folder_dacl(&settings).unwrap().contains(&other_identity));
        assert_eq!(folder_dacl(&sibling).unwrap(), before);
        drop((objects, root_handle, parent));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hook_settings_grant_waits_for_its_job_and_recovers_only_the_same_file() {
        use crate::windows::{create_dir_owner_only, open_dir_held, open_hook_settings_root};
        use std::ffi::OsStr;
        use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
        use std::os::windows::process::CommandExt;
        use std::sync::Arc;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;

        let root = scratch("hook-journal");
        let settings = root.join("hooks");
        let ledgers = root.join("hook-journal");
        create_dir_owner_only(&settings).unwrap();
        create_dir_owner_only(&ledgers).unwrap();
        let path = settings.join("settings.json");
        crate::write_private(&path, b"{}").unwrap();
        let parent = open_dir_held(&root).unwrap();
        let root_handle = open_hook_settings_root(&parent, OsStr::new("hooks")).unwrap();
        let names = vec!["settings.json".into()];
        let identity = random_sid_string().unwrap();

        // SAFETY: null attributes and name create a private, non-inheritable unnamed job handle.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        assert!(!job.is_null());
        // SAFETY: the successful call returned a new owned handle.
        let job = Arc::new(unsafe { OwnedHandle::from_raw_handle(job) });
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the live job handle and the correct input structure for this information class.
        assert_ne!(
            unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&info) as u32,
                )
            },
            0
        );
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "exit"])
            .creation_flags(CREATE_SUSPENDED)
            .spawn()
            .unwrap();
        // SAFETY: the new job and the suspended process both have live handles.
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
        if assigned == 0 {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_ne!(assigned, 0);
        let mut grant = HookSettingsGrant::install(
            &root_handle,
            &ledgers,
            names.clone(),
            &identity,
            child.as_handle(),
            Arc::clone(&job),
        )
        .unwrap();
        assert_eq!(
            grant.finish().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        let repeat = HookSettingsGrant::install(
            &root_handle,
            &ledgers,
            names,
            &identity,
            child.as_handle(),
            Arc::clone(&job),
        );
        assert_eq!(repeat.err().unwrap().kind(), io::ErrorKind::WouldBlock);
        // SAFETY: the live job belongs to this test and contains only this child.
        assert_ne!(unsafe { TerminateJobObject(job.as_raw_handle(), 0) }, 0);
        child.wait().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while hook_job_active_processes(job.as_raw_handle()).unwrap() != 0 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        // Interrupt after proving job end and before cleanup.
        let sid = Sid::from_string(&identity).unwrap();
        let journal = HookGrantJournal::lock(&ledgers).unwrap();
        let mut record = journal.read(&identity).unwrap().unwrap();
        record.job_ended = true;
        journal.write(&record).unwrap();
        let original = settings.join("original.json");
        drop(grant);
        std::fs::rename(&path, &original).unwrap();
        crate::write_private(&path, b"replacement").unwrap();
        let before = folder_dacl(&path).unwrap();
        let replacement = hold_recorded_hook_settings(&root_handle, &record.names).unwrap();
        assert!(cleanup_hook_settings(&record, &sid, &replacement).is_err());
        assert_eq!(folder_dacl(&path).unwrap(), before);
        drop(replacement);
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&original, &path).unwrap();
        let original = hold_recorded_hook_settings(&root_handle, &record.names).unwrap();
        cleanup_hook_settings(&record, &sid, &original).unwrap();
        cleanup_hook_settings(&record, &sid, &original).unwrap();
        journal.clear(&identity).unwrap();
        drop((original, journal, root_handle, parent));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// t-10581 S2: a grant of `names` below `hooks` for a fresh SID, its job (kill-on-close) holding one suspended `cmd /c exit`.
    fn sweep_grant(
        root_handle: &crate::windows::HookSettingsRoot,
        journal: &Path,
        names: &[String],
    ) -> (
        HookSettingsGrant,
        std::sync::Arc<std::os::windows::io::OwnedHandle>,
        std::process::Child,
        String,
    ) {
        use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;
        // SAFETY: null attributes and name create a private, non-inheritable unnamed job handle.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        assert!(!job.is_null());
        // SAFETY: the successful call returned a new owned handle.
        let job = std::sync::Arc::new(unsafe { OwnedHandle::from_raw_handle(job) });
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the live job handle and the structure of this information class.
        assert_ne!(
            unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&info) as u32,
                )
            },
            0
        );
        let child = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "exit"])
            .creation_flags(CREATE_SUSPENDED)
            .spawn()
            .unwrap();
        // SAFETY: the new job and the suspended process both have live handles.
        assert_ne!(
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) },
            0
        );
        let identity = random_sid_string().unwrap();
        let grant = HookSettingsGrant::install(
            root_handle,
            journal,
            names.to_vec(),
            &identity,
            child.as_handle(),
            std::sync::Arc::clone(&job),
        )
        .unwrap();
        (grant, job, child, identity)
    }

    /// Ends a grant's job and its process, as the node's exit does.
    fn end_job(job: &std::os::windows::io::OwnedHandle, mut child: std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: the live job belongs to this test and holds only this child.
        unsafe { TerminateJobObject(job.as_raw_handle(), 0) };
        child.wait().unwrap();
    }

    /// A process that has ended, by its pid and creation time.
    fn ended_process() -> (u32, u64) {
        use std::os::windows::io::AsRawHandle;
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "exit"])
            .spawn()
            .unwrap();
        let start = start_time(child.as_raw_handle()).unwrap();
        child.wait().unwrap();
        (child.id(), start)
    }

    fn set_holder(journal: &Path, sid: &str, holder: Option<(u32, u64)>) {
        let j = HookGrantJournal::lock(journal).unwrap();
        let mut record = j.read(sid).unwrap().unwrap();
        record.holder = holder;
        j.write(&record).unwrap();
    }

    /// t-10581 S2 (agent-249's case): a node that exits while its grant's take-back still waits leaves the record and the entries; the
    /// next start's sweep proves the job over by its holder being gone and takes back exactly the recorded entries. While the holder
    /// may still run (this process, another live one) or the record is version 1, everything is kept as it is.
    #[test]
    fn the_sweep_takes_back_a_grant_whose_holder_is_gone_and_keeps_the_rest() {
        use crate::windows::{create_dir_owner_only, open_dir_held, open_hook_settings_root};
        use std::ffi::OsStr;
        let root = scratch("hook-sweep");
        let hooks = root.join("hooks");
        let journal = root.join("journal");
        create_dir_owner_only(&hooks).unwrap();
        create_dir_owner_only(&journal).unwrap();
        let path = hooks.join("settings.json");
        crate::write_private(&path, b"{}").unwrap();
        let (file_before, hooks_before) =
            (folder_dacl(&path).unwrap(), folder_dacl(&hooks).unwrap());
        let parent = open_dir_held(&root).unwrap();
        let root_handle = open_hook_settings_root(&parent, OsStr::new("hooks")).unwrap();
        let names = vec!["settings.json".to_string()];

        let (grant, job, child, sid) = sweep_grant(&root_handle, &journal, &names);
        end_job(&job, child);
        assert!(folder_dacl(&path).unwrap().contains(&sid));
        let reasons = || -> Vec<(Option<u32>, &str)> {
            hook_grants_kept(&journal)
                .into_iter()
                .map(|k| (k.holder, k.reason))
                .collect()
        };
        assert_eq!(
            reasons(),
            vec![(Some(std::process::id()), "holder-running")]
        );
        // Its holder is this process, still running: kept, untouched.
        assert_eq!(
            sweep_hook_grants(&hooks, &journal).unwrap(),
            crate::HookSweep {
                cleaned: 0,
                kept: 1
            }
        );
        assert!(folder_dacl(&path).unwrap().contains(&sid));
        // Another process that still runs holds it: kept.
        let mut other = std::process::Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let other_start = {
            use std::os::windows::io::AsRawHandle;
            start_time(other.as_raw_handle()).unwrap()
        };
        set_holder(&journal, &sid, Some((other.id(), other_start)));
        assert_eq!(sweep_hook_grants(&hooks, &journal).unwrap().kept, 1);
        assert!(folder_dacl(&path).unwrap().contains(&sid));
        let _ = other.kill();
        other.wait().unwrap();
        // A version 1 record, still pending: never proven, kept.
        set_holder(&journal, &sid, None);
        assert_eq!(reasons(), vec![(None, "version-1")]);
        assert_eq!(sweep_hook_grants(&hooks, &journal).unwrap().kept, 1);
        // The node exited before its take-back (the grant's handles close with it): its holder is gone, so the job is over.
        let gone = ended_process();
        set_holder(&journal, &sid, Some(gone));
        assert_eq!(reasons(), vec![(Some(gone.0), "awaiting-sweep")]);
        drop(grant);
        assert_eq!(
            sweep_hook_grants(&hooks, &journal).unwrap(),
            crate::HookSweep {
                cleaned: 1,
                kept: 0
            }
        );
        assert_eq!(folder_dacl(&path).unwrap(), file_before);
        assert_eq!(folder_dacl(&hooks).unwrap(), hooks_before);
        assert!(!journal.join(format!("{sid}.hook-grant")).exists());
        // Nothing left: a second sweep finds nothing.
        assert_eq!(
            sweep_hook_grants(&hooks, &journal).unwrap(),
            crate::HookSweep::default()
        );
        drop((root_handle, parent));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// t-10581 S2: a file put at the recorded name in place of the granted one is another object: the sweep keeps the record and leaves
    /// the replacement's ACL as it is.
    #[test]
    fn the_sweep_never_changes_a_replacement_at_the_recorded_name() {
        use crate::windows::{create_dir_owner_only, open_dir_held, open_hook_settings_root};
        use std::ffi::OsStr;
        let root = scratch("hook-sweep-replaced");
        let hooks = root.join("hooks");
        let journal = root.join("journal");
        create_dir_owner_only(&hooks).unwrap();
        create_dir_owner_only(&journal).unwrap();
        let path = hooks.join("settings.json");
        crate::write_private(&path, b"{}").unwrap();
        let parent = open_dir_held(&root).unwrap();
        let root_handle = open_hook_settings_root(&parent, OsStr::new("hooks")).unwrap();
        let names = vec!["settings.json".to_string()];
        let (grant, job, child, sid) = sweep_grant(&root_handle, &journal, &names);
        end_job(&job, child);
        set_holder(&journal, &sid, Some(ended_process()));
        drop(grant);
        std::fs::rename(&path, hooks.join("original.json")).unwrap();
        crate::write_private(&path, b"replacement").unwrap();
        let before = folder_dacl(&path).unwrap();
        assert_eq!(
            sweep_hook_grants(&hooks, &journal).unwrap(),
            crate::HookSweep {
                cleaned: 0,
                kept: 1
            }
        );
        assert_eq!(folder_dacl(&path).unwrap(), before);
        assert!(journal.join(format!("{sid}.hook-grant")).exists());
        assert_eq!(
            hook_grants_kept(&journal)
                .into_iter()
                .map(|k| k.reason)
                .collect::<Vec<_>>(),
            vec!["objects-changed"]
        );
        drop((root_handle, parent));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn files_in(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect()
    }

    /// ADR-0083 Amendment A: every spelling of a named pipe is one (never granted), a socket file's path is not; and only a socket file
    /// is taken as one, not a regular file, a folder or a path that does not exist.
    #[test]
    fn named_pipes_and_socket_files_are_told_apart() {
        for p in [r"\\.\pipe\docker_engine", "//./pipe/x", r"\\?\PIPE\y"] {
            assert!(pipe_path(Path::new(p)), "{p}");
        }
        for p in [r"C:\Users\x\agent.sock", r"\\.\C:\pipe\x", "pipe"] {
            assert!(!pipe_path(Path::new(p)), "{p}");
        }
    }

    /// A listening AF_UNIX socket at `path`, closed when the returned guard is dropped.
    struct Listening(windows_sys::Win32::Networking::WinSock::SOCKET);

    impl Listening {
        fn at(path: &Path) -> Self {
            use windows_sys::Win32::Networking::WinSock::{
                bind, listen, socket, WSAStartup, AF_UNIX, INVALID_SOCKET, SOCKADDR, SOCKADDR_UN,
                SOCK_STREAM, WSADATA,
            };
            // SAFETY: an all-zero WSADATA is a valid out-buffer.
            let mut data: WSADATA = unsafe { std::mem::zeroed() };
            // SAFETY: a valid out-pointer.
            assert_eq!(unsafe { WSAStartup(0x0202, &mut data) }, 0);
            // SAFETY: plain arguments.
            let s = unsafe { socket(i32::from(AF_UNIX), SOCK_STREAM, 0) };
            assert_ne!(s, INVALID_SOCKET);
            let mut addr = SOCKADDR_UN {
                sun_family: AF_UNIX,
                sun_path: [0; 108],
            };
            for (d, b) in addr.sun_path.iter_mut().zip(path.to_str().unwrap().bytes()) {
                *d = b as i8;
            }
            let len = std::mem::size_of::<SOCKADDR_UN>() as i32;
            // SAFETY: `addr` is a SOCKADDR_UN of `len` bytes; then a bound socket.
            unsafe {
                assert_eq!(bind(s, (&raw const addr).cast::<SOCKADDR>(), len), 0);
                assert_eq!(listen(s, 1), 0);
            }
            Self(s)
        }
    }

    impl Drop for Listening {
        fn drop(&mut self) {
            // SAFETY: the socket, closed once.
            unsafe { windows_sys::Win32::Networking::WinSock::closesocket(self.0) };
        }
    }

    /// ADR-0083 Amendment A: only an AF_UNIX socket file is opened for a grant, never a regular file, a folder, a missing path or a
    /// junction (not even one to a folder); a socket's entry and label go on and come off through its handle and inherit nothing; and
    /// a socket path swapped for a junction after the grant is left alone by the take-back, its target untouched.
    #[test]
    fn only_a_socket_file_is_granted_through_its_handle_and_a_swapped_name_is_left_alone() {
        let root = scratch("socket-grant");
        let target = root.join("target");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(root.join("plain.txt"), "x").unwrap();
        let junction = root.join("junction");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        for p in [
            root.join("plain.txt"),
            root.clone(),
            root.join("missing.sock"),
            junction.clone(),
        ] {
            assert!(open_socket(&p).is_none(), "{}", p.display());
        }

        let path = root.join("s.sock");
        let listening = Listening::at(&path);
        let sid = Sid::from_string(&random_sid_string().unwrap()).unwrap();
        let file = open_socket(&path).unwrap();
        assert_eq!(socket_dacl_facts(&file, sid.0), Some((false, false)));
        set_socket_label(&file, true).unwrap();
        change_socket_acl(&file, sid.0, true).unwrap();
        drop(file);
        let file = open_socket(&path).unwrap();
        assert_eq!(socket_dacl_facts(&file, sid.0), Some((false, true)));
        assert_eq!(socket_has_explicit_label(&file), Some(true));
        drop(file);
        assert!(take_socket_back(&path, sid.0, true));
        let file = open_socket(&path).unwrap();
        assert_eq!(socket_dacl_facts(&file, sid.0), Some((false, false)));
        assert_eq!(socket_has_explicit_label(&file), Some(false));
        drop(file);

        // A socket stripped of its reparse tag after the grant (a user's own `fsutil reparsepoint delete` can) is the same file, now
        // plain: the take-back still removes the entry and the label.
        let stripped = root.join("stripped.sock");
        let stripped_listening = Listening::at(&stripped);
        let file = open_socket(&stripped).unwrap();
        set_socket_label(&file, true).unwrap();
        change_socket_acl(&file, sid.0, true).unwrap();
        drop(file);
        let out = std::process::Command::new("fsutil")
            .args(["reparsepoint", "delete"])
            .arg(&stripped)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(open_socket(&stripped).is_none(), "the tag is still there");
        assert!(take_socket_back(&stripped, sid.0, true));
        let file = open_unfollowed(&stripped, SOCKET_HANDLE_ACCESS).unwrap();
        assert_eq!(socket_dacl_facts(&file, sid.0), Some((false, false)));
        assert_eq!(socket_has_explicit_label(&file), Some(false));
        drop(file);
        drop(stripped_listening);

        // Granted again, then the name is swapped for a junction to a folder holding a Low-labelled file: the take-back reaches
        // neither the junction's target nor that file.
        let file = open_socket(&path).unwrap();
        set_socket_label(&file, true).unwrap();
        change_socket_acl(&file, sid.0, true).unwrap();
        drop(file);
        let keep = target.join("keep.txt");
        std::fs::write(&keep, "x").unwrap();
        set_low_label(&keep, true).unwrap();
        drop(listening);
        std::fs::remove_file(&path).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&path)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(take_socket_back(&path, sid.0, true));
        assert!(
            has_explicit_low_label(&keep),
            "the take-back followed the junction"
        );
        assert!(!has_explicit_ace_for(&target, sid.0));
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
    }

    /// Review of #273, 3: a start that fails after it has changed something (the first folder granted, the second refusing the DACL
    /// change) leaves no grant of the agent anywhere, and no ledger once everything is taken back. This guards the contract; the one
    /// step that could change a folder and still fail (the self-grant before a label) is unreachable while the self-grant is off.
    #[test]
    fn a_start_failing_halfway_leaves_no_grant_and_no_ledger() {
        let root = scratch("halfway");
        let ledgers = root.join("ledgers");
        let (first, locked) = (root.join("first"), root.join("locked"));
        for d in [&first, &locked] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
        }
        let user = format!("*{}", current_user_sid_text().unwrap());
        let locked_s = locked.to_string_lossy().into_owned();
        // The owner may always change a DACL unless an `OWNER RIGHTS` entry says otherwise; the deny takes the inherited grant away.
        icacls(&[
            &locked_s,
            "/deny",
            &format!("{user}:(WDAC)"),
            "/grant",
            "*S-1-3-4:(RX)",
        ]);
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![first.clone(), locked.clone()],
            ..Default::default()
        };
        let result = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity));
        let failed = result.is_err();
        drop(result);
        let left = format!(
            "{}{}",
            icacls(&[&first.to_string_lossy(), "/T", "/C"]),
            icacls(&[&locked_s, "/T", "/C"])
        );
        let ledger_files = files_in(&ledgers);
        // Undo the test's own deny before asserting, so a failure does not leave the folder locked.
        icacls(&[&locked_s, "/remove:d", &user, "/remove:g", "*S-1-3-4"]);
        let _ = std::fs::remove_dir_all(&root);
        assert!(failed, "the start must fail");
        assert!(!left.contains(&identity), "left: {left}");
        assert!(!left.contains("Mandatory Label"), "left: {left}");
        assert!(ledger_files.is_empty(), "ledgers left: {ledger_files:?}");
    }

    /// A folder the user may change but not label (Modify, no `WRITE_OWNER`: what a data volume's default ACL gives).
    fn unlabelable(dir: &Path) -> String {
        let user = format!("*{}", current_user_sid_text().unwrap());
        icacls(&[
            &dir.to_string_lossy(),
            "/inheritance:r",
            "/grant:r",
            &format!("{user}:(OI)(CI)M"),
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
        ])
    }

    /// Re-review of #273, 1: a `label_failed` refusal leaves no ledger and no grant, and a label that was never set is nothing to take
    /// back (taking it back would need the `WRITE_OWNER` that is missing, and kept the ledger forever).
    #[test]
    fn a_label_failed_refusal_leaves_no_ledger_and_no_grant() {
        let root = scratch("label-failed");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(work.join("sub")).unwrap();
        unlabelable(&work);
        if may_write_owner(&work) {
            // An account that may relabel anything anyway (an elevated administrator, as on CI runners): nothing to refuse here.
            eprintln!("skipped: this account may set labels on every folder");
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        };
        // The check that runs before any change already finds it (re-review note 2).
        let checked = preflight(&sandbox).err().map(|(_, why)| why);
        let failed = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).err();
        let err = failed.as_ref().map(crate::sandbox_refusal);
        // t-12416: the refusal names the folder the check found, for the person; its text, for a log, does not.
        let at = failed
            .as_ref()
            .and_then(|e| crate::sandbox_refusal_path(e).map(Path::to_path_buf));
        let logged = failed.as_ref().map(ToString::to_string);
        let debugged = failed.as_ref().map(|e| format!("{e:?}"));
        let left = format!(
            "{}{}",
            icacls(&[&work.to_string_lossy(), "/T", "/C"]),
            icacls(&[&root.to_string_lossy()])
        );
        let ledger_files = files_in(&ledgers);
        // The label was never set here: nothing to undo, where removing one fails for want of `WRITE_OWNER`.
        let nothing_to_undo = take_label_back(&work);
        let removing_fails = set_low_label(&work, false).is_err();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(checked, Some(SandboxRefusal::LabelFailed));
        assert_eq!(err, Some(Some(SandboxRefusal::LabelFailed)));
        assert_eq!(at.as_deref(), Some(work.as_path()));
        assert_eq!(logged.as_deref(), Some("label_failed"));
        let debugged = debugged.unwrap_or_default();
        assert!(
            !debugged.contains(&*work.to_string_lossy()) && debugged.contains("LabelFailed"),
            "{debugged}"
        );
        assert!(!left.contains(&identity), "left: {left}");
        assert!(ledger_files.is_empty(), "ledgers left: {ledger_files:?}");
        assert!(nothing_to_undo);
        assert!(removing_fails, "this folder should not be labelable");
    }

    /// t-2858: `agora confinement prepare-folder`'s change. A folder that inherits a data volume's kind of ACL (Modify, no
    /// `WRITE_OWNER`) is refused (`label_failed`); cut to the user, SYSTEM and Administrators it fits and takes the Low label; and the
    /// recorded DACL puts back exactly what it and the folder below it had, inherited entries as inherited ones.
    #[test]
    fn a_fitted_folder_takes_the_label_and_its_old_permissions_come_back_exactly() {
        let root = scratch("prepare-folder");
        let parent = root.join("volume");
        let work = parent.join("work");
        let sub = work.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("f.txt"), "x").unwrap();
        unlabelable(&parent);
        if may_write_owner(&work) {
            eprintln!("skipped: this account may set labels on every folder");
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        let file = sub.join("f.txt");
        let before = [&work, &sub, &file].map(|p| folder_dacl(p).unwrap());
        let refused_before = folder_refusal(&work).map(|(_, why)| why);
        let here_before = label_refused_here(&work);

        let user = current_user_sid_text().unwrap();
        set_folder_dacl(&work, &fitted_dacl(&user)).unwrap();
        let fitted = folder_dacl(&work).unwrap();
        let fitted_sub = folder_dacl(&sub).unwrap();
        let refused_fitted = folder_refusal(&work);
        let here_fitted = label_refused_here(&work);
        let labelled = set_low_label(&work, true).is_ok() && set_low_label(&work, false).is_ok();

        set_folder_dacl(&work, &before[0]).unwrap();
        let after = [&work, &sub, &file].map(|p| folder_dacl(p).unwrap());
        let refused_after = folder_refusal(&work).map(|(_, why)| why);
        // A link at the folder's place is never followed.
        let link = root.join("link");
        let linked = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&work)
            .output()
            .is_ok_and(|o| o.status.success());
        let through_link = set_folder_dacl(&link, &fitted_dacl(&user)).is_err();
        let work_after_link = folder_dacl(&work).unwrap();
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&root);

        assert!(before[0].starts_with("D:AI("), "inherits: {}", before[0]);
        assert_eq!(refused_before, Some(SandboxRefusal::LabelFailed));
        assert!(here_before);
        assert!(fitted.starts_with("D:P"), "{fitted}");
        assert!(
            !fitted.contains("ID;"),
            "nothing inherited from above: {fitted}"
        );
        assert!(fitted_sub.contains(&user), "{fitted_sub}");
        assert_eq!(refused_fitted, None);
        assert!(!here_fitted);
        assert!(labelled, "a fitted folder takes the Low label");
        assert_eq!(
            after, before,
            "the folder, the one below it and a file: as they were"
        );
        assert_eq!(refused_after, Some(SandboxRefusal::LabelFailed));
        assert!(linked, "mklink /J");
        assert!(through_link, "a junction is refused, not followed");
        assert_eq!(work_after_link, before[0]);
    }

    /// t-2858 review F1: the system names its own folders, and each is refused (read only: no folder is changed, and the user's profile
    /// is not looked at here).
    #[test]
    fn the_system_s_own_folders_are_named_and_refused() {
        let kept = kept_places();
        assert!(kept.system.len() >= 3, "{:?}", kept.system);
        for s in &kept.system {
            assert!(s.is_dir(), "{s:?}");
            assert!(!s.to_string_lossy().starts_with(r"\\?\"), "{s:?}");
            assert_eq!(
                crate::prepare_refused_place(&s.join("x"), &kept),
                Some(crate::PrepareRefusal::SystemFolder),
                "{s:?}"
            );
        }
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from);
        assert!(windows.is_some_and(|w| kept.system.iter().any(|s| crate::same_path_text(s, &w))));
        let profiles = kept.profiles.clone().unwrap();
        assert!(profiles.is_dir());
        assert_eq!(
            crate::prepare_refused_place(&profiles.join("someone-else"), &kept),
            Some(crate::PrepareRefusal::OtherProfile)
        );
    }

    /// t-2858: a folder whose DACL another tool rewrote (seen on WHITE's `D:`: its own entries only, inheritance on) gets its own
    /// entries back as they were and stays open to its parent; what is below it comes back exactly.
    #[test]
    fn a_rewritten_folder_gets_its_own_entries_back() {
        fn own(sddl: &str) -> Vec<String> {
            sddl.split('(')
                .skip(1)
                .map(|a| a.trim_end_matches(')').to_string())
                .filter(|a| !a.split(';').nth(1).is_some_and(|f| f.contains("ID")))
                .collect()
        }
        let root = scratch("prepare-rewritten");
        let parent = root.join("volume");
        let work = parent.join("work");
        let sub = work.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        unlabelable(&parent);
        let user = current_user_sid_text().unwrap();
        // Its parent's entries copied as its own, inheritance still on: `/inheritance:d` makes such a folder.
        icacls(&[&work.to_string_lossy(), "/inheritance:d"]);
        icacls(&[&work.to_string_lossy(), "/inheritance:e"]);
        let before = folder_dacl(&work).unwrap();
        let before_sub = folder_dacl(&sub).unwrap();
        set_folder_dacl(&work, &fitted_dacl(&user)).unwrap();
        set_folder_dacl(&work, &before).unwrap();
        let after = folder_dacl(&work).unwrap();
        let after_sub = folder_dacl(&sub).unwrap();
        let refused = folder_refusal(&work).map(|(_, why)| why);
        // An account that may relabel any folder (an elevated administrator, as on the hosted runners) is refused nothing here; the
        // entries coming back are checked for every account.
        let relabels_anything = may_write_owner(&work);
        let _ = std::fs::remove_dir_all(&root);
        assert!(!own(&before).is_empty(), "{before}");
        assert_eq!(own(&after), own(&before), "{before} -> {after}");
        assert!(
            !after.starts_with("D:P"),
            "still open to its parent: {after}"
        );
        assert_eq!(after_sub, before_sub);
        assert_eq!(
            refused,
            (!relabels_anything).then_some(SandboxRefusal::LabelFailed)
        );
    }

    /// Re-review of #273, 4: a change that went through and still failed the start (the label is on, then an error) is taken back,
    /// because the folder was recorded before it was changed. Recording it after the change, as before, left the label behind.
    #[test]
    fn a_label_that_went_on_before_the_start_failed_is_taken_back() {
        let root = scratch("after-label");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(work.join("sub")).unwrap();
        std::fs::write(work.join("sub").join("f.txt"), "x").unwrap();
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        };
        FAIL_AFTER_LABEL.with(|f| f.set(true));
        let result = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity));
        FAIL_AFTER_LABEL.with(|f| f.set(false));
        let failed = result.is_err();
        drop(result);
        let left = icacls(&[&work.to_string_lossy(), "/T", "/C"]);
        let ledger_files = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert!(failed);
        assert!(!left.contains("Mandatory Label"), "left: {left}");
        assert!(!left.contains(&identity), "left: {left}");
        assert!(ledger_files.is_empty(), "ledgers left: {ledger_files:?}");
    }

    /// A crashed node's ledger for a folder whose name is not valid Unicode: recovery finds that folder again and undoes it (a lossy
    /// spelling named no folder, so recovery took it as gone, dropped the ledger, and the label and entry stayed for good).
    #[test]
    fn recovery_undoes_a_folder_whose_name_is_not_valid_unicode() {
        use std::os::windows::ffi::OsStringExt;
        let root = std::env::temp_dir().join(format!("agora-wide-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ledgers = root.join("ledgers");
        let mut name: Vec<u16> = "odd-".encode_utf16().collect();
        name.push(0xD800);
        let odd = root.join("work").join(std::ffi::OsString::from_wide(&name));
        std::fs::create_dir_all(&odd).unwrap();
        assert_eq!(path_from_ledger(&ledger_path(&odd)), odd);
        assert_eq!(path_from_ledger(&ledger_path(&root)), root);

        let sandbox = Sandbox::new(vec![], vec![odd.clone()]);
        let c = Confinement::in_ledger_dir(&sandbox, &ledgers, None).unwrap();
        let sid = Sid::from_string(&c.sid_text).unwrap();
        let ledger = c.ledger.clone();
        // A crash: nothing is taken back, and the owner is gone.
        std::mem::forget(c);
        assert!(has_explicit_label(&odd) && has_explicit_ace_for(&odd, sid.0));
        let text = std::fs::read_to_string(&ledger).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        std::fs::write(&ledger, format!("{ENDED_OWNER}\n{rest}")).unwrap();

        recover_in(&ledgers);
        assert!(!has_explicit_label(&odd), "the Low label stayed");
        assert!(
            !has_explicit_ace_for(&odd, sid.0),
            "the agent's entry stayed"
        );
        assert!(!ledger.exists(), "the ledger stayed although all is undone");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Audit 15 follow-up: `agora node run` recovers before it takes the data-folder lock, so a second node started next to a running
    /// one recovers while the first one's agents are confined. The running node's ledger names a live owner, so nothing of it is undone.
    #[test]
    fn recovery_leaves_a_running_nodes_permissions_alone() {
        let root = scratch("live-owner");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        // This test process is the running node.
        let c = Confinement::in_ledger_dir(&sandbox, &ledgers, None).unwrap();
        let sid = Sid::from_string(&c.sid_text).unwrap();
        assert!(has_explicit_label(&work) && has_explicit_ace_for(&work, sid.0));

        // The second node's recovery.
        recover_in(&ledgers);
        assert!(has_explicit_label(&work), "the Low label was taken back");
        assert!(
            has_explicit_ace_for(&work, sid.0),
            "the running agent's entry was taken back"
        );
        assert!(c.ledger.exists(), "the running node's ledger was dropped");

        // The running node's own stop still undoes everything.
        let ledger = c.ledger.clone();
        drop(c);
        assert!(!has_explicit_label(&work) && !has_explicit_ace_for(&work, sid.0));
        assert!(!ledger.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// t-3040: a write entry for this process's logon SID is no broad write grant any more, on a folder to write and on an owner-listed
    /// socket alike: no confined token holds that SID in its restricting list since t-817 (b) (agent-113's review of ADR-0083
    /// Amendment A refused it while one did). That the write stays closed to a confined token is
    /// `a_folder_only_the_logon_sid_may_write_is_closed_to_a_confined_token`.
    #[test]
    fn a_write_entry_for_the_logon_sid_is_no_broad_write_grant() {
        let root = scratch("logon-writer");
        let (open, read_only) = (root.join("work").join("open"), root.join("read").join("x"));
        std::fs::create_dir_all(&open).unwrap();
        std::fs::create_dir_all(&read_only).unwrap();
        let logon = format!("*{}", LogonSid::of_this_process().unwrap().text().unwrap());
        icacls(&[
            open.to_str().unwrap(),
            "/grant",
            &format!("{logon}:(OI)(CI)(M)"),
            "/Q",
        ]);
        icacls(&[
            read_only.to_str().unwrap(),
            "/grant",
            &format!("{logon}:(OI)(CI)(RX)"),
            "/Q",
        ]);
        let hit = broad_writer_below(&root.join("work"), false).unwrap();
        let read_hit = broad_writer_below(&root.join("read"), false).unwrap();

        let sock = root.join("s.sock");
        let _listening = Listening::at(&sock);
        let sid = Sid::from_string(&random_sid_string().unwrap()).unwrap();
        let before = open_socket(&sock).map(|f| socket_dacl_facts(&f, sid.0));
        icacls(&[
            sock.to_str().unwrap(),
            "/grant",
            &format!("{logon}:(W)"),
            "/Q",
        ]);
        let after = open_socket(&sock).map(|f| socket_dacl_facts(&f, sid.0));
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
        assert_eq!(hit, None, "{open:?}");
        assert_eq!(read_hit, None);
        assert_eq!(before, Some(Some((false, false))));
        assert_eq!(after, Some(Some((false, false))));
    }

    /// t-3040's proof: a folder labelled Low (as an allowed folder is) whose DACL lets the logon SID write, and no confined group, is
    /// closed to a confined token: the normal check passes through the logon SID, the integrity check through the Low label, and the
    /// restricting check (the agent's SID, `Everyone`, `Users`) refuses. The same token writes once the agent's SID has an entry, so the
    /// refusal is the restricting check's and nothing else's.
    #[test]
    fn a_folder_only_the_logon_sid_may_write_is_closed_to_a_confined_token() {
        use windows_sys::Win32::Security::{
            DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TokenImpersonation,
            TOKEN_IMPERSONATE,
        };
        use windows_sys::Win32::System::Threading::SetThreadToken;
        let root = scratch("logon-only-write");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let user = current_user_sid_text().unwrap();
        let logon = LogonSid::of_this_process().unwrap().text().unwrap();
        // Only the user, SYSTEM and the logon SID (Modify); nothing inherited, no `Everyone` or `Users`.
        set_folder_dacl(
            &work,
            &format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;0x1301bf;;;{logon})"),
        )
        .unwrap();
        set_low_label(&work, true).unwrap();
        let agent_text = random_sid_string().unwrap();
        let token = restricted_token(&Sid::from_string(&agent_text).unwrap(), None).unwrap();
        let mut imp: HANDLE = null_mut();
        // SAFETY: a token made by CreateRestrictedToken (full access) and an out pointer.
        assert!(
            unsafe {
                DuplicateTokenEx(
                    token.0,
                    TOKEN_IMPERSONATE | TOKEN_QUERY,
                    null(),
                    SecurityImpersonation,
                    TokenImpersonation,
                    &mut imp,
                )
            } != 0
        );
        let imp = Token(imp);
        // Writes one file as the confined token, on a thread of its own.
        let write_as_agent = |name: &str| {
            let (raw, file) = (imp.0 as usize, work.join(name));
            std::thread::spawn(move || {
                // SAFETY: an impersonation token that outlives this thread (joined below), set on this thread only.
                assert!(unsafe { SetThreadToken(null(), raw as HANDLE) } != 0);
                let wrote = std::fs::write(&file, b"x");
                // SAFETY: undoes the impersonation of this thread.
                unsafe { RevertToSelf() };
                wrote
            })
            .join()
            .unwrap()
        };
        let refused = write_as_agent("refused.txt");
        // The control: the same token with an entry for its own SID writes.
        set_folder_dacl(
            &work,
            &format!(
                "D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;0x1301bf;;;{logon})(A;OICI;0x1301bf;;;{agent_text})"
            ),
        )
        .unwrap();
        let allowed = write_as_agent("allowed.txt");
        let _ = set_low_label(&work, false);
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
        assert_eq!(
            refused.as_ref().map_err(io::Error::kind).err(),
            Some(io::ErrorKind::PermissionDenied),
            "{refused:?}"
        );
        assert!(allowed.is_ok(), "{allowed:?}");
    }

    #[test]
    fn a_null_dacl_is_a_broad_write_grant() {
        let root = scratch("null-dacl");
        let open = root.join("work").join("open");
        std::fs::create_dir_all(&open).unwrap();
        let mut sd = null_mut();
        // SAFETY: a valid NUL-terminated string and an out pointer; freed below.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide("D:NO_ACCESS_CONTROL".as_ref()).as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        };
        assert_ne!(made, 0);
        // SAFETY: a NUL-terminated path and the descriptor made above.
        let set = unsafe {
            SetFileSecurityW(
                wide(open.as_os_str()).as_ptr(),
                DACL_SECURITY_INFORMATION,
                sd,
            )
        };
        // SAFETY: allocated by the conversion above.
        unsafe { LocalFree(sd) };
        assert_ne!(set, 0);
        let hit = broad_writer_below(&root.join("work"), false).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(hit, Some((open, SandboxRefusal::BroadWriteGrant)));
    }

    /// #571: a hard link in the worktree to a file outside it, made before the agent starts, would carry the agent's grant to that
    /// file. Such a worktree is refused, naming the link; the same link in `node_modules`, `target` or `.git` (package stores and git
    /// link on purpose) or in a write place that is not the worktree is not.
    #[test]
    fn a_worktree_holding_a_hard_link_to_a_file_outside_is_refused() {
        let root = scratch("links571");
        let work = root.join("work");
        for d in ["node_modules/pkg", "target", ".git/objects", "src"] {
            std::fs::create_dir_all(work.join(d)).unwrap();
        }
        std::fs::create_dir_all(root.join("outside")).unwrap();
        std::fs::write(root.join("outside").join("zshrc"), "rc").unwrap();
        std::fs::write(work.join("src").join("plain.txt"), "x").unwrap();
        for d in ["node_modules/pkg", "target", ".git/objects"] {
            std::fs::hard_link(
                root.join("outside").join("zshrc"),
                work.join(d).join("linked"),
            )
            .unwrap();
        }
        // Package stores and git: walked for grants, never refused for their links.
        assert_eq!(broad_writer_below(&work, true).unwrap(), None);
        let link = work.join("src").join("y");
        std::fs::hard_link(root.join("outside").join("zshrc"), &link).unwrap();
        let hit = broad_writer_below(&work, true).unwrap();
        // Another write place (not the worktree) is not checked for links.
        let elsewhere = broad_writer_below(&work, false).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(hit, Some((link, SandboxRefusal::WritableHasLinks)));
        assert_eq!(elsewhere, None);
    }

    /// #591 review: the exemption is for folders only. A hard-linked regular file named `node_modules`, `target` or `.git` is
    /// refused like any other.
    #[test]
    fn a_linked_file_named_like_an_exempt_folder_is_still_refused() {
        for name in ["node_modules", "target", ".git", "NODE_MODULES"] {
            let root = scratch(&format!("links571n-{}", name.trim_start_matches('.')));
            let work = root.join("work");
            std::fs::create_dir_all(&work).unwrap();
            std::fs::write(root.join("outside"), "rc").unwrap();
            std::fs::hard_link(root.join("outside"), work.join(name)).unwrap();
            let hit = broad_writer_below(&work, true).unwrap();
            let _ = std::fs::remove_dir_all(&root);
            assert_eq!(
                hit,
                Some((work.join(name), SandboxRefusal::WritableHasLinks)),
                "{name}"
            );
        }
    }

    /// #571 (review): a write entry that is itself a file (a manifest's `~/.claude.json`) is granted like a folder, so one with
    /// another name elsewhere is refused too; a plain file entry is not.
    #[test]
    fn a_write_entry_that_is_a_linked_file_is_refused() {
        let root = scratch("links571f");
        std::fs::write(root.join("plain.json"), "{}").unwrap();
        std::fs::write(root.join("real.json"), "{}").unwrap();
        std::fs::hard_link(root.join("real.json"), root.join("entry.json")).unwrap();
        let profile = |entry: &str| Sandbox {
            read: vec![],
            write: vec![root.join(entry)],
            ..Default::default()
        };
        let plain = preflight(&profile("plain.json"));
        let linked = preflight(&profile("entry.json"));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(plain, Ok(()));
        assert_eq!(
            linked,
            Err((root.join("entry.json"), SandboxRefusal::WritableHasLinks))
        );
    }

    /// Review of #273, 5: a relaunch keeps the agent's identity (its mesh endpoint admits exactly that SID), so two confinements of one
    /// identity can overlap. Each has its own ledger, and the one that ends first leaves the other's grant in place.
    #[test]
    fn a_late_end_of_an_earlier_spawn_leaves_the_next_spawns_grant() {
        let root = scratch("respawn");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        };
        let earlier = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).unwrap();
        let next = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).unwrap();
        let two_ledgers = files_in(&ledgers).len();
        drop(earlier);
        let after_earlier = icacls(&[&work.to_string_lossy()]);
        let ledgers_after_earlier = files_in(&ledgers).len();
        drop(next);
        let after_both = icacls(&[&work.to_string_lossy()]);
        let ledgers_after_both = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(two_ledgers, 2);
        assert!(after_earlier.contains(&identity), "{after_earlier}");
        assert!(after_earlier.contains("Mandatory Label"), "{after_earlier}");
        assert_eq!(ledgers_after_earlier, 1);
        assert!(!after_both.contains(&identity), "{after_both}");
        assert!(!after_both.contains("Mandatory Label"), "{after_both}");
        assert!(ledgers_after_both.is_empty(), "{ledgers_after_both:?}");
    }

    /// t-817 (b): the restricting list is the agent's SID, `Everyone` and `Users`: no logon SID (T100, `Local\` names) and no
    /// `RESTRICTED` (the user's registry hive).
    #[test]
    fn the_restricting_list_holds_neither_the_logon_sid_nor_restricted() {
        use windows_sys::Win32::Security::TokenRestrictedSids;
        let agent_text = random_sid_string().unwrap();
        let token = restricted_token(&Sid::from_string(&agent_text).unwrap(), None).unwrap();
        let mut needed = 0u32;
        // SAFETY: the documented size query.
        unsafe { GetTokenInformation(token.0, TokenRestrictedSids, null_mut(), 0, &mut needed) };
        let mut buf = vec![0u8; needed as usize];
        // SAFETY: `buf` is `needed` bytes.
        assert!(
            unsafe {
                GetTokenInformation(
                    token.0,
                    TokenRestrictedSids,
                    buf.as_mut_ptr().cast(),
                    needed,
                    &mut needed,
                )
            } != 0
        );
        // SAFETY: a TOKEN_GROUPS at the start of `buf`, holding `GroupCount` entries.
        let groups = unsafe { &*(buf.as_ptr().cast::<TOKEN_GROUPS>()) };
        // SAFETY: as above.
        let entries = unsafe {
            std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize)
        };
        let mut got: Vec<String> = entries.iter().map(|g| sid_text(g.Sid).unwrap()).collect();
        got.sort();
        let mut want = vec![
            agent_text,
            "S-1-1-0".to_string(),
            "S-1-5-32-545".to_string(),
        ];
        want.sort();
        assert_eq!(got, want);
    }

    /// t-1110: compare both tokens against in-memory descriptors. The first grants a read right only to the current user. The second
    /// is a shape for HKCU\Software on the hosted Windows runner: KEY_READ for RESTRICTED (`RC`, S-1-5-12) and none for Everyone or
    /// Users, as the CI ACL step printed (it printed only those three entries; the user's full-control entry is assumed). The confined
    /// token's restricting SIDs are the agent, Everyone and Users, so neither may grant it a read; the ordinary token reads both.
    #[test]
    fn a_user_only_access_rule_refuses_the_confined_token() {
        use windows_sys::Win32::Security::{
            AccessCheck, DuplicateToken, SecurityIdentification, GENERIC_MAPPING,
        };

        let mut normal = Token(null_mut());
        // SAFETY: this process's pseudo handle and an out parameter owned by Token on success.
        assert!(
            unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE, &mut normal.0) } != 0,
            "{}",
            last_error()
        );
        let agent = Sid::from_string(&random_sid_string().unwrap()).unwrap();
        let confined = restricted_token(&agent, None).unwrap();
        let user = current_user_sid_text().unwrap();

        // (name, SDDL, the right asked for and its generic mapping's read).
        const KEY_READ: u32 = 0x20019;
        let cases = [
            (
                "user-only",
                format!("O:{user}G:{user}D:P(A;;0x1;;;{user})"),
                0x1,
            ),
            (
                "runner HKCU\\Software shape",
                format!("O:{user}G:{user}D:P(A;;0xf003f;;;{user})(A;;0x20019;;;RC)"),
                KEY_READ,
            ),
        ];
        for (name, sddl, read) in cases {
            let mut descriptor = null_mut();
            // SAFETY: a NUL-terminated SDDL string and a writable descriptor out parameter.
            assert!(
                unsafe {
                    ConvertStringSecurityDescriptorToSecurityDescriptorW(
                        wide(sddl.as_ref()).as_ptr(),
                        SDDL_REVISION_1,
                        &mut descriptor,
                        null_mut(),
                    )
                } != 0,
                "{name}: {}",
                last_error()
            );
            let check = |primary| -> io::Result<(bool, u32)> {
                let mut identity = Token(null_mut());
                // SAFETY: a live token with TOKEN_DUPLICATE and a writable output owned by Token on success.
                if unsafe { DuplicateToken(primary, SecurityIdentification, &mut identity.0) } == 0
                {
                    return Err(last_error());
                }
                let mapping = GENERIC_MAPPING {
                    GenericRead: read,
                    GenericWrite: 0,
                    GenericExecute: 0,
                    GenericAll: read,
                };
                let mut privileges = [0u32; 16];
                let mut size = std::mem::size_of_val(&privileges) as u32;
                let (mut granted, mut allowed) = (0, 0);
                // SAFETY: the descriptor and identification token live through this call. The aligned privilege buffer and outputs are writable.
                if unsafe {
                    AccessCheck(
                        descriptor,
                        identity.0,
                        read,
                        &mapping,
                        privileges.as_mut_ptr().cast(),
                        &mut size,
                        &mut granted,
                        &mut allowed,
                    )
                } == 0
                {
                    return Err(last_error());
                }
                Ok((allowed != 0, granted))
            };
            let ordinary = check(normal.0);
            let confined_access = check(confined.0);
            // SAFETY: allocated once by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe { LocalFree(descriptor) };
            let (ordinary, confined_access) = (ordinary.unwrap(), confined_access.unwrap());
            assert!(
                ordinary.0,
                "{name}: the user must read (asked {read:#x}, granted {:#x})",
                ordinary.1
            );
            assert!(
                !confined_access.0,
                "{name}: the confined token must not read (asked {read:#x}, granted {:#x})",
                confined_access.1
            );
        }
    }

    /// Whether the window station and desktop this process starts agents on hold an entry for `sid`: `(station, desktop)`.
    fn window_entries(sid: &str) -> (bool, bool) {
        let (station, desktop) = own_window_names().unwrap();
        let sid = Sid::from_string(sid).unwrap();
        (
            WindowObject::station(&station).unwrap().has_entry(sid.0),
            WindowObject::desktop(&desktop).unwrap().has_entry(sid.0),
        )
    }

    /// t-817 (b): a confinement gives its SID an entry on its window station and desktop and takes both back when it ends, ledger and
    /// all. A relaunch of the same agent keeps them until it ends too.
    #[test]
    fn the_window_entries_go_with_the_agent() {
        let root = scratch("window");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        };
        let earlier = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).unwrap();
        let during = window_entries(&identity);
        let text = std::fs::read_to_string(&files_in(&ledgers)[0]).unwrap();
        let next = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).unwrap();
        drop(earlier);
        let after_earlier = window_entries(&identity);
        drop(next);
        let after = window_entries(&identity);
        let left = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(during, (true, true));
        let last = text.lines().last().unwrap_or_default();
        assert!(
            last.starts_with(&format!("{WINDOW_LINE}\t{}\t", this_session()))
                && last.ends_with(&identity),
            "{text}"
        );
        assert_eq!(after_earlier, (true, true), "a relaunch lost its entries");
        assert_eq!(after, (false, false));
        assert!(left.is_empty(), "{left:?}");
    }

    /// t-817 (b): after a crash (the confinement never dropped, its node gone) recovery takes the window station and desktop entries
    /// back with the folder grants, and drops the ledger.
    #[test]
    fn recovery_takes_back_a_crashed_agents_window_entries() {
        let root = scratch("window-crash");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        };
        let crashed = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity)).unwrap();
        let during = window_entries(&identity);
        // As a crash leaves it: nothing taken back, and the ledger's owner gone.
        std::mem::forget(crashed);
        let ledger = files_in(&ledgers).pop().unwrap();
        let text = std::fs::read_to_string(&ledger).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        std::fs::write(&ledger, format!("{ENDED_OWNER}\n{rest}")).unwrap();
        recover_in(&ledgers);
        let after = window_entries(&identity);
        let acl = icacls(&[&work.to_string_lossy()]);
        let left = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(during, (true, true));
        assert_eq!(after, (false, false));
        assert!(!acl.contains(&identity), "{acl}");
        assert!(left.is_empty(), "{left:?}");
    }

    /// A `#window` line of another logon session (its window station is gone with it, or out of reach) is done: recovery drops the
    /// ledger instead of keeping it for good, and leaves this session's objects alone, even an entry of that very SID here.
    #[test]
    fn recovery_counts_another_sessions_window_line_as_done() {
        let root = scratch("window-other");
        let ledgers = root.join("ledgers");
        let sid_text = random_sid_string().unwrap();
        let sid = Sid::from_string(&sid_text).unwrap();
        let (station, desktop) = own_window_names().unwrap();
        let object = WindowObject::station(&station).unwrap();
        object.change(sid.0, WINSTA_MASK, true).unwrap();
        let line = window_line(
            this_session().wrapping_add(1000),
            &station,
            &desktop,
            &sid_text,
        );
        std::fs::write(
            ledgers.join("other.acl"),
            format!("{ENDED_OWNER}\n{line}\n"),
        )
        .unwrap();
        recover_in(&ledgers);
        let kept = object.has_entry(sid.0);
        let _ = object.change(sid.0, 0, false);
        let left = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            kept,
            "recovery changed this session's station for another session's line"
        );
        assert!(left.is_empty(), "{left:?}");
    }

    /// On this session's own window station, an object a `#window` line names that cannot be opened is not counted as done: its entry
    /// may still be there, so the ledger is kept and tried again. Here, a desktop of that name does not exist.
    #[test]
    fn recovery_keeps_a_ledger_whose_window_object_cannot_be_opened() {
        let root = scratch("window-unopened");
        let ledgers = root.join("ledgers");
        let (station, _) = own_window_names().unwrap();
        let line = window_line(
            this_session(),
            &station,
            "agora-no-such-desktop",
            &random_sid_string().unwrap(),
        );
        std::fs::write(
            ledgers.join("unopened.acl"),
            format!("{ENDED_OWNER}\n{line}\n"),
        )
        .unwrap();
        recover_in(&ledgers);
        let left = files_in(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(left.len(), 1, "{left:?}");
    }

    /// F517902: a ledger that is there but cannot be read (here a folder named like one; on a machine, one held open by another writer
    /// or whose permissions changed) may belong to a running agent. It counts as using every line, as live, and makes the folders
    /// running agents write unknown, so nothing a running agent may need is taken back or kept away from it. A ledger removed since
    /// the folder was listed (not found) still counts as nothing.
    #[test]
    fn a_ledger_that_cannot_be_read_is_taken_as_in_use() {
        let root = scratch("unreadable-ledger");
        let ledgers = root.join("ledgers");
        let own = ledgers.join("own.acl");
        std::fs::write(&own, format!("{ENDED_OWNER}\n")).unwrap();
        let line = format!(
            "{}	{}",
            random_sid_string().unwrap(),
            root.join("work").display()
        );
        assert!(
            !line_in_use_elsewhere(&line, &own),
            "alone, nobody else uses it"
        );
        assert!(!live_ledgers(&ledgers));
        assert_eq!(live_writes(&ledgers), Some(vec![]));
        std::fs::create_dir(ledgers.join("unreadable.acl")).unwrap();
        let in_use = line_in_use_elsewhere(&line, &own);
        let live = live_ledgers(&ledgers);
        let writes = live_writes(&ledgers);
        let _ = std::fs::remove_dir_all(&root);
        assert!(in_use, "an unreadable ledger may list the line");
        assert!(live, "an unreadable ledger may be a running node's");
        assert_eq!(writes, None, "what it lists is unknown");
    }

    /// F517903: a folder on a drive or share that is away (its root does not answer) is not gone: the ledger that names it is kept,
    /// to be taken back when the drive is there again. A folder that is gone from a drive that is there has nothing to undo.
    #[test]
    fn recovery_keeps_a_ledger_whose_folder_is_on_a_drive_that_is_away() {
        let Some(away) = ('D'..='Z')
            .rev()
            .find(|c| !Path::new(&format!("{c}:\\")).exists())
        else {
            eprintln!("skipped: every drive letter is in use");
            return;
        };
        let root = scratch("drive-away");
        let ledgers = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let on_away = ledgers.join("away.acl");
        std::fs::write(
            &on_away,
            format!("{ENDED_OWNER}\n{sid}\t{away}:\\agora-away\\work\n"),
        )
        .unwrap();
        let gone = ledgers.join("gone.acl");
        let gone_folder = root.join("removed-work");
        std::fs::write(
            &gone,
            format!("{ENDED_OWNER}\n{sid}\t{}\n", gone_folder.display()),
        )
        .unwrap();
        recover_in(&ledgers);
        let kept = on_away.exists();
        let dropped = !gone.exists();
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            kept,
            "a ledger naming a folder on a drive that is away is kept"
        );
        assert!(dropped, "a ledger naming a folder that is gone is removed");
        // Only "not found" with the root there is gone: an error of another kind (here a name the system refuses) is away.
        let temp = std::env::temp_dir();
        assert_eq!(folder_place(&temp), FolderPlace::Here);
        assert_eq!(
            folder_place(&temp.join("agora-no-such-folder")),
            FolderPlace::Gone
        );
        assert_eq!(folder_place(&temp.join("bad<name")), FolderPlace::Away);
        assert!(may_exist(&temp));
        assert!(!may_exist(&temp.join("agora-no-such-folder")));
        assert!(
            may_exist(&temp.join("bad<name")),
            "an error that is not \"not found\" may be a folder"
        );
        assert_eq!(
            folder_place(Path::new(&format!("{away}:\\x"))),
            FolderPlace::Away
        );
    }

    /// agent-305's M1 of the F517902 read: a ledger folder that is there but cannot be listed (here a file stands at its place) may hold
    /// running agents' ledgers: every line counts as in use, a ledger as live, and what they write as unknown. A ledger folder that is
    /// not there (no agent ever ran) holds none.
    #[test]
    fn a_ledger_folder_that_cannot_be_listed_is_taken_as_in_use() {
        let root = scratch("unlistable-ledgers");
        let missing = root.join("no-ledgers");
        let blocked = root.join("blocked");
        std::fs::write(&blocked, "not a folder").unwrap();
        let line = format!(
            "{}\t{}",
            random_sid_string().unwrap(),
            root.join("work").display()
        );
        let missing_answers = (
            line_in_use_elsewhere(&line, &missing.join("own.acl")),
            live_ledgers(&missing),
            live_writes(&missing),
        );
        let blocked_answers = (
            line_in_use_elsewhere(&line, &blocked.join("own.acl")),
            live_ledgers(&blocked),
            live_writes(&blocked),
        );
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(missing_answers, (false, false, Some(vec![])));
        assert_eq!(blocked_answers, (true, true, None));
    }

    /// agent-305's M2 of the F517902 read: a socket that cannot be reached now (here on a drive that is away) is not taken back, so the
    /// ledger naming it stays; one that is gone from a drive that is there has nothing to undo.
    #[test]
    fn a_socket_that_cannot_be_reached_keeps_its_ledger() {
        let Some(away) = ('D'..='Z')
            .rev()
            .find(|c| !Path::new(&format!("{c}:\\")).exists())
        else {
            eprintln!("skipped: every drive letter is in use");
            return;
        };
        let root = scratch("socket-away");
        let ledgers = root.join("ledgers");
        let sid_text = random_sid_string().unwrap();
        let sid = Sid::from_string(&sid_text).unwrap();
        let on_away = PathBuf::from(format!("{away}:\\agora-away\\agent.sock"));
        let gone = root.join("gone.sock");
        assert!(
            !take_socket_back(&on_away, sid.0, true),
            "not reached: not done"
        );
        assert!(
            take_socket_back(&gone, sid.0, true),
            "gone: nothing to undo"
        );
        let away_ledger = ledgers.join("away.acl");
        std::fs::write(
            &away_ledger,
            format!("{ENDED_OWNER}\n{}\n", socket_line(&on_away, &sid_text)),
        )
        .unwrap();
        let label_ledger = ledgers.join("label.acl");
        std::fs::write(
            &label_ledger,
            format!("{ENDED_OWNER}\n{}\n", socket_label_line(&on_away)),
        )
        .unwrap();
        let gone_ledger = ledgers.join("gone.acl");
        std::fs::write(
            &gone_ledger,
            format!("{ENDED_OWNER}\n{}\n", socket_line(&gone, &sid_text)),
        )
        .unwrap();
        recover_in(&ledgers);
        let kept = (
            away_ledger.exists(),
            label_ledger.exists(),
            gone_ledger.exists(),
        );
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(kept, (true, true, false));
    }

    /// F517830 round (agent-305's read): a file below a writable folder whose DACL cannot be read is refused as a broad write grant,
    /// naming the file. Here `OWNER RIGHTS` is denied `READ_CONTROL` on one scratch file (an `OWNER RIGHTS` entry takes the owner's
    /// implicit rights away), so even its owner cannot read its DACL.
    #[test]
    fn a_file_whose_permissions_cannot_be_read_is_refused_by_name() {
        let root = scratch("dacl-unreadable");
        let work = root.join("work");
        std::fs::create_dir_all(work.join("sub")).unwrap();
        let hidden = work.join("sub").join("closed.txt");
        std::fs::write(&hidden, "x").unwrap();
        assert_eq!(
            broad_writer_below(&work, false).unwrap(),
            None,
            "readable: nothing to refuse"
        );
        icacls(&[&hidden.to_string_lossy(), "/deny", "*S-1-3-4:(RC)"]);
        let hit = broad_writer_below(&work, false).unwrap();
        icacls(&[&hidden.to_string_lossy(), "/remove:d", "*S-1-3-4"]);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(hit, Some((hidden, SandboxRefusal::BroadWriteGrant)));
    }

    /// agent-305's read of (f): the walk never follows a link or junction, so neither is asked about its target. A dangling junction and
    /// one to a folder whose DACL nobody can read, both inside the writable folder, refuse nothing.
    #[test]
    fn a_junction_is_asked_about_itself_not_its_target() {
        let root = scratch("junction-target");
        let work = root.join("work");
        let closed = root.join("closed");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&closed).unwrap();
        let mklink = |link: &Path, target: &Path| {
            let ok = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "mklink /J {link:?}");
        };
        mklink(&work.join("dangling"), &root.join("not-there"));
        mklink(&work.join("to-closed"), &closed);
        icacls(&[&closed.to_string_lossy(), "/deny", "*S-1-3-4:(RC)"]);
        let target_unreadable = grants_write_checked(&closed, &[]).is_err();
        let hit = broad_writer_below(&work, false).unwrap();
        icacls(&[&closed.to_string_lossy(), "/remove:d", "*S-1-3-4"]);
        let _ = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "rmdir"])
            .arg(work.join("dangling"))
            .status();
        let _ = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "rmdir"])
            .arg(work.join("to-closed"))
            .status();
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            target_unreadable,
            "the junction's target cannot be read: the test means something"
        );
        assert_eq!(hit, None);
    }

    #[test]
    fn a_ledger_is_alive_while_its_owner_runs_and_stale_otherwise() {
        // This very process owns the line it just wrote.
        assert!(owner_alive(owner_line().trim_end()));
        // A pid nobody has, a wrong start time for a live pid, and a line that is not an owner line.
        assert!(!owner_alive("#owner\t4294967290\t1"));
        // A ledger kept after a failed removal is marked ended, hence stale.
        assert!(!owner_alive(ENDED_OWNER));
        let pid = std::process::id();
        assert!(!owner_alive(&format!("#owner\t{pid}\t1")));
        assert!(!owner_alive("S-1-5-21-1-2-3-4\tC:\\x"));
        assert!(!owner_alive(""));
    }

    /// A folder the user may read and empty but whose permissions they may not change (an `OWNER RIGHTS` entry takes the owner's
    /// implicit `WRITE_DAC` away), and that grants nothing to `Users` or `Everyone`: what `System32` or `Program Files` is to a user.
    fn unchangeable(dir: &Path) {
        let user = format!("*{}", current_user_sid_text().unwrap());
        icacls(&[
            &dir.to_string_lossy(),
            "/inheritance:r",
            "/grant:r",
            &format!("{user}:(OI)(CI)(RX,D,DC)"),
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "/grant:r",
            "*S-1-3-4:(OI)(CI)(RX,D,DC)",
        ]);
    }

    /// `cmd /c rmdir`: `remove_dir_all` first tries to clear attributes, which [`unchangeable`] does not allow.
    fn remove(dir: &Path) {
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(dir)
            .output();
    }

    /// Whether this process may rewrite `dir`'s DACL: opening it for `WRITE_DAC` asks the same access check without changing anything.
    /// A test that needs a folder the user may not change asks this first: an elevated administrator (a CI runner) may change more.
    fn may_change_dacl(dir: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        const WRITE_DAC: u32 = 0x0004_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        std::fs::OpenOptions::new()
            .access_mode(WRITE_DAC)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)
            .is_ok()
    }

    /// The folders of `candidates` this process may not re-permission, each said when it is not one.
    fn unchangeable_of(candidates: &[&Path]) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for c in candidates {
            if may_change_dacl(c) {
                eprintln!(
                    "premise does not hold here: this process may change the DACL of {}",
                    c.display()
                );
            } else {
                out.push(c.to_path_buf());
            }
        }
        out
    }

    /// #898: a read grant left out is said once per folder and process, not at every confined start; another folder is still said.
    #[test]
    fn a_read_grant_left_out_is_said_once_per_folder() {
        let root = scratch("read-said-once");
        let (a, b) = (root.join("a"), root.join("b"));
        assert!(first_time_left_out(&a));
        assert!(!first_time_left_out(&a));
        assert!(!first_time_left_out(&a));
        assert!(first_time_left_out(&b));
        remove(&root);
    }

    /// A folder to read whose permissions the user may not change (`System32`, where `cmd.exe` is) is left out, and the start goes on;
    /// before, `ERROR_ACCESS_DENIED` failed every confined start whose program lives there or in `Program Files`.
    #[test]
    fn a_read_grant_the_user_may_not_make_is_left_out_and_the_start_goes_on() {
        let root = scratch("read-unchangeable");
        let ledgers = root.join("ledgers");
        let (work, locked) = (root.join("work"), root.join("locked"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&locked).unwrap();
        unchangeable(&locked);
        let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let refused = unchangeable_of(&[&locked, &system32]);
        if refused.is_empty() {
            remove(&root);
            eprintln!("skipped: no folder here that this process may not re-permission");
            return;
        }
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: refused.clone(),
            write: vec![work.clone()],
            ..Default::default()
        };
        let c = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity));
        let started = c.as_ref().map(|_| ()).map_err(ToString::to_string);
        let on_refused: Vec<String> = refused
            .iter()
            .map(|p| icacls(&[&p.to_string_lossy()]))
            .collect();
        let on_work = icacls(&[&work.to_string_lossy()]);
        drop(c);
        let ledger_files = files_in(&ledgers);
        remove(&root);
        if let Err(e) = started {
            panic!("the start must go on: {e}");
        }
        for acl in &on_refused {
            assert!(!acl.contains(&identity), "{acl}");
        }
        assert!(
            on_work.contains(&identity),
            "the folder to write is granted: {on_work}"
        );
        assert!(ledger_files.is_empty(), "ledgers left: {ledger_files:?}");
    }

    /// A crashed node's agent with a read grant left out (`System32`): recovery takes back what was granted and drops the ledger. It
    /// tried to take back the left-out entry too, was refused, and kept the ledger for good, so every node start tried again (WHITE,
    /// 2026-12-01, t-394).
    #[test]
    fn recovery_drops_a_ledger_whose_read_grant_was_left_out() {
        let root = scratch("recover-left-out");
        let ledgers = root.join("ledgers");
        let (work, locked) = (root.join("work"), root.join("locked"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&locked).unwrap();
        unchangeable(&locked);
        let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let refused = unchangeable_of(&[&locked, &system32]);
        if refused.is_empty() {
            remove(&root);
            eprintln!("skipped: no folder here that this process may not re-permission");
            return;
        }
        let sandbox = Sandbox {
            read: refused,
            write: vec![work.clone()],
            ..Default::default()
        };
        let c = Confinement::in_ledger_dir(&sandbox, &ledgers, None).unwrap();
        let sid = Sid::from_string(&c.sid_text).unwrap();
        let ledger = c.ledger.clone();
        // A crash: nothing is taken back, and the owner is gone.
        std::mem::forget(c);
        let text = std::fs::read_to_string(&ledger).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        std::fs::write(&ledger, format!("{ENDED_OWNER}\n{rest}")).unwrap();

        recover_in(&ledgers);
        let entry_stayed = has_explicit_ace_for(&work, sid.0);
        let ledger_stayed = ledger.exists();
        remove(&root);
        assert!(!entry_stayed, "the agent's entry on its folder stayed");
        assert!(!ledger_stayed, "the ledger stayed although all is undone");
    }

    /// Only reads are left out: a folder to write whose permissions the user may not change still fails the start, with nothing left.
    #[test]
    fn a_write_grant_the_user_may_not_make_still_fails_the_start() {
        let root = scratch("write-unchangeable");
        let ledgers = root.join("ledgers");
        let locked = root.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        unchangeable(&locked);
        let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        // The scratch folder first: only where it may be re-permissioned here is `System32` the folder asked to write.
        let Some(target) = unchangeable_of(&[&locked, &system32]).into_iter().next() else {
            remove(&root);
            eprintln!("skipped: no folder here that this process may not re-permission");
            return;
        };
        let identity = random_sid_string().unwrap();
        let sandbox = Sandbox {
            read: vec![],
            write: vec![target.clone()],
            ..Default::default()
        };
        let result = Confinement::in_ledger_dir(&sandbox, &ledgers, Some(&identity));
        let failed = result.is_err();
        drop(result);
        let on_target = icacls(&[&target.to_string_lossy()]);
        let ledger_files = files_in(&ledgers);
        remove(&root);
        assert!(failed, "the start must fail ({})", target.display());
        assert!(!on_target.contains(&identity), "{on_target}");
        assert!(ledger_files.is_empty(), "ledgers left: {ledger_files:?}");
    }

    /// The premise probe itself: the owner of a plain folder may re-permission it, and nothing is changed by asking.
    #[test]
    fn the_owner_may_change_a_plain_folders_dacl() {
        let root = scratch("probe");
        let before = icacls(&[&root.to_string_lossy()]);
        assert!(may_change_dacl(&root));
        assert_eq!(icacls(&[&root.to_string_lossy()]), before);
        remove(&root);
    }

    // ----- t-11636 slice 4b part A: an agent's confinement made for a kept start (`winkeep::KeptConfinement`) -----

    /// This process, pinned as the holder is: its watch and its start time.
    fn this_holder() -> (crate::ProcessWatch, u64) {
        let start = crate::process_start_time(std::process::id()).unwrap();
        (
            crate::ProcessWatch::open(std::process::id(), start).unwrap(),
            start,
        )
    }

    fn ledger_files(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |d| d.count())
    }

    /// t-11636 slice 4b (agent-249's S1 of the B+C read): what a kept start's confinement costs beside the node's own start's, on the
    /// folder `AGORA_MEASURE_TREE` names (a scratch copy of a large worktree: its permissions get a synthetic agent's entry, taken back
    /// at the drop). Run by hand: `cargo test -p agora-platform --lib -- --ignored measure_kept_confinement --nocapture`.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_kept_confinement_beside_the_node_s_own() {
        let Some(source) = std::env::var_os("AGORA_MEASURE_TREE").map(std::path::PathBuf::from)
        else {
            return;
        };
        let root = scratch("kept-measure");
        let ledgers = root.join("ledgers");
        // Copied into the scratch folder first: a folder whose user lacks WRITE_OWNER (WHITE's D:\Codebox) cannot take the label.
        fn copy(from: &Path, to: &Path) -> usize {
            std::fs::create_dir_all(to).unwrap();
            let mut n = 0;
            for e in std::fs::read_dir(from).unwrap().flatten() {
                let (f, t) = (e.path(), to.join(e.file_name()));
                if e.file_type().unwrap().is_dir() {
                    n += copy(&f, &t);
                } else {
                    std::fs::copy(&f, &t).unwrap();
                    n += 1;
                }
            }
            n
        }
        let tree = root.join("tree");
        let files = copy(&source, &tree);
        eprintln!("MEASURE files {files}");
        let sandbox = Sandbox::new(vec![], vec![tree]);
        let (holder, start) = this_holder();
        let mut own = Vec::new();
        let mut kept = Vec::new();
        for _ in 0..3 {
            let t = std::time::Instant::now();
            drop(Confinement::in_ledger_dir(&sandbox, &ledgers, None).unwrap());
            own.push(t.elapsed());
            let t = std::time::Instant::now();
            drop(
                crate::winkeep::KeptConfinement::in_ledger_dir(
                    &sandbox, &ledgers, None, &holder, start,
                )
                .unwrap(),
            );
            kept.push(t.elapsed());
        }
        eprintln!("MEASURE own (make + drop) {own:?}");
        eprintln!("MEASURE kept (make + drop) {kept:?}");
    }

    /// Part A: the grants and the ledger are the node's own start's, the token is made from the holder's (its restricting list is what
    /// decision 2 expects), a holder whose start time does not match is refused before anything is made, and dropped before `keep` it
    /// takes everything back, leaving as many ledgers as before (the fallback's count, agent-249's plan point A2).
    #[test]
    fn a_kept_confinement_is_the_node_s_own_with_the_holder_s_token_and_drops_clean() {
        let root = scratch("kept-a");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        let (holder, start) = this_holder();
        let before = ledger_files(&ledgers);
        assert_eq!(
            crate::winkeep::KeptConfinement::in_ledger_dir(
                &sandbox,
                &ledgers,
                None,
                &holder,
                start + 1
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::NotFound,
            "a holder whose start time is not the pinned one"
        );
        assert_eq!(ledger_files(&ledgers), before, "nothing was made for it");
        let kept = crate::winkeep::KeptConfinement::in_ledger_dir(
            &sandbox, &ledgers, None, &holder, start,
        )
        .unwrap();
        let sid = Sid::from_string(kept.sid()).unwrap();
        assert!(has_explicit_ace_for(&work, sid.0));
        assert_eq!(ledger_files(&ledgers), before + 1);
        let planned = kept.token().planned().to_vec();
        assert_eq!(planned[0], kept.sid());
        assert!(planned.contains(&EVERYONE.to_string()) && planned.contains(&USERS.to_string()));
        drop(kept);
        assert!(!has_explicit_ace_for(&work, sid.0), "taken back");
        assert_eq!(ledger_files(&ledgers), before, "its ledger is gone");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Part A: `set_owner` makes the holder the ledger's owner, so another node's recovery keeps the grants while the holder runs and
    /// takes them back once it ended; `keep` makes a drop take nothing back; `set_owner(None)` puts this process back.
    #[test]
    fn a_kept_confinement_owned_by_its_holder_outlives_the_node_until_the_holder_ends() {
        let root = scratch("kept-owner");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        let (me, start) = this_holder();
        let mut kept =
            crate::winkeep::KeptConfinement::in_ledger_dir(&sandbox, &ledgers, None, &me, start)
                .unwrap();
        let sid = Sid::from_string(kept.sid()).unwrap();
        let ledger = std::fs::read_dir(&ledgers)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut holder = std::process::Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let holder_start = crate::process_start_time(holder.id()).unwrap();
        kept.set_owner(Some((holder.id(), holder_start))).unwrap();
        let first = |path: &Path| {
            std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .to_string()
        };
        assert_eq!(
            first(&ledger),
            format!("#owner\t{}\t{holder_start}", holder.id())
        );
        kept.set_owner(None).unwrap();
        assert_eq!(first(&ledger), owner_line().trim_end());
        kept.set_owner(Some((holder.id(), holder_start))).unwrap();
        kept.keep();
        drop(kept);
        assert!(
            has_explicit_ace_for(&work, sid.0),
            "a kept agent's grants stay"
        );
        assert!(ledger.exists());
        recover_in(&ledgers);
        assert!(
            has_explicit_ace_for(&work, sid.0),
            "kept while the holder runs"
        );
        let _ = holder.kill();
        holder.wait().unwrap();
        recover_in(&ledgers);
        assert!(
            !has_explicit_ace_for(&work, sid.0),
            "taken back once the holder ended"
        );
        assert!(!ledger.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Part A (agent-249's must): `set_owner` replaces the ledger all or nothing. A replace that fails (the ledger read-only, so the
    /// rename over it is refused) leaves the old ledger byte-identical and nothing beside it; one that succeeds leaves an owner-only file
    /// (no entry inherited from the folder).
    #[test]
    fn a_kept_confinement_s_owner_change_never_tears_its_ledger() {
        let root = scratch("kept-torn");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        let (me, start) = this_holder();
        let kept =
            crate::winkeep::KeptConfinement::in_ledger_dir(&sandbox, &ledgers, None, &me, start)
                .unwrap();
        let ledger = std::fs::read_dir(&ledgers)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let before = std::fs::read(&ledger).unwrap();
        let mut permissions = std::fs::metadata(&ledger).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&ledger, permissions.clone()).unwrap();
        assert!(kept.set_owner(Some((4, 1))).is_err());
        assert_eq!(
            std::fs::read(&ledger).unwrap(),
            before,
            "the old ledger, whole"
        );
        assert_eq!(ledger_files(&ledgers), 1, "nothing left beside it");
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&ledger, permissions).unwrap();
        kept.set_owner(Some((4, 1))).unwrap();
        let text = std::fs::read_to_string(&ledger).unwrap();
        let before = String::from_utf8(before).unwrap();
        assert_eq!(
            text.split_once('\n').unwrap().1,
            before.split_once('\n').unwrap().1
        );
        assert!(text.starts_with("#owner\t4\t1\n"));
        let acl = icacls(&[&ledger.to_string_lossy()]);
        assert!(!acl.contains("(I)"), "owner-only, nothing inherited: {acl}");
        assert_eq!(ledger_files(&ledgers), 1);
        drop(kept);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Part A (agent-249's read of the must): the file an owner change was written to, left in the ledger folder by a node that ended
    /// before the rename, is never read as a ledger: recovery removes it when its writer is gone and leaves it while its writer runs, and
    /// a stale ledger beside it is still recovered, its label included (the file beside it is no ledger still using it).
    #[test]
    fn recovery_never_reads_an_owner_change_left_half_way_as_a_ledger() {
        let root = scratch("kept-tmp");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        let c = Confinement::in_ledger_dir(&sandbox, &ledgers, None).unwrap();
        let sid = Sid::from_string(&c.sid_text).unwrap();
        let ledger = c.ledger.clone();
        // A crash of the node: nothing is taken back, and its owner is gone.
        std::mem::forget(c);
        let text = std::fs::read_to_string(&ledger).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        std::fs::write(&ledger, format!("{ENDED_OWNER}\n{rest}")).unwrap();
        // Beside it: a whole owner change by a writer that ended, and a half one by this process (still running).
        let gone = {
            let mut child = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "exit"])
                .spawn()
                .unwrap();
            child.wait().unwrap();
            child.id()
        };
        let name = ledger.file_name().unwrap().to_string_lossy().to_string();
        let stale = ledgers.join(format!("{name}.tmp-{gone}-0"));
        std::fs::write(&stale, format!("{ENDED_OWNER}\n{rest}")).unwrap();
        let live = ledgers.join(format!("{name}.tmp-{}-7", std::process::id()));
        // Whole, and its owner (this process) is alive: it lists the stale ledger's label too.
        std::fs::write(&live, format!("{}{rest}", owner_line())).unwrap();
        assert!(has_explicit_label(&work));
        recover_in(&ledgers);
        assert!(
            !has_explicit_ace_for(&work, sid.0),
            "the stale ledger was still recovered"
        );
        assert!(
            !has_explicit_label(&work),
            "its label too: the file beside it is not a ledger that still uses it"
        );
        assert!(!ledger.exists());
        assert!(!stale.exists(), "a dead writer's file is removed");
        assert!(live.exists(), "a running writer's file is left alone");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Part A: `end` takes the grants back only once the kept job is proven over by its name; while a process is in it, nothing is.
    #[test]
    fn a_kept_confinement_ends_only_when_its_job_is_over() {
        use std::os::windows::io::AsRawHandle;
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;
        let root = scratch("kept-end");
        let ledgers = root.join("ledgers");
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let sandbox = Sandbox::new(vec![], vec![work.clone()]);
        let (me, start) = this_holder();
        let mut kept =
            crate::winkeep::KeptConfinement::in_ledger_dir(&sandbox, &ledgers, None, &me, start)
                .unwrap();
        let sid = Sid::from_string(kept.sid()).unwrap();
        kept.keep();
        let job = crate::winkeep::new_kept_job().unwrap();
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "exit"])
            .creation_flags(CREATE_SUSPENDED)
            .spawn()
            .unwrap();
        // SAFETY: the new job and the suspended process both have live handles.
        assert_ne!(
            unsafe { AssignProcessToJobObject(job.handle.0, child.as_raw_handle()) },
            0
        );
        assert_eq!(
            kept.end(&job.name).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(
            has_explicit_ace_for(&work, sid.0),
            "kept while its job has a process"
        );
        let _ = child.kill();
        child.wait().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match kept.end(&job.name) {
                Ok(()) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => panic!("{e}"),
            }
        }
        assert!(
            has_explicit_ace_for(&work, sid.0),
            "released, taken back when dropped"
        );
        drop(kept);
        assert!(
            !has_explicit_ace_for(&work, sid.0),
            "taken back once its job is over"
        );
        assert_eq!(ledger_files(&ledgers), 0);
        drop(job);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// M2.6 (T79): who may pass for this user's holder.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod holder_trust_tests {
    use super::*;

    fn me() -> TokenFacts {
        TokenFacts {
            user: "S-1-5-21-1-2-3-1001".into(),
            restricted: false,
            integrity: 0x2000,
            app_container: false,
        }
    }

    #[test]
    fn only_an_unrestricted_process_of_this_user_at_this_level_or_above_passes() {
        let mine = me();
        assert!(trusted_as_this_user(&mine, &mine));
        assert!(trusted_as_this_user(
            &TokenFacts {
                integrity: 0x3000,
                ..me()
            },
            &mine
        ));
        for theirs in [
            TokenFacts {
                user: "S-1-5-21-1-2-3-1002".into(),
                ..me()
            },
            // A confined agent: the same user, restricted, Low.
            TokenFacts {
                restricted: true,
                integrity: 0x1000,
                ..me()
            },
            TokenFacts {
                restricted: true,
                ..me()
            },
            TokenFacts {
                integrity: 0x1000,
                ..me()
            },
            TokenFacts {
                app_container: true,
                ..me()
            },
        ] {
            assert!(!trusted_as_this_user(&theirs, &mine), "{theirs:?}");
        }
    }

    /// A real process with a restricted, Low-integrity copy of this process's token (as a confined agent gets) never passes for this
    /// user's holder, though its user is this user; this process does.
    #[test]
    fn a_restricted_low_process_of_this_user_does_not_pass() {
        use windows_sys::Win32::Security::{SECURITY_MAX_SID_SIZE, TOKEN_ADJUST_DEFAULT};
        use windows_sys::Win32::System::Threading::{
            CreateProcessAsUserW, TerminateProcess, CREATE_NO_WINDOW, PROCESS_INFORMATION,
            STARTUPINFOW,
        };
        assert!(process_runs_as_this_user(std::process::id()));
        let mut own: HANDLE = null_mut();
        // SAFETY: this process's pseudo handle and an out pointer.
        assert!(
            unsafe {
                OpenProcessToken(
                    GetCurrentProcess(),
                    TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
                    &mut own,
                )
            } != 0
        );
        let own = Token(own);
        // Everyone as the restricting SID (any restricting SID makes the token restricted).
        let mut everyone = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut everyone_psid: PSID = null_mut();
        // SAFETY: a NUL-terminated SID string and an out pointer (freed with LocalFree below).
        assert!(
            unsafe {
                ConvertStringSidToSidW(
                    wide(std::ffi::OsStr::new("S-1-1-0")).as_ptr(),
                    &mut everyone_psid,
                )
            } != 0
        );
        let _ = &mut everyone;
        let restricting = [SID_AND_ATTRIBUTES {
            Sid: everyone_psid,
            Attributes: 0,
        }];
        let mut restricted: HANDLE = null_mut();
        // SAFETY: a token with TOKEN_DUPLICATE and a one-entry restricting list.
        assert!(
            unsafe {
                CreateRestrictedToken(
                    own.0,
                    DISABLE_MAX_PRIVILEGE,
                    0,
                    null(),
                    0,
                    null(),
                    1,
                    restricting.as_ptr(),
                    &mut restricted,
                )
            } != 0
        );
        let restricted = Token(restricted);
        let mut low_psid: PSID = null_mut();
        // SAFETY: as above.
        assert!(
            unsafe {
                ConvertStringSidToSidW(
                    wide(std::ffi::OsStr::new("S-1-16-4096")).as_ptr(),
                    &mut low_psid,
                )
            } != 0
        );
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: low_psid,
                Attributes: 0x20, // SE_GROUP_INTEGRITY
            },
        };
        // SAFETY: a valid label structure and its size.
        assert!(
            unsafe {
                SetTokenInformation(
                    restricted.0,
                    TokenIntegrityLevel,
                    (&label as *const TOKEN_MANDATORY_LABEL).cast(),
                    std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32,
                )
            } != 0
        );
        // SAFETY: allocated by ConvertStringSidToSidW.
        unsafe {
            LocalFree(everyone_psid as _);
            LocalFree(low_psid as _);
        }
        let mut cmd = wide(std::ffi::OsStr::new("ping.exe -n 30 127.0.0.1"));
        // SAFETY: an all-zero STARTUPINFOW with its size, an out PROCESS_INFORMATION.
        let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a restricted copy of this process's own token (no privilege needed to assign it), a mutable command line.
        assert!(
            unsafe {
                CreateProcessAsUserW(
                    restricted.0,
                    null(),
                    cmd.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    CREATE_NO_WINDOW,
                    null(),
                    null(),
                    &si,
                    &mut pi,
                )
            } != 0,
            "{}",
            io::Error::last_os_error()
        );
        let passes = process_runs_as_this_user(pi.dwProcessId);
        // The same check on a handle already open (the node's `ProcessWatch`, review finding 3a): refused too.
        let passes_on_handle = handle_runs_as_this_user(pi.hProcess);
        // SAFETY: handles from CreateProcessAsUserW, ended and closed once.
        unsafe {
            TerminateProcess(pi.hProcess, 1);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        assert!(
            !passes,
            "a restricted Low process passed for this user's holder"
        );
        assert!(
            !passes_on_handle,
            "a restricted Low process passed on its handle"
        );
        // This process passes on its own handle.
        // SAFETY: the pseudo handle of this process needs no closing.
        assert!(handle_runs_as_this_user(unsafe { GetCurrentProcess() }));
    }
}

/// M2.6: the stop event of a process on Windows (`windows::make_stop_event`) is out of a confined agent's reach. The agent's token is
/// the real one ([`restricted_token`], as confinement makes it), worn by a thread of this test.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod stop_event_tests {
    use super::*;
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TokenImpersonation,
        SECURITY_ATTRIBUTES, TOKEN_IMPERSONATE,
    };
    use windows_sys::Win32::System::Threading::SetThreadToken;

    /// Runs `f` on a new thread that wears `token`.
    pub(super) fn wearing<T: Send + 'static>(
        token: &Token,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let mut imp: HANDLE = null_mut();
        // SAFETY: a token handle with full access (made by CreateRestrictedToken) and an out pointer.
        assert!(
            unsafe {
                DuplicateTokenEx(
                    token.0,
                    TOKEN_IMPERSONATE | TOKEN_QUERY,
                    null(),
                    SecurityImpersonation,
                    TokenImpersonation,
                    &mut imp,
                )
            } != 0
        );
        let imp = Token(imp);
        let raw = imp.0 as usize;
        let out = std::thread::spawn(move || {
            // SAFETY: an impersonation token that outlives this thread (joined below), set on this thread only.
            assert!(unsafe { SetThreadToken(null(), raw as HANDLE) } != 0);
            let out = f();
            // SAFETY: undoes the impersonation of this thread.
            unsafe { RevertToSelf() };
            out
        })
        .join()
        .unwrap();
        drop(imp);
        out
    }

    /// Gives the process `pid` (a child of this test) the DACL `sddl`.
    fn set_process_dacl(pid: u32, sddl: &str) {
        use windows_sys::Win32::Security::Authorization::{SetSecurityInfo, SE_KERNEL_OBJECT};
        use windows_sys::Win32::Security::GetSecurityDescriptorDacl;
        use windows_sys::Win32::System::Threading::PROCESS_ALL_ACCESS;
        let mut sd = null_mut();
        // SAFETY: a valid NUL-terminated string and an out pointer.
        assert!(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide(sddl.as_ref()).as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd,
                    null_mut(),
                )
            } != 0
        );
        let (mut present, mut defaulted, mut dacl) = (0i32, 0i32, null_mut::<ACL>());
        // SAFETY: `sd` is valid until freed below.
        unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) };
        // SAFETY: our own child, opened for everything; `dacl` lives until `sd` is freed.
        let h = unsafe { OpenProcess(PROCESS_ALL_ACCESS, 0, pid) };
        assert!(!h.is_null());
        // SAFETY: a live handle and a DACL valid until `sd` is freed.
        let rc = unsafe {
            SetSecurityInfo(
                h,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                dacl,
                null(),
            )
        };
        // SAFETY: opened above; allocated by the conversion above.
        unsafe {
            CloseHandle(h);
            LocalFree(sd);
        }
        assert_eq!(rc, 0);
    }

    /// T100, t-817 (b): a confined agent's token cannot open a normally started process of the user for ending. The target gets the
    /// DACL such a process has (the user and SYSTEM all, the logon SID `0x121411`), whatever this test's own parent gave it. The
    /// control: the same target with that entry for `Everyone` (in the restricting list) is opened, so the probe tells the two apart.
    #[test]
    fn a_confined_token_cannot_end_a_normally_started_process() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "ping -n 30 127.0.0.1 > nul"])
            .spawn()
            .unwrap();
        let user = current_user_sid_text().unwrap();
        let logon = LogonSid::of_this_process().unwrap().text().unwrap();
        let normal = format!("D:(A;;0x1fffff;;;{user})(A;;0x1fffff;;;SY)(A;;0x121411;;;{logon})");
        set_process_dacl(child.id(), &normal);
        let can = confined_can_end(child.id()).unwrap();
        set_process_dacl(child.id(), &format!("{normal}(A;;0x121411;;;WD)"));
        let control = confined_can_end(child.id()).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(!can, "a confined token may end a normally started process");
        assert!(
            control,
            "the probe could not open a process that grants Everyone"
        );
    }

    #[test]
    fn a_confined_agent_cannot_set_a_stop_event_nor_take_its_name() {
        // Pids that no process has here (pids are multiples of four).
        let pid = 0x7ff0_0001 | (random_numbers().unwrap()[0] & 0xff00);
        let other = pid + 2;
        let event = crate::windows::make_stop_event(pid).unwrap();
        let agent = Sid::from_string(&random_sid_string().unwrap()).unwrap();
        let token = restricted_token(&agent, None).unwrap();
        let (mutex_pid, locked_pid) = (pid + 4, pid + 6);
        let agent_text = sid_text(agent.0).unwrap();
        let (set, opened, made, hostile) = wearing(&token, move || {
            use std::os::windows::io::IntoRawHandle;
            use windows_sys::Win32::System::Threading::{
                CreateMutexW, OpenEventW, EVENT_MODIFY_STATE,
            };
            let name = |p: u32| wide(std::ffi::OsStr::new(&format!(r"Local\agora-stop-{p}")));
            // The call an agent would make itself, without the label check `request_stop` adds.
            // SAFETY: a NUL-terminated name; a handle, if any, is closed right after.
            let opened = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name(pid).as_ptr()) };
            let opened_any = !opened.is_null();
            if opened_any {
                // SAFETY: as above.
                unsafe { CloseHandle(opened) };
            }
            // Two names taken in ways the real process cannot open: a mutex, and an event only the agent may use.
            // SAFETY: default security, a NUL-terminated name; the handle is kept until the test closes it.
            let mutex = unsafe { CreateMutexW(null(), 0, name(mutex_pid).as_ptr()) } as usize;
            let locked_sd =
                crate::windows::descriptor_for_test(&format!("D:P(A;;GA;;;{agent_text})"));
            let attrs = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: locked_sd.ptr(),
                bInheritHandle: 0,
            };
            // SAFETY: valid attributes whose descriptor outlives the call, a NUL-terminated name.
            let locked = unsafe {
                windows_sys::Win32::System::Threading::CreateEventW(
                    &attrs,
                    1,
                    0,
                    name(locked_pid).as_ptr(),
                )
            } as usize;
            (
                crate::windows::request_stop(pid),
                opened_any,
                crate::windows::make_stop_event(other).map(|h| h.into_raw_handle() as usize),
                [mutex, locked],
            )
        });
        assert!(!set, "a confined agent set a stop event");
        assert!(!opened, "a confined agent opened a stop event to set it");
        // t-817 (b): its token holds no logon SID, and the session's `Local\` namespace lets none of the agent's restricting SIDs
        // (its own, `Everyone`, `Users`) make objects in it, so the agent can take no name there: not a mutex, not an event only it may use, not a stop
        // event under another process's name.
        for h in hostile {
            if h != 0 {
                // SAFETY: a handle the agent's thread made, owned here and closed once.
                unsafe { CloseHandle(h as HANDLE) };
            }
        }
        assert!(
            hostile.iter().all(|h| *h == 0),
            "the agent took a name in the session namespace"
        );
        if let Ok(h) = made {
            // SAFETY: the handle the agent's thread made, owned here and closed once.
            unsafe { CloseHandle(h as HANDLE) };
            panic!("the agent made a stop event under another process's name");
        }
        // So each of those processes makes its own event and is asked to stop through it.
        for p in [mutex_pid, locked_pid, other] {
            let own = crate::windows::make_stop_event(p).unwrap();
            {
                use std::os::windows::io::AsRawHandle;
                assert!(!kernel_object_labelled_below_medium(
                    own.as_raw_handle().cast()
                ));
            }
            assert!(crate::windows::request_stop(p));
        }
        // This process (the owner) can, and one of that name already there is refused.
        assert!(crate::windows::request_stop(pid));
        assert_eq!(
            crate::windows::make_stop_event(pid).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        drop(event);
        // Gone with its last handle: a process that gets the pid later makes its own.
        drop(crate::windows::make_stop_event(pid).unwrap());
    }
}

/// ADR-0050 Amendment F (t-10854): the program readers SID and its kept trees, on synthetic trees in scratch folders only, each
/// forgotten before the asserts.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod program_readers_tests {
    use super::stop_event_tests::wearing;
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("agora-pr-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ledgers")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        root
    }

    fn icacls(path: &Path) -> String {
        let out = std::process::Command::new("icacls")
            .arg(path)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A package-like tree: `files` files spread over a few nested folders, the deepest last.
    fn tree(dir: &Path, files: usize) -> PathBuf {
        let mut deep = dir.to_path_buf();
        for i in 0..files {
            if i % 100 == 0 {
                deep = dir.join(format!("d{}", i / 100)).join("lib");
                std::fs::create_dir_all(&deep).unwrap();
            }
            std::fs::write(deep.join(format!("f{i}.js")), b"synthetic").unwrap();
        }
        let last = dir.join("deep").join("a").join("b");
        std::fs::create_dir_all(&last).unwrap();
        let file = last.join("index.js");
        std::fs::write(&file, b"synthetic").unwrap();
        file
    }

    fn sandbox(root: &Path, program: &Path) -> Sandbox {
        Sandbox {
            read: vec![program.to_path_buf()],
            programs: vec![program.to_path_buf()],
            write: vec![root.join("work")],
            program_readers: Some(root.join("data").join("program-readers")),
            ..Default::default()
        }
    }

    fn readers_sid(root: &Path) -> String {
        ProgramReaders::read(&root.join("data").join("program-readers"))
            .unwrap()
            .unwrap()
            .sid_text
    }

    fn restricting_sids(token: &Token) -> Vec<String> {
        use windows_sys::Win32::Security::{TokenRestrictedSids, TOKEN_GROUPS};
        let mut needed = 0u32;
        // SAFETY: the documented size query.
        unsafe { GetTokenInformation(token.0, TokenRestrictedSids, null_mut(), 0, &mut needed) };
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY: `buf` is at least `needed` bytes, pointer-aligned.
        assert!(
            unsafe {
                GetTokenInformation(
                    token.0,
                    TokenRestrictedSids,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 8) as u32,
                    &mut needed,
                )
            } != 0
        );
        // SAFETY: a TOKEN_GROUPS at the start of `buf`, followed by its entries.
        unsafe {
            let groups = &*(buf.as_ptr().cast::<TOKEN_GROUPS>());
            std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize)
                .iter()
                .map(|g| sid_text(g.Sid).unwrap())
                .collect()
        }
    }

    fn default_dacl_names(token: &Token, sid: &str) -> bool {
        use windows_sys::Win32::Security::{TokenDefaultDacl, TOKEN_DEFAULT_DACL};
        let mut needed = 0u32;
        // SAFETY: the documented size query.
        unsafe { GetTokenInformation(token.0, TokenDefaultDacl, null_mut(), 0, &mut needed) };
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY: as above.
        assert!(
            unsafe {
                GetTokenInformation(
                    token.0,
                    TokenDefaultDacl,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 8) as u32,
                    &mut needed,
                )
            } != 0
        );
        let sid = Sid::from_string(sid).unwrap();
        // SAFETY: a TOKEN_DEFAULT_DACL at the start of `buf`.
        let dacl = unsafe { (*(buf.as_ptr().cast::<TOKEN_DEFAULT_DACL>())).DefaultDacl };
        acl_names(dacl, sid.0)
    }

    /// The whole life of a kept tree: the first start grants it to the program readers SID (not to the run's), the token holds that SID
    /// beside the agent's, `Everyone` and `Users`, the run reads the deepest file through it, the end leaves it, a later start and
    /// another agent use it with no new walk, a file added in place inherits it, and forget takes it off.
    #[test]
    fn a_program_tree_is_kept_for_the_program_readers_sid_and_forgotten() {
        let root = scratch("kept");
        let program = root.join("tool");
        let deep = tree(&program, 300);
        let sb = sandbox(&root, &program);
        let ledgers = root.join("ledgers");
        let agent = random_sid_string().unwrap();
        let c = Confinement::in_ledger_dir(&sb, &ledgers, Some(&agent)).unwrap();
        let readers = readers_sid(&root);
        let deep_acl = icacls(&deep);
        let ledger_text: String = std::fs::read_dir(&ledgers)
            .unwrap()
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect();
        let restricting = restricting_sids(&c.token);
        let in_default = default_dacl_names(&c.token, &readers);
        let read_by_run = {
            let deep = deep.clone();
            wearing(&c.token, move || std::fs::read(&deep).is_ok())
        };
        let kept_by_run = c.kept_programs.clone();
        drop(c);
        let after_end = icacls(&deep);
        let added = program.join("d0").join("lib").join("added.js");
        std::fs::write(&added, b"synthetic").unwrap();
        let added_acl = icacls(&added);
        let other = random_sid_string().unwrap();
        let started = std::time::Instant::now();
        let c2 = Confinement::in_ledger_dir(&sb, &ledgers, Some(&other)).unwrap();
        let second_start = started.elapsed();
        let read_by_other = {
            let deep = deep.clone();
            wearing(&c2.token, move || std::fs::read(&deep).is_ok())
        };
        drop(c2);
        let listed = program_reads_kept(&root.join("data").join("program-readers")).unwrap();
        let forgot = forget_in(&root.join("data").join("program-readers")).unwrap();
        let after_forget = icacls(&deep);
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(kept_by_run, vec![program.clone()]);
        assert!(deep_acl.contains(&readers), "{deep_acl}");
        assert!(
            !deep_acl.contains(&agent),
            "the run's own SID is not walked over the tree: {deep_acl}"
        );
        assert!(
            !ledger_text.contains("tool"),
            "a kept tree is in no ledger: {ledger_text}"
        );
        assert_eq!(
            restricting,
            vec![
                agent.clone(),
                readers.clone(),
                "S-1-1-0".into(),
                "S-1-5-32-545".into()
            ]
        );
        assert!(
            !in_default,
            "the default DACL never names the program readers SID"
        );
        assert!(
            read_by_run,
            "the run reads the tree through the program readers SID"
        );
        assert!(
            after_end.contains(&readers),
            "kept after the run's end: {after_end}"
        );
        assert!(
            added_acl.contains(&readers),
            "a file added in place inherits it: {added_acl}"
        );
        assert!(read_by_other, "another agent reads the kept tree");
        assert!(
            second_start < std::time::Duration::from_secs(2),
            "no new walk: {second_start:?}"
        );
        assert_eq!(
            listed,
            vec![crate::KeptProgramRead {
                path: program.clone(),
                complete: true
            }]
        );
        assert_eq!(forgot.forgotten, vec![program.clone()]);
        assert!(!after_forget.contains(&readers), "{after_forget}");
    }

    /// A program tree at, inside or above a folder the run may write is never kept: it is the run's own grant, as before.
    #[test]
    fn a_program_tree_holding_or_inside_a_write_grant_is_the_runs_own() {
        let root = scratch("in-work");
        let inside = root.join("work").join("bin");
        let deep = tree(&inside, 10);
        let mut sb = sandbox(&root, &inside);
        let ledgers = root.join("ledgers");
        let agent = random_sid_string().unwrap();
        let c = Confinement::in_ledger_dir(&sb, &ledgers, Some(&agent)).unwrap();
        let kept_inside = c.kept_programs.clone();
        let acl = icacls(&deep);
        drop(c);
        // Above the write grant: the tree holds the worktree.
        sb.read = vec![root.clone()];
        sb.programs = vec![root.clone()];
        let above = keepable_programs(&sb, &[]);
        let file = root.join("data").join("program-readers");
        let listed = program_reads_kept(&file).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(kept_inside.is_empty());
        assert!(acl.contains(&agent), "granted to the run: {acl}");
        assert!(above.is_empty());
        assert!(listed.is_empty(), "{listed:?}");
    }

    /// A program in a git checkout (a project's `node_modules\.bin`, a tool in the project) is never kept: it is the run's own.
    #[test]
    fn a_program_tree_in_a_git_checkout_is_the_runs_own() {
        let root = scratch("checkout");
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        let tool = project.join("node_modules").join("tool");
        tree(&tool, 5);
        let sb = sandbox(&root, &tool);
        let agent = random_sid_string().unwrap();
        let c = Confinement::in_ledger_dir(&sb, &root.join("ledgers"), Some(&agent)).unwrap();
        let kept = c.kept_programs.clone();
        drop(c);
        // A folder holding a checkout directly below it is not kept either.
        let mut holding = sandbox(&root, &root);
        holding.write = vec![root.join("elsewhere")];
        let keepable = keepable_programs(&holding, &[]);
        let listed = program_reads_kept(&root.join("data").join("program-readers")).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(kept.is_empty());
        assert!(keepable.is_empty());
        assert!(listed.is_empty(), "{listed:?}");
    }

    /// A later run whose folder to write lies in, or holds, a tree another run kept is refused before anything changes: its worktree
    /// would take the tree's entry, or it could change the programs every confined agent runs.
    #[test]
    fn a_write_grant_in_or_above_a_kept_tree_refuses_the_start() {
        let root = scratch("overlap");
        let program = root.join("tool");
        tree(&program, 5);
        let ledgers = root.join("ledgers");
        let file = root.join("data").join("program-readers");
        drop(
            Confinement::in_ledger_dir(
                &sandbox(&root, &program),
                &ledgers,
                Some(&random_sid_string().unwrap()),
            )
            .unwrap(),
        );
        let inside = program.join("d0");
        let refusal = |write: PathBuf| {
            let sb = Sandbox {
                write: vec![write],
                program_readers: Some(file.clone()),
                ..Default::default()
            };
            Confinement::in_ledger_dir(&sb, &ledgers, Some(&random_sid_string().unwrap()))
                .err()
                .and_then(|e| crate::sandbox_refusal(&e))
        };
        let in_tree = refusal(inside.clone());
        let above = refusal(root.clone());
        let elsewhere = refusal(root.join("work"));
        let ledger_files = std::fs::read_dir(&ledgers).unwrap().count();
        forget_in(&file).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(in_tree, Some(SandboxRefusal::ProgramFolderOverlap));
        assert_eq!(above, Some(SandboxRefusal::ProgramFolderOverlap));
        assert_eq!(elsewhere, None);
        assert_eq!(ledger_files, 0, "a refused start leaves no ledger");
    }

    /// A program readers file that cannot be read (a line not understood) refuses every confined start that names it, before anything
    /// changes: it may list a tree the run would write in. The doctor's reading fails the same way.
    #[test]
    fn an_unreadable_program_readers_file_refuses_the_start() {
        let root = scratch("unreadable");
        let file = root.join("data").join("program-readers");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "sid\tS-1-5-21-1-2-3-4\nkept\tnot-an-id\tC:\\x\n").unwrap();
        let sb = Sandbox {
            write: vec![root.join("work")],
            program_readers: Some(file.clone()),
            ..Default::default()
        };
        let refused = Confinement::in_ledger_dir(
            &sb,
            &root.join("ledgers"),
            Some(&random_sid_string().unwrap()),
        )
        .err()
        .and_then(|e| crate::sandbox_refusal(&e));
        let doctor = program_reads_kept(&file);
        let kept_text = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(refused, Some(SandboxRefusal::ProgramFolderOverlap));
        assert!(doctor.is_err());
        assert!(
            kept_text.contains("not-an-id"),
            "never rewritten: {kept_text}"
        );
    }

    /// A tree that holds a running agent's folder to write is never kept: that agent's worktree would take the tree's entry.
    #[test]
    fn a_tree_holding_a_running_agents_write_folder_is_not_kept() {
        let root = scratch("live-write");
        let program = root.join("tool");
        tree(&program, 5);
        let inside = program.join("work-of-a");
        std::fs::create_dir_all(&inside).unwrap();
        let ledgers = root.join("ledgers");
        let a = Confinement::in_ledger_dir(
            &Sandbox {
                write: vec![inside.clone()],
                ..Default::default()
            },
            &ledgers,
            Some(&random_sid_string().unwrap()),
        )
        .unwrap();
        let b = Confinement::in_ledger_dir(
            &sandbox(&root, &program),
            &ledgers,
            Some(&random_sid_string().unwrap()),
        )
        .unwrap();
        let kept = b.kept_programs.clone();
        drop(b);
        drop(a);
        let listed = program_reads_kept(&root.join("data").join("program-readers")).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(kept.is_empty());
        assert!(listed.is_empty(), "{listed:?}");
    }

    /// A tree whose permissions the user may not change (as `Program Files`) is never kept and never journalled: no write at each
    /// start.
    #[test]
    fn a_tree_the_user_may_not_change_is_not_journalled() {
        let root = scratch("unchangeable-root");
        let program = root.join("tool");
        tree(&program, 3);
        let user = format!("*{}", current_user_sid_text().unwrap());
        let _ = std::process::Command::new("icacls")
            .arg(&program)
            .args([
                "/inheritance:r",
                "/grant:r",
                &format!("{user}:(OI)(CI)(RX,D,DC)"),
                "/grant:r",
                "*S-1-5-18:(OI)(CI)F",
                "/grant:r",
                "*S-1-3-4:(OI)(CI)(RX,D,DC)",
            ])
            .output();
        // An administrator's token (CI's runner) may still change the tree's permissions after this: then the tree is not one the
        // user may not change, and this test has nothing to show.
        let changeable = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .access_mode(0x0004_0000) // WRITE_DAC
                .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS)
                .open(&program)
                .is_ok()
        };
        if changeable {
            let _ = std::process::Command::new("cmd")
                .args(["/c", "rmdir", "/s", "/q"])
                .arg(&root)
                .output();
            eprintln!(
                "skipped: this user may still change the tree's permissions (an administrator)"
            );
            return;
        }
        let file = root.join("data").join("program-readers");
        let c = Confinement::in_ledger_dir(
            &sandbox(&root, &program),
            &root.join("ledgers"),
            Some(&random_sid_string().unwrap()),
        )
        .unwrap();
        let kept = c.kept_programs.clone();
        drop(c);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
        assert!(kept.is_empty());
        assert!(!text.contains("tool"), "{text}");
    }

    /// npm's update replaces a package folder by a rename: the folder moved in carries no entry, so the next start grants it again.
    /// Forget then leaves alone a folder now under the recorded name that is not the one granted.
    #[test]
    fn a_tree_replaced_by_rename_is_granted_again_and_forget_leaves_a_stranger_alone() {
        let root = scratch("replaced");
        let program = root.join("tool");
        tree(&program, 20);
        let sb = sandbox(&root, &program);
        let ledgers = root.join("ledgers");
        drop(
            Confinement::in_ledger_dir(&sb, &ledgers, Some(&random_sid_string().unwrap())).unwrap(),
        );
        let readers = readers_sid(&root);
        let staged = root.join("staged");
        let new_deep = tree(&staged, 20);
        std::fs::rename(&program, root.join("tool-old")).unwrap();
        std::fs::rename(&staged, &program).unwrap();
        let moved_in = icacls(&program.join("deep").join("a").join("b").join("index.js"));
        drop(
            Confinement::in_ledger_dir(&sb, &ledgers, Some(&random_sid_string().unwrap())).unwrap(),
        );
        let _ = new_deep;
        let granted_again = icacls(&program.join("deep").join("a").join("b").join("index.js"));
        // Now swap once more and forget: the folder under the name is not the one granted.
        std::fs::rename(&program, root.join("tool-granted")).unwrap();
        std::fs::create_dir_all(&program).unwrap();
        let forgot = forget_in(&root.join("data").join("program-readers")).unwrap();
        // Clean up what forget left (on purpose) on folders it no longer names.
        let sid = Sid::from_string(&readers).unwrap();
        for p in [root.join("tool-old"), root.join("tool-granted")] {
            let _ = change_acl(&p, sid.0, READ_MASK, false);
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            !moved_in.contains(&readers),
            "a folder moved in has no entry: {moved_in}"
        );
        assert!(granted_again.contains(&readers), "{granted_again}");
        assert_eq!(forgot.replaced, vec![program.clone()]);
        assert!(forgot.forgotten.is_empty());
    }

    /// A folder in the tree whose permissions the user may not change: whatever the walk does there, an entry the root took is never
    /// left off the list (agent-249's read), and that folder stays closed (it never takes an entry it was not given). Measured on WHITE:
    /// `SetNamedSecurityInfoW` passes over such a folder and reports success, so the tree is kept and the folder read only through
    /// `Users`, as before.
    #[test]
    fn a_walk_refused_below_the_root_stays_listed() {
        let root = scratch("refused-below");
        let program = root.join("tool");
        tree(&program, 5);
        let locked = program.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("x.js"), b"synthetic").unwrap();
        let user = format!("*{}", current_user_sid_text().unwrap());
        // As `tests::unchangeable`: the owner may read and empty it, not change its permissions (OWNER RIGHTS).
        let _ = std::process::Command::new("icacls")
            .arg(&locked)
            .args([
                "/inheritance:r",
                "/grant:r",
                &format!("{user}:(OI)(CI)(RX,D,DC)"),
                "/grant:r",
                "*S-1-5-18:(OI)(CI)F",
                "/grant:r",
                "*S-1-3-4:(OI)(CI)(RX,D,DC)",
            ])
            .output();
        let file = root.join("data").join("program-readers");
        let c = Confinement::in_ledger_dir(
            &sandbox(&root, &program),
            &root.join("ledgers"),
            Some(&random_sid_string().unwrap()),
        )
        .unwrap();
        let kept = c.kept_programs.clone();
        drop(c);
        let listed = program_reads_kept(&file).unwrap();
        let readers = readers_sid(&root);
        let root_acl = icacls(&program);
        let forgot = forget_in(&file).unwrap();
        let root_after = icacls(&program);
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
        let locked_acl = icacls(&locked);
        if root_acl.contains(&readers) {
            assert!(
                listed.iter().any(|k| k.path == program),
                "an entry on the root is always listed: {listed:?}"
            );
        } else {
            assert!(listed.is_empty(), "{listed:?}");
        }
        assert!(!locked_acl.contains(&readers), "{locked_acl}");
        assert_eq!(kept.is_empty(), !listed.iter().any(|k| k.complete));
        assert!(
            !root_after.contains(&readers) || forgot.failed == vec![program.clone()],
            "{root_after} {forgot:?}"
        );
    }

    /// A grant journalled and not seen through (a crash in the walk) is done again at the next start.
    #[test]
    fn a_pending_tree_is_granted_again() {
        let root = scratch("pending");
        let program = root.join("tool");
        let deep = tree(&program, 10);
        let file = root.join("data").join("program-readers");
        let mut r = ProgramReaders::open(&file).unwrap();
        let (held, id) = open_kept_root(&program).unwrap();
        r.record(&program, id, false).unwrap();
        drop(held);
        let pending = program_reads_kept(&file).unwrap();
        let sb = sandbox(&root, &program);
        let c = Confinement::in_ledger_dir(
            &sb,
            &root.join("ledgers"),
            Some(&random_sid_string().unwrap()),
        )
        .unwrap();
        let kept = c.kept_programs.clone();
        drop(c);
        let acl = icacls(&deep);
        let listed = program_reads_kept(&file).unwrap();
        forget_in(&file).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(!pending[0].complete);
        assert_eq!(kept, vec![program.clone()]);
        assert!(acl.contains(&r.sid_text), "{acl}");
        assert!(listed[0].complete);
    }

    /// No program readers file named, or no program tree: nothing is made and the token is as before.
    #[test]
    fn without_a_file_or_a_tree_nothing_is_kept_and_no_file_is_made() {
        let root = scratch("none");
        let program = root.join("tool");
        tree(&program, 5);
        let mut sb = sandbox(&root, &program);
        sb.programs.clear();
        let agent = random_sid_string().unwrap();
        let c = Confinement::in_ledger_dir(&sb, &root.join("ledgers"), Some(&agent)).unwrap();
        let restricting = restricting_sids(&c.token);
        drop(c);
        let made = root.join("data").join("program-readers").exists();
        let _ = std::fs::remove_dir_all(&root);
        assert!(!made);
        assert_eq!(
            restricting,
            vec![agent, "S-1-1-0".to_string(), "S-1-5-32-545".to_string()]
        );
    }

    /// Measurement for ADR-0050 Amendment F (run by hand: `--ignored --nocapture`, `AGORA_PR_FILES` files, default 20,000): a
    /// confined start and end with one program tree, the first start (the walk) and a later one (none), against a run's own grant.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_kept_program_starts() {
        let files: usize = std::env::var("AGORA_PR_FILES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20_000);
        let root = scratch("measure");
        let program = root.join("tool");
        tree(&program, files);
        let ledgers = root.join("ledgers");
        let mut per_run = sandbox(&root, &program);
        per_run.program_readers = None;
        let timed = |sb: &Sandbox| {
            let t = std::time::Instant::now();
            let c = Confinement::in_ledger_dir(sb, &ledgers, Some(&random_sid_string().unwrap()))
                .unwrap();
            let start = t.elapsed();
            let t = std::time::Instant::now();
            drop(c);
            (start, t.elapsed())
        };
        let own = timed(&per_run);
        let kept = sandbox(&root, &program);
        let first = timed(&kept);
        let later = timed(&kept);
        let t = std::time::Instant::now();
        forget_in(&root.join("data").join("program-readers")).unwrap();
        let forget = t.elapsed();
        let _ = std::fs::remove_dir_all(&root);
        eprintln!(
            "{files} files: run's own grant start {:?} end {:?}; kept, first start {:?} end {:?}; later start {:?} end {:?}; forget {forget:?}",
            own.0, own.1, first.0, first.1, later.0, later.1
        );
    }
}

/// t-11636 slice 4b (agent-249's M3 of the B+C plan): the node's ledger, which records a kept agent's job name, is written by
/// [`crate::write_private`] (an owner-only file): a confined agent's token, whose restricting SIDs never include the user, cannot read
/// it, so the name of its own job never reaches the agent.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod kept_job_name_tests {
    #[test]
    fn a_confined_agent_cannot_read_a_file_the_node_wrote_private() {
        let dir = std::env::temp_dir().join(format!("agora-kept-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ledger.json");
        crate::write_private(&file, b"Local\\agora-keep-0123456789abcdef0123456789abcdef").unwrap();
        // The node itself reads it.
        assert!(std::fs::read(&file).is_ok());
        let path = file.clone();
        let read = super::as_confined(move || std::fs::read(&path).map(|_| ())).unwrap();
        assert_eq!(
            read.map_err(|e| e.kind()),
            Err(std::io::ErrorKind::PermissionDenied),
            "a confined token read the node's private file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The advisor's read of 4b B+C: a kept start's hook grant that fails is answered as the node's own start answers it, so the
    /// caller's fallback (start once more without the hooks file) reads it the same way. A real failure: the hooks folder is missing.
    #[test]
    fn a_kept_start_s_refused_hook_grant_is_the_refusal_the_fallback_reads() {
        let dir = std::env::temp_dir().join(format!("agora-kept-refused-{}", std::process::id()));
        let request = crate::HookSettings {
            root: dir.join("missing"),
            names: vec!["agent-1.json".into()],
            journal: dir.join("journal"),
        };
        let failed = super::grant_hook_settings_kept(
            "S-1-5-21-1-2-3-4",
            &request,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            (1, 1),
            "Local\\agora-keep-0123456789abcdef0123456789abcdef",
        );
        let Err(e) = failed else {
            panic!("a grant under a missing folder was made");
        };
        assert!(
            !crate::hook_grant_refused(&e),
            "bare, as the platform makes it"
        );
        assert!(crate::hook_grant_refused(&crate::hook_grant_refusal(e)));
    }
}

/// t-11636 slice 5: the take-up's ledger reading and its take-back, on ledgers written by hand in a scratch folder. Nothing here changes
/// an ACL: every path a ledger names is one that does not exist (no entry is read or taken back), or a plain scratch folder.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod kept_take_up_tests {
    use super::*;

    const HOLDER: (u32, u64) = (4242, 133_000_000_000_000_001);

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("agora-ktu-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ledgers")).unwrap();
        root
    }

    fn write_ledger_text(dir: &Path, sid: &str, owner: (u32, u64), lines: &[String]) -> PathBuf {
        let path = dir.join(format!("{sid}-0000000100000002.acl"));
        let mut text = format!("{}\n", holder_owner_line(owner));
        for l in lines {
            text.push_str(l);
            text.push('\n');
        }
        std::fs::write(&path, text).unwrap();
        path
    }

    /// A profile writing `work` and reading `tools` (neither made: nothing on disk is read for them).
    fn profile(root: &Path) -> Sandbox {
        Sandbox::new(vec![root.join("tools")], vec![root.join("work")])
    }

    fn window(sid: &str) -> String {
        let (station, desktop) = own_window_names().unwrap();
        window_line(this_session(), &station, &desktop, sid)
    }

    fn plan_lines(root: &Path, sid: &str) -> Vec<String> {
        let work = root.join("work");
        vec![
            format!("{sid}\t{}", ledger_path(&root.join("tools"))),
            format!("{sid}\t{}", ledger_path(&work)),
            format!("{sid}\t{}\t{HERE_MARK}", ledger_path(root)),
            wo_line(&work, "S-1-5-5-0-1"),
            format!("{LABEL_LINE}\t{}", ledger_path(&work)),
            window(sid),
        ]
    }

    #[test]
    fn a_kept_agents_ledger_owned_by_its_holder_and_within_the_plan_checks_out() {
        let root = scratch("fits");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let path = write_ledger_text(&dir, &sid, HOLDER, &plan_lines(&root, &sid));
        assert_eq!(
            kept_ledgers_in(&dir, &sid, HOLDER, &profile(&root)),
            Ok(vec![path])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_ledger_of_the_holder_for_the_sid_is_refused() {
        let root = scratch("none");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        // Another owner's ledger for the same SID (the node's own, or one ended) attests nothing for this holder.
        write_ledger_text(
            &dir,
            &sid,
            (HOLDER.0, HOLDER.1 + 1),
            &plan_lines(&root, &sid),
        );
        // The holder's ledger of another SID neither.
        let other = random_sid_string().unwrap();
        write_ledger_text(&dir, &other, HOLDER, &plan_lines(&root, &other));
        assert_eq!(
            kept_ledgers_in(&dir, &sid, HOLDER, &profile(&root)),
            Err(KeptLedgerRefusal::NoLedger)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_ledger_wider_than_what_the_node_would_make_now_is_refused() {
        let root = scratch("wider");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let elsewhere = root.join("secrets");
        let wider: Vec<(&str, String)> = vec![
            (
                "a grant on a folder the profile neither reads nor writes",
                format!("{sid}\t{}", ledger_path(&elsewhere)),
            ),
            (
                "a label on a folder it only reads",
                format!("{LABEL_LINE}\t{}", ledger_path(&root.join("tools"))),
            ),
            (
                "a self-grant on a folder it only reads",
                wo_line(&root.join("tools"), "S-1-5-5-0-1"),
            ),
            (
                "an entry of one object below no destination",
                format!("{sid}\t{}\t{HERE_MARK}", ledger_path(&elsewhere)),
            ),
            (
                "a socket the profile does not list",
                socket_line(&root.join("s.sock"), &sid),
            ),
            (
                "another SID's grant",
                format!(
                    "{}\t{}",
                    random_sid_string().unwrap(),
                    ledger_path(&root.join("work"))
                ),
            ),
            (
                "an unknown mark",
                format!("#what\t{}", ledger_path(&root.join("work"))),
            ),
            (
                "another desktop",
                format!("{WINDOW_LINE}\t{}\tWinSta0\tOther\t{sid}", this_session()),
            ),
            ("a line with no field", "nonsense".to_string()),
        ];
        for (what, line) in wider {
            let mut lines = plan_lines(&root, &sid);
            lines.push(line);
            write_ledger_text(&dir, &sid, HOLDER, &lines);
            assert_eq!(
                kept_ledgers_in(&dir, &sid, HOLDER, &profile(&root)),
                Err(KeptLedgerRefusal::Wider),
                "{what}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// F517830 round (agent-305's read): a read-here entry whose folder cannot be looked at (here on a drive that is away) is
    /// `Unreadable`, not taken as granting nothing; whether the ledger is wider than the plan is not known. A folder that is gone was
    /// checked by name only, as before.
    #[test]
    fn a_kept_ledger_naming_a_folder_that_cannot_be_looked_at_is_unreadable() {
        let Some(away) = ('D'..='Z')
            .rev()
            .find(|c| !Path::new(&format!("{c}:\\")).exists())
        else {
            eprintln!("skipped: every drive letter is in use");
            return;
        };
        let root = scratch("lets-write-away");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let away_folder = PathBuf::from(format!("{away}:\\agora-away\\npm"));
        let gone_folder = root.join("npm-gone");
        let mut sb = profile(&root);
        sb.read_here = vec![away_folder.clone(), gone_folder.clone()];
        let mut lines = plan_lines(&root, &sid);
        lines.push(format!("{sid}\t{}\t{HERE_MARK}", ledger_path(&gone_folder)));
        write_ledger_text(&dir, &sid, HOLDER, &lines);
        let gone = kept_ledgers_in(&dir, &sid, HOLDER, &sb);
        lines.push(format!("{sid}\t{}\t{HERE_MARK}", ledger_path(&away_folder)));
        write_ledger_text(&dir, &sid, HOLDER, &lines);
        let away_answer = kept_ledgers_in(&dir, &sid, HOLDER, &sb);
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            gone.is_ok(),
            "a gone folder is checked by name only: {gone:?}"
        );
        assert_eq!(away_answer, Err(KeptLedgerRefusal::Unreadable));
    }

    #[test]
    fn a_listed_socket_and_a_read_here_folder_check_out() {
        let root = scratch("sockets");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let socket = root.join("s.sock");
        let here = root.join("npm");
        let mut sb = profile(&root);
        sb.sockets = vec![socket.clone()];
        sb.read_here = vec![here.clone()];
        let mut lines = plan_lines(&root, &sid);
        lines.push(socket_line(&socket, &sid));
        lines.push(socket_label_line(&socket));
        lines.push(format!("{sid}\t{}\t{HERE_MARK}", ledger_path(&here)));
        lines.push(format!(
            "{sid}\t{}\t{HERE_MARK}",
            ledger_path(&here.join("npm.cmd"))
        ));
        write_ledger_text(&dir, &sid, HOLDER, &lines);
        assert!(kept_ledgers_in(&dir, &sid, HOLDER, &sb).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kept_ledger_is_taken_back_only_while_its_holder_owns_it() {
        let root = scratch("takeback");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        // Another owner (a node took it over, or it ended): left whole.
        let theirs = write_ledger_text(&dir, &sid, (1, 2), &plan_lines(&root, &sid));
        assert!(!take_back_kept_ledger(&theirs, HOLDER).unwrap());
        assert!(theirs.exists());
        std::fs::remove_file(&theirs).unwrap();
        // The holder's: every path is gone, so nothing is left on any of them, and the ledger goes.
        let ours = write_ledger_text(&dir, &sid, HOLDER, &plan_lines(&root, &sid));
        assert!(take_back_kept_ledger(&ours, HOLDER).unwrap());
        assert!(!ours.exists());
        // Gone already: nothing to do.
        assert!(!take_back_kept_ledger(&ours, HOLDER).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder on a share that does not answer takes many seconds to look up, and a starting confined agent waits on the ledger lock:
    /// the lock is free during the look, and a ledger that changes hands during it is left alone.
    #[test]
    fn a_kept_ledgers_folders_are_looked_up_before_the_ledger_lock_is_taken() {
        let root = scratch("takeback-look");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let ours = write_ledger_text(&dir, &sid, HOLDER, &plan_lines(&root, &sid));
        let mut looked = false;
        let gone = take_back_kept_ledger_looking(&ours, HOLDER, |text| {
            // Another thread takes the lock and lets it go while the folders are looked up.
            let (tell, told) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                drop(LedgerLock::acquire());
                let _ = tell.send(());
            });
            let free = told.recv_timeout(std::time::Duration::from_secs(5));
            assert!(free.is_ok(), "the ledger lock is held during the look");
            looked = true;
            ledger_places(text)
        });
        assert!(gone.unwrap() && looked);
        assert!(!ours.exists());
        let path = write_ledger_text(&dir, &sid, HOLDER, &plan_lines(&root, &sid));
        let taken = take_back_kept_ledger_looking(&path, HOLDER, |text| {
            let theirs = text.replacen(&holder_owner_line(HOLDER), &holder_owner_line((1, 2)), 1);
            std::fs::write(&path, theirs).unwrap();
            ledger_places(text)
        });
        assert!(!taken.unwrap());
        assert!(path.exists(), "another owner's now: left whole");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_ledgers_a_holder_owns_are_listed_with_their_sids() {
        let root = scratch("owned");
        let dir = root.join("ledgers");
        let (a, b) = (random_sid_string().unwrap(), random_sid_string().unwrap());
        let pa = write_ledger_text(&dir, &a, HOLDER, &[]);
        write_ledger_text(&dir, &b, (HOLDER.0 + 1, HOLDER.1), &[]);
        // The file an owner change is written to is never a ledger.
        std::fs::write(
            dir.join(format!("{a}-0000000100000002.acl.tmp-77")),
            holder_owner_line(HOLDER),
        )
        .unwrap();
        assert_eq!(ledgers_owned_by(&dir, HOLDER), vec![(a, pa)]);
        assert!(ledgers_owned_by(&root.join("missing"), HOLDER).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// agent-249's M1 of 5a: the writer and the checker agree. A real confinement (scratch folders: a write folder, a read folder, a
    /// folder read on itself with a file, the Git file and the hooks root) writes its ledger; handed to the holder as 4b does, the
    /// same profile finds exactly that ledger, and the profile without its write folder finds it wider.
    #[test]
    fn a_ledger_the_confinement_wrote_checks_out_against_the_same_profile() {
        let root = scratch("roundtrip");
        let dir = root.join("ledgers");
        let (work, tools, npm, hooks) = (
            root.join("work"),
            root.join("tools"),
            root.join("npm"),
            root.join("hooks"),
        );
        for d in [&work, &tools, &npm, &hooks] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(npm.join("npm.cmd"), "@echo off").unwrap();
        let git = root.join("gitconfig");
        std::fs::write(&git, "[user]\n").unwrap();
        let mut sb = Sandbox::new(vec![tools.clone()], vec![work.clone()]);
        sb.read_here = vec![npm.clone()];
        sb.git_config = Some(git);
        sb.hook_settings = Some(crate::HookSettings {
            root: hooks.clone(),
            ..Default::default()
        });
        let c = Confinement::in_ledger_dir(&sb, &dir, None).unwrap();
        c.set_owner(Some(HOLDER)).unwrap();
        let same = kept_ledgers_in(&dir, &c.sid_text, HOLDER, &sb);
        let mut narrowed = sb.clone();
        narrowed.write.clear();
        let without_write = kept_ledgers_in(&dir, &c.sid_text, HOLDER, &narrowed);
        let ledger = c.ledger.clone();
        let text = std::fs::read_to_string(&ledger).unwrap();
        // Dropped as the node's own start is: every entry goes back.
        drop(c);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(same, Ok(vec![ledger]), "the ledger as written:\n{text}");
        assert_eq!(without_write, Err(KeptLedgerRefusal::Wider));
    }

    /// The writer's lines a real confinement in a test cannot make (a listed socket and its label, a folder whose name is not valid
    /// Unicode, `?wide:`), written by `write_ledger` itself from a plan built from the same profile.
    #[test]
    fn the_writers_socket_and_wide_lines_check_out() {
        use std::os::windows::ffi::OsStringExt;
        let root = scratch("writer");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let mut name: Vec<u16> = "odd-".encode_utf16().collect();
        name.push(0xD800);
        let odd = root.join(std::ffi::OsString::from_wide(&name));
        let socket = root.join("agent.sock");
        let mut sb = Sandbox::new(vec![], vec![odd.clone()]);
        sb.sockets = vec![socket.clone()];
        let file = dir.join(format!("{sid}-0000000300000004.acl"));
        write_ledger(
            &file,
            &Plan {
                sid: &sid,
                grants: std::slice::from_ref(&odd),
                above: std::slice::from_ref(&root),
                labels: std::slice::from_ref(&odd),
                logon: "S-1-5-5-0-1",
                sockets: &[(socket.clone(), true)],
                window: Some(&window(&sid)),
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let rest = text.split_once('\n').unwrap().1;
        std::fs::write(&file, format!("{}\n{rest}", holder_owner_line(HOLDER))).unwrap();
        assert!(text.contains(WIDE_MARK), "{text}");
        let got = kept_ledgers_in(&dir, &sid, HOLDER, &sb);
        let mut unlisted = sb.clone();
        unlisted.sockets.clear();
        let wider = kept_ledgers_in(&dir, &sid, HOLDER, &unlisted);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(got, Ok(vec![file]), "{text}");
        assert_eq!(wider, Err(KeptLedgerRefusal::Wider));
    }

    /// agent-249's S1 of 5a r2: two names that differ only in units that are not valid Unicode are different folders; ASCII case is not.
    #[test]
    fn below_is_judged_on_the_names_own_units() {
        use std::os::windows::ffi::OsStringExt;
        let name = |last: u16| {
            let mut n: Vec<u16> = "odd-".encode_utf16().collect();
            n.push(last);
            std::ffi::OsString::from_wide(&n)
        };
        let root = PathBuf::from(r"C:\Scratch");
        let (a, b) = (root.join(name(0xD800)), root.join(name(0xD801)));
        assert!(strictly_below(&a.join("x"), &a));
        assert!(!strictly_below(&a.join("x"), &b));
        assert!(!strictly_below(&a, &a));
        assert!(!strictly_below(&root, &a));
        assert!(strictly_below(
            &PathBuf::from(r"C:\SCRATCH\Work"),
            &PathBuf::from(r"c:\scratch")
        ));
    }

    /// agent-249's S3 of 5a: a ledger's file name and a token may spell a SID's prefix differently; both come out in one form.
    #[test]
    fn the_sids_of_owned_ledgers_come_in_one_form() {
        let root = scratch("case");
        let dir = root.join("ledgers");
        let sid = random_sid_string().unwrap();
        let lower = sid.to_lowercase();
        let path = write_ledger_text(&dir, &lower, HOLDER, &[]);
        let listed = ledgers_owned_by(&dir, HOLDER);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(listed, vec![(sid_key(&sid), path)]);
        assert_eq!(sid_key(&lower), sid_key(&sid));
    }

    #[test]
    fn an_agent_sid_has_the_random_shape() {
        assert!(agent_sid_shape(&random_sid_string().unwrap()));
        for not in [
            "S-1-1-0",
            "S-1-5-32-545",
            "S-1-5-21-1-2-3",
            "S-1-5-21-1-2-3-4-5",
            "S-1-5-21-1-2-3-x",
            "S-1-5-21-1-2-3-4294967296",
            "S-1-5-21-1-2--4",
        ] {
            assert!(!agent_sid_shape(not), "{not}");
        }
    }
}
