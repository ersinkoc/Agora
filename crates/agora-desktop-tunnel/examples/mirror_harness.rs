//! A stand-in for the desktop shell in a browser e2e (`scripts/e2e-preview-mirror.mjs`, ADR-0194): it opens the pinned tunnel to a hub and
//! answers the shell's two mirror commands on its standard input, one line each, so a real browser can run the window's page at the tunnel's
//! address with the commands wired to it.
//!
//!   mirror_harness <hub host:port> <ca.pem>
//!   -> `TUNNEL <port>`; then `open <pool port> <ticket>` -> `MIRROR <port>` or `ERR <code>`; `close <port>` -> `OK`.
#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)]

use agora_desktop_tunnel::{mirror, open, Mirror};
use std::io::BufRead;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let hub = args.next().expect("hub address");
    let ca = std::fs::read_to_string(args.next().expect("ca file")).expect("ca file");
    let tunnel = open(&hub, &ca, 0).await.expect("tunnel");
    println!("TUNNEL {}", tunnel.local.port());
    let mut mirrors: Vec<Mirror> = Vec::new();
    // Standard input is read on a thread of its own (tokio's `io-std` feature is not in this crate's tree).
    let (send, mut lines) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    while let Some(line) = lines.recv().await {
        let mut w = line.split_whitespace();
        match (w.next(), w.next(), w.next()) {
            (Some("open"), Some(pool), Some(ticket)) => {
                match mirror(&hub, &ca, pool.parse().unwrap_or(0), ticket).await {
                    Ok(m) => {
                        println!("MIRROR {}", m.local.port());
                        mirrors.push(m);
                    }
                    Err(e) => println!("ERR {e:?}"),
                }
            }
            (Some("close"), Some(port), _) => {
                mirrors.retain(|m| m.local.port().to_string() != port);
                println!("OK");
            }
            _ => println!("ERR usage"),
        }
    }
}
