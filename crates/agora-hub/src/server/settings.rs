//! Commands the hub answers itself (devices, plugins, notices, settings), node queries, certificate renewal and the audit log.

use super::*;

/// ADR-0061: the device commands a client sends, answered here; `None` for any other command. Registering and listing are open to
/// every signed-in person for their own devices; a viewer, who cannot act on a machine, cannot endorse or revoke.
pub(super) fn device_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    let devices = crate::devices::Devices::new(hub.store());
    let now = now_ms();
    let empty = || command_ok::Result::Empty(v1::Empty {});
    let viewer = who.role == crate::users::Role::Viewer;
    let aimed = !req.target_node.is_empty();
    let mut ended: Vec<String> = Vec::new();
    let (action, result): (&str, Result<command_ok::Result, Error>) = match &req.command {
        // Nothing is registered, kept or carried for a request that names a node: device commands are the hub's.
        Some(
            C::DeviceRegister(_)
            | C::DeviceList(_)
            | C::DeviceAskApproval(_)
            | C::DeviceEndorse(_)
            | C::DeviceRevoke(_),
        ) if aimed => (
            "",
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node")),
        ),
        Some(C::DeviceRegister(r)) => (
            "",
            devices
                .register_on(&who.user, who.session_key.as_ref(), r, now)
                .map(|()| {
                    hub.replication().flush();
                    empty()
                }),
        ),
        Some(C::DeviceList(_)) => (
            "",
            devices
                .list_for_window(&who.user, who.session_key.as_ref(), now)
                .map(|devices| command_ok::Result::DeviceList(v1::DeviceListResult { devices })),
        ),
        Some(C::DeviceAskApproval(a)) => (
            "device.ask_approval",
            devices.ask_approval(&who.user, a, now).map(|()| empty()),
        ),
        Some(C::DeviceEndorse(_) | C::DeviceRevoke(_)) if viewer => (
            match req.command.as_ref() {
                Some(C::DeviceRevoke(_)) => "device.revoke",
                _ => "device.endorse",
            },
            Err(Error::new(ErrorCode::AuthForbidden).with("action", command_name(req).as_str())),
        ),
        Some(C::DeviceEndorse(d)) => (
            "device.endorse",
            match &d.endorsement {
                None => {
                    Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "endorsement"))
                }
                Some(e) => devices.record_endorsement(&who.user, e, now).map(|()| {
                    carry_device_change(hub, C::DeviceEndorse(d.clone()), &e.nodes);
                    empty()
                }),
            },
        ),
        Some(C::DeviceRevoke(d)) => (
            "device.revoke",
            match &d.revocation {
                None => {
                    Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "revocation"))
                }
                Some(r) => devices
                    .remove(&who.user, who.session_key.as_ref(), r, now)
                    .map(|sessions| {
                        ended = sessions;
                        carry_device_change(hub, C::DeviceRevoke(d.clone()), &[]);
                        // A preview its device opened, or one of the sign-ins that ended, ends now (ADR-0088 Amendment A). Their
                        // live connections end at their next check, as after "Sign out" (ADR-0203).
                        hub.previews().recheck();
                        command_ok::Result::DeviceRevoke(v1::DeviceRevokeResult {
                            ended_sign_ins: u32::try_from(ended.len()).unwrap_or(u32::MAX),
                        })
                    }),
            },
        ),
        _ => return None,
    };
    if !action.is_empty() {
        let outcome = match &result {
            Ok(_) => "ok",
            Err(e) => e.code.as_str(),
        };
        audit(hub, who, action, "", outcome);
    }
    // One row for each sign-in the removal ended, as for one ended from the list of them.
    for session in &ended {
        audit(hub, who, "session_end", session, "ok");
    }
    Some(match result {
        Ok(ok) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(ok),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

/// ADR-0114 decisions 6 and 7: the plugin commands a window sends, answered here; `None` for any other command. Every signed-in person,
/// owner, member or viewer, may list the installed plugins and the catalog's entries, fetch the installed packages and set or read their
/// own grants: a plugin only reads what its
/// person can already see in the window, and choosing what it may see is the person's own (a viewer could use no plugin otherwise). No
/// message installs or removes a plugin: that is the owner's, on the hub's machine (`agora hub plugin`). A request that names a node is
/// refused, as for the device commands.
pub(crate) fn plugin_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    let plugins = crate::plugins::Plugins::new(hub.store());
    let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "plugins");
    let empty = || command_ok::Result::Empty(v1::Empty {});
    // Each person's grant changes are limited (one refusal row per span, `crate::dispatch::Admit`); nothing changes when refused.
    let admit = match &req.command {
        Some(C::PluginGrantSet(_) | C::PluginGrantRemove(_)) if req.target_node.is_empty() => hub
            .grant_writes()
            .admit(&who.user, std::time::Instant::now()),
        _ => crate::dispatch::Admit::Yes,
    };
    let (action, result): (&str, Result<command_ok::Result, Error>) = match &req.command {
        Some(
            C::PluginList(_)
            | C::PluginFetch(_)
            | C::PluginGrantList(_)
            | C::PluginGrantSet(_)
            | C::PluginGrantRemove(_)
            | C::PluginCatalogList(_)
            | C::PluginCatalogScreenshot(_),
        ) if !req.target_node.is_empty() => (
            "",
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node")),
        ),
        Some(C::PluginList(_)) => (
            "",
            plugins
                .list()
                .map(|plugins| command_ok::Result::PluginList(v1::PluginListResult { plugins }))
                .map_err(internal),
        ),
        // ADR-0114 decision 7: the catalog's entries, read only (installing from it is the owner's, on the hub's machine).
        Some(C::PluginCatalogList(_)) => (
            "",
            crate::plugin_catalog::list(hub.store())
                .map(command_ok::Result::PluginCatalogList)
                .map_err(internal),
        ),
        // ADR-0120: one screenshot of a catalog plugin, as the hub fetched and checked it.
        Some(C::PluginCatalogScreenshot(c)) => (
            "",
            crate::plugin_catalog::screenshot(hub.store(), &c.plugin_id, c.index)
                .map(command_ok::Result::PluginCatalogScreenshot),
        ),
        Some(C::PluginFetch(f)) => (
            "",
            plugins
                .piece(&f.plugin_id, &f.sha256, f.offset)
                .map(command_ok::Result::PluginFetch),
        ),
        Some(C::PluginGrantList(_)) => (
            "",
            plugins
                .grants_of(&who.user)
                .map(|grants| {
                    command_ok::Result::PluginGrantList(v1::PluginGrantListResult { grants })
                })
                .map_err(internal),
        ),
        Some(C::PluginGrantSet(_) | C::PluginGrantRemove(_))
            if admit != crate::dispatch::Admit::Yes =>
        {
            (
                if admit == crate::dispatch::Admit::First {
                    if matches!(req.command, Some(C::PluginGrantSet(_))) {
                        "plugin.grant"
                    } else {
                        "plugin.ungrant"
                    }
                } else {
                    ""
                },
                Err(Error::new(ErrorCode::RateLimited)
                    .with("limit", hub.grant_writes().max() as i64)),
            )
        }
        Some(C::PluginGrantSet(g)) => (
            "plugin.grant",
            plugins.set_grant(&who.user, g, now_ms()).map(|()| empty()),
        ),
        Some(C::PluginGrantRemove(g)) => (
            "plugin.ungrant",
            plugins
                .remove_grant(&who.user, &g.plugin_id)
                .map(|()| empty())
                .map_err(internal),
        ),
        _ => return None,
    };
    if !action.is_empty() {
        // Which plugin, when the id is one a manifest could have (anything else a window sent is not written into the trail).
        let id = match &req.command {
            Some(C::PluginGrantSet(g)) => g.plugin_id.as_str(),
            Some(C::PluginGrantRemove(g)) => g.plugin_id.as_str(),
            _ => "",
        };
        let plain = !id.is_empty()
            && id.len() <= 40
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        // The row's place names the plugin, as for the owner's `plugin.add` and `plugin.remove`.
        let outcome = match &result {
            Ok(_) => "ok",
            Err(e) => e.code.as_str(),
        };
        audit(hub, who, action, if plain { id } else { "" }, outcome);
    }
    Some(match result {
        Ok(ok) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(ok),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

/// ADR-0019 Amendment A (t-601): the releases this hub keeps (`ReleaseList`), for its owner only: updating a machine is the owner's
/// decision, so a member or a viewer is refused. `channel` empty lists every channel. A request that names a node is refused, as for the
/// device commands. `ReleaseKeep` and `HubRestart` (ADR-0019 Amendment C) likewise, from the unscoped owner: what reaches here of them
/// is refused ([`release_keep`] and [`hub_restart`] take the owner's on a hub told how). `None` for any other command.
pub(crate) fn release_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    let l = match &req.command {
        Some(command_request::Command::ReleaseList(l)) => l,
        // ADR-0019 Amendment C (t-5509): keeping a known release (C1) and the hub's restart (C3) are its unscoped owner's; a hub
        // without the keeper or the restarter (a test's; for the restart, one not under `agora supervise hub` of this release) names the
        // capability it does not offer.
        // ADR-0019 Amendment D, D2 (t-6297): the plain restart likewise, from a hub without its restarter.
        Some(
            command_request::Command::ReleaseKeep(_)
            | command_request::Command::HubRestart(_)
            | command_request::Command::HubRestartPlain(_),
        ) => {
            let (action, capability) = match &req.command {
                Some(command_request::Command::ReleaseKeep(_)) => (
                    "release.keep",
                    agora_protocol::handshake::HUB_RELEASES_CHECK_V1,
                ),
                Some(command_request::Command::HubRestartPlain(_)) => (
                    "hub.restart_plain",
                    agora_protocol::handshake::HUB_RESTART_PLAIN_V1,
                ),
                _ => ("hub.restart", agora_protocol::handshake::HUB_RESTART_V1),
            };
            let e = if !req.target_node.is_empty() {
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node")
            } else if who.role != crate::users::Role::Owner || who.projects.is_some() {
                Error::new(ErrorCode::AuthForbidden).with("action", action)
            } else {
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", capability)
            };
            return Some(error_response(&req.request_id, &e));
        }
        _ => return None,
    };
    let result = if !req.target_node.is_empty() {
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
    } else if who.role != crate::users::Role::Owner || who.projects.is_some() {
        Err(Error::new(ErrorCode::AuthForbidden).with("action", "release.list"))
    } else {
        // ADR-0019 Amendment C, C1 ("Check now", t-5509): the owner looking wakes the hub's own check when its last one is older than
        // 10 minutes; this answer has what is known now, the next one what it found.
        hub.release_check().ask(now_ms());
        release_list(hub, &l.channel, true)
    };
    Some(match result {
        Ok(ok) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(ok),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

/// ADR-0019 Amendment C, C3 step 1 (t-5509): `ReleaseKeep` from the unscoped owner of a hub that keeps releases and was told how to keep a
/// known one; `None` for anything else, which [`release_command`] answers (a request naming a node, anyone else, a hub without the
/// keeper). Asked again after a lost answer, a release kept already is answered as kept; one keep runs at a time (`update.busy`), and only
/// a release in `available` is kept (`update.not_available`), never another by name. `room`: the connection can hold one more answer.
pub(crate) fn release_keep(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
    room: bool,
) -> Option<super::replica::Answer> {
    use super::replica::Answer;
    let Some(command_request::Command::ReleaseKeep(k)) = &req.command else {
        return None;
    };
    if !req.target_node.is_empty()
        || who.role != crate::users::Role::Owner
        || who.projects.is_some()
    {
        return None;
    }
    let keeper = hub.release_keeper()?;
    let (dir, open) = hub.kept_releases()?;
    let ok = |release: v1::ReleaseEntry| v1::CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ReleaseKeep(v1::ReleaseKeepResult {
                release: Some(release),
            })),
        })),
    };
    let now = |e: Error| Some(Answer::Now(Box::new(error_response(&req.request_id, &e))));
    let version = k.version.as_str();
    if let Some(kept) = crate::releases::entry(dir, version, open) {
        return Some(Answer::Now(Box::new(ok(kept))));
    }
    if !crate::releases::available(dir, "", env!("CARGO_PKG_VERSION"), open)
        .iter()
        .any(|e| e.version == version)
    {
        return now(Error::new(ErrorCode::UpdateNotAvailable).with("version", version));
    }
    if !room {
        return now(Error::new(ErrorCode::NodeResourceLimit)
            .with("resource", "requests")
            .with("limit", 256_i64));
    }
    let busy = Arc::clone(hub.release_keeping());
    if busy
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_err()
    {
        return now(Error::new(ErrorCode::UpdateBusy));
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (dir, version, request_id) = (
        dir.to_path_buf(),
        version.to_string(),
        req.request_id.clone(),
    );
    tokio::spawn(async move {
        /// Clears the busy flag when the download ends, however it ends.
        struct Done(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.store(false, std::sync::atomic::Ordering::Release);
            }
        }
        let done = Done(busy);
        let wanted = version.clone();
        let work = tokio::task::spawn_blocking(move || {
            let _done = done;
            keeper(&wanted)
        });
        let result = match tokio::time::timeout(crate::releases::KEEP_WAIT, work).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(Error::new(ErrorCode::Internal).with("incident_id", "release-keep")),
            Err(_) => {
                Err(Error::new(ErrorCode::UpdateFeedUnreachable).with("status", "unreachable"))
            }
        };
        let resp = match result.and_then(|()| {
            crate::releases::entry(&dir, &version, open)
                .ok_or_else(|| Error::new(ErrorCode::Internal).with("incident_id", "release-keep"))
        }) {
            Ok(release) => v1::CommandResponse {
                request_id: request_id.clone(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::ReleaseKeep(v1::ReleaseKeepResult {
                        release: Some(release),
                    })),
                })),
            },
            Err(e) => error_response(&request_id, &e),
        };
        // A window gone meanwhile: the release is kept all the same, and its next list shows it.
        let _ = tx.send(resp);
    });
    Some(Answer::Later(rx))
}

/// ADR-0019 Amendment C, C3 step 3 (t-5509): `HubRestart` from the unscoped owner of a hub that was told how to restart (under `agora
/// supervise hub`); `None` for anything else, which [`release_command`] answers (a request naming a node, anyone else, a hub without the
/// restarter). The check (the program on its machine is a kept, verified release newer than the hub) runs off this loop; one restart at
/// a time (`update.busy`). Its answer says whether the hub restarts: the caller sends it, then lets [`HubRestartAnswer::go`] go, and the
/// hub restarts. Amendment D, D2 (t-6297): `HubRestartPlain` the same way with the hub's plain restarter (its own checks: not within 2
/// minutes of the hub's start), one at a time with `HubRestart`.
///
/// t-6439 F2660: the check and what follows it run in a task of their own, not in the connection's: a window that leaves while the check
/// runs (its session ends, the hub steps down) or whose answer cannot be sent never leaves the busy flag set with no restart coming.
/// A refused restart gives the flag back; a ready one restarts the hub once `go` is let go, however the caller ended.
pub(crate) async fn hub_restart(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<HubRestartAnswer> {
    let plain = match &req.command {
        Some(command_request::Command::HubRestart(_)) => false,
        Some(command_request::Command::HubRestartPlain(_)) => true,
        _ => return None,
    };
    if !req.target_node.is_empty()
        || who.role != crate::users::Role::Owner
        || who.projects.is_some()
    {
        return None;
    }
    let restarter = if plain {
        hub.plain_restarter()?
    } else {
        hub.restarter()?
    };
    let busy = Arc::clone(hub.hub_restarting());
    let (result, go) = if busy
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .is_err()
    {
        (Err(Error::new(ErrorCode::UpdateBusy)), None)
    } else {
        let (checked, result) = tokio::sync::oneshot::channel();
        let (go, answered) = tokio::sync::oneshot::channel::<()>();
        let wanted = hub.restart_wanted();
        tokio::spawn(async move {
            let work = tokio::task::spawn_blocking(move || restarter());
            let result = match tokio::time::timeout(crate::releases::RESTART_CHECK_WAIT, work).await
            {
                Ok(Ok(r)) => r,
                Ok(Err(_)) | Err(_) => {
                    Err(Error::new(ErrorCode::Internal).with("incident_id", "hub-restart"))
                }
            };
            // Refused: another may ask again. Ready: the flag stays, and the hub restarts once the answer went or could not.
            let ready = result.is_ok();
            if !ready {
                busy.store(false, std::sync::atomic::Ordering::Release);
            }
            let _ = checked.send(result);
            if ready {
                let _ = answered.await;
                wanted.notify_one();
            }
        });
        let result = result.await.unwrap_or_else(|_| {
            Err(Error::new(ErrorCode::Internal).with("incident_id", "hub-restart"))
        });
        (result, Some(go))
    };
    let go = go.filter(|_| result.is_ok());
    let resp = match result {
        Ok(version) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::HubRestart(v1::HubRestartResult {
                    version,
                })),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    };
    Some(HubRestartAnswer { resp, go })
}

/// [`hub_restart`]'s answer, and for a hub that restarts, what lets it: dropped once the answer was sent or could not be (t-6439 F2660).
pub(crate) struct HubRestartAnswer {
    pub(crate) resp: v1::CommandResponse,
    pub(crate) go: Option<tokio::sync::oneshot::Sender<()>>,
}

/// ADR-0086 step 2 (M3.9): the hub record commands a window sends, answered here; `None` for any other command. Drafting and publishing
/// are the owner's, from a full (unscoped) window; a window never offers a record to a machine (only the hub does).
pub(crate) fn hub_record_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    let action = match &req.command {
        Some(C::HubRecordDraft(_)) => "hub.record_draft",
        Some(C::HubRecordPublish(_)) => "hub.record_publish",
        Some(C::HubRecordOffer(_)) => "hub.record_offer",
        _ => return None,
    };
    let owner = who.role == crate::users::Role::Owner && who.projects.is_none();
    let result =
        if !req.target_node.is_empty() && !matches!(req.command, Some(C::HubRecordOffer(_))) {
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
        } else if matches!(req.command, Some(C::HubRecordOffer(_))) || !owner {
            Err(Error::new(ErrorCode::AuthForbidden).with("action", command_name(req).as_str()))
        } else {
            match &req.command {
                Some(C::HubRecordDraft(_)) => hub_record_draft(hub),
                Some(C::HubRecordPublish(p)) => hub_record_publish(hub, p.record.as_ref()),
                _ => return None,
            }
        };
    if !matches!(req.command, Some(C::HubRecordDraft(_))) {
        let outcome = match &result {
            Ok(_) => "ok",
            Err(e) => e.code.as_str(),
        };
        audit(hub, who, action, "", outcome);
    }
    Some(match result {
        Ok(ok) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(ok),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

fn record_unavailable() -> Error {
    Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "hub.record")
}

fn hub_record_draft(hub: &Hub) -> Result<command_ok::Result, Error> {
    let facts = hub.record_facts().ok_or_else(record_unavailable)?;
    let group = hub
        .group_id()
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-record"))?;
    let current = hub.hub_record();
    let record = crate::hub_record::draft(&group, &facts, current.as_ref(), now_ms())
        .ok_or_else(|| Error::new(ErrorCode::HubRecordInvalid).with("field", "ca_cert_pem"))?;
    Ok(command_ok::Result::HubRecordDraft(
        v1::HubRecordDraftResult {
            record: Some(record),
        },
    ))
}

fn hub_record_publish(
    hub: &Hub,
    record: Option<&v1::HubRecord>,
) -> Result<command_ok::Result, Error> {
    let record = record
        .ok_or_else(|| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "record"))?;
    let facts = hub.record_facts().ok_or_else(record_unavailable)?;
    let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "hub-record");
    let group = hub.group_id().map_err(internal)?;
    // The signer: one of the owner's own devices, not revoked (the same set a step down is proven with, ADR-0086 step 3).
    let key = hub.owner_device_key(&record.signer_device_id);
    let takeover = takeover_facts(hub, record, now_ms());
    let decided = hub.publish_checked(record, now_ms(), |current| {
        crate::hub_record::check_publish_with_takeover(
            record,
            &group,
            &facts,
            current,
            key.as_deref(),
            &takeover,
        )
    })?;
    if matches!(decided, crate::hub_record::Publish::New) {
        offer_hub_record(hub, None);
    }
    Ok(command_ok::Result::Empty(v1::Empty {}))
}

/// ADR-0086 Amendment E (t-3558 S4b): an offer from the hub's own folder (`agora hub record --takeover-off`, read by
/// [`crate::record_offer::look`]): taken only when it removes the takeover part of the record in force and changes nothing else, and
/// then through the same checks and publish as a window's record (signed by one of the owner's devices, not revoked; the next serial).
/// Called off the runtime; the machines connected are offered the record on it.
pub(crate) fn take_record_offer(hub: &Hub, record: &v1::HubRecord) -> Result<(), Error> {
    let part_only = hub
        .hub_record()
        .is_some_and(|current| crate::record_offer::removes_only_the_part(record, &current));
    if !part_only {
        return Err(
            Error::new(ErrorCode::HubRecordInvalid).with("field", crate::record_offer::PART_FIELD)
        );
    }
    hub_record_publish(hub, Some(record)).map(|_| ())
}

/// ADR-0086 Amendment E (t-3558 S3): what this hub knows of the machines a record's takeover part lists (none read without a part): its
/// own machine, each one's standby grant, whether its standby stated `hub.auto_takeover.v1` since this hub started, and whether it runs
/// Windows (a machine whose system this hub never heard is taken as Windows: only a voter).
pub(super) fn takeover_facts(
    hub: &Hub,
    record: &v1::HubRecord,
    now: u64,
) -> crate::hub_record::TakeoverFacts {
    if !crate::hub_record::has_takeover_part(record) {
        return crate::hub_record::TakeoverFacts::default();
    }
    let (view, _) = hub.view();
    let members = record
        .takeover_members
        .iter()
        .take(crate::hub_record::MAX_TAKEOVER_MEMBERS + 1)
        .map(|m| {
            let os = view.nodes.get(&m.node_id).map(|n| n.os.as_str());
            (
                m.node_id.clone(),
                crate::hub_record::MemberFacts {
                    grant_in_force: hub.standby_in_force(&m.node_id, now),
                    stated: hub.replication().stated_auto_takeover(&m.node_id),
                    windows: os
                        .is_none_or(|os| os.is_empty() || os.eq_ignore_ascii_case("windows")),
                },
            )
        })
        .collect();
    crate::hub_record::TakeoverFacts {
        hub_node: hub.local_node(),
        members,
        now_ms: now,
    }
}

/// ADR-0086 step 2: the record in force to the nodes that take one (`hub.record`): every one, or only `node` (just connected). Each answer
/// is read off the connection; a refusal is written to the audit trail with its code, so it is never silent.
pub(super) fn offer_hub_record(hub: &Hub, node: Option<&str>) {
    let Some(record) = hub.hub_record() else {
        return;
    };
    offer_this_record(hub, &record, node);
}

/// [`offer_hub_record`] of `record`: also the record a hub stepped down for (ADR-0086 step 3), offered to its machines before it ends
/// their connections, so each follows it without a dial of its own.
pub(super) fn offer_this_record(hub: &Hub, record: &v1::HubRecord, node: Option<&str>) {
    let record = record.clone();
    let nodes: Vec<String> = match node {
        Some(n) => vec![n.to_string()],
        None => hub.router().nodes_with(HUB_RECORD_CAPABILITY),
    };
    for node in nodes {
        let req = v1::CommandRequest {
            request_id: String::new(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command_request::Command::HubRecordOffer(
                v1::HubRecordOffer {
                    record: Some(record.clone()),
                },
            )),
        };
        let Ok(answer) = hub.router().send(&node, req) else {
            continue;
        };
        let store = hub.shared_store();
        let audit_loss = hub.audit_loss();
        let at = format!(
            "hub.record_offer[epoch={},serial={}]",
            record.epoch, record.serial
        );
        tokio::spawn(async move {
            let outcome = match tokio::time::timeout(Duration::from_secs(30), answer).await {
                Ok(Ok(v1::CommandResponse {
                    result: Some(command_response::Result::Ok(_)),
                    ..
                })) => return,
                Ok(Ok(v1::CommandResponse {
                    result: Some(command_response::Result::Err(e)),
                    ..
                })) => e.code,
                _ => "no_answer".to_string(),
            };
            if crate::audit::Audit::new(&store)
                .record(now_ms(), "hub", &at, &node, &outcome)
                .is_err()
            {
                audit_loss.note("hub.record_offer", "row_missing");
            }
        });
    }
}

/// ADR-0086 step 2: the capability of a node that keeps a hub record and of a hub that offers one.
pub const HUB_RECORD_CAPABILITY: &str = "hub.record";

/// The releases the hub keeps of `channel`, newest first, with the hub's own version (a window never offers a machine a newer one than
/// the hub's, ADR-0019 Amendment A decision 9). `channel` is `stable` or `preview`, or empty (every channel) when `any_channel`: the
/// owner's window may ask for all; a node asks only for its own. A hub that keeps no releases folder does not offer `hub.releases.v1`.
pub(crate) fn release_list(
    hub: &Hub,
    channel: &str,
    any_channel: bool,
) -> Result<command_ok::Result, Error> {
    let Some((dir, open)) = hub.kept_releases() else {
        return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
            .with("capability", agora_protocol::handshake::HUB_RELEASES_V1));
    };
    if !(matches!(channel, "stable" | "preview") || (any_channel && channel.is_empty())) {
        return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "channel"));
    }
    Ok(command_ok::Result::ReleaseList(v1::ReleaseListResult {
        // ADR-0142 Amendment B: a node's answer carries the first-party agent list; the owner's window has no use for it.
        releases: if any_channel {
            crate::releases::list(dir, channel, open)
        } else {
            crate::releases::list_for_node(dir, channel, open)
        },
        hub_version: env!("CARGO_PKG_VERSION").to_string(),
        // ADR-0019 Amendment C, C2 (t-5509): the releases the hub's own check found newer than every kept one, for the owner's window
        // only (never in a node's answer).
        available: if any_channel {
            crate::releases::available(dir, channel, env!("CARGO_PKG_VERSION"), open)
        } else {
            Vec::new()
        },
    }))
}

/// ADR-0130 Amendment B: a page of the signed-in person's own notices (the tasks they gave that were accepted), answered here; `None` for
/// any other command. Nothing in the request names a person: the page is the session's person's (`who.user`), and a notice of a project
/// they can no longer read is left out of every page. A request that names a node is refused.
pub(crate) fn personal_notices_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    let Some(command_request::Command::PersonalNoticesPage(page)) = &req.command else {
        return None;
    };
    let result = if req.target_node.is_empty() {
        hub.personal_notices_page(&who.user, who.projects.as_ref(), page, now_ms())
    } else {
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
    };
    Some(match result {
        Ok(page) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::PersonalNoticesPage(page)),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

/// ADR-0113 decision 6 (step 4): a person's own settings value, answered here; `None` for any other command. Every signed-in person,
/// owner, member or viewer, reads and writes only their own: the value is keyed by the session's person (`who.user`), and nothing in
/// the request names a person. The hub keeps the value as opaque bytes and never reads it. A write is an audit row of the person
/// (`settings.set`, its `node` the key) with its outcome, and nothing of the value; a read and a stale write write none. A request that names a node
/// is refused, as for the device and plugin commands. A kept write of `read_marks` writes no row either (t-13484): what a person has read is no
/// setting they changed, and its many small writes would hide the rows that matter.
pub(crate) fn settings_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    let settings = crate::user_settings::UserSettings::new(hub.store());
    let result = match &req.command {
        Some(C::UserSettingsGet(_) | C::UserSettingsSet(_)) if !req.target_node.is_empty() => {
            Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
        }
        Some(C::UserSettingsGet(g)) => settings.get(&who.user, &g.key),
        Some(C::UserSettingsSet(s)) => {
            // The key when it is one the hub keeps (anything else a window sent is not written into the trail).
            let key = crate::user_settings::known_key(&s.key).unwrap_or("");
            // Each person's writes are limited; past the limit nothing changes, and only the first refusal of a span is a row.
            let admit = hub
                .settings_writes()
                .admit(&who.user, std::time::Instant::now());
            let r = if admit == crate::dispatch::Admit::Yes {
                settings.set(&who.user, s, now_ms())
            } else {
                Err(Error::new(ErrorCode::RateLimited)
                    .with("limit", hub.settings_writes().max() as i64))
            };
            // A stale write is routine (two windows of one person writing after the same edit, the second reads, merges and writes
            // again) and changed nothing: it writes no row, so the person's Activity holds one row per change.
            match &r {
                Ok(_) if key == crate::user_settings::READ_MARKS => {}
                Ok(_) => {
                    audit(hub, who, "settings.set", key, "ok");
                }
                Err(e) if e.code == ErrorCode::SettingsStale => {}
                Err(_) if admit == crate::dispatch::Admit::Again => {}
                Err(e) => {
                    audit(hub, who, "settings.set", key, e.code.as_str());
                }
            }
            r
        }
        _ => return None,
    };
    Some(match result {
        Ok(value) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::UserSettings(value)),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    })
}

/// ADR-0061: hands an endorsement or revocation to every connected node that verifies them (for an endorsement that names machines,
/// only those). A node that is not connected gets it when it connects ([`give_device_changes`]). The answers are not waited for: what
/// a node did shows in its next `NodeTrustedDevices`, and the node keeps its own record of every one it refused.
pub(crate) fn carry_device_change(hub: &Hub, command: command_request::Command, nodes: &[String]) {
    let devices = crate::devices::Devices::new(hub.store());
    for node in hub.router().nodes_with("device.trust") {
        // An endorsement goes only to machines its device's person may act on (as the device list does); a revocation, which can
        // only narrow, goes everywhere.
        let relevant = match &command {
            command_request::Command::DeviceEndorse(d) => d.endorsement.as_ref().is_some_and(|e| {
                devices
                    .list_for_node(&node)
                    .is_ok_and(|l| l.iter().any(|x| x.device_id == e.device_id))
            }),
            _ => true,
        };
        if relevant && (nodes.is_empty() || nodes.contains(&node)) {
            let req = v1::CommandRequest {
                request_id: String::new(),
                idempotency_key: String::new(),
                target_node: String::new(),
                command: Some(command.clone()),
            };
            let _ = hub.router().send(&node, req);
        }
    }
}

/// ADR-0061: everything a node that just connected may have missed: endorsements that have not expired (for it), then revocations.
/// Applying one twice changes nothing on the node.
pub(super) fn give_device_changes(hub: &Hub, node_id: &str) {
    let Ok((endorsements, revocations)) =
        crate::devices::Devices::new(hub.store()).for_machines(now_ms())
    else {
        return;
    };
    let relevant: Vec<String> = crate::devices::Devices::new(hub.store())
        .list_for_node(node_id)
        .map(|l| l.into_iter().map(|d| d.device_id).collect())
        .unwrap_or_default();
    let commands = endorsements
        .into_iter()
        .filter(|e| e.nodes.is_empty() || e.nodes.iter().any(|n| n == node_id))
        .filter(|e| relevant.contains(&e.device_id))
        .map(|e| {
            command_request::Command::DeviceEndorse(v1::DeviceEndorse {
                endorsement: Some(e),
            })
        })
        .chain(revocations.into_iter().map(|r| {
            command_request::Command::DeviceRevoke(v1::DeviceRevoke {
                revocation: Some(r),
            })
        }));
    for command in commands {
        let req = v1::CommandRequest {
            request_id: String::new(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command),
        };
        let _ = hub.router().send(node_id, req);
    }
}

/// ADR-0061: a node's one question on a connection of its own (made with its certificate, before any `Hello`): `DeviceList`, so the
/// owner at the machine can choose which registered devices it trusts (`agora node trust --from-hub`) while the node's own connection
/// stays as it is. One answer, then the connection ends; nothing else is accepted this way.
pub(super) async fn serve_node_query<S>(
    mut conn: Conn<S>,
    hub: &Hub,
    ca: Option<&Ca>,
    id: &crate::tls::NodeIdentity,
    first: Frame,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let node_id = id.node_id.as_str();
    let req =
        v1::CommandRequest::decode(first.payload.as_slice()).map_err(|_| invalid("request"))?;
    // F2799 (ADR-0086): a hub that stepped down, or whose enforced lease lapsed, serves no machine: its answer to a node's question
    // (its devices, and above all a renewed certificate of a CA that no longer leads) is the reason, and the node follows the new
    // hub's record as it does for its event connection.
    if let Some(error) = hub.fenced() {
        conn.send(&frame(
            STREAM_COMMANDS,
            1,
            error_response(&req.request_id, &error).encode_to_vec(),
        ))
        .await?;
        return Err(ServeError::Refused);
    }
    let resp = match req.command {
        Some(command_request::Command::DeviceList(_)) => {
            match crate::devices::Devices::new(hub.store()).list_for_node(node_id) {
                Ok(devices) => v1::CommandResponse {
                    request_id: req.request_id.clone(),
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::DeviceList(v1::DeviceListResult {
                            devices,
                        })),
                    })),
                },
                Err(e) => error_response(&req.request_id, &e),
            }
        }
        // ADR-0085: renewal, only here (the connection's certificate verified and was found active before this function ran).
        Some(command_request::Command::Renew(r)) => match ca {
            Some(ca) => renew_certificate(hub, ca, id, &r, &req.request_id),
            // A hub without a CA issues nothing.
            None => error_response(
                &req.request_id,
                &Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", "enroll.renew"),
            ),
        },
        _ => error_response(
            &req.request_id,
            &Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"),
        ),
    };
    conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
        .await?;
    conn.close().await;
    Ok(())
}

/// When a certificate just signed stops being valid, in ms: read from the certificate itself, so enrolment and renewal report the same
/// end (audit F345); `now + lifetime` only if it cannot be read.
pub(super) fn cert_not_after_ms(cert_pem: &str, now_ms: u64, lifetime_ms: u64) -> u64 {
    crate::ca::cert_not_after_secs(cert_pem)
        .ok()
        .and_then(|s| u64::try_from(s).ok())
        .map_or_else(
            || now_ms.saturating_add(lifetime_ms),
            |s| s.saturating_mul(1000),
        )
}

/// ADR-0085: answers a machine's `RenewRequest`. The refusal reasons are `enroll.renew_refused`'s; a CSR that does not parse is an invalid
/// message; a store that cannot be read or written is `internal` (the machine keeps its certificate and asks again).
pub(super) fn renew_certificate(
    hub: &Hub,
    ca: &Ca,
    id: &crate::tls::NodeIdentity,
    r: &v1::RenewRequest,
    request_id: &str,
) -> v1::CommandResponse {
    use crate::enroll::{RenewError, RenewFrom};
    let now = now_ms();
    let from = RenewFrom {
        serial_hex: &id.serial_hex,
        node_id: &id.node_id,
        not_after_secs: id.not_after_secs,
        from_previous_ca: id.from_previous_ca,
    };
    match Enrollment::new(hub.store()).renew(ca, &from, &r.csr_pem, now) {
        Ok(issued) => {
            hub.replication().flush();
            // From the certificate itself: a certificate sent again keeps its own end.
            let not_after_ms = cert_not_after_ms(&issued.cert_pem, now, ca.lifetime_ms());
            v1::CommandResponse {
                request_id: request_id.to_string(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::Renew(v1::RenewResponse {
                        cert_pem: issued.cert_pem,
                        not_after_ms,
                    })),
                })),
            }
        }
        Err(RenewError::Refused(why)) => error_response(
            request_id,
            &Error::new(ErrorCode::EnrollRenewRefused).with("reason", why.reason()),
        ),
        Err(RenewError::Ca(_)) => error_response(
            request_id,
            &Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "csr_pem"),
        ),
        Err(RenewError::Store(_)) => error_response(
            request_id,
            &Error::new(ErrorCode::Internal).with("incident_id", "enroll.renew"),
        ),
    }
}

/// Appends a row to the audit trail. A failure to write is not allowed to take the hub down with it.
pub(super) fn audit(
    hub: &Hub,
    who: &crate::users::Access,
    action: &str,
    node: &str,
    outcome: &str,
) -> Option<i64> {
    write_immediate_audit(
        hub,
        who,
        action,
        outcome,
        &crate::audit::Target::of_node(node),
    )
}

pub(super) fn audit_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
    action: &str,
    outcome: &str,
) {
    let (target, _) = hub.audit_target(req);
    audit_target_immediate(hub, who, action, outcome, &target);
}

pub(super) fn audit_target_immediate(
    hub: &Hub,
    who: &crate::users::Access,
    action: &str,
    outcome: &str,
    target: &crate::audit::Target<'_>,
) {
    write_immediate_audit(hub, who, action, outcome, target);
}

/// Immediate commands already know their outcome. Retry a failed insert before their reply goes out.
fn write_immediate_audit(
    hub: &Hub,
    who: &crate::users::Access,
    action: &str,
    outcome: &str,
    target: &crate::audit::Target<'_>,
) -> Option<i64> {
    let at_ms = now_ms();
    hub.ended_rows().whole(
        action,
        target.approval_decision.is_some(),
        |audit| {
            audit.record_target_immediate(&who.session, at_ms, &who.user, action, outcome, target)
        },
        || {
            let (who, session) = (&who.user, &who.session);
            crate::audit::MissingRow::new(at_ms, who, session, action, action, target)
        },
        outcome,
    )
}

/// The audit row's action: the command's schema name, with the launch options a start chose (ADR-0059: `AgentLaunch[skip-permissions]`).
pub(super) fn audit_action(req: &v1::CommandRequest) -> String {
    // Count only what crossed this link. The node checks the declared image size and chunk count.
    match &req.command {
        Some(command_request::Command::AgentAttach(c)) => {
            return format!("AgentAttach[bytes={}]", c.data.len())
        }
        Some(command_request::Command::AgentPrompt(p)) if !p.attachment_ids.is_empty() => {
            return format!("AgentPrompt[images={}]", p.attachment_ids.len());
        }
        _ => {}
    }
    let options = match &req.command {
        Some(command_request::Command::AgentLaunch(a)) => a.launch_options.as_slice(),
        Some(command_request::Command::AgentStart(a)) => a.launch_options.as_slice(),
        _ => &[],
    };
    // ADR-0066: and the settings, `AgentLaunch[model=x,effort=high]`, so the audit trail shows what an agent was asked to run with.
    let settings = match &req.command {
        Some(command_request::Command::AgentLaunch(a)) => a.settings.as_slice(),
        Some(command_request::Command::AgentStart(a)) => a.settings.as_slice(),
        _ => &[],
    };
    let name = command_name(req);
    // The audit text is bounded here, before the node validates anything (what is sent to the node is not touched): at most
    // `AUDIT_MAX_CHOSEN` entries, each cut to `AUDIT_MAX_ENTRY` bytes, with a mark where something was left out.
    let mut chosen: Vec<String> = options
        .iter()
        .map(String::as_str)
        .map(clip_for_audit)
        .chain(
            settings
                .iter()
                .map(|st| format!("{}={}", clip_for_audit(&st.id), clip_for_audit(&st.value))),
        )
        .take(AUDIT_MAX_CHOSEN)
        .collect();
    let total = options.len() + settings.len();
    if total > AUDIT_MAX_CHOSEN {
        chosen.push(format!("+{}", total - AUDIT_MAX_CHOSEN));
    }
    // ADR-0134 decision 4 (M3.10): and the account a launch chose (the opaque id, or `none`), `AgentLaunch[account=acct-…]`.
    if let Some(command_request::Command::AgentLaunch(a)) = &req.command {
        if !a.account_id.is_empty() {
            chosen.push(format!("account={}", clip_for_audit(&a.account_id)));
        }
        // ADR-0154: and the earlier conversation it picked (the tool's own id, never its title), `AgentLaunch[session=…]`.
        if !a.resume_session_id.is_empty() {
            chosen.push(format!("session={}", clip_for_audit(&a.resume_session_id)));
        }
    }
    // ADR-0163 Amendment A decision 7: a person's move names itself and its task, `BoardEdit[mark_done,task=t-5]`.
    if let Some(command_request::Command::BoardEdit(v1::BoardEdit {
        edit: Some(v1::board_edit::Edit::Finish(finish)),
        ..
    })) = &req.command
    {
        chosen.push(match finish.target() {
            v1::TaskFinishTarget::Review => "send_to_review".to_string(),
            _ => "mark_done".to_string(),
        });
        chosen.push(format!("task={}", clip_for_audit(&finish.task_id)));
    }
    if chosen.is_empty() {
        name
    } else {
        format!("{name}[{}]", chosen.join(","))
    }
}

/// Most launch options and settings written into one audit row (the manifest's own maximum of settings is 8; this is generous).
pub(super) const AUDIT_MAX_CHOSEN: usize = 16;
/// Longest one id, value or option written into an audit row, in bytes.
pub(super) const AUDIT_MAX_ENTRY: usize = 128;

/// `text` cut to [`AUDIT_MAX_ENTRY`] bytes at a character boundary, with `~` where it was cut.
pub(super) fn clip_for_audit(text: &str) -> String {
    if text.len() <= AUDIT_MAX_ENTRY {
        return text.to_string();
    }
    let mut end = AUDIT_MAX_ENTRY;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}~", &text[..end])
}

pub(crate) fn error_response(request_id: &str, e: &Error) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id: request_id.to_string(),
        result: Some(command_response::Result::Err(e.to_info())),
    }
}

/// ADR-0141: GitHub summaries are read against the caller's current project grants, never streamed or replayed to clients.
pub(super) async fn github_project_command(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    if let Some(command_request::Command::ProjectGithubInvestigate(investigation)) = &req.command {
        return Some(github_investigation(hub, who, req, investigation));
    }
    if let Some(command_request::Command::ProjectGithubDrafts(drafts)) = &req.command {
        return Some(github_drafts(hub, who, req, drafts));
    }
    let Some(command_request::Command::ProjectGithubGet(read)) = &req.command else {
        return None;
    };
    if !req.target_node.is_empty() || read.project_id.is_empty() || read.project_id.len() > 512 {
        return Some(error_response(
            &req.request_id,
            &Error::new(ErrorCode::ProtocolInvalidMessage).with(
                "field",
                if req.target_node.is_empty() {
                    "project_id"
                } else {
                    "target_node"
                },
            ),
        ));
    }
    let project = agora_core::fold_project_id(&read.project_id);
    let allowed = |node: &str| {
        who.projects.as_ref().is_none_or(|projects| {
            projects.iter().any(|key| {
                crate::projection::split_key(key).is_some_and(|(host, id)| {
                    host == node && agora_core::fold_project_id(id) == project
                })
            })
        })
    };
    let mut result = hub.project_github(&project, allowed);
    result.can_refresh = who.role != crate::users::Role::Viewer
        && result.online
        && result.summary.is_some()
        && hub.router().has_capability(
            &result.node_id,
            agora_protocol::handshake::GITHUB_TRACKING_V1,
        );
    result.can_investigate = who.role == crate::users::Role::Owner
        && who.projects.is_none()
        && result.summary.is_some()
        && hub.github_investigation_ready(&project, now_ms());
    result.can_draft = who.role == crate::users::Role::Owner
        && who.projects.is_none()
        && result
            .summary
            .as_ref()
            .is_some_and(|s| !s.repository.is_empty());
    // ADR-0172 decision 1: nothing is written through a `gh` binding, so no action is offered on one (drafts stay: they live here).
    result.can_prepare_action = result.can_draft
        && !result.read_only
        && result.online
        && hub.router().has_capability(
            &result.node_id,
            agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1,
        );
    result.can_read_action_status = result.can_draft
        && !result.read_only
        && result.online
        && hub.router().has_capability(
            &result.node_id,
            agora_protocol::handshake::GITHUB_ACTIONS_V1,
        );
    if read.refresh {
        let receipt = github_refresh(hub, who, &result, project.as_ref(), &req.request_id).await;
        if let Some(error) = receipt {
            return Some(error);
        }
    }
    Some(v1::CommandResponse {
        request_id: req.request_id.clone(),
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ProjectGithub(result)),
        })),
    })
}

fn github_drafts(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
    drafts: &v1::ProjectGitHubDrafts,
) -> v1::CommandResponse {
    use crate::dispatch::Admit;
    let action = "github.drafts";
    let mut audited = drafts.change.is_some();
    let result = if !req.target_node.is_empty() {
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
    } else if who.role != crate::users::Role::Owner || who.projects.is_some() {
        Err(Error::new(ErrorCode::AuthForbidden).with("action", action))
    } else if audited {
        match hub.github_tasks.admit(&who.user, std::time::Instant::now()) {
            Admit::Yes => hub.github_drafts(drafts),
            admit => {
                audited = matches!(admit, Admit::First);
                Err(Error::new(ErrorCode::RateLimited).with("limit", 10_i64))
            }
        }
    } else {
        hub.github_drafts(drafts)
    };
    if audited {
        audit(
            hub,
            who,
            action,
            "",
            result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok"),
        );
    }
    match result {
        Ok(queue) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::ProjectGithubDrafts(queue)),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    }
}

async fn github_refresh(
    hub: &Hub,
    who: &crate::users::Access,
    binding: &v1::ProjectGitHubResult,
    project: &str,
    request_id: &str,
) -> Option<v1::CommandResponse> {
    use crate::dispatch::Admit;
    let action = "github.refresh";
    let refuse = |error: Error, log: bool| {
        if log {
            audit(hub, who, action, &binding.node_id, error.code.as_str());
        }
        error_response(request_id, &error)
    };
    let Some(summary) = binding.summary.as_ref().filter(|_| binding.can_refresh) else {
        return Some(refuse(
            Error::new(ErrorCode::AuthForbidden).with("action", action),
            true,
        ));
    };
    let now = std::time::Instant::now();
    let user = hub.github_people.admit(&who.user, now);
    let allowed = if user == Admit::Yes {
        hub.github_bindings
            .admit(&format!("{}/{}", binding.node_id, project), now)
    } else {
        user
    };
    if allowed != Admit::Yes {
        return Some(refuse(
            Error::new(ErrorCode::RateLimited).with("limit", 1_i64),
            allowed == Admit::First,
        ));
    }
    let poll = v1::CommandRequest {
        command: Some(command_request::Command::GithubPollNow(v1::GitHubPollNow {
            project_id: project.into(),
            repository_id: summary.repository_id,
            requested_by: who.user.clone(),
        })),
        ..Default::default()
    };
    let wait = match hub.router().send(&binding.node_id, poll) {
        Ok(wait) => wait,
        Err(e) => return Some(refuse(e, true)),
    };
    match tokio::time::timeout(std::time::Duration::from_secs(2), wait).await {
        Ok(Ok(response)) => match response.result {
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::Empty(_)),
            })) => {
                audit(hub, who, action, &binding.node_id, "ok");
                None
            }
            Some(command_response::Result::Err(error)) => {
                audit(hub, who, action, &binding.node_id, &error.code);
                Some(v1::CommandResponse {
                    request_id: request_id.into(),
                    result: Some(command_response::Result::Err(error)),
                })
            }
            _ => Some(refuse(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "result"),
                true,
            )),
        },
        _ => Some(refuse(
            Error::new(ErrorCode::NodeTimeout).with("node_id", binding.node_id.as_str()),
            true,
        )),
    }
}

fn github_investigation(
    hub: &Hub,
    who: &crate::users::Access,
    req: &v1::CommandRequest,
    investigation: &v1::ProjectGitHubInvestigate,
) -> v1::CommandResponse {
    use crate::dispatch::Admit;
    let action = "github.investigate";
    let res = if !req.target_node.is_empty() {
        Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"))
    } else if who.role != crate::users::Role::Owner || who.projects.is_some() {
        Err(Error::new(ErrorCode::AuthForbidden).with("action", action))
    } else {
        match hub.github_tasks.admit(&who.user, std::time::Instant::now()) {
            Admit::Yes => hub.github_investigate(investigation, now_ms()),
            Admit::First => Err(Error::new(ErrorCode::RateLimited).with("limit", 10_i64)),
            Admit::Again => {
                return error_response(
                    &req.request_id,
                    &Error::new(ErrorCode::RateLimited).with("limit", 10_i64),
                )
            }
        }
    };
    audit(
        hub,
        who,
        action,
        "",
        res.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok"),
    );
    match res {
        Ok(task_id) => v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::ProjectGithubInvestigation(
                    v1::ProjectGitHubInvestigation { task_id },
                )),
            })),
        },
        Err(e) => error_response(&req.request_id, &e),
    }
}
