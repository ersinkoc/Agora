//! Ends on Ctrl-D or a second Ctrl-C; `x` ends naturally as the negative control. Records actual bytes first.
use std::io::{self, Read, Write};
use std::path::Path;

pub fn run(record: &Path) -> io::Result<()> {
    let _raw = agora_platform::RawMode::enable()?;
    let mut record = std::fs::File::create(record)?;
    let mut out = io::stdout().lock();
    out.write_all(b"\x1b[2J\x1b[HBOOT-FOOTER\r\n> ")?;
    out.flush()?;
    let mut input = io::stdin().lock();
    let mut byte = [0];
    let mut interrupted = false;
    while input.read(&mut byte)? != 0 {
        record.write_all(&byte)?;
        record.flush()?;
        match byte[0] {
            0x04 | b'x' => return Ok(()),
            0x03 if interrupted => return Ok(()),
            0x03 => interrupted = true,
            _ => interrupted = false,
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}
