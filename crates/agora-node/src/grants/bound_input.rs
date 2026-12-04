//! ADR-0153 authorization shares durable nonce storage code. Status reads have their own bounded store.

use super::*;

const CAPABILITY: &str = agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1;
const STATUS_NONCES_PER_NODE: usize = 256;
const STATUS_NONCES_PER_DEVICE: usize = 32;

impl Grants {
    pub(crate) fn verify_bound_action(
        &self,
        authorization: &v1::DirectoryAuthorization,
        message: &[u8],
        now: u64,
    ) -> Result<(), Error> {
        let a = authorization;
        let invalid =
            || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", CAPABILITY);
        if a.device_id.is_empty()
            || a.device_id.len() > 256
            || a.device_id.contains('\0')
            || a.signature.len() != 64
            || a.nonce.len() != 32
            || !a.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || a.expires_at_ms > now.saturating_add(5 * 60 * 1000)
            || !self
                .approvals
                .verify_device(&a.device_id, message, &a.signature)
        {
            return Err(invalid());
        }
        if self.limits.is_limited(&a.device_id) {
            return Err(Error::new(ErrorCode::AuthForbidden).with("action", CAPABILITY));
        }
        if a.expires_at_ms <= now {
            return Err(Error::new(ErrorCode::ApprovalExpired).with("approval_id", CAPABILITY));
        }
        Ok(())
    }

    /// Tag the nonce in the shared store so a different signed action can never look like an earlier accepted input.
    pub(crate) fn spend_bound_submit(
        &self,
        a: &v1::DirectoryAuthorization,
        now: u64,
    ) -> Result<bool, Error> {
        recorded(self.spend_nonce(&a.device_id, &submit_nonce(&a.nonce), a.expires_at_ms, now))
    }

    pub(crate) fn spend_bound_status(
        &self,
        a: &v1::DirectoryAuthorization,
        now: u64,
    ) -> Result<bool, Error> {
        recorded(self.preview_status_nonces.spend(
            &a.device_id,
            &a.nonce,
            a.expires_at_ms,
            now,
            STATUS_NONCES_PER_NODE,
            Some(STATUS_NONCES_PER_DEVICE),
        ))
    }

    pub(crate) fn bound_nonce_used(
        &self,
        device: &str,
        nonce: &str,
        now: u64,
    ) -> Result<bool, Error> {
        let used = self
            .directory_nonces
            .live(now)
            .map_err(|_| nonce_unavailable())?;
        Ok(used.contains_key(&format!("{device}:{}", submit_nonce(nonce))))
    }
}

// Distinguish a known spent nonce from an unreadable or full store.
fn recorded(result: Result<(), NonceSpendError>) -> Result<bool, Error> {
    match result {
        Ok(()) => Ok(true),
        Err(NonceSpendError::Used) => Ok(false),
        Err(NonceSpendError::Unavailable) => Err(nonce_unavailable()),
    }
}

fn submit_nonce(nonce: &str) -> String {
    format!("preview-input:{nonce}")
}

fn nonce_unavailable() -> Error {
    Error::new(ErrorCode::Internal).with("incident_id", "agent.prompt_bound.nonce")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct NoDevice;

    impl crate::approvals::Verifier for NoDevice {
        fn verify(&self, _: &str, _: &[u8], _: &[u8]) -> bool {
            false
        }
    }

    fn grants() -> Grants {
        let node = "fixture-node";
        Grants::new(
            node,
            Arc::new(NodeApprovals::new(node, Box::new(NoDevice))),
            SignedCommands(Vec::new()),
        )
    }

    fn authorization(device: &str, number: usize) -> v1::DirectoryAuthorization {
        v1::DirectoryAuthorization {
            device_id: device.into(),
            nonce: format!("{number:032x}"),
            expires_at_ms: 60_000,
            ..Default::default()
        }
    }

    #[test]
    fn status_limits_are_durable_and_leave_other_signed_actions_available() {
        let mut random = [0; 8];
        getrandom::getrandom(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "agora-status-nonces-{}",
            crate::device_trust::hex(&random)
        ));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("nonces");
        let device = "fixture-device";
        let limited = authorization(device, STATUS_NONCES_PER_DEVICE);
        {
            let grants = grants().with_directory_nonce_file(path.clone());
            for number in 0..STATUS_NONCES_PER_DEVICE {
                assert!(grants
                    .spend_bound_status(&authorization(device, number), 1)
                    .unwrap());
            }
            assert!(grants.spend_bound_status(&limited, 1).is_err());
            assert!(grants.spend_bound_submit(&limited, 1).unwrap());
        }
        let reopened = grants().with_directory_nonce_file(path);
        assert!(!reopened
            .spend_bound_status(&authorization(device, 0), 2)
            .unwrap());
        assert!(reopened.spend_bound_status(&limited, 2).is_err());
        assert!(reopened
            .spend_bound_status(&authorization("another-device", 0), 2)
            .unwrap());
        assert!(!reopened.spend_bound_submit(&limited, 2).unwrap());
        assert!(reopened
            .spend_nonce(device, "ordinary-nonce", 60_000, 2)
            .is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn status_has_a_node_limit_separate_from_submit() {
        let grants = grants();
        for number in 0..STATUS_NONCES_PER_NODE {
            let device = format!("device-{}", number / STATUS_NONCES_PER_DEVICE);
            assert!(grants
                .spend_bound_status(&authorization(&device, number), 1)
                .unwrap());
        }
        let extra = authorization("extra-device", 0);
        assert!(grants.spend_bound_status(&extra, 1).is_err());
        assert!(grants.spend_bound_submit(&extra, 1).unwrap());
    }
}
