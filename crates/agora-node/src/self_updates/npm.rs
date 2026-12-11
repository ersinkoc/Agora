//! t-6307: whether a kind's own updater would leave its program unable to start because npm skips the program's install scripts.
//!
//! npm 12 runs no install script of a package that its `allow-scripts` setting does not cover, a global install's too. A program
//! whose install script fetches its real binary (Claude Code's does) then installs without it, and its own `update`, which runs
//! `npm install -g` again, leaves it unable to start (`docs/reviews/2026-12-11-agent-self-update-linux.md`, finding 5). The node
//! refuses such an update at plan time and names the package; nothing about any one tool is written here.
//!
//! Read only at plan time: the program's own `package.json`, `npm --version` and `npm config get`, each probe within its limit, run
//! as the updater would run, without a shell.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The first npm major that skips install scripts by default.
const BLOCKING_MAJOR: u32 = 12;
/// Most of a `package.json` read.
const MAX_PACKAGE_JSON: u64 = 1 << 20;
/// Most of a `.cmd` shim read.
const MAX_SHIM: u64 = 4096;
/// The scripts npm runs when it installs a package.
const INSTALL_SCRIPTS: [&str; 3] = ["preinstall", "install", "postinstall"];

/// The npm package a program belongs to, when that package has an install script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Package {
    pub name: String,
}

/// The package `exe` belongs to, when it was installed by npm and has an install script: the program's real path lies below a
/// `node_modules` folder (npm links a global program into its `bin`), or it is an npm `.cmd` shim naming its package below the
/// `node_modules` folder beside it (Windows makes shims, not links).
pub(super) fn scripted_package(exe: &Path) -> Option<Package> {
    let dir = match std::fs::canonicalize(exe)
        .ok()
        .and_then(|real| below_node_modules(&real))
    {
        Some(dir) => dir,
        None => {
            let shim = exe
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
            if !shim {
                return None;
            }
            let name = shim_package(&read_head(exe, MAX_SHIM)?)?;
            name.split('/')
                .fold(exe.parent()?.join("node_modules"), |d, part| d.join(part))
        }
    };
    let name = name_of(&dir)?;
    let json: serde_json::Value =
        serde_json::from_str(&read_head(&dir.join("package.json"), MAX_PACKAGE_JSON)?).ok()?;
    if json.get("name").and_then(|n| n.as_str()) != Some(name.as_str()) {
        return None;
    }
    let scripts = json.get("scripts")?;
    INSTALL_SCRIPTS
        .iter()
        .any(|s| {
            scripts
                .get(s)
                .and_then(|v| v.as_str())
                .is_some_and(|v| !v.trim().is_empty())
        })
        .then_some(Package { name })
}

/// npm would skip the package's install scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Skips {
    /// npm's `allow-scripts` list as it stands (comma-separated, possibly empty), so the window can give the command that adds the
    /// package and keeps the rest; `None` when an entry is not one a command can carry as it is (a range with spaces, a quote).
    pub allowed: Option<String>,
}

/// Most entries of `allowed` carried back.
const MAX_ALLOWED: usize = 64;

/// Whether npm, as `run` runs it (`npm --version`, then `npm config get`), would skip `package`'s install scripts: npm is 12 or
/// newer, `dangerously-allow-all-scripts` is not `true`, and `allow-scripts` does not name the package itself (a comma list; an entry
/// pinned to a version does not cover the next one). An answer that cannot be read is not a refusal.
pub(super) fn skips_scripts(
    package: &str,
    run: impl Fn(&[&str]) -> Option<String>,
) -> Option<Skips> {
    let major = run(&["--version"]).and_then(|v| {
        v.trim()
            .split('.')
            .next()
            .and_then(|m| m.parse::<u32>().ok())
    });
    if !major.is_some_and(|m| m >= BLOCKING_MAJOR) {
        return None;
    }
    let out = run(&[
        "config",
        "get",
        "allow-scripts",
        "dangerously-allow-all-scripts",
    ])?;
    // Asked for two keys, npm answers one `key=value` line each.
    let value = |key: &str| {
        out.lines().find_map(|l| {
            l.split_once('=')
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim().to_string())
        })
    };
    let (Some(allowed), Some(all)) = (
        value("allow-scripts"),
        value("dangerously-allow-all-scripts"),
    ) else {
        return None;
    };
    let entries: Vec<&str> = allowed
        .split(',')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .collect();
    if all == "true" || entries.contains(&package) {
        return None;
    }
    let carried = entries.len() <= MAX_ALLOWED && entries.iter().all(|e| valid_entry(e));
    Some(Skips {
        allowed: carried.then(|| entries.join(",")),
    })
}

/// An `allow-scripts` entry a command can carry as it is: a package name, or one with `@` and a version of
/// `A-Z a-z 0-9 . _ ~ ^ * + -` (at most 64).
fn valid_entry(entry: &str) -> bool {
    let (name, version) = match entry.get(1..).and_then(|rest| rest.find('@')) {
        Some(at) => (&entry[..=at], Some(&entry[at + 2..])),
        None => (entry, None),
    };
    valid_name(name)
        && version.is_none_or(|v| {
            !v.is_empty()
                && v.len() <= 64
                && v.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'.' | b'_' | b'~' | b'^' | b'*' | b'+' | b'-')
                })
        })
}

/// The package folder of a path below `node_modules`: `node_modules/<name>` or `node_modules/@scope/<name>`, at the first
/// `node_modules` (the installed package itself, not one of its dependencies).
fn below_node_modules(real: &Path) -> Option<PathBuf> {
    let parts: Vec<Component> = real.components().collect();
    let at = parts.iter().position(|c| c.as_os_str() == "node_modules")?;
    let first = parts.get(at + 1)?.as_os_str().to_str()?;
    let take = if first.starts_with('@') {
        at + 3
    } else {
        at + 2
    };
    if parts.len() < take {
        return None;
    }
    Some(parts[..take].iter().collect())
}

/// `node_modules/<name>` or `node_modules/@scope/<name>` → the package's name, when it is one npm could have made.
fn name_of(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_str()?;
    let scope = dir
        .parent()?
        .file_name()?
        .to_str()
        .filter(|s| s.starts_with('@'));
    let full = match scope {
        Some(s) => format!("{s}/{name}"),
        None => name.to_string(),
    };
    valid_name(&full).then_some(full)
}

/// The package an npm `.cmd` shim runs: the words after its first `node_modules\`.
fn shim_package(text: &str) -> Option<String> {
    let at = text
        .find("node_modules\\")
        .or_else(|| text.find("node_modules/"))?;
    let mut parts = text[at + "node_modules/".len()..].split(['\\', '/']);
    let first = parts.next()?;
    let name = if first.starts_with('@') {
        format!("{first}/{}", parts.next()?)
    } else {
        first.to_string()
    };
    valid_name(&name).then_some(name)
}

/// An npm package name: `name` or `@scope/name`, each part 1 to 214 of `A-Z a-z 0-9 . _ ~ -`, not starting with a dot.
fn valid_name(name: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.len() <= 214
            && !p.starts_with('.')
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
    };
    match name.strip_prefix('@') {
        Some(rest) => rest
            .split_once('/')
            .is_some_and(|(scope, n)| part(scope) && part(n)),
        None => part(name),
    }
}

fn read_head(path: &Path, max: u64) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(max)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_below_node_modules_belongs_to_its_package() {
        let p = Path::new("/p/lib/node_modules/@acme/tool/bin/tool.exe");
        assert_eq!(
            below_node_modules(p),
            Some(PathBuf::from("/p/lib/node_modules/@acme/tool"))
        );
        // The installed package, not a dependency below it.
        let p = Path::new("/p/lib/node_modules/tool/node_modules/dep/bin/x");
        assert_eq!(
            below_node_modules(p),
            Some(PathBuf::from("/p/lib/node_modules/tool"))
        );
        assert_eq!(below_node_modules(Path::new("/usr/bin/tool")), None);
        assert_eq!(below_node_modules(Path::new("/p/node_modules/@acme")), None);
    }

    #[test]
    fn an_npm_cmd_shim_names_its_package() {
        let shim = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\n\"%dp0%\\node_modules\\@acme\\tool\\bin\\tool.exe\"   %*\r\n";
        assert_eq!(shim_package(shim).as_deref(), Some("@acme/tool"));
        assert_eq!(
            shim_package("\"%dp0%\\node_modules\\tool\\cli.js\" %*").as_deref(),
            Some("tool")
        );
        // Not a name npm makes: never taken.
        assert_eq!(shim_package("\"%dp0%\\node_modules\\..\\x\\y\""), None);
        assert_eq!(shim_package("\"%dp0%\\node_modules\\a b\\c\""), None);
        assert_eq!(shim_package("@ECHO off\r\nnode cli.js %*"), None);
    }

    fn npm<'a>(
        version: &'a str,
        config: Option<&'a str>,
    ) -> impl Fn(&[&str]) -> Option<String> + 'a {
        move |args: &[&str]| match args {
            ["--version"] => Some(format!("{version}\n")),
            ["config", "get", "allow-scripts", "dangerously-allow-all-scripts"] => {
                config.map(str::to_string)
            }
            _ => None,
        }
    }

    fn skips(allowed: Option<&str>) -> Option<Skips> {
        Some(Skips {
            allowed: allowed.map(str::to_string),
        })
    }

    #[test]
    fn npm_twelve_skips_a_package_its_allow_scripts_does_not_name() {
        let none = "allow-scripts=\ndangerously-allow-all-scripts=false\n";
        assert_eq!(
            skips_scripts("@acme/tool", npm("12.0.2", Some(none))),
            skips(Some(""))
        );
        // Named itself: covered.
        let named = "allow-scripts=canvas, @acme/tool\ndangerously-allow-all-scripts=false\n";
        assert_eq!(
            skips_scripts("@acme/tool", npm("12.2.3", Some(named))),
            None
        );
        // Pinned to the version installed now: the update's next version is not covered. The list comes back as it stands.
        let pinned =
            "allow-scripts=canvas, @acme/tool@1.2.3\ndangerously-allow-all-scripts=false\n";
        assert_eq!(
            skips_scripts("@acme/tool", npm("13.0.0", Some(pinned))),
            skips(Some("canvas,@acme/tool@1.2.3"))
        );
        // A name that only contains it is another package.
        let other = "allow-scripts=@acme/tool-extra\ndangerously-allow-all-scripts=false\n";
        assert_eq!(
            skips_scripts("@acme/tool", npm("12.0.2", Some(other))),
            skips(Some("@acme/tool-extra"))
        );
        let all = "allow-scripts=\ndangerously-allow-all-scripts=true\n";
        assert_eq!(skips_scripts("@acme/tool", npm("12.0.2", Some(all))), None);
        // An entry a command cannot carry as it is: still refused, without the list.
        let range = "allow-scripts=canvas,sharp@1 || 2\ndangerously-allow-all-scripts=false\n";
        assert_eq!(
            skips_scripts("@acme/tool", npm("12.0.2", Some(range))),
            skips(None)
        );
    }

    #[test]
    fn older_npm_or_an_answer_that_cannot_be_read_is_not_a_refusal() {
        let none = "allow-scripts=\ndangerously-allow-all-scripts=false\n";
        assert_eq!(skips_scripts("tool", npm("11.6.2", Some(none))), None);
        assert_eq!(
            skips_scripts("tool", npm("not a version", Some(none))),
            None
        );
        assert_eq!(skips_scripts("tool", npm("12.0.2", None)), None);
        assert_eq!(skips_scripts("tool", npm("12.0.2", Some("\n"))), None);
        assert_eq!(skips_scripts("tool", |_: &[&str]| None), None);
    }

    #[test]
    fn only_entries_a_command_carries_as_they_are_come_back() {
        for ok in [
            "canvas",
            "@acme/tool",
            "canvas@2.1.0",
            "@acme/tool@^1.2.3-beta.1",
            "x@*",
        ] {
            assert!(valid_entry(ok), "{ok}");
        }
        for bad in [
            "",
            "@acme",
            "canvas@",
            "a@1 || 2",
            "a@>1",
            "a@1;b",
            "a@$(x)",
            "a b",
            "@acme/tool@'1'",
        ] {
            assert!(!valid_entry(bad), "{bad}");
        }
    }

    #[test]
    fn only_names_npm_could_make_are_taken() {
        for ok in ["tool", "@acme/tool", "tool.js", "a_b-c~d"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            ".hidden",
            "@acme",
            "@/tool",
            "a b",
            "a;b",
            "a/b",
            "@acme/to/ol",
            "..",
            "tool$(x)",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
