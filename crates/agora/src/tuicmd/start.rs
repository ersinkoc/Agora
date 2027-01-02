//! Starting agents from the terminal client: picking a folder, settings, the signed launch, and following it.

use super::*;

/// Use the list's machine name in both start paths. Only a name shared by two machines needs its id.
pub(super) fn start_machine(snapshot: &Snapshot, id: &str) -> String {
    let Some(node) = snapshot.nodes.iter().find(|n| n.node_id == id) else {
        return plain(id);
    };
    let name = plain(agora_tui::split::machine_name(node));
    if snapshot
        .nodes
        .iter()
        .any(|other| other.node_id != id && plain(agora_tui::split::machine_name(other)) == name)
    {
        format!("{name} ({})", plain(id))
    } else {
        name
    }
}

/// `s`: asks which agent to start on the machine the pointer is on (or the first online one with a project), then starts it in that
/// project. Returns the line to show.
pub(super) fn start(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    ask: &mut dyn Asker,
) -> String {
    let from_selected = snapshot.agents.iter().find(|a| a.agent_id == selected);
    let target = from_selected
        .map(|a| (a.node_id.clone(), a.project_id.clone()))
        .or_else(|| {
            snapshot
                .checkouts
                .iter()
                .find(|c| {
                    snapshot
                        .nodes
                        .iter()
                        .any(|n| n.node_id == c.node_id && n.online)
                })
                .map(|c| (c.node_id.clone(), c.project_id.clone()))
        });
    let Some((node, project)) = target else {
        return say.text(key!("tui-start-nowhere"), &[]);
    };
    let shown = start_machine(snapshot, &node);
    let machine = [("machine", Arg::Str(shown.clone()))];
    let all = match session.agent_kinds_all(&node) {
        Ok(all) => all,
        Err(code) => return say.text(key!("tui-start-failed"), &[("code", Arg::Str(code))]),
    };
    // #1133: a registry kind that fetches its program starts only by a start this device signs, which `s` (an unsigned start in a
    // project) cannot be; the folder start (`f`) signs it.
    let signed_only: Vec<String> = all
        .iter()
        .filter(|k| needs_signed_start(&k.kind, &k.program))
        .map(|k| k.kind.clone())
        .collect();
    let (kinds, missing) = split_kinds(say, all);
    if kinds.is_empty() {
        let none = say.text(key!("tui-start-none"), &machine);
        return missing.map_or(none.clone(), |m| format!("{none} {m}"));
    }
    let pick = pick_kind(
        say,
        ask,
        &shown,
        &[],
        &kinds,
        missing.as_deref(),
        window_area(),
        Duration::from_secs(30),
    );
    let Some((kind, name)) = pick.and_then(|i| kinds.get(i)) else {
        return String::new();
    };
    if signed_only.contains(kind) {
        return say.text(
            key!("tui-start-signed-only"),
            &[("name", Arg::Str(plain(name)))],
        );
    }
    let scope = format!("project:{project}");
    // The last refusal with its parameters, so the line can tell the person's role from anything else (#1044).
    let mut refused = ErrorInfo::default();
    match with_grant(say, session, ask, (&node, &scope, &["agent.start"]), |s| {
        s.start_agent(&node, &project, kind).map_err(|e| {
            let code = e.code.clone();
            refused = e;
            code
        })
    }) {
        Tried::Done(Ok(agent)) => say.text(key!("tui-started"), &[("agent", Arg::Str(agent))]),
        Tried::Done(Err(_)) => start_refusal(say, &refused, "AgentStart"),
        Tried::Declined => String::new(),
        Tried::Line(l) => l,
    }
}

/// What the folder picker asks a machine (#1099: apart from the session, so the dialogue is tested without a hub).
pub(super) trait Folders {
    /// The folder `path` on `node` (`""`: its home folder), signed for exactly that folder; `client.sign` when this terminal could not
    /// sign.
    fn list(
        &mut self,
        node: &str,
        path: &str,
    ) -> Result<agora_protocol::v1::DirectoryEntries, ErrorInfo>;
}

/// The machines' folders through the hub, each `directory.list` signed by this terminal's key (ADR-0052).
pub(super) struct SignedFolders<'a> {
    pub(super) session: &'a mut Session,
    pub(super) device: &'a Device,
}

impl Folders for SignedFolders<'_> {
    fn list(
        &mut self,
        node: &str,
        path: &str,
    ) -> Result<agora_protocol::v1::DirectoryEntries, ErrorInfo> {
        let Some(auth) = self
            .device
            .authorize(node, "list", path, "", "", false, false, now_ms())
        else {
            return Err(ErrorInfo {
                code: "client.sign".into(),
                ..ErrorInfo::default()
            });
        };
        self.session.list_folder(node, path, auth)
    }
}

/// An error that says nothing about the folder asked for: the link, the hub or the machine failed (`client.unreachable`,
/// `node.timeout`, `node.offline`, ...). Another folder would fail the same way.
pub(super) fn says_nothing_of_the_folder(code: &str) -> bool {
    code.starts_with("client.")
        || code.starts_with("node.")
        || code.starts_with("hub.")
        || code == "internal"
}

/// How the folder picker ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Browsed {
    /// The folder chosen on the machine.
    Chosen { node: String, path: String },
    /// The line to show instead (empty: the user cancelled).
    Said(String),
    /// The machine does not trust this terminal's key.
    NotTrusted(String),
}

/// The folder picker of [`start_in_folder`] (ADR-0053): one machine's folders at a time, from where the person's role lets them look
/// (#1086, #1099). `role` is what this connection knows of it; set here when a machine's answer tells more.
#[allow(clippy::too_many_lines)] // one dialogue: where to open, what each answer means, the keys
pub(super) fn browse_folders(
    say: &Say,
    folders: &mut dyn Folders,
    snapshot: &Snapshot,
    selected: &str,
    ask: &mut dyn Asker,
    color: bool,
    role: &mut agora_tui::picker::Role,
) -> Browsed {
    let signing_failed = || {
        Browsed::Said(say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("client.sign".into()))],
        ))
    };
    let online: Vec<&agora_protocol::v1::NodeSnapshot> =
        snapshot.nodes.iter().filter(|n| n.online).collect();
    if online.is_empty() {
        return Browsed::Said(say.text(key!("tui-start-nowhere"), &[]));
    }
    // The selected agent's machine when it is online, else the first online one; `m` goes to the next.
    let mut at = snapshot
        .agents
        .iter()
        .find(|a| a.agent_id == selected)
        .and_then(|a| online.iter().position(|n| n.node_id == a.node_id))
        .unwrap_or(0);
    // #1086: a person the hub said is not the owner may look only inside their projects (ADR-0049 Amendment A), so their picker opens
    // at their project's folder on the machine (or offers their projects there) and never goes above one; the owner's opens at the
    // home folder, as before. #1099: with the role not known (the plain list), it opens at the project folder too, as the window does,
    // and goes up as the machine says, so a member is never refused a first folder.
    use agora_tui::picker::{project_roots, At, Nav, Role};
    let nav_for = |node: &str, role: Role| Nav::for_role(role, project_roots(snapshot, node));
    let mut nav = nav_for(&online[at].node_id, *role);
    let mut target = nav.start();
    // #1099: the choice of projects is offered once the machine let this person look into one of them (a viewer is told at once);
    // asked once per machine in one dialogue, so going round the machines with `m` does not ask again.
    let mut probed: std::collections::HashSet<String> = std::collections::HashSet::new();
    // #1099: the home folder tried once in place of a project folder that cannot be listed.
    let mut home_tried = false;
    // What was shown before the last step: a step into a folder the hub refuses for the person's role goes back to it.
    let mut before: Option<(Nav, At, agora_protocol::v1::DirectoryEntries)> = None;
    let mut notice = String::new();
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    'browse: loop {
        let node = online[at];
        let name = start_machine(snapshot, &node.node_id);
        let folder = match &target {
            At::Projects => {
                let first = nav.probe(snapshot, &node.node_id);
                if let Some(first) = first.filter(|_| probed.insert(node.node_id.clone())) {
                    match folders.list(&node.node_id, &first) {
                        Err(e) if e.code == "client.sign" => return signing_failed(),
                        Err(e) if e.code == "approval.signature_invalid" => {
                            return Browsed::NotTrusted(node.node_id.clone())
                        }
                        Err(e) if e.code == "protocol.capability_missing" => {
                            return Browsed::Said(say.text(key!("tui-folder-unsupported"), &[]))
                        }
                        // Not to be taken for a viewer's: a folder a project they were not granted was also reported in is refused
                        // to a member too, so the choice stays, with the reason.
                        Err(e) if refused_for_role(&e, "DirectoryList") => {
                            *role = Role::Limited;
                            nav = nav_for(&node.node_id, Role::Limited);
                            notice = say.text(key!("tui-folder-role"), &[]);
                        }
                        Ok(_) | Err(_) => {}
                    }
                }
                nav.projects_listing()
            }
            At::Folder(path) => {
                match folders.list(&node.node_id, path) {
                    Ok(f) => {
                        // #1099: a way up from a member's project folder: the hub no longer keeps them inside their projects.
                        if nav.answered(&f) {
                            *role = nav.role();
                        }
                        f
                    }
                    Err(e) if e.code == "client.sign" => return signing_failed(),
                    Err(e) if e.code == "approval.signature_invalid" => {
                        return Browsed::NotTrusted(node.node_id.clone())
                    }
                    // t-2937: a trusted device whose signature fell outside the machine's time window: a clock is off.
                    Err(e) if e.code == "approval.expired" => {
                        return Browsed::Said(say.text(key!("tui-clock-off"), &[]))
                    }
                    Err(e) if e.code == "protocol.capability_missing" => {
                        return Browsed::Said(say.text(key!("tui-folder-unsupported"), &[]))
                    }
                    // #1044: the hub does not let this person's role look into this folder.
                    Err(e) if refused_for_role(&e, "DirectoryList") => {
                        let roots = project_roots(snapshot, &node.node_id);
                        if !nav.confined() && path.is_empty() && !roots.is_empty() {
                            // Refused the home folder: a member, who may look in their projects.
                            *role = Role::Limited;
                            nav = Nav::projects(roots);
                            target = nav.start();
                            continue;
                        }
                        let Some((back, at_before, shown)) = before.take() else {
                            return Browsed::Said(say.text(key!("tui-folder-role"), &[]));
                        };
                        // A folder of another project inside theirs, or a link out of it: they stay where they were, told why.
                        nav = back;
                        target = at_before;
                        notice = say.text(key!("tui-folder-role"), &[]);
                        shown
                    }
                    Err(e) => {
                        // A folder that cannot be listed (gone, a secret one): back to where the picker opens, saying why.
                        // Where this picker opens: the home folder for `Nav::machine`, so a home folder that fails ends here.
                        let mut fresh = nav_for(&node.node_id, nav.role());
                        let mut start = fresh.start();
                        if start == target
                            && nav.role() == Role::Unknown
                            && !path.is_empty()
                            && !home_tried
                            && !says_nothing_of_the_folder(&e.code)
                        {
                            // #1099: with the role not known, the project folder itself cannot be listed (gone, a secret one): the
                            // home folder, where the owner's picker always opened (a member is refused it once and goes on in their
                            // projects). Once per dialogue, and not when the link or the machine failed, which no folder would help.
                            home_tried = true;
                            fresh = Nav::machine();
                            start = fresh.start();
                        }
                        if start == target {
                            return Browsed::Said(
                                say.text(key!("tui-folder-failed"), &[("code", Arg::Str(e.code))]),
                            );
                        }
                        notice = say.text(key!("tui-folder-failed"), &[("code", Arg::Str(e.code))]);
                        nav = fresh;
                        target = start;
                        before = None;
                        continue;
                    }
                }
            }
        };
        let projects = target == At::Projects;
        let mut pick = 0usize;
        loop {
            let (cols, rows) = agora_platform::terminal_size().unwrap_or((100, 30));
            let view = agora_tui::picker::Picker {
                machine: &name,
                folder: &folder,
                selected: pick,
                notice: &notice,
                projects,
                color,
                cols,
                rows,
            };
            ask.frame(agora_tui::picker::frame(&view, &text).as_bytes());
            // A resized window draws the picker again for its size.
            let k = match key_or_resize(ask.rx(), Duration::from_secs(120)) {
                Some(Some(k)) => k,
                Some(None) => continue,
                None => return Browsed::Said(String::new()),
            };
            notice.clear();
            let count = folder.entries.len();
            match k {
                b'j' if count > 0 => pick = (pick + 1) % count,
                b'k' if count > 0 => pick = (pick + count - 1) % count,
                b'\r' | b'\n' => {
                    let back = nav.clone();
                    let next = if projects {
                        nav.open_project(pick)
                    } else {
                        folder.entries.get(pick).map(|e| nav.open(&folder, &e.name))
                    };
                    if let Some(next) = next {
                        before = Some((back, std::mem::replace(&mut target, next), folder));
                        continue 'browse;
                    }
                }
                0x7f | 0x08 | b'h' if !projects => {
                    let back = nav.clone();
                    if let Some(next) = nav.up(&folder) {
                        before = Some((back, std::mem::replace(&mut target, next), folder));
                        continue 'browse;
                    }
                }
                b'm' if online.len() > 1 => {
                    at = (at + 1) % online.len();
                    nav = nav_for(&online[at].node_id, *role);
                    target = nav.start();
                    before = None;
                    continue 'browse;
                }
                b' ' | b'.' if !projects => {
                    return Browsed::Chosen {
                        node: node.node_id.clone(),
                        path: folder.path.clone(),
                    }
                }
                0x1b | b'q' | 3 => return Browsed::Said(String::new()),
                _ => {}
            }
        }
    }
}

/// Start an agent in a folder the user picks on a machine (ADR-0053): the machine's folders through `directory.list`, then the chosen
/// one through `directory.inspect` and `agent.launch`, each signed by this terminal's key for exactly that folder (ADR-0052). Answers
/// the line to show; empty when the user cancelled. `role`: what this connection knows of the person's role (#1086, #1099); set here
/// when the hub refuses a folder for the role.
#[allow(clippy::too_many_lines)] // one dialogue: browse, choose, confirm, launch
pub(super) fn start_in_folder(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    ask: &mut dyn Asker,
    color: bool,
    role: &mut agora_tui::picker::Role,
) -> String {
    start_folder(
        say,
        session,
        snapshot,
        selected,
        ask,
        (color, role),
        None,
        &mut None,
    )
}

/// An agent a start in a folder started: its hub-wide id and its kind's integration level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Started {
    pub(super) agent: String,
    /// How its first message goes, if it gets one (ADR-0096, ADR-0145).
    pub(super) first: Option<agora_tui::helper::First>,
}

/// The start in a folder (`f`), or Helper's (ADR-0096) with `helper`: then the kind is the first of the preset's kinds the machine
/// has installed (no question), and the preset's settings are preselected. Everything else is the same signed start: the folder, a
/// changed project's question, how the agent acts (asked and confirmed every time) and the settings' questions. Says the line to
/// show; an agent it started is put in `started`.
#[allow(clippy::too_many_arguments)]
pub(super) fn start_folder(
    say: &Say,
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    ask: &mut dyn Asker,
    (color, role): (bool, &mut agora_tui::picker::Role),
    helper: Option<&agora_tui::helper::Preset>,
    started: &mut Option<Started>,
) -> String {
    let Some(device) = device() else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("device".into()))],
        );
    };
    let not_trusted = |device: &Device, node: &str| {
        not_trusted(
            say,
            device,
            node_binary(snapshot, node).as_deref(),
            node_os(snapshot, node),
        )
    };
    let (node, folder) = match browse_folders(
        say,
        &mut SignedFolders {
            session,
            device: &device,
        },
        snapshot,
        selected,
        ask,
        color,
        role,
    ) {
        Browsed::Chosen { node, path } => (node, path),
        Browsed::Said(line) => return line,
        Browsed::NotTrusted(node) => return not_trusted(&device, &node),
    };
    let Some(auth) = device.authorize(&node, "inspect", &folder, "", "", false, false, now_ms())
    else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("client.sign".into()))],
        );
    };
    let info = match session.inspect_folder(&node, &folder, auth) {
        Ok(i) => i,
        Err(e) if e.code == "approval.signature_invalid" => return not_trusted(&device, &node),
        Err(e) => return start_refusal(say, &e, "DirectoryInspect"),
    };
    // Which agent: the machine's installed kinds by number, as `s` asks.
    let shown = start_machine(snapshot, &node);
    let machine = [("machine", Arg::Str(shown.clone()))];
    let mut levels = std::collections::HashMap::new();
    let mut listing = std::collections::HashSet::new();
    let mut accounting = std::collections::HashSet::new();
    let (kinds, missing) = match session.agent_kinds_all(&node) {
        Ok(all) => {
            levels.extend(all.iter().map(|k| (k.kind.clone(), k.level)));
            listing.extend(all.iter().filter(|k| k.sessions).map(|k| k.kind.clone()));
            accounting.extend(all.iter().filter(|k| k.accounts).map(|k| k.kind.clone()));
            split_kinds(say, all)
        }
        Err(code) => return say.text(key!("tui-start-failed"), &[("code", Arg::Str(code))]),
    };
    if kinds.is_empty() {
        let none = say.text(key!("tui-start-none"), &machine);
        return missing.map_or(none.clone(), |m| format!("{none} {m}"));
    }
    let kind: &str = if let Some(preset) = helper {
        // Helper: the first of the preset's kinds this machine has, asked nothing; none of them: nothing is started.
        let installed: Vec<&str> = kinds.iter().map(|(k, _)| k.as_str()).collect();
        let Some(kind) = agora_tui::helper::pick(preset, &installed) else {
            let none = say.text(key!("tui-helper-no-kind"), &machine);
            return missing.map_or(none.clone(), |m| format!("{none} {m}"));
        };
        kind
    } else {
        let pick = pick_kind(
            say,
            ask,
            &shown,
            &[plain(&info.path)],
            &kinds,
            missing.as_deref(),
            window_area(),
            Duration::from_secs(60),
        );
        let Some((kind, _)) = pick.and_then(|i| kinds.get(i)) else {
            return String::new();
        };
        kind
    };
    // A folder whose project changed since an agent last ran there needs the user's yes (ADR-0052).
    let accept = !info.previous_project_id.is_empty();
    if accept {
        let question = lines_of(&say.text(key!("tui-folder-identity"), &[]));
        if ask.answer(&question, Duration::from_secs(60)) != Some(b'y') {
            return String::new();
        }
    }
    // ADR-0134 decision 4 (t-6790): which account it starts with, for a kind that can keep accounts on this machine, asked only when the
    // machine has some for it (a Helper starts with the machine's choice). A list that cannot be had says so and offers only that.
    let mut account = String::new();
    if helper.is_none() && accounting.contains(kind) {
        let list =
            || match device.authorize(&node, "accounts", "", kind, "", false, false, now_ms()) {
                Some(auth) => session
                    .agent_accounts(&node, kind, auth)
                    .map_err(|e| e.code),
                None => Err("client.sign".into()),
            };
        match ask_account(say, ask, kind, list) {
            Some(a) => account = a,
            None => return String::new(),
        }
    }
    // ADR-0154: which conversation it starts with, for a kind whose machine lists them (a Helper always starts a new one).
    let lists = snapshot
        .nodes
        .iter()
        .find(|n| n.node_id == node)
        .and_then(|n| n.capabilities.as_ref())
        .is_some_and(|c| c.names.iter().any(|n| n == agora_tui::sessions::CAPABILITY));
    let mut resume = String::new();
    if helper.is_none() && lists && listing.contains(kind) {
        let list = || match device.authorize(
            &node,
            "sessions",
            &info.path,
            kind,
            "",
            false,
            false,
            now_ms(),
        ) {
            Some(auth) => session
                .agent_sessions(&node, kind, &info.path, &account, auth)
                .map_err(|e| e.code),
            None => Err("client.sign".into()),
        };
        match ask_session(say, ask, &node, list) {
            Picked::New => {}
            Picked::Earlier(id) => resume = id,
            Picked::Said(line) => return line,
        }
    }
    // ADR-0059: how it acts. "Ask before acting" is the default (Enter, 1, or any key that is not an option); an option that lets the
    // agent act without asking is used only after a second question whose default keeps asking.
    let offered = session.kind_options(&node, kind).unwrap_or_default();
    let skips: Vec<_> = offered
        .iter()
        .filter(|o| o.skips_permissions)
        .take(8)
        .collect();
    let mut launch_options = Vec::new();
    // Only what this window itself asked about and the user accepted (a separate signed list, never part of an id).
    let mut confirmed_launch_options = Vec::new();
    if !skips.is_empty() {
        let label = |o: &agora_protocol::v1::LaunchOption| {
            let said = say.text(&o.label, &[]);
            plain(if said == o.label { &o.id } else { &said })
        };
        let mut menu = vec![say.text(key!("tui-start-acts"), &[]), String::new()];
        menu.push(say.text(
            key!("tui-start-item"),
            &[
                ("n", Arg::Num(1)),
                ("name", Arg::Str(say.text(key!("option-ask"), &[]))),
            ],
        ));
        for (i, o) in skips.iter().enumerate() {
            menu.push(say.text(
                key!("tui-start-item"),
                &[("n", Arg::Num(i as i64 + 2)), ("name", Arg::Str(label(o)))],
            ));
        }
        let Some(k) = ask.key(&menu, Duration::from_secs(60)) else {
            return String::new();
        };
        if matches!(k, 0x1b | b'q' | 3) {
            return String::new();
        }
        let picked = (b'2'..=b'9')
            .contains(&k)
            .then(|| skips.get(usize::from(k - b'2')))
            .flatten();
        if let Some(o) = picked {
            let question = lines_of(&say.text(
                key!("tui-start-confirm-skip"),
                &[("name", Arg::Str(label(o)))],
            ));
            // Confirmed here: signed with the start; the node refuses an option that skips permissions without it.
            if ask.answer(&question, Duration::from_secs(60)) == Some(b'y') {
                launch_options.push(o.id.clone());
                confirmed_launch_options.push(o.id.clone());
            }
        }
    }
    // ADR-0066: the kind's settings (model, effort, ...), one question each; nothing chosen sends none, as before. A machine that
    // offers none (or an older one) asks nothing. What was chosen last time for this kind on this machine is preselected (decision 3);
    // how the agent acts above is never remembered, so an option that skips permissions is asked and confirmed every time.
    let specs = session.kind_settings(&node, kind).unwrap_or_default();
    let memory = home().join(agora_tui::launch::MEMORY_FILE);
    let mut remembered = agora_tui::launch::recall(&memory, &node, kind);
    // Helper: the preset's settings are preselected over what was chosen last (only where the kind offers them, as any).
    if let Some(preset) = helper {
        remembered.retain(|(id, _)| !preset.settings.iter().any(|(p, _)| p == id));
        remembered.extend(preset.settings.iter().cloned());
    }
    let Some(settings) = ask_settings(say, ask, specs, &remembered) else {
        return String::new();
    };
    let sent = settings.clone();
    let Some(launch) = signed_launch(
        &device,
        &node,
        (&info.path, &info.project_id, kind),
        accept,
        (launch_options, confirmed_launch_options),
        settings,
        (&account, &resume),
        now_ms(),
    ) else {
        return say.text(
            key!("tui-answer-failed"),
            &[("code", Arg::Str("client.sign".into()))],
        );
    };
    match session.launch_in(&node, launch) {
        Ok(agent) => {
            // A convenience: a choice that cannot be kept is simply not preselected next time. A Helper's start is the preset's,
            // not the person's last choice for the kind, so it is not remembered.
            if helper.is_none() {
                let _ = agora_tui::launch::remember(&memory, &node, kind, &sent);
            }
            let level = levels.get(kind).copied().unwrap_or_default();
            // ADR-0145: a terminal agent gets it only where its machine waits for the agent's ready screen (`prompt.startup`).
            let capabilities = snapshot
                .nodes
                .iter()
                .find(|n| n.node_id == node)
                .and_then(|n| n.capabilities.as_ref())
                .map(|c| c.names.as_slice());
            let first = agora_tui::helper::first_message(kind, level, capabilities);
            let line = match helper {
                None => say.text(key!("tui-started"), &[("agent", Arg::Str(agent.clone()))]),
                Some(p) if !p.instruction.is_empty() && first.is_some() => say.text(
                    key!("tui-helper-started-brief"),
                    &[("agent", Arg::Str(agent.clone()))],
                ),
                Some(p) if !p.instruction.is_empty() => say.text(
                    key!("tui-helper-started-terminal"),
                    &[("agent", Arg::Str(agent.clone()))],
                ),
                Some(_) => say.text(
                    key!("tui-helper-started"),
                    &[("agent", Arg::Str(agent.clone()))],
                ),
            };
            *started = Some(Started { agent, first });
            line
        }
        Err(code) if code == "approval.signature_invalid" => not_trusted(&device, &node),
        Err(code) if code == "approval.expired" => say.text(key!("tui-clock-off"), &[]),
        Err(code) if code == "agent.session_not_found" => {
            say.text(key!("tui-session-not-found"), &[])
        }
        Err(code) if code == "agent.session_in_use" => say.text(key!("tui-session-in-use"), &[]),
        // ADR-0134: the machine would not start it with that account, and used none instead.
        Err(code) if code == "agent.account_unavailable" => {
            say.text(key!("tui-start-account-refused"), &[])
        }
        Err(code) => launch_error(say, code),
    }
}

/// ADR-0134 decision 4 (t-6790): asks which of the machine's accounts the start uses ([`agora_tui::account::Question`]), from what
/// `list` answers (the machine's accounts of `kind`, or an error code). Nothing is asked when it has none. The answer is what
/// `AgentLaunch.account_id` sends (empty: the machine's choice, as before), or `None`: cancelled, or no answer in time.
pub(super) fn ask_account(
    say: &Say,
    ask: &mut dyn Asker,
    kind: &str,
    list: impl FnOnce() -> Result<Vec<agora_protocol::v1::AgentAccount>, String>,
) -> Option<String> {
    use agora_tui::account::{rows_of, Question, Step};
    let (rows, failed) = match list() {
        Ok(l) => (rows_of(kind, l), None),
        Err(code) => (Vec::new(), Some(code)),
    };
    let Some(mut q) = Question::new(rows, failed) else {
        return Some(String::new());
    };
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    loop {
        let k = ask.key(&q.lines(&text), Duration::from_secs(60))?;
        match q.key(k) {
            Step::Ask => {}
            Step::Done(account) => return Some(account),
            Step::Cancelled => return None,
        }
    }
}

/// What the conversation question answered.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Picked {
    /// A new conversation (also when the machine listed none).
    New,
    /// This earlier conversation (the tool's own id).
    Earlier(String),
    /// No start: this line to show (empty when cancelled).
    Said(String),
}

/// ADR-0154: asks which conversation a start begins with, from what `list` answers (the machine's earlier conversations of the kind in
/// the folder, or an error code). Nothing is asked when it lists none; a list that failed still offers a new one. Picking one that an
/// agent of `node` holds starts nothing and names that agent.
pub(super) fn ask_session(
    say: &Say,
    ask: &mut dyn Asker,
    node: &str,
    list: impl FnOnce() -> Result<Vec<agora_protocol::v1::NativeSession>, String>,
) -> Picked {
    use agora_tui::sessions::{rows, Choice, Pick, State};
    let (listed, failed) = match list() {
        Ok(l) => (rows(l), None),
        Err(code) => (Vec::new(), Some(code)),
    };
    let Some(mut pick) = Pick::new(listed, failed) else {
        return Picked::New;
    };
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    loop {
        let Some(k) = ask.key(&pick.lines(&text, now_ms()), Duration::from_secs(60)) else {
            return Picked::Said(String::new());
        };
        match pick.key(k) {
            Choice::Ask => {}
            Choice::New => return Picked::New,
            Choice::Earlier(id) => return Picked::Earlier(id),
            Choice::Held(r) => {
                let id = if r.state == State::Interrupted {
                    key!("tui-session-held-interrupted")
                } else {
                    key!("tui-session-held")
                };
                return Picked::Said(
                    say.text(id, &[("agent", Arg::Str(format!("{node}/{}", r.agent_id)))]),
                );
            }
            Choice::Cancelled => return Picked::Said(String::new()),
        }
    }
}

/// ADR-0096: sends the first messages that are due (each Helper in `snapshot` now running between turns: one with a conversation, or
/// a terminal agent its machine types it into by the ready-screen rule, ADR-0145), with the ordinary `agent.prompt`, as the window
/// does. One the machine did not take for a reason that may pass (it was away, the agent waits for an answer, its screen was not ready)
/// is tried at a later snapshot, within the wait; any other answer ends it. Returns the agents whose message was typed into their input
/// box but not entered (`reason = typed`): left there for the person, never sent again.
pub(super) fn send_first_messages(
    session: &mut Session,
    snapshot: &Snapshot,
    messages: &mut agora_tui::helper::FirstMessages,
    now: Instant,
) -> Vec<String> {
    let mut left = Vec::new();
    if messages.is_empty() {
        return left;
    }
    let seen: Vec<agora_tui::helper::Seen<'_>> = snapshot
        .agents
        .iter()
        .map(|a| agora_tui::helper::Seen {
            id: &a.agent_id,
            state: a.state(),
            terminal: snapshot.terminals.iter().any(|t| t.agent_id == a.agent_id),
            running: a.running,
        })
        .collect();
    for (agent, text) in messages.due(&seen, now) {
        let reached = match agent.split_once('/') {
            Some((node, local)) => match session.prompt_info(node, local, &text) {
                Ok(()) => true,
                Err(e) => {
                    let reason = match e.params.get("reason").and_then(|v| v.value.as_ref()) {
                        Some(agora_protocol::v1::param_value::Value::Str(s)) => s.as_str(),
                        _ => "",
                    };
                    if agora_tui::helper::left_typed(&e.code, reason) {
                        left.push(agent.clone());
                    }
                    !agora_tui::helper::not_sent(&e.code, reason)
                }
            },
            None => true,
        };
        messages.settle(&agent, reached, now);
    }
    left
}

/// ADR-0066: asks the start's settings ([`agora_tui::launch::Settings`]), one key at a time, with `remembered` (the last choice for
/// this kind on this machine) preselected; a typed setting reads its keys as text (an arrow types nothing). The chosen pairs in the
/// manifest's order, or `None`: cancelled, or no answer in time.
pub(super) fn ask_settings(
    say: &Say,
    ask: &mut dyn Asker,
    specs: Vec<agora_protocol::v1::LaunchSettingSpec>,
    remembered: &[(String, String)],
) -> Option<Vec<(String, String)>> {
    let Some(mut q) = agora_tui::launch::Settings::with_remembered(specs, remembered) else {
        return Some(Vec::new());
    };
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    loop {
        let lines = q.lines(&text);
        let k = if q.typing() {
            ask.text_key(&lines, Duration::from_secs(60))
        } else {
            ask.key(&lines, Duration::from_secs(60))
        }?;
        match q.key(k) {
            agora_tui::launch::Step::Ask => {}
            agora_tui::launch::Step::Done(chosen) => return Some(chosen),
            agora_tui::launch::Step::Cancelled => return None,
        }
    }
}

/// The launch a start in a folder sends: signed by `device` over exactly its options and settings, in the order sent
/// (`directory-action-v4` when it has settings), the account it chose (`account`, empty for the machine's choice; `directory-action-v5`,
/// ADR-0134) and the earlier conversation it picked (`resume`, empty for a new one; `directory-action-v6`, ADR-0154). `None` when it
/// could not be signed.
#[allow(clippy::too_many_arguments)]
pub(super) fn signed_launch(
    device: &Device,
    node: &str,
    (path, project, kind): (&str, &str, &str),
    accept: bool,
    (launch_options, confirmed_launch_options): (Vec<String>, Vec<String>),
    settings: Vec<(String, String)>,
    (account, resume): (&str, &str),
    now: u64,
) -> Option<agora_protocol::v1::AgentLaunch> {
    let auth = device.authorize_launch_with_session(
        node,
        path,
        kind,
        project,
        false,
        accept,
        &launch_options,
        &confirmed_launch_options,
        &settings,
        account,
        resume,
        now,
    )?;
    Some(agora_protocol::v1::AgentLaunch {
        account_id: account.to_string(),
        resume_session_id: resume.to_string(),
        path: path.to_string(),
        project_id: project.to_string(),
        kind: kind.to_string(),
        separate_worktree: false,
        authorization: Some(auth),
        accept_identity_change: accept,
        launch_options,
        confirmed_launch_options,
        settings: settings
            .into_iter()
            .map(|(id, value)| agora_protocol::v1::LaunchSetting { id, value })
            .collect(),
    })
}

/// Keeps the panel's terminal on the selected agent: stops watching the old one and opens the new one when it has a terminal.
pub(super) fn follow(
    session: &mut Session,
    snapshot: &Snapshot,
    selected: &str,
    preview: &mut Option<Preview>,
    tried: &mut Option<(String, Instant)>,
) {
    let wanted = snapshot.terminals.iter().any(|t| t.agent_id == selected);
    // t-10876: while the agent's machine is away nothing is asked of it; a screen already shown stays until it is back, and is
    // watched again then.
    let away = agora_tui::split::machine_away(snapshot, selected).is_some();
    if wanted
        && preview
            .as_ref()
            .is_some_and(|p| p.agent == selected && (p.is_open() || away))
    {
        return;
    }
    if let Some(p) = preview.take() {
        p.close(session);
    }
    // A terminal that could not be opened (its machine not back yet after a reconnect) is tried again every 2 s, not on every
    // turn of the loop.
    if wanted
        && !away
        && !tried
            .as_ref()
            .is_some_and(|(a, at)| a == selected && at.elapsed() < RETRY_OPEN)
    {
        let in_band = agora_tui::client::repaints_in_band(session, snapshot, selected);
        *preview = Preview::open(session, selected, in_band).ok();
        *tried = preview
            .is_none()
            .then(|| (selected.to_string(), Instant::now()));
    }
}

/// Says `text` in the console's footer (a box when it is long) and draws the console at once: the link to the hub is lost or
/// being made, and the console is not running its loop to draw it. Before, these lines went to stderr, over the screen.
pub(super) fn show_notice(say: &Say, c: &mut Console, text: String) {
    c.notice = text;
    let t = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let rows = c
        .snapshot
        .as_ref()
        .map(|s| app_rows_with_signs(s, now_ms(), &t, &c.signs, c.app.viewer))
        .unwrap_or_default();
    draw_console(say, c, &rows, None, None, None, window_area(), None, None);
}

/// How long a notice stays in the footer before the summary comes back.
pub(super) const NOTICE_FOR: Duration = Duration::from_secs(10);

/// How long a terminal or a conversation that could not be opened waits before it is tried again.
pub(super) const RETRY_OPEN: Duration = Duration::from_secs(2);
