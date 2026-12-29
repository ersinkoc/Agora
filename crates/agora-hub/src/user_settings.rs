//! Each person's own settings values, kept by the hub so the phone and the laptop agree (ADR-0113 decision 6, build step 4;
//! docs/ux/themes.md "Keeping themes the same on your devices").
//!
//! - **Opaque.** A value is bytes the hub never parses, checks or shows: every client checks what it reads before using it. The hub
//!   only measures it: at most [`MAX_VALUE_BYTES`] per person and key, refused whole over that (`settings.too_large`).
//! - **Per person.** Values are keyed by the session's person (`Access::user`, `owner` on a hub with one person), never by anything a
//!   request names, so nobody reads or writes another person's. Removing a person forgets their values (`users.rs`).
//! - **A closed set of keys.** Only [`KEYS`]; anything else is `protocol.invalid_message` (`key`), so the hub is no general store.
//! - **Tagged.** Each person has a random tag ([`UserSettingsValue::tag`]) the hub makes once and sends with every value. A browser keeps
//!   the tag it last synced with, so it can tell another person's value (two people signing in to one browser in turn) and never
//!   merges one person's local themes into another's. Removing a person forgets their tag; added again, they get a new one.
//! - **Versioned.** Each write raises the value's version by one. A write names the version it was based on; one based on any other
//!   version is refused with `settings.stale` naming the current one, and nothing changes. The check and the write are one transaction
//!   under the write lock, so two writes based on the same version never both land.

use agora_protocol::v1::{UserSettingsSet, UserSettingsValue};
use agora_protocol::{Error, ErrorCode};
use rusqlite::{params, Connection, OptionalExtension};

use crate::store::{write_tx, SqliteStore};

/// The largest value kept per person and key: 256 KiB (ADR-0113 decision 6).
pub const MAX_VALUE_BYTES: usize = 256 * 1024;
/// t-13484: the one key whose kept writes are no audit row (`server::settings::settings_command`).
pub(crate) const READ_MARKS: &str = "read_marks";

/// The keys a person may keep. `themes`: their themes, theme packs and theme choice, as the window writes them. `agent_names`
/// (ADR-0140): the names they gave agents in the agent list. `projects` (ADR-0157): the projects they added to the window's left list.
/// `ready_presets` (ADR-0096): the Helper presets they made, as the window writes them; the hub never reads them. `frame_colours`
/// (ADR-0113, "frame colours are kept the same"): the frame colour they chose for a machine or a project, with a time per choice; the
/// merge (the later `at` wins, an empty colour is a removal mark) is the window's, the hub keeps the bytes. `read_marks` (t-13484): what
/// they have read, so their other windows show it as read; the window bounds how many it keeps. `agent_looks` (ADR-0140 Amendment A): the
/// character or emoji they chose for an agent, with a time per choice; the merge is the window's.
pub const KEYS: &[&str] = &[
    "themes",
    "agent_names",
    "projects",
    "ready_presets",
    "frame_colours",
    "usage_accounts",
    READ_MARKS,
    "agent_looks",
];

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn internal() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "settings")
}

/// The key a request names, when it is one the hub keeps.
pub fn known_key(key: &str) -> Option<&'static str> {
    KEYS.iter().copied().find(|k| *k == key)
}

fn check_key(key: &str) -> Result<&'static str, Error> {
    known_key(key).ok_or_else(|| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "key"))
}

/// `user`'s tag, made at random the first time it is asked for.
fn tag_of(conn: &Connection, user: &str) -> Result<String, Error> {
    let have: Option<String> = conn
        .query_row(
            "SELECT tag FROM user_settings_tags WHERE user_id = ?1",
            [user],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| internal())?;
    if let Some(tag) = have {
        return Ok(tag);
    }
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).map_err(|_| internal())?;
    let tag: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    conn.execute(
        "INSERT OR IGNORE INTO user_settings_tags (user_id, tag) VALUES (?1, ?2)",
        params![user, tag],
    )
    .map_err(|_| internal())?;
    conn.query_row(
        "SELECT tag FROM user_settings_tags WHERE user_id = ?1",
        [user],
        |r| r.get(0),
    )
    .map_err(|_| internal())
}

pub struct UserSettings<'a> {
    store: &'a SqliteStore,
}

impl<'a> UserSettings<'a> {
    pub fn new(store: &'a SqliteStore) -> Self {
        Self { store }
    }

    /// `user`'s own value under `key`; version 0 and empty for one never written.
    pub fn get(&self, user: &str, key: &str) -> Result<UserSettingsValue, Error> {
        let key = check_key(key)?;
        let mut conn = self.store.lock().map_err(|_| internal())?;
        let tx = crate::store::write_tx(&mut conn).map_err(|_| internal())?;
        let row: Option<(i64, Vec<u8>, i64)> = tx
            .query_row(
                "SELECT version, value, updated_ms FROM user_settings WHERE user_id = ?1 AND key = ?2",
                params![user, key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|_| internal())?;
        let (version, value, updated_ms) = row.unwrap_or((0, Vec::new(), 0));
        let tag = tag_of(&tx, user)?;
        tx.commit().map_err(|_| internal())?;
        Ok(UserSettingsValue {
            key: key.to_string(),
            value,
            version: to_u64(version),
            updated_ms: to_u64(updated_ms),
            tag,
        })
    }

    /// Replaces `user`'s own value under `set.key` when `set.base_version` is the current version; answers the new value. The size is
    /// checked before the database is touched.
    pub fn set(
        &self,
        user: &str,
        set: &UserSettingsSet,
        now_ms: u64,
    ) -> Result<UserSettingsValue, Error> {
        let key = check_key(&set.key)?;
        if set.value.len() > MAX_VALUE_BYTES {
            return Err(Error::new(ErrorCode::SettingsTooLarge).with("max", MAX_VALUE_BYTES as i64));
        }
        let mut conn = self.store.lock().map_err(|_| internal())?;
        let tx = write_tx(&mut conn).map_err(|_| internal())?;
        let current: i64 = tx
            .query_row(
                "SELECT version FROM user_settings WHERE user_id = ?1 AND key = ?2",
                params![user, key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| internal())?
            .unwrap_or(0);
        if to_u64(current) != set.base_version {
            return Err(Error::new(ErrorCode::SettingsStale).with("version", current));
        }
        let version = current.saturating_add(1);
        tx.execute(
            "INSERT INTO user_settings (user_id, key, version, value, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(user_id, key) DO UPDATE SET version = excluded.version, value = excluded.value,
                 updated_ms = excluded.updated_ms",
            params![user, key, version, set.value, to_i64(now_ms)],
        )
        .map_err(|_| internal())?;
        let tag = tag_of(&tx, user)?;
        tx.commit().map_err(|_| internal())?;
        Ok(UserSettingsValue {
            key: key.to_string(),
            value: set.value.clone(),
            version: to_u64(version),
            updated_ms: now_ms,
            tag,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn store() -> SqliteStore {
        SqliteStore::open_in_memory().unwrap()
    }

    fn set(key: &str, value: &[u8], base: u64) -> UserSettingsSet {
        UserSettingsSet {
            key: key.into(),
            value: value.to_vec(),
            base_version: base,
        }
    }

    #[test]
    fn a_value_never_written_is_version_zero_and_empty() {
        let s = store();
        let v = UserSettings::new(&s).get("eda", "themes").unwrap();
        assert_eq!(
            (v.key.as_str(), v.value.len(), v.version, v.updated_ms),
            ("themes", 0, 0, 0)
        );
        assert_eq!(v.tag.len(), 32);
    }

    #[test]
    fn each_write_raises_the_version_and_a_stale_one_changes_nothing() {
        let s = store();
        let u = UserSettings::new(&s);
        let first = u.set("eda", &set("themes", b"{\"a\":1}", 0), 10).unwrap();
        assert_eq!((first.version, first.updated_ms), (1, 10));
        let second = u.set("eda", &set("themes", b"{\"a\":2}", 1), 11).unwrap();
        assert_eq!(second.version, 2);
        // Two windows read version 1; the second to write is refused and names the current version.
        for base in [0, 1, 3] {
            let e = u.set("eda", &set("themes", b"lost", base), 12).unwrap_err();
            assert_eq!(e.code, ErrorCode::SettingsStale, "base {base}");
            assert_eq!(
                e,
                Error::new(ErrorCode::SettingsStale).with("version", 2_i64)
            );
        }
        let now = u.get("eda", "themes").unwrap();
        assert_eq!(
            (now.value.as_slice(), now.version, now.updated_ms),
            (&b"{\"a\":2}"[..], 2, 11)
        );
    }

    #[test]
    fn the_cap_is_256_kib_and_a_larger_value_is_refused_whole() {
        let s = store();
        let u = UserSettings::new(&s);
        let at_cap = vec![b'x'; MAX_VALUE_BYTES];
        assert_eq!(
            u.set("eda", &set("themes", &at_cap, 0), 1).unwrap().version,
            1
        );
        let over = vec![b'y'; MAX_VALUE_BYTES + 1];
        let e = u.set("eda", &set("themes", &over, 1), 2).unwrap_err();
        assert_eq!(
            e,
            Error::new(ErrorCode::SettingsTooLarge).with("max", 262_144_i64)
        );
        assert_eq!(u.get("eda", "themes").unwrap().value, at_cap);
    }

    #[test]
    fn each_person_has_their_own_value() {
        let s = store();
        let u = UserSettings::new(&s);
        u.set("eda", &set("themes", b"eda's", 0), 1).unwrap();
        assert_eq!(u.get("bo", "themes").unwrap().version, 0);
        assert!(u.get("bo", "themes").unwrap().value.is_empty());
        // Bo's own version counter starts from nothing: Eda's version is no base for Bo's write.
        assert_eq!(
            u.set("bo", &set("themes", b"bo's", 1), 2).unwrap_err().code,
            ErrorCode::SettingsStale
        );
        u.set("bo", &set("themes", b"bo's", 0), 2).unwrap();
        assert_eq!(u.get("eda", "themes").unwrap().value, b"eda's");
        assert_eq!(u.get("bo", "themes").unwrap().value, b"bo's");
    }

    /// Each person has their own tag, the same on every read and write, never another's; removed and added again, a new one.
    #[test]
    fn each_person_has_a_lasting_random_tag() {
        use crate::users::{Role, Users};
        let s = store();
        let u = UserSettings::new(&s);
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Member, 1).unwrap();
        let first = u.get(&eda.id, "themes").unwrap().tag;
        assert!(first.len() == 32 && first.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(
            u.set(&eda.id, &set("themes", b"x", 0), 2).unwrap().tag,
            first
        );
        assert_eq!(u.get(&eda.id, "themes").unwrap().tag, first);
        assert_ne!(u.get("bo", "themes").unwrap().tag, first);
        assert!(users.remove(&eda.id).unwrap());
        let again = users.add("Eda", Role::Member, 3).unwrap();
        assert_eq!(again.id, eda.id);
        assert_ne!(u.get(&again.id, "themes").unwrap().tag, first);
    }

    #[test]
    fn only_known_keys_are_kept() {
        let s = store();
        let u = UserSettings::new(&s);
        let bad = Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "key");
        for key in [
            "",
            "Themes",
            "themes ",
            "layout",
            "../themes",
            "agent-names",
            "agentNames",
            "project",
            "Projects",
            "ready-presets",
            "readyPresets",
            "ready_agents",
        ] {
            assert_eq!(u.get("eda", key).unwrap_err(), bad, "{key:?}");
            assert_eq!(
                u.set("eda", &set(key, b"x", 0), 1).unwrap_err(),
                bad,
                "{key:?}"
            );
        }
    }

    /// ADR-0140: the agent names are a second key, a value of its own beside the themes: its own version, the same person's tag, and
    /// removing the person forgets both.
    #[test]
    fn agent_names_are_a_second_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Member, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("themes", b"t", 0), 2).unwrap();
        u.set(&eda.id, &set("themes", b"t2", 1), 3).unwrap();
        let names = u.set(&eda.id, &set("agent_names", b"n", 0), 4).unwrap();
        assert_eq!((names.key.as_str(), names.version), ("agent_names", 1));
        assert_eq!(names.tag, u.get(&eda.id, "themes").unwrap().tag);
        assert_eq!(u.get(&eda.id, "themes").unwrap().value, b"t2");
        assert_eq!(u.get(&eda.id, "agent_names").unwrap().value, b"n");
        assert_eq!(
            u.set(&eda.id, &set("agent_names", b"lost", 2), 5)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "agent_names").unwrap().version, 0);
    }

    /// ADR-0140 Amendment A: the characters a person chose are a value of their own beside the names, for a viewer too: its own version, the
    /// same person's tag, refused at a stale version, and forgotten with the person; a key that only looks like it is refused.
    #[test]
    fn the_agent_looks_are_a_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("agent_names", b"n", 0), 2).unwrap();
        let looks = u.set(&eda.id, &set("agent_looks", b"l", 0), 3).unwrap();
        assert_eq!((looks.key.as_str(), looks.version), ("agent_looks", 1));
        assert_eq!(looks.tag, u.get(&eda.id, "agent_names").unwrap().tag);
        assert_eq!(u.get(&eda.id, "agent_names").unwrap().value, b"n");
        assert_eq!(u.get(&eda.id, "agent_looks").unwrap().value, b"l");
        assert_eq!(
            u.set(&eda.id, &set("agent_looks", b"lost", 0), 4)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        assert_eq!(
            u.get(&eda.id, "agent_look").unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "agent_looks").unwrap().version, 0);
    }

    /// ADR-0157: the project list is a third key, a value of its own beside the others, for any person, a viewer too: its own
    /// version, the same person's tag, refused at a stale version, and forgotten with the person.
    #[test]
    fn the_project_list_is_a_third_value_of_its_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("agent_names", b"n", 0), 2).unwrap();
        let list = u.set(&eda.id, &set("projects", b"p", 0), 3).unwrap();
        assert_eq!((list.key.as_str(), list.version), ("projects", 1));
        assert_eq!(list.tag, u.get(&eda.id, "agent_names").unwrap().tag);
        assert_eq!(u.get(&eda.id, "agent_names").unwrap().value, b"n");
        assert_eq!(u.get(&eda.id, "projects").unwrap().value, b"p");
        assert_eq!(
            u.set(&eda.id, &set("projects", b"lost", 0), 4)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "projects").unwrap().version, 0);
    }

    /// ADR-0096: a person's Helper presets are a fourth key, `ready_presets`, a value of its own beside the others, for any person: its own
    /// version, the same person's tag, refused at a stale version, and forgotten with the person. The hub never reads it.
    #[test]
    fn the_ready_presets_are_a_fourth_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("projects", b"p", 0), 2).unwrap();
        let presets = u.set(&eda.id, &set("ready_presets", b"r", 0), 3).unwrap();
        assert_eq!(
            (presets.key.as_str(), presets.version),
            ("ready_presets", 1)
        );
        assert_eq!(presets.tag, u.get(&eda.id, "projects").unwrap().tag);
        assert_eq!(u.get(&eda.id, "projects").unwrap().value, b"p");
        assert_eq!(u.get(&eda.id, "ready_presets").unwrap().value, b"r");
        assert_eq!(
            u.set(&eda.id, &set("ready_presets", b"lost", 0), 4)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "ready_presets").unwrap().version, 0);
    }

    /// ADR-0113 (frame colours): a person's frame colours are a fifth key, `frame_colours`, a value of its own beside the others: its own
    /// version, the same person's tag, the 256 KiB bound, refused at a stale version, forgotten with the person; a key that is not in the
    /// closed set is still refused. The hub never reads the value (the merge, per id with the later `at`, is the window's).
    #[test]
    fn the_frame_colours_are_a_fifth_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("ready_presets", b"r", 0), 2).unwrap();
        let colours = u.set(&eda.id, &set("frame_colours", b"c", 0), 3).unwrap();
        assert_eq!(
            (colours.key.as_str(), colours.version),
            ("frame_colours", 1)
        );
        assert_eq!(colours.tag, u.get(&eda.id, "ready_presets").unwrap().tag);
        assert_eq!(u.get(&eda.id, "ready_presets").unwrap().value, b"r");
        assert_eq!(u.get(&eda.id, "frame_colours").unwrap().value, b"c");
        assert_eq!(
            u.set(&eda.id, &set("frame_colours", b"lost", 0), 4)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        let at_cap = vec![b'x'; MAX_VALUE_BYTES];
        assert_eq!(
            u.set(&eda.id, &set("frame_colours", &at_cap, 1), 5)
                .unwrap()
                .version,
            2
        );
        let over = vec![b'x'; MAX_VALUE_BYTES + 1];
        assert_eq!(
            u.set(&eda.id, &set("frame_colours", &over, 2), 6)
                .unwrap_err()
                .code,
            ErrorCode::SettingsTooLarge
        );
        assert_eq!(
            u.set(&eda.id, &set("frame_colour", b"c", 0), 7)
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "frame_colours").unwrap().version, 0);
    }

    #[test]
    fn the_usage_accounts_are_a_sixth_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("projects", b"p", 0), 2).unwrap();
        let words = u.set(&eda.id, &set("usage_accounts", b"w", 0), 3).unwrap();
        assert_eq!((words.key.as_str(), words.version), ("usage_accounts", 1));
        assert_eq!(words.tag, u.get(&eda.id, "projects").unwrap().tag);
        assert_eq!(u.get(&eda.id, "projects").unwrap().value, b"p");
        assert_eq!(u.get(&eda.id, "usage_accounts").unwrap().value, b"w");
        assert_eq!(
            u.set(&eda.id, &set("usage_accounts", b"lost", 0), 4)
                .unwrap_err()
                .code,
            ErrorCode::SettingsStale
        );
        // Only the exact key: neighbours of it are not kept.
        for key in [
            "usage",
            "usage-accounts",
            "usage.accounts",
            "Usage_accounts",
            "usage_accounts ",
        ] {
            assert!(u.set(&eda.id, &set(key, b"x", 0), 5).is_err(), "{key:?}");
        }
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "usage_accounts").unwrap().version, 0);
    }

    #[test]
    fn the_read_marks_are_a_value_of_their_own() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let ada = users.add("Ada", Role::Member, 1).unwrap();
        let u = UserSettings::new(&s);
        let kept = u.set(&eda.id, &set("read_marks", b"r", 0), 2).unwrap();
        assert_eq!((kept.key.as_str(), kept.version), ("read_marks", 1));
        assert_eq!(u.get(&eda.id, "read_marks").unwrap().value, b"r");
        assert_eq!(u.get(&ada.id, "read_marks").unwrap().version, 0);
        for key in ["read-marks", "Read_marks", "read_marks ", "read"] {
            assert!(u.set(&eda.id, &set(key, b"x", 0), 3).is_err(), "{key:?}");
        }
    }

    /// Removing a person forgets their settings, and nobody else's.
    #[test]
    fn removing_a_person_forgets_their_settings() {
        use crate::users::{Role, Users};
        let s = store();
        let users = Users::new(&s);
        let eda = users.add("Eda", Role::Viewer, 1).unwrap();
        let bo = users.add("Bo", Role::Member, 2).unwrap();
        let u = UserSettings::new(&s);
        u.set(&eda.id, &set("themes", b"e", 0), 3).unwrap();
        u.set(&bo.id, &set("themes", b"b", 0), 3).unwrap();
        assert!(users.remove(&eda.id).unwrap());
        assert_eq!(u.get(&eda.id, "themes").unwrap().version, 0);
        assert_eq!(u.get(&bo.id, "themes").unwrap().value, b"b");
    }

    /// F5: a person's rows left behind with no person (a database from another build, or edited by hand) are never inherited: a new
    /// person whose name would give that id gets another.
    #[test]
    fn a_new_person_never_takes_an_id_with_settings_or_grants_left_behind() {
        use crate::users::{Role, Users};
        let s = store();
        {
            let conn = s.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO user_settings (user_id, key, version, value, updated_ms) VALUES ('eda', 'themes', 3, x'7b7d', 1);
                 INSERT INTO plugin_grants (user_id, plugin_id, version, seen, granted, set_ms) VALUES ('bo', 'p', '1.0.0', '', '', 1);
                 INSERT INTO user_settings_tags (user_id, tag) VALUES ('cem', '00000000000000000000000000000000');",
            )
            .unwrap();
        }
        let users = Users::new(&s);
        assert_eq!(users.add("Eda", Role::Member, 1).unwrap().id, "eda-2");
        assert_eq!(users.add("Bo", Role::Member, 1).unwrap().id, "bo-2");
        assert_eq!(users.add("Cem", Role::Member, 1).unwrap().id, "cem-2");
        assert_eq!(users.add("Dee", Role::Member, 1).unwrap().id, "dee");
    }
}
