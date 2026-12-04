//! Durable nonce storage shared by signed command families with separate budgets.

use super::NonceSpendError;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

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
        used.retain(|_, exp| *exp >= now);
        Ok(used)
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
        if used.contains_key(&key) {
            return Err(NonceSpendError::Used);
        }
        if used.len() >= capacity
            || per_device.is_some_and(|limit| {
                used.keys()
                    .filter(|key| key.rsplit_once(':').is_some_and(|(id, _)| id == device))
                    .take(limit)
                    .count()
                    >= limit
            })
        {
            return Err(NonceSpendError::Unavailable);
        }
        used.insert(key.clone(), expires_at_ms);
        if let Some(path) = &self.file {
            let saved = serde_json::to_vec(&*used)
                .map_err(|_| NonceSpendError::Unavailable)
                .and_then(|bytes| {
                    agora_platform::write_private_durable(path, &bytes)
                        .map_err(|_| NonceSpendError::Unavailable)
                });
            if saved.is_err() {
                used.remove(&key);
                return saved;
            }
        }
        Ok(())
    }
}
