import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import { Menu, type MenuItem } from '../layout/Menu';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { foldProjectId } from '../terminal/typingGrant';
import { projectNames, roomKey } from '../net/chatRooms';
import { draftBusy, registerReloadDraft, takeReloadDraft } from '../net/reloadDrafts';
import { postBytes, postErrorKey, TEAM_CHAT_MAX_BYTES, useTeamChatPostAccess } from '../net/teamChatPost';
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
const newKey = (): string => (globalThis.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`);

/** `room` (the Team chat place's chosen room, t-4360): its Everyone is the target until the person picks another or starts typing, which
 *  pins the target, so a draft is never sent where it was not written (another room chosen meanwhile, an agent gone). A room no running
 *  agent offers a target for gets no composer: it never falls back to another project. */
// t-6063: `folded` (the phone's message screen) draws one line, Reply to the sender, until it is opened; a draft keeps it open.
export function TeamChatComposer({ fleet, room, place = 'sidebar', replyToAgentId, replyNonce, folded }: { fleet: readonly AgentTileModel[]; room?: { projectId: string }; place?: 'sidebar' | 'chat'; replyToAgentId?: string; replyNonce?: number; folded?: { open: boolean; onOpen: () => void } }) {
  const access = useTeamChatPostAccess();
  const groups = useMemo(() => recipients(fleet), [fleet]);
  const roles = useAgentRoles();
  const all = groups.flatMap((g) => g.options);
  const [to, setTo] = useState('');
  const [body, setBody] = useState('');
  const [state, setState] = useState<{ busy: boolean; said?: string; error?: boolean }>({ busy: false });
  const draftKey = useRef(newKey());
  const busyRef = useRef(false);
  const genRef = useRef(0);
  // The target the first keystroke pinned (not the person's own pick): free again once the draft is sent.
  const pinnedByTyping = useRef(false);
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  const id = useId();
  const everyone = room ? all.find((r) => r.agentId === '' && foldProjectId(r.projectId) === foldProjectId(room.projectId)) : undefined;
  const replyTarget = replyToAgentId ? all.find((r) => r.agentId === replyToAgentId) : undefined;
  const latestReplyTarget = useRef(replyTarget);
  latestReplyTarget.current = replyTarget;
  useEffect(() => {
    if (!replyNonce) return;
    pinnedByTyping.current = false;
    setTo(latestReplyTarget.current ? keyOf(latestReplyTarget.current) : '');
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
  useEffect(() => {
    if (!enabled || latest.current.body) return;
    const saved = takeReloadDraft(reloadKey) as { body?: unknown; to?: unknown; requestKey?: unknown; pinned?: unknown } | undefined;
    if (!saved || typeof saved.body !== 'string' || typeof saved.to !== 'string' || !saved.to
      || typeof saved.requestKey !== 'string' || typeof saved.pinned !== 'boolean') return;
    setBody(saved.body);
    setTo(saved.to);
    draftKey.current = saved.requestKey;
    pinnedByTyping.current = saved.pinned;
  }, [enabled, reloadKey]);
  useEffect(() => registerReloadDraft(reloadKey, () => {
    const draft = latest.current;
    if (draft.busy) return draftBusy;
    if (draft.body && draft.to) return { body: draft.body, to: draft.to, requestKey: draftKey.current, pinned: pinnedByTyping.current };
  }), [reloadKey]);
  if (!access || all.length === 0 || (room && !everyone)) return null;
  // A picked or pinned target that is no longer offered sends nowhere until the person picks again (never the first project's instead).
  const picked = to === '' ? undefined : all.find((r) => keyOf(r) === to);
  const chosen = to === '' ? everyone ?? replyTarget ?? all[0]! : picked;
  const bytes = postBytes(body);
  const tooLong = bytes > TEAM_CHAT_MAX_BYTES;
  const canSend = !state.busy && bytes > 0 && !tooLong && chosen !== undefined;
  if (folded && !folded.open && body === '' && !state.busy) {
    return <button type="button" className="team-composer-bar" onClick={folded.onOpen} data-team-composer-bar>
      <Icon name="chat" className="size-4 flex-none text-muted" />
      <span className="min-w-0 truncate">{replyTarget ? t('team-chat-reply-to', { name: replyTarget.label }) : t('team-chat-post-placeholder')}</span>
    </button>;
  }
  // A changed draft is a new post: it gets a new key.
  const edit = (f: () => void) => { f(); draftKey.current = newKey(); setState({ busy: false }); };
  const send = async () => {
    if (busyRef.current || !canSend || !chosen) return;
    busyRef.current = true;
    const gen = ++genRef.current;
    setState({ busy: true });
    try {
      const posted = await access.post(chosen.projectId, chosen.agentId, body.trim(), draftKey.current);
      if (genRef.current !== gen) return;
      setBody('');
      draftKey.current = newKey();
      if (pinnedByTyping.current) { pinnedByTyping.current = false; setTo(''); }
      setState({ busy: false, said: posted.delivered === 0 ? t('team-chat-post-nobody') : t('team-chat-post-sent', { count: posted.delivered }) });
    } catch (e) {
      if (genRef.current !== gen) return;
      const err = e as { code?: string; params?: Record<string, string> } | undefined;
      setState({ busy: false, error: true, said: t(postErrorKey(err?.code ?? '', err?.params)) });
    } finally {
      if (genRef.current === gen) busyRef.current = false;
    }
  };
  return <form className="team-composer" aria-label={t('team-chat-post-label')} onSubmit={(e) => { e.preventDefault(); void send(); }}>
    {/* t-4240: the window's own menu, as "All projects ▾" in the Agents list (keyboard included), not the browser's select; each
        project's name heads its group. */}
    <div className="team-composer__to">
      <span className="team-composer__label" aria-hidden>{t('team-chat-post-to')}</span>
      <Menu label={chosen ? `${t('team-chat-post-to')}: ${chosen.label}` : t('team-chat-post-to')} align="start" disabled={state.busy} className="team-composer__pick kit-btn kit-btn--sm"
        items={() => groups.flatMap((g): MenuItem[] => g.options.map((r, i) => ({
          label: r.label, hint: roleWords(roles.get(r.agentId)?.role, roles.get(r.agentId)?.away), checked: chosen !== undefined && keyOf(r) === keyOf(chosen), run: () => edit(() => { pinnedByTyping.current = false; setTo(keyOf(r)); }),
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
        {tooLong ? t('team-chat-post-too-long') : !chosen ? t('team-chat-post-gone') : state.said ?? t('team-chat-post-hint')}
      </span>
      <button type="submit" className="kit-btn kit-btn--sm kit-btn--primary" disabled={!canSend}>{t('team-chat-post-send')}</button>
    </div>
  </form>;
}
