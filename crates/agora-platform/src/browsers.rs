//! ADR-0196 D2: which processes of an agent's tree are a real browser, from the program's name and its arguments only.
//!
//! The node asks the system for a process's short name ([`crate::process_name`], which it has for every process of the tree anyway),
//! and only for a process whose name is a browser's reads its arguments ([`arguments`]). The arguments tell three things
//! ([`classify`]): whether it is the browser's root (not a renderer, GPU or other helper it started), whether it draws a window (no
//! `--headless`), and the loopback port of its `--remote-debugging-port`. Nothing else is kept, and nothing of the arguments is logged.
//!
//! A process's environment is never read: in an agent's tree it holds that agent's tokens (the refusal recorded for t-10984).
//! - Linux reads `/proc/<pid>/cmdline`, which is the arguments alone.
//! - macOS's `KERN_PROCARGS2` returns the arguments and then the environment, so the reader takes exactly `argc` strings and stops,
//!   and wipes the rest of its buffer before it lets it go.
//! - Windows asks for the command line alone (`ProcessCommandLineInformation`); not built yet, so it answers `Unsupported`.

use std::io;

/// A browser engine's family, as a window tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BrowserKind {
    /// Chromium, Google Chrome, Microsoft Edge, Playwright's headless shell.
    Chromium,
    Firefox,
    /// WebKit's `MiniBrowser` (Playwright's WebKit).
    Webkit,
}

/// What the arguments of a browser's root process say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRoot {
    pub kind: BrowserKind,
    /// It draws a window: no `--headless`, and not a program that only ever runs headless.
    pub headed: bool,
    /// The port of `--remote-debugging-port=<N>`; 0 when the flag is not there, or asks the system to choose (`=0`, which Puppeteer
    /// does: the port is then the one the process listens on, which the arguments do not say).
    pub devtools_port: u16,
    /// `--remote-debugging-port=0` was given: the browser chose its port, which the node finds among the ports the browser's process
    /// listens on (ADR-0196 D3), and which the arguments do not say.
    pub auto_port: bool,
    /// The value of `--remote-allow-origins=<list>` as given (the last one if repeated); empty when the flag is absent, or when its value
    /// is longer than [`MAX_ALLOW_ORIGINS`] or holds anything but visible ASCII (it is then not sent, never cut). Data only: a browser
    /// refuses a DevTools WebSocket whose `Origin` is not on this list.
    pub allow_origins: String,
}

/// The longest `--remote-allow-origins` value kept.
pub const MAX_ALLOW_ORIGINS: usize = 256;

/// The most arguments and the most bytes of one that [`arguments`] returns: a browser's command line is a few dozen short flags, and
/// a bound keeps a process that sets a huge one from costing the node's round.
pub const MAX_ARGS: usize = 256;
pub const MAX_ARG_BYTES: usize = 4096;

/// Whether the system's short process name (`name`, as [`crate::ProcessInfo::name`] gives it) is a browser's program, and which family.
/// A name is compared whole, ignoring case and a `.exe` ending, so a helper (`Google Chrome Helper (Renderer)`) or another program
/// whose name only starts like one is not matched. Linux cuts a name at 15 bytes and macOS at 31, so a cut form of a longer name is
/// listed too. The wrapper script a distribution puts at `google-chrome` is listed with the program: [`is_root`] keeps the topmost.
pub fn kind_of_name(name: &str) -> Option<BrowserKind> {
    let lower = name.to_ascii_lowercase();
    let n = lower.strip_suffix(".exe").unwrap_or(&lower);
    match n {
        "chrome"
        | "chromium"
        | "chromium-browser"
        | "chromium-browse" // Linux cuts a name at 15 bytes
        | "google-chrome"
        | "google-chrome-stable"
        | "google-chrome-sta" // 15 bytes of it
        | "google chrome"
        | "microsoft edge"
        | "msedge"
        | "microsoft-edge"
        | "microsoft-edge-stable"
        | "microsoft-edge-s" // 15 bytes of it
        | "headless_shell"
        | "chrome-headless-shell"
        | "chrome-headless-" => Some(BrowserKind::Chromium),
        "firefox" | "firefox-bin" | "firefox-esr" => Some(BrowserKind::Firefox),
        "minibrowser" => Some(BrowserKind::Webkit),
        _ => None,
    }
}

/// Whether a browser of this name never draws a window, whatever its arguments say.
fn always_headless(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let n = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        n,
        "headless_shell" | "chrome-headless-shell" | "chrome-headless-"
    )
}

/// Reads one browser process's arguments: `None` when it is a helper the browser started (a Chromium process with `--type=`, a
/// Firefox one with `-contentproc`), otherwise the root's [`BrowserRoot`]. `name` is the short process name and `args` the arguments
/// from [`arguments`] (the program's own path first, as the system gives them).
pub fn classify(name: &str, args: &[String]) -> Option<BrowserRoot> {
    let kind = kind_of_name(name)?;
    let rest = args.iter().skip(1);
    let mut headless = always_headless(name);
    let mut port: u16 = 0;
    let mut auto_port = false;
    let mut allow_origins = String::new();
    let mut want_port = false;
    for a in rest {
        let a = a.as_str();
        match kind {
            BrowserKind::Chromium if a.starts_with("--type=") => return None,
            BrowserKind::Firefox if a == "-contentproc" || a == "--contentproc" => return None,
            _ => {}
        }
        if want_port {
            want_port = false;
            port = parse_port(a);
            auto_port = a == "0";
            continue;
        }
        if a == "--headless"
            || a.starts_with("--headless=")
            || (kind == BrowserKind::Firefox && (a == "-headless" || a == "--headless"))
        {
            headless = true;
        } else if let Some(v) = a.strip_prefix("--remote-debugging-port=") {
            port = parse_port(v);
            auto_port = v == "0";
        } else if a == "--remote-debugging-port" {
            want_port = true;
        } else if kind == BrowserKind::Chromium {
            if let Some(v) = a.strip_prefix("--remote-allow-origins=") {
                allow_origins = visible_origins(v);
            }
        }
    }
    Some(BrowserRoot {
        kind,
        headed: !headless,
        devtools_port: port,
        auto_port,
        allow_origins,
    })
}

/// `v` when it is 1 to [`MAX_ALLOW_ORIGINS`] visible ASCII characters, else empty.
fn visible_origins(v: &str) -> String {
    if v.len() <= MAX_ALLOW_ORIGINS && v.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        v.to_string()
    } else {
        String::new()
    }
}

/// A decimal port 1..=65535; anything else (a name, `0`, a number out of range) is no port.
fn parse_port(v: &str) -> u16 {
    v.parse::<u16>().unwrap_or(0)
}

/// The arguments of process `pid`, from its command line alone, at most [`MAX_ARGS`] of at most [`MAX_ARG_BYTES`] bytes each (a longer
/// one is cut). It never reads the process's environment. `NotFound` when no such process runs or it cannot be read; `Unsupported`
/// where the system's reader is not built.
pub fn arguments(pid: u32) -> io::Result<Vec<String>> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        crate::procinfo::arguments(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Splits what the system gave as NUL-separated arguments: the strings in order, each cut at [`MAX_ARG_BYTES`] (at a character
/// boundary) and at most [`MAX_ARGS`] of them. An empty one is kept (it is an argument).
#[cfg(any(target_os = "linux", test))]
pub(crate) fn split_cmdline(raw: &[u8]) -> Vec<String> {
    let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(|b| *b == 0)
        .take(MAX_ARGS)
        .map(|s| cut(&String::from_utf8_lossy(s)))
        .collect()
}

/// macOS's `KERN_PROCARGS2` buffer: `argc` (a native `i32`), the program's path, NULs, then `argc` NUL-terminated arguments, then the
/// environment. Only the `argc` arguments are read; the bytes after them are never looked at. `None` when the buffer is not that shape.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_procargs2(buf: &[u8]) -> Option<Vec<String>> {
    let argc = usize::try_from(i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?)).ok()?;
    let mut i = 4;
    while *buf.get(i)? != 0 {
        i += 1;
    }
    while buf.get(i) == Some(&0) {
        i += 1;
    }
    let mut out = Vec::new();
    for _ in 0..argc.min(MAX_ARGS) {
        if i >= buf.len() {
            break;
        }
        let end = buf[i..]
            .iter()
            .position(|b| *b == 0)
            .map_or(buf.len(), |p| i + p);
        out.push(cut(&String::from_utf8_lossy(&buf[i..end])));
        i = end + 1;
    }
    Some(out)
}

/// `s` cut to at most [`MAX_ARG_BYTES`] bytes, at a character boundary.
pub(crate) fn cut(s: &str) -> String {
    if s.len() <= MAX_ARG_BYTES {
        return s.to_string();
    }
    let mut end = MAX_ARG_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_browsers_name_is_matched_whole() {
        for n in [
            "chrome",
            "Google Chrome",
            "chrome.exe",
            "msedge.exe",
            "chromium-browse",
            "headless_shell",
            "MiniBrowser",
        ] {
            assert!(kind_of_name(n).is_some(), "{n}");
        }
        assert_eq!(kind_of_name("firefox"), Some(BrowserKind::Firefox));
        assert_eq!(kind_of_name("MiniBrowser"), Some(BrowserKind::Webkit));
        for n in [
            "Google Chrome Helper (Renderer)",
            "chrome_crashpad_handler",
            "chromedriver",
            "node",
            "firefoxy",
            "",
        ] {
            assert_eq!(kind_of_name(n), None, "{n}");
        }
    }

    /// ADR-0196 D3: `--remote-allow-origins` is read as data (the last one wins, a bounded visible-ASCII value or nothing), and a port
    /// the browser chose (`=0`) is marked, not guessed.
    #[test]
    fn the_allowed_origins_and_a_chosen_port_are_read_from_the_arguments() {
        let r = classify(
            "chrome",
            &v(&[
                "chrome",
                "--remote-debugging-port=0",
                "--remote-allow-origins=*",
            ]),
        )
        .unwrap();
        assert_eq!(
            (r.devtools_port, r.auto_port, r.allow_origins.as_str()),
            (0, true, "*")
        );
        let r = classify(
            "chrome",
            &v(&[
                "chrome",
                "--remote-debugging-port",
                "9222",
                "--remote-allow-origins=http://a.test",
                "--remote-allow-origins=https://hub:44100,http://localhost:3000",
            ]),
        )
        .unwrap();
        assert_eq!((r.devtools_port, r.auto_port), (9222, false));
        assert_eq!(r.allow_origins, "https://hub:44100,http://localhost:3000");
        // Absent, too long, a control character, a space or a non-ASCII character: nothing is said, never a cut value.
        let long = format!(
            "--remote-allow-origins={}",
            "a".repeat(MAX_ALLOW_ORIGINS + 1)
        );
        let ok = format!("--remote-allow-origins={}", "a".repeat(MAX_ALLOW_ORIGINS));
        for (arg, want) in [
            ("--headless", ""),
            (long.as_str(), ""),
            (ok.as_str(), &ok["--remote-allow-origins=".len()..]),
            ("--remote-allow-origins=http://a\u{7}b", ""),
            ("--remote-allow-origins=http://a b", ""),
            ("--remote-allow-origins=http://é.test", ""),
            ("--remote-allow-origins=", ""),
        ] {
            let r = classify("chrome", &v(&["chrome", arg])).unwrap();
            assert_eq!(r.allow_origins, want, "{arg}");
        }
        // Only Chromium takes the flag.
        let r = classify("firefox", &v(&["firefox", "--remote-allow-origins=*"])).unwrap();
        assert_eq!(r.allow_origins, "");
    }

    #[test]
    fn a_headed_browser_with_a_devtools_port() {
        let r = classify(
            "chrome",
            &v(&[
                "/usr/bin/chrome",
                "--remote-debugging-port=9222",
                "about:blank",
            ]),
        )
        .unwrap();
        assert_eq!(r.kind, BrowserKind::Chromium);
        assert!(r.headed);
        assert_eq!(r.devtools_port, 9222);
        // The flag may be given with its value as the next argument.
        let r = classify("chrome", &v(&["chrome", "--remote-debugging-port", "9333"])).unwrap();
        assert_eq!(r.devtools_port, 9333);
    }

    #[test]
    fn headless_is_told_by_the_flag_or_by_the_program() {
        for flag in ["--headless", "--headless=new", "--headless=old"] {
            let r = classify("chrome", &v(&["chrome", flag])).unwrap();
            assert!(!r.headed, "{flag}");
        }
        let r = classify("headless_shell", &v(&["/x/headless_shell"])).unwrap();
        assert!(!r.headed);
        let r = classify("firefox", &v(&["firefox", "-headless"])).unwrap();
        assert!(!r.headed);
        assert!(classify("firefox", &v(&["firefox"])).unwrap().headed);
    }

    #[test]
    fn a_helper_process_is_no_root() {
        assert_eq!(
            classify("chrome", &v(&["chrome", "--type=renderer", "--headless"])),
            None
        );
        assert_eq!(
            classify("chrome", &v(&["chrome", "--type=gpu-process"])),
            None
        );
        assert_eq!(
            classify("firefox", &v(&["firefox", "-contentproc", "-childID", "1"])),
            None
        );
    }

    #[test]
    fn a_port_of_zero_or_nonsense_is_no_port() {
        for p in ["0", "", "abc", "70000", "-1"] {
            let r = classify(
                "chrome",
                &v(&["chrome", &format!("--remote-debugging-port={p}")]),
            )
            .unwrap();
            assert_eq!(r.devtools_port, 0, "{p}");
        }
        // The program's own path (the first argument) is never read as a flag.
        let r = classify("chrome", &v(&["--type=x", "chrome"])).unwrap();
        assert!(r.headed);
    }

    #[test]
    fn a_procargs2_buffer_gives_its_arguments_and_never_the_environment() {
        let mut b = 3i32.to_ne_bytes().to_vec();
        b.extend(b"/Applications/Chrome\0\0\0");
        b.extend(b"chrome\0--headless\0--remote-debugging-port=9222\0");
        b.extend(b"TOKEN=secret\0HOME=/x\0");
        let got = parse_procargs2(&b).unwrap();
        assert_eq!(
            got,
            ["chrome", "--headless", "--remote-debugging-port=9222"]
        );
        assert!(!got.iter().any(|a| a.contains("secret")));
        // Fewer strings than `argc` says, a short buffer and a negative `argc` are not read past the end.
        let mut short = 5i32.to_ne_bytes().to_vec();
        short.extend(b"/p\0a\0b");
        assert_eq!(parse_procargs2(&short).unwrap(), ["a", "b"]);
        assert_eq!(parse_procargs2(&[1, 0]), None);
        assert_eq!(parse_procargs2(&(-1i32).to_ne_bytes()), None);
    }

    /// The system's own reader, on a real process: its arguments come back, and the secret in its environment does not.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_live_process_gives_its_arguments_and_not_its_environment() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .env("AGORA_TEST_SECRET", "hunter2-not-for-the-node")
            .spawn()
            .expect("sleep starts");
        // Right after `spawn` the child may still be the fork of this test binary, whose arguments are not `sleep`'s: read again until
        // it has executed (a full parallel run on a busy machine read the harness's own arguments).
        let mut got = arguments(child.id());
        for _ in 0..200 {
            if got
                .as_ref()
                .is_ok_and(|a| a.last().map(String::as_str) == Some("30"))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            got = arguments(child.id());
        }
        let _ = child.kill();
        let _ = child.wait();
        let got = got.expect("the arguments of a live process of ours");
        assert_eq!(got.last().map(String::as_str), Some("30"), "{got:?}");
        assert!(got.iter().all(|a| !a.contains("hunter2")), "{got:?}");
        assert!(got.len() <= 2, "{got:?}");
    }

    /// The Windows reader (t-11594), on a real process: its arguments come back as a C program reads them, the secret in its environment
    /// does not, and a long line is bounded.
    #[cfg(windows)]
    #[test]
    fn a_live_windows_process_gives_its_arguments_and_not_its_environment() {
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .env("AGORA_TEST_SECRET", "hunter2-not-for-the-node")
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("ping starts");
        let got = arguments(child.id());
        let _ = child.kill();
        let _ = child.wait();
        let got = got.expect("the arguments of a live process of ours");
        assert_eq!(&got[got.len() - 3..], ["-n", "30", "127.0.0.1"], "{got:?}");
        assert!(got.iter().all(|a| !a.contains("hunter2")), "{got:?}");
        assert_eq!(got.len(), 4, "{got:?}");
        // A quoted argument with a space is one argument, as a browser's own parser reads it.
        let mut child = std::process::Command::new("cmd")
            .raw_arg("/c ping -n 30 127.0.0.1 >nul & rem")
            .arg("--user-data-dir=C:\\a b")
            .arg("--remote-debugging-port=9222")
            .arg("y".repeat(MAX_ARG_BYTES + 50))
            .args(std::iter::repeat_n("x", MAX_ARGS + 40))
            .spawn()
            .expect("cmd starts");
        let got = arguments(child.id());
        let _ = child.kill();
        let _ = child.wait();
        let got = got.expect("the arguments of a live process of ours");
        assert!(
            got.contains(&"--user-data-dir=C:\\a b".to_string()),
            "{got:?}"
        );
        assert!(got.contains(&"--remote-debugging-port=9222".to_string()));
        assert_eq!(got.len(), MAX_ARGS, "at most MAX_ARGS");
        assert!(got.iter().all(|a| a.len() <= MAX_ARG_BYTES));
        assert!(
            got.contains(&"y".repeat(MAX_ARG_BYTES)),
            "a long argument is cut at MAX_ARG_BYTES"
        );
        // A process that is gone.
        assert_eq!(
            arguments(u32::MAX - 3).map_err(|e| e.kind()).err(),
            Some(std::io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn a_command_line_is_split_and_bounded() {
        assert_eq!(
            split_cmdline(b"chrome\0--headless\0\0x\0"),
            ["chrome", "--headless", "", "x"]
        );
        assert!(split_cmdline(b"").is_empty());
        let long = vec![b'a'; MAX_ARG_BYTES + 50];
        let mut raw = long.clone();
        raw.push(0);
        assert_eq!(split_cmdline(&raw)[0].len(), MAX_ARG_BYTES);
        let many = b"a\0".repeat(MAX_ARGS + 40);
        assert_eq!(split_cmdline(&many).len(), MAX_ARGS);
        // A multi-byte character is not cut in the middle.
        let s = "é".repeat(MAX_ARG_BYTES);
        assert!(cut(&s).len() <= MAX_ARG_BYTES && cut(&s).is_char_boundary(cut(&s).len()));
    }
}
