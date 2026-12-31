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
