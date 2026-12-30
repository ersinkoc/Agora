//! Team mode (ADR-0049): the people who use a hub and what each may do. A hub with no users is one owner's, as before; a session
//! with no user is the owner's. Roles are the hub's own limit on its clients; a node still trusts device keys, not roles (ADR-0020).

use rusqlite::{params, OptionalExtension};

use crate::audit::Changed;
use crate::store::{SqliteStore, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// Reads only: no commands, no input, no approvals.
    Viewer,
    /// Works in projects: starts and stops agents, types, approves.
    Member,
    /// Everything, and manages users.
    Owner,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Self::Owner),
            "member" => Some(Self::Member),
            "viewer" => Some(Self::Viewer),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
            Self::Viewer => "viewer",
        }
    }
}

/// The stored key of the session a request came in on: its token's hash, as `sessions` keeps it (ADR-0203). It says which sign-in a
/// device was registered on. It stays in the hub: printed, it says nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionKey(Vec<u8>);

impl SessionKey {
    pub(crate) fn new(token_hash: &[u8]) -> Self {
        Self(token_hash.to_vec())
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionKey(..)")
    }
}

/// Whose connection this is and what they may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub role: Role,
    /// The person's id; `owner` for a session that names nobody.
    pub user: String,
    /// The projects (`node/project`) this person may see and work in; `None` means all of them (the owner).
    pub projects: Option<std::collections::BTreeSet<String>>,
    /// The session's short id for the audit trail ([`crate::audit::session_id`]); `""` when there is no session (L16).
    pub session: String,
    /// The session itself, for what the hub keeps about it (ADR-0203). `None` only where no row of `sessions` stands behind the
    /// connection: the hub machine's own token file, and tests that ask for no token.
    pub session_key: Option<SessionKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: Role,
}

pub struct Users<'a> {
    store: &'a SqliteStore,
    audit_missing: Option<&'a dyn Fn()>,
}

fn db(e: rusqlite::Error) -> StoreError {
    StoreError(e.to_string())
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl<'a> Users<'a> {
    pub fn new(store: &'a SqliteStore) -> Self {
        Self {
            store,
            audit_missing: None,
        }
    }

    pub fn on_missing_audit(mut self, notice: &'a dyn Fn()) -> Self {
        self.audit_missing = Some(notice);
        self
    }

    /// Makes `change` and writes its row in the same transaction ([`crate::audit::Audit::owner_change`]).
    fn change<T>(
        &self,
        at_ms: u64,
        action: &str,
        change: impl Fn(&rusqlite::Transaction<'_>) -> Result<(T, Option<Changed>), StoreError>,
    ) -> Result<T, StoreError> {
        crate::audit::Audit::new(self.store).owner_change(at_ms, action, self.audit_missing, change)
    }

    /// Adds a person. The name is what people see; the id (a slug of it, made unique) is what sessions refer to.
    pub fn add(&self, name: &str, role: Role, now_ms: u64) -> Result<User, StoreError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err(StoreError("a name is 1 to 64 characters".into()));
        }
        let base: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let base = base.trim_matches('-').to_string();
        let base = if base.is_empty() {
            "user".to_string()
        } else {
            base
        };
        self.change(now_ms, "user.add", |tx| {
            // The ids the hub itself writes (`owner` for the owner's sessions and audit rows, `hub` for the shared board) are never a person's.
            let reserved = |id: &str| matches!(id, "owner" | "hub");
            // The devices a removed person registered stay listed under their id (the owner may still revoke them, ADR-0061), so that id
            // is never given to someone else: the new person would get them as theirs, and machines would be offered them (audit F910).
            // Nor is one with rows a person's settings or plugin grants left behind (removing a person deletes them; a database from
            // another build, or one edited by hand, may still hold some): a new person never inherits another's themes or grants.
            let mut id = base.clone();
            let mut n = 1;
            while reserved(&id)
                || tx
                    .query_row(
                        "SELECT 1 FROM users WHERE id = ?1
                     UNION ALL SELECT 1 FROM grants WHERE user_id = ?1
                     UNION ALL SELECT 1 FROM user_devices WHERE user_id = ?1
                     UNION ALL SELECT 1 FROM user_settings WHERE user_id = ?1
                     UNION ALL SELECT 1 FROM user_settings_tags WHERE user_id = ?1
                     UNION ALL SELECT 1 FROM plugin_grants WHERE user_id = ?1 LIMIT 1",
                        [&id],
                        |_| Ok(()),
                    )
                    .optional()
                    .map_err(db)?
                    .is_some()
            {
                n += 1;
                id = format!("{base}-{n}");
            }
            tx.execute(
                "INSERT INTO users (id, name, role, created_ms) VALUES (?1, ?2, ?3, ?4)",
                params![id, name, role.as_str(), to_i64(now_ms)],
            )
            .map_err(db)?;
            let row = Changed {
                target: id.clone(),
                outcome: role.as_str(),
                takes_away: false,
            };
            let user = User {
                id,
                name: name.into(),
                role,
            };
            Ok((user, Some(row)))
        })
    }

    /// Whether the hub has any person at all, whatever the role: a row whose role this build cannot read counts too (it is left out
    /// of [`list`](Self::list)), so the hub is never taken for a solo one by mistake.
    pub fn any(&self) -> Result<bool, StoreError> {
        let conn = self.store.lock()?;
        conn.query_row("SELECT 1 FROM users LIMIT 1", [], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
            .map_err(db)
    }

    pub fn list(&self) -> Result<Vec<User>, StoreError> {
        let conn = self.store.lock()?;
        let mut st = conn
            .prepare("SELECT id, name, role FROM users ORDER BY created_ms, id")
            .map_err(db)?;
        let rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, role) = row.map_err(db)?;
            if let Some(role) = Role::parse(&role) {
                out.push(User { id, name, role });
            }
        }
        Ok(out)
    }

    /// Changes a role. Sessions are kept: the hub asks for the role on every command, and ends an open connection whose role or
    /// grants changed when it next checks (once a second, `server::serve_client_as`), so a demotion cannot wait for a session to expire.
    pub fn set_role(&self, id: &str, role: Role) -> Result<bool, StoreError> {
        let rank = |r: Role| match r {
            Role::Viewer => 0,
            Role::Member => 1,
            Role::Owner => 2,
        };
        self.change(crate::server::now_ms(), "user.role", |tx| {
            let before: Option<String> = tx
                .query_row("SELECT role FROM users WHERE id = ?1", [id], |r| r.get(0))
                .optional()
                .map_err(db)?;
            let Some(before) = before else {
                return Ok((false, None));
            };
            tx.execute(
                "UPDATE users SET role = ?2 WHERE id = ?1",
                params![id, role.as_str()],
            )
            .map_err(db)?;
            let row = Changed {
                target: id.to_string(),
                outcome: role.as_str(),
                takes_away: Role::parse(&before).is_some_and(|b| rank(role) < rank(b)),
            };
            Ok((true, Some(row)))
        })
    }

    /// t-15547: a one-time sign-in code for the person `id`, with its row in the activity log (the person, never the code): whoever holds
    /// the code signs in as them, so none is made without the row. `None` when there is no such person.
    pub fn sign_in_code(&self, id: &str, now_ms: u64) -> Result<Option<String>, StoreError> {
        let code = crate::enroll::new_code()?;
        let made = self.change(now_ms, "user.code", |tx| {
            let known = tx
                .query_row("SELECT 1 FROM users WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map_err(db)?
                .is_some();
            if !known {
                return Ok((false, None));
            }
            crate::signin::keep_code(tx, &code, Some(id), now_ms).map_err(db)?;
            let row = Changed {
                target: id.to_string(),
                outcome: "ok",
                takes_away: false,
            };
            Ok((true, Some(row)))
        })?;
        Ok(made.then_some(code))
    }

    /// Removes a person and every session and unused sign-in code of theirs.
    pub fn remove(&self, id: &str) -> Result<bool, StoreError> {
        self.change(crate::server::now_ms(), "user.remove", |tx| {
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])
                .map_err(db)?;
            crate::signin::drop_ended_pairs(tx).map_err(db)?;
            tx.execute("DELETE FROM signin_codes WHERE user_id = ?1", [id])
                .map_err(db)?;
            tx.execute("DELETE FROM grants WHERE user_id = ?1", [id])
                .map_err(db)?;
            tx.execute("DELETE FROM passkeys WHERE user_id = ?1", [id])
                .map_err(db)?;
            // ADR-0114: what this person allowed plugins to see goes with them.
            tx.execute("DELETE FROM plugin_grants WHERE user_id = ?1", [id])
                .map_err(db)?;
            // ADR-0113 decision 6: and their own settings values (their themes, packs and theme choice).
            tx.execute("DELETE FROM user_settings WHERE user_id = ?1", [id])
                .map_err(db)?;
            tx.execute("DELETE FROM user_settings_tags WHERE user_id = ?1", [id])
                .map_err(db)?;
            // ADR-0088 Amendment A point 7: and that they started an agent, so a later person of this name is not told of its ports.
            tx.execute(
                "DELETE FROM settings WHERE key GLOB ?1 AND CASE WHEN json_valid(CAST(value AS TEXT)) THEN json_extract(CAST(value AS TEXT), '$.user') END = ?2",
                params![format!("{}*", crate::hub::STARTER_PREFIX), id],
            )
            .map_err(db)?;
            let n = tx
                .execute("DELETE FROM users WHERE id = ?1", [id])
                .map_err(db)?;
            let row = (n > 0).then(|| Changed {
                target: id.to_string(),
                outcome: "ok",
                takes_away: true,
            });
            Ok((n > 0, row))
        })
    }

    /// Who holds this session token and what they may do: the owner when the session names no person, nothing when the person is gone.
    pub fn access_of_session(&self, token_hash: &[u8]) -> Option<Access> {
        let conn = self.store.lock().ok()?;
        let tx = conn.unchecked_transaction().ok()?;
        Self::access_of_session_in(&tx, token_hash)
    }

    pub(crate) fn access_of_session_in(
        conn: &rusqlite::Connection,
        token_hash: &[u8],
    ) -> Option<Access> {
        let user: Option<Option<String>> = conn
            .query_row(
                "SELECT user_id FROM sessions WHERE token_hash = ?1",
                [token_hash],
                |r| r.get(0),
            )
            .optional()
            .ok()?;
        match user? {
            None => Some(Access {
                role: Role::Owner,
                user: "owner".into(),
                projects: None,
                session: crate::audit::session_id(token_hash),
                session_key: Some(SessionKey::new(token_hash)),
            }),
            Some(id) => {
                let role: String = conn
                    .query_row("SELECT role FROM users WHERE id = ?1", [&id], |r| r.get(0))
                    .optional()
                    .ok()??;
                let role = Role::parse(&role)?;
                let projects = if role == Role::Owner {
                    None
                } else {
                    let mut st = conn
                        .prepare("SELECT node, project FROM grants WHERE user_id = ?1")
                        .ok()?;
                    let rows = st
                        .query_map([&id], |r| {
                            Ok(grant_key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?))
                        })
                        .ok()?;
                    Some(rows.filter_map(Result::ok).collect())
                };
                Some(Access {
                    role,
                    user: id,
                    projects,
                    session: crate::audit::session_id(token_hash),
                    session_key: Some(SessionKey::new(token_hash)),
                })
            }
        }
    }

    /// Lets a person see and work in a project of a machine. ADR-0115: the project is stored folded, so a later revoke in either case
    /// of a GitHub, GitLab, Bitbucket or Codeberg path finds it.
    pub fn grant(&self, id: &str, node: &str, project: &str) -> Result<bool, StoreError> {
        let project = agora_core::fold_project_id(project);
        let project = project.as_ref();
        self.change(crate::server::now_ms(), "user.grant", |tx| {
            let known = tx
                .query_row("SELECT 1 FROM users WHERE id = ?1", [id], |_| Ok(()))
                .optional()
                .map_err(db)?
                .is_some();
            if !known {
                return Ok((false, None));
            }
            tx.execute(
                "INSERT OR IGNORE INTO grants (user_id, node, project) VALUES (?1, ?2, ?3)",
                params![id, node, project],
            )
            .map_err(db)?;
            let row = Changed {
                target: format!("{id} {node}/{project}"),
                outcome: "ok",
                takes_away: false,
            };
            Ok((true, Some(row)))
        })
    }

    /// Takes a project of a machine back from a person. ADR-0115: every row that names it, in whatever case an older build stored a
    /// GitHub, GitLab, Bitbucket or Codeberg path, so no row spelled otherwise keeps the access.
    pub fn revoke(&self, id: &str, node: &str, project: &str) -> Result<bool, StoreError> {
        self.change(crate::server::now_ms(), "user.revoke", |tx| {
            let stored: Vec<String> = {
                let mut st = tx
                    .prepare("SELECT project FROM grants WHERE user_id = ?1 AND node = ?2")
                    .map_err(db)?;
                let rows = st
                    .query_map(params![id, node], |r| r.get::<_, String>(0))
                    .map_err(db)?;
                rows.collect::<Result<_, _>>().map_err(db)?
            };
            let mut n = 0;
            for p in stored
                .iter()
                .filter(|p| agora_core::same_project(p, project))
            {
                n += tx
                    .execute(
                        "DELETE FROM grants WHERE user_id = ?1 AND node = ?2 AND project = ?3",
                        params![id, node, p],
                    )
                    .map_err(db)?;
            }
            let row = (n > 0).then(|| Changed {
                target: format!("{id} {node}/{project}"),
                outcome: "ok",
                takes_away: true,
            });
            Ok((n > 0, row))
        })
    }

    pub fn grants_of(&self, id: &str) -> Result<Vec<String>, StoreError> {
        let conn = self.store.lock()?;
        let mut st = conn
            .prepare("SELECT node, project FROM grants WHERE user_id = ?1 ORDER BY node, project")
            .map_err(db)?;
        let rows = st
            .query_map([id], |r| {
                Ok(grant_key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?))
            })
            .map_err(db)?;
        // ADR-0115: two rows an older build stored in two cases of one project are one grant.
        let keys: std::collections::BTreeSet<String> =
            rows.collect::<Result<_, _>>().map_err(db)?;
        Ok(keys.into_iter().collect())
    }
}

/// A grant as `node/project`, the project folded (ADR-0115): a row an older build stored in another case of a GitHub, GitLab,
/// Bitbucket or Codeberg path names the project the machines now report.
fn grant_key(node: &str, project: &str) -> String {
    format!("{node}/{}", agora_core::fold_project_id(project))
}

/// ADR-0112: the hub setting with which the owner lets agents see every machine and agent of a hub that has people besides the
/// owner (`agora hub fleet on|off`). Off when missing. A solo hub (no person in `users`) answers without it.
pub const FLEET_SETTING: &str = "fleet_status";
const FLEET_ON: &[u8] = b"on";

/// Whether the owner turned the fleet view on ([`FLEET_SETTING`]).
pub fn fleet_switch(store: &SqliteStore) -> Result<bool, StoreError> {
    use crate::store::EventStore;
    Ok(store.setting(FLEET_SETTING)?.as_deref() == Some(FLEET_ON))
}

/// Turns the fleet view on or off for a hub with people besides the owner, and records it in the audit trail as the owner's.
pub fn set_fleet_switch(store: &SqliteStore, on: bool, now_ms: u64) -> Result<(), StoreError> {
    set_fleet_switch_with_notice(store, on, now_ms, None)
}

pub fn set_fleet_switch_with_notice(
    store: &SqliteStore,
    on: bool,
    now_ms: u64,
    notice: Option<&dyn Fn()>,
) -> Result<(), StoreError> {
    let action = if on { "fleet_on" } else { "fleet_off" };
    set_switch(store, FLEET_SETTING, on, action, now_ms, notice)
}

/// Turns one of the owner's switches on or off with its row in one transaction: on only with its row, off also without it (t-13611).
fn set_switch(
    store: &SqliteStore,
    setting: &str,
    on: bool,
    action: &str,
    now_ms: u64,
    notice: Option<&dyn Fn()>,
) -> Result<(), StoreError> {
    crate::audit::Audit::new(store).owner_change(now_ms, action, notice, |tx| {
        tx.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![setting, if on { FLEET_ON } else { b"off" }],
        )
        .map_err(db)?;
        let row = Changed {
            target: "cli".into(),
            outcome: "ok",
            takes_away: !on,
        };
        Ok(((), Some(row)))
    })
}

fn setting_allowed_in_team_mode(store: &SqliteStore, setting: &str) -> bool {
    use rusqlite::OptionalExtension;
    let Ok(conn) = store.lock() else {
        return false;
    };
    let Ok(tx) = conn.unchecked_transaction() else {
        return false;
    };
    let any = tx
        .query_row("SELECT 1 FROM users LIMIT 1", [], |_| Ok(()))
        .optional();
    match any {
        Ok(None) => true,
        Ok(Some(())) => tx
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [setting],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .is_ok_and(|v| v.as_deref() == Some(b"on".as_slice())),
        Err(_) => false,
    }
}

/// ADR-0112: whether agents may see every machine and agent of this hub (`BoardCall{tool: "fleet_status"}`): in solo mode (no
/// person in `users` at all, ADR-0049: the hub is the owner's alone), or when the owner turned [`FLEET_SETTING`] on. Any person
/// added, whatever the role (one this build cannot read included), makes it a team hub. A store that cannot be read refuses.
pub fn fleet_allowed(store: &SqliteStore) -> bool {
    setting_allowed_in_team_mode(store, FLEET_SETTING)
}

/// ADR-0119 decision 2: the hub setting with which the owner lets agents start helpers on other machines of a hub that has people
/// besides the owner (`agora hub remote-helpers on|off`). Off when missing. A solo hub carries such starts without it.
pub const REMOTE_HELPERS_SETTING: &str = "remote_helpers";

/// Whether the owner turned cross-machine helper starts on ([`REMOTE_HELPERS_SETTING`]).
pub fn remote_helpers_switch(store: &SqliteStore) -> Result<bool, StoreError> {
    use crate::store::EventStore;
    Ok(store.setting(REMOTE_HELPERS_SETTING)?.as_deref() == Some(FLEET_ON))
}

/// Turns cross-machine helper starts on or off for a hub with people besides the owner, and records it as the owner's.
pub fn set_remote_helpers_switch(
    store: &SqliteStore,
    on: bool,
    now_ms: u64,
) -> Result<(), StoreError> {
    set_remote_helpers_switch_with_notice(store, on, now_ms, None)
}

pub fn set_remote_helpers_switch_with_notice(
    store: &SqliteStore,
    on: bool,
    now_ms: u64,
    notice: Option<&dyn Fn()>,
) -> Result<(), StoreError> {
    let action = if on {
        "remote_helpers_on"
    } else {
        "remote_helpers_off"
    };
    set_switch(store, REMOTE_HELPERS_SETTING, on, action, now_ms, notice)
}

/// ADR-0119: whether this hub carries helper starts between machines: in solo mode, or when the owner turned
/// [`REMOTE_HELPERS_SETTING`] on. A store that cannot be read refuses.
pub fn remote_helpers_allowed(store: &SqliteStore) -> bool {
    setting_allowed_in_team_mode(store, REMOTE_HELPERS_SETTING)
}

/// What a viewer may still do: everything that only reads. The command names are the schema's, so a new command is refused to
/// viewers until it is listed here. Answered before this check, for every person: the device commands (ADR-0061) and the plugin
/// commands (ADR-0114, `server::plugin_command`), so a viewer may also set and remove their own plugin grants. Those are the hub's
/// alone: a grant is the person's own row on the hub and nothing reaches a node.
pub fn viewer_may(command: &agora_protocol::v1::command_request::Command) -> bool {
    use agora_protocol::v1::command_request::Command as C;
    matches!(
        command,
        C::WorkspaceQuery(_)
            | C::ProjectList(_)
            | C::AgentList(_)
            | C::AgentKinds(_)
            | C::UsageReport(_)
            | C::ThemeCatalogList(_)
            | C::ThemeCatalogGet(_)
            | C::FilesList(_)
            | C::FilesRead(_)
            | C::FilesWatch(_)
            | C::GitDiff(_)
            | C::GitStatus(_)
            | C::GitLog(_)
            | C::NodePolicyGet(_)
            | C::GrantList(_)
            | C::TerminalSubscribe(_)
            | C::ChatSubscribe(_)
            | C::ChatHistory(_)
            | C::ChatEarlierHistory(_)
            // ADR-0199 Amendment C (the maintainer, 2026-12-29): a viewer sees the pictures of a conversation too.
            | C::AgentImageRead(_)
            // ADR-0150: the text the agent's terminal already shows.
            | C::AgentLastReply(_)
            | C::JobTailRead(_)
            | C::TaskRead(_)
            // ADR-0156 slice 2: reads of the project's plan limits and route advice.
            | C::ProjectQuotaViewGet(_)
            | C::TaskRouteAdviceGet(_)
            | C::TaskReviewRead(_)
            | C::LocalTaskReviewRead(_)
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// t-15547: a code made for a person has its row, which names the person and never the code, and signs in as them.
    #[test]
    fn a_sign_in_code_for_a_person_has_its_row() {
        use crate::signin::SignIn;
        let store = SqliteStore::open_in_memory().unwrap();
        let users = Users::new(&store);
        let eda = users.add("Eda", Role::Member, 1).unwrap().id;
        let code = users.sign_in_code(&eda, 2).unwrap().unwrap();
        assert_eq!(users.sign_in_code("nobody", 2).unwrap(), None);
        let rows = crate::audit::Audit::new(&store).list(0, None, 100).unwrap();
        let made: Vec<_> = rows.iter().filter(|r| r.action == "user.code").collect();
        assert_eq!(made.len(), 1);
        assert_eq!(
            (made[0].who.as_str(), made[0].node.as_str()),
            ("owner", "eda")
        );
        assert!(!format!("{:?}", made[0]).contains(&code));
        let signin = SignIn::new(&store, std::sync::Arc::new(crate::enroll::Lockout::new()));
        let token = signin.redeem(&code, 3).unwrap();
        assert_eq!(signin.access(&token, 3).unwrap().user, eda);
    }

    #[test]
    fn a_role_change_keeps_one_row_after_its_first_audit_insert_fails() {
        let store = SqliteStore::open_in_memory().unwrap();
        let user = Users::new(&store).add("Eda", Role::Viewer, 1).unwrap();
        let warnings = std::cell::Cell::new(0);
        let notice = || warnings.set(warnings.get() + 1);
        store.fail_next_audit_insert_for_test();
        assert!(Users::new(&store)
            .on_missing_audit(&notice)
            .set_role(&user.id, Role::Member)
            .unwrap());
        assert_eq!(warnings.get(), 0);
        assert_eq!(Users::new(&store).list().unwrap()[0].role, Role::Member);
        let rows = crate::audit::Audit::new(&store).list(0, None, 100).unwrap();
        assert_eq!(
            rows.iter().filter(|row| row.action == "user.role").count(),
            1
        );
    }

    /// t-13611: access is given only together with its row in the activity log, and taken away also without one, which is said. The rows'
    /// chain holds after both.
    #[test]
    fn access_is_given_only_with_its_row_and_taken_away_without_one() {
        use crate::metrics_token::MetricsTokens;
        let store = SqliteStore::open_in_memory().unwrap();
        let said = std::cell::Cell::new(0);
        let notice = || said.set(said.get() + 1);
        let users = Users::new(&store).on_missing_audit(&notice);
        let tokens = MetricsTokens::new(&store).on_missing_audit(&notice);
        let eda = users.add("Eda", Role::Member, 1).unwrap().id;
        let can = users.add("Can", Role::Member, 1).unwrap().id;
        assert!(users.grant(&eda, "laptop", "path:/a").unwrap());
        tokens.create("old", 1, None).unwrap();
        let rows = || crate::audit::Audit::new(&store).list(0, None, 100).unwrap();
        assert_eq!(rows().len(), 4);

        let sql = |text: &str| store.lock().unwrap().execute_batch(text).unwrap();
        sql("CREATE TRIGGER no_rows BEFORE INSERT ON audit BEGIN SELECT RAISE(ABORT, 'no rows'); END;");
        assert!(users.add("Ada", Role::Viewer, 2).is_err());
        assert!(users.grant(&can, "laptop", "path:/a").is_err());
        assert!(users.set_role(&eda, Role::Owner).is_err());
        assert!(users.set_role(&eda, Role::Member).is_err(), "the same role");
        assert!(users.sign_in_code(&eda, 2).is_err());
        let codes = "SELECT COUNT(*) FROM signin_codes";
        let kept: i64 = store
            .lock()
            .unwrap()
            .query_row(codes, [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 0, "no code without its row");
        assert!(tokens.create("new", 2, None).is_err());
        assert_eq!(said.get(), 0);
        let people = || -> Vec<(String, Role)> {
            let list = users.list().unwrap();
            list.into_iter().map(|u| (u.id, u.role)).collect()
        };
        let both = vec![(can.clone(), Role::Member), (eda.clone(), Role::Member)];
        let mut now = people();
        now.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(now, both);
        assert!(users.grants_of(&can).unwrap().is_empty());
        assert_eq!(tokens.list().unwrap().len(), 1);

        assert!(users.set_role(&eda, Role::Viewer).unwrap());
        assert_eq!(said.get(), 1);
        assert!(users.revoke(&eda, "laptop", "path:/a").unwrap());
        assert_eq!(said.get(), 2);
        assert!(users.remove(&can).unwrap());
        assert_eq!(said.get(), 3);
        assert!(tokens.revoke("old", 3).unwrap());
        assert_eq!(said.get(), 4);
        assert_eq!(people(), [(eda.clone(), Role::Viewer)]);
        assert!(users.grants_of(&eda).unwrap().is_empty());
        assert!(tokens.list().unwrap().iter().all(|t| t.revoked_ms > 0));
        assert_eq!(rows().len(), 4);
        // Nothing to take away: nothing said.
        assert!(!users.remove(&can).unwrap());
        assert_eq!(said.get(), 4);

        sql("DROP TRIGGER no_rows;");
        assert!(users.set_role(&eda, Role::Member).unwrap());
        assert!(users.remove(&eda).unwrap());
        assert_eq!(rows().len(), 6);
        assert_eq!(said.get(), 4);
        assert!(crate::audit_chain::verify(&store.lock().unwrap()).is_ok());
    }

    /// t-13611: the owner's switches are turned on, and the screen password removed, only together with the row; turned off and set also
    /// without one, which is said. With rows to be had, each change has exactly one.
    #[test]
    fn the_owners_switches_and_password_follow_their_rows() {
        use crate::password::{clear_and_sign_out_all, set_and_sign_out_all};
        let store = SqliteStore::open_in_memory().unwrap();
        let said = std::cell::Cell::new(0);
        let say = || said.set(said.get() + 1);
        let notice: Option<&dyn Fn()> = Some(&say);
        let is_set = || {
            use crate::store::EventStore;
            store.setting(crate::password::SETTING).unwrap()
        };
        let sql = |text: &str| store.lock().unwrap().execute_batch(text).unwrap();
        sql("CREATE TRIGGER no_rows BEFORE INSERT ON audit BEGIN SELECT RAISE(ABORT, 'no rows'); END;");

        assert!(set_fleet_switch_with_notice(&store, true, 1, notice).is_err());
        assert!(!fleet_switch(&store).unwrap());
        assert!(set_remote_helpers_switch_with_notice(&store, true, 1, notice).is_err());
        assert!(!remote_helpers_switch(&store).unwrap());
        assert_eq!(said.get(), 0);
        assert_eq!(set_and_sign_out_all(&store, "one", 1, notice), Ok(0));
        assert_eq!(said.get(), 1);
        assert!(clear_and_sign_out_all(&store, 1, notice).is_err());
        assert_eq!(said.get(), 1);
        assert_eq!(is_set().as_deref(), Some(b"one".as_slice()));

        sql("DROP TRIGGER no_rows;");
        set_fleet_switch_with_notice(&store, true, 2, notice).unwrap();
        set_remote_helpers_switch_with_notice(&store, true, 3, notice).unwrap();
        sql("CREATE TRIGGER no_rows BEFORE INSERT ON audit BEGIN SELECT RAISE(ABORT, 'no rows'); END;");
        set_fleet_switch_with_notice(&store, false, 4, notice).unwrap();
        set_remote_helpers_switch_with_notice(&store, false, 4, notice).unwrap();
        assert!(!fleet_switch(&store).unwrap() && !remote_helpers_switch(&store).unwrap());
        assert_eq!(said.get(), 3);

        sql("DROP TRIGGER no_rows;");
        assert_eq!(set_and_sign_out_all(&store, "two", 5, notice), Ok(0));
        assert_eq!(clear_and_sign_out_all(&store, 6, notice), Ok(Some(0)));
        assert_eq!(clear_and_sign_out_all(&store, 7, notice), Ok(None));
        assert_eq!(is_set(), None);
        set_fleet_switch_with_notice(&store, false, 8, notice).unwrap();
        assert_eq!(said.get(), 3);
        let mut rows = crate::audit::Audit::new(&store).list(0, None, 100).unwrap();
        rows.sort_by_key(|r| r.at_ms);
        let rows: Vec<_> = rows
            .iter()
            .map(|r| (r.at_ms, r.action.as_str(), r.outcome.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (2, "fleet_on", "ok"),
                (3, "remote_helpers_on", "ok"),
                (5, "password_set", "ok"),
                (6, "password_clear", "ok"),
                (8, "fleet_off", "ok"),
            ]
        );
        assert!(crate::audit_chain::verify(&store.lock().unwrap()).is_ok());
    }

    /// ADR-0119: a solo hub carries helper starts between machines; a team hub only once its owner turned them on.
    #[test]
    fn a_team_hub_carries_remote_helper_starts_only_with_its_owners_switch() {
        let store = SqliteStore::open_in_memory().unwrap();
        assert!(remote_helpers_allowed(&store));
        Users::new(&store).add("Ayşe", Role::Member, 1).unwrap();
        assert!(!remote_helpers_allowed(&store));
        set_remote_helpers_switch(&store, true, 2).unwrap();
        assert!(remote_helpers_allowed(&store));
        set_remote_helpers_switch(&store, false, 3).unwrap();
        assert!(!remote_helpers_allowed(&store));
    }

    /// ADR-0112, F3 of the #1205 review: a person whose role this build cannot read still makes the hub a team hub.
    #[test]
    fn a_person_with_an_unknown_role_ends_solo_mode() {
        let store = SqliteStore::open_in_memory().unwrap();
        assert!(fleet_allowed(&store));
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO users (id, name, role, created_ms) VALUES ('x', 'X', 'admin', 1)",
                [],
            )
            .unwrap();
        assert!(Users::new(&store).list().unwrap().is_empty());
        assert!(Users::new(&store).any().unwrap());
        assert!(!fleet_allowed(&store));
        set_fleet_switch(&store, true, 2).unwrap();
        assert!(fleet_allowed(&store));
    }

    #[test]
    fn people_are_added_listed_demoted_and_removed_with_their_sessions() {
        let store = SqliteStore::open_in_memory().unwrap();
        let users = Users::new(&store);
        let a = users.add("Ayşe K.", Role::Member, 1).unwrap();
        let b = users.add("Ayşe K.", Role::Viewer, 2).unwrap();
        assert_ne!(a.id, b.id);
        assert!(users.add("  ", Role::Member, 3).is_err());
        // The ids the hub writes itself are never a person's, so nobody can write audit rows that look like the owner's.
        let o = users.add("Owner", Role::Member, 4).unwrap();
        let h = users.add("hub", Role::Member, 5).unwrap();
        assert!(o.id != "owner" && h.id != "hub", "{} {}", o.id, h.id);
        assert_eq!(users.list().unwrap().len(), 4);
        assert!(users.set_role(&b.id, Role::Member).unwrap());
        assert!(!users.set_role("nobody", Role::Member).unwrap());
        assert!(users.remove(&a.id).unwrap() && !users.remove(&a.id).unwrap());
        assert_eq!(users.list().unwrap().len(), 3);
    }

    /// ADR-0115: a grant an older hub stored in a GitHub repository's own case is read folded, a new grant is stored folded, and a
    /// revoke in either case takes every row of that project, so no row keeps the access. Another project stays.
    #[test]
    fn a_grant_in_two_cases_of_one_github_project_is_one_grant_and_one_revoke() {
        let store = SqliteStore::open_in_memory().unwrap();
        let users = Users::new(&store);
        let a = users.add("Ayse", Role::Member, 1).unwrap();
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (cased, folded) = (
            format!("github.com/O/R#{root}"),
            format!("github.com/o/r#{root}"),
        );
        let other = format!("git.example.org/O/R#{root}");
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO grants (user_id, node, project) VALUES (?1, 'mac', ?2), (?1, 'mac', ?3)",
                params![a.id, cased, other],
            )
            .unwrap();
        assert!(users.grant(&a.id, "mac", &cased).unwrap());
        assert_eq!(
            users.grants_of(&a.id).unwrap(),
            [format!("mac/{other}"), format!("mac/{folded}")]
        );
        assert!(users.revoke(&a.id, "mac", &folded).unwrap());
        assert_eq!(users.grants_of(&a.id).unwrap(), [format!("mac/{other}")]);
        assert!(!users
            .revoke(&a.id, "mac", &format!("git.example.org/o/r#{root}"))
            .unwrap());
        assert!(users.revoke(&a.id, "mac", &other).unwrap());
        assert!(users.grants_of(&a.id).unwrap().is_empty());
    }

    /// Audit F910: the devices a removed person registered stay under their id, so someone added later under the same name gets an
    /// id of their own and never those devices (as theirs, or offered to a machine they work on).
    #[test]
    fn a_new_person_never_gets_the_devices_of_a_removed_person_of_the_same_name() {
        use crate::devices::{tests::Key, Devices};
        let store = SqliteStore::open_in_memory().unwrap();
        let (users, devices) = (Users::new(&store), Devices::new(&store));
        let ids = |v: Vec<agora_protocol::v1::DeviceInfo>| -> Vec<String> {
            v.into_iter().map(|d| d.device_id).collect()
        };
        let first = users.add("Eda", Role::Member, 1).unwrap();
        devices
            .register(&first.id, &Key::new().register("old-phone", "x", 1), 1)
            .unwrap();
        assert!(users.remove(&first.id).unwrap());
        let second = users.add("Eda", Role::Member, 2).unwrap();
        users.grant(&second.id, "laptop", "web").unwrap();
        assert_ne!(second.id, first.id);
        assert!(devices.list_for(&second.id).unwrap().is_empty());
        assert!(ids(devices.list_for_node("laptop").unwrap()).is_empty());
        assert_eq!(ids(devices.list_for(&first.id).unwrap()), ["old-phone"]);
        // A removed person without devices leaves nothing behind: the id may be given again.
        let lone = users.add("Ali", Role::Member, 3).unwrap();
        assert!(users.remove(&lone.id).unwrap());
        assert_eq!(users.add("Ali", Role::Member, 4).unwrap().id, lone.id);
    }

    #[test]
    fn a_viewer_reads_and_a_member_or_owner_does_anything_the_node_allows() {
        use agora_protocol::v1::{self, command_request::Command as C};
        assert!(viewer_may(&C::ProjectList(v1::ProjectList::default())));
        assert!(!viewer_may(&C::AgentStop(v1::AgentStop::default())));
        // ADR-0064 decision 3: a viewer neither lists nor cleans a machine's workspaces.
        assert!(!viewer_may(&C::WorkspacesList(
            v1::WorkspacesList::default()
        )));
        assert!(!viewer_may(&C::WorkspacesClean(
            v1::WorkspacesClean::default()
        )));
        // ADR-0134 decision 4 (M3.10): nor a machine's agent accounts.
        assert!(!viewer_may(&C::AgentAccounts(v1::AgentAccounts::default())));
        // ADR-0154: nor the tool's earlier conversations.
        assert!(!viewer_may(&C::AgentSessions(v1::AgentSessions::default())));
        // ADR-0199 Amendment C: a viewer sees a conversation's pictures and sends none.
        assert!(viewer_may(
            &C::AgentImageRead(v1::AgentImageRead::default())
        ));
        assert!(!viewer_may(&C::AgentAttach(v1::AgentAttach::default())));
        // ADR-0090: a viewer may neither change an agent's options nor cancel its turn.
        assert!(!viewer_may(&C::AgentSetConfig(
            v1::AgentSetConfig::default()
        )));
        assert!(!viewer_may(&C::AgentCancelTurn(
            v1::AgentCancelTurn::default()
        )));
        // ADR-0095: a viewer may not give a task to an agent.
        assert!(!viewer_may(&C::TaskDispatch(v1::TaskDispatch::default())));
        assert!(!viewer_may(&C::TerminalInput(v1::TerminalInput::default())));
        assert!(!viewer_may(&C::ApprovalResolve(
            v1::ApprovalResolve::default()
        )));
        // ADR-0119: a viewer may list the grants a machine keeps but not revoke one.
        assert!(viewer_may(&C::GrantList(v1::GrantList::default())));
        assert!(!viewer_may(&C::GrantRevoke(v1::GrantRevoke::default())));
        assert!(Role::Owner > Role::Member && Role::Member > Role::Viewer);
    }

    #[test]
    fn f387_remote_helpers_allowed_matches_solo_and_team_mode() {
        let dir = std::env::temp_dir().join(format!("agora-f387-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
        assert!(remote_helpers_allowed(&store));
        let u = Users::new(&store).add("eda", Role::Member, 1).unwrap();
        assert!(!remote_helpers_allowed(&store));
        Users::new(&store).remove(&u.id).unwrap();
        assert!(remote_helpers_allowed(&store));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
