//! ADR-0019 Amendment A (t-601): the plain facts about a release that the node, the hub and the CLI share: its version's shape, the
//! channel a version belongs to, their order, and the names and limits of its files. Pure: no I/O, no hashing (the manifest's checks are
//! the node's, `agora_node::release`).

use std::cmp::Ordering;

/// The manifest's file name in a release (`<file>.sig` beside it is its signature).
pub const MANIFEST_FILE: &str = "agora-manifest.json";
/// The most of a manifest that is read.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// The largest program an update takes (`update.too_large`).
pub const MAX_PROGRAM_BYTES: u64 = 200 * 1024 * 1024;
/// ADR-0142 Amendment B: the first-party agent list's file name in a release (its payload; `<file>.sig` beside it is its signature).
pub const AGENT_LIST_FILE: &str = "agora-agent-list.json";
/// The namespace the release key signs the first-party agent list under (`ssh-keygen -Y sign -n agora-agent-list`), so a list
/// signature never passes for a manifest's or a file's, nor theirs for it.
pub const AGENT_LIST_NAMESPACE: &str = "agora-agent-list";
/// ADR-0142 Amendment C: the release's second agent list (format 2, which may hold `archive-tree` entries). Its payload; `<file>.sig`
/// beside it is its signature. An older node or hub never fetches it.
pub const AGENT_LIST_2_FILE: &str = "agora-agent-list-2.json";
/// The namespace the release key signs the second agent list under, so neither list's signature passes for the other's.
pub const AGENT_LIST_2_NAMESPACE: &str = "agora-agent-list-2";
/// ADR-0117 Amendment A: the detection-rule list's file name in a release (its payload; `<file>.sig` beside it is its signature).
pub const RULES_LIST_FILE: &str = "agora-detection-rules.json";
/// The namespace the release key signs the detection-rule list under (`ssh-keygen -Y sign -n agora-detection-rules`), so its
/// signature never passes for the agent list's, a manifest's or a file's, nor theirs for it.
pub const RULES_LIST_NAMESPACE: &str = "agora-detection-rules";

/// ADR-0019 Amendment A: the first release published with a signed `agora-manifest.json`. From it on a release without one is refused.
const FIRST_MANIFEST_RELEASE: &str = "0.3.50";

/// Whether the version falls in the signed manifest era, ignoring prerelease and build metadata suffixes.
pub fn requires_manifest(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    core == FIRST_MANIFEST_RELEASE || newer_dotted(core, FIRST_MANIFEST_RELEASE)
}

/// Is `a` a newer dotted version than `b`? Anything that is not numbers counts as not newer (never update on a guess).
pub fn newer_dotted(a: &str, b: &str) -> bool {
    let n = |s: &str| -> Option<Vec<u64>> {
        let mut parts: Vec<u64> = s
            .split('.')
            .map(|p| {
                (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| p.parse::<u64>().ok())
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()?;
        while parts.last() == Some(&0) && parts.len() > 1 {
            parts.pop();
        }
        Some(parts)
    };
    matches!((n(a), n(b)), (Some(a), Some(b)) if a > b)
}

/// A version as a release tag names it: `X.Y.Z` or `X.Y.Z-preview.N`, digits only (at most nine in each part), so it is safe as a
/// folder name and in an address.
pub fn version_shape(v: &str) -> bool {
    let (core, pre) = match v.split_once("-preview.") {
        Some((c, n)) => (c, Some(n)),
        None => (v, None),
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
    core.split('.').count() == 3 && core.split('.').all(digits) && pre.is_none_or(digits)
}

/// The channel a release version belongs to.
pub fn channel_of(version: &str) -> &'static str {
    if version.contains("-preview.") {
        "preview"
    } else {
        "stable"
    }
}

/// The release target this program was built for and its binary's extension (`agora-<target><ext>`), `None` for a platform that
/// ships no binary.
pub fn this_target() -> Option<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some(("x86_64-unknown-linux-gnu", "")),
        ("linux", "aarch64") => Some(("aarch64-unknown-linux-gnu", "")),
        ("macos", "x86_64") => Some(("x86_64-apple-darwin", "")),
        ("macos", "aarch64") => Some(("aarch64-apple-darwin", "")),
        ("windows", "x86_64") => Some(("x86_64-pc-windows-msvc", ".exe")),
        _ => None,
    }
}

/// Whether version `a` is newer than `b` ([`order`]).
pub fn newer(a: &str, b: &str) -> bool {
    order(a, b) == Ordering::Greater
}

/// Older first: by the version's numbers, a preview before the release it leads to, and by its preview number. A package revision
/// after `-` names no other release (a `.deb`'s `0.3.61-1` is `0.3.61`).
pub fn order(a: &str, b: &str) -> Ordering {
    let key = |v: &str| {
        // Build metadata (`+local`, `+build.7`) names no other version: semver ignores it in precedence, and a part like `63+abc`
        // would not read as a number, dropping the part and keying `0.3.63+abc` as `0.3` (older than `0.3.50`).
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = v
            .split_once("-preview.")
            .map_or((v, None), |(c, n)| (c, Some(n)));
        // A package revision (`0.3.61-1`, as dpkg records a `.deb`) follows the release's dotted numbers (or preview number)
        // and names no other release.
        let core = core.split('-').next().unwrap_or(core);
        // Digits only: `u64::from_str` also takes a leading `+` (`1.+2` would read as 1.2).
        let nums: Vec<u64> = core
            .split('.')
            .map(|p| {
                (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| p.parse::<u64>().ok())
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        let pre: u64 = match pre {
            None => u64::MAX,
            Some(n) => {
                let n = n.split('-').next().unwrap_or(n);
                n.bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| n.parse::<u64>().ok())
                    .flatten()
                    .unwrap_or(0)
            }
        };
        (nums, pre)
    };
    key(a).cmp(&key(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_versions_compare_numerically_and_ignore_trailing_zeros() {
        assert!(newer_dotted("1.10", "1.9.9"));
        assert!(!newer_dotted("1.9.9", "1.10"));
        assert!(newer_dotted("1.0.1", "1"));
        for equal in ["1.2", "1.2.0", "1.2.0.0"] {
            assert!(!newer_dotted(equal, "1.2"), "{equal}");
            assert!(!newer_dotted("1.2", equal), "{equal}");
        }
    }

    #[test]
    fn an_invalid_part_on_either_side_prevents_a_dotted_update() {
        // Even a leading '+' parses as u64, but a version part must contain only digits.
        for bad in ["2.+1", "2..1", "2.", "2.x", "2.18446744073709551616"] {
            assert!(!newer_dotted(bad, "1"), "candidate {bad}");
            assert!(!newer_dotted("3", bad), "current {bad}");
        }
    }

    #[test]
    fn manifest_requirement_starts_at_the_first_manifest_release() {
        for version in ["0.3.49", "0.3.49-preview.1", "0.3.49+local", "release"] {
            assert!(!requires_manifest(version), "{version}");
        }
        for version in [
            "0.3.50",
            "0.3.50-preview.1",
            "0.3.50+local",
            "0.3.50-preview.1+local",
            "0.3.51",
            "1.0.0",
            "1.0.0+local",
        ] {
            assert!(requires_manifest(version), "{version}");
        }
    }

    #[test]
    fn a_version_is_a_release_tag_without_its_v() {
        for good in ["0.3.50", "1.0.0", "0.3.51-preview.2", "999999999.0.0"] {
            assert!(version_shape(good), "{good}");
        }
        for bad in [
            "",
            "0.3",
            "0.3.50.1",
            "v0.3.50",
            "0.3.50-rc.1",
            "0.3.50-preview.",
            "0.3.50-preview.x",
            "../0.3.50",
            "0.3.50/x",
            "0.3.+5",
            "1000000000.0.0",
        ] {
            assert!(!version_shape(bad), "{bad}");
        }
        assert_eq!(channel_of("0.3.51-preview.2"), "preview");
        assert_eq!(channel_of("0.3.50"), "stable");
    }

    #[test]
    fn releases_are_ordered_by_version_and_a_preview_before_its_release() {
        let mut v = vec![
            "0.3.50",
            "0.3.9",
            "0.3.50-preview.2",
            "0.3.50-preview.10",
            "0.4.0",
            "0.3.49",
        ];
        v.sort_by(|a, b| order(a, b));
        assert_eq!(
            v,
            [
                "0.3.9",
                "0.3.49",
                "0.3.50-preview.2",
                "0.3.50-preview.10",
                "0.3.50",
                "0.4.0"
            ]
        );
    }

    /// A version's build metadata (`+local`, `+abc`) names no other version: it is left out before the numbers are read, so a
    /// suffixed version orders as its core does. Before, `63+abc` did not read as a number and was dropped, keying `0.3.63+abc` as
    /// `0.3`, older than `0.3.50`.
    #[test]
    fn build_metadata_never_changes_a_versions_order() {
        assert_eq!(order("0.3.63+abc", "0.3.50"), Ordering::Greater);
        assert_eq!(order("1.2.3+build.7", "1.2.3"), Ordering::Equal);
        assert_eq!(order("0.3.50+local", "0.3.50"), Ordering::Equal);
        assert_eq!(order("0.3.50-preview.2+x", "0.3.50"), Ordering::Less);
        assert!(newer("0.3.63+abc", "0.3.50"));
        assert!(!newer("0.3.50+local", "0.3.50"));
    }

    /// t-4396: dpkg records a `.deb` as `X.Y.Z-revision`; the revision is packaging metadata, not an older release.
    #[test]
    fn a_package_revision_names_the_same_release() {
        assert_eq!(order("0.3.61-1", "0.3.61"), Ordering::Equal);
        assert!(!newer("0.3.61", "0.3.61-1"));
        assert!(!newer("0.3.61-1", "0.3.61"));
        assert!(newer("0.3.62", "0.3.61-1"));
    }

    #[test]
    fn malformed_or_packaged_previews_never_promote_a_version() {
        assert_eq!(order("0.3.50-preview.2-1", "0.3.50"), Ordering::Less);
        assert_eq!(
            order("0.3.50-preview.2-1", "0.3.50-preview.2"),
            Ordering::Equal
        );
        assert!(!newer("0.3.50-preview.2-1", "0.3.50-preview.3"));
        assert!(!newer("0.3.50-preview.abc", "0.3.50-preview.9"));
        assert!(!newer("1.a.2", "1.0.9"));
        assert!(!newer("1.+2", "1.0.9"));
    }
}
