//! t-11636 slice 3 (ADR-0160 Amendment D): the kept confined start is Windows's ([`crate::HOLDER_KEEPS_START`]). Elsewhere the same
//! names exist and refuse with `Unsupported`, so the holder compiles on every system and answers `StartKept` `NotHere`.
#![allow(dead_code)]

use std::io;

use crate::{HeldProcess, HeldTerminal, ProcessWatch, PtyConfig};

fn unsupported() -> io::Error {
    io::Error::from(io::ErrorKind::Unsupported)
}

/// A token the node put in this process's table (Windows only).
#[derive(Debug)]
pub struct KeptToken(());

impl KeptToken {
    pub fn import(_value: u64) -> io::Result<Self> {
        Err(unsupported())
    }
}

/// For the holder's tests only (Windows only).
#[doc(hidden)]
pub fn token_for_tests() -> io::Result<u64> {
    Err(unsupported())
}

/// Test-only (Windows only).
#[doc(hidden)]
pub fn handle_is_open_for_tests(_value: u64) -> bool {
    false
}

/// A kept start, created suspended (Windows only).
pub struct SuspendedStart(());

// Mirror the Windows drop contract so the holder can end a start before replying or detaching.
impl Drop for SuspendedStart {
    fn drop(&mut self) {}
}

/// What a kept start is once it runs.
pub enum Resumed {
    Terminal(HeldTerminal),
    Process(HeldProcess),
}

impl SuspendedStart {
    pub fn terminal(_config: &PtyConfig, _token: KeptToken) -> io::Result<Self> {
        Err(unsupported())
    }
    pub fn pipes(
        _argv: &[String],
        _cwd: Option<&std::path::Path>,
        _env: &[(String, String)],
        _token: KeptToken,
    ) -> io::Result<Self> {
        Err(unsupported())
    }
    pub fn pid(&self) -> u32 {
        0
    }
    pub fn job_name(&self) -> &str {
        ""
    }
    pub fn export_to<'a>(&self, _peer: &'a ProcessWatch) -> io::Result<ExportedKept<'a>> {
        Err(unsupported())
    }
    pub fn resume(self) -> io::Result<Resumed> {
        Err(unsupported())
    }
}

/// A kept start's handles in the node for one frame (Windows only).
pub struct ExportedKept<'a>(std::marker::PhantomData<&'a ()>);

impl ExportedKept<'_> {
    pub fn process(&self) -> u64 {
        0
    }
    pub fn job(&self) -> u64 {
        0
    }
    pub fn terminal(&self) -> Vec<u8> {
        Vec::new()
    }
    pub fn delivered(self) {}
}

/// The node's token for one kept start (Windows only).
pub struct HolderToken(());

impl HolderToken {
    #[doc(hidden)]
    pub fn for_tests(_holder: &ProcessWatch) -> io::Result<Self> {
        Err(unsupported())
    }
    pub fn planned(&self) -> &[String] {
        &[]
    }
    pub fn push<'a>(
        &self,
        _holder: &'a ProcessWatch,
        _started: u64,
    ) -> io::Result<PushedToken<'a>> {
        Err(unsupported())
    }
}

/// A token copy in the holder's table (Windows only).
pub struct PushedToken<'a>(std::marker::PhantomData<&'a ()>);

impl PushedToken<'_> {
    pub fn value(&self) -> u64 {
        0
    }
    pub fn sent(self) {}
}

/// The process and job a `SpawnedKept` names (Windows only).
#[derive(Debug)]
pub struct KeptCopies(());

// Mirror the Windows drop contract so the node can release the copies before sending Stop.
impl Drop for KeptCopies {
    fn drop(&mut self) {}
}

impl KeptCopies {
    pub fn import(_holder_pid: u32, _pid: u32, _process: u64, _job: u64) -> io::Result<Self> {
        Err(unsupported())
    }
    pub fn check(&self, _planned: &[String]) -> io::Result<u64> {
        Err(unsupported())
    }
    #[doc(hidden)]
    pub fn values_for_tests(&self) -> (u64, u64) {
        (0, 0)
    }
}

/// An agent's confinement made for a kept start (Windows only).
#[derive(Debug)]
pub struct KeptConfinement(());

// Mirror the Windows drop contract: until `keep`, dropping it takes the grants back.
impl Drop for KeptConfinement {
    fn drop(&mut self) {}
}

impl KeptConfinement {
    pub fn new(
        _sandbox: &crate::Sandbox,
        _identity: Option<&str>,
        _holder: &ProcessWatch,
        _holder_start: u64,
    ) -> io::Result<Self> {
        Err(unsupported())
    }
    pub fn token(&self) -> &HolderToken {
        &HolderToken(())
    }
    pub fn sid(&self) -> &str {
        ""
    }
    pub fn set_owner(&self, _owner: Option<(u32, u64)>) -> io::Result<()> {
        Err(unsupported())
    }
    pub fn keep(&mut self) {}
    pub fn end(&mut self, _job_name: &str) -> io::Result<()> {
        Err(unsupported())
    }
    pub fn git_config_env(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    pub fn grant_hook_settings(
        &self,
        _request: &crate::HookSettings,
        _copies: &KeptCopies,
        _holder: (u32, u64),
        _job_name: &str,
    ) -> io::Result<KeptGrant> {
        Err(unsupported())
    }
}

/// The hook settings grant of a kept start (Windows only).
#[derive(Debug)]
pub struct KeptGrant(());

// Mirror the Windows type: the node drops it explicitly.
impl Drop for KeptGrant {
    fn drop(&mut self) {}
}

impl KeptGrant {
    pub fn take_back(&self) -> io::Result<()> {
        Err(unsupported())
    }
}

/// t-11636 slice 5: a kept agent's take-up check (Windows only): nothing is kept here, so nothing checks out.
pub fn kept_take_up_check(
    _pid: u32,
    _holder: (u32, u64),
    _job: &str,
    _profile: &crate::Sandbox,
) -> Result<crate::KeptTakeUp, crate::KeptTakeUpRefusal> {
    Err(crate::KeptTakeUpRefusal::Unreadable)
}

/// t-11636 slice 5: the SIDs in kept jobs (Windows only): none can be read here, so nothing is ever taken back by it.
pub fn kept_jobs_sids(_jobs: &[&str]) -> Option<std::collections::BTreeSet<String>> {
    None
}

/// t-11636 slice 5: a kept agent's ledger taken back (Windows only).
pub fn take_back_kept_ledger(_path: &std::path::Path, _holder: (u32, u64)) -> io::Result<bool> {
    Err(unsupported())
}

/// t-11636 slice 5: the ledgers a holder owns (Windows only): none here.
pub fn kept_ledgers_owned_by(_holder: (u32, u64)) -> Vec<(String, std::path::PathBuf)> {
    Vec::new()
}

/// t-11636 slice 5b: a kept agent's SID (Windows only): none is read here.
pub fn kept_agent_sid(_pid: u32, _holder: u32, _profile: &crate::Sandbox) -> Option<String> {
    None
}

/// t-11636 slice 5b: whether a kept job is over (Windows only): it cannot be told here, so nothing is taken back by it.
pub fn kept_job_ended(_job: &str) -> io::Result<bool> {
    Err(unsupported())
}

/// Whether this node may ask its holder for a kept confined start: never here ([`crate::HOLDER_KEEPS_START`] is false).
pub fn holder_keeps_start() -> bool {
    crate::HOLDER_KEEPS_START
}
