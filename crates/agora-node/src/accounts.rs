//! ADR-0134, the node-local step: agent accounts the owner makes on this machine, each with a configuration folder of its own.
//!
//! An account is an opaque id, the agent kind it is for and a label the owner chose. Its folder is what the kind's `[accounts]
//! config_dir_env` points the agent at, so its login and settings stay there and nowhere else. ADR-0134 Amendment A: the folder is
//! `<agora home>/accounts/<id>/home`, beside the data folder, so a confined agent can be granted its own and nothing of the node's
//! data; a node without a home of its own keeps `<data>/accounts/<id>/home`, which no confined agent is given. Folders made at the old
//! place are moved at node start ([`AccountStore::migrate`]), never while a run uses them. The owner picks
//! the account a kind launches with on the node itself (`agora node account use`); with none picked, a launch keeps the agent's
//! ordinary configuration, as before. A picked account is used or the launch is refused, never replaced by another account or by the
//! ordinary configuration ([`crate::supervisor::SupervisorError::AccountUnavailable`]).
//!
//! Everything lives in files only the owner can read: `<data>/accounts/index` (one line per account, `account <id> <kind> <label>`,
//! one per choice, `use <kind> <id>`, and one per account held to a confinement, `strict <id> <level>`) and the folders. Nothing here reaches the hub: no id, label, path, login or provider identifier.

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
    /// The account's folder could not be moved aside (on Windows also while a program has anything in it open): nothing was changed.
    Held,
    /// The account is removed, but some of its files could not be: they are aside ([`REMOVING`]) and go at a later start of the node.
    Left,
    /// The index or a folder could not be read or written.
    Io(io::ErrorKind),
}

/// The most a confined run of an account may have given it: a launch confined less strictly than this is refused (ADR-0134
/// Amendment A, point 3), since that run would obey settings, hooks or plugins a stricter one wrote into the folder.
pub type Strictest = crate::sandbox::Level;

impl From<io::Error> for AccountError {
    fn from(e: io::Error) -> Self {
        Self::Io(e.kind())
    }
}

/// The accounts of one node's data folder.
#[derive(Debug, Clone)]
pub struct AccountStore {
    /// `<data>/accounts`: the index, the record of actions, the move journal, and the folders made before Amendment A.
    dir: PathBuf,
    /// `<agora home>/accounts`: where the folders live, when the node has a home of its own.
    homes: Option<PathBuf>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Index {
    accounts: Vec<Account>,
    /// (kind, id)
    chosen: Vec<(String, String)>,
    /// (id, level name): the strictest confinement each account ran under.
    strict: Vec<(String, String)>,
}

/// A folder in one of the accounts' places that has an account's name.
struct Found {
    path: PathBuf,
    id: String,
    /// Under [`REMOVING`], not its own name.
    aside: bool,
}

/// The confined levels a `strict` line may name.
fn strict_ok(level: &str) -> bool {
    matches!(level, "worktree" | "worktree-offline")
}

/// The journal of an account's move to its new place, one file per account (`moving-<id>`): what stands there of the two folders after a
/// stop midway. It goes only when one folder is left.
const MOVING: &str = "moving";
/// In the journal: the old folder is whole and the account's; what is at the new place is not.
const COPYING: &str = "copying";
/// In the journal: the copy at the new place is whole and the account's; the old folder is being removed.
const COPIED: &str = "copied";
/// The name a removed account's folder has until its files are gone, beside its place: `removing-<id>`. The folder gets it in one step,
/// before the index forgets the account, so no account is half removed while it is listed, and none that is not leaves its login under a
/// name nobody looks for.
const REMOVING: &str = "removing-";
/// The name of the mark that says the folders live beside the data folder (`<data>/accounts/beside`, empty).
const BESIDE: &str = "beside";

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
                (Some("strict"), Some(id), Some(level), None) if id_ok(id) && strict_ok(level) => {
                    ix.strict.retain(|(i, _)| i != id);
                    ix.strict.push((id.into(), level.into()));
                }
                // A line not understood is dropped, never guessed at; a choice naming no account is no choice.
                _ => {}
            }
        }
        let ids: Vec<String> = ix.accounts.iter().map(|a| a.id.clone()).collect();
        ix.chosen.retain(|(_, id)| ids.contains(id));
        ix.strict.retain(|(id, _)| ids.contains(id));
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
        for (id, level) in &self.strict {
            out.push_str(&format!("strict {id} {level}\n"));
        }
        out
    }
}

impl AccountStore {
    /// The accounts kept under `data` (the node's data folder), as the node that owns it lays them out: their folders beside `data`
    /// (`<data>/../accounts`) once that node has said it has a home of its own ([`Self::in_node`] leaves the mark `beside`), else in
    /// `data` too. What `agora node account` uses, so it finds the folders where the node put them, never guessing at a parent.
    pub fn in_data(data: &Path) -> Self {
        let dir = data.join("accounts");
        let beside = std::fs::symlink_metadata(dir.join(BESIDE)).is_ok_and(|m| m.is_file());
        let homes = beside
            .then(|| data.parent().map(|p| p.join("accounts")))
            .flatten();
        Self { dir, homes }
    }

    /// The accounts of a node whose data is `data` and whose home is `home` (`daemon::node_home`, `None`: none of its own). With a
    /// home, the folders go to `<home>/accounts` and the mark `beside` says so for [`Self::in_data`]; the mark stays once written,
    /// since folders already moved stay where they are.
    pub fn in_node(data: &Path, home: Option<&Path>) -> Self {
        let dir = data.join("accounts");
        if let Some(h) = home.filter(|h| Some(*h) == data.parent()) {
            if agora_platform::ensure_private_dir(&dir).is_ok() {
                let _ = agora_platform::write_private(&dir.join(BESIDE), b"");
            }
            return Self {
                dir,
                homes: Some(h.join("accounts")),
            };
        }
        Self::in_data(data)
    }

    /// The account's own folder before Amendment A (`<data>/accounts/<id>`).
    fn old_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// The account's own folder beside the data folder, when the node has a home.
    fn new_dir(&self, id: &str) -> Option<PathBuf> {
        self.homes.as_ref().map(|h| h.join(id))
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index")
    }

    /// ADR-0134 decision 3: what a cached status depends on: the index (an account added, chosen, trusted or removed) and the record of
    /// actions (a sign-in, a status check or anything else the owner did with `agora node account`), each by its last change.
    pub fn generation(&self) -> Generation {
        let at = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        (at(self.index_path()), at(self.dir.join("audit.log")))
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

    /// The configuration folder of account `id` (it may not exist: [`Self::ready_root`] checks): beside the data folder, unless the
    /// account still has its folder at the old place (not moved yet, because a run used it).
    pub fn root(&self, id: &str) -> PathBuf {
        match self.new_dir(id) {
            Some(new) if !self.old_dir(id).exists() || (new.exists() && !self.half_copied(id)) => {
                new.join("home")
            }
            _ => self.old_dir(id).join("home"),
        }
    }

    /// The folder a confined launch of `id` may be granted: only one beside the data folder (never one inside it, where a write grant
    /// would reach what the node keeps for others), and only a real folder.
    pub fn grantable_root(&self, id: &str) -> Option<PathBuf> {
        self.new_dir(id)?;
        if self.old_dir(id).exists() {
            return None;
        }
        self.ready_root(id)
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
        let own = match &self.homes {
            Some(h) => {
                agora_platform::ensure_private_dir(h)?;
                h.join(&id)
            }
            None => self.dir.join(&id),
        };
        agora_platform::ensure_private_dir(&own)?;
        agora_platform::ensure_private_dir(&own.join("home"))?;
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
    /// launch must never find it gone and fall back. In this order (t-19520): the folder is renamed aside ([`REMOVING`]), the index
    /// forgets the account, the files go. A folder that cannot be renamed leaves everything as it was ([`AccountError::Held`]); what a
    /// stop between two steps leaves is put back or ended by [`Self::finish_removals`].
    pub fn remove(&self, id: &str) -> Result<Account, AccountError> {
        let mut ix = self.read()?;
        let Some(at) = ix.accounts.iter().position(|a| a.id == id) else {
            return Err(AccountError::NotFound);
        };
        let account = ix.accounts.remove(at);
        let refuse = |e| {
            self.audit("remove", &account.id, &account.kind, "refused");
            Err(e)
        };
        if ix.chosen.iter().any(|(_, c)| c == id) {
            return refuse(AccountError::InUse);
        }
        ix.strict.retain(|(i, _)| i != id);
        // The id is checked (`id_ok` on every listed one), so these are exactly the account's own folders (old and new place).
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        let back = |moved: &[(PathBuf, PathBuf)]| {
            for (dir, aside) in moved {
                if let Err(e) = rename_free(aside, dir) {
                    crate::log_line!(
                        "accounts: the folder of {id} stays aside until the next start: {e}"
                    );
                }
            }
        };
        for dir in self.places() {
            let (dir, aside) = (dir.join(id), dir.join(format!("{REMOVING}{id}")));
            match is_there(&dir).and_then(|there| match there {
                true => rename_free(&dir, &aside).map(|()| true),
                false => Ok(false),
            }) {
                Ok(true) => moved.push((dir, aside)),
                Ok(false) => {}
                Err(e) => {
                    crate::log_line!("accounts: the folder of {id} cannot be moved aside: {e}");
                    back(&moved);
                    return refuse(AccountError::Held);
                }
            }
        }
        if let Err(e) = self.write(&ix) {
            back(&moved);
            return refuse(e);
        }
        self.audit("remove", &account.id, &account.kind, "done");
        let _ = std::fs::remove_file(self.journal(&account.id));
        if !self.files_go(id) {
            return Err(AccountError::Left);
        }
        Ok(account)
    }

    /// The last step of a removal: the folders of `id`, which the index no longer names, go from every place; whether all did. One under
    /// its own name again (a node that started between the steps gave it back, [`Self::finish_removals`]) is taken aside once more first,
    /// so a login that stays is never said to be gone.
    fn files_go(&self, id: &str) -> bool {
        let mut all = true;
        for dir in self.places() {
            let (own, aside) = (dir.join(id), dir.join(format!("{REMOVING}{id}")));
            if !matches!(is_there(&own), Ok(false)) {
                all &= rename_free(&own, &aside).is_ok();
            }
            all &= gone(&aside);
        }
        all
    }

    /// The folders accounts' own folders lie in: inside the data, and beside it when the node has a home.
    fn places(&self) -> Vec<PathBuf> {
        std::iter::once(self.dir.clone())
            .chain(self.homes.clone())
            .collect()
    }

    /// The index as it is written, and every folder in the accounts' places with an account's name. Nothing when there is no index or it
    /// cannot be read: then no folder is known to be nobody's. A line the index has but this node does not understand still names its id.
    fn folders_here(&self) -> Option<(String, Vec<Found>)> {
        let index = crate::if_there::text(&self.index_path()).ok()??;
        let mut found = Vec::new();
        for place in self.places() {
            for e in std::fs::read_dir(&place).into_iter().flatten().flatten() {
                let name = e.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                let (id, aside) = match name.strip_prefix(REMOVING) {
                    Some(id) => (id, true),
                    None => (name, false),
                };
                // A link is no folder here.
                if id_ok(id) && e.file_type().is_ok_and(|t| t.is_dir()) {
                    found.push(Found {
                        path: e.path(),
                        id: id.to_string(),
                        aside,
                    });
                }
            }
        }
        Some((index, found))
    }

    /// Whether the node's own record says it removed account `id` (ids are random and never given twice).
    fn said_removed(&self, id: &str) -> bool {
        crate::if_there::text(&self.dir.join("audit.log")).is_ok_and(|t| {
            t.unwrap_or_default().lines().any(|l| {
                let w: Vec<&str> = l.split(' ').collect();
                matches!(w[..], [_, "remove", i, _, "done"] if i == id)
            })
        })
    }

    /// At the node's start, before [`Self::migrate`]: ends what a removal left (t-19520). A folder aside whose account the index still
    /// names gets its name back (a stop before the index was written: nothing was removed); one whose account it does not name goes. A
    /// folder under its own name that the index does not name goes only when the node's record says it removed that account (nodes before
    /// this one forgot the account first, and a file held open then kept its login here). Any other stays ([`Self::nobodys`] names it).
    pub fn finish_removals(&self) {
        let Some((index, found)) = self.folders_here() else {
            return;
        };
        for Found { path, id, aside } in found {
            let named = index.contains(&id);
            let own = path.with_file_name(&id);
            if named && aside {
                match rename_free(&path, &own) {
                    Ok(()) => {
                        crate::log_line!("accounts: {id} was not removed; its folder is back")
                    }
                    Err(e) => crate::log_line!("accounts: the folder of {id} stays aside: {e}"),
                }
            } else if !named && (aside || self.said_removed(&id)) {
                let to = path.with_file_name(format!("{REMOVING}{id}"));
                if !aside && rename_free(&path, &to).is_err() {
                    crate::log_line!(
                        "accounts: files of the removed account {id} are in use and stay"
                    );
                    continue;
                }
                let word = if gone(&to) { "done" } else { "left" };
                self.audit("remove_rest", &id, "-", word);
            }
        }
    }

    /// The folders here that look like an account's and belong to none: no account names them, and a start of the node does not remove
    /// them ([`Self::finish_removals`]) or could not. They may hold a login, also where that cannot be seen; only one surely empty (a stop
    /// while an account was made) is not said.
    pub fn nobodys(&self) -> Vec<PathBuf> {
        let Some((index, found)) = self.folders_here() else {
            return Vec::new();
        };
        let empty = |p: &Path| std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none());
        found
            .into_iter()
            .filter(|f| !index.contains(&f.id) && !empty(&f.path.join("home")))
            .map(|f| f.path)
            .collect()
    }

    /// ADR-0134 Amendment A, point 3: the strictest confinement account `id` ran under (`None`: none yet, or reset by `trust`).
    pub fn strictest(&self, id: &str) -> Result<Option<Strictest>, AccountError> {
        Ok(self
            .read()?
            .strict
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, l)| crate::sandbox::Level::parse(l)))
    }

    /// Records that account `id` is launched confined at `level`, keeping the strictest so far. An unconfined launch records nothing.
    pub fn hold_to(&self, id: &str, level: crate::sandbox::Level) -> Result<(), AccountError> {
        if level == crate::sandbox::Level::Off {
            return Ok(());
        }
        let mut ix = self.read()?;
        let now = match ix.strict.iter().find(|(i, _)| i == id) {
            Some((_, l)) => crate::sandbox::Level::parse(l).strictest(level),
            None => level,
        };
        if ix.strict.iter().any(|(i, l)| i == id && l == now.name()) {
            return Ok(());
        }
        ix.strict.retain(|(i, _)| i != id);
        ix.strict.push((id.into(), now.name().into()));
        self.write(&ix)
    }

    /// `agora node account trust`: forgets the confinement account `id` is held to, so a launch confined less strictly (or not at all)
    /// may use it again. The owner says the folder's files are theirs to trust.
    pub fn trust(&self, id: &str) -> Result<Account, AccountError> {
        let mut ix = self.read()?;
        let Some(account) = ix.accounts.iter().find(|a| a.id == id).cloned() else {
            return Err(AccountError::NotFound);
        };
        ix.strict.retain(|(i, _)| i != id);
        self.write(&ix)?;
        self.audit("trust", id, &account.kind, "done");
        Ok(account)
    }

    /// ADR-0134 Amendment A, point 4: moves every account whose folder is still at the old place (`<data>/accounts/<id>`) to the new
    /// one, except those `in_use` says a running or interrupted run started with (they move at a later start). One rename; across file
    /// systems a copy and then a removal, with the move written down first (`moving`), so a crash midway finishes it at the next call.
    /// Returns what happened to each account it looked at (`moved`, `in_use`, `failed`, `conflict`). Nothing without a home.
    pub fn migrate(&self, in_use: &dyn Fn(&Account) -> bool) -> Vec<(String, &'static str)> {
        let mut out = Vec::new();
        let Some(homes) = &self.homes else {
            return out;
        };
        let Ok(ix) = self.read() else {
            return out;
        };
        if let Err(e) = self.take_older_journal(&ix) {
            // Which folder is the whole one is not known: nothing is moved or removed.
            crate::log_line!("accounts: a move cannot be read ({e}); no account is moved");
            return out;
        }
        for account in &ix.accounts {
            let (old, Some(new)) = (self.old_dir(&account.id), self.new_dir(&account.id)) else {
                continue;
            };
            let settled = self.settle(&account.id, &old, &new);
            let Ok(meta) = std::fs::symlink_metadata(&old) else {
                continue;
            };
            let outcome = if let Err(e) = settled {
                crate::log_line!("accounts: the move of {} cannot go on: {e}", account.id);
                "failed"
            } else if !meta.is_dir() || meta.file_type().is_symlink() {
                "failed"
            } else if in_use(account) {
                "in_use"
            } else if new.exists() {
                "conflict"
            } else {
                match self.move_one(&account.id, &old, &new, homes) {
                    Ok(()) => "moved",
                    Err(_) => "failed",
                }
            };
            self.audit("account_move", &account.id, &account.kind, outcome);
            out.push((account.id.clone(), outcome));
        }
        out
    }

    /// [`Self::migrate`] for one account (before a confined launch that needs it moved): nothing is recorded for the others.
    pub fn migrate_only(
        &self,
        id: &str,
        in_use: &dyn Fn(&Account) -> bool,
    ) -> Vec<(String, &'static str)> {
        let only = |a: &Account| a.id != id || in_use(a);
        // Accounts other than `id` count as in use here, so they are left where they are; their outcome is not reported.
        self.migrate(&only)
            .into_iter()
            .filter(|(i, _)| i == id)
            .collect()
    }

    fn journal(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{MOVING}-{id}"))
    }

    /// Whether the folder at `id`'s new place is a copy not known to be whole.
    fn half_copied(&self, id: &str) -> bool {
        !matches!(crate::if_there::text(&self.journal(id)), Ok(t) if t.as_deref().is_none_or(|t| t.trim() == COPIED))
    }

    /// The one journal of nodes before this one (the account's id alone, written before the copy and there until the old folder was gone):
    /// written again as the account's own. A copy cut short holds no name the old folder lacks; a removal cut short does.
    fn take_older_journal(&self, ix: &Index) -> io::Result<()> {
        let file = self.dir.join(MOVING);
        let Some(text) = crate::if_there::text(&file)? else {
            return Ok(());
        };
        let id = text.trim();
        if ix.accounts.iter().any(|a| a.id == id) {
            if let Some(new) = self.new_dir(id) {
                let old = self.old_dir(id);
                if is_there(&old)? && is_there(&new)? {
                    let whole = holds_more(&new, &old)?;
                    let state = if whole { COPIED } else { COPYING };
                    agora_platform::write_private_durable(&self.journal(id), state.as_bytes())?;
                }
            }
        }
        std::fs::remove_file(&file)
    }

    /// Ends what a move of `id` left when it was stopped: the folder that is not the account's goes, and then the journal. An error
    /// leaves the journal, and the account is not moved.
    fn settle(&self, id: &str, old: &Path, new: &Path) -> io::Result<()> {
        let journal = self.journal(id);
        let Some(state) = crate::if_there::text(&journal)? else {
            return Ok(());
        };
        if is_there(old)? && is_there(new)? {
            std::fs::remove_dir_all(if state.trim() == COPIED { old } else { new })?;
        }
        std::fs::remove_file(&journal)
    }

    fn move_one(&self, id: &str, old: &Path, new: &Path, homes: &Path) -> io::Result<()> {
        agora_platform::ensure_private_dir(homes)?;
        let journal = self.journal(id);
        agora_platform::write_private_durable(&journal, COPYING.as_bytes())?;
        let copied = match std::fs::rename(old, new) {
            Ok(()) => return std::fs::remove_file(&journal),
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                copy_tree(old, new).and_then(|()| {
                    agora_platform::sync_parent_dir(new);
                    // From here on the new folder is the account's, whatever becomes of the old one.
                    agora_platform::write_private_durable(&journal, COPIED.as_bytes())
                })
            }
            Err(e) => Err(e),
        };
        if let Err(e) = copied {
            // Nothing half-made stays at the new place: the old folder is whole. The journal says so first (it may say `copied` by now),
            // so a stop in the middle of this never takes the old one.
            agora_platform::write_private_durable(&journal, COPYING.as_bytes())?;
            self.settle(id, old, new)?;
            return Err(e);
        }
        if let Err(e) = self.settle(id, old, new) {
            // The journal stays: the next look removes the rest.
            crate::log_line!("accounts: the old folder of {id} could not be removed whole: {e}");
        }
        Ok(())
    }
}

/// Renames `from` to `to`, which nothing may have as its name.
fn rename_free(from: &Path, to: &Path) -> io::Result<()> {
    match agora_platform::rename_no_replace(from, to) {
        // A file system that cannot promise it: looked at first.
        Err(e) if e.kind() == io::ErrorKind::Unsupported && !is_there(to)? => {
            std::fs::rename(from, to)
        }
        r => r,
    }
}

/// Whether the folder `aside` is gone: removed now, or not there.
fn gone(aside: &Path) -> bool {
    match std::fs::remove_dir_all(aside) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => {
            crate::log_line!("accounts: files of a removed account stay aside: {e}");
            false
        }
    }
}

/// Whether something is at `path`; an error when that cannot be told.
fn is_there(path: &Path) -> io::Result<bool> {
    crate::if_there::none_if_missing(std::fs::symlink_metadata(path)).map(|m| m.is_some())
}

/// Whether the folder `new` has a name anywhere in it that `old` has not. Links are never followed; a folder of either that cannot be
/// listed is an error.
fn holds_more(new: &Path, old: &Path) -> io::Result<bool> {
    std::fs::read_dir(old)?;
    for entry in std::fs::read_dir(new)? {
        let entry = entry?;
        let there = old.join(entry.file_name());
        let Some(meta) = crate::if_there::none_if_missing(std::fs::symlink_metadata(&there))?
        else {
            return Ok(true);
        };
        if entry.file_type()?.is_dir() && meta.is_dir() && holds_more(&entry.path(), &there)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Amendment A, point 4: whether a run the node's session ledger keeps (running with the holder, or interrupted) may use `account`:
/// one that started with it, or one of the same kind whose account the ledger does not know (written by an older node).
pub fn ledger_uses(entries: &[crate::ledger::Entry], account: &Account) -> bool {
    entries.iter().any(|e| match e.account.as_deref() {
        Some(a) => a == account.id,
        None => e.kind == account.kind,
    })
}

/// [`ledger_uses`] for the ledger in `data_dir`. One that cannot be read may name any account: then `account` is in use, and stays where
/// it is.
pub fn kept_run_uses(data_dir: &Path, account: &Account) -> bool {
    crate::ledger::read_entries(data_dir).map_or(true, |entries| ledger_uses(&entries, account))
}

/// Copies the folder `from` to `to` (which must not exist): folders owner-only, files with their permissions, links as links (never
/// followed, so nothing outside the account is copied in).
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    agora_platform::ensure_private_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if kind.is_symlink() {
            agora_platform::copy_link(&src, &dst)?;
        } else if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            std::fs::copy(&src, &dst)?;
            // On the disk before the original goes.
            sync_file(&dst)?;
        }
    }
    // The names in it too (a file's own sync does not cover them).
    agora_platform::sync_parent_dir(&to.join("."));
    Ok(())
}

fn sync_file(path: &Path) -> io::Result<()> {
    match std::fs::File::open(path)?.sync_all() {
        // Windows syncs only a handle that may write, which a read-only file does not give.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
        r => r,
    }
}

/// ADR-0134 decision 4 (M3.10): which account a launch uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountChoice {
    /// The one the owner chose for the kind on the node (`agora node account use`), or the agent's ordinary configuration when none
    /// was: a launch that names no account, as before.
    Kind,
    /// The agent's ordinary configuration, even when the node chose an account for the kind (a window's `none`).
    Ordinary,
    /// The account a window chose for this launch: used, or the launch is refused (`missing` when it is not there).
    Requested(String),
    /// The account an earlier run of the same agent used (a restart, a resume): used, or refused (`removed`), never another
    /// (decision 5).
    Recorded(String),
}

impl AccountChoice {
    /// A window's `AgentLaunch.account_id`: empty, `none` or an account id; anything else is `None` (`invalid`).
    pub fn from_request(account_id: &str) -> Option<Self> {
        match account_id {
            "" => Some(Self::Kind),
            "none" => Some(Self::Ordinary),
            id if id_ok(id) => Some(Self::Requested(id.into())),
            _ => None,
        }
    }

    /// What an earlier run of the agent recorded (`""`: its ordinary configuration).
    pub fn recorded(account: &str) -> Self {
        if account.is_empty() {
            Self::Ordinary
        } else {
            Self::Recorded(account.into())
        }
    }
}

/// [`AccountStore::generation`]: the last change of the index and of the record of actions.
pub type Generation = (Option<std::time::SystemTime>, Option<std::time::SystemTime>);

/// ADR-0134 decision 3: how long a status is kept (unless the accounts change before).
pub const STATUS_FRESH: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// At most this many status checks run at once.
pub const STATUS_PARALLEL: usize = 4;
/// A window's list waits at most this long for the checks; one not ended by then says `unknown` and finishes into the cache.
pub const STATUS_ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);
/// The longest one status command may run (as `agora node account status`).
pub const STATUS_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// A status check of one account id (it runs the kind's command with [`status`]).
pub type StatusCheck<T = Status> = std::sync::Arc<dyn Fn(&str) -> T + Send + Sync>;

struct CacheState<T> {
    generation: Option<Generation>,
    known: std::collections::HashMap<String, (T, std::time::Instant)>,
    running: std::collections::HashSet<String>,
}

impl<T> Default for CacheState<T> {
    fn default() -> Self {
        Self {
            generation: None,
            known: std::collections::HashMap::new(),
            running: std::collections::HashSet::new(),
        }
    }
}

/// ADR-0134 decision 3 (M3.10): the accounts' last statuses, so a window's list neither runs every check each time nor waits on a
/// slow one. Dropped whole when the accounts change ([`AccountStore::generation`]).
#[derive(Default)]
pub struct StatusCache<T = Status> {
    state: std::sync::Mutex<CacheState<T>>,
    done: std::sync::Condvar,
}

impl<T: Clone + Default + Send + 'static> StatusCache<T> {
    /// The statuses of `ids`, in order: a fresh one from the cache; the others checked by `check`, at most `parallel` at once, waited
    /// for at most `within` (one still running then says [`Status::Unknown`]; its result is kept when it ends).
    pub fn statuses(
        self: &std::sync::Arc<Self>,
        generation: Generation,
        ids: &[String],
        check: StatusCheck<T>,
        parallel: usize,
        within: std::time::Duration,
    ) -> Vec<T> {
        let started = std::time::Instant::now();
        let fresh = |st: &CacheState<T>, id: &str| {
            st.known
                .get(id)
                .filter(|(_, at)| at.elapsed() < STATUS_FRESH)
                .map(|(s, _)| s.clone())
        };
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.generation != Some(generation) {
            st.generation = Some(generation);
            st.known.clear();
        }
        let todo: Vec<String> = ids
            .iter()
            .filter(|id| fresh(&st, id).is_none() && !st.running.contains(*id))
            .cloned()
            .collect();
        st.running.extend(todo.iter().cloned());
        drop(st);
        let queue = std::sync::Arc::new(std::sync::Mutex::new(todo));
        let workers = parallel.max(1).min(queue.lock().map_or(0, |q| q.len()));
        for _ in 0..workers {
            let (cache, queue, check) = (self.clone(), queue.clone(), check.clone());
            std::thread::spawn(move || loop {
                let next = queue.lock().ok().and_then(|mut q| q.pop());
                let Some(id) = next else { break };
                let s = check(&id);
                let mut st = cache.state.lock().unwrap_or_else(|e| e.into_inner());
                st.running.remove(&id);
                // A result for accounts that changed meanwhile is not kept.
                if st.generation == Some(generation) {
                    st.known.insert(id, (s, std::time::Instant::now()));
                }
                drop(st);
                cache.done.notify_all();
            });
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if ids.iter().all(|id| fresh(&st, id).is_some()) {
                break;
            }
            let Some(left) = within.checked_sub(started.elapsed()) else {
                break;
            };
            st = self
                .done
                .wait_timeout(st, left)
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
        ids.iter()
            .map(|id| fresh(&st, id).unwrap_or_default())
            .collect()
    }
}

/// What a kind's `status` command says about an account ([`status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// It exited with 0.
    Ready,
    /// It exited with another status.
    NeedsLogin,
    /// It did not end within the limit, or could not start.
    #[default]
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

/// Only the coarse state and, for a subscription sign-in, its email leave the probe.
#[derive(Clone, Default)]
pub(crate) struct DefaultLogin {
    pub status: Status,
    pub email: Option<String>,
}

pub(crate) struct DefaultLoginSpec {
    pub accounts: agora_adapters::manifest::Accounts,
    pub config_env: String,
    pub config_dir: Option<std::ffi::OsString>,
    pub scrub: Vec<String>,
}

pub(crate) struct DefaultLoginProbe {
    data: PathBuf,
    grants: std::sync::Arc<crate::grants::Grants>,
    cache: std::sync::Arc<StatusCache<DefaultLogin>>,
}

impl DefaultLoginProbe {
    pub fn new(data: PathBuf, grants: std::sync::Arc<crate::grants::Grants>) -> Self {
        Self {
            data,
            grants,
            cache: std::sync::Arc::default(),
        }
    }

    pub fn authorize(
        &self,
        request: &agora_protocol::v1::AgentDefaultLogin,
    ) -> Result<(), agora_protocol::Error> {
        self.grants
            .default_login_action(request, crate::grants::now_ms())
    }

    pub fn read(
        &self,
        kind: &str,
        spec: Option<DefaultLoginSpec>,
        generation: Generation,
    ) -> DefaultLogin {
        let Some(spec) = spec else {
            return DefaultLogin {
                status: Status::Unavailable,
                email: None,
            };
        };
        let dir = self.data.clone();
        let check: StatusCheck<DefaultLogin> =
            std::sync::Arc::new(move |_| probe_default_login(&dir, &spec, STATUS_LIMIT));
        self.cache
            .statuses(
                generation,
                &[kind.to_string()],
                check,
                STATUS_PARALLEL,
                STATUS_ANSWER_WITHIN,
            )
            .into_iter()
            .next()
            .unwrap_or_default()
    }
}

fn probe_default_login(
    cwd: &Path,
    spec: &DefaultLoginSpec,
    limit: std::time::Duration,
) -> DefaultLogin {
    use agora_adapters::manifest::DefaultLoginFormat;
    const MAX_JSON: usize = 16 * 1024;
    let (Some((program, args)), Some(format)) = (
        spec.accounts.status.split_first(),
        spec.accounts.default_login,
    ) else {
        return DefaultLogin {
            status: Status::Unavailable,
            email: None,
        };
    };
    let Some(found) = crate::doctor::locate_in(&agora_adapters::package::agora_home(), program)
    else {
        return DefaultLogin {
            status: Status::Unavailable,
            email: None,
        };
    };
    // A relative override would name a different configuration directory when the CLI runs in a workspace.
    if spec
        .config_dir
        .as_deref()
        .is_some_and(|p| !p.is_empty() && !Path::new(p).is_absolute())
    {
        return DefaultLogin::default();
    }
    let Ok(path) = std::path::absolute(found.path()) else {
        return DefaultLogin::default();
    };
    let mut command = std::process::Command::new(path);
    command.args(args).current_dir(cwd);
    for name in &spec.scrub {
        command.env_remove(name);
    }
    if let Some(dir) = &spec.config_dir {
        command.env(&spec.config_env, dir);
    }
    agora_platform::no_console_window(&mut command);
    let Ok((exit, bytes)) = crate::doctor::output_within(command, limit, MAX_JSON + 1) else {
        return DefaultLogin::default();
    };
    if bytes.len() > MAX_JSON {
        return DefaultLogin::default();
    }
    match format {
        DefaultLoginFormat::ClaudeAuthStatus => claude_default_login(exit.code(), &bytes),
    }
}

fn claude_default_login(exit: Option<i32>, json: &[u8]) -> DefaultLogin {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AuthStatus {
        logged_in: bool,
        auth_method: String,
        email: Option<String>,
    }
    let Ok(auth) = serde_json::from_slice::<AuthStatus>(json) else {
        return DefaultLogin::default();
    };
    match (exit, auth.logged_in, auth.auth_method.as_str()) {
        (Some(1), false, "none") => DefaultLogin {
            status: Status::NeedsLogin,
            email: None,
        },
        (Some(0), true, method) if method != "none" && !method.is_empty() => DefaultLogin {
            status: Status::Ready,
            email: auth
                .email
                .filter(|email| method == "claude.ai" && subscription_email(email)),
        },
        _ => DefaultLogin::default(),
    }
}

fn subscription_email(email: &str) -> bool {
    email.len() <= 254
        && !email
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || agora_core::text::is_hidden(c))
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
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
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Status::Ready,
            Ok(Some(_)) => return Status::NeedsLogin,
            Ok(None) if start.elapsed() < limit => {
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

    #[test]
    fn only_a_successful_subscription_login_discloses_an_email() {
        let subscription = br#"{"loggedIn":true,"authMethod":"claude.ai","email":"owner@example.test","orgId":"discard-me","token":"discard-me"}"#;
        let auth = claude_default_login(Some(0), subscription);
        assert_eq!(auth.status, Status::Ready);
        assert_eq!(auth.email.as_deref(), Some("owner@example.test"));
        assert_eq!(
            claude_default_login(Some(1), subscription).status,
            Status::Unknown
        );

        let signed_out = br#"{"loggedIn":false,"authMethod":"none","email":"old@example.test"}"#;
        let auth = claude_default_login(Some(1), signed_out);
        assert_eq!(auth.status, Status::NeedsLogin);
        assert!(auth.email.is_none());
        for method in ["api_key", "oauth_token", "third_party", "api_key_helper"] {
            let json = serde_json::json!({"loggedIn": true, "authMethod": method, "email": "old@example.test"});
            let auth = claude_default_login(Some(0), json.to_string().as_bytes());
            assert_eq!(auth.status, Status::Ready);
            assert!(auth.email.is_none());
        }
        for input in [
            &b"not supported"[..],
            &br#"{"loggedIn":true,"loggedIn":false}"#[..],
            &br#"{"loggedIn":true,"email":"x@y"}"#[..],
        ] {
            assert_eq!(claude_default_login(Some(0), input).status, Status::Unknown);
        }
        assert!(!subscription_email("one@example.test\ntwo@example.test"));
        assert!(!subscription_email("one\u{202e}@example.test"));
        assert!(!subscription_email("one\u{200b}@example.test"));
        assert!(!subscription_email(&format!(
            "{}@example.test",
            "x".repeat(255)
        )));
    }

    #[test]
    #[cfg(unix)]
    fn ordinary_configuration_overrides_keep_two_profiles_apart() {
        use agora_adapters::manifest::{Accounts, DefaultLoginFormat};
        let root = tmp("default-login-profiles");
        let probe = |name: &str| {
            let config = root.join(format!("{name} machine"));
            std::fs::create_dir(&config).unwrap();
            let email = format!("{name}@example.test");
            let reply =
                serde_json::json!({"loggedIn": true, "authMethod": "claude.ai", "email": email});
            std::fs::write(config.join("status.json"), reply.to_string()).unwrap();
            let spec = DefaultLoginSpec {
                accounts: Accounts {
                    status: vec![
                        "/bin/sh".into(),
                        "-c".into(),
                        "cat \"$PROBE_ACCOUNT_CONFIG_DIR/status.json\"".into(),
                    ],
                    default_login: Some(DefaultLoginFormat::ClaudeAuthStatus),
                    ..Accounts::default()
                },
                config_env: "PROBE_ACCOUNT_CONFIG_DIR".into(),
                config_dir: Some(config.into_os_string()),
                scrub: vec![],
            };
            let answer = probe_default_login(&root, &spec, std::time::Duration::from_secs(2));
            assert_eq!(answer.email.as_deref(), Some(email.as_str()));
        };
        probe("first");
        probe("second");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn a_probe_refuses_oversized_and_timed_out_output() {
        use agora_adapters::manifest::{Accounts, DefaultLoginFormat};
        let spec = |script: &str| DefaultLoginSpec {
            accounts: Accounts {
                status: vec!["/bin/sh".into(), "-c".into(), script.into()],
                default_login: Some(DefaultLoginFormat::ClaudeAuthStatus),
                ..Accounts::default()
            },
            config_env: "PROBE_ACCOUNT_CONFIG_DIR".into(),
            config_dir: None,
            scrub: vec![],
        };
        let dir = std::env::temp_dir();
        let limit = std::time::Duration::from_secs(2);
        let oversized = spec(
            r#"printf '{"loggedIn":true,"authMethod":"claude.ai","email":"old@example.test"}%17000s' ''"#,
        );
        assert_eq!(
            probe_default_login(&dir, &oversized, limit).status,
            Status::Unknown
        );
        let timeout = std::time::Duration::from_millis(100);
        assert_eq!(
            probe_default_login(&dir, &spec("sleep 30"), timeout).status,
            Status::Unknown
        );
    }

    /// ADR-0134 decision 4 (M3.10): a window's `account_id`: empty, `none` or an id; anything else is refused (`invalid`).
    #[test]
    fn a_windows_account_choice_is_an_id_none_or_nothing() {
        assert_eq!(AccountChoice::from_request(""), Some(AccountChoice::Kind));
        assert_eq!(
            AccountChoice::from_request("none"),
            Some(AccountChoice::Ordinary)
        );
        assert_eq!(
            AccountChoice::from_request("acct-0123456789abcdef"),
            Some(AccountChoice::Requested("acct-0123456789abcdef".into()))
        );
        for bad in [
            "None",
            "acct-0123",
            "acct-0123456789ABCDEF",
            "acct-0123456789abcdeg",
            "../acct-0123456789abcdef",
            "acct-0123456789abcdef ",
        ] {
            assert_eq!(AccountChoice::from_request(bad), None, "{bad:?}");
        }
        assert_eq!(AccountChoice::recorded(""), AccountChoice::Ordinary);
        assert_eq!(
            AccountChoice::recorded("acct-0123456789abcdef"),
            AccountChoice::Recorded("acct-0123456789abcdef".into())
        );
    }

    /// ADR-0134 decision 3 (M3.10): at most `parallel` checks at once; the answer waits at most `within`, a check not ended by then
    /// says `unknown` and its result is kept when it ends; a fresh result is not checked again; a change of the accounts drops them.
    #[test]
    fn statuses_are_checked_four_at_once_answered_in_time_and_kept() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        let cache = Arc::new(StatusCache::default());
        let (now, most, calls) = (
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        );
        let check: StatusCheck = {
            let (now, most, calls) = (now.clone(), most.clone(), calls.clone());
            Arc::new(move |id: &str| {
                calls.fetch_add(1, Ordering::SeqCst);
                let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(n, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(40));
                now.fetch_sub(1, Ordering::SeqCst);
                if id.ends_with('0') {
                    Status::NeedsLogin
                } else {
                    Status::Ready
                }
            })
        };
        let ids: Vec<String> = (0..10).map(|i| format!("acct-{i:016x}")).collect();
        let generation = (None, None);
        let got = cache.statuses(generation, &ids, check.clone(), 4, Duration::from_secs(10));
        assert_eq!(got[0], Status::NeedsLogin);
        assert!(got[1..].iter().all(|s| *s == Status::Ready), "{got:?}");
        assert!(
            most.load(Ordering::SeqCst) <= 4,
            "{}",
            most.load(Ordering::SeqCst)
        );
        assert!(
            most.load(Ordering::SeqCst) >= 2,
            "the checks ran one by one"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 10);
        // Fresh: answered from the cache, nothing run.
        assert_eq!(
            cache.statuses(generation, &ids, check.clone(), 4, Duration::from_secs(10)),
            got
        );
        assert_eq!(calls.load(Ordering::SeqCst), 10);
        // The accounts changed: checked again.
        let changed = (Some(std::time::SystemTime::UNIX_EPOCH), None);
        cache.statuses(changed, &ids[..1], check, 4, Duration::from_secs(10));
        assert_eq!(calls.load(Ordering::SeqCst), 11);
        // A check that hangs: the answer comes within the bound, `unknown`; once it ends, its result is there without running again.
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let slow_calls = Arc::new(AtomicUsize::new(0));
        let slow: StatusCheck = {
            let slow_calls = slow_calls.clone();
            Arc::new(move |_: &str| {
                slow_calls.fetch_add(1, Ordering::SeqCst);
                let _ = wait.lock().unwrap().recv();
                Status::Ready
            })
        };
        let hung = vec!["acct-aaaaaaaaaaaaaaaa".to_string()];
        let started = Instant::now();
        let first = cache.statuses(changed, &hung, slow.clone(), 4, Duration::from_millis(200));
        assert_eq!(first, vec![Status::Unknown]);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        // Asked again while it still runs: not started twice.
        assert_eq!(
            cache.statuses(changed, &hung, slow.clone(), 4, Duration::from_millis(50)),
            vec![Status::Unknown]
        );
        release.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let mut last = vec![Status::Unknown];
        while last == vec![Status::Unknown] && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
            last = cache.statuses(changed, &hung, slow.clone(), 4, Duration::from_millis(10));
        }
        assert_eq!(last, vec![Status::Ready]);
        assert_eq!(slow_calls.load(Ordering::SeqCst), 1);
    }

    /// The generation follows the index and the record of actions (a sign-in is recorded there).
    #[test]
    fn the_accounts_generation_follows_the_index_and_the_record() {
        let d = tmp("generation");
        let s = AccountStore::in_data(&d);
        let empty = s.generation();
        let a = s.add("fake", "A").unwrap();
        let added = s.generation();
        assert_ne!(empty, added);
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.audit("login", &a.id, "fake", "done");
        assert_ne!(s.generation().1, added.1);
        let _ = std::fs::remove_dir_all(&d);
    }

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

    /// A node home `h` with its data folder `h/data`.
    fn node(name: &str) -> (PathBuf, PathBuf) {
        let h = tmp(name);
        let data = h.join("data");
        std::fs::create_dir_all(&data).unwrap();
        (h, data)
    }

    /// ADR-0134 Amendment A, point 1: with a home of its own the node keeps the folders beside the data (the index stays inside), and
    /// `agora node account` finds them there by the node's mark, never by guessing a parent.
    #[test]
    fn a_node_with_a_home_keeps_account_folders_beside_its_data() {
        let (h, data) = node("beside");
        let s = AccountStore::in_node(&data, Some(&h));
        let a = s.add("k", "A").unwrap();
        let root = s.ready_root(&a.id).unwrap();
        assert_eq!(root, h.join("accounts").join(&a.id).join("home"));
        assert_eq!(s.grantable_root(&a.id), Some(root.clone()));
        assert!(
            data.join("accounts/index").is_file() && !data.join("accounts").join(&a.id).exists()
        );
        // The CLI's view of the same data folder.
        assert_eq!(
            AccountStore::in_data(&data).ready_root(&a.id),
            Some(root.clone())
        );
        // A node without a home keeps them inside the data, and grants none.
        let (inside, other) = node("inside");
        let t = AccountStore::in_node(&other, None);
        let b = t.add("k", "B").unwrap();
        assert_eq!(
            t.ready_root(&b.id).unwrap(),
            other.join("accounts").join(&b.id).join("home")
        );
        assert_eq!(t.grantable_root(&b.id), None);
        // A home that is not the data folder's parent is not taken.
        let (elsewhere, third) = node("elsewhere");
        let u = AccountStore::in_node(&third, Some(&h));
        let c = u.add("k", "C").unwrap();
        assert_eq!(u.grantable_root(&c.id), None);
        for home in [&h, &inside, &elsewhere] {
            let _ = std::fs::remove_dir_all(home);
        }
    }

    /// Everything below `h`'s two account places, sorted.
    fn held_in(h: &Path) -> Vec<String> {
        fn go(p: &Path, top: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                let path = e.path();
                let name = path.strip_prefix(top).unwrap().to_string_lossy();
                out.push(name.replace('\\', "/"));
                go(&path, top, out);
            }
        }
        let mut out = Vec::new();
        go(&h.join("accounts"), &h.join("accounts"), &mut out);
        out.sort();
        out
    }

    /// A node with one signed-in account `a`: its store, home, account and folder.
    fn signed_in(name: &str) -> (PathBuf, AccountStore, Account, PathBuf) {
        let (h, data) = node(name);
        let s = AccountStore::in_node(&data, Some(&h));
        let a = s.add("k", "A").unwrap();
        let root = s.ready_root(&a.id).unwrap();
        for f in ["a-settings", "login", "z-history"] {
            std::fs::write(root.join(f), "x").unwrap();
        }
        (h, s, a, root)
    }

    /// t-19520: a folder that cannot be moved aside leaves the account whole and listed; once it can, the same removal goes through.
    /// Windows: a program has a file in it open. Linux and macOS: no right to change the folder the accounts lie in.
    #[test]
    fn an_account_whose_folder_cannot_move_stays_whole_and_listed() {
        let (h, s, a, root) = signed_in("t19520-held");
        let before = held_in(&h);
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            let mut o = std::fs::OpenOptions::new();
            o.read(true).share_mode(3).open(root.join("login")).unwrap()
        };
        #[cfg(unix)]
        let mode = |m| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(h.join("accounts"), std::fs::Permissions::from_mode(m))
                .unwrap()
        };
        #[cfg(unix)]
        mode(0o500);
        let refused = s.remove(&a.id);
        let (now, listed) = (held_in(&h), s.list().unwrap());
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        mode(0o700);
        assert_eq!(refused, Err(AccountError::Held));
        assert_eq!((now, listed), (before, vec![a.clone()]));
        assert_eq!(s.ready_root(&a.id), Some(root));
        assert_eq!(s.remove(&a.id).unwrap(), a);
        assert!(held_in(&h).is_empty() && s.list().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// t-19520: files that do not go once the account is removed are said, stay aside under its own name, and go at a later start.
    #[cfg(unix)]
    #[test]
    fn files_that_do_not_go_stay_aside_and_go_at_a_later_start() {
        use std::os::unix::fs::PermissionsExt;
        let (h, s, a, root) = signed_in("t19520-rights");
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/login"), "x").unwrap();
        std::fs::set_permissions(root.join("sub"), std::fs::Permissions::from_mode(0o500)).unwrap();
        assert_eq!(s.remove(&a.id), Err(AccountError::Left));
        assert!(s.list().unwrap().is_empty());
        let aside = h.join("accounts").join(format!("{REMOVING}{}", a.id));
        assert!(aside.join("home/sub/login").exists());
        assert_eq!(s.nobodys(), vec![aside.clone()]);
        s.finish_removals();
        assert!(aside.exists());
        // A folder nobody may look into is said too: it may hold a login.
        let home = |m| {
            std::fs::set_permissions(aside.join("home"), std::fs::Permissions::from_mode(m))
                .unwrap()
        };
        home(0o000);
        let said = s.nobodys();
        home(0o700);
        assert_eq!(said, vec![aside.clone()]);
        std::fs::set_permissions(
            aside.join("home/sub"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        s.finish_removals();
        assert!(held_in(&h).is_empty() && s.nobodys().is_empty());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// t-19520: a stop between the steps. Before the index was written the account is put back whole; after it, its folder goes.
    #[test]
    fn a_removal_cut_short_is_undone_or_ended_at_the_next_start() {
        let (h, s, a, root) = signed_in("t19520-cut");
        let whole = held_in(&h);
        let own = h.join("accounts").join(&a.id);
        let aside = h.join("accounts").join(format!("{REMOVING}{}", a.id));
        std::fs::rename(&own, &aside).unwrap();
        assert_eq!(s.ready_root(&a.id), None);
        s.finish_removals();
        assert_eq!((held_in(&h), s.ready_root(&a.id)), (whole, Some(root)));
        std::fs::rename(&own, &aside).unwrap();
        std::fs::write(s.index_path(), "").unwrap();
        s.finish_removals();
        assert!(held_in(&h).is_empty());
        // A node that started between the two steps gave the folder its name back: the removal still takes it.
        std::fs::create_dir_all(own.join("home")).unwrap();
        std::fs::write(own.join("home/login"), "x").unwrap();
        assert!(s.files_go(&a.id));
        assert!(held_in(&h).is_empty());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// t-19520: what nodes before this one left: the account forgotten and removed by the node's own record, its login still here. It
    /// goes. The same folder without that record, a name that only looks like one, and everything while the index is gone or still holds
    /// the id in a line this node does not read, stay.
    #[test]
    fn a_login_an_older_node_left_goes_only_by_the_nodes_own_record() {
        let (h, s, a, _) = signed_in("t19520-older");
        let b = s.add("k", "B").unwrap();
        std::fs::write(s.root(&b.id).join("login"), "x").unwrap();
        let odd = h.join("accounts/acct-notes");
        std::fs::create_dir_all(&odd).unwrap();
        // As such a node left `a`: out of the index, its removal written down.
        std::fs::write(s.index_path(), "").unwrap();
        s.audit("remove", &a.id, "k", "done");
        s.audit("remove", &b.id, "k", "refused");
        let all = held_in(&h);
        let index = std::fs::read(s.index_path()).unwrap();
        std::fs::remove_file(s.index_path()).unwrap();
        s.finish_removals();
        std::fs::write(s.index_path(), format!("account2 {} k new\n", a.id)).unwrap();
        s.finish_removals();
        assert_eq!(held_in(&h), all);
        std::fs::write(s.index_path(), index).unwrap();
        s.finish_removals();
        let places = h.join("accounts");
        assert!(!places.join(&a.id).exists() && odd.exists());
        assert_eq!(s.nobodys(), vec![places.join(&b.id)]);
        let _ = std::fs::remove_dir_all(&h);
    }

    /// Point 4: folders made inside the data move beside it, except one a run may use (it keeps its old place, and is not granted),
    /// which moves at a later call. Each move is in the record.
    #[test]
    fn folders_move_beside_the_data_unless_a_run_uses_them() {
        let (h, data) = node("move");
        let old = AccountStore::in_data(&data);
        let (a, b) = (old.add("k", "A").unwrap(), old.add("k", "B").unwrap());
        std::fs::write(old.root(&a.id).join("settings.json"), "{}").unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        // Before the move the old folders are still the accounts' own.
        assert_eq!(
            s.root(&a.id),
            data.join("accounts").join(&a.id).join("home")
        );
        let busy = b.id.clone();
        let out = s.migrate(&|acc| acc.id == busy);
        assert_eq!(out, vec![(a.id.clone(), "moved"), (b.id.clone(), "in_use")]);
        assert_eq!(
            std::fs::read_to_string(s.root(&a.id).join("settings.json")).unwrap(),
            "{}"
        );
        assert!(s.grantable_root(&a.id).is_some() && !data.join("accounts").join(&a.id).exists());
        assert_eq!(
            s.root(&b.id),
            data.join("accounts").join(&b.id).join("home")
        );
        assert_eq!(s.grantable_root(&b.id), None);
        assert_eq!(
            s.migrate_only(&b.id, &|_| false),
            vec![(b.id.clone(), "moved")]
        );
        assert!(s.grantable_root(&b.id).is_some());
        let log = std::fs::read_to_string(data.join("accounts/audit.log")).unwrap();
        assert!(log.contains(&format!("account_move {} kind=k moved", a.id)));
        assert!(log.contains(&format!("account_move {} kind=k in_use", b.id)));
        // Removing an account takes its folder wherever it is.
        s.remove(&a.id).unwrap();
        assert!(!h.join("accounts").join(&a.id).exists());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// Point 4: a move a crash cut short (its journal written, a part copied, the old folder whole) is done again from the start.
    #[test]
    fn a_move_cut_short_is_finished_at_the_next_start() {
        let (h, data) = node("crash");
        let old = AccountStore::in_data(&data);
        let a = old.add("k", "A").unwrap();
        std::fs::write(old.root(&a.id).join("login"), "token-file").unwrap();
        // The state a crash in the middle of an older node's copy leaves: nothing the old folder has not, a file half written.
        std::fs::write(data.join("accounts").join(MOVING), &a.id).unwrap();
        std::fs::create_dir_all(h.join("accounts").join(&a.id).join("home")).unwrap();
        std::fs::write(h.join("accounts").join(&a.id).join("home/login"), "tok").unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        assert_eq!(s.migrate(&|_| false), vec![(a.id.clone(), "moved")]);
        let root = s.grantable_root(&a.id).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("login")).unwrap(),
            "token-file"
        );
        assert!(!data.join("accounts").join(MOVING).exists());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F517904: a copy to another file system whose old folder cannot be removed whole keeps the copy: the old one has lost files by then.
    /// The rest of the old folder goes at a later look.
    #[cfg(unix)]
    #[test]
    fn an_account_moved_to_another_file_system_never_loses_its_copy() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let (h, data) = node("devices");
        // A folder on another file system, where this machine has one.
        let far = PathBuf::from(format!("/dev/shm/agora-accounts-{}", std::process::id()));
        let device = |p: &Path| std::fs::metadata(p).unwrap().dev();
        if std::fs::create_dir(&far).is_err() || device(&far) == device(&h) {
            let _ = std::fs::remove_dir(&far);
            let _ = std::fs::remove_dir_all(&h);
            eprintln!("nothing tried: no second file system at /dev/shm");
            return;
        }
        let a = AccountStore::in_data(&data).add("k", "A").unwrap();
        // What a data folder on a mount of its own gives.
        let s = AccountStore {
            dir: data.join("accounts"),
            homes: Some(far.join("accounts")),
        };
        let old = data.join("accounts").join(&a.id).join("home");
        std::fs::create_dir_all(old.join("kept")).unwrap();
        // Enough files that some are removed before the folder that cannot be emptied, whatever the order.
        let mut files: Vec<String> = (0..40).map(|n| format!("login-{n}")).collect();
        files.push("kept/file".into());
        for f in &files {
            std::fs::write(old.join(f), f).unwrap();
        }
        let mode = |m| {
            let kept = old.join("kept");
            std::fs::set_permissions(kept, std::fs::Permissions::from_mode(m)).unwrap();
        };
        mode(0o500);
        // Which of the files the account has now.
        let lost = || -> Vec<&String> {
            let root = s.root(&a.id);
            files
                .iter()
                .filter(|f| std::fs::read_to_string(root.join(f)).ok().as_ref() != Some(*f))
                .collect()
        };
        s.migrate(&|_| false);
        let first = lost();
        mode(0o700);
        s.migrate(&|_| false);
        let (then, left) = (lost(), old.exists());
        let _ = std::fs::remove_dir_all(&far);
        let _ = std::fs::remove_dir_all(&h);
        assert!(first.is_empty(), "lost: {first:?}");
        assert!(then.is_empty(), "lost later: {then:?}");
        assert!(!left, "the rest of the old folder stayed");
    }

    /// F517904: a crash while the old folder was being removed: the whole copy stays, the rest of the old one goes.
    #[test]
    fn a_move_cut_short_after_its_copy_keeps_the_copy() {
        let (h, data) = node("copied");
        let a = AccountStore::in_data(&data).add("k", "A").unwrap();
        let new = h.join("accounts").join(&a.id).join("home");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("login"), "whole").unwrap();
        std::fs::write(
            data.join("accounts").join(format!("{MOVING}-{}", a.id)),
            COPIED,
        )
        .unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        assert!(s.migrate(&|_| false).is_empty());
        let root = s.grantable_root(&a.id).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("login")).unwrap(),
            "whole"
        );
        assert!(!data.join("accounts").join(&a.id).exists());
        assert!(!s.journal(&a.id).exists());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F517904: an older node was stopped while it removed the old folder: its journal is the id alone, and the new folder has what the
    /// old one lost. The copy stays.
    #[test]
    fn a_removal_an_older_node_left_halfway_keeps_the_copy() {
        let (h, data) = node("older");
        let a = AccountStore::in_data(&data).add("k", "A").unwrap();
        let old = data.join("accounts").join(&a.id).join("home");
        let new = h.join("accounts").join(&a.id).join("home");
        for d in [&old, &new] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
            std::fs::write(d.join("settings"), "s").unwrap();
        }
        // Only the copy has the login: the old one is already gone.
        std::fs::write(new.join("sub/login"), "whole").unwrap();
        std::fs::write(data.join("accounts").join(MOVING), &a.id).unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        assert!(s.migrate(&|_| false).is_empty());
        let root = s.grantable_root(&a.id).unwrap();
        let login = std::fs::read_to_string(root.join("sub/login"));
        assert_eq!(login.unwrap(), "whole");
        assert!(!old.exists() && !data.join("accounts").join(MOVING).exists());
        assert!(!s.journal(&a.id).exists());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F517904: a rest of the old folder that cannot be removed keeps its account's journal, however often it is tried, and does not hold
    /// up another account's move; once it can go, the account is as any other.
    #[cfg(unix)]
    #[test]
    fn a_rest_that_does_not_go_is_tried_again_and_holds_up_no_other_account() {
        use std::os::unix::fs::PermissionsExt;
        let (h, data) = node("rest");
        let store = AccountStore::in_data(&data);
        let (a, b) = (store.add("k", "A").unwrap(), store.add("k", "B").unwrap());
        let s = AccountStore::in_node(&data, Some(&h));
        // As a whole copy leaves it, the old folder refusing to go.
        let old = data.join("accounts").join(&a.id).join("home");
        let new = h.join("accounts").join(&a.id).join("home");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("login"), "whole").unwrap();
        std::fs::write(old.join("stuck"), "x").unwrap();
        std::fs::write(s.journal(&a.id), COPIED).unwrap();
        let mode = |m| {
            std::fs::set_permissions(&old, std::fs::Permissions::from_mode(m)).unwrap();
        };
        mode(0o500);
        let first = s.migrate(&|_| false);
        let second = s.migrate(&|_| false);
        let (root, grantable) = (s.root(&a.id), s.grantable_root(&a.id));
        mode(0o700);
        assert_eq!(
            first,
            vec![(a.id.clone(), "failed"), (b.id.clone(), "moved")]
        );
        assert_eq!(second, vec![(a.id.clone(), "failed")]);
        assert_eq!((root, grantable), (new.clone(), None));
        assert!(s.migrate(&|_| false).is_empty());
        assert!(s.grantable_root(&a.id).is_some() && !s.journal(&a.id).exists());
        assert_eq!(std::fs::read_to_string(new.join("login")).unwrap(), "whole");
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F517904: while a copy is not known to be whole, the old folder is the account's, also for a launch.
    #[test]
    fn a_half_made_copy_is_not_the_accounts_folder() {
        let (h, data) = node("half");
        let a = AccountStore::in_data(&data).add("k", "A").unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        std::fs::create_dir_all(h.join("accounts").join(&a.id).join("home")).unwrap();
        std::fs::write(s.journal(&a.id), COPYING).unwrap();
        let old = data.join("accounts").join(&a.id).join("home");
        assert_eq!(s.root(&a.id), old);
        assert_eq!(s.migrate(&|_| false), vec![(a.id.clone(), "moved")]);
        assert!(s.grantable_root(&a.id).is_some());
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F517907: with a session ledger that cannot be read, a kept run may use any account: none is moved from under it.
    #[test]
    fn a_ledger_that_cannot_be_read_leaves_every_account_in_its_place() {
        let (h, data) = node("ledger");
        let a = AccountStore::in_data(&data).add("k", "A").unwrap();
        let s = AccountStore::in_node(&data, Some(&h));
        let ledger = data
            .join(crate::ledger::LEDGER_DIR)
            .join(crate::ledger::LEDGER_FILE);
        std::fs::create_dir_all(&ledger).unwrap();
        let out = s.migrate(&|a| kept_run_uses(&data, a));
        assert_eq!(out, vec![(a.id.clone(), "in_use")]);
        std::fs::remove_dir(&ledger).unwrap();
        let out = s.migrate(&|a| kept_run_uses(&data, a));
        assert_eq!(out, vec![(a.id.clone(), "moved")]);
        let _ = std::fs::remove_dir_all(&h);
    }

    /// Point 3: an account remembers the strictest confinement it ran under, an unconfined launch records nothing, `trust` forgets it,
    /// and the line goes with the account.
    #[test]
    fn an_account_is_held_to_the_strictest_confinement_until_trusted() {
        use crate::sandbox::Level;
        let (h, data) = node("strict");
        let s = AccountStore::in_node(&data, Some(&h));
        let a = s.add("k", "A").unwrap();
        assert_eq!(s.strictest(&a.id).unwrap(), None);
        s.hold_to(&a.id, Level::Off).unwrap();
        assert_eq!(s.strictest(&a.id).unwrap(), None);
        s.hold_to(&a.id, Level::Worktree).unwrap();
        s.hold_to(&a.id, Level::WorktreeOffline).unwrap();
        s.hold_to(&a.id, Level::Worktree).unwrap();
        assert_eq!(s.strictest(&a.id).unwrap(), Some(Level::WorktreeOffline));
        // Read back by another store over the same files (the CLI).
        assert_eq!(
            AccountStore::in_data(&data).strictest(&a.id).unwrap(),
            Some(Level::WorktreeOffline)
        );
        assert_eq!(s.trust(&a.id).unwrap(), a);
        assert_eq!(s.strictest(&a.id).unwrap(), None);
        assert_eq!(
            s.trust("acct-ffffffffffffffff"),
            Err(AccountError::NotFound)
        );
        s.hold_to(&a.id, Level::Worktree).unwrap();
        s.remove(&a.id).unwrap();
        assert!(!std::fs::read_to_string(data.join("accounts/index"))
            .unwrap()
            .contains("strict"));
        // A hand-made line naming no account, or a level that is not a confinement, is dropped.
        std::fs::write(
            data.join("accounts/index"),
            "account acct-0011223344556677 k A\nstrict acct-0011223344556677 off\nstrict acct-ffffffffffffffff worktree\n",
        )
        .unwrap();
        assert_eq!(s.strictest("acct-0011223344556677").unwrap(), None);
        let log = std::fs::read_to_string(data.join("accounts/audit.log")).unwrap();
        assert!(log.contains(&format!("trust {} kind=k done", a.id)));
        let _ = std::fs::remove_dir_all(&h);
    }

    /// Point 4: a run the ledger keeps uses its own account, none, or (written by an older node) any account of its kind.
    #[test]
    fn the_ledger_says_which_accounts_a_run_may_use() {
        let acct = Account {
            id: "acct-0011223344556677".into(),
            kind: "k".into(),
            label: "A".into(),
        };
        let entry = |kind: &str, account: Option<&str>| crate::ledger::Entry {
            kind: kind.into(),
            account: account.map(String::from),
            ..Default::default()
        };
        assert!(ledger_uses(
            &[entry("k", Some("acct-0011223344556677"))],
            &acct
        ));
        assert!(!ledger_uses(&[entry("k", Some(""))], &acct));
        assert!(!ledger_uses(
            &[entry("k", Some("acct-ffffffffffffffff"))],
            &acct
        ));
        assert!(ledger_uses(&[entry("k", None)], &acct));
        assert!(!ledger_uses(&[entry("other", None)], &acct));
        assert!(!ledger_uses(&[], &acct));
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

    #[test]
    fn f481_status_duration_max_no_panic() {
        let d = std::env::temp_dir().join(format!("agora-f481-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let _ = status(
            &["/bin/true".into()],
            "FAKE_HOME",
            &d,
            &[],
            std::time::Duration::MAX,
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
