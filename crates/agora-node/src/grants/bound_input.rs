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
        {
            return Err(invalid());
        }
        let refusal = if self.limits.is_limited(&a.device_id) {
            Some(Error::new(ErrorCode::AuthForbidden).with("action", CAPABILITY))
        } else if a.expires_at_ms <= now {
            Some(Error::new(ErrorCode::ApprovalExpired).with("approval_id", CAPABILITY))
        } else {
            None
        };
        if let Some(refusal) = refusal {
            // Authenticate before disclosing the refusal without treating it as device use.
            self.approvals.trust_generation();
            return Err(self
                .approvals
                .vouches(&a.device_id, message, &a.signature)
                .map_or_else(invalid, |_| refusal));
        }
        // A check, not a use (t-3542): the caller renews the device with `renew_bound_use` once the nonce's spend accepted the
        // request, so a replay the spend refuses renews nothing.
        if !self
            .approvals
            .check_device(&a.device_id, message, &a.signature)
        {
            return Err(invalid());
        }
        Ok(())
    }

    /// A bound action [`Self::verify_bound_action`] verified was accepted: its nonce was spent. That is a use (ADR-0061).
    pub(crate) fn renew_bound_use(&self, a: &v1::DirectoryAuthorization) {
        self.approvals.renew_use(&a.device_id);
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
    fn expiry_refusal_leaves_device_trust_unchanged() {
        use crate::approvals::{P256Verifier, TRUSTED_DEVICES_FILE};
        use crate::device_trust::{confirm, endorse_message, read_entries, DeviceTrust};
        use ring::rand::{SecureRandom, SystemRandom};
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

        let rng = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = || {
            let material = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).unwrap();
            EcdsaKeyPair::from_pkcs8(algorithm, material.as_ref(), &rng).unwrap()
        };
        let owner = key();
        let device = key();
        let sign =
            |key: &EcdsaKeyPair, bytes: &[u8]| key.sign(&rng, bytes).unwrap().as_ref().to_vec();
        let mut random = [0; 8];
        rng.fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "agora-bound-trust-{}",
            crate::device_trust::hex(&random)
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join(TRUSTED_DEVICES_FILE);
        confirm(&file, "fixture-owner", owner.public_key().as_ref(), true).unwrap();

        let node = "fixture-node";
        let now = now_ms();
        let id = "fixture-browser";
        let trust = Arc::new(DeviceTrust::new(node, &file));
        let original_expiry = now + 24 * 60 * 60 * 1000;
        let mut endorsement = v1::DeviceEndorsement {
            device_id: id.into(),
            name: "Fixture browser".into(),
            public_key: device.public_key().as_ref().to_vec(),
            endorser_device_id: "fixture-owner".into(),
            issued_at_ms: now,
            expires_at_ms: original_expiry,
            ..Default::default()
        };
        endorsement.signature = sign(&owner, &endorse_message(&endorsement));
        trust.endorse(&endorsement, now).unwrap();
        let approvals = Arc::new(NodeApprovals::new(
            node,
            Box::new(P256Verifier::load(&file).0),
        ));
        approvals.follow_trust_file(&file);
        approvals.set_device_trust(trust);
        let grants = Grants::new(node, approvals, SignedCommands(Vec::new()));
        let expires = || {
            read_entries(&file)
                .0
                .into_iter()
                .find(|entry| entry.id == id)
                .unwrap()
                .expires_ms
                .unwrap()
        };
        let verify = |expires_at_ms, signed: bool| {
            let message = format!("fixture bound authorization {expires_at_ms}");
            let mut action = authorization(id, 1);
            action.expires_at_ms = expires_at_ms;
            action.signature = if signed {
                sign(&device, message.as_bytes())
            } else {
                vec![0; 64]
            };
            grants.verify_bound_action(&action, message.as_bytes(), now)
        };

        assert_eq!(
            verify(now, true).unwrap_err().code,
            ErrorCode::ApprovalExpired
        );
        assert_eq!(expires(), original_expiry);
        assert_eq!(
            verify(now, false).unwrap_err().code,
            ErrorCode::ApprovalSignatureInvalid
        );
        assert_eq!(expires(), original_expiry);
        verify(now + 60_000, true).unwrap();
        assert_eq!(
            expires(),
            original_expiry,
            "a verified action is renewed only once it is accepted"
        );
        grants.renew_bound_use(&authorization(id, 1));
        assert!(expires() > original_expiry);
        std::fs::remove_dir_all(root).unwrap();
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
