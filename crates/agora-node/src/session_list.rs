//! ADR-0154: a kind's earlier sessions in one folder, read from the files the tool keeps them in (the manifest's `[sessions]`), for the
//! start window's list and to check a picked session before it is started. Only the head of each file is read, newest file first, with
//! bounds on the files looked at, the bytes read and the time taken; a file that cannot be read or does not fit is left out.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agora_adapters::manifest::{ReplySpec, SessionsSpec};
use serde_json::Value;

/// The most sessions listed.
pub const MAX_LISTED: usize = 50;
/// The most files whose head is read for one list.
pub const MAX_READS: usize = 1000;
/// The most bytes read from the head of one file.
pub const HEAD_BYTES: u64 = 64 * 1024;
/// How long one list may take; what was found by then is the answer.
pub const MAX_TIME: Duration = Duration::from_secs(2);
/// The longest title, in characters (ADR-0154 decision 4, option (a)).
pub const TITLE_CHARS: usize = 80;

/// One earlier session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// From the line that names the session (`[sessions] time`), else 0.
    pub started_at_ms: u64,
    /// The file's modification time.
    pub updated_at_ms: u64,
    pub size_bytes: u64,
    /// Empty when the kind keeps no title or none was found in the head.
    pub title: String,
}

/// What to read: the kind's `[sessions]` and `[reply]`, and the glob with its folders filled in
/// ([`SessionsSpec::expanded_glob`]).
pub struct Source<'a> {
    pub spec: &'a SessionsSpec,
    pub reply: Option<&'a ReplySpec>,
    pub glob: &'a str,
}

fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, k| v.get(k))
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The title as shown: control characters and runs of white space become one space, cut to [`TITLE_CHARS`] with an ellipsis.
pub fn clean_title(text: &str) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    let joined = words.join(" ");
    if joined.chars().count() <= TITLE_CHARS {
        return joined;
    }
    let mut cut: String = joined.chars().take(TITLE_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// Whether the folder a session names is `folder` (`canon` is `folder` resolved once).
fn same_folder(cwd: &str, folder: &Path, canon: &Path) -> bool {
    let cwd = Path::new(cwd);
    cwd == folder || cwd == canon || std::fs::canonicalize(cwd).is_ok_and(|c| c == canon)
}

/// The session `file` holds when it ran in `folder`: its id, start time and, with `[sessions] title`, its title.
fn read_head(
    file: &Path,
    src: &Source,
    folder: &Path,
    canon: &Path,
) -> Option<(String, u64, String)> {
    let f = std::fs::File::open(file).ok()?;
    let mut lines = BufReader::new(f.take(HEAD_BYTES));
    let mut named: Option<(String, u64)> = None;
    let mut title = String::new();
    let want_title = src.spec.title && src.reply.is_some();
    let mut line = String::new();
    loop {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A line cut by the head's end is not judged.
        if !line.ends_with('\n') {
            break;
        }
        let text = line.trim_end();
        if named.is_none() {
            let Ok(v) = serde_json::from_str::<Value>(text) else {
                continue;
            };
            let chosen = src.spec.select.as_ref().is_none_or(|sel| {
                at(&v, &sel.path).and_then(Value::as_str) == Some(sel.equals.as_str())
            });
            let id = at(&v, &src.spec.id).and_then(Value::as_str);
            let cwd = at(&v, &src.spec.cwd).and_then(Value::as_str);
            let (true, Some(id), Some(cwd)) = (chosen, id, cwd) else {
                continue;
            };
            if !same_folder(cwd, folder, canon) || !crate::session_files::argv_safe(id) {
                return None;
            }
            let started = (!src.spec.time.is_empty())
                .then(|| at(&v, &src.spec.time).and_then(Value::as_str))
                .flatten()
                .and_then(agora_adapters::usage::parse_rfc3339_ms)
                .unwrap_or(0);
            named = Some((id.to_string(), started));
            if !want_title {
                break;
            }
        }
        if want_title && title.is_empty() {
            if let Some(t) = src
                .reply
                .and_then(|r| agora_adapters::reply::person_text(text, r))
                .map(|t| clean_title(&t))
                .filter(|t| !t.is_empty())
            {
                if !src
                    .spec
                    .title_skip
                    .iter()
                    .any(|p| t.starts_with(p.as_str()))
                {
                    title = t;
                }
            }
            if !title.is_empty() && named.is_some() {
                break;
            }
        }
    }
    named.map(|(id, started)| (id, started, title))
}

/// The files the glob matches, newest first, with their modification time and size.
fn files(glob: &str) -> Vec<(PathBuf, u64, u64)> {
    let mut found: Vec<(PathBuf, u64, u64)> = crate::usage_files::expand(Path::new(glob))
        .into_iter()
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok()?;
            Some((p, m.modified().map(millis).unwrap_or(0), m.len()))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found
}

/// The kind's sessions in `folder`, newest first, at most [`MAX_LISTED`]. With `only`, the one session of that id (the check before a
/// picked session starts), looked for within the same bounds.
pub fn list(src: &Source, folder: &Path, only: Option<&str>) -> Vec<Listed> {
    list_until(src, folder, only, Instant::now() + MAX_TIME)
}

fn list_until(src: &Source, folder: &Path, only: Option<&str>, deadline: Instant) -> Vec<Listed> {
    let canon = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut out: Vec<Listed> = Vec::new();
    for (read, (path, updated, size)) in files(src.glob).into_iter().enumerate() {
        if read >= MAX_READS || out.len() >= MAX_LISTED || Instant::now() >= deadline {
            break;
        }
        let Some((id, started, title)) = read_head(&path, src, folder, &canon) else {
            continue;
        };
        // One row per session: the newest file of it (they come newest first).
        if out.iter().any(|l| l.id == id) || only.is_some_and(|o| o != id) {
            continue;
        }
        out.push(Listed {
            id,
            started_at_ms: started,
            updated_at_ms: updated,
            size_bytes: size,
            title,
        });
        if only.is_some() {
            break;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_adapters::manifest::Manifest;

    const CLAUDE: &str = r#"kind = "k"
display_name = "K"
version = "1"
min_engine = 16
[process]
launch = ["k"]
[resume]
argv = ["k", "--resume", "{session_id}"]
[usage]
source = "file"
[usage.file]
glob = "{home}/.k/projects/*/*.jsonl"
format = "jsonl"
cwd = "cwd"
model = "m"
input = "i"
output = "o"
mode = "delta"
[reply]
select = { path = "userType", equals = "external" }
role = "message.role"
person = "user"
agent = "assistant"
parts = "message.content"
person_skip_flags = ["isMeta"]
[sessions]
glob = "{config_dir}/projects/*/*.jsonl"
config_dir = "{home}/.k"
id = "sessionId"
cwd = "cwd"
time = "timestamp"
title = true
title_skip = ["<"]
"#;

    /// A scratch folder removed when dropped.
    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp() -> Tmp {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "agora-session-list-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).expect("mkdir");
        Tmp(std::fs::canonicalize(&p).expect("canon"))
    }

    fn manifest() -> Manifest {
        Manifest::parse(CLAUDE).expect("test manifest parses")
    }

    fn user(cwd: &str, id: &str, text: &str, meta: bool) -> String {
        serde_json::json!({
            "type": "user", "userType": "external", "cwd": cwd, "sessionId": id, "isMeta": meta,
            "timestamp": "2026-12-04T10:00:00.000Z", "message": {"role": "user", "content": text}
        })
        .to_string()
    }

    fn write(dir: &Path, name: &str, lines: &[String]) -> PathBuf {
        std::fs::create_dir_all(dir).expect("mkdir");
        let p = dir.join(name);
        std::fs::write(&p, lines.join("\n") + "\n").expect("write");
        p
    }

    fn touch(p: &Path, secs_ago: u64) {
        let t = SystemTime::now() - Duration::from_secs(secs_ago);
        std::fs::File::options()
            .write(true)
            .open(p)
            .and_then(|f| f.set_modified(t))
            .expect("set mtime");
    }

    #[test]
    fn lists_the_folders_sessions_newest_first_with_their_titles() {
        let home = tmp();
        let work = tmp();
        let other = tmp();
        let w = work.path().to_string_lossy().to_string();
        let o = other.path().to_string_lossy().to_string();
        let proj = home.path().join(".k/projects/x");
        let a = "11111111-1111-4111-8111-111111111111";
        let b = "22222222-2222-4222-8222-222222222222";
        let c = "33333333-3333-4333-8333-333333333333";
        let fa = write(
            &proj,
            "a.jsonl",
            &[
                r#"{"type":"summary"}"#.into(),
                user(&w, a, "<command-name>/clear</command-name>", false),
                user(&w, a, "caveat", true),
                user(&w, a, "  fix the\nlogin   bug ", false),
            ],
        );
        let fb = write(&proj, "b.jsonl", &[user(&w, b, "add tests", false)]);
        let fc = write(&proj, "c.jsonl", &[user(&o, c, "elsewhere", false)]);
        touch(&fa, 300);
        touch(&fb, 100);
        touch(&fc, 10);
        let m = manifest();
        let spec = m.sessions.as_ref().expect("sessions");
        let glob = spec
            .expanded_glob(&home.path().to_string_lossy(), None)
            .expect("glob");
        let src = Source {
            spec,
            reply: m.reply.as_ref(),
            glob: &glob,
        };
        let got = list(&src, work.path(), None);
        let ids: Vec<&str> = got.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, [b, a], "only this folder's sessions, newest first");
        assert_eq!(
            got[1].title, "fix the login bug",
            "notices and skipped prefixes are not the title"
        );
        assert_eq!(got[0].title, "add tests");
        assert!(got[0].started_at_ms > 0 && got[0].updated_at_ms > got[1].updated_at_ms);
        assert_eq!(list(&src, work.path(), Some(a)).len(), 1);
        assert!(
            list(&src, work.path(), Some(c)).is_empty(),
            "another folder's session is never found"
        );
    }

    #[test]
    fn an_account_folder_replaces_the_kinds_own() {
        let m = manifest();
        let spec = m.sessions.as_ref().expect("sessions");
        assert_eq!(
            spec.expanded_glob("/h", None).as_deref(),
            Some("/h/.k/projects/*/*.jsonl")
        );
        assert_eq!(
            spec.expanded_glob("/h", Some("/data/acct-1/")).as_deref(),
            Some("/data/acct-1/projects/*/*.jsonl")
        );
    }

    #[test]
    fn an_id_that_could_be_read_as_an_option_is_left_out() {
        let home = tmp();
        let work = tmp();
        let w = work.path().to_string_lossy().to_string();
        write(
            &home.path().join(".k/projects/x"),
            "a.jsonl",
            &[user(&w, "--dangerously-skip-permissions", "hi", false)],
        );
        let m = manifest();
        let spec = m.sessions.as_ref().expect("sessions");
        let glob = spec
            .expanded_glob(&home.path().to_string_lossy(), None)
            .expect("glob");
        let src = Source {
            spec,
            reply: m.reply.as_ref(),
            glob: &glob,
        };
        assert!(list(&src, work.path(), None).is_empty());
    }

    #[test]
    fn titles_are_cleaned_and_cut() {
        assert_eq!(clean_title("a\u{7}b\tc\n\nd"), "a b c d");
        let long = "x".repeat(200);
        let t = clean_title(&long);
        assert_eq!(t.chars().count(), TITLE_CHARS);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn a_deadline_ends_the_list() {
        let home = tmp();
        let work = tmp();
        let w = work.path().to_string_lossy().to_string();
        write(
            &home.path().join(".k/projects/x"),
            "a.jsonl",
            &[user(
                &w,
                "11111111-1111-4111-8111-111111111111",
                "hi",
                false,
            )],
        );
        let m = manifest();
        let spec = m.sessions.as_ref().expect("sessions");
        let glob = spec
            .expanded_glob(&home.path().to_string_lossy(), None)
            .expect("glob");
        let src = Source {
            spec,
            reply: m.reply.as_ref(),
            glob: &glob,
        };
        assert!(list_until(&src, work.path(), None, Instant::now()).is_empty());
    }
}
