//! `agora node account add|list|remove|use|status|login|trust` (ADR-0134, the node-local step): agent accounts the owner makes on this
//! machine, each with a configuration folder of its own, and the one each agent kind launches with. The command talks to files in the
//! node's private folder and runs the kind's own `status` and `login` programs here, on this machine; nothing goes to the hub. The
//! output names accounts by id, kind and label only, never a folder path; the node's own record of each action is
//! `<data>/accounts/audit.log` ([`AccountStore::audit`]).

use std::path::PathBuf;
use std::process::ExitCode;

use agora_adapters::manifest::Accounts;
use agora_i18n::key;
use agora_node::accounts::{AccountError, AccountStore, Status};

use crate::{home, Opts, Say};

/// How long a kind's `status` program may run (the same limit the node's checks for a window have).
const STATUS_LIMIT: std::time::Duration = agora_node::accounts::STATUS_LIMIT;

fn data_dir(o: &Opts) -> PathBuf {
    o.data.clone().unwrap_or_else(|| home().join("data"))
}

fn manifests_dir(o: &Opts) -> PathBuf {
    o.manifests
        .clone()
        .unwrap_or_else(|| home().join("manifests"))
}

/// The `[accounts]` section of `kind`'s manifest as this node loads it (built in, then the manifests folder).
fn accounts_of(o: &Opts, kind: &str) -> Option<Accounts> {
    let (loaded, _) = agora_node::manifests::load(&manifests_dir(o));
    loaded
        .into_iter()
        .find(|l| l.manifest.kind == kind)
        .and_then(|l| l.manifest.accounts)
}

fn failed(say: &Say, e: &AccountError) -> ExitCode {
    let id = match e {
        AccountError::Invalid => key!("cli-account-invalid"),
        AccountError::NotFound => key!("cli-account-not-found"),
        AccountError::TooMany => key!("cli-account-too-many"),
        AccountError::InUse => key!("cli-account-in-use"),
        AccountError::Held => key!("cli-account-held"),
        AccountError::Left => key!("cli-account-left"),
        AccountError::Io(_) => key!("cli-account-failed"),
    };
    say.err(id, &[]);
    ExitCode::from(1)
}

/// The account `id` and its folder, with the kind's isolation variable, or a refusal said in words.
fn usable(
    say: &Say,
    o: &Opts,
    store: &AccountStore,
    id: &str,
) -> Result<(agora_node::accounts::Account, Accounts, String, PathBuf), ExitCode> {
    let account = match store.list() {
        Ok(all) => all.into_iter().find(|a| a.id == id),
        Err(e) => return Err(failed(say, &e)),
    };
    let Some(account) = account else {
        return Err(failed(say, &AccountError::NotFound));
    };
    let Some(spec) = accounts_of(o, &account.kind) else {
        say.err(
            key!("cli-account-no-isolation"),
            &[("kind", account.kind.clone().into())],
        );
        return Err(ExitCode::from(1));
    };
    let Some(env) = spec.config_dir_env.clone() else {
        say.err(
            key!("cli-account-no-isolation"),
            &[("kind", account.kind.clone().into())],
        );
        return Err(ExitCode::from(1));
    };
    let Some(root) = store.ready_root(&account.id) else {
        say.err(
            key!("cli-account-missing"),
            &[("id", account.id.clone().into())],
        );
        return Err(ExitCode::from(1));
    };
    Ok((account, spec, env, root))
}

fn remove(say: &Say, store: &AccountStore, id: &str) -> ExitCode {
    match store.remove(id) {
        Ok(a) => {
            say.out(key!("cli-account-removed"), &[("id", a.id.into())]);
            ExitCode::SUCCESS
        }
        Err(e) => failed(say, &e),
    }
}

/// Refuses while the node runs or keeps (interrupted, so still to be resumed) an agent that started with account `id` of `kind`, and
/// when the node cannot be asked (its agents may be running with their holder). The account each run started with is in the node's
/// session ledger (t-574); an agent of the kind whose account the ledger does not know (one an older node started, or one not written
/// yet) may use any of the kind's accounts, so it refuses too.
fn refuse_while_running(say: &Say, o: &Opts, kind: &str, id: &str) -> Result<(), ExitCode> {
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};
    let path = crate::socket_path(o);
    let mut c = match agora_node::control::Client::connect_within(&path, crate::NODE_ANSWER_WAIT) {
        Ok(c) => c,
        // F518977: one that runs and does not answer is not to be started.
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut || crate::node_runs_beside(&path) => {
            crate::say_unreachable(say, &path, &e);
            return Err(ExitCode::from(1));
        }
        Err(_) => {
            say.err(key!("cli-account-remove-needs-node"), &[]);
            return Err(ExitCode::from(1));
        }
    };
    let list = match crate::call(say, &mut c, Cmd::AgentList(v1::AgentList::default()))? {
        v1::CommandOk {
            result: Some(Ok_::AgentList(list)),
        } => list,
        _ => return Err(ExitCode::from(1)),
    };
    let ledger = agora_node::ledger::read_entries(&data_dir(o)).unwrap_or_default();
    let started_with = |agent: &str| {
        ledger
            .iter()
            .find(|e| e.agent_id == agent)
            .and_then(|e| e.account.clone())
    };
    let of_kind = list
        .agents
        .iter()
        .filter(|a| a.kind == kind && a.running)
        .map(|a| a.agent_id.as_str())
        .chain(
            list.interrupted
                .iter()
                .filter(|i| i.kind == kind)
                .map(|i| i.agent_id.as_str()),
        );
    for agent in of_kind {
        match started_with(agent) {
            Some(account) if account == id => {
                say.err(
                    key!("cli-account-agent-uses"),
                    &[("agent", agent.into()), ("kind", kind.into())],
                );
                return Err(ExitCode::from(1));
            }
            Some(_) => {}
            None => {
                say.err(key!("cli-account-kind-running"), &[("kind", kind.into())]);
                return Err(ExitCode::from(1));
            }
        }
    }
    Ok(())
}

pub fn account(say: &Say, o: &Opts) -> ExitCode {
    let store = AccountStore::in_data(&data_dir(o));
    let args: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["list"] => {
            let all = match store.list() {
                Ok(a) => a,
                Err(e) => return failed(say, &e),
            };
            if all.is_empty() {
                say.out(key!("cli-account-none"), &[]);
            }
            for a in all {
                let chosen = matches!(store.chosen(&a.kind), Ok(Some(c)) if c.id == a.id);
                say.out(
                    key!("cli-account-line"),
                    &[
                        ("id", a.id.into()),
                        ("kind", a.kind.into()),
                        ("label", a.label.into()),
                        ("chosen", if chosen { "yes" } else { "no" }.into()),
                    ],
                );
            }
            ExitCode::SUCCESS
        }
        ["add", kind, label @ ..] if !label.is_empty() => {
            // Refused for a kind that cannot keep an account apart: it could never be used.
            if accounts_of(o, kind)
                .and_then(|a| a.config_dir_env)
                .is_none()
            {
                say.err(
                    key!("cli-account-no-isolation"),
                    &[("kind", (*kind).into())],
                );
                return ExitCode::from(1);
            }
            match store.add(kind, &label.join(" ")) {
                Ok(a) => {
                    say.out(
                        key!("cli-account-added"),
                        &[("id", a.id.into()), ("kind", a.kind.into())],
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => failed(say, &e),
            }
        }
        ["use", kind, which] => {
            let id = (*which != "default").then_some(*which);
            match store.choose(kind, id) {
                Ok(()) => {
                    match id {
                        Some(id) => say.out(
                            key!("cli-account-chosen"),
                            &[("id", id.into()), ("kind", (*kind).into())],
                        ),
                        None => say.out(key!("cli-account-default"), &[("kind", (*kind).into())]),
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => failed(say, &e),
            }
        }
        ["remove", id] => {
            // ADR-0134 decision 5: not while a run may use it: an agent that started with it, running or interrupted (t-574: the
            // node's session ledger records the account each run started with).
            let kind = match store.list() {
                Ok(all) => all.into_iter().find(|a| a.id == *id).map(|a| a.kind),
                Err(e) => return failed(say, &e),
            };
            let Some(kind) = kind else {
                return failed(say, &AccountError::NotFound);
            };
            if let Err(code) = refuse_while_running(say, o, &kind, id) {
                return code;
            }
            remove(say, &store, id)
        }
        ["status", id] => {
            let (account, spec, env, root) = match usable(say, o, &store, id) {
                Ok(x) => x,
                Err(code) => return code,
            };
            let s = if spec.status.is_empty() {
                Status::Unavailable
            } else {
                agora_node::accounts::status(
                    &spec.status,
                    &env,
                    &root,
                    &spec.credential_env,
                    STATUS_LIMIT,
                )
            };
            store.audit("status", &account.id, &account.kind, s.word());
            say.out(
                key!("cli-account-status"),
                &[("id", account.id.into()), ("status", s.word().into())],
            );
            ExitCode::SUCCESS
        }
        ["login", id] => {
            let (account, spec, env, root) = match usable(say, o, &store, id) {
                Ok(x) => x,
                Err(code) => return code,
            };
            let Some((program, rest)) = spec.login.split_first() else {
                say.err(
                    key!("cli-account-no-login"),
                    &[("kind", account.kind.into())],
                );
                return ExitCode::from(1);
            };
            // The kind's own login, here in this terminal (its codes and links are for the owner's eyes only), in the account's
            // folder and without the kind's credential names, so it signs in that account and nothing else.
            let mut cmd = std::process::Command::new(program);
            cmd.args(rest).env(&env, &root).current_dir(&root);
            for n in &spec.credential_env {
                cmd.env_remove(n);
            }
            match cmd.status() {
                Ok(s) if s.success() => {
                    store.audit("login", &account.id, &account.kind, "done");
                    ExitCode::SUCCESS
                }
                Ok(_) | Err(_) => {
                    store.audit("login", &account.id, &account.kind, "failed");
                    say.err(
                        key!("cli-account-login-failed"),
                        &[("kind", account.kind.into())],
                    );
                    ExitCode::from(1)
                }
            }
        }
        // ADR-0134 Amendment A, point 3: the owner says the account's folder is theirs to trust again after a confined run wrote it.
        ["trust", id] => match store.trust(id) {
            Ok(a) => {
                say.out(
                    key!("cli-account-trusted"),
                    &[("id", a.id.into()), ("kind", a.kind.into())],
                );
                ExitCode::SUCCESS
            }
            Err(e) => failed(say, &e),
        },
        _ => {
            say.bad_arguments();
            ExitCode::from(2)
        }
    }
}
