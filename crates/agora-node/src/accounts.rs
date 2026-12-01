//! ADR-0134, the node-local step: agent accounts the owner makes on this machine, each with a configuration folder of its own.
//!
//! An account is an opaque id, the agent kind it is for and a label the owner chose. Its folder (`<data>/accounts/<id>/home`) is what
//! the kind's `[accounts] config_dir_env` points the agent at, so its login and settings stay there and nowhere else. The owner picks
//! the account a kind launches with on the node itself (`agora node account use`); with none picked, a launch keeps the agent's
//! ordinary configuration, as before. A picked account is used or the launch is refused, never replaced by another account or by the
//! ordinary configuration ([`crate::supervisor::SupervisorError::AccountUnavailable`]).
//!
//! Everything lives in files only the owner can read: `<data>/accounts/index` (one line per account, `account <id> <kind> <label>`, and
//! one per choice, `use <kind> <id>`) and the folders. Nothing here reaches the hub: no id, label, path, login or provider identifier.

use std::io;
use std::path::{Path, PathBuf};

/// Most accounts a node keeps.
pub const MAX_ACCOUNTS: usize = 64;
/// Longest label.
pub const MAX_LABEL: usize = 64;

/// One account as the index lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub kind: String,
    pub label: String,
}

/// Why an account action was refused. Each maps to a stable word for the CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    /// The kind name or the label is not acceptable (empty, too long, a control character, a space in the kind).
    Invalid,
    /// No account with that id (or not for that kind).
    NotFound,
    /// [`MAX_ACCOUNTS`] already.
    TooMany,
    /// The account is the one its kind launches with: pick another (or none) first.
    InUse,
    /// The index or a folder could not be read or written.
    Io(io::ErrorKind),
}

impl From<io::Error> for AccountError {
    fn from(e: io::Error) -> Self {
        Self::Io(e.kind())
    }
}

/// The accounts of one node's data folder.
#[derive(Debug, Clone)]
pub struct AccountStore {
    dir: PathBuf,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Index {
    accounts: Vec<Account>,
    /// (kind, id)
    chosen: Vec<(String, String)>,
}

fn kind_ok(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 64
        && kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn label_ok(label: &str) -> bool {
    !label.trim().is_empty()
        && label.chars().count() <= MAX_LABEL
        && !label.chars().any(char::is_control)
}

/// Whether `id` is an account id as this node makes them (`acct-` and 16 lowercase hex digits).
pub fn is_account_id(id: &str) -> bool {
    id_ok(id)
}

fn id_ok(id: &str) -> bool {
    id.len() == 21
        && id.starts_with("acct-")
        && id[5..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Index {
    fn parse(text: &str) -> Self {
        let mut ix = Index::default();
        for line in text.lines() {
            let mut parts = line.splitn(4, ' ');
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some("account"), Some(id), Some(kind), Some(label))
                    if id_ok(id) && kind_ok(kind) && label_ok(label) =>
                {
                    ix.accounts.push(Account {
                        id: id.into(),
                        kind: kind.into(),
                        label: label.into(),
                    });
                }
                (Some("use"), Some(kind), Some(id), None) if kind_ok(kind) && id_ok(id) => {
                    ix.chosen.push((kind.into(), id.into()));
                }
                // A line not understood is dropped, never guessed at; a choice naming no account is no choice.
                _ => {}
            }
        }
        let ids: Vec<String> = ix.accounts.iter().map(|a| a.id.clone()).collect();
        ix.chosen.retain(|(_, id)| ids.contains(id));
        ix
    }

    fn render(&self) -> String {
        let mut out = String::new();
        for a in &self.accounts {
            out.push_str(&format!("account {} {} {}\n", a.id, a.kind, a.label));
        }
        for (kind, id) in &self.chosen {
            out.push_str(&format!("use {kind} {id}\n"));
        }
        out
    }
}

impl AccountStore {
    /// The accounts kept under `data` (the node's data folder).
    pub fn in_data(data: &Path) -> Self {
        Self {
            dir: data.join("accounts"),
        }
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index")
    }

    fn read(&self) -> Result<Index, AccountError> {
        match std::fs::read_to_string(self.index_path()) {
            Ok(t) => Ok(Index::parse(&t)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, ix: &Index) -> Result<(), AccountError> {
        agora_platform::ensure_private_dir(&self.dir)?;
        agora_platform::write_private(&self.index_path(), ix.render().as_bytes())?;
        Ok(())
    }

    /// ADR-0134 decision 5: one line of the node's own record of account actions, `<ms> <action> <id> kind=<kind> <outcome>`, in
    /// `<data>/accounts/audit.log` (owner-only, best effort: a full disk does not stop the action). Only checked words reach it: an
    /// id, a kind name and fixed words, never a label, a path or anything a login printed.
    pub fn audit(&self, action: &str, id: &str, kind: &str, outcome: &str) {
        use std::io::Write;
        let word = |w: &str| {
            w.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        if !(word(action) && word(id) && word(kind) && word(outcome))
            || agora_platform::ensure_private_dir(&self.dir).is_err()
        {
            return;
        }
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        if let Ok(mut f) = agora_platform::open_append_owner_created(&self.dir.join("audit.log")) {
            let _ = writeln!(f, "{ms} {action} {id} kind={kind} {outcome}");
        }
    }

    /// The configuration folder of account `id` (it may not exist: [`Self::ready_root`] checks).
    pub fn root(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("home")
    }

    /// Every account, in the order they were made.
    pub fn list(&self) -> Result<Vec<Account>, AccountError> {
        Ok(self.read()?.accounts)
    }

    /// Makes an account for `kind` labelled `label`, with its own empty folder (owner-only).
    pub fn add(&self, kind: &str, label: &str) -> Result<Account, AccountError> {
        if !kind_ok(kind) || !label_ok(label) {
            return Err(AccountError::Invalid);
        }
        let mut ix = self.read()?;
        if ix.accounts.len() >= MAX_ACCOUNTS {
            return Err(AccountError::TooMany);
        }
        let mut raw = [0u8; 8];
        getrandom::getrandom(&mut raw).map_err(|_| AccountError::Io(io::ErrorKind::Other))?;
        let id = format!(
            "acct-{}",
            raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        agora_platform::ensure_private_dir(&self.dir)?;
        agora_platform::ensure_private_dir(&self.dir.join(&id))?;
        agora_platform::ensure_private_dir(&self.root(&id))?;
        let account = Account {
            id,
            kind: kind.into(),
            label: label.trim().into(),
        };
        ix.accounts.push(account.clone());
        self.write(&ix)?;
        self.audit("add", &account.id, kind, "done");
        Ok(account)
    }

    /// Picks the account agents of `kind` launch with (`None`: their ordinary configuration again).
    pub fn choose(&self, kind: &str, id: Option<&str>) -> Result<(), AccountError> {
        if !kind_ok(kind) {
            return Err(AccountError::Invalid);
        }
        let mut ix = self.read()?;
        if let Some(id) = id {
            if !ix.accounts.iter().any(|a| a.id == id && a.kind == kind) {
                return Err(AccountError::NotFound);
            }
        }
        ix.chosen.retain(|(k, _)| k != kind);
        if let Some(id) = id {
            ix.chosen.push((kind.into(), id.into()));
        }
        self.write(&ix)?;
        self.audit("use", id.unwrap_or("default"), kind, "done");
        Ok(())
    }

    /// The account agents of `kind` launch with, if the owner picked one.
    pub fn chosen(&self, kind: &str) -> Result<Option<Account>, AccountError> {
        let ix = self.read()?;
        let Some((_, id)) = ix.chosen.iter().find(|(k, _)| k == kind) else {
            return Ok(None);
        };
        Ok(ix.accounts.into_iter().find(|a| &a.id == id))
    }

    /// The folder of `id` when it is a real folder (not a link, not missing): the only form a launch uses.
    pub fn ready_root(&self, id: &str) -> Option<PathBuf> {
        let root = self.root(id);
        let meta = std::fs::symlink_metadata(&root).ok()?;
        (meta.is_dir() && !meta.file_type().is_symlink()).then_some(root)
    }

    /// Removes account `id` and its folder. Refused while it is the one its kind launches with: running agents may use it, and a
    /// launch must never find it gone and fall back.
    pub fn remove(&self, id: &str) -> Result<Account, AccountError> {
        let mut ix = self.read()?;
        let Some(at) = ix.accounts.iter().position(|a| a.id == id) else {
            return Err(AccountError::NotFound);
        };
        if ix.chosen.iter().any(|(_, c)| c == id) {
            self.audit("remove", id, &ix.accounts[at].kind, "refused");
            return Err(AccountError::InUse);
        }
        let account = ix.accounts.remove(at);
        self.write(&ix)?;
        self.audit("remove", &account.id, &account.kind, "done");
        // The id is checked (`id_ok` on every listed one), so this is exactly the account's own folder.
        match std::fs::remove_dir_all(self.dir.join(&account.id)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(account)
    }
}

/// What a kind's `status` command says about an account ([`status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// It exited with 0.
    Ready,
    /// It exited with another status.
    NeedsLogin,
    /// It did not end within the limit, or could not start.
    Unknown,
    /// The kind declares no `status` command or no `config_dir_env`.
    Unavailable,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NeedsLogin => "needs_login",
            Self::Unknown => "unknown",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Runs `argv` with `env_name` set to `root`, no input, its output discarded (it may name the provider's account), for at most
/// `limit`, and says what its exit status means. The rest of the environment is the node's, without the kind's credential names
/// (`scrub`), so a key in the owner's shell cannot make an empty account look signed in.
pub fn status(
    argv: &[String],
    env_name: &str,
    root: &Path,
    scrub: &[String],
    limit: std::time::Duration,
) -> Status {
    let Some((program, args)) = argv.split_first() else {
        return Status::Unavailable;
    };
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .env(env_name, root)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for n in scrub {
        cmd.env_remove(n);
    }
    let Ok(mut child) = cmd.spawn() else {
        return Status::Unknown;
    };
    let end = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Status::Ready,
            Ok(Some(_)) => return Status::NeedsLogin,
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Status::Unknown;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-accounts-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn accounts_are_made_listed_chosen_and_removed_with_their_own_folders() {
        let d = tmp("cycle");
        let s = AccountStore::in_data(&d);
        assert_eq!(s.list().unwrap(), vec![]);
        assert_eq!(s.chosen("fake").unwrap(), None);
        let work = s.add("fake", "Work plan").unwrap();
        let home = s.add("fake", "Home").unwrap();
        assert_ne!(work.id, home.id);
        assert!(id_ok(&work.id), "{}", work.id);
        // Separate folders, each a real folder, owner-only.
        let (rw, rh) = (
            s.ready_root(&work.id).unwrap(),
            s.ready_root(&home.id).unwrap(),
        );
        assert_ne!(rw, rh);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&d.join("accounts"), &rw, &d.join("accounts").join(&work.id)] {
                assert_eq!(
                    std::fs::metadata(p).unwrap().permissions().mode() & 0o777,
                    0o700,
                    "{}",
                    p.display()
                );
            }
            assert_eq!(
                std::fs::metadata(d.join("accounts/index"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert_eq!(s.list().unwrap(), vec![work.clone(), home.clone()]);
        // Only an account of that kind can be chosen for it.
        assert_eq!(
            s.choose("other", Some(&work.id)),
            Err(AccountError::NotFound)
        );
        s.choose("fake", Some(&work.id)).unwrap();
        assert_eq!(s.chosen("fake").unwrap(), Some(work.clone()));
        // The chosen one cannot go; another can, with its folder.
        assert_eq!(s.remove(&work.id), Err(AccountError::InUse));
        assert_eq!(s.remove(&home.id).unwrap(), home);
        assert!(!rh.exists() && !d.join("accounts").join(&home.id).exists());
        s.choose("fake", None).unwrap();
        assert_eq!(s.chosen("fake").unwrap(), None);
        s.remove(&work.id).unwrap();
        assert_eq!(s.list().unwrap(), vec![]);
        // Every action is in the node's record, with ids and kinds only (no label).
        let log = std::fs::read_to_string(d.join("accounts/audit.log")).unwrap();
        let actions: Vec<String> = log
            .lines()
            .map(|l| l.split(' ').skip(1).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(actions[0], format!("add {} kind=fake done", work.id));
        assert!(actions.contains(&format!("remove {} kind=fake refused", work.id)));
        assert!(actions.contains(&"use default kind=fake done".to_string()));
        assert!(!log.contains("Work plan"));
        assert_eq!(s.remove(&work.id), Err(AccountError::NotFound));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_names_labels_and_index_lines_are_refused_or_dropped() {
        let d = tmp("bad");
        let s = AccountStore::in_data(&d);
        for (kind, label) in [
            ("", "x"),
            ("a b", "x"),
            ("k", ""),
            ("k", "  "),
            ("k", "a\nb"),
        ] {
            assert_eq!(
                s.add(kind, label),
                Err(AccountError::Invalid),
                "{kind:?} {label:?}"
            );
        }
        let long: String = "x".repeat(MAX_LABEL + 1);
        assert_eq!(s.add("k", &long), Err(AccountError::Invalid));
        // An index edited by hand: a path in an id, a choice of an account that does not exist; both dropped.
        std::fs::create_dir_all(d.join("accounts")).unwrap();
        std::fs::write(
            d.join("accounts/index"),
            "account ../../etc k Evil\naccount acct-0011223344556677 k Fine\nuse k acct-ffffffffffffffff\nnonsense\n",
        )
        .unwrap();
        let ids: Vec<String> = s.list().unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["acct-0011223344556677"]);
        assert_eq!(s.chosen("k").unwrap(), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_link_in_place_of_the_folder_is_not_ready() {
        let d = tmp("link");
        let s = AccountStore::in_data(&d);
        let a = s.add("k", "A").unwrap();
        assert!(s.ready_root(&a.id).is_some());
        std::fs::remove_dir_all(s.root(&a.id)).unwrap();
        assert!(s.ready_root(&a.id).is_none(), "missing");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&d, s.root(&a.id)).unwrap();
            assert!(s.ready_root(&a.id).is_none(), "a link");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[cfg(unix)]
    fn status_reads_the_exit_status_within_its_limit_and_without_credentials() {
        let d = tmp("status");
        let sh = |script: &str| vec!["sh".to_string(), "-c".to_string(), script.to_string()];
        let t = std::time::Duration::from_secs(5);
        let scrub = vec!["FAKE_TOKEN".to_string()];
        assert_eq!(
            status(&sh("test -n \"$FAKE_HOME\""), "FAKE_HOME", &d, &scrub, t),
            Status::Ready
        );
        assert_eq!(
            status(&sh("exit 1"), "FAKE_HOME", &d, &scrub, t),
            Status::NeedsLogin
        );
        // A token in the node's own environment does not reach it.
        std::env::set_var("FAKE_TOKEN", "x");
        assert_eq!(
            status(&sh("test -z \"$FAKE_TOKEN\""), "FAKE_HOME", &d, &scrub, t),
            Status::Ready
        );
        let short = std::time::Duration::from_millis(200);
        assert_eq!(
            status(&sh("sleep 30"), "FAKE_HOME", &d, &scrub, short),
            Status::Unknown
        );
        assert_eq!(
            status(&["/nonexistent/prog".into()], "FAKE_HOME", &d, &scrub, t),
            Status::Unknown
        );
        assert_eq!(status(&[], "FAKE_HOME", &d, &scrub, t), Status::Unavailable);
        let _ = std::fs::remove_dir_all(&d);
    }
}
