//! Launch options chosen when an agent starts (ADR-0059): which a start may name, what they add to the command, and whether the
//! node's owner allows the ones that make an agent act without asking. Plain data and pure functions; the supervisor applies them.

use agora_adapters::manifest::{valid_option_id, Manifest, MAX_LAUNCH_OPTIONS};

/// The node's `skip_permissions` policy line (`<data>/policy`), set by the machine's owner and never over the hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkipPermissions {
    /// No agent may start with an option that skips permissions.
    Forbid,
    /// The default the maintainer chose (ADR-0059): allowed, with the confirmation, the signature, the audit and the badge.
    #[default]
    Allow,
    /// Allowed only while the agent's confinement (ADR-0047/0050) is active.
    ConfinedOnly,
}

impl SkipPermissions {
    /// A value that is not one of the three counts as `forbid`: a typo must never widen what the node allows.
    pub fn parse(v: &str) -> Self {
        match v.trim() {
            "allow" => Self::Allow,
            "confined_only" => Self::ConfinedOnly,
            _ => Self::Forbid,
        }
    }

    /// Why this policy refuses something that makes an agent act without asking (`forbid`, `confined_only`), or `None` when it allows
    /// it. `confined` says whether the agent's confinement is active.
    pub fn refusal(self, confined: bool) -> Option<&'static str> {
        match self {
            Self::Allow => None,
            Self::Forbid => Some("forbid"),
            Self::ConfinedOnly if confined => None,
            Self::ConfinedOnly => Some("confined_only"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Forbid => "forbid",
            Self::Allow => "allow",
            Self::ConfinedOnly => "confined_only",
        }
    }
}

/// What a start chose, resolved against the kind's manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchChoice {
    /// The chosen ids, in the manifest's order.
    pub ids: Vec<String>,
    /// Their arguments, in the same order.
    pub args: Vec<String>,
    /// One of them makes the agent act without asking.
    pub skips_permissions: bool,
    /// ADR-0066/ADR-0123: the settings applied, `(id, value)` in the manifest's order (their arguments are in `args`).
    pub settings: Vec<(String, String)>,
    /// t-577 (ADR-0047): how the run is confined (`AgentStarted.confinement`), empty when not known.
    pub confinement: String,
    /// t-577: the level a new launch would get, when it differs (`AgentStarted.confinement_on_restart`), empty otherwise.
    pub confinement_on_restart: String,
    /// ADR-0202 decision 3: whether the run goes on when the node restarts (`AgentStarted.kept`); `None` when not known.
    pub kept: Option<bool>,
    /// ADR-0134 decision 4 (M3.10): the account the run started with (`AgentStarted.account_id`), empty for none or not known.
    pub account: String,
    /// ADR-0170: the start grant a granted start was let through by (`AgentStarted.start_grant_id`), empty for every other start.
    pub start_grant: String,
    /// t-5916: the asking agent's run when an agent on this node started it (`AgentStarted.parent_run_id`), empty for every other
    /// start.
    pub parent_run: Vec<u8>,
    /// Why a cold resume omitted the recorded permission-skipping choice.
    pub resume_permission_reason: Option<&'static str>,
    /// The local policy read for this cold resume, also used to check a structured agent's mode reports.
    pub resume_skip_policy: Option<SkipPermissions>,
}

/// ADR-0202 decision 3: `kept` as an event says it.
pub fn kept_word(kept: Option<bool>) -> i32 {
    use agora_protocol::v1::KeptThroughRestart as Kept;
    match kept {
        None => Kept::Unspecified as i32,
        Some(true) => Kept::Yes as i32,
        Some(false) => Kept::No as i32,
    }
}

/// t-577: the two confinement words an announcement carries: the level the run was launched with (`launched`, `None` when not known)
/// and, only when that is known and a launch now would get another level (`next`), that other level.
pub fn confinement_words(launched: Option<&str>, next: &str) -> (String, String) {
    match launched {
        Some(l) if l != next => (l.to_string(), next.to_string()),
        Some(l) => (l.to_string(), String::new()),
        None => (String::new(), String::new()),
    }
}

/// What a start asked for: the chosen ids, and the ids whose "act without asking" confirmation the window showed and the user
/// accepted. Both are signed (`directory-action-v3`); the confirmation is never read out of an id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requested {
    pub ids: Vec<String>,
    pub confirmed: Vec<String>,
    /// ADR-0066: `(setting id, value)` pairs, at most one per id.
    pub settings: Vec<(String, String)>,
}

impl Requested {
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.confirmed.is_empty() && self.settings.is_empty()
    }
}

/// Why a choice was refused before anything started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `agent.option_invalid`: too many ids, one that is not `[a-z0-9-]{1,32}` (a `!` or `,` in it included), a repeated one, one the
    /// kind does not declare, or a confirmation for an id that was not chosen. `option` is the first such id (empty for too many).
    Invalid { option: String },
    /// `agent.option_forbidden`: the first refused id and the policy that refused it (`forbid`, `confined_only`).
    Forbidden {
        option: String,
        policy: &'static str,
    },
    /// `agent.option_unconfirmed`: this node's manifest says the option skips permissions, and the start did not name it among the
    /// confirmed ids (the window did not show the confirmation for it, for example because a hub relabelled it as harmless).
    Unconfirmed { option: String },
    /// ADR-0066 `agent.setting_unknown`: a setting the kind does not declare, or one named twice, or too many.
    SettingUnknown { setting: String },
    /// ADR-0066 `agent.setting_invalid`: a value the setting does not take.
    SettingInvalid { setting: String },
}

/// Resolves a start's ids against `manifest` and checks them against the node's policy. Which options skip permissions is this node's
/// manifest's word, never the window's. `confined` says whether this agent's confinement would be active (only `confined_only` asks).
pub fn choose(
    manifest: &Manifest,
    req: &Requested,
    policy: SkipPermissions,
    confined: bool,
) -> Result<LaunchChoice, Refusal> {
    let invalid = |option: &str| Refusal::Invalid {
        option: option.to_string(),
    };
    if req.ids.len() > MAX_LAUNCH_OPTIONS || req.confirmed.len() > MAX_LAUNCH_OPTIONS {
        return Err(invalid(""));
    }
    for (i, id) in req.ids.iter().enumerate() {
        if !valid_option_id(id) || req.ids[..i].contains(id) || manifest.launch_option(id).is_none()
        {
            return Err(invalid(id));
        }
    }
    for (i, id) in req.confirmed.iter().enumerate() {
        if !req.ids.contains(id) || req.confirmed[..i].contains(id) {
            return Err(invalid(id));
        }
    }
    let mut choice = LaunchChoice::default();
    for o in manifest
        .launch
        .option
        .iter()
        .filter(|o| req.ids.contains(&o.id))
    {
        if o.skips_permissions {
            if !req.confirmed.contains(&o.id) {
                return Err(Refusal::Unconfirmed {
                    option: o.id.clone(),
                });
            }
            if let Some(policy) = policy.refusal(confined) {
                return Err(Refusal::Forbidden {
                    option: o.id.clone(),
                    policy,
                });
            }
            choice.skips_permissions = true;
        }
        choice.ids.push(o.id.clone());
        choice.args.extend(o.args.iter().cloned());
    }
    // ADR-0066: each chosen setting's arguments, in the manifest's order, after the options. The value is checked here, on the node,
    // against this node's manifest, and only ever becomes part of one argument.
    if req.settings.len() > agora_adapters::manifest::MAX_LAUNCH_SETTINGS {
        return Err(Refusal::SettingUnknown {
            setting: String::new(),
        });
    }
    for (i, (id, _)) in req.settings.iter().enumerate() {
        if manifest.launch_setting(id).is_none() || req.settings[..i].iter().any(|(o, _)| o == id) {
            return Err(Refusal::SettingUnknown {
                setting: id.clone(),
            });
        }
    }
    for st in &manifest.launch.setting {
        if let Some((_, value)) = req.settings.iter().find(|(id, _)| *id == st.id) {
            let args = st.args_for(value).ok_or_else(|| Refusal::SettingInvalid {
                setting: st.id.clone(),
            })?;
            choice.args.extend(args);
            choice.settings.push((st.id.clone(), value.clone()));
        }
    }
    Ok(choice)
}

/// t-11427 (ADR-0060 Amendment B): the arguments that turn off each permission-skipping option of `manifest` that `restored` does
/// not hold (its `off_args`). A tool that keeps auto-approve in its own session would otherwise carry it across a resume nobody
/// re-confirmed; a resume that did restore the option (a fresh, policy-allowed confirmation) adds nothing.
pub(crate) fn permissions_off_args(manifest: &Manifest, restored: &LaunchChoice) -> Vec<String> {
    manifest
        .launch
        .option
        .iter()
        .filter(|o| o.skips_permissions && !restored.ids.contains(&o.id))
        .flat_map(|o| o.off_args.iter().cloned())
        .collect()
}

/// t-12586: the arguments that turn off each permission-skipping option of `manifest` that a launch with the option arguments `given`
/// does not have. Judged on the arguments, which every launch of a run keeps (its start, its restarts, a resume); an `off_args` that
/// is among them already is not added again.
pub(crate) fn unchosen_off_args(manifest: &Manifest, given: &[String]) -> Vec<String> {
    let holds =
        |args: &[String]| !args.is_empty() && given.windows(args.len()).any(|part| part == args);
    manifest
        .launch
        .option
        .iter()
        .filter(|o| o.skips_permissions && !holds(&o.args) && !holds(&o.off_args))
        .flat_map(|o| o.off_args.iter().cloned())
        .collect()
}

/// ADR-0179: only the non-permission settings named here are eligible. Resolve values afresh, never replay saved argv.
/// A setting removed by a manifest update must not discard the others, except that a model is a name its provider gives: when the
/// saved provider cannot be given back, the model is not given alone to another one (t-13273).
pub(crate) fn resume_settings(manifest: &Manifest, saved: &[(String, String)]) -> LaunchChoice {
    let given = |setting: &agora_adapters::manifest::LaunchSetting| {
        let mut matches = saved.iter().filter(|(id, _)| id == &setting.id);
        let pair = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some((pair.clone(), setting.args_for(&pair.1)?))
    };
    let provider_lost = saved.iter().any(|(id, _)| id == "provider")
        && !manifest
            .launch
            .setting
            .iter()
            .any(|s| s.id == "provider" && given(s).is_some());
    let mut choice = LaunchChoice::default();
    for setting in &manifest.launch.setting {
        if !matches!(setting.id.as_str(), "provider" | "model" | "effort")
            || (setting.id == "model" && provider_lost)
        {
            continue;
        }
        if let Some((pair, args)) = given(setting) {
            choice.settings.push(pair);
            choice.args.extend(args);
        }
    }
    choice
}

pub(crate) fn permission_resume_reason(value: &str) -> Option<&'static str> {
    match value {
        "policy_forbids" => Some("policy_forbids"),
        "restore_disabled" => Some("restore_disabled"),
        "option_unavailable" => Some("option_unavailable"),
        _ => None,
    }
}

/// ADR-0060 Amendment B. The ledger records one skip bit for the entire option list.
/// Only a single saved ID with that bit can prove which option the owner confirmed.
pub(crate) fn resume_options(
    manifest: &Manifest,
    saved: &[String],
    skipped: bool,
    policy: SkipPermissions,
    confined: bool,
    enabled: bool,
) -> LaunchChoice {
    let may_skip = skipped && saved.len() == 1 && policy.refusal(confined).is_none();
    let mut request = Requested::default();
    if enabled {
        for option in &manifest.launch.option {
            if saved.contains(&option.id) && (!option.skips_permissions || may_skip) {
                request.ids.push(option.id.clone());
                if option.skips_permissions {
                    request.confirmed.push(option.id.clone());
                }
            }
        }
    }
    let mut choice = choose(manifest, &request, policy, confined).unwrap_or_default();
    if skipped && !choice.skips_permissions {
        choice.resume_permission_reason = Some(if !enabled {
            "restore_disabled"
        } else if policy.refusal(confined).is_some() {
            "policy_forbids"
        } else {
            "option_unavailable"
        });
    }
    choice.resume_skip_policy = Some(policy);
    choice
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    /// t-577: the words an announcement carries: the launched level, and the restart's only when it is known and different.
    #[test]
    fn confinement_words_name_a_restarts_level_only_when_it_differs() {
        let w = confinement_words;
        assert_eq!(
            w(Some("off"), "worktree"),
            ("off".into(), "worktree".into())
        );
        assert_eq!(
            w(Some("worktree"), "worktree"),
            ("worktree".into(), String::new())
        );
        assert_eq!(w(None, "worktree"), (String::new(), String::new()));
    }

    fn manifest() -> Manifest {
        Manifest::parse(concat!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = [\"k\"]\n",
            "[[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--yes\", \"--really\"]\n",
            "skips_permissions = true\n",
            "[[launch.option]]\nid = \"resume-last\"\nlabel = \"option-resume-last\"\nargs = [\"--continue\"]\n",
        ))
        .unwrap()
    }

    /// t-11427: `off_args` of a permission-skipping option the resume did not restore; nothing for one it restored.
    #[test]
    fn a_resume_says_off_for_a_skip_option_it_did_not_restore() {
        let m = Manifest::parse(concat!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 45\n[process]\nlaunch = [\"k\"]\n",
            "[[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--yolo\"]\n",
            "skips_permissions = true\noff_args = [\"--no-yolo\"]\n",
            "[[launch.option]]\nid = \"resume-last\"\nlabel = \"option-resume-last\"\nargs = [\"--continue\"]\n",
        ))
        .unwrap();
        assert_eq!(
            permissions_off_args(&m, &LaunchChoice::default()),
            ["--no-yolo"]
        );
        let kept = LaunchChoice {
            ids: ids(&["skip-permissions"]),
            ..LaunchChoice::default()
        };
        assert!(permissions_off_args(&m, &kept).is_empty());
        // t-12586: a launch says it once, whether its options hold it already or not, and never beside the option itself.
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(unchosen_off_args(&m, &[]), ["--no-yolo"]);
        assert_eq!(
            unchosen_off_args(&m, &words(&["--model", "x"])),
            ["--no-yolo"]
        );
        assert!(unchosen_off_args(&m, &words(&["--model", "x", "--no-yolo"])).is_empty());
        assert!(unchosen_off_args(&m, &m.launch.option[0].args).is_empty());
        assert!(unchosen_off_args(&manifest(), &[]).is_empty());
        // A manifest without `off_args` adds nothing.
        assert!(permissions_off_args(&manifest(), &LaunchChoice::default()).is_empty());
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_legacy_skip_bit_does_not_authorize_an_ambiguous_choice() {
        let mut manifest = manifest();
        let saved = ids(&["skip-permissions", "resume-last"]);
        manifest
            .launch
            .option
            .iter_mut()
            .find(|option| option.id == "resume-last")
            .unwrap()
            .skips_permissions = true;

        let choice = resume_options(&manifest, &saved, true, SkipPermissions::Allow, false, true);
        assert!(choice.args.is_empty());
        assert!(!choice.skips_permissions);
        assert_eq!(choice.resume_permission_reason, Some("option_unavailable"));

        // The manifest may have changed classifications since the recorded start. The old bit
        // cannot prove that the one option now marked as skipping is the one the owner confirmed.
        manifest
            .launch
            .option
            .retain(|option| option.id == "resume-last");
        let choice = resume_options(&manifest, &saved, true, SkipPermissions::Allow, false, true);
        assert!(choice.args.is_empty());
        assert!(!choice.skips_permissions);
        assert_eq!(choice.resume_permission_reason, Some("option_unavailable"));
    }

    #[test]
    fn bundled_manifests_save_one_skip_id_alongside_model_and_effort() {
        for (contents, skip_flag) in [
            (
                include_str!("../../../manifests/agents/claude-code.toml"),
                "--dangerously-skip-permissions",
            ),
            (
                include_str!("../../../manifests/agents/codex.toml"),
                "--dangerously-bypass-approvals-and-sandbox",
            ),
            (
                include_str!("../../../manifests/agents/antigravity.toml"),
                "--dangerously-skip-permissions",
            ),
        ] {
            let manifest = Manifest::parse(contents).unwrap();
            let start = choose(
                &manifest,
                &Requested {
                    ids: ids(&["skip-permissions"]),
                    confirmed: ids(&["skip-permissions"]),
                    settings: vec![
                        ("model".into(), "test-model".into()),
                        ("effort".into(), "high".into()),
                    ],
                },
                SkipPermissions::Allow,
                false,
            )
            .unwrap();
            assert_eq!(start.ids, ["skip-permissions"], "{}", manifest.kind);
            assert_eq!(start.settings.len(), 2, "{}", manifest.kind);
            let restored = resume_options(
                &manifest,
                &start.ids,
                start.skips_permissions,
                SkipPermissions::Allow,
                false,
                true,
            );
            assert!(restored.skips_permissions, "{}", manifest.kind);
            assert_eq!(restored.args, [skip_flag], "{}", manifest.kind);
        }
    }

    fn req(chosen: &[&str], confirmed: &[&str]) -> Requested {
        Requested {
            ids: ids(chosen),
            confirmed: ids(confirmed),
            settings: Vec::new(),
        }
    }

    const SKIP: &[&str] = &["skip-permissions"];

    fn with_settings() -> Manifest {
        Manifest::parse(concat!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 3\n[process]\nlaunch = [\"k\"]\n",
            "[[launch.option]]\nid = \"resume-last\"\nlabel = \"option-resume-last\"\nargs = [\"--continue\"]\n",
            "[[launch.setting]]\nid = \"model\"\nlabel = \"setting-model\"\nargs = [\"--model\", \"{value}\"]\n",
            "[[launch.setting]]\nid = \"effort\"\nlabel = \"setting-effort\"\nargs = [\"--effort\", \"{value}\"]\n",
            "values = [\"low\", \"high\"]\n",
        ))
        .unwrap()
    }

    fn settings(v: &[(&str, &str)]) -> Requested {
        Requested {
            ids: ids(&["resume-last"]),
            confirmed: Vec::new(),
            settings: v
                .iter()
                .map(|(i, x)| ((*i).to_string(), (*x).to_string()))
                .collect(),
        }
    }

    #[test]
    fn a_resume_rechecks_values_and_never_takes_an_option_from_the_ledger() {
        let saved = settings(&[
            ("effort", "high"),
            ("skip-permissions", "true"),
            ("model", "m"),
        ]);
        let choice = resume_settings(&with_settings(), &saved.settings);
        assert_eq!(choice.args, ["--model", "m", "--effort", "high"]);
        assert!(!choice.skips_permissions && choice.ids.is_empty());
        let bad = settings(&[("effort", "obsolete"), ("model", "m")]);
        assert_eq!(
            resume_settings(&with_settings(), &bad.settings).args,
            ["--model", "m"]
        );
        let duplicate = settings(&[("model", "a"), ("model", "b")]);
        assert!(resume_settings(&with_settings(), &duplicate.settings)
            .args
            .is_empty());
    }

    #[test]
    fn settings_add_their_arguments_after_the_options_in_the_manifests_order() {
        // ADR-0066: whatever order the start names them in.
        let c = choose(
            &with_settings(),
            &settings(&[("effort", "high"), ("model", "gpt-6.1-sol")]),
            SkipPermissions::Allow,
            false,
        )
        .unwrap();
        assert_eq!(c.ids, ["resume-last"]);
        assert_eq!(
            c.args,
            ["--continue", "--model", "gpt-6.1-sol", "--effort", "high"]
        );
        // ADR-0123: and are kept as chosen, in the same order, for `AgentStarted.launch_settings`.
        assert_eq!(
            c.settings,
            [
                ("model".to_string(), "gpt-6.1-sol".to_string()),
                ("effort".to_string(), "high".to_string())
            ]
        );
    }

    #[test]
    fn an_unknown_repeated_or_bad_setting_starts_nothing() {
        let refused = |v: &[(&str, &str)]| {
            choose(
                &with_settings(),
                &settings(v),
                SkipPermissions::Allow,
                false,
            )
            .unwrap_err()
        };
        let unknown = |s: &str| Refusal::SettingUnknown { setting: s.into() };
        let invalid = |s: &str| Refusal::SettingInvalid { setting: s.into() };
        assert_eq!(refused(&[("mode", "plan")]), unknown("mode"));
        assert_eq!(refused(&[("model", "a"), ("model", "b")]), unknown("model"));
        assert_eq!(refused(&[("effort", "max")]), invalid("effort"));
        // A value that would be a flag, or two arguments, is never put on the command line.
        assert_eq!(
            refused(&[("model", "--dangerously-skip-permissions")]),
            invalid("model")
        );
        assert_eq!(refused(&[("model", "x --yolo")]), invalid("model"));
        let many: Vec<(&str, &str)> =
            vec![("model", "a"); agora_adapters::manifest::MAX_LAUNCH_SETTINGS + 1];
        assert_eq!(refused(&many), unknown(""));
    }

    #[test]
    fn the_policy_reads_three_values_and_anything_else_forbids() {
        assert_eq!(SkipPermissions::default(), SkipPermissions::Allow);
        assert_eq!(SkipPermissions::parse(" allow "), SkipPermissions::Allow);
        assert_eq!(
            SkipPermissions::parse("confined_only"),
            SkipPermissions::ConfinedOnly
        );
        for v in ["forbid", "", "yes", "Allow", "true"] {
            assert_eq!(SkipPermissions::parse(v), SkipPermissions::Forbid, "{v}");
        }
    }

    #[test]
    fn an_option_that_skips_permissions_needs_its_signed_confirmation() {
        // A hub that relabelled it as harmless: the window asked nothing, so nothing is confirmed.
        assert_eq!(
            choose(&manifest(), &req(SKIP, &[]), SkipPermissions::Allow, true),
            Err(Refusal::Unconfirmed {
                option: "skip-permissions".into()
            })
        );
        // A hub that advertised `skip-permissions!`: that is not an id, and a `!` never confirms anything.
        assert_eq!(
            choose(
                &manifest(),
                &req(&["skip-permissions!"], &[]),
                SkipPermissions::Allow,
                true
            ),
            Err(Refusal::Invalid {
                option: "skip-permissions!".into()
            })
        );
        // A confirmation for an id that was not chosen, or repeated, is a bad request; one on a harmless option is harmless.
        assert!(matches!(
            choose(
                &manifest(),
                &req(&["resume-last"], SKIP),
                SkipPermissions::Allow,
                true
            ),
            Err(Refusal::Invalid { .. })
        ));
        assert!(matches!(
            choose(
                &manifest(),
                &req(SKIP, &["skip-permissions", "skip-permissions"]),
                SkipPermissions::Allow,
                true
            ),
            Err(Refusal::Invalid { .. })
        ));
        let c = choose(
            &manifest(),
            &req(&["resume-last"], &["resume-last"]),
            SkipPermissions::Forbid,
            false,
        )
        .unwrap();
        assert_eq!(c.ids, ids(&["resume-last"]));
    }

    #[test]
    fn options_add_their_arguments_in_the_manifests_order() {
        let c = choose(
            &manifest(),
            &req(&["resume-last", "skip-permissions"], SKIP),
            SkipPermissions::Allow,
            false,
        )
        .unwrap();
        assert_eq!(c.ids, ids(&["skip-permissions", "resume-last"]));
        assert_eq!(c.args, ids(&["--yes", "--really", "--continue"]));
        assert!(c.skips_permissions);
        let none = choose(
            &manifest(),
            &Requested::default(),
            SkipPermissions::Forbid,
            false,
        )
        .unwrap();
        assert_eq!(none, LaunchChoice::default());
    }

    #[test]
    fn forbid_allow_and_confined_only_decide_only_options_that_skip_permissions() {
        let skip = req(SKIP, SKIP);
        let forbidden = |policy| Refusal::Forbidden {
            option: "skip-permissions".into(),
            policy,
        };
        assert_eq!(
            choose(&manifest(), &skip, SkipPermissions::Forbid, true),
            Err(forbidden("forbid"))
        );
        assert_eq!(
            choose(&manifest(), &skip, SkipPermissions::ConfinedOnly, false),
            Err(forbidden("confined_only"))
        );
        assert!(choose(&manifest(), &skip, SkipPermissions::ConfinedOnly, true).is_ok());
        assert!(choose(&manifest(), &skip, SkipPermissions::Allow, false).is_ok());
        let harmless = choose(
            &manifest(),
            &req(&["resume-last"], &[]),
            SkipPermissions::Forbid,
            false,
        )
        .unwrap();
        assert!(!harmless.skips_permissions);
    }

    #[test]
    fn unknown_repeated_malformed_or_too_many_ids_are_invalid() {
        for bad in [
            ids(&["other"]),
            ids(&["resume-last", "resume-last"]),
            ids(&["Skip-Permissions"]),
            ids(&["a,b"]),
            ids(&["skip-permissions!"]),
            vec!["resume-last".to_string(); MAX_LAUNCH_OPTIONS + 1],
        ] {
            let r = Requested {
                ids: bad.clone(),
                confirmed: Vec::new(),
                settings: Vec::new(),
            };
            assert!(
                matches!(
                    choose(&manifest(), &r, SkipPermissions::Allow, true),
                    Err(Refusal::Invalid { .. })
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn resume_reports_the_first_applicable_reason_and_the_current_policy() {
        use SkipPermissions::{Allow, ConfinedOnly, Forbid};
        let m = manifest();
        let saved = ids(&["skip-permissions"]);
        for (policy, enabled, reason) in [
            (Forbid, false, "restore_disabled"),
            (Allow, false, "restore_disabled"),
            (Forbid, true, "policy_forbids"),
            (ConfinedOnly, true, "policy_forbids"),
        ] {
            assert_eq!(
                resume_options(&m, &saved, true, policy, false, enabled),
                LaunchChoice {
                    resume_skip_policy: Some(policy),
                    resume_permission_reason: Some(reason),
                    ..Default::default()
                }
            );
        }
        assert_eq!(
            resume_options(&m, &saved, false, Allow, false, true),
            LaunchChoice {
                resume_skip_policy: Some(Allow),
                ..Default::default()
            }
        );
        assert_eq!(
            resume_options(&m, &saved, true, ConfinedOnly, true, true),
            LaunchChoice {
                ids: saved.clone(),
                args: ids(&["--yes", "--really"]),
                skips_permissions: true,
                resume_skip_policy: Some(ConfinedOnly),
                ..Default::default()
            }
        );
    }

    #[test]
    fn ambiguous_saved_choices_keep_only_the_ordinary_option() {
        let m = manifest();
        let policy = SkipPermissions::Allow;
        let omitted = LaunchChoice {
            resume_skip_policy: Some(policy),
            resume_permission_reason: Some("option_unavailable"),
            ..Default::default()
        };
        for saved in [
            vec![],
            ids(&["removed"]),
            ids(&["skip-permissions", "skip-permissions"]),
        ] {
            assert_eq!(
                resume_options(&m, &saved, true, policy, false, true),
                omitted
            );
        }
        let mixed = ids(&["skip-permissions", "resume-last"]);
        assert_eq!(
            resume_options(&m, &mixed, true, policy, false, true),
            LaunchChoice {
                ids: ids(&["resume-last"]),
                args: ids(&["--continue"]),
                ..omitted
            }
        );
    }

    #[test]
    fn resumed_settings_keep_the_pairs_for_the_next_restart() {
        let m = with_settings();
        let saved = settings(&[("effort", "high"), ("model", "m"), ("removed", "v")]);
        let first = resume_settings(&m, &saved.settings);
        assert_eq!(
            first.settings,
            settings(&[("model", "m"), ("effort", "high")]).settings
        );
        assert_eq!(resume_settings(&m, &first.settings), first);
    }

    /// t-13273: a WrongStack started with a provider that is not its default came back asking for one.
    #[test]
    fn a_resume_gives_back_the_provider_and_never_its_model_alone() {
        let m = Manifest::parse(include_str!("../../../manifests/agents/wrongstack.toml")).unwrap();
        let saved = settings(&[("effort", "high"), ("model", "m"), ("provider", "vllm")]);
        let first = resume_settings(&m, &saved.settings);
        assert_eq!(
            first.args,
            ["--provider", "vllm", "--model", "m", "--effort", "high"]
        );
        assert_eq!(resume_settings(&m, &first.settings), first);
        // The provider can no longer be given: refused value, named twice, or gone from the manifest.
        for lost in [
            settings(&[("provider", "--x"), ("model", "m"), ("effort", "high")]),
            settings(&[
                ("provider", "a"),
                ("provider", "b"),
                ("model", "m"),
                ("effort", "high"),
            ]),
        ] {
            let choice = resume_settings(&m, &lost.settings);
            assert_eq!(choice.args, ["--effort", "high"]);
        }
        let choice = resume_settings(&with_settings(), &saved.settings);
        assert_eq!(choice.args, ["--effort", "high"]);
        // A run whose record has no provider (not chosen, or lost by an earlier resume): nothing is guessed.
        let without = settings(&[("model", "m")]);
        assert_eq!(
            resume_settings(&m, &without.settings).args,
            ["--model", "m"]
        );
    }
}
