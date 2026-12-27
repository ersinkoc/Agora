//! ADR-0178: the hub's page can open a local confirmation, and only the bundled
//! window can ask the local CLI to save. Keep file paths and revisions off the hub page.

use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};

use crate::{nav, on_hub_page, words, Locale, Saved};

const WINDOW: &str = "flow-policy";
const PAGE: &str = "/flow-policy.html";

#[derive(Clone, PartialEq, Eq)]
struct Target {
    machine: String,
    cli: PathBuf,
    data: PathBuf,
    data_identity: agora_platform::DirectoryIdentity,
    hub: tauri::Url,
    fingerprint: String,
    node: agora_platform::ProcessIdentity,
}

struct Opened {
    target: Target,
    opened: Instant,
}

#[derive(Default)]
pub(crate) struct FlowSettings(Mutex<Option<Opened>>);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Off,
    Give,
    GiveAndCheck,
}

impl Mode {
    const fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Give => "give",
            Self::GiveAndCheck => "give_and_check",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Snapshot {
    mode: Mode,
    revision: String,
}

#[derive(Serialize)]
pub(crate) struct Form {
    tag: &'static str,
    snapshot: Option<Snapshot>,
    machine: String,
    text: std::collections::BTreeMap<&'static str, String>,
}

fn user_home() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn cli() -> Option<PathBuf> {
    let own_bin = user_home().map(|dir| dir.join(".local/bin"));
    let path = env::var_os("PATH").unwrap_or_default();
    let name = format!("agora{}", env::consts::EXE_SUFFIX);
    env::split_paths(&path)
        .chain(own_bin)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

fn data_dir(home: &Path) -> PathBuf {
    let mut args = env::args_os().skip(1);
    args.find(|arg| arg == "--node-data")
        .and_then(|_| args.next())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("data"))
}

fn link_matches(report: &str, machine: &str, hub: &tauri::Url, fingerprint: &str) -> Option<u32> {
    let mut lines = report.lines();
    if lines.next()? != "up" {
        return None;
    }
    let pid = lines.next()?.parse().ok()?;
    if lines.next()? != machine {
        return None;
    }
    let url = tauri::Url::parse(lines.next()?).ok()?;
    (url.scheme() == "wss"
        && url.host_str() == hub.host_str()
        && url.port_or_known_default() == hub.port_or_known_default()
        && lines.next()? == fingerprint)
        .then_some(pid)
}

fn running(
    data: &Path,
    machine: &str,
    address: &tauri::Url,
    fingerprint: &str,
) -> Option<agora_platform::ProcessIdentity> {
    let report_path = data.join("hub-link");
    if !report_path.is_file() {
        return None;
    }
    let report = agora_platform::open_lock_private(&report_path).ok()?;
    let mut text = String::new();
    report.take(2049).read_to_string(&mut text).ok()?;
    if text.len() > 2048 {
        return None;
    }
    let pid = link_matches(&text, machine, address, fingerprint)?;
    let lock_path = data.join("data.lock");
    if !lock_path.is_file() {
        return None;
    }
    let lock = agora_platform::open_lock_private(&lock_path).ok()?;
    if !matches!(lock.try_lock(), Err(fs::TryLockError::WouldBlock)) {
        return None;
    }
    agora_platform::process_identity(pid).ok()
}

fn target<R: Runtime>(app: &tauri::AppHandle<R>, machine: &str) -> Option<Target> {
    if machine.is_empty() || machine.len() > 255 || machine.chars().any(char::is_control) {
        return None;
    }
    let home = crate::drop::agora_home(|key| env::var_os(key));
    let path = app.path().app_config_dir().ok()?.join("hub.json");
    let saved: Saved = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let address = crate::browser_address(&saved.hub)?;
    let fingerprint = agora_desktop_tunnel::fingerprint(&saved.ca_pem).ok()?;
    let data = data_dir(&home);
    if !data.is_absolute() {
        return None;
    }
    let data = data.canonicalize().ok()?;
    let data_identity = agora_platform::directory_identity(&data).ok()?;
    let node = running(&data, machine, &address, &fingerprint)?;
    Some(Target {
        machine: machine.into(),
        cli: cli()?,
        data,
        data_identity,
        hub: address,
        fingerprint,
        node,
    })
}

fn local_page(url: &tauri::Url) -> bool {
    nav::app_protocol(url)
        && url.path() == PAGE
        && url.query().is_none()
        && url.fragment().is_none()
}

fn run_cli(
    target: &Target,
    mode: Option<Mode>,
    revision: Option<&str>,
) -> Result<Snapshot, &'static str> {
    let mut command = Command::new(&target.cli);
    command
        .args([
            "node",
            "flow",
            mode.map_or("status", Mode::word),
            "--json",
            "--data",
        ])
        .arg(&target.data)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    if let Some(revision) = revision {
        command.args(["--if-policy-revision", revision]);
    }
    let output = command.output().map_err(|_| "unavailable")?;
    if output.status.success() {
        return serde_json::from_slice(&output.stdout).map_err(|_| "unavailable");
    }
    if serde_json::from_slice::<serde_json::Value>(&output.stdout)
        .is_ok_and(|reply| reply["error"] == "changed")
    {
        return Err("changed");
    }
    Err("failed")
}

/// The untrusted hub page can check presentation or open the local form.
#[tauri::command]
pub(crate) async fn open_flow_settings<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    machine: String,
    open: bool,
) -> Result<bool, &'static str> {
    if webview.label() != "main" || !webview.url().is_ok_and(|url| on_hub_page(&app, &url)) {
        return Err("refused");
    }
    let Some(target) = target(&app, &machine) else {
        return Ok(false);
    };
    if !open {
        return Ok(true);
    }
    let tag = app
        .state::<Locale>()
        .0
        .lock()
        .map_err(|_| "failed")?
        .clone();
    let title = words(&tag)
        .render("desktop-flow-title", &[])
        .ok_or("failed")?;
    let window = app.get_webview_window(WINDOW);
    {
        let state = app.state::<FlowSettings>();
        let mut opened = state.0.lock().map_err(|_| "failed")?;
        if opened
            .as_ref()
            .is_some_and(|last| last.opened.elapsed() < Duration::from_secs(2))
        {
            return Err("busy");
        }
        if window.is_some() {
            if let Some(opened) = opened.as_mut() {
                if opened.target != target {
                    return Err("changed");
                }
                opened.opened = Instant::now();
            }
        } else {
            *opened = Some(Opened {
                target,
                opened: Instant::now(),
            });
        }
    }

    if let Some(window) = window {
        let _ = window.set_focus();
        return Ok(true);
    }

    WebviewWindowBuilder::new(
        &app,
        WINDOW,
        WebviewUrl::App(PAGE.trim_start_matches('/').into()),
    )
    .title(title)
    .inner_size(510.0, 500.0)
    .min_inner_size(350.0, 400.0)
    .on_navigation(local_page)
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .build()
    .map_err(|_| "failed")?;
    Ok(true)
}

fn confirmed_target<R: Runtime>(
    window: &tauri::WebviewWindow<R>,
    state: &FlowSettings,
) -> Result<Target, &'static str> {
    if window.label() != WINDOW || !window.url().is_ok_and(|url| local_page(&url)) {
        return Err("refused");
    }
    let opened = state.0.lock().map_err(|_| "failed")?;
    let original = &opened.as_ref().ok_or("refused")?.target;
    let current = target(window.app_handle(), &original.machine).ok_or("unavailable")?;
    (current == *original).then_some(current).ok_or("changed")
}

#[tauri::command]
pub(crate) async fn flow_settings_form<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, FlowSettings>,
    locale: State<'_, Locale>,
) -> Result<Form, &'static str> {
    let target = confirmed_target(&window, &state)?;
    let tag = locale.0.lock().map_err(|_| "failed")?.clone();
    let catalog = words(&tag);
    let text = [
        "title",
        "intro",
        "off",
        "give",
        "give_and_check",
        "off_help",
        "give_help",
        "give_and_check_help",
        "last_confirmed",
        "save",
        "saved",
        "changed",
        "failed",
    ]
    .into_iter()
    .filter_map(|word| {
        catalog
            .render(&format!("desktop-flow-{word}"), &[])
            .map(|t| (word, t))
    })
    .collect();
    tauri::async_runtime::spawn_blocking(move || {
        let snapshot = run_cli(&target, None, None).ok();
        Ok(Form {
            tag: if agora_i18n::catalog::primary_language(&tag) == "tr" {
                "tr"
            } else {
                "en"
            },
            snapshot,
            machine: target.machine,
            text,
        })
    })
    .await
    .map_err(|_| "failed")?
}

#[tauri::command]
pub(crate) async fn save_flow_settings<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, FlowSettings>,
    revision: String,
    mode: Mode,
) -> Result<Snapshot, &'static str> {
    if !window.is_focused().unwrap_or(false)
        || revision.len() != 64
        || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("refused");
    }
    let target = confirmed_target(&window, &state)?;
    tauri::async_runtime::spawn_blocking(move || run_cli(&target, Some(mode), Some(&revision)))
        .await
        .map_err(|_| "failed")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_data_directory_must_report_the_selected_machine_and_hub() {
        let hub = tauri::Url::parse("https://host.example:7443/").unwrap();
        let report = "up\n42\ndesk\nwss://host.example:7443/link\nCA\n";
        assert_eq!(link_matches(report, "desk", &hub, "CA"), Some(42));
        assert_eq!(link_matches(report, "remote", &hub, "CA"), None);
        assert_eq!(link_matches(report, "desk", &hub, "OTHER"), None);
        assert_eq!(link_matches("up\n", "desk", &hub, "CA"), None);
        let other_hub = tauri::Url::parse("https://other.example:7443/").unwrap();
        assert_eq!(link_matches(report, "desk", &other_hub, "CA"), None);
    }

    #[test]
    fn only_the_owner_private_report_for_a_held_data_folder_is_live() {
        let data = env::temp_dir().join(format!("agora-flow-live-report-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        agora_platform::ensure_private_dir(&data).unwrap();
        let data_lock = agora_platform::open_lock_private(&data.join("data.lock")).unwrap();
        let hub = tauri::Url::parse("https://host.example:7443/").unwrap();
        let report = format!(
            "up\n{}\ndesk\nwss://host.example:7443/link\nCA\n",
            std::process::id()
        );
        let note = data.join("hub-link");
        agora_platform::write_private(&note, report.as_bytes()).unwrap();
        assert!(running(&data, "desk", &hub, "CA").is_none());
        data_lock.lock().unwrap();
        assert!(running(&data, "desk", &hub, "CA").is_some());
        assert!(running(&data, "remote", &hub, "CA").is_none());
        let alias = data.join("another-name");
        fs::hard_link(&note, &alias).unwrap();
        assert!(running(&data, "desk", &hub, "CA").is_none());
        drop(data_lock);
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn only_the_bundled_page_is_a_flow_settings_origin() {
        for url in [
            "tauri://localhost/flow-policy.html",
            "http://tauri.localhost/flow-policy.html",
        ] {
            assert!(local_page(&tauri::Url::parse(url).unwrap()));
        }
        for url in [
            "http://127.0.0.1:7444/flow-policy.html",
            "https://example.com/flow-policy.html",
            "tauri://localhost/index.html",
            "tauri://localhost/flow-policy.html?mode=give",
        ] {
            assert!(!local_page(&tauri::Url::parse(url).unwrap()));
        }
    }
}
