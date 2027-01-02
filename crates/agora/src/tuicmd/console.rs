//! The console's state and its surroundings: themes, key and layout files, alerts, and terminal modes.

use super::*;

/// The console's state that outlives one hub session.
pub(super) struct Console {
    pub(super) window: agora_tui::backend::Window,
    pub(super) app: App,
    pub(super) parser: Parser,
    /// F518222: the link was lost and no live screen was drawn since: what is typed is thrown away.
    pub(super) blind: Blind,
    /// The quit key's own state while blind: the shell's does not change.
    pub(super) quit_keys: Option<QuitKeys>,
    /// Something typed may not have reached its machine, or was thrown away, and the footer has not said so yet.
    pub(super) typing_lost: bool,
    /// t-19446: a try to reach the hub failed and none has succeeded since (not set while the first try is still under way).
    pub(super) unanswered: bool,
    pub(super) snapshot: Option<Snapshot>,
    pub(super) signs: agora_tui::client::SessionSigns,
    /// The selected agent, by hub-wide id (the tree's rows move as agents come and go).
    pub(super) selected: String,
    pub(super) notice: String,
    pub(super) armed: Option<Armed>,
    /// The hub said something changed while a full-screen view held the screen: the console asks for a fresh snapshot after it.
    pub(super) stale: bool,
    /// Agents whose terminal is never sized to the pane: the one this client itself runs in (see the console's size loop).
    pub(super) not_sized: std::collections::HashSet<String>,
    /// What was typed into each chat agent's line and not sent yet: kept when the conversation is opened again (a fresh snapshot
    /// reconnects the console, another tab comes to the front), so a draft is never lost.
    pub(super) drafts: std::collections::HashMap<String, Vec<u8>>,
    /// The "could not open" notice put up for a terminal or conversation, cleared when the open later works (also after a
    /// reconnect, when the machine is back).
    pub(super) open_failed_notice: Option<String>,
    /// When the footer's notice was put up: it gives way to the summary after NOTICE_FOR.
    pub(super) notice_at: Instant,
    /// The two-click rule for opening an address (see `LinkConfirm`); told when the footer was drawn.
    pub(super) links: agora_tui::termio::LinkConfirm,
    /// A request shown whole outside the inspector (the chat tab's pane shows its agent's): y / n may answer it without asking again.
    pub(super) shown_request: Option<String>,
    /// The requests on the screen now and since when: an answer key counts only for one of these.
    pub(super) drawn_requests: Drawn,
    pub(super) request_tick: u64,
    pub(super) box_expiry: u64,
    pub(super) note: Note,
    /// ADR-0065: the machines that ask to join, for an owner's session. Memory only.
    pub(super) pair: agora_tui::pair::Book,
    /// ADR-0088 (t-11018): the machines' preview suggestions said lately in the footer, so a repeat within the minute is not said
    /// again. Memory only.
    pub(super) suggested: agora_tui::suggested::Said,
    /// ADR-0196 (t-11453): the address the footer last said an agent asked to open, for Shift+O. Memory only; the machine keeps the
    /// full address and refuses a take once the offer ended.
    pub(super) offered: Option<agora_tui::offered::Offered>,
    /// ADR-0196 (t-11453): whether Shift+O opens an offer on this computer ([`opens_here`]): not over SSH, and with a graphical
    /// session. Read once at the start.
    pub(super) opens_here: bool,
    /// #1086, #1099: what the hub said of this person's role on this connection (`PairStatus`, or a folder refused for the role), for
    /// the folder picker. Asked again after a lost link, since the hub ends a connection when the role changes.
    pub(super) role: agora_tui::picker::Role,
    pub(super) colors: ColorMode,
    /// ADR-0041: typing into the agent in front was refused until its owner allows it; `g` (from the list: Ctrl-] then g) asks.
    pub(super) typing_refused: Option<TypingRefused>,
    /// The footer notice that said so, taken away with it.
    pub(super) typing_notice: String,
    /// The agent (`node/local`) typing was allowed for here, and the last request sent before: a refusal of that typing, read
    /// later, is old news. Per session (request numbers start over on a reconnect).
    pub(super) typing_allowed: Option<(String, u64)>,
    /// ADR-0096: the first messages of Helpers started here, sent once each agent is ready (this client's memory only).
    pub(super) first_messages: agora_tui::helper::FirstMessages,
    /// A question was asked over the console ([`over_console`]) while a batch of input was handled: the rest of that batch was
    /// typed before the question was seen, so none of it may answer anything (ADR-0063).
    pub(super) asked: bool,
    /// The newest typing each terminal's machine took in this session, (node, terminal) to request: a refusal read in a later turn
    /// for typing sent before it is old news (answers can come out of order).
    pub(super) typing_taken: Taken,
    /// ADR-0095: machines that answered a "Give to an agent" in a way that says they do not take tasks (`board::lacks_give`); their
    /// agents are not offered again until the machine goes offline or comes back with another build, or the link to the hub is lost
    /// (as the web window does, #885).
    pub(super) give_lacking: agora_tui::board::Lacking,
    /// ADR-0091: the plan-limit readings the session got, as of the last snapshot (the Usage panel, M8.9).
    pub(super) quotas: Vec<agora_protocol::v1::AgentQuotaObserved>,
    /// t-6444: the certificate ends this console already asked a fresh snapshot about, for as long as it runs.
    pub(super) lapse_asked: agora_tui::cert_lapse::LapseAsked,
    /// ADR-0130: the accepted-task notices the team chat shows (the owner's channel notices and this person's own), the hint count
    /// they were read at (`None`: read them when the team chat is on screen), and the kinds a hub refused (asked no more this link).
    pub(super) notices: Vec<agora_tui::traffic::Notice>,
    pub(super) notices_read: Option<u64>,
    pub(super) notices_refused: (bool, bool),
    /// M8.9: what each agent a Changes panel shows changed, and when it was asked ([`super::FilesAsked`]).
    pub(super) changes: Vec<(String, agora_tui::panels::Changes, super::FilesAsked)>,
    /// M8.9: the top folder of each agent a Files or File manager panel shows, and when it was asked.
    pub(super) listings: Vec<(String, agora_tui::panels::Listing, super::FilesAsked)>,
    /// M8.9: the conversations followed for panes that have not the keyboard: the agent, its stream (0 once it ended), what it said, and
    /// when opening it last failed.
    pub(super) convos: Vec<Convo>,
    /// ADR-0113: the theme in use and how its file looked when it was last read.
    pub(super) theme: ThemeUse,
    /// ADR-0068: the arrangement in use as last written to `tui-layout.json`, so it is written again only when it changed.
    pub(super) layout_saved: String,
    /// Where it is written: set only when the console is started for real (a console made in a test never writes a file).
    pub(super) layout_file: Option<PathBuf>,
    /// M6.7: the bell and desktop notification when an agent finishes or needs you, and the last look they are decided from. Kept
    /// across reconnects (a routine refresh is not a first look).
    pub(super) alerts: agora_tui::alerts::Alerts,
    /// Whether this client's output is a terminal: set only when the console is started for real, so a console made in a test (or one
    /// whose output is not a terminal) never writes a bell or an OSC sequence.
    pub(super) alerts_tty: bool,
    /// Where the alert settings are kept (`tui-settings` in the Agora folder); `None` in a test.
    pub(super) settings_file: Option<PathBuf>,
    /// The alerts' clock starts here.
    pub(super) started: Instant,
}

/// ADR-0113 step 3: the theme the console uses (`theme::folder::Choice`, kept in `tui-theme` in the Agora folder) and the stamp of its
/// file, asked again every [`THEME_CHECK`] so an edited theme file shows without a restart (live reload).
pub(super) struct ThemeUse {
    pub(super) choice: agora_tui::theme::folder::Choice,
    pub(super) stamp: agora_tui::theme::folder::Stamp,
    pub(super) checked: Instant,
}

impl Default for ThemeUse {
    fn default() -> Self {
        ThemeUse {
            choice: agora_tui::theme::folder::Choice::Terminal,
            stamp: None,
            checked: Instant::now(),
        }
    }
}

/// How often the theme file in use is asked whether it changed (its size and time only; it is read again only then).
pub(super) const THEME_CHECK: Duration = Duration::from_secs(1);

/// The terminal client's themes folder: `themes` in the Agora folder.
pub(super) fn themes_folder() -> PathBuf {
    home().join(agora_tui::theme::folder::FOLDER)
}

/// The themes folder as the theme list shows it: `~/.agora/themes` under the home folder.
pub(super) fn themes_folder_shown() -> String {
    let folder = themes_folder();
    let home_dir = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match home_dir.and_then(|h| {
        folder
            .strip_prefix(PathBuf::from(h))
            .ok()
            .map(Path::to_path_buf)
    }) {
        Some(rest) if std::env::var_os("AGORA_HOME").is_none() => {
            format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
        }
        _ => folder.display().to_string(),
    }
}

/// Uses `choice` in the console: the shell's look, or the terminal's own colours with the reason when its file cannot be used now.
/// The choice is kept either way, so a file fixed later is used again (live reload). Answers the notice to show, if any.
pub(super) fn apply_theme(
    say: &Say,
    c: &mut Console,
    choice: agora_tui::theme::folder::Choice,
) -> Option<String> {
    use agora_tui::theme::folder;
    let dir = themes_folder();
    c.theme.stamp = folder::path_of(&choice, &dir).and_then(|p| folder::stamp(&p));
    c.theme.checked = Instant::now();
    let notice = match folder::resolve(&choice, &dir) {
        Ok(Some((theme, scheme))) => {
            c.app.look = agora_tui::theme::map::Shell::new(&theme, scheme, c.colors);
            None
        }
        Ok(None) => {
            c.app.look = None;
            None
        }
        Err(_) => {
            c.app.look = None;
            let file = choice.file_name().unwrap_or_default().to_string();
            Some(say.text(key!("tui-theme-fell-back"), &[("file", Arg::Str(file))]))
        }
    };
    c.theme.choice = choice;
    notice
}

/// Live reload: the theme file in use is used again when it changed since it was read. Answers whether the window must be drawn
/// again, and the notice when the file cannot be used any more.
pub(super) fn reload_theme(say: &Say, c: &mut Console) -> (bool, Option<String>) {
    use agora_tui::theme::folder;
    if c.theme.checked.elapsed() < THEME_CHECK {
        return (false, None);
    }
    c.theme.checked = Instant::now();
    let Some(path) = folder::path_of(&c.theme.choice, &themes_folder()) else {
        return (false, None);
    };
    if folder::stamp(&path) == c.theme.stamp {
        return (false, None);
    }
    let choice = c.theme.choice.clone();
    let before = c.app.look;
    let notice = apply_theme(say, c, choice);
    (c.app.look != before || notice.is_some(), notice)
}

/// ADR-0068 decision 6: the keybindings file in the Agora folder (`keybindings.json`, as the web window exports it).
pub(super) fn keys_file() -> PathBuf {
    home().join(agora_tui::keys::file::FILE)
}

/// Puts the keys of the keybindings file at `file` in force in `app` (the defaults when there is none or it cannot be used: a file
/// with any problem is not used at all). Answers the notice to show: why the file is not used, or what of it is not used here.
pub(super) fn use_keys(say: &Say, app: &mut App, file: &Path) -> Option<String> {
    use agora_tui::keys::{file as keys_file, notes, Keymap};
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    match keys_file::load(file) {
        Ok(None) => {
            app.keys = Keymap::default();
            None
        }
        Ok(Some(f)) => {
            app.keys = Keymap::new(&f);
            let said = notes(&app.keys, &text);
            (!said.is_empty()).then(|| said.join("\n"))
        }
        Err(issues) => {
            app.keys = Keymap::default();
            let mut lines = vec![say.text(key!("tui-keys-refused"), &[])];
            lines.extend(issues.iter().map(|i| keys_file::issue_text(i, &text)));
            Some(lines.join("\n"))
        }
    }
}

/// ADR-0068: the saved layouts' folder (`layouts` in the Agora folder, beside `themes`), and the file of the arrangement in use
/// (`tui-layout.json`, beside `tui-theme`).
pub(super) fn layouts_folder() -> PathBuf {
    home().join(agora_tui::layout::store::FOLDER)
}

pub(super) fn current_layout_file() -> PathBuf {
    home().join(agora_tui::layout::store::CURRENT_FILE)
}

/// The arrangement in use as the text `tui-layout.json` holds.
pub(super) fn layout_text(app: &App) -> String {
    serde_json::to_string(&agora_tui::layout::store::workspace_value(&app.workspace()))
        .unwrap_or_default()
}

/// The saved layouts' folder as notices show it: `~/.agora/layouts` under the home folder.
pub(super) fn layouts_folder_shown() -> String {
    let folder = layouts_folder();
    let home_dir = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match home_dir.and_then(|h| {
        folder
            .strip_prefix(PathBuf::from(h))
            .ok()
            .map(Path::to_path_buf)
    }) {
        Some(rest) if std::env::var_os("AGORA_HOME").is_none() => {
            format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
        }
        _ => folder.display().to_string(),
    }
}

/// Why a saved layout could not be used, in words.
pub(super) fn layout_error_text(
    say: &Say,
    name: &str,
    e: agora_tui::layout::store::LoadError,
) -> String {
    use agora_tui::layout::store::LoadError;
    use agora_tui::layout::tree::LayoutError;
    let at = match &e {
        LoadError::Layout(LayoutError::Json(n)) => vec![("line", Arg::Str(n.to_string()))],
        LoadError::Layout(LayoutError::Invalid(f)) => vec![("field", Arg::Str(f.clone()))],
        _ => Vec::new(),
    };
    let why = say.text(
        match e {
            LoadError::Missing => key!("tui-layout-error-missing"),
            LoadError::TooLarge => key!("tui-layout-error-too-large"),
            LoadError::Unreadable => key!("tui-layout-error-unreadable"),
            LoadError::Layout(LayoutError::Json(_)) => key!("tui-layout-error-json"),
            LoadError::Layout(LayoutError::Invalid(f)) if f.is_empty() => {
                key!("tui-layout-error-invalid")
            }
            LoadError::Layout(LayoutError::Invalid(_)) => key!("tui-layout-error-field"),
            LoadError::Layout(LayoutError::Newer) => key!("tui-layout-error-newer"),
            LoadError::Layout(LayoutError::TooDeep) => key!("tui-layout-error-too-deep"),
            LoadError::Layout(LayoutError::TooMany) => key!("tui-layout-error-too-many"),
        },
        &at,
    );
    say.text(
        key!("tui-layout-cannot-use"),
        &[("name", Arg::Str(name.to_string())), ("why", Arg::Str(why))],
    )
}

/// The agents a layout's panes may keep: those the hub lists, and any of a machine that is not online now (the hub cannot say it
/// is gone). A pane of an agent its own online machine no longer has is closed (`Prune`).
pub(super) fn layout_alive(s: &Snapshot, ws: &agora_tui::layout::engine::Workspace) -> Vec<String> {
    let panes = agora_tui::layout::tree::panes_of(&ws.layout.root);
    // A snapshot with no agent at all (the hub just started) says nothing about which are gone, as in the web window.
    if s.agents.is_empty() {
        return panes
            .iter()
            .filter_map(|p| p.bound_agent())
            .map(str::to_string)
            .collect();
    }
    panes
        .iter()
        .filter_map(|p| p.bound_agent())
        .filter(|a| {
            s.agents.iter().any(|x| x.agent_id == *a)
                || !a
                    .split_once('/')
                    .is_some_and(|(node, _)| s.nodes.iter().any(|n| n.node_id == node && n.online))
        })
        .map(str::to_string)
        .collect()
}

/// ADR-0068 decision 7: the terminals of the other panes on screen in a tiled layout are watched, and only those. A pane behind a
/// tab, hidden by a maximized one, or that the window is too small to tile is not watched; the pane in focus is the console's own
/// `preview`. A stream that could not be opened is tried again after RETRY_OPEN. Each is sized to its pane once per size, as the web
/// window reports each tile's size (the hub keeps the smallest a terminal is shown at); never the terminal this client runs in.
pub(super) fn sync_tiles(
    session: &mut Session,
    s: &Snapshot,
    c: &Console,
    area: Area,
    tiles: &mut agora_tui::layout::streams::Streams<Preview>,
    tried: &mut std::collections::HashMap<String, Instant>,
    sized: &mut std::collections::HashMap<String, (u16, u16)>,
) {
    let wanted = c
        .app
        .tile_streams(area, |a| s.terminals.iter().any(|t| t.agent_id == a));
    let active = c.app.active_agent();
    let others: Vec<&(String, Area)> = wanted
        .iter()
        .filter(|(a, _)| Some(a.as_str()) != active)
        .collect();
    let want: Vec<&str> = others.iter().map(|(a, _)| a.as_str()).collect();
    for p in tiles.unwanted(&want) {
        p.close(session);
    }
    tried.retain(|_, at| at.elapsed() < RETRY_OPEN);
    tiles.open_missing(&want, |a| {
        // t-10876: nothing is asked of an away machine; its pane is watched once the machine is back.
        if tried.contains_key(a) || agora_tui::split::machine_away(s, a).is_some() {
            return None;
        }
        let in_band = agora_tui::client::repaints_in_band(session, s, a);
        let p = Preview::open(session, a, in_band).ok();
        if p.is_none() {
            tried.insert(a.to_string(), Instant::now());
        }
        p
    });
    sized.retain(|a, _| want.contains(&a.as_str()));
    for (agent, body) in others {
        if body.width == 0 || body.height == 0 || c.not_sized.contains(agent) {
            continue;
        }
        if sized.get(agent) != Some(&(body.width, body.height)) {
            if let Some((node, local)) = agent.split_once('/') {
                session.terminal_resize(node, &format!("t-{local}"), body.width, body.height);
            }
            sized.insert(agent.clone(), (body.width, body.height));
        }
    }
}

impl Console {
    /// A console with nothing held yet, drawn in `window`.
    pub(super) fn new(window: agora_tui::backend::Window, colors: ColorMode) -> Self {
        Console {
            window,
            app: App::default(),
            parser: Parser::default(),
            blind: Blind::default(),
            quit_keys: None,
            typing_lost: false,
            unanswered: false,
            snapshot: None,
            signs: Default::default(),
            selected: String::new(),
            notice: String::new(),
            armed: None,
            shown_request: None,
            drawn_requests: Drawn::default(),
            request_tick: u64::MAX,
            box_expiry: 0,
            stale: false,
            not_sized: std::collections::HashSet::new(),
            drafts: std::collections::HashMap::new(),
            open_failed_notice: None,
            notice_at: Instant::now(),
            links: agora_tui::termio::LinkConfirm::default(),
            note: Note::default(),
            pair: agora_tui::pair::Book::default(),
            suggested: agora_tui::suggested::Said::default(),
            offered: None,
            opens_here: opens_here(),
            role: agora_tui::picker::Role::Unknown,
            colors,
            typing_refused: None,
            typing_notice: String::new(),
            typing_allowed: None,
            first_messages: agora_tui::helper::FirstMessages::default(),
            asked: false,
            typing_taken: std::collections::HashMap::new(),
            give_lacking: agora_tui::board::Lacking::default(),
            quotas: Vec::new(),
            lapse_asked: agora_tui::cert_lapse::LapseAsked::default(),
            notices: Vec::new(),
            notices_read: None,
            notices_refused: (false, false),
            changes: Vec::new(),
            listings: Vec::new(),
            convos: Vec::new(),
            theme: ThemeUse::default(),
            layout_saved: String::new(),
            layout_file: None,
            alerts: agora_tui::alerts::Alerts::default(),
            alerts_tty: false,
            settings_file: None,
            started: Instant::now(),
        }
    }

    /// Milliseconds since the console started, the alerts' clock.
    pub(super) fn alert_clock(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// M6.7: the bytes an alert writes to this client's terminal: the bell, and the desktop notification when one is asked for, its text a
/// fixed phrase with the agent's name made safe. Nothing when the console's output is not a terminal.
pub(super) fn alert_output(say: &Say, c: &Console, ev: &agora_tui::alerts::Event) -> Vec<u8> {
    use agora_tui::alerts;
    let name = c.snapshot.as_ref().map_or_else(
        || ev.agent.clone(),
        |s| agora_tui::split::agent_label(s, &ev.agent),
    );
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let (title, body) = alerts::message(ev.kind, &name, &text);
    alerts::alert_bytes(&c.alerts.prefs, c.alerts_tty, &title, &body)
}

/// Gives the alert, if any, on the real terminal (after the frame: a bell and an OSC sequence move nothing on screen).
pub(super) fn give_alert(say: &Say, c: &Console, ev: Option<agora_tui::alerts::Event>) {
    let Some(ev) = ev else {
        return;
    };
    let bytes = alert_output(say, c, &ev);
    if !bytes.is_empty() {
        let mut out = std::io::stdout();
        let _ = out.write_all(&bytes);
        let _ = out.flush();
    }
}

/// M6.7: the palette's "Turn the bell off / on": the setting changes now and is kept in `tui-settings` (the file is written again with
/// both settings). Answers the notice.
pub(super) fn toggle_bell(say: &Say, c: &mut Console) -> String {
    c.alerts.prefs.sound = !c.alerts.prefs.sound;
    c.app.bell = c.alerts.prefs.sound;
    let saved = c
        .settings_file
        .as_ref()
        .map_or(Ok(()), |f| agora_tui::alerts::save(f, &c.alerts.prefs));
    let said = say.text(
        if c.alerts.prefs.sound {
            key!("tui-bell-on")
        } else {
            key!("tui-bell-off")
        },
        &[],
    );
    match saved {
        Ok(()) => said,
        Err(_) => format!(
            "{said} {}",
            say.text(
                key!("tui-settings-not-kept"),
                &[("file", Arg::Str(agora_tui::alerts::FILE.to_string()))]
            )
        ),
    }
}

/// A notice too long for the footer is shown whole in a box above it until the next key (the trust command must be readable and
/// copyable); `c` copies the command in it, when it has one.
#[derive(Default)]
pub(super) struct Note {
    /// The notice the box was opened for (a new notice opens it again).
    pub(super) seen: String,
    pub(super) open: bool,
    /// The box has been on screen: only a key after that closes it (a key in the same burst as the command must not).
    pub(super) drawn: bool,
    /// What `c` puts on the clipboard: the `agora node trust` command the notice asks the user to run.
    pub(super) copy: Option<String>,
}

/// How a trust notice may name the `agora` program: run from its folder on Windows or elsewhere, or found in the `PATH`. The longer
/// spellings come first, since `agora node trust …` stands inside `./agora node trust …`.
pub(super) const TRUST_PROGRAMS: [&str; 3] = [r".\agora.exe", "./agora", "agora"];

/// The `agora node trust` command for `device`, with `program` as a notice names it.
pub(super) fn trust_command_with(program: &str, device: &Device) -> String {
    format!(
        "{program} node trust {} {}",
        device.id,
        device.public_key_hex()
    )
}

/// The `agora node trust` command that `notice` asks the user to run, as it spells it, for `c` to copy: a copy that dropped the
/// folder (`./`, `.\`) would not run where the notice said to run it (t-19128 N2).
pub(super) fn trust_command_in(notice: &str, device: &Device) -> Option<String> {
    TRUST_PROGRAMS
        .iter()
        .map(|p| trust_command_with(p, device))
        .find(|cmd| notice.contains(cmd.as_str()))
}

/// The terminal reports mouse presses, drags and the wheel (SGR encoding) while the console holds the mouse, and not while a screen a
/// question draws itself reads plain bytes. Pastes are framed independently of this ([`bracketed_paste`]), so a paste that began
/// before a question stays one while the mouse is off.
pub(super) fn mouse_mode(on: bool) {
    let mut out = std::io::stdout();
    // Motion with no button (1003) is only switched on while the open program asked for it (`mouse_motion`): never by this.
    HOST_MOTION.store(false, std::sync::atomic::Ordering::Relaxed);
    write_mouse(&mut out, on);
}

/// Writes [`mouse_sequence`] to `out`.
pub(super) fn write_mouse(out: &mut impl Write, on: bool) {
    let _ = out.write_all(mouse_sequence(on));
    let _ = out.flush();
}

/// What [`mouse_mode`] writes: the mouse modes only, never the paste framing (DECSET 2004).
pub(super) fn mouse_sequence(on: bool) -> &'static [u8] {
    if on {
        b"\x1b[?1003l\x1b[?1000h\x1b[?1002h\x1b[?1006h"
    } else {
        b"\x1b[?1003l\x1b[?1000l\x1b[?1002l\x1b[?1006l"
    }
}

/// Whether this terminal frames pastes (DECSET 2004) right now.
pub(super) static HOST_PASTE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Asks this terminal to frame pastes (2004) or not; returns whether it did before, to put back.
pub(super) fn bracketed_paste(on: bool) -> bool {
    set_paste(&mut std::io::stdout(), &HOST_PASTE, on)
}

/// [`bracketed_paste`] on any writer and state: writes DECSET 2004 only when `on` differs from what `state` says it is.
pub(super) fn set_paste(
    out: &mut impl Write,
    state: &std::sync::atomic::AtomicBool,
    on: bool,
) -> bool {
    let was = state.swap(on, std::sync::atomic::Ordering::Relaxed);
    if was != on {
        let _ = out.write_all(if on { b"\x1b[?2004h" } else { b"\x1b[?2004l" });
        let _ = out.flush();
    }
    was
}

/// Whether this terminal is reporting motion with no button (DECSET 1003) right now.
pub(super) static HOST_MOTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Asks this terminal for motion with no button while `on` (the open program switched on "any motion" mouse reporting and the
/// mouse is held), and stops asking when it is not: a terminal that reports every movement is a load nobody wants for nothing.
pub(super) fn mouse_motion(on: bool) {
    if HOST_MOTION.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
        let mut out = std::io::stdout();
        let _ = out.write_all(if on { b"\x1b[?1003h" } else { b"\x1b[?1003l" });
        let _ = out.flush();
    }
}

pub(super) fn window_area() -> Area {
    let (cols, rows) = agora_platform::terminal_size().unwrap_or((100, 30));
    Area::new(0, 0, cols, rows)
}

/// ADR-0196 D1 (t-11453): whether this terminal client runs where the person is, so Shift+O may take an offer and open it here: not in an
/// SSH session, and with a graphical session for a browser.
pub(super) fn opens_here() -> bool {
    let ssh = ["SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    agora_tui::offered::opens_here(ssh, agora_platform::graphical_session())
}
