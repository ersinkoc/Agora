//! ADR-0067 Amendment B (t-15510): turning the public name of a proxy in front of the hub on or off, on the machine the hub runs on, from
//! the owner's window.
//!
//! The node checks the request ([`crate::grants::Grants::remote_proxy_action`]: a trusted device's signature over `agora-remote-proxy-v1`,
//! this node's id, an expiry at most 5 minutes ahead, a nonce used once) and its own policy (`remote.from_window`, the same rule as A3's
//! request), writes its line in the machine's record, and only then hands the operation to the [`Runner`] the `agora` program installed:
//! the code of `agora remote proxy`, under the same lock, so the window and the command line are one way to change it. This crate cannot do
//! that itself (the rules of a header and a public name live in the program that also reads the hub's folder), so without an installed
//! runner the capability is not offered.

use std::path::Path;
use std::sync::{Arc, Mutex};

use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};

pub use agora_protocol::handshake::REMOTE_PROXY_V1 as CAPABILITY;

/// The machine's record of the requests it checked: the file A3's requests use (`remote.proxy` lines beside `remote.access` ones).
pub const LOG_FILE: &str = crate::remote_access::LOG_FILE;

/// The refusal a `proxy-on` gets when its line cannot be written: a way in is turned on only together with its line (nothing changed).
pub const LOG_UNSAVED: &str = "remote.log_unsaved";

/// What one verified request asks for: the operation, and the header and the one public name it binds (lower case, as signed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub operation: v1::RemoteProxyOp,
    pub header: String,
    pub host: String,
}

/// Runs a verified request on this machine. Never called for an unsigned, stale, repeated or forbidden request, nor for a `proxy-on` whose
/// line could not be written.
pub trait Runner: Send + Sync {
    fn run(&self, ask: &Ask) -> v1::RemoteProxyResult;
}

static RUNNER: Mutex<Option<Arc<dyn Runner>>> = Mutex::new(None);

/// The program installs the runner once, before the node starts (tests install their own and clear it with [`uninstall`]).
pub fn install(runner: Arc<dyn Runner>) {
    *RUNNER.lock().unwrap_or_else(|e| e.into_inner()) = Some(runner);
}

pub fn uninstall() {
    *RUNNER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn runner() -> Option<Arc<dyn Runner>> {
    RUNNER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether this node offers `remote.proxy.v1`: a runner is installed and its policy in `data` does not forbid changes from the window
/// (`remote.from_window`, read at each dial and, for a request, at once).
pub fn offered_for(data: Option<&Path>) -> bool {
    runner().is_some()
        && data.is_some_and(|d| {
            !crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).remote_from_window_off
        })
}

/// The node's side of one request: policy, signature, the line, then the runner. `Err` for every refusal that changed nothing before the
/// runner; the runner's own refusals (no screen password, a record that is not the signed one, ...) are an `Ok` result that names them.
pub struct Service {
    grants: Arc<crate::grants::Grants>,
    data_dir: std::path::PathBuf,
    node_id: String,
}

impl Service {
    pub fn new(
        grants: Arc<crate::grants::Grants>,
        data_dir: std::path::PathBuf,
        node_id: String,
    ) -> Self {
        Self {
            grants,
            data_dir,
            node_id,
        }
    }

    pub fn answer(&self, r: &v1::RemoteProxy, now: u64) -> Result<v1::RemoteProxyResult, Error> {
        let runner = runner().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", CAPABILITY)
        })?;
        // Read for each request, so an `off` the owner wrote since the last dial holds at once (said before the signature, as for A3).
        if crate::daemon::read_policy(&self.data_dir.join(crate::daemon::POLICY_FILE))
            .remote_from_window_off
        {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("rule", "remote_from_window_off")
                .with("node_id", self.node_id.as_str()));
        }
        let log = self.data_dir.join(LOG_FILE);
        let word = agora_protocol::remote_proxy::operation_word(r.operation).unwrap_or("unknown");
        let audit = |outcome: &str| {
            crate::device_trust::audit(
                &log,
                now,
                "remote.proxy",
                &r.signer_device_id,
                word,
                outcome,
            )
        };
        let ask = self
            .grants
            .remote_proxy_action(r, now)
            .inspect_err(|e| audit(e.code.as_str()))?;
        // The line comes before the change. A way in is opened only together with it; closing one never waits on it, so nobody is kept
        // in an open state by a record that cannot be written.
        let written = crate::device_trust::audit_checked(
            &log,
            now,
            "remote.proxy",
            &r.signer_device_id,
            word,
            "accepted",
        );
        if written.is_err() && ask.operation == v1::RemoteProxyOp::On {
            return Ok(v1::RemoteProxyResult {
                operation: ask.operation as i32,
                refusal: LOG_UNSAVED.to_string(),
                refusal_param: String::new(),
            });
        }
        let mut result = runner.run(&ask);
        result.operation = ask.operation as i32;
        audit(if result.refusal.is_empty() {
            "done"
        } else {
            result.refusal.as_str()
        });
        Ok(result)
    }
}
