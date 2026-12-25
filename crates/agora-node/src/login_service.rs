//! ADR-0210: whether this node starts by itself after its machine was restarted. The program registers the login service and names it, so
//! it says the name here once, before the node starts.

use std::path::Path;
use std::sync::OnceLock;

static NAME: OnceLock<String> = OnceLock::new();

/// The login service of this machine's node.
pub fn set_name(name: String) {
    let _ = NAME.set(name);
}

/// Whether the login service is registered, on, and starts the Agora folder that holds `data`. `false` also when it is not known. Asks the
/// system, so never on a hot path.
pub(crate) fn starts_by_itself(data: &Path) -> bool {
    use agora_platform::ServiceState;
    let Some(name) = NAME.get() else {
        return false;
    };
    let on = matches!(
        agora_platform::service_status(name),
        Ok(ServiceState::Installed { enabled: true })
    );
    let real = |p: &Path| p.canonicalize().ok();
    let ours = || {
        let home = agora_platform::service_home(name).and_then(|h| real(&h))?;
        real(data).map(|d| d.starts_with(home))
    };
    on && ours().unwrap_or(false)
}
