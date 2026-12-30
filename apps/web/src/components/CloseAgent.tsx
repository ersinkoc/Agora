import * as Dialog from './kit/Dialog';
import { restoreDialogFocus } from './kit/dialogFocus';
import { historyAsk, questionsAsk, searchAsk } from '../net/historyAsk';
import { createContext, memo, useContext, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { useLanguage } from '../useLanguage';
import type { AgentTileModel } from '../model';
import { closeAsk, closeWords, losesWork, useCloseAsk, type CloseAsk } from '../net/closeAgent';
import { RESTART_WAIT_MS, type RestartPlan } from '../net/restartAgent';
import { Menu, type MenuItem } from '../layout/Menu';
import { soundPrefs } from '../net/sounds';
import { canPlaySounds } from './chime';
import { useSoundPrefs } from './SoundSettings';
import { Icon } from './Icon';
import { Button } from './kit';
import { visible } from '../net/hidden';
import { lastReplyAsk } from '../net/lastReply';
import { LastReplyContext } from './LastReply';
import type { Refusal } from '../net/errorText';

// What the window can do to end an agent: `AgentStop` for the agent it is given (undefined when it ended, else the error code). A context, so
// the console, the full-size view and the phone read it without passing it down. Absent without a hub (the gallery and the demo): no control.
export const CloseAgentContext = createContext<((agent: AgentTileModel) => Promise<string | Refusal | undefined>) | undefined>(undefined);

/** Whether this agent can be closed from here: running, and the window can send the command. */
export const useCanClose = (agent: AgentTileModel): boolean => !!useContext(CloseAgentContext) && !agent.closed;

// t-4126: what "Restart…" needs besides the stop: what the agent ran with (asked before the stop, since its conversation is listed as held
// by it only while it runs), and opening the start window with it. Absent where the window cannot start agents: no Restart… there.
export interface RestartAgent {
  prompts?: {
    available: (node: string) => boolean;
    read: (node: string, agentId: string) => Promise<import('../net/directory').PromptDetails>;
    upgrade: (node: string, plan: import('../net/directory').ClosedPlan, replacement: string) => Promise<void>;
  };
  closed?: {
    available: (node: string) => boolean;
    inspect: (node: string, id: string) => Promise<import('../net/directory').ClosedPlan>;
    start: (node: string, plan: import('../net/directory').ClosedPlan, fresh: boolean) => Promise<void>;
  };
  plan: (agent: AgentTileModel) => Promise<RestartPlan | undefined>; open: (plan: RestartPlan) => void }
export const RestartAgentContext = createContext<RestartAgent | undefined>(undefined);

// The agent's menu: "Copy last reply" opens that agent's last reply (ADR-0150, where it can be read); "Close agent" opens the confirm for the agent of that pane. Not "Stop turn" (that one is in the composer and keeps the
// agent). While sounds are on in this browser it also mutes this agent's sounds (remembered here; net/sounds.ts).
export const LeaderActionContext = createContext<((agent: AgentTileModel) => (MenuItem & { roles?: MenuItem }) | undefined) | undefined>(undefined);

type ActionProps = {
  first?: MenuItem[];
  where?: CloseAsk['where'];
  session?: MenuItem;
  onDesign?: (id: string) => void;
  /** The phone has no chat bar, so History opens here. */
  history?: boolean;
  /** The phone's image picker for a terminal that accepts images. */
  images?: () => void;
  /** The phone's unread messages, first in the list and with a dot on the button (t-14604). */
  mail?: MenuItem;
};

export function CloseAgentMenu({ agent, ...actions }: ActionProps & { agent: AgentTileModel }) {
  // Resolve permissions and team actions against the current tile. Usage and resource
  // updates can replace it without changing anything the menu needs.
  const can = useCanClose(agent);
  const reply = !!useContext(LastReplyContext)?.offered(agent);
  const leader = useContext(LeaderActionContext)?.(agent);
  return <AgentActions {...actions} id={agent.id} name={agent.name} closed={agent.closed} can={can} reply={reply} leader={leader} />;
}

const AgentActions = memo(function AgentActions({ id, name, closed, can, reply, leader, where = 'pane', session, onDesign, history, images, mail, first }: ActionProps & {
  id: string; name: string; closed?: boolean; can: boolean; reply: boolean; leader?: MenuItem & { roles?: MenuItem };
}) {
  useLanguage();
  const sounds = useSoundPrefs().on && canPlaySounds() && !closed;
  const muted = useSyncExternalStore(soundPrefs.subscribe, () => soundPrefs.isMuted(id), () => false);
  const items: MenuItem[] = [
    ...(first ?? []),
    ...(mail ? [mail] : []),
    ...(reply ? [{ label: t('last-reply-copy'), icon: 'copy' as const, run: () => lastReplyAsk.ask(id) }] : []),
    ...(history ? [{ label: t('chat-find-open'), icon: 'search' as const, run: () => searchAsk.ask(id) }, { label: t('chat-questions'), icon: 'person' as const, run: () => questionsAsk.ask(id) }, { label: t('chat-browse'), icon: 'history' as const, run: () => historyAsk.ask(id) }] : []),
    ...(images ? [{ label: t('image-send-one'), icon: 'image' as const, run: images }] : []),
    ...(leader ? [leader] : []),
    ...(leader?.roles ? [leader.roles] : []),
    ...(session ? [session] : []),
    ...(onDesign && !closed ? [{ label: t('cards-row-design'), icon: 'idCard' as const, run: () => onDesign(id) }] : []),
    ...(sounds ? [{ label: t('agent-sounds-mute'), checked: muted, divider: reply || !!history || !!images, run: () => soundPrefs.setMuted(id, !muted) }] : []),
    ...(can ? [{ label: t('close-agent'), icon: 'close' as const, danger: true, divider: sounds || reply || !!history || !!images, run: () => closeAsk.ask(id, where) }] : []),
  ];
  if (items.length === 0) return null;
  return <Menu label={[t('agent-actions', { name: visible(name) }), mail?.label].filter(Boolean).join(', ')} items={items}><Icon name="more" />{mail && <span className="ide-iconbtn__dot" aria-hidden />}</Menu>;
});

// One dialog for one ask, even where the agent is drawn twice at once (two panes on the same agent): of the confirms drawn for the ask,
// the first one mounted shows it. Only confirms for the current ask register, so the list is only ever theirs.
const owners: string[] = [];
const ownerSubs = new Set<() => void>();
const ownersChanged = () => { for (const s of [...ownerSubs]) s(); };
const subscribeOwners = (fn: () => void) => { ownerSubs.add(fn); return () => { ownerSubs.delete(fn); }; };
const firstOwner = () => owners[0];
function useFirstToShow(wants: boolean): boolean {
  const me = useId();
  useLayoutEffect(() => {
    if (!wants) return;
    owners.push(me);
    ownersChanged();
    return () => { const at = owners.indexOf(me); if (at >= 0) owners.splice(at, 1); ownersChanged(); };
  }, [wants, me]);
  return useSyncExternalStore(subscribeOwners, firstOwner, firstOwner) === me;
}

// The confirm (audit B15, #1070): the kit's dialog look (a red icon chip, a title that names the agent, what happens, a warning when a
// turn is under way), then Keep it running first, with the focus, and the red Close agent last (ADR-0102). Escape, a click outside and
// Keep all leave the agent running; only the red button closes it. Built from kit parts here: the kit's ConfirmDialog (#1056) has no
// busy or error state. Drawn only where it was asked for, for the agent that was asked for.
// Asked as Restart… (t-4126) it says so: once the stop was sent it waits to see the agent closed, then opens the start window with what the
// agent ran with (a stop that first needs a permission ends there too, once it is allowed); after RESTART_WAIT_MS it says the agent has
// not stopped yet and offers to keep waiting. A failed stop shows its error here and opens nothing.
// The plan a Restart… read before its stop, for the ask that sent the stop (t-4126). Kept here, not in the confirm that showed: a pane draws
// the confirm both in its head card (t-4359) and in the agent view, and the head card is gone once the agent is closed, which is just when
// the plan is wanted. Whichever confirm for that ask sees the agent closed opens the start window, once. A later ask never matches it.
let restartSent: { ask: CloseAsk; plan: RestartPlan } | undefined;
/** F518909: a new session keeps no plan of the session before. */
export function forgetRestartSent(): void { restartSent = undefined; }

export function CloseConfirm({ agent, where }: { agent: AgentTileModel; where: CloseAsk['where'] }) {
  const asked = useCloseAsk();
  // A different place may observe the stop after the original pane disappears.
  if (asked?.id !== agent.id) return null;
  return <ActiveConfirm agent={agent} where={where} asked={asked} />;
}

function ActiveConfirm({ agent, where, asked }: { agent: AgentTileModel; where: CloseAsk['where']; asked: CloseAsk }) {
  const close = useContext(CloseAgentContext);
  const restart = useContext(RestartAgentContext);
  const mine = asked.where === where;
  const again = mine && !!asked?.restart && !!restart;
  const [waiting, setWaiting] = useState<'no' | 'yes' | 'slow'>('no');
  useEffect(() => {
    if (waiting !== 'yes') return;
    const timer = setTimeout(() => setWaiting('slow'), RESTART_WAIT_MS);
    return () => clearTimeout(timer);
  }, [waiting]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | Refusal | undefined>();
  const content = useRef<HTMLDivElement>(null);
  // The same agent can appear in several panes. Remember the actual opener before Radix moves focus.
  const opener = useRef<HTMLElement | null>(null);
  const pane = useRef<HTMLElement | null>(null);
  const goGen = useRef(0);
  const body = `close-body-${useId()}`;
  // Closed meanwhile (here, from another window, or after a permission was given): nothing is left to ask.
  // Restart…: the agent the ask stopped is closed now, so its start window opens (only an ask whose stop was sent has a plan, `restartSent`).
  useEffect(() => {
    if (!agent.closed || asked?.id !== agent.id) return;
    const sent = restartSent?.ask === asked ? restartSent : undefined;
    if (sent) restartSent = undefined;
    const ready = asked.restart ? sent?.plan : undefined;
    closeAsk.cancel();
    if (ready) restart?.open(ready);
  }, [agent.closed, asked?.id, agent.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const busyRef = useRef(false);
  useEffect(() => { if (!mine) { goGen.current++; busyRef.current = false; setBusy(false); setError(undefined); setWaiting('no'); } }, [mine]);
  useEffect(() => () => { goGen.current++; busyRef.current = false; }, []);
  const shows = useFirstToShow(mine && !!close && !agent.closed);
  if (!mine || !close || agent.closed || !shows) return null;
  const go = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = ++goGen.current;
    setBusy(true);
    setError(undefined);
    try {
      if (again) {
        const ask = asked;
        const plan = await restart?.plan(agent).catch(() => undefined);
        if (goGen.current !== gen) return;
        if (!plan || !ask) { setError('agent.not_found'); return; }
        restartSent = { ask, plan };
      }
      const refused = await close(agent);
      const code = typeof refused === 'object' ? refused.code : refused;
      if (goGen.current !== gen) return;
      // A stop that needs a permission first is sent again by its own dialog once allowed, so Restart… still ends in the start window;
      // any other refusal is the end of it.
      // While that permission is asked the confirm waits as after a sent stop (agent-193: a second click would ask a second time).
      if (refused && code) { setError(refused); if (again && code === 'approval.grant_required') setWaiting('yes'); else restartSent = undefined; } else if (again) setWaiting('yes');
      else {
        // The stop reply can arrive before the update that removes the button.
        if (pane.current) opener.current = null;
        closeAsk.cancel();
      }
    } catch {
      if (goGen.current === gen) setError('hub.unreachable');
    } finally {
      if (goGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  // While the window waits for the stop it holds the dialog, as while it sends; once that is slow the person may close it.
  const held = busy || waiting === 'yes';
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !held) closeAsk.cancel(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        {/* Its keys stay in it: Escape closes this dialog only (never the pane, the panel or the list it was opened from, whose React tree
            the portal shares), and a typed letter is never a window shortcut behind it. */}
        <Dialog.Content ref={content} role="alertdialog" aria-describedby={body} data-close-confirm
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            const active = document.activeElement;
            opener.current = active instanceof HTMLElement && active !== document.body ? active : null;
            pane.current = opener.current?.closest<HTMLElement>('[data-pane]') ?? null;
            content.current?.querySelector<HTMLButtonElement>('[data-close-keep]')?.focus();
          }}
          onCloseAutoFocus={(event) => {
            // Restart can already have opened the next dialog.
            if (document.activeElement?.closest('[role="dialog"], [role="alertdialog"]')) { event.preventDefault(); return; }
            restoreDialogFocus(event, () => opener.current, () => {
              if (pane.current?.isConnected) return pane.current;
              const main = document.querySelector<HTMLElement>('main');
              if (main && !main.hasAttribute('tabindex')) {
                main.tabIndex = -1;
                main.addEventListener('blur', () => main.removeAttribute('tabindex'), { once: true });
              }
              return main;
            });
          }}
          onEscapeKeyDown={(e) => { if (held) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (held) e.preventDefault(); }}
          onInteractOutside={(e) => { if (held) e.preventDefault(); }}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(28rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-3 gap-y-1 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
          <span aria-hidden className={`kit-chip ${again ? 'kit-tone-accent' : 'kit-tone-danger'} row-span-2`}><Icon name={again ? 'play' : 'close'} /></span>
          <Dialog.Title className="m-0 min-w-0 break-words text-title font-semibold normal-case tracking-normal text-ink">{t(again ? 'restart-title' : 'close-title', { name: visible(agent.name) })}</Dialog.Title>
          <div id={body} className="col-start-2 m-0 min-w-0 text-muted">
            <p className="m-0">{t(again ? 'restart-body' : 'close-body')}</p>
            {losesWork(agent) && <p className="m-0 mt-1 text-danger" data-close-warning>{t('close-working')}</p>}
            {error && <p role="alert" className="m-0 mt-1 text-danger">{closeWords(error, again, agent.machine || undefined)}</p>}
            {waiting === 'yes' && <p role="status" className="m-0 mt-1" data-restart-waiting>{t('restart-waiting')}</p>}
            {waiting === 'slow' && <p role="alert" className="m-0 mt-1 text-warn" data-restart-slow>{t('restart-slow')}</p>}
          </div>
          <div className="col-span-2 mt-4 dialog-actions flex flex-wrap justify-end gap-2">
            {waiting === 'slow' ? <>
              <Button data-close-keep onClick={() => closeAsk.cancel()}>{t('restart-close')}</Button>
              <Button variant="primary" onClick={() => setWaiting('yes')}>{t('restart-keep-waiting')}</Button>
            </> : <>
              <Button data-close-keep disabled={held} onClick={() => closeAsk.cancel()}>{t('close-keep')}</Button>
              {again
                ? <Button variant="primary" disabled={held} onClick={() => void go()}>{t('restart-go')}</Button>
                : <Button variant="danger" disabled={busy} onClick={() => void go()}><Icon name="close" className="size-3.5" />{t('close-agent')}</Button>}
            </>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
