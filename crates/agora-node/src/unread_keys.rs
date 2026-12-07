//! ADR-0147 Amendment B (t-3966): the opaque keys of an agent's unread items, so the window's Team chat badge counts each post once.
//!
//! A key is the first 8 bytes, read big-endian, of SHA-256 over one of two inputs:
//! - for a copy of a channel post from the hub (it carries the hub's `post_id`): `agora-unread\0post\0` and the `post_id`, so every
//!   copy of one post has the same key on every machine;
//! - for any other item: `agora-unread\0item\0`, this node's salt and the item's inbox number, so local copies that share one inbox
//!   number share a key, and nobody can guess a key from a sender, a machine or a number.
//!
//! The salt is 16 random bytes in the node's data folder ([`SALT_FILE`], owner-only), made at the first start and never sent. It is
//! read back only from a regular file that others can neither read nor write, never through a link; anything else is replaced by a
//! fresh salt. A node that cannot read or make it keys only the posts from the hub: the window counts its other items as before.

use std::io;
use std::path::Path;

use agora_mesh::broker::UnreadItem;

/// The salt's file in the node's data folder.
pub const SALT_FILE: &str = "unread-salt";

/// The node's salt for the keys of items that are not posts from the hub.
pub type Salt = [u8; 16];

/// The salt kept in `data_dir`, made and written (owner-only) when there is none, or when the file is not a regular file of exactly 16
/// bytes that only this user can read and write (a link at its name is never followed, and is replaced).
pub fn open_salt(data_dir: &Path) -> io::Result<Salt> {
    let path = data_dir.join(SALT_FILE);
    match read_salt(&path) {
        Ok(Some(salt)) => return Ok(salt),
        Ok(None) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut salt = Salt::default();
    getrandom::getrandom(&mut salt).map_err(|e| io::Error::other(e.to_string()))?;
    agora_platform::write_private(&path, &salt)?;
    Ok(salt)
}

/// The salt at `path` as `updates.rs`'s `read_private_text` reads a private file: opened without following a link, kept only from a
/// regular file others can neither read nor write, at most 17 bytes read. `None` asks for a fresh salt; a link fails to open
/// (`ELOOP`), and that is a fresh salt too.
fn read_salt(path: &Path) -> io::Result<Option<Salt>> {
    use std::io::Read;
    let file = match agora_platform::open_read_no_follow(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e),
        Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) => {
            return Ok(None)
        }
        Err(e) => return Err(e),
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || agora_platform::others_can_write(&meta)
        || agora_platform::others_can_read(&meta)
    {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(17);
    file.take(17).read_to_end(&mut bytes)?;
    Ok(Salt::try_from(bytes.as_slice()).ok())
}

fn key_of(parts: &[&[u8]]) -> u64 {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    for p in parts {
        ctx.update(p);
    }
    let digest = ctx.finish();
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest.as_ref()[..8]);
    u64::from_be_bytes(first)
}

/// The key of one unread item; none for an item that is not a post from the hub when the node has no salt.
pub fn key(salt: Option<&Salt>, item: &UnreadItem) -> Option<u64> {
    match (&item.post_id, salt) {
        (Some(post_id), _) => Some(key_of(&[b"agora-unread\0post\0", post_id.as_bytes()])),
        (None, Some(salt)) => Some(key_of(&[
            b"agora-unread\0item\0",
            salt,
            &item.number.to_be_bytes(),
        ])),
        (None, None) => None,
    }
}

/// The keys of an agent's newest unread items, in their order (the broker gives at most `agora_protocol::MAX_UNREAD_KEYS`).
pub fn keys(salt: Option<&Salt>, items: &[UnreadItem]) -> Vec<u64> {
    items
        .iter()
        .filter_map(|i| key(salt, i))
        .take(agora_protocol::MAX_UNREAD_KEYS)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const POST: &str = "5f0c2a9e7d3b41c8a6e1f4b2d9c07a13";
    /// The key `schema/fixtures/mesh-unread-keys/` carries for that post.
    const POST_KEY: u64 = 10_719_116_073_732_949_677;

    fn item(number: u64, post_id: Option<&str>) -> UnreadItem {
        UnreadItem {
            number,
            post_id: post_id.map(str::to_string),
        }
    }

    /// Every copy of one post has the fixtures' key whatever its number or salt; other items differ by number and by salt, and a node
    /// with no salt keys only the posts.
    #[test]
    fn a_post_has_one_key_everywhere_and_other_items_are_salted() {
        let (s1, s2) = ([1u8; 16], [2u8; 16]);
        assert_eq!(key(Some(&s1), &item(5, Some(POST))), Some(POST_KEY));
        assert_eq!(key(Some(&s2), &item(9, Some(POST))), Some(POST_KEY));
        assert_eq!(key(None, &item(9, Some(POST))), Some(POST_KEY));
        let a = key(Some(&s1), &item(5, None)).unwrap();
        assert_eq!(
            key(Some(&s1), &item(5, None)),
            Some(a),
            "same number, same salt"
        );
        assert_ne!(key(Some(&s1), &item(6, None)), Some(a));
        assert_ne!(key(Some(&s2), &item(5, None)), Some(a));
        assert_ne!(a, POST_KEY);
        assert_eq!(key(None, &item(5, None)), None);
        assert_eq!(
            keys(None, &[item(7, None), item(6, Some(POST)), item(5, None)]),
            vec![POST_KEY]
        );
    }

    /// The salt is made once and read back the same after a restart; a file that does not hold 16 bytes is made anew.
    #[test]
    fn the_salt_is_kept_across_a_restart() {
        let d = std::env::temp_dir().join(format!("agora-unread-salt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let first = open_salt(&d).unwrap();
        assert_eq!(open_salt(&d).unwrap(), first);
        assert_eq!(std::fs::read(d.join(SALT_FILE)).unwrap(), first.to_vec());
        std::fs::write(d.join(SALT_FILE), b"short").unwrap();
        let again = open_salt(&d).unwrap();
        assert_eq!(std::fs::read(d.join(SALT_FILE)).unwrap().len(), 16);
        assert_eq!(open_salt(&d).unwrap(), again);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A salt others could read is not kept: it is replaced by a fresh one written owner-only; a link at the salt's name is never
    /// followed: it is replaced by a regular owner-only file and its target is left as it was.
    #[cfg(unix)]
    #[test]
    fn a_salt_others_can_read_or_a_link_is_replaced_and_never_followed() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("agora-unread-salt-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join(SALT_FILE);
        let open = [7u8; 16];
        std::fs::write(&file, open).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let fresh = open_salt(&d).unwrap();
        assert_ne!(fresh, open, "a 0644 salt is not kept");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(open_salt(&d).unwrap(), fresh, "the replaced salt is kept");

        let target = d.join("elsewhere");
        let planted = [9u8; 16];
        std::fs::write(&target, planted).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        let salt = open_salt(&d).unwrap();
        assert_ne!(salt, planted, "the link's target is not read");
        let meta = std::fs::symlink_metadata(&file).unwrap();
        assert!(
            meta.file_type().is_file(),
            "the link is replaced by a regular file"
        );
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            std::fs::read(&target).unwrap(),
            planted.to_vec(),
            "the target is untouched"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
