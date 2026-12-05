//! A synthetic full-screen agent's composer. It records exact input bytes outside the simulated screen.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::time::Duration;

const START: &[u8] = b"\x1b[200~";
const END: &[u8] = b"\x1b[201~";

pub fn run(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mode = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let path = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let _raw = agora_platform::RawMode::enable()?;
    let mut record = OpenOptions::new().create(true).append(true).open(path)?;
    let mut out = io::stdout().lock();
    if mode != "unframed" {
        out.write_all(b"\x1b[?2004h")?;
    }
    // A loaded machine can take seconds to schedule a newly started process. `slow` draws the composer after the reviewed-input
    // fixture's old 8 s deadline but within its current bound, so a deterministic test can prove a valid start is not lost to it.
    if mode == "slow" {
        std::thread::sleep(Duration::from_secs(9));
    }
    let state = if mode == "busy" { "BUSY" } else { "READY" };
    write!(out, "\x1b[2J\x1b[H{state}-FIXTURE\r\nBEGIN\r\n> \r\nEND")?;
    out.flush()?;

    let mut input = io::stdin().lock();
    let mut wire = Vec::new();
    let mut byte = [0];
    let mut delayed_echo: Option<String> = None;
    while input.read(&mut byte)? != 0 {
        record.write_all(&byte)?;
        wire.push(byte[0]);
        if let Some(text) = delayed_echo.take() {
            echo(&mut out, &mode, &text)?;
        }
        if wire.starts_with(START) && wire.ends_with(END) {
            let content = &wire[START.len()..wire.len() - END.len()];
            let text = std::str::from_utf8(content).map_err(|_| io::ErrorKind::InvalidData)?;
            if mode == "interrupted" {
                delayed_echo = Some(text.to_owned());
            } else {
                echo(&mut out, &mode, text)?;
            }
        }
        if wire.len() > 70 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

fn echo(out: &mut impl Write, mode: &OsString, text: &str) -> io::Result<()> {
    let hold = if mode == "dialog" {
        "BUSY-FIXTURE\r\n"
    } else {
        ""
    };
    write!(
        out,
        "\x1b[2J\x1b[H{hold}TYPED-FIXTURE\r\nBEGIN\r\n> {}\r\nEND",
        text.replace('\n', "\r\n")
    )?;
    out.flush()
}
