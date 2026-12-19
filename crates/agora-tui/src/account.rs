//! ADR-0134 decision 4 (M3.10, t-6790): which of the machine's accounts a start uses, asked in the terminal client as the web window's
//! start asks it (`apps/web/src/components/AccountPick.tsx`). Pure: the entries, what a key does, the lines. The caller lists the
//! machine's accounts for the kind (`AgentAccounts`, signed), asks with its dialog, signs the answer with the launch
//! (`device::Device::authorize_launch_with_account`, `directory-action-v5`) and sends it in `AgentLaunch.account_id`.
//!
//! Nothing is asked when the machine has no account for the kind: the start is the start of before. Otherwise the first entry is what
//! the start did before ("This machine's choice", or "The tool's own sign-in" when the machine chose none) and sends nothing, so Enter
//! keeps it; then each account, with what its check last said; then "The tool's own sign-in" (`none`) when the machine chose an account
//! for the kind. Nothing here names a folder or a login: the machine gives an opaque id, the owner's label, a status and whether the
//! kind starts with it.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{AccountStatus, AgentAccount};

use crate::render::{plain, Text};

/// What `AgentLaunch.account_id` sends for the tool's own sign-in even when the machine chose an account for the kind.
pub const NONE: &str = "none";
/// The most accounts taken from an answer, as the machine sends at most.
pub const MAX_ACCOUNTS: usize = 64;
/// The longest label shown, in characters.
pub const MAX_LABEL: usize = 64;
/// Entries on one page after the first: keys 2 to 9.
pub const PAGE: usize = 8;

/// An account id as a machine gives it: `acct-` and 16 lowercase hex digits.
pub fn is_account_id(s: &str) -> bool {
    s.strip_prefix("acct-").is_some_and(|hex| {
        hex.len() == 16
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// One account of the kind, as it can be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub status: AccountStatus,
    /// The kind starts with it when a start names none (`agora node account use`).
    pub chosen: bool,
}

/// The rows of an `AgentAccountsResult` for `kind`: only well-formed ids of that kind, each once, at most [`MAX_ACCOUNTS`], labels made
/// plain and cut to [`MAX_LABEL`] characters (the id when nothing is left).
pub fn rows_of(kind: &str, list: Vec<AgentAccount>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for a in list {
        if out.len() >= MAX_ACCOUNTS
            || !is_account_id(&a.id)
            || a.kind != kind
            || out.iter().any(|r| r.id == a.id)
        {
            continue;
        }
        let label: String = plain(&a.label).chars().take(MAX_LABEL).collect();
        let label = if label.trim().is_empty() {
            a.id.clone()
        } else {
            label
        };
        out.push(Row {
            status: AccountStatus::try_from(a.status).unwrap_or(AccountStatus::Unknown),
            id: a.id,
            label,
            chosen: a.chosen,
        });
    }
    out
}

/// What the account question does after a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Ask again (draw [`Question::lines`]).
    Ask,
    /// What to send as `AgentLaunch.account_id`: empty (the machine's choice, as before), an account id, or [`NONE`].
    Done(String),
    /// Esc: no start.
    Cancelled,
}

const ESC: u8 = 0x1b;
const CTRL_C: u8 = 3;

/// The start's account question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    rows: Vec<Row>,
    page: usize,
    /// The code of a list that could not be had: said, and only the machine's choice is offered.
    failed: Option<String>,
}

impl Question {
    /// `None` when the machine has no account for the kind: nothing is asked and nothing is sent. A list that could not be had
    /// (`failed`, its code) is said, and only the machine's choice is offered (as the window's start does).
    pub fn new(rows: Vec<Row>, failed: Option<String>) -> Option<Self> {
        (!rows.is_empty() || failed.is_some()).then_some(Self {
            rows,
            page: 0,
            failed,
        })
    }

    fn chosen(&self) -> Option<&Row> {
        self.rows.iter().find(|r| r.chosen)
    }

    /// The entries after the first, in order: each account (its id), then the tool's own sign-in when the machine chose an account.
    fn rest(&self) -> Vec<String> {
        let mut out: Vec<String> = self.rows.iter().map(|r| r.id.clone()).collect();
        if self.chosen().is_some() {
            out.push(NONE.to_string());
        }
        out
    }

    fn pages(&self) -> usize {
        self.rest().len().div_ceil(PAGE).max(1)
    }

    /// One key, as the dialog reads it (a byte; Enter is `\r` or `\n`, Esc 0x1b).
    pub fn key(&mut self, k: u8) -> Step {
        match k {
            ESC | CTRL_C | b'q' => Step::Cancelled,
            b'\r' | b'\n' | b'1' => Step::Done(String::new()),
            b'2'..=b'9' => {
                let i = self.page * PAGE + usize::from(k - b'2');
                match self.rest().get(i) {
                    Some(v) => Step::Done(v.clone()),
                    None => Step::Ask,
                }
            }
            b'n' if self.pages() > 1 => {
                self.page = (self.page + 1) % self.pages();
                Step::Ask
            }
            _ => Step::Ask,
        }
    }

    fn status(s: AccountStatus, t: Text<'_>) -> String {
        match s {
            AccountStatus::Ready => t(key!("tui-start-account-status-ready"), &[]),
            AccountStatus::NeedsLogin => t(key!("tui-start-account-status-needs-login"), &[]),
            AccountStatus::Unavailable => t(key!("tui-start-account-status-unavailable"), &[]),
            AccountStatus::Unknown | AccountStatus::Unspecified => {
                t(key!("tui-start-account-status-unknown"), &[])
            }
        }
    }

    /// The question as lines: what Enter keeps, then the entries of this page by number.
    pub fn lines(&self, t: Text<'_>) -> Vec<String> {
        let first = match self.chosen() {
            Some(c) => t(
                key!("tui-start-account-machine"),
                &[("label", Arg::Str(c.label.clone()))],
            ),
            // The list could not be had: whatever the machine chose for the kind, unknown here.
            None if self.failed.is_some() => t(key!("tui-start-account-machine-unknown"), &[]),
            None => t(key!("tui-start-account-own"), &[]),
        };
        let mut out = vec![t(key!("tui-start-account-pick"), &[])];
        if let Some(code) = &self.failed {
            out.push(t(
                key!("tui-start-account-failed"),
                &[("code", Arg::Str(plain(code)))],
            ));
        }
        out.extend([
            String::new(),
            t(
                key!("tui-start-item"),
                &[("n", Arg::Num(1)), ("name", Arg::Str(first))],
            ),
        ]);
        for (i, v) in self
            .rest()
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let name = match self.rows.iter().find(|r| &r.id == v) {
                Some(r) => t(
                    key!("tui-start-account-row"),
                    &[
                        ("label", Arg::Str(r.label.clone())),
                        ("status", Arg::Str(Self::status(r.status, t))),
                    ],
                ),
                None => t(key!("tui-start-account-own"), &[]),
            };
            out.push(t(
                key!("tui-start-item"),
                &[("n", Arg::Num(i as i64 + 2)), ("name", Arg::Str(name))],
            ));
        }
        if self.pages() > 1 {
            out.push(t(
                key!("tui-start-settings-more"),
                &[
                    ("page", Arg::Num(self.page as i64 + 1)),
                    ("pages", Arg::Num(self.pages() as i64)),
                ],
            ));
        }
        // An account that may need signing in says how, on that machine (the window says the same).
        if let Some(r) = self
            .rows
            .iter()
            .find(|r| r.status == AccountStatus::NeedsLogin)
        {
            out.push(String::new());
            out.push(t(
                key!("tui-start-account-needs-login"),
                &[("id", Arg::Str(r.id.clone()))],
            ));
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn account(
        id: &str,
        kind: &str,
        label: &str,
        status: AccountStatus,
        chosen: bool,
    ) -> AgentAccount {
        AgentAccount {
            id: id.into(),
            kind: kind.into(),
            label: label.into(),
            status: status as i32,
            chosen,
        }
    }

    const A: &str = "acct-0123456789abcdef";
    const B: &str = "acct-fedcba9876543210";

    fn words(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            let v = match v {
                Arg::Str(s) => s.clone(),
                Arg::Num(n) => n.to_string(),
            };
            s.push_str(&format!(" {k}={v}"));
        }
        s
    }

    #[test]
    fn only_well_formed_accounts_of_the_kind_are_kept_once_with_plain_labels() {
        let rows = rows_of(
            "codex",
            vec![
                account(A, "codex", "Work\u{1b}[2J", AccountStatus::Ready, false),
                account(A, "codex", "again", AccountStatus::Ready, false),
                account(B, "claude-code", "Other kind", AccountStatus::Ready, false),
                account("acct-XYZ", "codex", "Bad id", AccountStatus::Ready, false),
                account(B, "codex", "   ", AccountStatus::NeedsLogin, true),
            ],
        );
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].label.contains('\u{1b}'), "{:?}", rows[0].label);
        assert_eq!(rows[1].label, B, "an empty label shows the id");
        assert_eq!(rows[1].status, AccountStatus::NeedsLogin);
        assert!(rows[1].chosen);
        assert!(rows_of("codex", Vec::new()).is_empty());
    }

    #[test]
    fn no_account_asks_nothing_and_enter_keeps_what_the_start_did_before() {
        assert_eq!(Question::new(Vec::new(), None), None);
        let rows = rows_of(
            "codex",
            vec![account(A, "codex", "Work", AccountStatus::Ready, false)],
        );
        let mut q = Question::new(rows, None).unwrap();
        assert_eq!(q.key(b'\r'), Step::Done(String::new()));
        assert_eq!(q.key(b'1'), Step::Done(String::new()));
        assert_eq!(q.key(b'2'), Step::Done(A.into()));
        // No account chosen by the machine: the own sign-in is the first entry, so it is not offered twice.
        assert_eq!(q.key(b'3'), Step::Ask);
        assert_eq!(q.key(0x1b), Step::Cancelled);
        assert_eq!(q.key(b'q'), Step::Cancelled);
        let lines = q.lines(&words);
        assert_eq!(lines[0], "tui-start-account-pick");
        assert!(lines[2].contains("tui-start-account-own"), "{lines:?}");
        assert!(
            lines[3].contains("label=Work") && lines[3].contains("tui-start-account-status-ready"),
            "{lines:?}"
        );
    }

    #[test]
    fn with_a_machine_choice_the_own_sign_in_is_offered_last_as_none() {
        let rows = rows_of(
            "codex",
            vec![
                account(A, "codex", "Work", AccountStatus::Ready, true),
                account(B, "codex", "Home", AccountStatus::NeedsLogin, false),
            ],
        );
        let mut q = Question::new(rows, None).unwrap();
        let lines = q.lines(&words);
        assert!(
            lines[2].contains("tui-start-account-machine") && lines[2].contains("label=Work"),
            "{lines:?}"
        );
        assert!(lines[5].contains("tui-start-account-own"), "{lines:?}");
        assert!(
            lines
                .iter()
                .any(|l| l.contains("tui-start-account-needs-login") && l.contains(B)),
            "{lines:?}"
        );
        assert_eq!(q.key(b'3'), Step::Done(B.into()));
        assert_eq!(q.key(b'4'), Step::Done(NONE.into()));
        assert_eq!(q.key(b'\n'), Step::Done(String::new()));
    }

    #[test]
    fn a_list_that_failed_is_said_and_offers_only_the_machine_s_choice() {
        let mut q = Question::new(Vec::new(), Some("auth.forbidden".into())).unwrap();
        let lines = q.lines(&words);
        assert!(
            lines[1].contains("tui-start-account-failed")
                && lines[1].contains("code=auth.forbidden"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("tui-start-account-machine-unknown")),
            "{lines:?}"
        );
        assert_eq!(q.key(b'2'), Step::Ask);
        assert_eq!(q.key(b'\r'), Step::Done(String::new()));
    }

    #[test]
    fn many_accounts_go_by_pages() {
        let list = (0..10)
            .map(|i| {
                account(
                    &format!("acct-{i:016x}"),
                    "codex",
                    &format!("A{i}"),
                    AccountStatus::Ready,
                    false,
                )
            })
            .collect();
        let mut q = Question::new(rows_of("codex", list), None).unwrap();
        assert!(q
            .lines(&words)
            .iter()
            .any(|l| l.contains("tui-start-settings-more")));
        assert_eq!(q.key(b'n'), Step::Ask);
        assert_eq!(q.key(b'2'), Step::Done(format!("acct-{:016x}", 8)));
        assert_eq!(q.key(b'4'), Step::Ask, "past the last entry");
    }
}
