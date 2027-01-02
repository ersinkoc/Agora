//! A box whose program opens a dialog before it reads what was typed: the letters typed into the box become the dialog's keys. It
//! records every key the dialog took, outside the simulated screen.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};

const START: &[u8] = b"\x1b[200~";
const END: &[u8] = b"\x1b[201~";

/// `MODE RECORD`. `late`: the dialog is there before the first byte is read. `after-first`: it opens once the first character was drawn
/// in the box. `busy`: once it was drawn, the program works for 2.5 s and reads nothing. `box`: neither. `slow`: it draws the box
/// and reads nothing for its first 4 s, as a program that still loads; `slower`: for its first 14 s; `flush`: it throws away the first thing
/// it is sent; `cut`: only the opening mark of the first paste, as a program may lose it. `wrongstack-60`: `box`, drawn as WrongStack
/// 1.8.24 draws its input box 60 columns wide. `turn-end` (t-17908): each text it is sent begins a turn of 1 s, and for 1 s more it draws its
/// idle box and reads nothing; an Enter it reads in one go with text is a line break in the box, as a paste has it, and more than
/// 800 characters show as `[Pasted text #1]`. It records
/// `submitted TEXT`. A mode that ends in `-bare` never turns pastes on (DECSET 2004). `RECORD` gets one line for each key
/// (`dialog k t`) and paste (`dialog paste 5`) the dialog took, and for each piece the box took (`box paste h`, `box typed ello`).
pub fn run(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mode = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let mode = mode.to_string_lossy().into_owned();
    let path = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let _raw = agora_platform::RawMode::enable()?;
    let mut record = OpenOptions::new().create(true).append(true).open(path)?;
    let mut out = io::stdout().lock();
    if !mode.ends_with("-bare") {
        out.write_all(b"\x1b[?2004h")?;
    }
    let mut text = String::new();
    draw(&mut out, &mode, &text, false)?;
    let loads = match mode.as_str() {
        "slow" => 4,
        "slower" => 14,
        _ => 0,
    };
    std::thread::sleep(std::time::Duration::from_secs(loads));
    let mut input = io::stdin().lock();
    if mode == "flush" {
        // A paste is thrown away whole: a console hands it over in pieces, and its end alone would stand before all that follows.
        let mut thrown: Vec<u8> = Vec::new();
        while START.starts_with(&thrown) || (thrown.starts_with(START) && !thrown.ends_with(END)) {
            let mut piece = [0u8; 64];
            let n = input.read(&mut piece)?;
            if n == 0 {
                return Ok(());
            }
            thrown.extend_from_slice(&piece[..n]);
        }
    }
    let mut held: Vec<u8> = Vec::new();
    if mode == "cut" {
        let mark = |held: &[u8]| held.windows(START.len()).position(|w| w == START);
        while mark(&held).is_none() {
            let mut piece = [0u8; 64];
            let n = input.read(&mut piece)?;
            if n == 0 {
                return Ok(());
            }
            held.extend_from_slice(&piece[..n]);
        }
        held.drain(..mark(&held).unwrap_or(0) + START.len());
    }
    let mut chunk = [0u8; 4096];
    let mut dialog = false;
    let mut worked = false;
    let mut first_done = false;
    let mut delayed_once = false;
    let mut rest = !held.is_empty();
    loop {
        // `cut`: what came with the mark is here already.
        if !std::mem::take(&mut rest) {
            let n = input.read(&mut chunk)?;
            if n == 0 {
                return Ok(());
            }
            held.extend_from_slice(&chunk[..n]);
        }
        if mode.starts_with("late") && !dialog {
            dialog = true;
            draw(&mut out, &mode, &text, dialog)?;
        }
        // A paste is one event; every other byte is a key. An unfinished paste or character waits for the rest.
        while !held.is_empty() {
            // A focus report is no key.
            if held.starts_with(b"\x1b[I") || held.starts_with(b"\x1b[O") {
                held.drain(..3);
                continue;
            }
            // Nor is the end of a paste whose beginning was lost.
            if held.starts_with(END) {
                held.drain(..END.len());
                continue;
            }
            // Nor is a mouse report here.
            if held.starts_with(b"\x1b[<") {
                let Some(end) = held.iter().position(|b| matches!(b, b'M' | b'm')) else {
                    break;
                };
                held.drain(..=end);
                continue;
            }
            let (piece, pasted, used) = if held.starts_with(START) {
                let Some(end) = held.windows(END.len()).position(|w| w == END) else {
                    break;
                };
                (held[START.len()..end].to_vec(), true, end + END.len())
            } else {
                let end = held.iter().position(|b| *b == 0x1b).unwrap_or(held.len());
                if end == 0 {
                    break;
                }
                (held[..end].to_vec(), false, end)
            };
            let Ok(piece) = String::from_utf8(piece) else {
                break;
            };
            held.drain(..used);
            if dialog {
                if pasted {
                    writeln!(record, "dialog paste {}", piece.chars().count())?;
                } else {
                    for key in piece.chars() {
                        writeln!(record, "dialog k {key}")?;
                    }
                }
                continue;
            }
            let how = if pasted { "paste" } else { "typed" };
            writeln!(record, "box {how} {}", piece.trim_end_matches('\r'))?;
            for c in piece.chars() {
                if c == '\u{7f}' {
                    text.pop();
                } else if c == '\r'
                    && matches!(mode.as_str(), "turn-end" | "turn-end-late" | "stays-busy")
                {
                    if piece.chars().any(|ch| ch != '\r') {
                        text.push('\n');
                        if mode == "turn-end-late" && !delayed_once {
                            delayed_once = true;
                            draw(&mut out, &mode, &text, false)?;
                            std::thread::sleep(std::time::Duration::from_millis(2000));
                        } else if mode == "stays-busy" && first_done {
                            let shown = text.replace('\n', "\r\n  ");
                            write!(out, "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> {shown}")?;
                            out.flush()?;
                        }
                        continue;
                    }
                    if mode == "turn-end-late" && text.is_empty() {
                        continue;
                    }
                    writeln!(record, "submitted {}", text.replace('\n', "|"))?;
                    text.clear();
                    first_done = true;
                    write!(out, "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> ")?;
                    out.flush()?;
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    draw(&mut out, &mode, &text, false)?;
                    let idle_read_wait = if mode == "turn-end-late" { 1800 } else { 1000 };
                    std::thread::sleep(std::time::Duration::from_millis(idle_read_wait));
                } else if c == '\r' && mode == "work-empty" {
                    writeln!(record, "submitted {}", text.replace('\n', "|"))?;
                    text.clear();
                    first_done = true;
                    // Box is drawn with Codex's placeholder while working (`WORKING:` makes both `ready` and `typed` false).
                    write!(
                        out,
                        "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> Ask Codex to do anything"
                    )?;
                    out.flush()?;
                } else if c == '\r' && mode == "no-box" {
                    writeln!(record, "submitted {}", text.replace('\n', "|"))?;
                    text.clear();
                    // No box at all while working.
                    write!(out, "\x1b[2J\x1b[HWORKING:\r\n")?;
                    out.flush()?;
                } else if c == '\r' && mode == "half-draw-200" {
                    if piece.len() > 1 {
                        text.push('\n');
                        continue;
                    }
                    writeln!(record, "submitted {}", text.replace('\n', "|"))?;
                    text.clear();
                    write!(out, "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> ")?;
                    out.flush()?;
                } else if c == '\r' {
                    write!(out, "\x1b[2J\x1b[HSUBMITTED: {text}\r\n")?;
                    out.flush()?;
                    text.clear();
                } else {
                    text.push(c);
                }
            }
            if mode == "busy" && !worked {
                worked = true;
                write!(out, "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> {text}")?;
                out.flush()?;
                std::thread::sleep(std::time::Duration::from_millis(2500));
            }
            if !text.is_empty() || piece.contains('\u{7f}') {
                dialog = mode.starts_with("after-first");
                if mode == "stays-busy" && first_done && text.contains('\n') {
                    // Keep WORKING: with the pasted text standing in the box.
                } else if mode == "work-empty" && first_done {
                    let shown = if text.is_empty() {
                        "Ask Codex to do anything"
                    } else {
                        text.as_str()
                    };
                    write!(out, "\x1b[2J\x1b[HWORKING:\r\nBOOT-FOOTER\r\n> {shown}")?;
                    out.flush()?;
                } else {
                    draw(&mut out, &mode, &text, dialog)?;
                }
            }
        }
    }
}

fn draw(out: &mut impl Write, mode: &str, text: &str, dialog: bool) -> io::Result<()> {
    let wrongstack = mode
        .strip_prefix("wrongstack-")
        .and_then(|cols| cols.parse().ok());
    if dialog {
        write!(out, "\x1b[2J\x1b[HDIALOG: t trusts, q quits")?;
    } else if let Some(cols) = wrongstack {
        draw_wrongstack(out, cols, text)?;
    } else if mode == "half-draw-200" {
        let drawn = text.replace('\n', "\r\n  ");
        if !text.is_empty() {
            write!(out, "\x1b[2J\x1b[H")?;
            out.flush()?;
            std::thread::sleep(std::time::Duration::from_millis(200));
            write!(out, "BOOT-FOOTER\r\n> {drawn}")?;
        } else {
            write!(out, "\x1b[2J\x1b[HBOOT-FOOTER\r\n> ")?;
        }
    } else if matches!(mode, "work-empty" | "no-box") {
        write!(out, "\x1b[2J\x1b[HBOOT-FOOTER\r\n> {text}")?;
    } else {
        let text = if mode == "turn-end" && text.chars().count() > 800 {
            "[Pasted text #1]".to_owned()
        } else {
            text.replace('\n', "\r\n  ")
        };
        write!(out, "\x1b[2J\x1b[HBOOT-FOOTER\r\n> {text}")?;
    }
    out.flush()
}

/// WrongStack 1.8.24's input box (t-15451): its bottom border holds the longest hint that fits, another set once the box holds text.
fn draw_wrongstack(out: &mut impl Write, cols: usize, text: &str) -> io::Result<()> {
    let hints = if text.is_empty() {
        [
            "? shortcuts · / commands · /panels to open a panel",
            "? help · / cmds · /panels",
            "? help · / cmds",
            "? · /",
        ]
    } else {
        [
            "Enter send · / commands · ? help",
            "/ commands · ? help",
            "/ cmds · ? help",
            "/ · ?",
        ]
    };
    let hint = hints
        .iter()
        .find(|h| h.chars().count() + 15 <= cols)
        .unwrap_or(&hints[3]);
    let top = "╭─ ◆ WRONGSTACK v1.8.24 ";
    let bottom = format!("╰─ [Block] · {hint} ");
    let line = |used: usize| "─".repeat(cols.saturating_sub(used));
    write!(
        out,
        "\x1b[2J\x1b[H{top}{} Ready ─╮\r\n│ ❯ {text:<width$} │\r\n{bottom}{}╯\r\n YOLO · AUTO\x1b[2;{}H",
        line(top.chars().count() + 9),
        line(bottom.chars().count() + 1),
        text.chars().count() + 5,
        width = cols.saturating_sub(6),
    )
}
