import { useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { type AgentTileModel, endedWithError } from '../model';
import type { ChatSource } from '../net/chat';
import { keepsDraft } from '../components/PromptBox';
import { visible } from '../net/hidden';
import { hasPromptDraft, onDraftMoved, savedPromptKeys } from '../net/reloadDrafts';
import { drafts } from '../plugins/drafts';
import * as Dialog from '../components/kit/Dialog';
import { shownState, Mark } from '../components/StateBadge';
import { type Action, type Limit, type Placement, type Workspace, reduce, tryLayout } from './engine';
import { bindOf, MAX_PANES, panesOf, type Pane } from './tree';
import { agentOf, type Bindings } from './streams';
import { errorText } from './LayoutMenu';

export interface Blocked { action: Action; limit: Limit; more?: number }

export function requestedAgent(action: Action) {
  if (action.type === 'open') return action.agent;
  if (action.type === 'reopen') return bindOf(action.pane);
  if (action.type === 'split' || action.type === 'show') return action.bind && 'agent' in action.bind ? action.bind.agent : undefined;
}

// Whether a person closed a pane or its agent left, the split's target may be gone.
// Bring the requested pane forward even if it started as a background project tab.
export function retryInRoom(ws: Workspace, action: Action) {
  const retry = action.type === 'split' && ws.focus && !panesOf(ws.layout.root).some(p => p.id === action.pane)
    ? { ...action, pane: ws.focus }
    : action.type === 'open' ? { ...action, background: false } : action;
  const next = tryLayout(ws, retry);
  if (!next.limit && next.ws !== ws) return next;
}

function requestName(action: Action, label: (id: string) => string, find: (id: string) => AgentTileModel | undefined) {
  if (action.type === 'open') return visible(find(action.agent)?.name ?? action.agent);
  if (action.type === 'split' || action.type === 'show' || action.type === 'reopen') {
    const target = action.type === 'reopen' ? action.pane : action;
    const name = target.bind && 'agent' in target.bind ? find(target.bind.agent)?.name : undefined;
    const panel = target.panel ?? 'empty';
    return name ? visible(panel === 'agent' ? name : t('layout-tool-of', { what: label(panel), name })) : label(panel);
  }
  return t('layout-menu');
}

interface Props {
  cachedChat?: (id: string) => ChatSource | undefined;
  blocked: Blocked;
  ws: Workspace;
  recent: readonly string[];
  bindings: Bindings;
  fleet: readonly AgentTileModel[];
  waiting: ReadonlySet<string>;
  label: (panel: string) => string;
  cancel: () => void;
  choose: (id: string, next: Workspace, instead?: Placement) => void;
}

export function PaneLimit({ cachedChat, blocked, ws, recent, bindings, fleet, waiting, label, cancel, choose }: Props) {
  const cancelButton = useRef<HTMLButtonElement>(null);
  const find = (id: string) => fleet.find(a => a.id === id);
  const name = requestName(blocked.action, label, find);
  const full = blocked.limit === 'too-many' && blocked.action.type !== 'replace';
  const panes = panesOf(ws.layout.root).sort((a, b) => recent.indexOf(a.id) - recent.indexOf(b.id));
  const owner = (p: Pane) => agentOf(p, bindings);
  const [saved] = useState(savedPromptKeys);
  const hasDraft = (id: string) => {
    // Older hidden chats may still hold a draft beyond the reload allowance. Never create a chat to check.
    const chat = cachedChat?.(id);
    return !!chat && keepsDraft(chat, id) || drafts.holdsText(id) || hasPromptDraft(id, saved);
  };
  const snapshot = () => panes.map(p => { const id = owner(p); return id && hasDraft(id) ? '1' : '0'; }).join('');
  const held = useSyncExternalStore(onDraftMoved, snapshot, snapshot);
  const choices = panes.map((p, i) => {
    const id = owner(p);
    const agent = id ? find(id) : undefined;
    const busy = agent?.state === 'needs-you' || !!id && waiting.has(id);
    return { p, id, agent, busy, draft: held[i] === '1' };
  });
  // The agent keeps its terminal and conversation. Other views (including plugins and editors)
  // can own local edits the window cannot inspect. Leave those to an explicit choice.
  const first = choices.find(({ p, draft, busy }) => !draft && !busy &&
    (p.panel === 'agent' || p.panel === 'terminal' || p.panel === 'conversation' || p.panel === 'empty'));
  function close(row: typeof choices[number], automatic = false) {
    // The row is an explicit choice. Its agent keeps the draft or waiting question when the view goes.
    if (automatic && (row.busy || row.draft || (row.id && hasDraft(row.id)))) return;
    const less = reduce(ws, { type: 'close', pane: row.p.id });
    if (less === ws) return;
    const next = retryInRoom(less, blocked.action);
    if (next) choose(row.p.id, next.ws, next.instead);
  }
  return (
    <Dialog.Root open onOpenChange={open => { if (!open) cancel(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content data-pane-limit="" onOpenAutoFocus={e => { e.preventDefault(); cancelButton.current?.focus(); }}
          className="fixed left-1/2 top-1/2 z-50 flex max-h-[85vh] w-[min(36rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col gap-3 rounded-l border border-line bg-surface-1 p-5 text-ink shadow-card">
          <Dialog.Title className="m-0 text-base font-semibold">{full ? t('layout-limit-title', { max: MAX_PANES }) : t('layout-menu')}</Dialog.Title>
          <Dialog.Description className="m-0 break-words text-sm text-muted">{full ? t('layout-limit-explain', { name }) : errorText(blocked.limit)}</Dialog.Description>
          {!!blocked.more && <p className="m-0 text-sm text-muted">{t('layout-limit-more', { count: blocked.more })}</p>}
          {full && <>
            <div className="text-xs font-medium text-muted">{t('layout-limit-order')}</div>
            <ol className="m-0 min-h-0 list-none overflow-y-auto rounded-m border border-line p-0">
              {choices.map(row => {
                const { p, agent, id, busy, draft } = row;
                const state = agent && shownState(agent);
                const title = visible(agent?.name ?? bindOf(p) ?? label(p.panel));
                return <li key={p.id} data-room-pane={p.id} data-room-agent={id} className="flex items-center gap-3 border-b border-line px-3 py-2 last:border-b-0">
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium" title={title}><bdi>{title}</bdi></div>
                    <div className="flex items-center gap-1.5 text-xs text-muted">
                      {state && agent && <><span aria-hidden className="size-3 shrink-0"><Mark state={state.state} failed={endedWithError(agent)} /></span>{state.word ?? t(endedWithError(agent) ? 'fleet-failed' : `state-${state.state}`)}</>}
                      {agent && p.panel !== 'agent' && <span className="truncate">· {label(p.panel)}</span>}
                      {draft && <span>· {t('layout-limit-draft')}</span>}
                      {busy && state?.state !== 'needs-you' && <span>{t('state-needs-you')}</span>}
                    </div>
                  </div>
                  {first === row && <span className="ide-chip text-xs">{t('layout-limit-first')}</span>}
                  <button type="button" className="button py-1" aria-label={t('layout-limit-close', { name: title })} onClick={() => close(row)}>{t('layout-close')}</button>
                </li>;
              })}
            </ol>
          </>}
          <div className="flex flex-wrap items-center justify-end gap-2">
            <button type="button" ref={cancelButton} className="button" onClick={cancel}>{t('layout-cancel')}</button>
            {full && !first && <p role="status" className="m-0 text-sm text-muted">{t('layout-limit-protected')}</p>}
            {full && first && <button key={first.p.id} type="button" data-room-oldest="" className="button button--primary max-w-full" onClick={() => close(first, true)}>
              <span className="truncate">{t('layout-limit-oldest')}</span>
            </button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
