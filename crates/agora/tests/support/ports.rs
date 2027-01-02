//! Shared free-port helper for `crates/agora/tests/` (t-18330).
//!
//! Each test file previously carried its own `free_port()` that bound port 0 and dropped the listener immediately, leaving a window
//! where another process could take the port before the hub bound it. Use [`start_on_free_port`] where a hub startup can retry on
//! an address-in-use failure, and [`free_port`] where the port must be chosen ahead of time.

/// Maximum attempts when a picked port turns out to be taken before the hub binds it.
#[allow(dead_code)]
pub const MAX_PORT_TRIES: usize = 5;

/// Picks an ephemeral port on `127.0.0.1`.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Only this attempt's role output: an earlier address-in-use line must not turn
/// a later, unrelated start failure into a port retry.
#[allow(dead_code)]
pub struct StartLogs(Vec<(std::path::PathBuf, Vec<u8>)>);

#[allow(dead_code)]
impl StartLogs {
    pub fn new(home: &std::path::Path) -> Self {
        Self::files(["hub", "node"].map(|role| home.join("logs").join(format!("{role}.log"))))
    }

    pub fn files(paths: impl IntoIterator<Item = std::path::PathBuf>) -> Self {
        Self(
            paths
                .into_iter()
                .map(|path| {
                    let before = std::fs::read(&path).unwrap_or_default();
                    (path, before)
                })
                .collect(),
        )
    }

    pub fn read(&self) -> String {
        let mut text = String::new();
        for (path, before) in &self.0 {
            if let Ok(bytes) = std::fs::read(path) {
                let offset = if bytes.starts_with(before) {
                    before.len()
                } else {
                    0
                };
                if offset < bytes.len() {
                    text.push_str(&format!("\n--- {} ---\n", path.display()));
                    text.push_str(&String::from_utf8_lossy(&bytes[offset..]));
                }
            }
        }
        text
    }
}

/// Whether `err` says the bind address was already in use (no `#[cfg(target_os)]`).
#[allow(dead_code)]
pub fn addr_in_use(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("address already in use")
        || lower.contains("already in use")
        || lower.contains("addrinuse")
        || lower.contains("os error 48")
        || lower.contains("os error 98")
        || lower.contains("os error 10048")
        // The front door can refuse before starting a child, so no raw OS
        // error reaches its role log. Match its full busy-address guidance,
        // including the Turkish CLI bind diagnostic, never just "in use".
        || lower.contains("is in use. free that port or choose another with `agora --listen")
        || err.contains("kullanımda. Bu portu boşaltın ya da `agora --listen")
        || err.contains("kullanımda. `agora status` ile kontrol edin veya `--listen` ile başka bir port seçin")
}

/// Runs `start(port)` up to [`MAX_PORT_TRIES`] times, retrying ONLY when `start` returns `Err(msg)` whose `msg` reports the address
/// is already in use (and the port is actually unavailable on `bind_ip`). Each retry is printed to stderr so flakes stay visible.
/// Any other failure panics immediately with the full output.
#[allow(dead_code)]
pub fn start_on_free_port<T>(
    bind_ip: &str,
    mut pick: impl FnMut() -> u16,
    mut start: impl FnMut(u16) -> Result<T, String>,
) -> (T, u16) {
    for attempt in 1..=MAX_PORT_TRIES {
        let port = pick();
        match start(port) {
            Ok(v) => return (v, port),
            Err(msg) => {
                let in_use =
                    addr_in_use(&msg) && std::net::TcpListener::bind((bind_ip, port)).is_err();
                if in_use && attempt < MAX_PORT_TRIES {
                    eprintln!(
                        "t-18330: port {port} on {bind_ip} was already in use (try {attempt}/{MAX_PORT_TRIES}); retrying"
                    );
                    continue;
                }
                panic!(
                    "hub on {bind_ip}:{port} failed (try {attempt}/{MAX_PORT_TRIES}, in_use={in_use}): {msg}"
                );
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    #[test]
    fn busy_address_diagnostics_in_both_locales_are_recognised() {
        for (locale, text) in [
            ("en", include_str!("../../../../locales/en/cli.ftl")),
            ("tr", include_str!("../../../../locales/tr/cli.ftl")),
        ] {
            for key in ["frontdoor-address-busy", "cli-listen-address-busy"] {
                let prefix = format!("{key} = ");
                let value = text
                    .lines()
                    .find_map(|line| line.strip_prefix(&prefix))
                    .unwrap();
                let diagnostic = value.replace("{ $addr }", "127.0.0.1:7443");
                assert!(diagnostic.contains("127.0.0.1:7443"));
                assert!(
                    super::addr_in_use(&diagnostic),
                    "{locale}/{key}: {diagnostic}"
                );
            }
        }
    }

    #[test]
    fn an_unrelated_refusal_naming_a_port_is_not_a_bind_collision() {
        assert!(!super::addr_in_use(
            "127.0.0.1:7443: certificate verification failed; choose another address"
        ));
    }
}
