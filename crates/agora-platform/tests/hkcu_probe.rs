//! ADR-0050 Amendment E, step (1) of its measurement (t-10808): may the person give one confined run's SID read on the `HKCU` keys down
//! to PowerShell 7's policy key, without elevation, and does PowerShell 7 then start confined and run a command to the end? Ignored: it
//! changes the running user's registry (an entry for a fresh SID on four keys, put back at the end), so it runs only on a disposable
//! Windows CI runner (`.github/workflows/hkcu-probe.yml`), never on a person's machine. It prints `PROBE` lines for the reader and fails
//! only when the keys' permissions do not come back as they were.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{new_agent_identity, sandbox_supported, spawn, PtyConfig, Sandbox};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    CreateRestrictedToken, ImpersonateLoggedOnUser, RevertToSelf, DACL_SECURITY_INFORMATION,
    DISABLE_MAX_PRIVILEGE, PSECURITY_DESCRIPTOR, SID_AND_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_QUERY,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegGetKeySecurity, RegOpenKeyExW, RegSetKeySecurity, HKEY, HKEY_USERS,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The standard access rights of a key's own descriptor (winnt.h).
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;

/// The keys PowerShell 7 opens on its way to `HKCU\Software\Policies\Microsoft\PowerShellCore` (the 2026-12-14 measurement): the
/// hive's root and the three below it, as far as they exist.
const PATH: [&str; 4] = [
    "",
    "Software",
    "Software\\Policies",
    "Software\\Policies\\Microsoft",
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The running user's SID, as text (`whoami /user`).
fn user_sid() -> String {
    let out = std::process::Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim()
        .rsplit(',')
        .next()
        .unwrap()
        .trim_matches('"')
        .to_string()
}

/// `HKEY_USERS\<user>\<sub>`: the running user's hive by name, so an impersonating thread opens the same keys.
fn key_name(user: &str, sub: &str) -> String {
    if sub.is_empty() {
        user.to_string()
    } else {
        format!("{user}\\{sub}")
    }
}

fn open(name: &str, access: u32) -> Result<HKEY, u32> {
    let mut key: HKEY = null_mut();
    // SAFETY: a NUL-terminated name and an out handle; closed by the caller.
    let rc = unsafe { RegOpenKeyExW(HKEY_USERS, wide(name).as_ptr(), 0, access, &mut key) };
    if rc == ERROR_SUCCESS {
        Ok(key)
    } else {
        Err(rc)
    }
}

fn sddl(name: &str) -> Option<String> {
    let key = open(name, READ_CONTROL).ok()?;
    let mut len = 0u32;
    // SAFETY: a size query, then a buffer of that size.
    unsafe { RegGetKeySecurity(key, DACL_SECURITY_INFORMATION, null_mut(), &mut len) };
    let mut buf = vec![0u8; len as usize];
    // SAFETY: as above.
    let rc = unsafe {
        RegGetKeySecurity(
            key,
            DACL_SECURITY_INFORMATION,
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    // SAFETY: opened above.
    unsafe { RegCloseKey(key) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let mut text: *mut u16 = null_mut();
    // SAFETY: a self-relative descriptor just read; the string is freed below.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            buf.as_ptr() as PSECURITY_DESCRIPTOR,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: a NUL-terminated string from the call above.
    let s = unsafe {
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n))
    };
    // SAFETY: allocated by the call above.
    unsafe { LocalFree(text.cast()) };
    Some(s)
}

/// Writes `text` (a DACL in SDDL) to the key.
fn set_sddl(name: &str, text: &str) -> Result<(), u32> {
    let key = open(name, WRITE_DAC)?;
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a NUL-terminated SDDL string; the descriptor is freed below.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(text).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    };
    let rc = if ok == 0 {
        87
    } else {
        // SAFETY: a valid descriptor and an open key with WRITE_DAC.
        unsafe { RegSetKeySecurity(key, DACL_SECURITY_INFORMATION, sd) }
    };
    // SAFETY: freed and closed once.
    unsafe {
        if !sd.is_null() {
            LocalFree(sd.cast());
        }
        RegCloseKey(key)
    };
    if rc == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(rc)
    }
}

/// This process's token with the Administrators group made deny-only and every privilege dropped: what the same user holds without
/// elevation (a CI runner's user is an administrator).
fn standard_user_token() -> HANDLE {
    let mut token: HANDLE = null_mut();
    // SAFETY: this process's own token; closed by the caller.
    assert_ne!(
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_ASSIGN_PRIMARY,
                &mut token,
            )
        },
        0
    );
    let mut admins = null_mut();
    // SAFETY: a constant SID string; freed below.
    assert_ne!(
        unsafe { ConvertStringSidToSidW(wide("S-1-5-32-544").as_ptr(), &mut admins) },
        0
    );
    let disable = [SID_AND_ATTRIBUTES {
        Sid: admins,
        Attributes: 0,
    }];
    let mut restricted: HANDLE = null_mut();
    // SAFETY: a live token, one SID to disable and an out handle.
    let ok = unsafe {
        CreateRestrictedToken(
            token,
            DISABLE_MAX_PRIVILEGE,
            1,
            disable.as_ptr(),
            0,
            null(),
            0,
            null(),
            &mut restricted,
        )
    };
    // SAFETY: both freed once.
    unsafe {
        LocalFree(admins);
        CloseHandle(token);
    }
    assert_ne!(ok, 0);
    restricted
}

/// Whether a standard user (see [`standard_user_token`]) may change the key's permissions.
fn standard_user_may_change(token: HANDLE, name: &str) -> Result<(), u32> {
    // SAFETY: a live token, on this thread only, reverted below.
    assert_ne!(unsafe { ImpersonateLoggedOnUser(token) }, 0);
    let opened = open(name, WRITE_DAC | READ_CONTROL);
    // SAFETY: undoes the impersonation above.
    unsafe { RevertToSelf() };
    opened.map(|key| {
        // SAFETY: opened above.
        unsafe { RegCloseKey(key) };
    })
}

fn pwsh() -> Option<PathBuf> {
    let p = PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe");
    p.is_file().then_some(p)
}

/// PowerShell 7 started confined as `identity`, asked to print a line and run a child: its whole output.
fn confined_pwsh(pwsh: &Path, work: &Path, identity: &str) -> String {
    let mut cfg = PtyConfig::new(vec![
        pwsh.display().to_string(),
        "-NoLogo".into(),
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-Command".into(),
        "Write-Output PWSH-RAN; & cmd.exe /d /c echo CHILD-RAN".into(),
    ]);
    cfg.cwd = Some(work.to_path_buf());
    cfg.identity = Some(identity.to_string());
    cfg.sandbox = Some(Sandbox {
        write: vec![work.to_path_buf()],
        ..Default::default()
    });
    let pty = match spawn(&cfg) {
        Ok(p) => p,
        Err(e) => return format!("START-REFUSED {e}"),
    };
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(pty);
    String::from_utf8_lossy(&out).into_owned()
}

fn ran(out: &str) -> bool {
    out.contains("PWSH-RAN") && out.contains("CHILD-RAN")
}

#[test]
#[ignore = "changes the running user's registry: a disposable Windows CI runner only (hkcu-probe.yml)"]
fn a_confined_run_may_be_given_powershells_hkcu_path() {
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    assert!(sandbox_supported());
    let user = user_sid();
    println!("PROBE user {user}");
    let keys: Vec<String> = PATH
        .iter()
        .map(|s| key_name(&user, s))
        .filter(|k| sddl(k).is_some())
        .collect();
    let before: Vec<String> = keys.iter().map(|k| sddl(k).unwrap()).collect();
    for (k, s) in keys.iter().zip(&before) {
        println!("PROBE dacl {k} {s}");
    }

    // (1) Could the person add an entry here without elevation?
    let token = standard_user_token();
    let mut all_changeable = true;
    for k in &keys {
        let may = standard_user_may_change(token, k);
        all_changeable &= may.is_ok();
        println!(
            "PROBE (1) standard user may change {k}: {}",
            may.map_or_else(|e| format!("no (error {e})"), |()| "yes".into())
        );
    }
    // SAFETY: made above, closed once.
    unsafe { CloseHandle(token) };

    let work = std::env::temp_dir().join(format!("agora-hkcu-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let Some(pwsh) = pwsh() else {
        println!("PROBE no PowerShell 7 at the standard path; steps 2-4 not run");
        return;
    };
    let run_sid = new_agent_identity().unwrap();
    let other_sid = new_agent_identity().unwrap();

    // Control: without the entries the confined PowerShell does not run (the 2026-12-14 measurement).
    let control = confined_pwsh(&pwsh, &work, &run_sid);
    println!(
        "PROBE control (no entries) ran={} output: {}",
        ran(&control),
        control.replace(['\r', '\n'], " ")
    );

    // (2) The run's own entries, read only, on each key of the path; then PowerShell 7 under the production token.
    let mut changed = Vec::new();
    for (k, s) in keys.iter().zip(&before) {
        let with = format!("{s}(A;;KR;;;{run_sid})");
        match set_sddl(k, &with) {
            Ok(()) => changed.push(k.clone()),
            Err(e) => println!("PROBE could not add the entry to {k} (error {e})"),
        }
    }
    let given = confined_pwsh(&pwsh, &work, &run_sid);
    println!(
        "PROBE (2) with entries ran={} output: {}",
        ran(&given),
        given.replace(['\r', '\n'], " ")
    );
    // (4) Another confined run (another SID) gets nothing from them.
    let other = confined_pwsh(&pwsh, &work, &other_sid);
    println!(
        "PROBE (4) another run ran={} output: {}",
        ran(&other),
        other.replace(['\r', '\n'], " ")
    );

    // Put every key back as it was, and check it.
    for (k, s) in keys.iter().zip(&before) {
        if changed.contains(k) {
            set_sddl(k, s).unwrap();
        }
    }
    let after: Vec<String> = keys.iter().map(|k| sddl(k).unwrap()).collect();
    let _ = std::fs::remove_dir_all(&work);
    println!(
        "PROBE RESULT (1) standard user may add the entries: {all_changeable}; (2) PowerShell 7 runs with them: {}; control ran: {}; \
         (4) another run ran: {}",
        ran(&given),
        ran(&control),
        ran(&other)
    );
    assert_eq!(after, before, "the keys' permissions are back as they were");
}
