//! Where release files are found (ADR-0019 Amendment, the release host is a list): one definition for `agora update`, the hub's own check
//! of the release host, `hub releases add` and `hub ssh install`.
//!
//! Which host serves a file never decides whether it is trusted: the manifest, every program and every list are checked against the
//! pinned release key wherever they came from, so a list of hosts needs no signature. A wrong host can only fail to answer, or answer
//! with an older release, which the callers already refuse.
//!
//! The first of these that is set decides (what the owner names is never second-guessed, the default hosts are not added to it):
//! `--release-url` (one host), the environment variable [`ENV`], the file [`FILE`] in the data folder (the first line of it): each
//! of the last two holds one address or several, separated by spaces, tried in that order. Otherwise the default hosts, in order.

use std::path::Path;

use agora_protocol::release::newer_dotted as newer;

/// A local release folder is file-only. Network mirrors may move across hosts, but only
/// a mirror explicitly configured with HTTP can use HTTP. Apply this to discovery and every file.
pub(crate) fn release_curl(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("curl");
    command.args(["--fail", "--silent"]);
    let scheme = url.split_once("://").map_or("", |(scheme, _)| scheme);
    if scheme.eq_ignore_ascii_case("file") {
        command.args(["--proto", "=file", "--no-location"]);
    } else {
        let protocols = if scheme.eq_ignore_ascii_case("http") {
            "=http,https"
        } else {
            "=https"
        };
        command.args([
            "--location",
            "--proto",
            protocols,
            "--proto-redir",
            protocols,
        ]);
    }
    command
}

/// The release address of the repository the program is published from, and the one it was published from before (GitHub forwards the
/// old address to the new one after a transfer, but an installed program must not depend on that alone).
pub(crate) const NEW_BASE: &str = "https://github.com/agorawing/agora/releases/download";
/// See [`NEW_BASE`]. Every program ever released looks only here.
pub(crate) const OLD_BASE: &str = "https://github.com/ersinkoc/Agora/releases/download";
/// The hosts tried when nothing is set, in order.
pub(crate) const DEFAULT_HOSTS: [&str; 2] = [NEW_BASE, OLD_BASE];
/// The environment variable that names the one release host.
pub(crate) const ENV: &str = "AGORA_RELEASE_URL";
/// The file in the data folder that names the one release host (one line).
pub(crate) const FILE: &str = "release-url";

/// Where the hosts came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Flag,
    Env,
    File,
    Default,
}

/// The release hosts to use, in the order to try them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hosts {
    pub bases: Vec<String>,
    pub why: Why,
}

/// `text` as release addresses: one or more, separated by white space, each starting with `http://` or `https://`; anything else
/// (an empty text, a word that is not an address) makes the whole text not one.
fn addresses(text: &str) -> Option<Vec<String>> {
    let all: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    (!all.is_empty()
        && all
            .iter()
            .all(|t| t.starts_with("https://") || t.starts_with("http://")))
    .then_some(all)
}

impl Hosts {
    /// The hosts for `flag` (`--release-url`), `env` (the value of [`ENV`]) and the data folder `dir`. A flag is taken as given (as it
    /// always was); an environment value or a file that is not made of addresses is ignored, so a typo falls back to the defaults.
    pub(crate) fn resolve(flag: Option<&str>, env: Option<&str>, dir: &Path) -> Hosts {
        if let Some(f) = flag {
            return Hosts {
                bases: vec![f.to_string()],
                why: Why::Flag,
            };
        }
        if let Some(bases) = env.and_then(addresses) {
            return Hosts {
                bases,
                why: Why::Env,
            };
        }
        if let Some(bases) = std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| addresses(t.lines().next().unwrap_or("")))
        {
            return Hosts {
                bases,
                why: Why::File,
            };
        }
        Hosts {
            bases: DEFAULT_HOSTS.iter().map(|b| (*b).to_string()).collect(),
            why: Why::Default,
        }
    }

    /// [`resolve`](Self::resolve) with the environment, for the data folder `dir` (a hub's own folder, for a hub).
    pub(crate) fn in_dir(flag: Option<&str>, dir: &Path) -> Hosts {
        let env = std::env::var(ENV).ok();
        Hosts::resolve(flag, env.as_deref(), dir)
    }

    /// [`resolve`](Self::resolve) for this process: the environment and this machine's data folder.
    pub(crate) fn current(flag: Option<&str>) -> Hosts {
        let env = std::env::var(ENV).ok();
        Hosts::resolve(flag, env.as_deref(), &crate::home())
    }

    /// What each host says its newest release is (`latest` is asked of one host; `None` when it cannot say), in the order of the hosts.
    pub(crate) fn answers(&self, latest: impl Fn(&str) -> Option<String>) -> Vec<Option<String>> {
        self.bases.iter().map(|b| latest(b)).collect()
    }

    /// From the `answers` of the hosts that are not `excluded`: the highest version named, and the hosts that name it, in their order
    /// (a tie keeps every one, the earlier first). `None` when no host that is left names one.
    pub(crate) fn named_by(
        answers: &[Option<String>],
        excluded: &[bool],
    ) -> Option<(String, Vec<usize>)> {
        let left = |i: usize| !excluded.get(i).copied().unwrap_or(false);
        let mut best: Option<&String> = None;
        for (i, a) in answers.iter().enumerate() {
            let Some(v) = a else { continue };
            if left(i) && best.is_none_or(|b| newer(v, b)) {
                best = Some(v);
            }
        }
        let version = best?.clone();
        let hosts = (0..answers.len())
            .filter(|i| left(*i) && answers[*i].as_deref() == Some(version.as_str()))
            .collect();
        Some((version, hosts))
    }

    /// The first host: where a file goes that is not looked up (`hub ssh install`, the desktop page).
    pub(crate) fn first(&self) -> &str {
        self.bases.first().map_or(NEW_BASE, String::as_str)
    }
}

/// Whether release `a` is newer than `b` (dotted numbers: 0.3.10 is after 0.3.9).
pub(crate) fn newer_version(a: &str, b: &str) -> bool {
    newer(a, b)
}

/// The doctor's line that says which release host this program asks, and why: `release-host` (detail: the first address; `why`: the
/// word `default`, `flag`, `env` or `file`).
pub(crate) fn doctor(o: &crate::Opts) -> Vec<agora_node::doctor::Check> {
    let h = Hosts::current(o.release_url.as_deref());
    let why = match h.why {
        Why::Flag => "flag",
        Why::Env => "env",
        Why::File => "file",
        Why::Default => "default",
    };
    let mut checks = vec![agora_node::doctor::Check {
        id: "release-host",
        status: agora_node::doctor::Status::Ok,
        detail: h.bases.join(" "),
        args: vec![("why", why.to_string())],
    }];
    // What a release host serves is checked under the release key whatever the address, but a plain `http://` address lets anyone on
    // the way see which release this machine asks for, or keep it from getting one.
    for b in h.bases.iter().filter(|b| b.starts_with("http://")) {
        checks.push(agora_node::doctor::Check {
            id: "release-host-http",
            status: agora_node::doctor::Status::Warn,
            detail: b.clone(),
            args: Vec::new(),
        });
    }
    checks
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn release_transports_follow_the_configured_address() {
        let https = ["--location", "--proto", "=https", "--proto-redir", "=https"];
        let http = [
            "--location",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
        ];
        for (url, expected) in [
            ("https://release.test", https.as_slice()),
            ("http://mirror.test", http.as_slice()),
            ("HTTP://mirror.test", http.as_slice()),
            (
                "file:///tmp/releases",
                &["--proto", "=file", "--no-location"][..],
            ),
            ("other://example.test", https.as_slice()),
        ] {
            let cmd = release_curl(url);
            let args: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
            assert_eq!(
                args,
                [&["--fail", "--silent"][..], expected].concat(),
                "{url}"
            );
        }
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-releasehost-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn nothing_set_means_the_new_address_then_the_old_one() {
        let h = Hosts::resolve(None, None, &dir("none"));
        assert_eq!(h.why, Why::Default);
        assert_eq!(h.bases, [NEW_BASE, OLD_BASE]);
    }

    #[test]
    fn the_flag_beats_the_variable_and_the_variable_beats_the_file() {
        let d = dir("order");
        std::fs::write(d.join(FILE), "https://file.test/r/download\n").unwrap();
        let both = Hosts::resolve(Some("http://flag.test"), Some("https://env.test/r"), &d);
        assert_eq!(
            (both.why, both.bases),
            (Why::Flag, vec!["http://flag.test".to_string()])
        );
        let env = Hosts::resolve(None, Some(" https://env.test/r \n"), &d);
        assert_eq!(
            (env.why, env.bases),
            (Why::Env, vec!["https://env.test/r".to_string()])
        );
        let file = Hosts::resolve(None, None, &d);
        assert_eq!(
            (file.why, file.bases),
            (Why::File, vec!["https://file.test/r/download".to_string()])
        );
    }

    #[test]
    fn a_value_that_is_not_an_address_is_ignored() {
        let d = dir("junk");
        std::fs::write(d.join(FILE), "ftp://x.test\n").unwrap();
        for bad in [
            "",
            "   ",
            "github.com/o/r",
            "https://a b.test",
            "ftp://x.test",
        ] {
            let h = Hosts::resolve(None, Some(bad), &d);
            assert_eq!(h.why, Why::Default, "{bad:?}");
        }
        std::fs::write(d.join(FILE), "https://a.test/x\nhttps://b.test/y\n").unwrap();
        // Only the first line counts.
        assert_eq!(Hosts::resolve(None, None, &d).bases, ["https://a.test/x"]);
        // Several addresses on a line are several hosts, in that order; one word that is not an address spoils the line.
        std::fs::write(d.join(FILE), "https://a.test/x http://b.test/y\n").unwrap();
        assert_eq!(
            Hosts::resolve(None, None, &d).bases,
            ["https://a.test/x", "http://b.test/y"]
        );
        std::fs::write(d.join(FILE), "https://a.test/x b.test/y\n").unwrap();
        assert_eq!(Hosts::resolve(None, None, &d).why, Why::Default);
    }

    #[test]
    fn the_highest_answer_wins_with_every_host_that_names_it() {
        let v = |x: &str| Some(x.to_string());
        let named = |a: &[Option<String>], ex: &[bool]| Hosts::named_by(a, ex);
        assert_eq!(
            named(&[v("0.3.83"), v("0.3.84"), None], &[false; 3]),
            Some(("0.3.84".into(), vec![1]))
        );
        assert_eq!(
            named(&[v("0.3.84"), v("0.3.84"), v("0.3.84")], &[false; 3]),
            Some(("0.3.84".into(), vec![0, 1, 2]))
        );
        // 0.3.10 is newer than 0.3.9, not older.
        assert_eq!(
            named(&[v("0.3.9"), v("0.3.10"), None], &[false; 3]),
            Some(("0.3.10".into(), vec![1]))
        );
        // A host left out (it failed) is not asked again: the next highest is the answer.
        assert_eq!(
            named(&[v("0.3.83"), v("9.9.99"), None], &[false, true, false]),
            Some(("0.3.83".into(), vec![0]))
        );
        assert_eq!(named(&[None, None], &[false; 2]), None);
        assert_eq!(named(&[v("1.0.0")], &[true]), None);
    }

    #[test]
    fn each_host_is_asked_once_in_order() {
        let h = Hosts {
            bases: vec!["a".into(), "b".into()],
            why: Why::Default,
        };
        let asked = std::cell::RefCell::new(Vec::new());
        let got = h.answers(|b| {
            asked.borrow_mut().push(b.to_string());
            (b == "b").then(|| "1.0.0".to_string())
        });
        assert_eq!(got, [None, Some("1.0.0".to_string())]);
        assert_eq!(*asked.borrow(), ["a", "b"]);
        assert_eq!(h.first(), "a");
    }

    #[test]
    fn the_doctor_line_names_the_hosts_and_why() {
        let o = crate::Opts {
            release_url: Some("http://flag.test".into()),
            ..crate::Opts::default()
        };
        let c = doctor(&o);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].id, "release-host");
        assert_eq!(c[0].detail, "http://flag.test");
        assert_eq!(c[0].args, [("why", "flag".to_string())]);
        // A plain http address is a warning of its own; an https one is not.
        assert_eq!(
            (c[1].id, c[1].detail.as_str()),
            ("release-host-http", "http://flag.test")
        );
        let https = crate::Opts {
            release_url: Some("https://flag.test".into()),
            ..crate::Opts::default()
        };
        assert_eq!(doctor(&https).len(), 1);
    }
}
