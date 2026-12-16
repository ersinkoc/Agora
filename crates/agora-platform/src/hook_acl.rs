//! Decide the one ACE edit allowed for a node-owned hook settings object.

use std::io;

const ACCESS_ALLOWED: u8 = 0;
const ACCESS_DENIED: u8 = 1;
const INHERIT_ONLY: u8 = 0x08;
const INHERITED: u8 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Insert(usize),
    Remove(usize),
    Unchanged,
}

pub(crate) struct ApplyFailure {
    pub(crate) error: io::Error,
    pub(crate) rollback_complete: bool,
}

/// Keep trying earlier objects if removing one ACE fails. A failed rollback
/// leaves the durable intent in place so the SID cannot get another grant.
pub(crate) fn apply<T: Copy>(
    objects: impl IntoIterator<Item = T>,
    mut edit: impl FnMut(T, bool) -> io::Result<()>,
) -> Result<(), ApplyFailure> {
    let mut applied = Vec::new();
    for object in objects {
        if let Err(error) = edit(object, true) {
            let mut rollback_error = None;
            for object in applied.into_iter().rev() {
                if let Err(error) = edit(object, false) {
                    rollback_error.get_or_insert(error);
                }
            }
            return Err(ApplyFailure {
                rollback_complete: rollback_error.is_none(),
                error: rollback_error.unwrap_or(error),
            });
        }
        applied.push(object);
    }
    Ok(())
}

/// The owned ACE is an explicit basic allow with this SID and exactly this mask.
/// A pre-existing entry for that SID refuses a new grant. On cleanup, an
/// absent entry is safe to retry, and an ambiguous match is left alone.
pub(crate) fn edit(
    entries: &[&[u8]],
    sid: &[u8],
    shared_sids: &[&[u8]],
    mask: u32,
    grant: bool,
) -> io::Result<Edit> {
    let refuse = || io::Error::from(io::ErrorKind::PermissionDenied);
    let mut existing = None;
    let mut insertion = entries.len();
    let mut last_rank = 0;
    for (index, &bytes) in entries.iter().enumerate() {
        let &[kind, flags, size_lo, size_hi, m0, m1, m2, m3, ref entry_sid @ ..] = bytes else {
            return Err(refuse());
        };
        // The private objects use basic ACEs. Reject a layout whose SID or
        // access semantics this code cannot identify.
        if !matches!(kind, ACCESS_ALLOWED | ACCESS_DENIED)
            || usize::from(u16::from_le_bytes([size_lo, size_hi])) != bytes.len()
            || entry_sid.len() < 8
            || entry_sid[0] != 1
            || entry_sid.len() != 8 + 4 * usize::from(entry_sid[1])
        {
            return Err(refuse());
        }
        let rank = if flags & INHERITED != 0 {
            insertion = insertion.min(index);
            2
        } else if kind == ACCESS_ALLOWED {
            1
        } else {
            0
        };
        let entry_mask = u32::from_le_bytes([m0, m1, m2, m3]);
        if grant
            && (rank < last_rank || (flags & INHERIT_ONLY == 0 && shared_sids.contains(&entry_sid)))
        {
            return Err(refuse());
        }
        last_rank = rank;
        if entry_sid == sid {
            if grant
                || existing.is_some()
                || kind != ACCESS_ALLOWED
                || flags != 0
                || entry_mask != mask
            {
                return Err(refuse());
            }
            existing = Some(index);
        }
    }
    Ok(if grant {
        Edit::Insert(insertion)
    } else {
        existing.map_or(Edit::Unchanged, Edit::Remove)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ace(kind: u8, flags: u8, sid: u8, mask: u32) -> Vec<u8> {
        let mut bytes = vec![kind, flags, 20, 0];
        bytes.extend(mask.to_le_bytes());
        bytes.extend([1, 1, 0, 0, 0, 0, 0, 5, sid, 0, 0, 0]);
        bytes
    }

    #[test]
    fn inserts_after_explicit_entries_and_removes_only_the_exact_grant() {
        let deny = ace(ACCESS_DENIED, 0, 1, 2);
        let allow = ace(ACCESS_ALLOWED, 0, 2, 1);
        let inherited = ace(ACCESS_DENIED, INHERITED, 3, 2);
        let owned = ace(ACCESS_ALLOWED, 0, 4, 1);
        let sid = &owned[8..];
        assert_eq!(
            edit(&[&deny, &allow, &inherited], sid, &[], 1, true).ok(),
            Some(Edit::Insert(2))
        );
        assert_eq!(
            edit(&[&deny, &allow, &owned, &inherited], sid, &[], 1, false).ok(),
            Some(Edit::Remove(2))
        );
        assert_eq!(
            edit(&[&deny, &allow, &inherited], sid, &[], 1, false).ok(),
            Some(Edit::Unchanged)
        );
        assert!(edit(&[&deny, &allow, &owned], sid, &[], 2, false).is_err());
        assert!(edit(&[&deny, &allow, &owned], sid, &[], 1, true).is_err());
        assert!(edit(&[&owned, &owned], sid, &[], 1, false).is_err());
    }

    #[test]
    fn refuses_broad_access_and_unrecognised_or_noncanonical_acls() {
        let shared = ace(ACCESS_ALLOWED, 0, 1, 1);
        let deny = ace(ACCESS_DENIED, 0, 2, 1);
        let inherited = ace(ACCESS_ALLOWED, INHERITED, 1, 1);
        let inherit_only = ace(ACCESS_ALLOWED, INHERIT_ONLY, 1, 1);
        let own_deny = ace(ACCESS_DENIED, 0, 3, 1);
        let unsupported = ace(11, 0, 2, 1);
        let owned = ace(ACCESS_ALLOWED, 0, 3, 1);
        let sid = &owned[8..];
        assert!(edit(&[&shared], sid, &[&shared[8..]], 1, true).is_err());
        assert!(edit(&[&inherited], sid, &[&shared[8..]], 1, true).is_err());
        assert_eq!(
            edit(&[&inherit_only], sid, &[&shared[8..]], 1, true).ok(),
            Some(Edit::Insert(1))
        );
        assert!(edit(&[&own_deny], sid, &[], 1, false).is_err());
        assert!(edit(&[&shared, &deny], sid, &[], 1, true).is_err());
        assert!(edit(&[&unsupported], sid, &[], 1, true).is_err());
        assert!(edit(&[&shared[..19]], sid, &[], 1, true).is_err());
    }

    #[test]
    fn rollback_continues_in_reverse_after_a_cleanup_failure() {
        for fail_cleanup in [false, true] {
            let mut operations = Vec::new();
            let result = apply(1..=4, |object, grant| {
                operations.push((object, grant));
                if (object, grant) == (3, true) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                if fail_cleanup && (object, grant) == (2, false) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            let Some(failure) = result.err() else {
                panic!("a failed grant must be reported");
            };
            assert_eq!(failure.rollback_complete, !fail_cleanup);
            assert_eq!(
                failure.error.kind(),
                if fail_cleanup {
                    io::ErrorKind::Interrupted
                } else {
                    io::ErrorKind::PermissionDenied
                }
            );
            assert_eq!(
                operations,
                [(1, true), (2, true), (3, true), (2, false), (1, false)]
            );
        }
    }
}
