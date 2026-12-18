//! ADR-0192. Parse this command separately: all three filters repeat, and --keep is a duration here.
use std::io::Read;
use std::path::PathBuf;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    pub projects: Vec<String>,
    pub machines: Vec<String>,
    pub kinds: Vec<String>,
    pub wake: bool,
    pub keep_ms: Option<u64>,
    pub text: Option<String>,
}

pub(crate) fn duration_ms(value: &str) -> Option<u64> {
    let (n, minutes) = value
        .strip_suffix('h')
        .map(|n| (n, 60))
        .or_else(|| value.strip_suffix('m').map(|n| (n, 1)))?;
    if !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = n.parse::<u64>().ok()?.checked_mul(minutes)?;
    (5..=1440).contains(&n).then(|| n * 60_000)
}

pub(crate) fn filter(list: &mut Vec<String>, value: &str, limit: usize) -> Option<()> {
    if list.len() >= limit
        || value.is_empty()
        || value.starts_with('-')
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    list.push(value.to_owned());
    Some(())
}

pub(crate) fn parse(args: &[String]) -> Option<(Draft, Option<PathBuf>)> {
    let mut d = Draft::default();
    let mut dir = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--project" => filter(&mut d.projects, it.next()?, 64)?,
            "--machine" => filter(&mut d.machines, it.next()?, 32)?,
            "--kind" => filter(&mut d.kinds, it.next()?, 32)?,
            "--keep" if d.keep_ms.is_none() => d.keep_ms = Some(duration_ms(it.next()?)?),
            "--wake" if !d.wake => d.wake = true,
            "--hub-dir" if dir.is_none() => {
                let v = it.next()?;
                if v.is_empty() || v.starts_with('-') {
                    return None;
                }
                dir = Some(v.into());
            }
            "--" if d.text.is_none() => {
                d.text = Some(it.next()?.clone());
                if it.next().is_some() {
                    return None;
                }
                break;
            }
            s if !s.starts_with('-') && d.text.is_none() => d.text = Some(a.clone()),
            _ => return None,
        }
    }
    Some((d, dir))
}

pub(crate) fn body(text: Option<&str>, stdin: impl Read) -> Option<String> {
    let mut buf = String::new();
    let raw = match text {
        Some(s) => s,
        None => {
            // Bound input even if a pipe never closes. Leave room for surrounding whitespace and CRLF.
            const MAX_INPUT: u64 = 64 * 1024;
            stdin.take(MAX_INPUT + 1).read_to_string(&mut buf).ok()?;
            if buf.len() as u64 > MAX_INPUT {
                return None;
            }
            &buf
        }
    };
    let s = raw.trim();
    (!s.is_empty() && s.len() <= 4096 && !s.contains('\0')).then(|| s.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn repeat_all_filters_and_keep_text_separate() {
        let (d,dir)=parse(&args("--hub-dir dir --project p --machine a --kind k --project q --kind l --machine b --wake --keep 5m -- --notice")).unwrap();
        assert_eq!(dir, Some(PathBuf::from("dir")));
        assert_eq!(d.projects, ["p", "q"]);
        assert_eq!(d.machines, ["a", "b"]);
        assert_eq!(d.kinds, ["k", "l"]);
        assert_eq!(d.text.as_deref(), Some("--notice"));
        assert!(d.wake);
        assert_eq!(d.keep_ms, Some(300000));
        assert_eq!(parse(&[]), Some((Draft::default(), None)));
    }
    #[test]
    fn malformed_filters_never_widen_the_audience() {
        for a in [
            "--project --wake",
            "--kind",
            "--machine --kind k",
            "--keep 4m",
            "--keep 24h --keep 1h",
            "--other",
            "x y",
            "--wake --wake",
            "--",
        ] {
            assert!(parse(&args(a)).is_none(), "{a}");
        }
        for (flag, max) in [("--project", 64), ("--machine", 32), ("--kind", 32)] {
            let item = format!("{flag} a ");
            assert!(parse(&args(&item.repeat(max))).is_some());
            assert!(parse(&args(&item.repeat(max + 1))).is_none());
        }
    }
    #[test]
    fn durations_are_minutes_or_hours_in_range() {
        assert_eq!(duration_ms("1h"), Some(3600000));
        assert_eq!(duration_ms("24h"), Some(86400000));
        assert_eq!(duration_ms("1440m"), Some(86400000));
        for s in [
            "",
            "1",
            "0h",
            "4m",
            "1441m",
            "+5m",
            "25h",
            "18446744073709551615h",
        ] {
            assert_eq!(duration_ms(s), None);
        }
    }
    #[test]
    fn trim_and_count_utf8_bytes_without_truncating_the_message() {
        let full = "ş".repeat(2048);
        assert_eq!(
            body(None, format!(" {full}\r\n").as_bytes()),
            Some(full.clone())
        );
        assert_eq!(
            body(Some(" a\nb "), b"ignored".as_slice()).as_deref(),
            Some("a\nb")
        );
        assert_eq!(body(None, std::io::repeat(b'x')), None);
        for bad in [
            b"\xff".as_slice(),
            b"\n",
            b"a\0b",
            format!("{full}a").as_bytes(),
        ] {
            assert_eq!(body(None, bad), None);
        }
    }
}
