import * as Dialog from './kit/Dialog';
import type { AccountRow } from '../net/accounts';
import { SIGN_IN_CARD } from '../net/signIn';
import { matchesModelPick, modelPicks } from '../net/fleet';
import { modelWords } from './ModelChip';
import { ModelPick } from './ModelPick';
import { createContext, useContext, useEffect, useId, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import { sharesName, type AgentTileModel } from '../model';
import { actsFreelyNow, canStartFor, canTake, cannotTakeKey, giveAsk, giveCandidates, offersGive, useGiveSupport, type GiveResult, type GiveTask } from '../net/give';
import { OWNER_MAX, TITLE_MAX, plain } from './boardColumns';
import type { DirectoryInfo, DirectoryListing } from '../net/directory';
import type { MachineModel, ProjectChoice } from '../net/view';
import { Icon } from './Icon';
import { NoAskBadge } from './NoAskBadge';
import { sameProject } from '../terminal/typingGrant';
import { StartAgent, readyName, type KindChoice } from './StartAgent';
import { Callout, StatusPill, Tag } from './kit';
import { shownState } from './StateBadge';
import { anyAgent, defaultPreset, presetStore, startedAsReady, type ReadyPreset } from '../readyAgent/presets';
import { instructionWaiting, readyStarted, useInstructionVersion } from '../readyAgent/instruction';

/** What the ordinary start window needs (ADR-0095 step 3, "start a new one"): the same choices, checks and signed command as "Start an
 *  agent", with `launch` answering the new agent's id (on its machine) or the refusal's locale key. Nothing here starts an agent another way. */
export interface StartForTask {
  projects: readonly ProjectChoice[];
  machines: readonly MachineModel[];
  trust?: { id: string; key: string; fingerprint?: string };
  trustedOn?: (node: string) => boolean | undefined;
  askApproval?: { can: (node: string) => boolean; ask: () => Promise<boolean> };
  loadKinds: (node: string) => Promise<KindChoice[]>;
  // ADR-0134 decision 4 (M3.10): the owner's window only.
  loadAccounts?: (node: string, kind: string) => Promise<AccountRow[]>;
  inspect: (node: string, path: string, createIdentity: boolean) => Promise<DirectoryInfo>;
  list?: (node: string, path: string) => Promise<DirectoryListing>;
  launch: (node: string, info: DirectoryInfo, kind: string, separate: boolean, acceptIdentityChange: boolean, launch: { ids: string[]; confirmed: string[]; settings: [string, string][]; account?: string }) => Promise<{ agentId: string } | { failure: string }>;
}

// ADR-0095 step 2: "Give to an agent". Present only in a window signed in to a hub; the board's cards and the command palette read it to
// know whether to offer the action at all.
export interface GiveApi {
  agents: readonly AgentTileModel[];
  /** Machines connected now; an agent on another one is not offered. */
  online?: ReadonlySet<string>;
  /** A machine needs history support and dispatch references to replace a shared claim. */
  replacementNodes?: ReadonlySet<string>;
  /** ADR-0156 S8b: connected machines whose agents a task on the shared board can be handed on to (they offer every capability in
   *  `TRANSFER_TARGET_CAPABILITIES`). */
  transferNodes?: ReadonlySet<string>;
  machines: readonly { id: string; name: string }[];
  send: (agent: AgentTileModel, task: GiveTask) => Promise<GiveResult>;
  /** The open tasks this agent could be given now (its card's back offers a few, its Tasks view up to `max`). */
  tasksFor?: (agent: AgentTileModel, max?: number) => GiveTask[];
  /** Starting a new agent for the task (a window that can start agents). */
  start?: StartForTask;
}
export function canReplaceOn(give: GiveApi, agent: AgentTileModel, ownerId: string): boolean {
  return agent.id !== ownerId && !!agent.machineId && !!give.replacementNodes?.has(agent.machineId);
}

export const GiveContext = createContext<GiveApi | undefined>(undefined);

/** Whether a Backlog card of `projectId` offers "Give to an agent" now: a hub window, and an agent of the project that may take it or a
 *  window that can start one for it. */
export function useCanGive(projectId: string, writer?: string): boolean {
  const give = useContext(GiveContext);
  useGiveSupport();
  return !!give && !!projectId && ((!!give.start && canStartFor(give.start.projects, give.start.machines, projectId, writer))
    || giveCandidates(give.agents, projectId, give.online, writer).length > 0);
}

// Names in the confirmation are shown in full (only control and direction characters are taken out); this bound only stops a hostile
// name from filling the screen.
const FULL = 256;

const machineName = (a: AgentTileModel, machines: readonly { id: string; name: string }[]) => {
  const m = { id: a.machineId ?? '', name: a.machine };
  return sharesName(m, machines) ? t('machine-name-id', { name: m.name, id: m.id }) : m.name;
};

/** The acts-without-asking sign for an agent that acts without asking now: started so, or switched to a mode or setting that skips approvals. */
function FreeBadge({ agent, nested = true }: { agent: AgentTileModel; nested?: boolean }) {
  return actsFreelyNow(agent) ? <NoAskBadge agent={agent} nested={nested} /> : null;
}

/** One agent in the picker: name, kind, machine, its state, and whether it acts without asking. One button, at least 44 px high. */
export function GiveRow({ agent, depth, machines, onPick }: { agent: AgentTileModel; depth: number; machines: readonly { id: string; name: string }[]; onPick: () => void }) {
  const indent = depth === 0 ? '' : depth === 1 ? 'ms-5' : 'ms-10';
  return (
    <li className={indent} data-agent-id={agent.id}>
      <button type="button" onClick={onPick} className="grid min-h-11 w-full min-w-0 gap-1 rounded-m border border-edge bg-surface-1 px-3 py-2 text-start text-ink transition-colors duration-150 hover:border-line-strong hover:bg-surface-2">
        <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <strong className="min-w-0 break-words text-sm">{plain(agent.name, OWNER_MAX)}</strong>
          {startedAsReady(agent.id) && <Tag>{t('ready-helper')}</Tag>}
          <StatusPill state={shownState(agent).state} label={shownState(agent).short} />
          <FreeBadge agent={agent} />
        </span>
        <span className="min-w-0 break-words text-xs text-muted">
          {depth > 0 && agent.parentId ? t('give-row-helper', { parent: plain(agent.parentName || agent.parentId.slice(agent.parentId.indexOf('/') + 1), OWNER_MAX), kind: plain(agent.kind ?? '', OWNER_MAX), machine: plain(machineName(agent, machines), FULL) }) : t('give-row-detail', { kind: plain(agent.kind ?? '', OWNER_MAX), machine: plain(machineName(agent, machines), FULL) })}
          {modelWords(agent) ? ` · ${modelWords(agent)?.short}` : ''}
        </span>
      </button>
    </li>
  );
}

/** The confirmation: agent, kind, machine and project in full, and that the agent acts without asking when it does. The focus goes to
 *  Back, never to "Give the task": a key held down since the palette or the picker must not send it (repeats are ignored as well). */
export function GiveConfirm({ task, agent, machines, busy, onSend, onBack }: { task: GiveTask; agent: AgentTileModel; machines: readonly { id: string; name: string }[]; busy?: boolean; onSend: () => void; onBack: () => void }) {
  const back = useRef<HTMLButtonElement>(null);
  useEffect(() => { back.current?.focus(); }, []);
  const row = (label: string, value: ReactNode, ltr = false) => (
    <div className="grid min-w-0 gap-0.5 sm:grid-cols-[7rem_minmax(0,1fr)] sm:gap-3">
      <dt className="text-xs text-muted">{label}</dt>
      <dd dir={ltr ? 'ltr' : 'auto'} className="m-0 min-w-0 break-words text-sm text-ink">{value}</dd>
    </div>
  );
  return (
    <div className="grid gap-3" data-give-step="confirm">
      <dl className="m-0 grid gap-2 rounded-m border border-edge bg-surface-1 p-3">
        {row(t('give-field-task'), plain(task.title, TITLE_MAX) || t('board-task-untitled'))}
        {row(t('give-field-agent'), plain(agent.name, FULL))}
        {row(t('give-field-kind'), plain(agent.kind ?? '', FULL))}
        {row(t('give-field-machine'), plain(machineName(agent, machines), FULL))}
        {row(t('give-field-project'), plain(task.project, FULL))}
      </dl>
      {actsFreelyNow(agent) && (
        <p role="note" className="m-0 flex items-start gap-2 rounded-s border border-danger/60 p-3 text-sm text-ink">
          <FreeBadge agent={agent} nested={false} />
          <span>{t('give-confirm-no-ask', { agent: plain(agent.name, FULL) })}</span>
        </p>
      )}
      <p className="muted m-0 text-sm">{t(task.replacement ? 'board-task-reassign-confirm' : 'give-confirm-body')}</p>
      <div className="flex flex-wrap justify-end gap-2">
        <button ref={back} type="button" className="kit-btn min-h-11" disabled={busy} onClick={onBack}>{t('give-back')}</button>
        <button type="button" className="kit-btn kit-btn--primary min-h-11" disabled={busy} onClick={onSend}>{busy ? t('give-sending') : t('give-send')}</button>
      </div>
    </div>
  );
}

/** How long "Sent to …" stands before the window goes. */
export const SENT_SHOWN_MS = 2500;

/** What happened: given now, given and waiting for the turn to end, or why it was not. While the machine waits for the owner's permission
 *  (`grant`) it says so and shows the answer of the command the grant dialog sends again; choosing another agent is not offered then,
 *  since that would be another try while this one may still go through; nor when nobody answered (`give-uncertain`): the agent and the
 *  board say first whether it has the task. */
export function GiveOutcome({ result, agent, fresh, onClose, onBack, onSettled }: { result: GiveResult; agent: AgentTileModel; fresh?: boolean; onClose: () => void; onBack: () => void; onSettled?: (r: GiveResult) => void }) {
  const done = useRef<HTMLButtonElement>(null);
  const said = useId();
  useEffect(() => { done.current?.focus(); }, []);
  // Given, and nothing more to read or decide: it goes by itself (t-19127). One that waits for the agent says so and stays.
  const over = result.ok && !result.queued;
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (!over) return;
    let id = setTimeout(() => close.current(), SENT_SHOWN_MS);
    // A person who moves in the window, with the pointer or the keyboard, is not done with it: the time begins anew. (The pointer that pressed the button rests here anyway.)
    const again = () => { clearTimeout(id); id = setTimeout(() => close.current(), SENT_SHOWN_MS); };
    const box = done.current?.closest('[data-give-dialog]');
    const moves = ['pointermove', 'keydown', 'focusin'] as const;
    for (const move of moves) box?.addEventListener(move, again);
    return () => { clearTimeout(id); for (const move of moves) box?.removeEventListener(move, again); };
  }, [over]);
  const grant = !result.ok ? result.grant : undefined;
  useEffect(() => {
    if (!grant) return;
    let live = true;
    void grant.then((r) => { if (live) onSettled?.(r); });
    return () => { live = false; };
  }, [grant]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="grid gap-3" data-give-step="result">
      {result.ok
        ? <p id={said} role="status" className="m-0 text-sm text-ink">{t(result.queued ? (fresh ? 'give-queued-new' : 'give-queued') : 'give-sent', { agent: plain(agent.name, FULL) })}</p>
        : <p role={grant ? 'status' : 'alert'} className="m-0 text-sm text-ink">{t(result.key, result.args)}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        {!result.ok && !grant && result.key !== 'give-uncertain' && <button type="button" className="kit-btn min-h-11" onClick={onBack}>{t('give-other-agent')}</button>}
        <button ref={done} type="button" aria-describedby={result.ok ? said : undefined} className="kit-btn kit-btn--primary min-h-11" onClick={onClose}>{t('give-done')}</button>
      </div>
    </div>
  );
}

// The confirmation keeps the agent's id, not its tile: what it shows (state, "acts freely") and what is checked at send come from the
// current data, so a change while it is open is shown and an agent that stopped or left the project is not sent to.
// `start`: the ordinary start window, opened for this task; `refusal` is the last thing it refused, shown in the picker when the person
// comes back. `fresh`: the agent was just started from here (it may not be in the live view yet, and may still be starting).
// `ready`: the start window opened for the Helper (ADR-0096), with its kinds, settings and folder rule.
type Step = { at: 'pick'; refusal?: string } | { at: 'start'; refusal?: string; ready?: ReadyPreset } | { at: 'confirm'; agentId: string; busy?: boolean; fresh?: boolean }
  | { at: 'result'; agent: AgentTileModel; result: GiveResult; fresh?: boolean };

// How long the window waits for a started agent to show up before it says so (the binding to that agent stays: it still follows).
export const APPEAR_WAIT_MS = 60_000;

/** Started, and not in the live view yet. After `APPEAR_WAIT_MS` it says the agent has not appeared yet; Back returns to the picker.
 *  `helper`: it is in the view, and Helper's first message has not reached it yet (ADR-0096); it says so, and says when the agent waits
 *  for the person first (a sign-in or a question on its machine), since the message waits for that. */
function WaitingForAgent({ onBack, helper }: { onBack: () => void; helper?: AgentTileModel }) {
  const [late, setLate] = useState(false);
  useEffect(() => { const id = setTimeout(() => setLate(true), APPEAR_WAIT_MS); return () => clearTimeout(id); }, []);
  const words = helper ? (helper.state === 'needs-you' ? 'give-helper-needs-you' : 'give-helper-first-message') : late ? 'give-start-late' : 'give-start-waiting';
  return (
    <div className="grid gap-3" data-give-step="waiting">
      <p role="status" className="m-0 text-sm text-ink">{t(words)}</p>
      <div className="flex justify-end"><button type="button" className="kit-btn min-h-11" onClick={onBack}>{t('give-back')}</button></div>
    </div>
  );
}

/** "Start a new agent for this task": the picker's main action when no agent can take the task, else a quieter one under the list. */
function StartForTaskButton({ main, onClick }: { main: boolean; onClick: () => void }) {
  const id = useId();
  return (
    <button type="button" data-give-start="" onClick={onClick} {...(main ? {} : { 'aria-labelledby': id, 'aria-describedby': `${id}-line` })}
      className={main ? 'kit-btn kit-btn--primary min-h-11 justify-self-start' : 'kit-btn h-auto min-h-11 w-full justify-start border-dashed py-2 text-start whitespace-normal'}>
      <Icon name="plus" className="size-4 shrink-0" />
      {main ? t('give-start-new') : <span className="grid min-w-0 gap-0.5"><span id={id}>{t('give-start-new')}</span><span id={`${id}-line`} className="text-xs font-normal text-muted">{t('give-start-new-line')}</span></span>}
    </button>
  );
}

/** ADR-0096: the Helper, the picker's default target: starts the person's ready agent for this task through the ordinary start window. */
function HelperCard({ preset, onClick }: { preset: ReadyPreset; onClick: () => void }) {
  return (
    <button type="button" data-give-helper={preset.id} onClick={onClick}
      className="grid min-h-11 w-full min-w-0 gap-1 rounded-m border border-line-accent bg-tint-accent px-3 py-2.5 text-start text-ink transition-colors duration-150 hover:border-accent">
      <span className="flex min-w-0 items-center gap-2"><Icon name="plus" className="size-4 shrink-0 text-accent" /><strong className="min-w-0 break-words text-sm">{t('give-helper-start', { name: readyName(preset) })}</strong></span>
      <span className="min-w-0 break-words text-xs text-muted">{t('give-helper-line', { name: readyName(preset) })}</span>
    </button>
  );
}

/** ADR-0096 decision 7: no machine of the project has an agent a Helper could be. It says so in plain words and opens "Add an agent";
 *  nothing is installed or started from here. */
function HelperNone({ preset, onAdd }: { preset: ReadyPreset; onAdd: () => void }) {
  return (
    <div data-give-helper-none="" className="@container">
      <Callout tone="info" icon="terminal" title={t('ready-none-title', { name: readyName(preset) })}
        actions={<button type="button" className="kit-btn kit-btn--primary min-h-11" onClick={onAdd}><Icon name="plus" className="size-4" />{t('ready-add-agent')}</button>}>
        <span className="text-caption text-muted">{t('give-helper-none', { name: readyName(preset) })}</span>
      </Callout>
    </div>
  );
}

/** Whether any connected machine with a folder of the project has an agent installed: `unknown` until they answer (or when none could). */
function useAgentsInstalled(starter: StartForTask | undefined, projectId: string, on: boolean, writer?: string): 'unknown' | 'some' | 'none' {
  const [state, setState] = useState<'unknown' | 'some' | 'none'>('unknown');
  const nodes = on && starter ? [...new Set(starter.projects.filter((p) => sameProject(p.projectId, projectId) && (!writer || p.node === writer)
    && offersGive(p.node) && starter.machines.some((m) => m.id === p.node && m.online)).map((p) => p.node))].slice(0, 8) : [];
  const key = nodes.join('\n');
  useEffect(() => {
    if (!starter || nodes.length === 0) { setState('unknown'); return; }
    let live = true;
    void Promise.allSettled(nodes.map((n) => starter.loadKinds(n))).then((all) => {
      if (!live) return;
      const answered = all.flatMap((r) => (r.status === 'fulfilled' ? [r.value] : []));
      setState(answered.some(anyAgent) ? 'some' : answered.length === all.length ? 'none' : 'unknown');
    });
    return () => { live = false; };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return state;
}

/** The dialog for one task: pick an agent of the task's project, confirm, send. */
export function GiveDialog({ task, give, onClose }: { task: GiveTask; give: GiveApi; onClose: () => void }) {
  useGiveSupport();
  // A task given from an agent's card starts at the confirmation for that agent (Back goes to the picker, as ever).
  const first = (): Step => (task.agentId ? { at: 'confirm', agentId: task.agentId } : { at: 'pick' });
  const [step, setStep] = useState<Step>(first);
  const all = giveCandidates(give.agents, task.projectId, give.online, task.writer).filter(({ agent }) => !task.replacement || canReplaceOn(give, agent, task.replacement.ownerId));
  // ADR-0123: one provider or one model at a time, once the agents that could take it run on more than one. A helper shown without the
  // agent that started it is not indented under nothing.
  const [pick, setPick] = useState<string | undefined>();
  const taskGen = useRef(0);
  const sendBusy = useRef(false);
  useEffect(() => {
    taskGen.current++;
    sendBusy.current = false;
    setStep(first());
    setPick(undefined);
  }, [task.projectId, task.taskId, task.writer, task.replacement, task.agentId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => { taskGen.current++; sendBusy.current = false; }, []);
  const picks = modelPicks(all.map((c) => c.agent));
  const candidates = pick ? all.filter((c) => matchesModelPick(c.agent, pick)).map((c) => ({ ...c, depth: 0 })) : all;
  const offerPick = !!pick || picks.providers.length > 1 || picks.models.length > 1;
  const latest = useRef(give);
  latest.current = give;
  // A key whose press began before the dialog opened (the Enter that chose the palette entry) must not activate the row that has the
  // focus now: a browser clicks a button on Enter's keypress and on Space's keyup, so both are ignored until a key is pressed here.
  const armed = useRef(false);
  const current = (id: string) => latest.current.agents.find((a) => a.id === id);
  const send = async (agentId: string, fresh?: boolean) => {
    if (sendBusy.current) return;
    const agent = current(agentId);
    // Checked again at the moment of sending: it may have stopped, been closed or interrupted, or moved to another project meanwhile.
    if (!agent || (task.replacement && !canReplaceOn(latest.current, agent, task.replacement.ownerId)) || !canTake(agent, task.projectId, latest.current.online, task.writer)) {
      setStep({ at: 'result', agent: agent ?? ({ id: agentId, name: '', machine: '' } as AgentTileModel), result: { ok: false, key: cannotTakeKey(agent, latest.current.online) } });
      return;
    }
    sendBusy.current = true;
    const gen = taskGen.current;
    setStep({ at: 'confirm', agentId, busy: true, fresh });
    try {
      const result = await latest.current.send(agent, task);
      if (taskGen.current !== gen) return;
      setStep({ at: 'result', agent, result, fresh });
    } catch {
      if (taskGen.current !== gen) return;
      setStep({ at: 'result', agent, result: { ok: false, key: 'give-failed' }, fresh });
    } finally {
      if (taskGen.current === gen) sendBusy.current = false;
    }
  };
  // The ordinary start: what it refused stays in its own window (with the trust command and the rest), and is shown again in the picker
  // when the person goes back. Once it started, the same confirmation follows for the new agent; nothing is sent before it.
  const starter = task.replacement ? undefined : give.start;
  // Only where an agent started could be given the task: a connected machine with a folder of the project, not heard to lack tasks.
  const startable = !!starter && canStartFor(starter.projects, starter.machines, task.projectId, task.writer);
  // ADR-0096: the Helper is the default target; its instruction goes first, so the confirmation waits until it was sent.
  const presets = useSyncExternalStore(presetStore.subscribe, presetStore.state, presetStore.state);
  const helper = startable ? defaultPreset(presets) : undefined;
  const installed = useAgentsInstalled(starter, task.projectId, !!helper, task.writer);
  useInstructionVersion();
  const addAgent = () => { onClose(); window.location.hash = '#/device/agents'; };
  if (step.at === 'start' && starter) {
    const ready = step.ready;
    const projects = starter.projects.filter((p) => sameProject(p.projectId, task.projectId) && (!task.writer || p.node === task.writer) && offersGive(p.node));
    return <StartAgent projects={projects} machines={starter.machines.filter((m) => (!task.writer || m.id === task.writer) && offersGive(m.id))} trust={starter.trust} trustedOn={starter.trustedOn} askApproval={starter.askApproval} loadKinds={starter.loadKinds} loadAccounts={starter.loadAccounts} inspect={starter.inspect} list={starter.list}
      forTask={{ projectId: task.projectId, project: plain(task.project, FULL), title: plain(task.title, TITLE_MAX) || t('board-task-untitled') }}
      ready={ready} onAddAgent={addAgent}
      onStart={async (node, info, kind, separate, acceptIdentityChange, launch, first) => {
        const gen = taskGen.current;
        const r = await starter.launch(node, info, kind, separate, acceptIdentityChange, launch);
        if (taskGen.current !== gen) return undefined;
        // t-606 (t-621 F4): the agent waits to be signed in from its card, which this dialog would cover: it closes.
        if ('failure' in r && r.failure === SIGN_IN_CARD) { onClose(); return undefined; }
        if ('failure' in r) { setStep({ at: 'start', refusal: r.failure, ready }); return r.failure; }
        if (ready && r.agentId) readyStarted(`${node}/${r.agentId}`, ready, first);
        // An older machine that does not say which agent it started: back to the picker, where the new agent is listed once it shows up.
        setStep(r.agentId ? { at: 'confirm', agentId: `${node}/${r.agentId}`, fresh: true } : { at: 'pick', refusal: 'give-start-unnamed' });
        return undefined;
      }}
      // The key that closed the start window must not also activate what has the focus in the picker.
      onClose={() => { armed.current = false; setStep((s) => ({ at: 'pick', refusal: s.at === 'start' ? s.refusal : undefined })); }} />;
  }
  const chosen = step.at === 'confirm' ? current(step.agentId) : undefined;
  const title = step.at === 'confirm' && chosen ? t('give-confirm-title', { agent: plain(chosen.name, FULL) }) : t(task.replacement ? 'board-task-reassign' : 'give-title');
  // While the command is on its way the dialog stays: its answer (sent, queued, refused) is only shown here.
  const sending = step.at === 'confirm' && !!step.busy;
  const hold = (e: Event) => { if (sending) e.preventDefault(); };
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !sending) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content aria-describedby={step.at === 'pick' ? 'give-task-title' : undefined} data-give-dialog="" aria-busy={sending || undefined}
          onEscapeKeyDown={hold} onPointerDownOutside={hold} onInteractOutside={hold}
          // A held key repeats: only a fresh press activates a row or a button here, so holding Enter from the palette cannot pick and send.
          onKeyDownCapture={(e) => {
            if (!e.repeat) armed.current = true;
            else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); }
          }}
          onKeyPressCapture={(e) => { if (!armed.current) { e.preventDefault(); e.stopPropagation(); } }}
          onKeyUpCapture={(e) => { if (!armed.current && e.key === ' ') { e.preventDefault(); e.stopPropagation(); } }}
          onKeyDown={(e) => { if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1) e.stopPropagation(); }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(34rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-auto rounded-l border border-line bg-surface-raised p-5 shadow-pop">
          {/* The kit's dialog header: an icon chip and the title. */}
          <div className="flex min-w-0 items-center gap-3"><span aria-hidden className="kit-chip kit-tone-accent"><Icon name="board" className="size-4" /></span>
            <Dialog.Title className="m-0 min-w-0 break-words text-base font-semibold tracking-normal text-ink normal-case">{title}</Dialog.Title></div>
          {step.at === 'pick' && <>
            <p id="give-task-title" dir="auto" className="m-0 break-words rounded-s border border-edge bg-surface-0 p-2.5 text-sm text-ink">{plain(task.title, TITLE_MAX) || t('board-task-untitled')}</p>
            {step.refusal && <p role="alert" data-give-refusal="" className="m-0 rounded-s border border-danger/60 p-2.5 text-sm text-ink">{t(step.refusal)}</p>}
            {/* ADR-0096: the Helper first (the default target), or what is missing for one; then the running agents; then any other agent. */}
            {helper && (installed === 'none' ? <HelperNone preset={helper} onAdd={addAgent} /> : <HelperCard preset={helper} onClick={() => setStep({ at: 'start', ready: helper })} />)}
            {candidates.length === 0 && pick
              ? <><p className="muted m-0 text-sm">{t('fleet-filter-none')}</p><ModelPick value={pick} picks={picks} onChange={setPick} /></>
              : candidates.length === 0
              ? <>
                {!helper && <p className="muted m-0 text-sm">{t(startable ? 'give-none-start' : starter ? 'give-none-plain' : 'give-none', { project: plain(task.project, FULL) })}</p>}
                {startable && installed !== 'none' && <StartForTaskButton main={!helper} onClick={() => setStep({ at: 'start' })} />}
              </>
              : <>
                <p className="muted m-0 text-sm">{t(helper ? 'give-pick-hint-helper' : 'give-pick-hint', { project: plain(task.project, FULL) })}</p>
                {offerPick && <ModelPick value={pick} picks={picks} onChange={setPick} />}
                <ul aria-label={t('give-pick-label')} className="m-0 grid list-none gap-2 p-0">
                  {candidates.map(({ agent, depth }) => <GiveRow key={agent.id} agent={agent} depth={depth} machines={give.machines} onPick={() => setStep({ at: 'confirm', agentId: agent.id })} />)}
                </ul>
                {startable && <StartForTaskButton main={false} onClick={() => setStep({ at: 'start' })} />}
              </>}
            <div className="flex justify-end"><Dialog.Close className="kit-btn min-h-11">{t('give-cancel')}</Dialog.Close></div>
          </>}
          {step.at === 'confirm' && ((!chosen || instructionWaiting(step.agentId)) && step.fresh
            // Started, and not in the live view yet: the confirmation follows as soon as it shows up.
            ? <WaitingForAgent onBack={() => setStep({ at: 'pick' })} helper={chosen} />
            : chosen && (step.busy || ((!task.replacement || canReplaceOn(give, chosen, task.replacement.ownerId)) && canTake(chosen, task.projectId, give.online, task.writer)))
            ? <GiveConfirm task={task} agent={chosen} machines={give.machines} busy={step.busy} onSend={() => void send(step.agentId, step.fresh)} onBack={() => setStep({ at: 'pick' })} />
            : <GiveOutcome result={{ ok: false, key: cannotTakeKey(chosen, give.online) }} agent={chosen ?? ({ id: step.agentId, name: '', machine: '' } as AgentTileModel)} onClose={onClose} onBack={() => setStep({ at: 'pick' })} />)}
          {step.at === 'result' && <GiveOutcome key={step.result.ok ? 'ok' : step.result.key} result={step.result} agent={step.agent} fresh={step.fresh} onClose={onClose} onBack={() => setStep({ at: 'pick' })}
            onSettled={(result) => setStep({ at: 'result', agent: step.agent, result, fresh: step.fresh })} />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** The card's action: opens the dialog for this task. A quiet chip, so a column of cards is not a column of primary buttons; on a touch
 *  screen it grows to the tap size like every chip that acts (app.css). */
export function GiveButton({ task }: { task: GiveTask }) {
  return (
    <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm w-fit -ms-1.5 text-accent" aria-label={t('give-action-label', { title: plain(task.title, TITLE_MAX) || t('board-task-untitled') })}
      onClick={() => giveAsk.ask(task)}>
      {t('give-action')}
    </button>
  );
}
