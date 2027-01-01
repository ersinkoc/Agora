//! ADR-0199. Resolve an upload only against the live run that received it.
use super::*;
use crate::attachments::{Chunk, Error as Failure, Image, Slot};

fn failure(error: Failure) -> Error {
    match error {
        Failure::TooLarge(limit) => {
            Error::new(ErrorCode::AttachTooLarge).with("limit", i64::from(limit))
        }
        Failure::TooMany(limit) => Error::new(ErrorCode::AttachTooMany).with("limit", limit as i64),
        Failure::Unsupported => Error::new(ErrorCode::AttachTypeUnsupported),
        Failure::Field(field) => invalid(field),
        Failure::Invalid => Error::new(ErrorCode::AttachUnknown),
        Failure::Io(_) => Error::new(ErrorCode::Internal).with("incident_id", "agent.attach"),
    }
}

fn slot(ctx: &ControlContext, id: &AgentId) -> Result<(Arc<Slot>, bool), Error> {
    let sup = ctx.sup();
    let run = sup
        .live_run_id(id)
        .ok_or_else(|| Error::new(ErrorCode::AgentNotFound).with("agent_id", id.as_str()))?;
    let adapter = sup.is_adapter_agent(id);
    if adapter {
        sup.check_adapter_prompt(id).map_err(sup_err)?;
    }
    let store = ctx
        .events
        .as_ref()
        .and_then(|e| e.attachments.get())
        .ok_or_else(|| capability_missing(agora_protocol::handshake::AGENT_ATTACH_V1))?;
    Ok((store.slot(id.as_str(), run), !adapter))
}

fn key(raw: &[u8]) -> Result<[u8; 16], Error> {
    raw.try_into().map_err(|_| failure(Failure::Invalid))
}

pub(super) fn upload(ctx: &ControlContext, a: &v1::AgentAttach) -> Result<v1::CommandOk, Error> {
    let id = AgentId::new(a.agent_id.clone());
    let (slot, terminal) = slot(ctx, &id)?;
    let c = Chunk {
        id: key(&a.attachment_id).map_err(|_| invalid("attachment_id"))?,
        mime: &a.mime,
        index: a.index,
        total: a.total,
        size: a.size,
        data: &a.data,
    };
    let mut reply = v1::AgentAttachResult {
        attachment_id: a.attachment_id.clone(),
        ..Default::default()
    };
    let image = slot
        .with(|s| {
            if terminal {
                s.check_terminal_path()?;
            }
            s.chunk(c)
        })
        .inspect_err(|_| slot.audit("refused", 0))
        .map_err(failure)?;
    if let Some(image) = image {
        slot.audit("complete", image.size);
        reply.complete = true;
        reply.size = image.size;
        reply.name = image
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| failure(Failure::Invalid))?
            .to_owned();
        reply.path = image
            .path
            .to_str()
            .ok_or_else(|| failure(Failure::Invalid))?
            .to_owned();
    }
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentAttach(reply)),
    })
}

/// ADR-0199 Amendment C: a copy of each image for the windows that read the conversation, made before the prompt goes, as the agent's own
/// file goes once it was read. It stays only once the prompt was given ([`crate::chat::ChatBoard`] says so); see [`unstage`]. One that cannot be kept (a full disk) stops no prompt: a window then says that it is no longer kept.
fn stage(ctx: &ControlContext, agent: &AgentId, slot: &Slot, ids: &[[u8; 16]], images: &[Image]) {
    let store = ctx.chat.store();
    let Some(kept) = store.as_ref().and_then(|s| s.images()) else {
        return;
    };
    // A terminal agent's conversation names no image.
    if !ctx.sup().is_adapter_agent(agent) {
        return;
    }
    for (id, image) in ids.iter().zip(images) {
        let done = slot
            .with(|s| s.bytes(image))
            .map_err(|_| "read")
            .and_then(|bytes| {
                kept.stage(agent.as_str(), id, &bytes)
                    .map_err(|_| "written")
            });
        if let Err(what) = done {
            crate::log_line!("chat images: {}: one not {what}", agent.as_str());
        }
    }
}

/// The prompt was not given: no copy of its images stays. Done before the refusal is answered, so a second try finds nothing on its way out.
fn unstage(ctx: &ControlContext, agent: &AgentId, ids: &[[u8; 16]]) {
    let store = ctx.chat.store();
    let Some(kept) = store.as_ref().and_then(|s| s.images()) else {
        return;
    };
    for id in ids {
        if let Err(e) = kept.unstage(agent.as_str(), id) {
            crate::log_line!("chat images: {}: {:?}", agent.as_str(), e.kind());
        }
    }
}

/// ADR-0199 Amendment C: one piece of a picture of the agent's conversation. Not held, no longer held and another agent's are one answer.
pub(super) fn read(ctx: &ControlContext, r: &v1::AgentImageRead) -> Result<v1::CommandOk, Error> {
    use crate::chat_images::Error as Kept;
    let id: [u8; 16] = r
        .attachment_id
        .as_slice()
        .try_into()
        .map_err(|_| invalid("attachment_id"))?;
    let unknown = || Error::new(ErrorCode::AttachUnknown);
    let store = ctx.chat.store().ok_or_else(unknown)?;
    let kept = store.images().ok_or_else(unknown)?;
    let piece = kept.read(&r.agent_id, &id, r.index).map_err(|e| match e {
        Kept::Unknown => unknown(),
        Kept::Index => invalid("index"),
        Kept::Io(e) => {
            crate::log_line!("chat images: read: {:?}", e.kind());
            Error::new(ErrorCode::Internal).with("incident_id", "agent.image_read")
        }
    })?;
    Ok(v1::CommandOk {
        result: Some(v1::command_ok::Result::AgentImageRead(
            v1::AgentImageReadResult {
                mime: piece.mime.into(),
                size: piece.size,
                total: piece.total,
                data: piece.data,
            },
        )),
    })
}

/// `queued` is called once the prompt has its place on the terminal's input line and only its answer is still to come.
pub(super) fn prompt(
    ctx: &ControlContext,
    a: &v1::AgentPrompt,
    queued: &dyn Fn(),
) -> Result<v1::CommandOk, Error> {
    let id = AgentId::new(a.agent_id.clone());
    let mut given = false;
    // ADR-0199 Amendment B: a prompt is words, images, or both (`chat.images_only.v1`); one with neither is never typed or sent.
    if a.text.is_empty() && a.attachment_ids.is_empty() {
        return Err(invalid("text"));
    }
    if a.attachment_ids.is_empty() {
        return deliver(
            ctx,
            &id,
            &a.text,
            Vec::new(),
            Vec::new(),
            None,
            &mut given,
            queued,
        );
    }
    if a.attachment_ids.len() > crate::attachments::PER_MESSAGE {
        return Err(failure(Failure::TooMany(crate::attachments::PER_MESSAGE)));
    }
    let ids = a
        .attachment_ids
        .iter()
        .map(|raw| key(raw))
        .collect::<Result<Vec<_>, _>>()?;
    let (slot, _) = slot(ctx, &id)?;
    // Reserve all ids together. Never hold the slot or supervisor while waiting for an adapter.
    let images = slot
        .with(|s| {
            let images = s.resolve(&ids)?;
            s.consume(&ids, true);
            Ok(images)
        })
        .map_err(failure)?;
    stage(ctx, &id, &slot, &ids, &images);
    // ADR-0199 Amendment A: how the person's entry names them, in the prompt's order (the type the node decided, the stored size).
    let attachments = ids
        .iter()
        .zip(&images)
        .map(|(key, image)| v1::ChatAttachment {
            attachment_id: key.to_vec(),
            mime: image.mime.clone(),
            size: image.size,
        })
        .collect();
    let answer = deliver(
        ctx,
        &id,
        &a.text,
        images,
        attachments,
        Some(slot.run),
        &mut given,
        queued,
    );
    if answer.is_err() && !given {
        unstage(ctx, &id, &ids);
        let _ = slot.with(|s| {
            s.consume(&ids, false);
            Ok(())
        });
    }
    answer
}

#[allow(clippy::too_many_arguments)] // One caller, and every one is a part of the prompt.
fn deliver(
    ctx: &ControlContext,
    id: &AgentId,
    text: &str,
    images: Vec<Image>,
    attachments: Vec<v1::ChatAttachment>,
    run: Option<[u8; 16]>,
    given: &mut bool,
    queued: &dyn Fn(),
) -> Result<v1::CommandOk, Error> {
    let check = |sup: &Supervisor| {
        if run_moved(sup, id, run) {
            Err(failure(Failure::Invalid))
        } else {
            Ok(())
        }
    };
    let mut sup = ctx.sup();
    check(&sup)?;
    if sup.terminal(id).is_none() {
        drop(sup);
        person_input(ctx, id);
        // t-17018: kept while it waits, so an update does not lose it.
        let kept = ctx.chat.kept().filter(|_| ctx.chat.may_keep(text));
        let names = attachments.iter().zip(&images).filter_map(|(a, image)| {
            Some(crate::kept_prompts::KeptImage {
                id: a.attachment_id.as_slice().try_into().ok()?,
                image: image.clone(),
            })
        });
        let names: Vec<_> = names.collect();
        let sup = ctx.sup();
        check(&sup)?;
        let kept = kept.zip(sup.live_run_id(id));
        let note = |tag| {
            if let Some((kept, run)) = &kept {
                let prompt = crate::kept_prompts::Prompt {
                    tag,
                    at_ms: crate::daemon::now_ms(),
                    text: text.to_owned(),
                    images: names,
                    going: false,
                    image_gone: false,
                };
                kept.wait(id, *run, prompt);
            }
        };
        let (delivered, result) =
            submit_to_adapter_inner(ctx, sup, id, text, images, attachments, note);
        *given = delivered;
        if let (Some((kept, _)), Ok((true, _))) = (&kept, &result) {
            if let Err(e) = kept.save(id) {
                crate::log_line!("prompts: {}: an old file stays: {e}", id.as_str());
            }
        }
        return result.map(|(queued, len)| prompt_result(queued, len));
    }
    if images
        .iter()
        .any(|i| !crate::attachments::terminal_path(&i.path))
    {
        return Err(failure(Failure::Invalid));
    }
    let expanded;
    let text = if images.is_empty() {
        text
    } else {
        expanded = crate::attachments::with_paths(text, &images);
        &expanded
    };
    // t-18075: when a draft key is known and no box can be read right now (e.g. a cleared / half-drawn screen), wait outside the
    // supervisor lock for up to `NO_BOX` before settling notice_typing, check, startup_gate, control, and check_box_for_prompt
    // under one unbroken lock below. A prompt with no known key never drops the lock.
    if sup.box_unreadable_with_draft(id, text) {
        drop(sup);
        let until = std::time::Instant::now() + crate::supervisor::left_prompt::NO_BOX;
        sup = loop {
            std::thread::sleep(crate::supervisor::left_prompt::LOOK_EVERY);
            let now = ctx.sup();
            if !now.box_unreadable_with_draft(id, text) || std::time::Instant::now() >= until {
                break now;
            }
        };
    }
    // ADR-0147 (review F3): while the node types a notice of waiting messages into it (half a second or so, from its first look
    // to its Enter), the prompt waits for that to end, so the two never share the input box; still under way after
    // `NOTICE_WAIT`, it is refused as one in the startup window is (`agent.blocked`, `reason = not_ready`), nothing typed.
    // The lock it goes on with is the one under which no notice is typed, so none can begin before the prompt is counted below.
    if sup.notice_typing(id) {
        drop(sup);
        let until = std::time::Instant::now() + NOTICE_WAIT;
        sup = loop {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let now = ctx.sup();
            if !now.notice_typing(id) {
                break now;
            }
            if std::time::Instant::now() >= until {
                return Err(crate::spawn::StartupRefusal::NotReady.error(id));
            }
        };
    }
    // ADR-0145: in a terminal agent's startup window the prompt waits for its ready screen: typed and entered by the startup
    // rule now, or refused (`agent.blocked`, `reason`) with nothing entered. `person_input` only for a prompt that is typed.
    check(&sup)?;
    match sup.startup_gate(id) {
        crate::supervisor::StartupGate::Open => {}
        crate::supervisor::StartupGate::Busy => {
            return Err(crate::spawn::StartupRefusal::NotReady.error(id));
        }
        crate::supervisor::StartupGate::Gated => {
            drop(sup);
            return crate::spawn::deliver_at_startup(
                &ctx.supervisor,
                id,
                text,
                || person_writes(ctx, id),
                || person_input(ctx, id),
            )
            .map(|()| ok_empty())
            .map_err(|r| {
                // The images' paths stand in its box, so the images are the agent's.
                *given = matches!(r, crate::spawn::StartupRefusal::Typed);
                r.error(id)
            });
        }
    }
    let control = sup
        .terminal(id)
        .and_then(|h| h.input_handle().ok())
        .ok_or_else(|| Error::new(ErrorCode::AgentNotFound).with("agent_id", id.as_str()))?;
    // The write happens after the supervisor lock is let go (seen with WrongStack: text and Enter must be two writes), and so
    // does the word to the mesh that a person typed. It runs on the terminal's input line, after any prompt or paste before
    // it: a program that is not reading would otherwise hold this call until it reads (macOS's input queue takes about
    // 1 KiB). The call waits at most 3 s for the box to let the text go; a program that ends first shows as ended. A line already
    // full (a program that does not read, sent to again and again) refuses it at once with nothing queued.
    // t-18075: never type behind words somebody left in the box. Checked under the supervisor lock before `prompt_typing_begin`,
    // `person_input`, `queued`, and `*given = true`, and re-checked under `InputLine::writer` right before writing.
    let seen_draft = sup
        .check_box_for_prompt(id, text)
        .map_err(|()| crate::spawn::StartupRefusal::BoxNotEmpty.error(id))?;
    // ADR-0147 (verification 3): counted, under the same lock as the check above, until its Enter was written, so no notice begins
    // and lands after the person's Enter (or in the box with the text).
    sup.prompt_typing_begin(id);
    drop(sup);
    let typing = PromptTyping(Arc::clone(&ctx.supervisor), id.clone());
    let entered = Arc::new(std::sync::OnceLock::new());
    let start = Arc::new(crate::terminal::PromptStart::new());
    let (typed, done, start_job) = (text.to_owned(), Arc::clone(&entered), Arc::clone(&start));
    // Only the time moves before the queued write: Enter may end the program before enqueue returns.
    // Keep the existing after-enqueue count and inbox wake below.
    person_writes(ctx, id);
    let waiting = control
        .then_cancellable(text.len(), move |c| {
            let _ = done.set(typing.type_in(c, &typed, seen_draft, Some(start_job.as_ref())));
        })
        .map_err(|e| match e {
            crate::terminal::LineError::Full => line_full(),
            crate::terminal::LineError::NoThread(_) => {
                Error::new(ErrorCode::AgentNotFound).with("agent_id", id.as_str())
            }
        })?;
    person_input(ctx, id);
    queued();
    // t-17908: "sent" only when the box did not keep the text. The node goes on looking after one that stands there.
    use crate::spawn::StartupRefusal;
    use crate::supervisor::left_prompt::{ask_the_box, BoxAnswer};
    let refusal = match ask_the_box(&ctx.supervisor, id, text, &entered) {
        BoxAnswer::Went => None,
        BoxAnswer::Stands => Some(StartupRefusal::Typed),
        BoxAnswer::Draft => Some(StartupRefusal::BoxNotEmpty),
        BoxAnswer::Gone => Some(StartupRefusal::Gone),
        // Still behind an earlier write the program does not read: taken off the line, so it never lands after its sender heard that
        // it was not sent. One whose write began is on its way into the box, unless we stop it before it starts writing.
        BoxAnswer::Untyped if waiting.cancel() => Some(StartupRefusal::NotReady),
        BoxAnswer::Untyped if start.try_give_up() => Some(StartupRefusal::NotReady),
        BoxAnswer::Untyped if start.is_draft() => Some(StartupRefusal::BoxNotEmpty),
        BoxAnswer::Untyped => Some(StartupRefusal::Typed),
    };
    // Once typed, the images' paths are the agent's, also when the text waits in its box.
    *given = matches!(refusal, None | Some(StartupRefusal::Typed));
    refusal.map_or_else(|| Ok(ok_empty()), |r| Err(r.error(id)))
}
