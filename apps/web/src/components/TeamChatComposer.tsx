import { useEffect, useId, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { Menu, type MenuItem } from '../layout/Menu';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { foldProjectId } from '../terminal/typingGrant';
import { projectNames, roomKey } from '../net/chatRooms';
import { draftBusy, draftMoved, draftsCleared, interruptedPosts, onDraftMoved, keepDraft, keptDraft, registerReloadDraft, takeKeptDraft, takeReloadDraft } from '../net/reloadDrafts';
import type { MessageModel } from '../net/view';
import { isOwnPost, useMineVersion, postBytes, postErrorWords, TEAM_CHAT_MAX_BYTES, useTeamChatPostAccess } from '../net/teamChatPost';
import { Icon } from './Icon';
import { roleWords } from './kit/RoleBadge';
import { useAgentRoles } from './useAgentRole';

// t-3741: Team chat's composer. The person writes to everyone in a project or to one of its running agents, chosen beside the field;
// the hub says who may write to whom and hands the text to the agents as information, never as an order. Shown only while the hub offers
// `team_chat.post.v1` to this window (the owner's and members', never a viewer's). The draft keeps one idempotency key until it is sent,
// so sending it again after a lost answer answers the first post instead of writing it twice.

/** One place to write to: everyone in a project (`agentId` empty) or one of its running agents. */
export interface Recipient { projectId: string; agentId: string; label: string }

/** Every project with a running agent this window lists: "Everyone" first, then its agents by name. Two machines may spell one project
 *  differently (case, `.git`); the hub folds the id, so the window groups them as one, under the first id it met and the name Team chat
 *  gives it (`projectNames`, t-4476: the same whatever order the agents came in). */
export function recipients(fleet: readonly AgentTileModel[]): { project: string; projectId: string; options: Recipient[] }[] {
  const byProject = new Map<string, { projectId: string; project: string; agents: AgentTileModel[] }>();
  const names = projectNames(fleet);
  for (const a of fleet) {
    if (a.closed || !a.projectId) continue;
    const key = foldProjectId(a.projectId);
    const p = byProject.get(key) ?? { projectId: a.projectId, project: names.get(roomKey(a.projectId)) || a.projectId, agents: [] };
    p.agents.push(a);
    byProject.set(key, p);
  }
  return [...byProject.values()]
    .sort((a, b) => a.project.localeCompare(b.project))
    .map(({ projectId, ...p }) => ({
      project: p.project, projectId,
      options: [
        { projectId, agentId: '', label: t('team-chat-post-everyone', { project: visible(p.project) }) },
        ...p.agents.sort((a, b) => a.name.localeCompare(b.name)).map((a) => ({ projectId, agentId: a.id, label: visible(a.name) })),
      ],
    }));
}

const keyOf = (r: Recipient) => `${r.projectId}\n${r.agentId}`;
/** F518903: a draft kept while its composer is not drawn, as a reload keeps one. */
type KeptPost = { body: string; to: string; requestKey: string; pinned: boolean };
const keptPost = (v: unknown): KeptPost | undefined => {
  const d = v as Partial<KeptPost> | undefined;
  return d && typeof d.body === 'string' && typeof d.to === 'string' && !!d.to && typeof d.requestKey === 'string' && typeof d.pinned === 'boolean'
    ? { body: d.body, to: d.to, requestKey: d.requestKey, pinned: d.pinned } : undefined;
};
const newKey = (): string => (globalThis.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`);

// History has no retry key. Even the same words to the same target can be an earlier post.
function CheckPosts({ place, messages, targets }: { place: string; messages: readonly MessageModel[]; targets: Recipient[] }) {
  const era = useSyncExternalStore(onDraftMoved, draftsCleared, draftsCleared);
  const [posts, setPosts] = useState<ReturnType<typeof interruptedPosts>>([]);
  useEffect(() => setPosts(interruptedPosts(place)), [place, era]);
  useMineVersion();
  if (!posts.length) return null;
  return <div className="col-span-full max-h-32 overflow-auto text-sm" data-team-check="">
    {posts.map(({ key, to, body }) => {
      const [project, agent] = to.split('\n');
      const target = targets.find(r => keyOf(r) === to);
      const match = messages.some(m => m.person && isOwnPost(m.person) && foldProjectId(m.person.projectId) === foldProjectId(project ?? '')
        && (m.toId ?? '') === agent && m.body === body);
      return <details key={key}>
        <summary className="cursor-pointer text-accent pointer-coarse:min-h-11 pointer-coarse:content-center">{t(match ? 'team-chat-check-match' : 'team-chat-check')}</summary>
        <p className="wrap-anywhere text-muted">{target ? (agent ? visible(project ?? '') + ' · ' : '') + target.label : visible(to.replace('\n', ' '))}</p>
        <p dir="auto" className="select-text whitespace-pre-wrap wrap-anywhere">{body}</p>
        <button type="button" className="kit-btn kit-btn--sm" onClick={() => {
          takeReloadDraft(key);
          setPosts(posts.filter(p => p.key !== key));
        }}>{t('team-chat-check-dismiss')}</button>
      </details>;
    })}
  </div>;
}

/** `room` (the Team chat place's chosen room, t-4360): its Everyone is the target until the person picks another or starts typing, which
 *  pins the target, so a draft is never sent where it was not written (another room chosen meanwhile, an agent gone). A room no running
 *  agent offers a target for gets no composer: it never falls back to another project. */
// t-6063: `folded` (the phone's message screen) draws one line, Reply to the sender, until it is opened; a draft keeps it open.
// t-11057 (agent-272's read): `follow` (All messages, an agent's messages) is the room of the message being read: its Everyone is the target
// until the person picks another, replies or types, like `room`; a message no room offers a target for leaves the target to the person's
// pick, so the composer never writes to a project the person is not reading.
export function TeamChatComposer({ fleet, messages = [], room, follow, place = 'sidebar', replyToAgentId, replyNonce, replySubject, folded }: { fleet: readonly AgentTileModel[]; messages?: readonly MessageModel[]; room?: { projectId: string }; follow?: { projectId?: string }; place?: 'sidebar' | 'chat'; replyToAgentId?: string; replyNonce?: number; replySubject?: string; folded?: { open: boolean; onOpen: () => void } }) {
  const access = useTeamChatPostAccess();
  const groups = useMemo(() => recipients(fleet), [fleet]);
  const roles = useAgentRoles();
  const all = groups.flatMap((g) => g.options);
  const [to, setTo] = useState('');
  const [body, setBody] = useState('');
  const [state, setState] = useState<{ busy: boolean; said?: string; error?: boolean }>({ busy: false });
  // t-11057: Reply aimed the draft at one message's sender: the composer says so, with a way back to the room (or the first target).
  const [replying, setReplying] = useState(false);
  const draftKey = useRef(newKey());
  const busyRef = useRef(false);
  const pending = useRef(new Set<string>());
  const genRef = useRef(0);
  // The target the first keystroke pinned (not the person's own pick): free again once the draft is sent.
  const pinnedByTyping = useRef(false);
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  const id = useId();
  const everyoneOf = (projectId: string | undefined) => (projectId === undefined ? undefined : all.find((r) => r.agentId === '' && foldProjectId(r.projectId) === foldProjectId(projectId)));
  const everyone = room ? everyoneOf(room.projectId) : undefined;
  const followed = !room && follow ? everyoneOf(follow.projectId) : undefined;
  const replyTarget = replyToAgentId ? all.find((r) => r.agentId === replyToAgentId) : undefined;
  const latestReplyTarget = useRef(replyTarget);
  latestReplyTarget.current = replyTarget;
  useEffect(() => {
    if (!replyNonce) return;
    pinnedByTyping.current = false;
    setTo(latestReplyTarget.current ? keyOf(latestReplyTarget.current) : '');
    setReplying(!!latestReplyTarget.current);
    bodyRef.current?.focus();
  }, [replyNonce]);
  const reloadKey = `team-chat:${place}:${room ? foldProjectId(room.projectId) : ''}`;
  const latest = useRef({ body, to, busy: state.busy });
  latest.current = { body, to, busy: state.busy };
  const enabled = !!access && all.length > 0 && (!room || !!everyone);
  const roomKey = room?.projectId ?? '';
  useEffect(() => {
    genRef.current++;
    busyRef.current = false;
    setState((prev) => (prev.busy || prev.said ? { busy: false } : prev));
    return () => { genRef.current++; busyRef.current = false; };
  }, [enabled, roomKey]);
  // F518903: where a draft is kept while this composer is not drawn: by the room of the project it is for (a draft for the blog never
  // shows in another project's room), else by this place's own key.
  const keptKeyOf = useRef((to: string) => to && room ? `team-chat:${place}:${foldProjectId(to.split('\n')[0] ?? '')}` : reloadKey);
  keptKeyOf.current = (to: string) => to && room ? `team-chat:${place}:${foldProjectId(to.split('\n')[0] ?? '')}` : reloadKey;
  const alive = useRef(true);
  // The drafts' forgetting this composer was drawn under: once they were forgotten since (a sign-out, Lock), it keeps nothing more.
  const era = useRef(draftsCleared());
  useEffect(() => {
    alive.current = true;
    era.current = draftsCleared();
    return () => {
      alive.current = false;
      // Not one on its way: its answer settles it (`send`).
      const d = latest.current;
      if (era.current === draftsCleared() && !d.busy && d.body.trim() && d.to) keepDraft(keptKeyOf.current(d.to), { body: d.body, to: d.to, requestKey: draftKey.current, pinned: pinnedByTyping.current } satisfies KeptPost);
    };
  }, []);
  useEffect(() => {
    if (!enabled || latest.current.body) return;
    const saved = keptPost(takeKeptDraft(reloadKey)) ?? keptPost(takeReloadDraft(reloadKey));
    if (!saved) return;
    setBody(saved.body);
    setTo(saved.to);
    draftKey.current = saved.requestKey;
    pinnedByTyping.current = saved.pinned;
  }, [enabled, reloadKey]);
  useEffect(() => registerReloadDraft(reloadKey, () => {
    const draft = latest.current;
    // Changing rooms can clear busy while the original request is still in flight.
    if (draft.busy || pending.current.has(draftKey.current)) return draftBusy;
    if (draft.body && draft.to) return { body: draft.body, to: draft.to, requestKey: draftKey.current, pinned: pinnedByTyping.current };
  }), [reloadKey]);
  if (!access || all.length === 0 || (room && !everyone)) return null;
  // A picked or pinned target that is no longer offered sends nowhere until the person picks again (never the first project's instead).
  const picked = to === '' ? undefined : all.find((r) => keyOf(r) === to);
  const chosen = to === '' ? (follow && !room ? followed : everyone ?? replyTarget ?? all[0]!) : picked;
  const bytes = postBytes(body);
  const tooLong = bytes > TEAM_CHAT_MAX_BYTES;
  const canSend = !state.busy && bytes > 0 && !tooLong && chosen !== undefined;
  const check = <CheckPosts place={place} messages={messages} targets={all} />;
  if (folded && !folded.open && body === '' && !state.busy) {
    return <>{check}<button type="button" className="team-composer-bar" onClick={folded.onOpen} data-team-composer-bar>
      <Icon name="chat" className="size-4 flex-none text-muted" />
      <span className="min-w-0 truncate">{replyTarget ? t('team-chat-reply-to', { name: replyTarget.label }) : t('team-chat-post-placeholder')}</span>
    </button></>;
  }
  // A changed draft is a new post: it gets a new key.
  const edit = (f: () => void) => { f(); draftKey.current = newKey(); setState({ busy: false }); };
  const send = async () => {
    if (busyRef.current || !canSend || !chosen) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setState({ busy: true });
    const sentKey = draftKey.current;
    const sent = { body: body.trim(), to: keyOf(chosen), pinned: pinnedByTyping.current };
    // Keep the original target even if the room changes or the composer unmounts while waiting.
    pending.current.add(sentKey);
    const stop = registerReloadDraft(`team-check:${place}:${sentKey}`, leaving =>
      leaving ? { to: sent.to, body: sent.body, left: true } : draftBusy);
    draftMoved();
    try {
      const posted = await access.post(chosen.projectId, chosen.agentId, body.trim(), sentKey);
      if (genRef.current !== gen) {
        // F518902: another room was chosen while it was on its way (its target stayed pinned, so it went where it was written). A draft not
        // changed since (its key) is the post that went: it leaves the box, or it would read as unsent and, once touched, go twice.
        if (draftKey.current === sentKey) {
          setBody('');
          draftKey.current = newKey();
          if (pinnedByTyping.current || replying) { pinnedByTyping.current = false; setTo(''); }
          setReplying(false);
        }
        // F518903: the box was left after the room changed, and kept with this post in it: it went, so it is not kept.
        const where = keptKeyOf.current(sent.to);
        if (keptPost(keptDraft(where))?.requestKey === sentKey) keepDraft(where, undefined);
        return;
      }
      setBody('');
      draftKey.current = newKey();
      if (pinnedByTyping.current || replying) { pinnedByTyping.current = false; setTo(''); }
      setReplying(false);
      setState({ busy: false, said: posted.delivered === 0 ? t('team-chat-post-nobody') : t('team-chat-post-sent', { count: posted.delivered }) });
    } catch (e) {
      if (genRef.current !== gen) {
        // F518903: the box was left while it was on its way (as F518901): a post that did not go is its draft again, before other words
        // kept there since, with a new key then (it is another post); with its own key when it is what was kept (a retry is the same post).
        if (!alive.current && era.current === draftsCleared()) {
          const where = keptKeyOf.current(sent.to);
          const was = keptPost(keptDraft(where));
          if (!was) keepDraft(where, { ...sent, requestKey: sentKey } satisfies KeptPost);
          else if (was.requestKey !== sentKey && !was.body.trimStart().startsWith(sent.body)) {
            keepDraft(where, { ...was, body: `${sent.body}\n\n${was.body}`, requestKey: newKey() } satisfies KeptPost);
          }
        }
        return;
      }
      const err = e as { code?: string; params?: Record<string, string> } | undefined;
      setState({ busy: false, error: true, said: postErrorWords(err?.code ?? '', err?.params) });
    } finally {
      pending.current.delete(sentKey);
      stop();
      draftMoved();
      if (genRef.current === gen) busyRef.current = false;
    }
  };
  const fallback = everyone ?? (follow && !room ? followed : all[0]);
  const replyShown = replying && picked !== undefined && picked.agentId !== '' && (!fallback || keyOf(fallback) !== keyOf(picked));
  const cancelReply = fallback ? t('team-chat-reply-cancel', { to: fallback.label }) : t('team-chat-close');
  return <form className="team-composer" aria-label={t('team-chat-post-label')} onSubmit={(e) => { e.preventDefault(); void send(); }}>
    {check}
    {replyShown && <div className="team-composer__reply" data-team-reply="">
      <Icon name="chat" className="size-3.5 flex-none text-muted" />
      <span className="min-w-0 flex-1 truncate" title={replySubject}>
        <bdi>{t('team-chat-reply-to', { name: picked.label })}</bdi>{replySubject && <> · <bdi>{replySubject}</bdi></>}
      </span>
      <button type="button" className="ide-iconbtn" disabled={state.busy} data-team-reply-cancel=""
        aria-label={cancelReply} title={cancelReply}
        onClick={() => edit(() => { pinnedByTyping.current = false; setReplying(false); setTo(''); })}>
        <Icon name="close" className="size-3.5" />
      </button>
    </div>}
    {/* t-4240: the window's own menu, as "All projects ▾" in the Agents list (keyboard included), not the browser's select; each
        project's name heads its group. */}
    <div className="team-composer__to">
      <span className="team-composer__label" aria-hidden>{t('team-chat-post-to')}</span>
      <Menu label={chosen ? `${t('team-chat-post-to')}: ${chosen.label}` : t('team-chat-post-to')} align="start" disabled={state.busy} className="team-composer__pick kit-btn kit-btn--sm"
        items={() => groups.flatMap((g): MenuItem[] => g.options.map((r, i) => ({
          label: r.label, hint: roleWords(roles.get(r.agentId)?.role, roles.get(r.agentId)?.away), checked: chosen !== undefined && keyOf(r) === keyOf(chosen), run: () => edit(() => { pinnedByTyping.current = false; setReplying(false); setTo(keyOf(r)); }),
          ...(i === 0 ? { heading: visible(g.project), divider: g !== groups[0] } : {}),
        })))}>
        <span className="min-w-0 truncate" data-team-to>{chosen?.label ?? t('team-chat-post-pick')}</span><Icon name="chevronDown" className="size-3.5 flex-none" />
      </Menu>
    </div>
    <textarea ref={bodyRef} id={`${id}-body`} className="team-composer__body" rows={2} dir="auto" value={body} disabled={state.busy}
      aria-label={t('team-chat-post-body')} placeholder={t('team-chat-post-placeholder')} aria-invalid={tooLong || undefined}
      onChange={(e) => { const text = e.target.value; edit(() => { if (to === '' && chosen && text.trim()) { pinnedByTyping.current = true; setTo(keyOf(chosen)); } setBody(text); }); }}
      onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void send(); } }} />
    <div className="team-composer__foot">
      <span className={`team-composer__said${state.error || tooLong ? ' text-danger' : ''}`} role="status" aria-live="polite">
        {tooLong ? t('team-chat-post-too-long') : !chosen ? t(to === '' ? 'team-chat-post-choose' : 'team-chat-post-gone') : state.said ?? t('team-chat-post-hint')}
      </span>
      <button type="submit" className="kit-btn kit-btn--sm kit-btn--primary" disabled={!canSend}>{t('team-chat-post-send')}</button>
    </div>
  </form>;
}
