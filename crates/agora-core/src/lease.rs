//! File leases: time-limited exclusive claims on a path (a directory lease covers everything below it).
//! The node enforces them; this is the pure bookkeeping.

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization;

use crate::ids::AgentId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseError {
    /// Another agent holds a lease on this path or a parent/child of it.
    Conflict {
        /// The path of that lease as its holder named it: the asked one, a folder above it or something under it.
        path: String,
        holder: AgentId,
        /// When the conflicting lease ends (ms), so the caller can say how long to wait.
        expires_at_ms: u64,
    },
    /// Path is empty, absolute-escaping, or contains `..`.
    InvalidPath,
    /// A lease must last at least one millisecond.
    ZeroTtl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub path: String,
    pub holder: AgentId,
    pub expires_at_ms: u64,
    folded_path: Option<String>,
}

impl Lease {
    fn comparison_path(&self) -> &str {
        self.folded_path.as_deref().unwrap_or(&self.path)
    }

    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms >= self.expires_at_ms
    }
}

/// All leases of one project.
#[derive(Debug, Default, Clone)]
pub struct LeaseTable {
    leases: Vec<Lease>,
}

fn normalize(path: &str) -> Result<String, LeaseError> {
    if path.contains('\0') {
        return Err(LeaseError::InvalidPath);
    }
    let unified = path.replace('\\', "/");
    let mut rooted = unified.as_str();
    while let Some(rest) = rooted.strip_prefix("./") {
        rooted = rest;
    }
    let bytes = rooted.as_bytes();
    if rooted.starts_with('/') || (bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic()) {
        return Err(LeaseError::InvalidPath);
    }
    let mut parts = Vec::new();
    for part in unified.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(LeaseError::InvalidPath),
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        return Err(LeaseError::InvalidPath);
    }
    Ok(parts.join("/"))
}

/// The spelling stored with a grant. A lease names a path, so glob characters are refused here
/// even though a path checked against an existing lease may contain them.
pub fn normalize_acquire_path(path: &str) -> Result<String, LeaseError> {
    if path.contains(['*', '?']) {
        return Err(LeaseError::InvalidPath);
    }
    normalize(path)
}

/// Whether a path a new lease names has a component Windows reads two ways ([`crate::filename::windows_plain`], the rule the
/// platform layer uses for names too): a trailing dot or space, a `:` stream or an 8.3 short-name shape opens the same file as
/// the plain name (t-581, measured on NTFS), and the folded key cannot make them equal. An agent's new lease call refuses them on
/// every system, as one project is leased from Windows and Unix machines alike; a real name the rule refuses (`notes~2.md`,
/// `12:00.log`, `aux.rs`) is leased through its folder. Only new calls: a table restored from before this rule, a join or a
/// promotion keeps such a lease until it ends.
pub fn names_windows_alias(path: &str) -> bool {
    normalize(path).is_ok_and(|p| p.split('/').any(|c| !crate::filename::windows_plain(c)))
}

/// Comparison key for a lease path with normalized separators and components.
/// Apply NFC before folding case per character so canonical spellings and alternate cased
/// forms such as final sigma compare consistently. `ß` folds to `ss` at the end (t-12296): the
/// capital sharp s `ẞ` is its own uppercase and lowercases to `ß`, while `ß` uppercases to `SS`,
/// and APFS holds `Straße`, `STRASSE` and `STRAẞE` as one file
/// (docs/reviews/2026-12-15-apfs-filename-aliases.md), so all three take one key.
pub fn fold_path(path: &str) -> Cow<'_, str> {
    if path.is_ascii() {
        if path.bytes().any(|b| b.is_ascii_uppercase()) {
            return Cow::Owned(path.to_ascii_lowercase());
        }
        return Cow::Borrowed(path);
    }
    let folded: String = path
        .nfc()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect();
    Cow::Owned(if folded.contains('ß') {
        folded.replace('ß', "ss")
    } else {
        folded
    })
}

/// True when one path equals or is an ancestor of the other, on component boundaries.
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let is_prefix =
        |p: &str, q: &str| q == p || q.strip_prefix(p).is_some_and(|r| r.starts_with('/'));
    is_prefix(a, b) || is_prefix(b, a)
}

impl LeaseTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every lease held, expired or not (for a store that outlives this table).
    pub fn all(&self) -> &[Lease] {
        &self.leases
    }

    /// Acquire or renew. The same holder may re-acquire (renew) its own lease.
    pub fn acquire(
        &mut self,
        path: &str,
        holder: &AgentId,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<Lease, LeaseError> {
        if ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        let path = normalize_acquire_path(path)?;
        let expires_at_ms = now_ms.saturating_add(ttl_ms);
        if expires_at_ms <= now_ms {
            return Err(LeaseError::ZeroTtl);
        }
        let key = fold_path(&path);
        self.expire(now_ms);
        if let Some(other) = self
            .leases
            .iter()
            .filter(|l| &l.holder != holder && paths_overlap(l.comparison_path(), &key))
            .max_by_key(|l| l.expires_at_ms)
        {
            return Err(LeaseError::Conflict {
                path: other.path.clone(),
                holder: other.holder.clone(),
                expires_at_ms: other.expires_at_ms,
            });
        }
        self.leases
            .retain(|l| !(&l.holder == holder && l.comparison_path() == key));
        let folded_path = match key {
            Cow::Borrowed(_) => None,
            Cow::Owned(key) => Some(key),
        };
        let lease = Lease {
            path,
            folded_path,
            holder: holder.clone(),
            expires_at_ms,
        };
        self.leases.push(lease.clone());
        Ok(lease)
    }

    /// Release a lease; returns whether one was held by `holder`.
    pub fn release(&mut self, path: &str, holder: &AgentId) -> bool {
        let Ok(path) = normalize(path) else {
            return false;
        };
        let key = fold_path(&path);
        let before = self.leases.len();
        self.leases
            .retain(|l| !(&l.holder == holder && l.comparison_path() == key));
        self.leases.len() != before
    }

    /// Drop expired leases and return them.
    pub fn expire(&mut self, now_ms: u64) -> Vec<Lease> {
        let (expired, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.leases)
            .into_iter()
            .partition(|l| l.is_expired(now_ms));
        self.leases = live;
        expired
    }

    /// The live lease that blocks `agent` from writing `path`, if any.
    pub fn blocking_lease(&self, path: &str, agent: &AgentId, now_ms: u64) -> Option<&Lease> {
        let path = normalize(path).ok()?;
        let key = fold_path(&path);
        self.leases
            .iter()
            .filter(|l| {
                !l.is_expired(now_ms)
                    && &l.holder != agent
                    && paths_overlap(l.comparison_path(), &key)
            })
            .max_by_key(|l| l.expires_at_ms)
    }

    /// Who may not write `path` right now (a live lease held by someone else).
    pub fn blocked_for(&self, path: &str, agent: &AgentId, now_ms: u64) -> Option<&AgentId> {
        let path = normalize(path).ok()?;
        let key = fold_path(&path);
        self.leases
            .iter()
            .find(|l| {
                !l.is_expired(now_ms)
                    && &l.holder != agent
                    && paths_overlap(l.comparison_path(), &key)
            })
            .map(|l| &l.holder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ag(n: &str) -> AgentId {
        AgentId::new(n)
    }

    #[test]
    fn directory_lease_covers_children_on_component_boundaries() {
        let mut t = LeaseTable::new();
        assert!(t.acquire("src/net", &ag("a"), 0, 100).is_ok());
        assert_eq!(
            t.acquire("src/net/tcp.rs", &ag("b"), 1, 100),
            Err(LeaseError::Conflict {
                path: "src/net".into(),
                holder: ag("a"),
                expires_at_ms: 100
            })
        );
        assert_eq!(
            t.acquire("src", &ag("b"), 1, 100),
            Err(LeaseError::Conflict {
                path: "src/net".into(),
                holder: ag("a"),
                expires_at_ms: 100
            })
        );
        // "src/network" is a different component than "src/net"
        assert!(t.acquire("src/network", &ag("b"), 1, 100).is_ok());
    }

    #[test]
    fn holder_can_renew_and_others_get_it_after_expiry() {
        let mut t = LeaseTable::new();
        assert!(t.acquire("a.rs", &ag("a"), 0, 10).is_ok());
        let renewed = t.acquire("./a.rs", &ag("a"), 5, 10);
        assert_eq!(renewed.map(|l| l.expires_at_ms), Ok(15));
        assert!(t.acquire("a.rs", &ag("b"), 14, 10).is_err());
        assert!(t.acquire("a.rs", &ag("b"), 15, 10).is_ok());
    }

    #[test]
    fn release_and_blocked_for() {
        let mut t = LeaseTable::new();
        assert!(t.acquire("a.rs", &ag("a"), 0, 10).is_ok());
        assert_eq!(t.blocked_for("a.rs", &ag("b"), 1), Some(&ag("a")));
        assert_eq!(t.blocked_for("a.rs", &ag("a"), 1), None);
        assert_eq!(t.blocked_for("a.rs", &ag("b"), 10), None);
        assert!(!t.release("a.rs", &ag("b")));
        assert!(t.release("a.rs", &ag("a")));
        assert_eq!(t.blocked_for("a.rs", &ag("b"), 1), None);
    }

    /// G007 (t-575): a lease names paths, a folder covering what is below it; a glob is refused, since it would be taken literally and
    /// block nothing (`src/*.rs` held while another agent leased `src/a.rs`). `[` stays, as real file names use it (`pages/[id].tsx`).
    #[test]
    fn a_glob_is_refused_and_a_bracket_name_is_a_path() {
        let mut t = LeaseTable::new();
        for glob in ["src/*.rs", "src/a?.rs", "*", "**/x"] {
            assert_eq!(
                t.acquire(glob, &ag("a"), 0, 1000),
                Err(LeaseError::InvalidPath),
                "{glob}"
            );
        }
        assert!(t.acquire("src/a.rs", &ag("b"), 0, 1000).is_ok());
        assert!(t.acquire("pages/[id].tsx", &ag("a"), 0, 1000).is_ok());
        assert!(t.acquire("pages/[id].tsx", &ag("b"), 0, 1000).is_err());
    }

    /// G012 (t-582, a regression of G007): a lease is taken on paths without glob characters, but a path written or checked may hold
    /// them (`*` and `?` are file name characters on Unix): a folder another agent holds still blocks `src/a?.rs` and `src/b*.rs`.
    /// After G007 the check's normalisation refused them too, so such a write found no lease and went through.
    #[test]
    fn a_held_folder_blocks_a_file_whose_name_has_a_glob_character() {
        let mut t = LeaseTable::new();
        assert!(t.acquire("src", &ag("a"), 0, 1000).is_ok());
        for p in ["src/a?.rs", "src/b*.rs", "src/[x].rs"] {
            assert!(t.blocking_lease(p, &ag("b"), 0).is_some(), "{p}");
            assert_eq!(t.blocked_for(p, &ag("b"), 0), Some(&ag("a")), "{p}");
        }
        // Taking such a path as a lease is still refused.
        assert_eq!(
            t.acquire("src/a?.rs", &ag("b"), 0, 1000),
            Err(LeaseError::InvalidPath)
        );
    }

    #[test]
    fn path_spelling_does_not_change_lease_identity() {
        let mut table = LeaseTable::new();
        let owner = ag("owner");
        let other = ag("other");
        assert_eq!(
            table
                .acquire("Src/Σ", &owner, 0, 100)
                .map(|lease| lease.path),
            Ok("Src/Σ".into())
        );
        assert_eq!(table.blocked_for("Src/Σ/a.rs", &other, 1), Some(&owner));
        assert_eq!(table.blocked_for("Src/Σ-other/a.rs", &other, 1), None);

        assert_eq!(
            table.blocked_for("src/ς/a.rs", &other, 1),
            Some(&owner),
            "folder leases compare each component without case distinctions"
        );
        assert_eq!(
            table
                .blocking_lease("SRC/σ/a.rs", &other, 1)
                .map(|l| &l.holder),
            Some(&owner)
        );
        assert!(table.acquire("src/σ", &owner, 2, 100).is_ok());
        assert_eq!(table.all().len(), 1);
        assert!(table.release("SRC/ς", &owner));
        assert!(table.all().is_empty());
    }

    #[test]
    fn lease_path_fold_handles_cased_symbols_in_full_components() {
        for (first, second) in [("µ", "Μ"), ("ſ", "S"), ("ı", "I"), ("ΟΣ", "οσ")] {
            let mut table = LeaseTable::new();
            let owner = ag("owner");
            assert!(table.acquire(first, &owner, 0, 100).is_ok());
            assert_eq!(
                table.blocked_for(second, &ag("other"), 1),
                Some(&owner),
                "{first} / {second}"
            );
        }
    }

    /// t-12214 (agent-249's read), t-12296: the full case fold is what the filesystems the leases protect do. On APFS `Straße`,
    /// `STRASSE` and `STRAẞE` are one file and so are `ﬁ` and `fi` (docs/reviews/2026-12-15-apfs-filename-aliases.md, t-7231), as on
    /// ext4 with casefold. A lease key errs toward merging (a false conflict costs a wait), never toward two agents holding one file.
    #[test]
    fn spellings_one_filesystem_folds_to_one_file_hold_one_lease() {
        for (first, second) in [
            ("straße.rs", "STRASSE.rs"),
            ("STRASSE.rs", "straße.rs"),
            ("straße.rs", "STRAẞE.rs"),
            ("STRAẞE.rs", "STRASSE.rs"),
            ("Docs/STRAẞE/a.rs", "docs/strasse/A.rs"),
            ("\u{fb01}le.rs", "file.rs"),
        ] {
            let mut table = LeaseTable::new();
            assert!(table.acquire(first, &ag("owner"), 0, 100).is_ok());
            assert_eq!(
                table.acquire(second, &ag("other"), 0, 100),
                Err(LeaseError::Conflict {
                    path: first.to_string(),
                    holder: ag("owner"),
                    expires_at_ms: 100,
                }),
                "{first} and {second} are one file"
            );
        }
        // Control: the fold merges spellings of one name, never two names.
        for (first, second) in [
            ("strasse.rs", "strase.rs"),
            ("Straße.rs", "Strase.rs"),
            ("STRAẞE.rs", "STRAẞEN.rs"),
        ] {
            let mut table = LeaseTable::new();
            assert!(table.acquire(first, &ag("owner"), 0, 100).is_ok());
            assert!(
                table.acquire(second, &ag("other"), 0, 100).is_ok(),
                "{first} and {second} are two files"
            );
        }
    }

    #[test]
    fn canonical_spellings_conflict_renew_and_release_as_one_lease() {
        let composed = "Docs/CafÉ/Σ.rs";
        let decomposed = "docs/cafe\u{301}/ς.rs";
        let release = "DOCS/CAFÉ/σ.rs";
        let mut table = LeaseTable::new();
        let owner = ag("owner");
        let other = ag("other");

        assert!(table.acquire(composed, &owner, 0, 100).is_ok());
        for path in [decomposed, "docs/cafe\u{301}"] {
            assert_eq!(
                table.acquire(path, &other, 1, 100),
                Err(LeaseError::Conflict {
                    path: composed.to_string(),
                    holder: owner.clone(),
                    expires_at_ms: 100,
                }),
            );
        }
        assert_eq!(table.blocked_for(decomposed, &other, 1), Some(&owner));
        assert_eq!(
            table
                .acquire(decomposed, &owner, 2, 100)
                .map(|lease| (lease.path, lease.expires_at_ms)),
            Ok((decomposed.into(), 102))
        );
        assert_eq!(table.all().len(), 1);
        // The web board uses these same spellings and comparison key.
        assert_eq!(table.all()[0].comparison_path(), "docs/café/σ.rs");
        assert!(table.release(release, &owner));
        assert!(table.all().is_empty());
    }

    /// t-581, t-702, t-780: Windows opens one file under several spellings (measured on WHITE, NTFS: a trailing dot, a trailing
    /// space, `::$DATA`, and the 8.3 short name where short names are made). The table keeps each as its own key; a new lease call
    /// refuses them with [`names_windows_alias`]. The verbatim `\\?\` form is an absolute path, refused by the table itself.
    #[test]
    fn windows_alias_spellings_are_named_and_plain_names_are_not() {
        for alias in [
            "dir/LongFileName.txt.",
            "dir/LongFileName.txt ",
            "dir/LongFileName.txt. .",
            "dir/LongFileName.txt::$DATA",
            "dir/LONGFI~1.TXT",
            "dir./LongFileName.txt",
            "DIR~1/LongFileName.txt",
            // The same rule's other names, which a lease then names through their folder.
            "src/aux.rs",
            "logs/12:00.log",
            "notes~2.md",
            // Windows also treats the ISO-8859-1 superscript digits as COM/LPT device numbers; the lease check must see them.
            "src/COM\u{00b9}",
            "src/com\u{00b2}.log",
            "src/LPT\u{00b3}",
        ] {
            assert!(names_windows_alias(alias), "{alias}");
        }
        for plain in [
            "dir/LongFileName.txt",
            ".gitignore",
            "a~b/c.rs",
            "v1.2/x",
            "pages/[id].tsx",
            "src/COMms.rs",
            "src/LPTools.rs",
        ] {
            assert!(!names_windows_alias(plain), "{plain}");
        }
        let mut t = LeaseTable::new();
        assert_eq!(
            t.acquire(r"\\?\C:\p\dir\LongFileName.txt", &ag("a"), 0, 100),
            Err(LeaseError::InvalidPath)
        );
    }

    #[test]
    fn rejects_bad_input() {
        let mut t = LeaseTable::new();
        assert_eq!(
            t.acquire("../x", &ag("a"), 0, 1),
            Err(LeaseError::InvalidPath)
        );
        assert_eq!(t.acquire("", &ag("a"), 0, 1), Err(LeaseError::InvalidPath));
        assert_eq!(t.acquire("x", &ag("a"), 0, 0), Err(LeaseError::ZeroTtl));
        // An invalid duration is reported before the path is inspected.
        assert_eq!(t.acquire("", &ag("a"), 0, 0), Err(LeaseError::ZeroTtl));
    }

    #[test]
    fn conflict_reports_latest_expiry_across_multiple_overlapping_leases() {
        let mut t = LeaseTable::new();
        assert!(t.acquire("src/a.rs", &ag("a"), 0, 50).is_ok());
        assert!(t.acquire("src/b.rs", &ag("b"), 0, 120).is_ok());
        assert_eq!(
            t.acquire("src", &ag("c"), 10, 30),
            Err(LeaseError::Conflict {
                path: "src/b.rs".into(),
                holder: ag("b"),
                expires_at_ms: 120,
            })
        );
        assert_eq!(
            t.blocking_lease("src", &ag("c"), 10)
                .map(|l| (&l.holder, l.expires_at_ms)),
            Some((&ag("b"), 120))
        );
    }

    #[test]
    fn u64_max_clock_saturation_and_exact_expiry_boundary() {
        let mut t = LeaseTable::new();
        assert_eq!(
            t.acquire("a.rs", &ag("a"), u64::MAX, 10),
            Err(LeaseError::ZeroTtl)
        );
        assert_eq!(
            t.acquire("a.rs", &ag("a"), u64::MAX - 5, 10)
                .map(|l| l.expires_at_ms),
            Ok(u64::MAX)
        );

        let mut t2 = LeaseTable::new();
        assert!(t2.acquire("e100.rs", &ag("a"), 0, 100).is_ok());
        assert!(t2.acquire("e101.rs", &ag("a"), 0, 101).is_ok());
        let expired = t2.expire(100);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].path, "e100.rs");
        assert_eq!(t2.all().len(), 1);
        assert_eq!(t2.all()[0].path, "e101.rs");
    }

    #[test]
    fn rejects_nul_drive_relative_and_hidden_dotdot_paths() {
        let mut t = LeaseTable::new();
        for bad in [
            "src/a\0b.rs",
            "./C:foo",
            "D:\\bar",
            "src/./../etc/passwd",
            ".",
            "./.",
            "///",
        ] {
            assert_eq!(
                t.acquire(bad, &ag("a"), 0, 100),
                Err(LeaseError::InvalidPath),
                "{bad}"
            );
        }
    }

    #[test]
    fn releasing_one_path_preserves_the_holders_other_lease() {
        let mut table = LeaseTable::new();
        let owner = ag("owner");
        let other = ag("other");
        assert!(table.acquire("src/a", &owner, 0, 10).is_ok());
        assert!(table.acquire("src/b", &owner, 0, 20).is_ok());
        assert_eq!(table.blocking_lease("src", &owner, 1), None);
        assert!(table.release("src/a", &owner));
        assert!(!table.release("src/a", &owner));
        assert_eq!(table.blocked_for("src/a", &other, 1), None);
        assert_eq!(table.blocked_for("src/b", &other, 1), Some(&owner));
        assert_eq!(table.blocked_for("src/b", &other, 20), None);
    }
}
