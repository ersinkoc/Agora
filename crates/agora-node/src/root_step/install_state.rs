//! ADR-0151 Amendment B. Recovery decisions derived from the root-owned transaction and the
//! digest of the program at the protected destination.

use std::cmp::Ordering;

use super::signed_release::VerifiedRelease;

#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct ReleaseStamp {
    version: String,
    sha256: String,
}

impl ReleaseStamp {
    fn new(release: &VerifiedRelease) -> Self {
        Self {
            version: release.version().to_owned(),
            sha256: release.sha256().to_owned(),
        }
    }

    fn valid(&self) -> bool {
        agora_protocol::release::version_shape(&self.version)
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// A pending record must be saved durably before replacement. The caller saves the completed
/// record only after handing off the restart. The stored transaction needs no inbox to resume.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct InstallState {
    installed: ReleaseStamp,
    pending: Option<ReleaseStamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    InvalidRecord,
    UnexpectedProgram,
    InProgress,
    Downgrade,
    ConflictingDigest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery<'a> {
    Ready,
    Replace { version: &'a str, sha256: &'a str },
    Restart { version: &'a str },
}

impl InstallState {
    pub(super) fn version(&self) -> Result<&str, StateError> {
        self.installed
            .valid()
            .then_some(self.installed.version.as_str())
            .ok_or(StateError::InvalidRecord)
    }

    pub fn from_installed(release: &VerifiedRelease) -> Self {
        Self {
            installed: ReleaseStamp::new(release),
            pending: None,
        }
    }

    pub fn recovery(&self, destination_sha: &str) -> Result<Recovery<'_>, StateError> {
        if !self.installed.valid() {
            return Err(StateError::InvalidRecord);
        }
        let Some(pending) = &self.pending else {
            return if self.installed.sha256 == destination_sha {
                Ok(Recovery::Ready)
            } else {
                Err(StateError::UnexpectedProgram)
            };
        };
        if !pending.valid()
            || !agora_protocol::release::newer(&pending.version, &self.installed.version)
            || pending.sha256 == self.installed.sha256
        {
            return Err(StateError::InvalidRecord);
        }
        if pending.sha256 == destination_sha {
            Ok(Recovery::Restart {
                version: &pending.version,
            })
        } else if self.installed.sha256 == destination_sha {
            Ok(Recovery::Replace {
                version: &pending.version,
                sha256: &pending.sha256,
            })
        } else {
            Err(StateError::UnexpectedProgram)
        }
    }

    /// Returns true when a new transaction needs to be saved. An already installed release with
    /// the same digest is a no-op. An unfinished transaction must be recovered first.
    pub fn begin(
        &mut self,
        destination_sha: &str,
        candidate: &VerifiedRelease,
    ) -> Result<bool, StateError> {
        if self.recovery(destination_sha)? != Recovery::Ready {
            return Err(StateError::InProgress);
        }
        let same_bytes = self.installed.sha256 == candidate.sha256();
        match agora_protocol::release::order(candidate.version(), &self.installed.version) {
            Ordering::Less => Err(StateError::Downgrade),
            Ordering::Equal if same_bytes => Ok(false),
            Ordering::Equal => Err(StateError::ConflictingDigest),
            Ordering::Greater if same_bytes => Err(StateError::ConflictingDigest),
            Ordering::Greater => {
                self.pending = Some(ReleaseStamp::new(candidate));
                Ok(true)
            }
        }
    }

    pub(super) fn repair(&mut self, verified: &VerifiedRelease) -> Result<(), StateError> {
        let digest = verified.sha256();
        let recovery = self.recovery(digest);
        let floor = match recovery {
            Ok(Recovery::Replace { .. } | Recovery::Restart { .. }) => {
                return Err(StateError::InProgress);
            }
            Ok(Recovery::Ready) | Err(StateError::UnexpectedProgram) => {
                self.pending.as_ref().unwrap_or(&self.installed)
            }
            Err(error) => return Err(error),
        };
        match agora_protocol::release::order(verified.version(), &floor.version) {
            Ordering::Less => return Err(StateError::Downgrade),
            Ordering::Equal if floor.sha256 != digest => return Err(StateError::ConflictingDigest),
            _ => {}
        }
        self.installed = ReleaseStamp::new(verified);
        self.pending = None;
        Ok(())
    }

    pub fn restarted(&mut self, destination_sha: &str) -> Result<(), StateError> {
        if !matches!(self.recovery(destination_sha)?, Recovery::Restart { .. }) {
            return Err(StateError::UnexpectedProgram);
        }
        self.installed = self.pending.take().ok_or(StateError::InvalidRecord)?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn release(version: &str, digit: &str) -> VerifiedRelease {
        VerifiedRelease {
            version: version.into(),
            sha256: digit.repeat(64),
        }
    }

    #[test]
    fn a_restart_can_resume_after_replacement_without_an_inbox() {
        let old = release("0.3.9", "a");
        let new = release("0.3.10", "b");
        let mut state = InstallState::from_installed(&old);
        assert_eq!(state.begin(old.sha256(), &new), Ok(true));
        let wire = serde_json::to_string(&state).unwrap();
        let mut recovered: InstallState = serde_json::from_str(&wire).unwrap();
        assert_eq!(
            recovered.recovery(old.sha256()),
            Ok(Recovery::Replace {
                version: new.version(),
                sha256: new.sha256()
            })
        );
        assert_eq!(
            recovered.restarted(old.sha256()),
            Err(StateError::UnexpectedProgram)
        );
        assert_eq!(
            recovered.recovery(new.sha256()),
            Ok(Recovery::Restart {
                version: new.version()
            })
        );
        assert_eq!(
            recovered.begin(new.sha256(), &old),
            Err(StateError::InProgress)
        );
        recovered.restarted(new.sha256()).unwrap();
        assert_eq!(
            recovered.begin(new.sha256(), &old),
            Err(StateError::Downgrade)
        );
        assert_eq!(recovered.begin(new.sha256(), &new), Ok(false));
    }

    #[test]
    fn invalid_pending_state_and_unexpected_bytes_fail_closed() {
        let installed = release("0.3.78", "a");
        let mut state = InstallState::from_installed(&installed);
        assert_eq!(
            state.recovery(&"f".repeat(64)),
            Err(StateError::UnexpectedProgram)
        );
        assert_eq!(
            state.begin(installed.sha256(), &release("0.3.78", "c")),
            Err(StateError::ConflictingDigest)
        );
        state.pending = Some(ReleaseStamp::new(&release("0.3.77", "b")));
        assert_eq!(
            state.recovery(installed.sha256()),
            Err(StateError::InvalidRecord)
        );
    }
}
