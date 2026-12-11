//! ADR-0172 decisions 3 and 4: connecting and disconnecting write the `[[gh_bindings]]` list of the node's own `github.toml`, and
//! nothing else in it. The file is the owner's (App bindings, webhook settings, comments), so an edit keeps every other line as
//! written: a connect appends one entry; a disconnect drops the entries of that project. Each result is read back and must equal
//! the old file's settings with exactly that change, or nothing is written.

use std::path::Path;

use super::{Config, GhBinding, MAX_CONFIG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditError {
    /// The file there is not a valid `github.toml` (the node reads no binding from it either); the owner fixes it first.
    Invalid,
    /// The project has a GitHub App binding on this machine, which reads already and wins (decision 1).
    AppBound,
    /// The file could not be read or written, or the edit did not read back as intended.
    Io,
}

/// The settings of a valid file, or of none (`""`).
fn parse(text: &str) -> Result<Config, EditError> {
    toml::from_str::<Config>(text)
        .ok()
        .filter(Config::valid)
        .ok_or(EditError::Invalid)
}

fn same_project(a: &str, b: &str) -> bool {
    agora_core::fold_project_id(a) == agora_core::fold_project_id(b)
}

/// Whether two files' settings are the same but for their `gh` bindings.
fn same_but_gh(a: &Config, b: &Config) -> bool {
    a.webhook_port == b.webhook_port
        && a.webhook_host == b.webhook_host
        && a.local_post_commit == b.local_post_commit
        && a.bindings == b.bindings
}

/// The file's lines cut where a table starts: `[name]` or `[[name]]` at a line's start. The first part is what comes before any
/// table. Anything this misreads (a line of a multi-line array that starts with `[`) is caught when the result is read back.
fn sections(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with('[')
            && t[1..]
                .trim_start()
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '[' || c == '"')
        {
            parts.push(String::new());
        }
        if let Some(last) = parts.last_mut() {
            last.push_str(line);
        }
    }
    parts
}

/// Whether a section is a `[[gh_bindings]]` entry of `project_id`.
fn is_gh_entry_of(section: &str, project_id: &str) -> bool {
    let header = section.lines().next().unwrap_or_default();
    let header = header.split('#').next().unwrap_or_default();
    let compact: String = header.chars().filter(|c| !c.is_whitespace()).collect();
    if compact != "[[gh_bindings]]" {
        return false;
    }
    let body = section.split_once('\n').map_or("", |(_, body)| body);
    toml::from_str::<GhBinding>(body).is_ok_and(|b| same_project(&b.project_id, project_id))
}

/// The file with `project_id`'s `gh` entries dropped, or `None` when it has none.
pub(crate) fn without(text: &str, project_id: &str) -> Result<Option<String>, EditError> {
    let old = parse(text)?;
    if !old
        .gh_bindings
        .iter()
        .any(|b| same_project(&b.project_id, project_id))
    {
        return Ok(None);
    }
    let new_text: String = sections(text)
        .into_iter()
        .filter(|s| !is_gh_entry_of(s, project_id))
        .collect();
    let new = parse(&new_text).map_err(|_| EditError::Io)?;
    let kept: Vec<_> = old
        .gh_bindings
        .iter()
        .filter(|b| !same_project(&b.project_id, project_id))
        .cloned()
        .collect();
    (same_but_gh(&old, &new) && new.gh_bindings == kept)
        .then_some(Some(new_text))
        .ok_or(EditError::Io)
}

/// The file with `project_id` bound read-only to `repository_id` (an earlier `gh` entry of the project replaced).
pub(crate) fn with(text: &str, project_id: &str, repository_id: u64) -> Result<String, EditError> {
    let old = parse(text)?;
    if old
        .bindings
        .iter()
        .any(|b| same_project(&b.project_id, project_id))
    {
        return Err(EditError::AppBound);
    }
    let mut new_text = without(text, project_id)?.unwrap_or_else(|| text.to_owned());
    if !new_text.is_empty() && !new_text.ends_with('\n') {
        new_text.push('\n');
    }
    if !new_text.is_empty() {
        new_text.push('\n');
    }
    // `toml::Value`'s own quoting, so a project id is one TOML string whatever it holds.
    new_text.push_str(&format!(
        "[[gh_bindings]]\nproject_id = {}\nrepository_id = {repository_id}\n",
        toml::Value::String(project_id.to_owned())
    ));
    let new = parse(&new_text).map_err(|_| EditError::Io)?;
    let mut wanted: Vec<_> = old
        .gh_bindings
        .iter()
        .filter(|b| !same_project(&b.project_id, project_id))
        .cloned()
        .collect();
    wanted.push(GhBinding {
        project_id: project_id.to_owned(),
        repository_id,
    });
    (same_but_gh(&old, &new) && new.gh_bindings == wanted)
        .then_some(new_text)
        .ok_or(EditError::Io)
}

fn read(data: &Path) -> Result<String, EditError> {
    match agora_platform::read_small_regular_file_no_follow(&data.join("github.toml"), MAX_CONFIG) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| EditError::Invalid),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(EditError::Io),
    }
}

fn write(data: &Path, text: &str) -> Result<(), EditError> {
    if text.len() as u64 > MAX_CONFIG {
        return Err(EditError::Io);
    }
    agora_platform::write_private(&data.join("github.toml"), text.as_bytes())
        .map_err(|_| EditError::Io)
}

/// Binds `project_id` on this node read-only to `repository_id` in `<data>/github.toml`.
pub(crate) fn connect(data: &Path, project_id: &str, repository_id: u64) -> Result<(), EditError> {
    write(data, &with(&read(data)?, project_id, repository_id)?)
}

/// Removes `project_id`'s read-only binding from `<data>/github.toml`. `false`: there was none (nothing is written).
pub(crate) fn disconnect(data: &Path, project_id: &str) -> Result<bool, EditError> {
    match without(&read(data)?, project_id)? {
        Some(text) => write(data, &text).map(|()| true),
        None => Ok(false),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const OWNER_FILE: &str = "# the owner's notes\nwebhook_port = 8443\nwebhook_host = \"hooks.example.com\"\n\n\
        [[bindings]] # the App\nproject_id = \"id:app\"\nrepository_id = 1\napp_id = 2\ninstallation_id = 3\n";

    #[test]
    fn a_connect_appends_one_entry_and_keeps_every_other_line() {
        let text = with(OWNER_FILE, "id:p", 42).unwrap();
        assert!(text.starts_with(OWNER_FILE), "{text}");
        assert!(
            text.ends_with("[[gh_bindings]]\nproject_id = \"id:p\"\nrepository_id = 42\n"),
            "{text}"
        );
        let config = parse(&text).unwrap();
        assert_eq!(config.gh_bindings.len(), 1);
        assert_eq!(config.webhook_port, Some(8443));
        // Connecting again replaces the entry; a second project gets its own.
        let again = with(&with(&text, "id:p", 43).unwrap(), "id:q", 7).unwrap();
        let ids: Vec<_> = parse(&again)
            .unwrap()
            .gh_bindings
            .into_iter()
            .map(|b| (b.project_id, b.repository_id))
            .collect();
        assert_eq!(ids, [("id:p".to_owned(), 43), ("id:q".to_owned(), 7)]);
        // A Git-found project's id folds as the node folds it: GitHub's path case does not make another project.
        let remote = with(
            "",
            "github.com/Owner/Repo#0123456789abcdef0123456789abcdef01234567",
            1,
        )
        .unwrap();
        let folded = with(
            &remote,
            "github.com/owner/repo#0123456789abcdef0123456789abcdef01234567",
            2,
        )
        .unwrap();
        assert_eq!(parse(&folded).unwrap().gh_bindings.len(), 1);
        // From no file at all.
        assert_eq!(
            with("", "id:p", 42).unwrap(),
            "[[gh_bindings]]\nproject_id = \"id:p\"\nrepository_id = 42\n"
        );
        // A project id is one TOML string whatever it holds; one with a control character is no project id, and nothing is written.
        let odd = with("", "id:\"x\" ]] [[bindings]]", 5).unwrap();
        assert_eq!(
            parse(&odd).unwrap().gh_bindings[0].project_id,
            "id:\"x\" ]] [[bindings]]"
        );
        assert!(parse(&odd).unwrap().bindings.is_empty());
        assert_eq!(with("", "id:x\n[[bindings]]", 5), Err(EditError::Io));
    }

    #[test]
    fn a_disconnect_drops_only_that_projects_entries() {
        let text = with(&with(OWNER_FILE, "id:p", 42).unwrap(), "id:q", 7).unwrap();
        let left = without(&text, "id:p").unwrap().unwrap();
        let config = parse(&left).unwrap();
        assert_eq!(config.gh_bindings.len(), 1);
        assert_eq!(config.gh_bindings[0].project_id, "id:q");
        assert_eq!(config.bindings.len(), 1);
        assert!(left.starts_with(OWNER_FILE));
        // None there: nothing to write.
        assert_eq!(without(&left, "id:p").unwrap(), None);
        assert_eq!(without("", "id:p").unwrap(), None);
    }

    #[test]
    fn an_app_bound_project_or_an_invalid_file_is_left_alone() {
        assert_eq!(with(OWNER_FILE, "id:app", 9), Err(EditError::AppBound));
        assert_eq!(
            with("webhook_port = \"x\"\n", "id:p", 9),
            Err(EditError::Invalid)
        );
        assert_eq!(
            with("[[gh_bindings]]\nproject_id = \"id:p\"\n", "id:q", 9),
            Err(EditError::Invalid)
        );
        assert_eq!(without("not toml [", "id:p"), Err(EditError::Invalid));
    }

    #[test]
    fn the_file_is_written_private_and_read_back() {
        let dir = std::env::temp_dir().join(format!("agora-gh-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("github.toml"), OWNER_FILE).unwrap();
        connect(&dir, "id:p", 42).unwrap();
        assert_eq!(Config::load_gh(&dir).len(), 1);
        assert_eq!(Config::load(&dir).len(), 1);
        assert!(disconnect(&dir, "id:p").unwrap());
        assert!(!disconnect(&dir, "id:p").unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("github.toml")).unwrap(),
            format!("{OWNER_FILE}\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
