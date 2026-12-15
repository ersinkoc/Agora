//! ADR-0151 Amendment B. Offline replacement within a root-owned, locked staging directory.
//! The system service handles activation and restarts outside this transaction.

use std::path::Path;

use agora_platform::RootUpdateFiles;
use agora_protocol::sshsig::MAX_SIGNATURE_TEXT;

use super::install_state::{InstallState, Recovery, StateError};
use super::signed_release::{asset_name, verify_staged, VerifiedRelease, MAX_CHECKSUM_BYTES};
use crate::release::{self, MANIFEST_FILE, MAX_MANIFEST_BYTES, MAX_PROGRAM_BYTES};

const STATE: &str = "install-state.json";
const MAX_STATE_BYTES: u64 = 4096;

#[derive(Debug)]
pub enum TransactionError {
    ReadState,
    WriteState,
    ReadProgram,
    Submission,
    Replace,
    Verification(agora_protocol::Error),
    State(StateError),
}

impl TransactionError {
    /// Codes for root-local reports. They contain no bytes from the submission or child process.
    pub fn code(&self) -> &'static str {
        use agora_protocol::ErrorCode;
        match self {
            Self::ReadState => "root_update.read_state",
            Self::WriteState => "root_update.write_state",
            Self::ReadProgram => "root_update.read_program",
            Self::Submission => "root_update.submission",
            Self::Replace => "root_update.replace",
            Self::Verification(error) => match error.code {
                ErrorCode::UpdateManifest => "root_update.manifest",
                ErrorCode::UpdateTooLarge => "root_update.too_large",
                _ => "root_update.signature",
            },
            Self::State(error) => match error {
                StateError::InvalidRecord => "root_update.invalid_record",
                StateError::UnexpectedProgram => "root_update.unexpected_program",
                StateError::InProgress => "root_update.in_progress",
                StateError::Downgrade => "root_update.downgrade",
                StateError::ConflictingDigest => "root_update.conflicting_digest",
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    AlreadyInstalled { version: String },
    NeedsRestart { version: String },
}

fn read_state(files: &RootUpdateFiles) -> Result<InstallState, TransactionError> {
    let path = files.staging().join(STATE);
    let bytes = agora_platform::read_small_regular_file_no_follow(&path, MAX_STATE_BYTES)
        .map_err(|_| TransactionError::ReadState)?;
    serde_json::from_slice(&bytes).map_err(|_| TransactionError::ReadState)
}

fn write_state(files: &RootUpdateFiles, state: &InstallState) -> Result<(), TransactionError> {
    let bytes = serde_json::to_vec(state).map_err(|_| TransactionError::WriteState)?;
    agora_platform::write_private_durable(&files.staging().join(STATE), &bytes)
        .map_err(|_| TransactionError::WriteState)
}

fn installed_digest(files: &RootUpdateFiles) -> Result<String, TransactionError> {
    release::file_sha256(files.destination())
        .map(|(_, sha256)| sha256)
        .map_err(|_| TransactionError::ReadProgram)
}

trait Replacement {
    fn state(&self) -> Result<InstallState, TransactionError>;
    fn persist(&mut self, state: &InstallState) -> Result<(), TransactionError>;
    fn destination_digest(&mut self) -> Result<String, TransactionError>;
    fn verified_copy(&mut self, from_inbox: bool) -> Result<VerifiedRelease, TransactionError>;
    fn replace(&mut self) -> Result<(), TransactionError>;
}

struct ProtectedReplacement<'a> {
    files: &'a RootUpdateFiles,
    asset: String,
    key_path: &'a Path,
    target: &'a str,
    channel: &'a str,
}

impl Replacement for ProtectedReplacement<'_> {
    fn state(&self) -> Result<InstallState, TransactionError> {
        read_state(self.files)
    }

    fn persist(&mut self, state: &InstallState) -> Result<(), TransactionError> {
        write_state(self.files, state)
    }

    fn destination_digest(&mut self) -> Result<String, TransactionError> {
        installed_digest(self.files)
    }

    fn verified_copy(&mut self, from_inbox: bool) -> Result<VerifiedRelease, TransactionError> {
        if from_inbox {
            let asset = &self.asset;
            for (file, max) in [
                (MANIFEST_FILE.to_owned(), MAX_MANIFEST_BYTES as u64),
                (format!("{MANIFEST_FILE}.sig"), MAX_SIGNATURE_TEXT as u64),
                (format!("{asset}.sha256"), MAX_CHECKSUM_BYTES as u64),
                (format!("{asset}.sig"), MAX_SIGNATURE_TEXT as u64),
                (asset.clone(), MAX_PROGRAM_BYTES),
            ] {
                self.files
                    .copy_asset(&file, max)
                    .map_err(|_| TransactionError::Submission)?;
            }
        }
        verify_staged(
            self.files.staging(),
            self.key_path,
            self.target,
            self.channel,
        )
        .map_err(TransactionError::Verification)
    }

    fn replace(&mut self) -> Result<(), TransactionError> {
        self.files
            .install_verified_asset(&self.asset)
            .map_err(|_| TransactionError::Replace)
    }
}

/// Verify and replace an incoming release, or recover an interrupted replacement. The caller
/// holds `files` through restart handoff and records its success with `record_restart`.
pub fn apply_release(
    files: &RootUpdateFiles,
    key_path: &Path,
    target: &str,
    channel: &str,
) -> Result<Outcome, TransactionError> {
    apply(&mut ProtectedReplacement {
        asset: asset_name(target).map_err(TransactionError::Verification)?,
        files,
        key_path,
        target,
        channel,
    })
}

fn apply(replacement: &mut impl Replacement) -> Result<Outcome, TransactionError> {
    let mut state = replacement.state()?;
    let digest = replacement.destination_digest()?;
    match state.recovery(&digest).map_err(TransactionError::State)? {
        Recovery::Restart { version } => {
            return Ok(Outcome::NeedsRestart {
                version: version.into(),
            })
        }
        Recovery::Replace { version, sha256 } => {
            let staged = replacement.verified_copy(false)?;
            if staged.sha256() != sha256 || staged.version() != version {
                return Err(TransactionError::State(StateError::InvalidRecord));
            }
        }
        Recovery::Ready => {
            let staged = replacement.verified_copy(true)?;
            if !state
                .begin(&digest, &staged)
                .map_err(TransactionError::State)?
            {
                return Ok(Outcome::AlreadyInstalled {
                    version: staged.version().into(),
                });
            }
            replacement.persist(&state)?;
        }
    }

    replacement.replace()?;
    match state
        .recovery(&replacement.destination_digest()?)
        .map_err(TransactionError::State)?
    {
        Recovery::Restart { version } => Ok(Outcome::NeedsRestart {
            version: version.into(),
        }),
        _ => Err(TransactionError::State(StateError::UnexpectedProgram)),
    }
}

/// Called only after handing off the fixed service restart as the configured user.
pub fn record_restart(files: &RootUpdateFiles) -> Result<(), TransactionError> {
    finish_restart(read_state(files)?, &installed_digest(files)?, |state| {
        write_state(files, state)
    })
}

fn finish_restart(
    mut state: InstallState,
    digest: &str,
    persist: impl FnOnce(&InstallState) -> Result<(), TransactionError>,
) -> Result<(), TransactionError> {
    state.restarted(digest).map_err(TransactionError::State)?;
    persist(&state)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Failure {
        Write,
        Replace,
        ReadAfterReplace,
    }

    struct Scratch {
        saved: Vec<u8>,
        installed_sha: String,
        candidate: VerifiedRelease,
        fail: Option<Failure>,
        submissions: usize,
    }

    impl Scratch {
        fn new() -> Self {
            let installed = VerifiedRelease {
                version: "0.3.78".into(),
                sha256: "a".repeat(64),
            };
            Self {
                saved: serde_json::to_vec(&InstallState::from_installed(&installed)).unwrap(),
                installed_sha: installed.sha256,
                candidate: VerifiedRelease {
                    version: "0.3.79".into(),
                    sha256: "b".repeat(64),
                },
                fail: None,
                submissions: 0,
            }
        }

        fn trips(&mut self, failure: Failure) -> bool {
            if self.fail == Some(failure) {
                self.fail = None;
                return true;
            }
            false
        }

        fn restart(&mut self) -> Result<(), TransactionError> {
            let state = self.state()?;
            let digest = self.installed_sha.clone();
            finish_restart(state, &digest, |state| self.persist(state))
        }
    }

    impl Replacement for Scratch {
        fn state(&self) -> Result<InstallState, TransactionError> {
            Ok(serde_json::from_slice(&self.saved).unwrap())
        }

        fn persist(&mut self, state: &InstallState) -> Result<(), TransactionError> {
            if self.trips(Failure::Write) {
                return Err(TransactionError::WriteState);
            }
            self.saved = serde_json::to_vec(state).unwrap();
            Ok(())
        }

        fn destination_digest(&mut self) -> Result<String, TransactionError> {
            if self.installed_sha == self.candidate.sha256()
                && self.trips(Failure::ReadAfterReplace)
            {
                return Err(TransactionError::ReadProgram);
            }
            Ok(self.installed_sha.clone())
        }

        fn verified_copy(&mut self, from_inbox: bool) -> Result<VerifiedRelease, TransactionError> {
            self.submissions += usize::from(from_inbox);
            Ok(VerifiedRelease {
                version: self.candidate.version.clone(),
                sha256: self.candidate.sha256.clone(),
            })
        }

        fn replace(&mut self) -> Result<(), TransactionError> {
            assert!(matches!(
                self.state()?.recovery(&self.installed_sha).unwrap(),
                Recovery::Replace { .. }
            ));
            if self.trips(Failure::Replace) {
                return Err(TransactionError::Replace);
            }
            self.installed_sha = self.candidate.sha256.clone();
            Ok(())
        }
    }

    #[test]
    fn a_failed_prepare_replace_or_digest_check_recovers_from_the_durable_state() {
        for (failure, code, submissions, changed) in [
            (Failure::Write, "root_update.write_state", 2, false),
            (Failure::Replace, "root_update.replace", 1, false),
            (
                Failure::ReadAfterReplace,
                "root_update.read_program",
                1,
                true,
            ),
        ] {
            let mut scratch = Scratch::new();
            scratch.fail = Some(failure);
            assert_eq!(apply(&mut scratch).unwrap_err().code(), code);
            assert_eq!(scratch.installed_sha == scratch.candidate.sha256(), changed);
            assert_eq!(
                apply(&mut scratch).unwrap(),
                Outcome::NeedsRestart {
                    version: "0.3.79".into()
                }
            );
            assert_eq!(scratch.submissions, submissions);
        }
    }

    #[test]
    fn a_failed_restart_record_leaves_restart_pending_until_a_durable_completion() {
        let mut scratch = Scratch::new();
        assert_eq!(
            apply(&mut scratch).unwrap(),
            Outcome::NeedsRestart {
                version: "0.3.79".into()
            }
        );
        scratch.fail = Some(Failure::Write);
        assert_eq!(
            scratch.restart().unwrap_err().code(),
            "root_update.write_state"
        );
        assert_eq!(
            apply(&mut scratch).unwrap(),
            Outcome::NeedsRestart {
                version: "0.3.79".into()
            }
        );
        scratch.restart().unwrap();
        assert_eq!(
            apply(&mut scratch).unwrap(),
            Outcome::AlreadyInstalled {
                version: "0.3.79".into()
            }
        );
    }

    #[test]
    fn a_different_verified_stage_cannot_replace_the_pending_release() {
        let mut scratch = Scratch::new();
        scratch.fail = Some(Failure::Replace);
        assert!(matches!(
            apply(&mut scratch),
            Err(TransactionError::Replace)
        ));
        scratch.candidate.sha256 = "c".repeat(64);
        assert!(matches!(
            apply(&mut scratch),
            Err(TransactionError::State(StateError::InvalidRecord))
        ));
        assert_eq!(scratch.installed_sha, "a".repeat(64));
        assert_eq!(scratch.submissions, 1);
    }
}
