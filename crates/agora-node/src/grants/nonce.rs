//! Durable nonce storage shared by signed command families with separate budgets.

use super::NonceSpendError;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// How many used nonces are kept past their end. The clock may read ahead for a while and then be set right (F517951): what ended by it
/// is still good then, and must still be known as used. Those that end last are kept.
const KEPT_ENDED: usize = 256;

#[derive(Default)]
pub(super) struct NonceStore {
    used: Mutex<BTreeMap<String, u64>>,
    file: Option<PathBuf>,
}

impl NonceStore {
    pub(super) fn set_file(&mut self, path: PathBuf) {
        self.file = Some(path);
    }

    pub(super) fn live(
        &self,
        now: u64,
    ) -> Result<MutexGuard<'_, BTreeMap<String, u64>>, NonceSpendError> {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = &self.file {
            match std::fs::read(path) {
                Ok(bytes) => {
                    if bytes.len() > 2 * 1024 * 1024 {
                        return Err(NonceSpendError::Unavailable);
                    }
                    let saved: BTreeMap<String, u64> =
                        serde_json::from_slice(&bytes).map_err(|_| NonceSpendError::Unavailable)?;
                    used.extend(saved);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(NonceSpendError::Unavailable),
            }
        }
        let mut ended: Vec<u64> = used.values().copied().filter(|exp| *exp < now).collect();
        if ended.len() > KEPT_ENDED {
            ended.sort_unstable_by(|a, b| b.cmp(a));
            let oldest = ended[KEPT_ENDED - 1];
            used.retain(|_, exp| *exp >= oldest);
        }
        Ok(used)
    }

    /// Whether `nonce` of `device` was used and its end is still to come: one that ended may be used anew ([`Self::spend`]).
    pub(super) fn used(
        &self,
        device: &str,
        nonce: &str,
        now: u64,
    ) -> Result<bool, NonceSpendError> {
        let used = self.live(now)?;
        Ok(used
            .get(&format!("{device}:{nonce}"))
            .is_some_and(|exp| *exp >= now))
    }

    pub(super) fn spend(
        &self,
        device: &str,
        nonce: &str,
        expires_at_ms: u64,
        now: u64,
        capacity: usize,
        per_device: Option<usize>,
    ) -> Result<(), NonceSpendError> {
        let key = format!("{device}:{nonce}");
        let mut used = self.live(now)?;
        if used.get(&key).is_some_and(|exp| *exp >= now) {
            return Err(NonceSpendError::Used);
        }
        let live = || {
            used.iter()
                .filter(|(_, exp)| **exp >= now)
                .map(|(key, _)| key)
        };
        if live().count() >= capacity
            || per_device.is_some_and(|limit| {
                live()
                    .filter(|key| key.rsplit_once(':').is_some_and(|(id, _)| id == device))
                    .take(limit)
                    .count()
                    >= limit
            })
        {
            return Err(NonceSpendError::Unavailable);
        }
        let before = used.insert(key.clone(), expires_at_ms);
        if let Some(path) = &self.file {
            let saved = serde_json::to_vec(&*used)
                .map_err(|_| NonceSpendError::Unavailable)
                .and_then(|bytes| {
                    agora_platform::write_private_durable(path, &bytes)
                        .map_err(|_| NonceSpendError::Unavailable)
                });
            if saved.is_err() {
                match before {
                    Some(ended) => used.insert(key, ended),
                    None => used.remove(&key),
                };
                return saved;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;
    const NOW: u64 = 1_900_000_000_000;

    /// F517951: a signed action is good for some minutes. A clock that reads an hour ahead for one other action, and is then set right,
    /// does not make a used one good again; across a restart either.
    #[test]
    fn a_used_nonce_is_known_after_the_clock_read_ahead_and_was_set_right() {
        let dir = std::env::temp_dir().join(format!("agora-nonce-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let open = || {
            let mut store = NonceStore::default();
            store.set_file(dir.join("nonces"));
            store
        };
        let spend = |s: &NonceStore, nonce: &str, expires, now| {
            s.spend("dev", nonce, expires, now, 4096, None)
        };
        let store = open();
        assert_eq!(spend(&store, "one", NOW + 5 * MIN, NOW), Ok(()));
        let ahead = NOW + 60 * MIN;
        assert_eq!(spend(&store, "two", ahead + 5 * MIN, ahead), Ok(()));
        let again = [&store, &open()].map(|s| spend(s, "one", NOW + 5 * MIN, NOW + MIN));
        std::fs::remove_dir_all(&dir).unwrap();
        for r in again {
            assert_eq!(r, Err(NonceSpendError::Used));
        }
    }

    /// An ended nonce that is kept does not count as used, and stays as it was when using it anew could not be saved.
    #[test]
    fn an_ended_nonce_may_be_used_anew_and_a_failed_save_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("agora-nonce-ended-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = NonceStore::default();
        assert_eq!(store.spend("dev", "one", NOW, NOW, 4096, None), Ok(()));
        assert_eq!(store.used("dev", "one", NOW), Ok(true));
        assert_eq!(store.used("dev", "one", NOW + 1), Ok(false));
        // No such folder: nothing can be saved.
        store.set_file(dir.join("nonces"));
        let anew = |s: &NonceStore| s.spend("dev", "one", NOW + MIN, NOW + 1, 4096, None);
        assert_eq!(anew(&store), Err(NonceSpendError::Unavailable));
        assert_eq!(store.live(NOW).unwrap().get("dev:one"), Some(&NOW));
        std::fs::create_dir(&dir).unwrap();
        let saved = anew(&store);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(saved, Ok(()));
        assert_eq!(store.used("dev", "one", NOW + 1), Ok(true));
    }

    /// What ended takes no place from what is live, and only so much of it is kept.
    #[test]
    fn ended_nonces_are_bounded_and_do_not_count_as_live() {
        let store = NonceStore::default();
        for i in 0..1000u64 {
            assert_eq!(
                store.spend("dev", &i.to_string(), NOW + i, NOW + i, 1, Some(1)),
                Ok(())
            );
        }
        assert_eq!(
            store.spend("dev", "x", NOW + 999, NOW + 999, 1, None),
            Err(NonceSpendError::Unavailable)
        );
        assert!(store.live(NOW + 1000).unwrap().len() <= KEPT_ENDED);
    }
}
