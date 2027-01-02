import { createContext, useContext, useEffect, useRef, useState, type MouseEvent } from 'react';
import type { agora } from '../gen/agora';
import type { DialogReturnFocus } from './kit/dialogFocus';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { AGENTS_PAUSE_CAPABILITY, CHANGE_CANCEL, CHANGE_STOP_NOW, CHANGE_WAIT_LONGER, canRestart, pausedCount, type PauseRowState, type PauseV } from '../net/agentsPause';
import { refusalSentence, type Outcome } from '../net/errorText';
import type { MachineModel } from '../net/view';
import { visible } from '../net/hidden';
import { Button, ConfirmDialog, Pill, type Tone } from './kit';
import { dialogPart } from './DialogPart';
import { isolated } from './pairChoice';
import { sameProject } from '../terminal/typingGrant';

/** What the person chose in the dialog; the caller adds an id and signs it. */
export interface PauseChoice { projectId: string; message: string; offMessage: string; waitMs: number; afterRestart: number; saveSetting: boolean }

/** What the window asks of a machine (ADR-0210): who would pause, the signed pause, a change of an open one and the signed Resume all. */
export interface PauseActions {
  preview: (node: string, projectId: string) => Promise<agora.v1.AgentsPausePreviewResult.$Properties>;
  pause: (node: string, choice: PauseChoice) => Promise<void>;
  change: (node: string, pauseId: string, kind: number) => Promise<void>;
  resume: (node: string, pauseId: string, projectId: string) => Promise<void>;
}

/** What a project's page needs for a pause of its agents: the machines, and what this window may do there (none: only look). */
export const PauseAccess = createContext<{ machines: readonly MachineModel[]; live: boolean; actions?: PauseActions } | undefined>(undefined);

const MINUTE = 60_000;

/** What a refusal says for all that is asked about a pause. */
export const PAUSE_OUTCOME: Outcome = { general: 'pause-failed', notDone: 'pause-not-done', uncertain: 'pause-uncertain' };

const ROW_KEY: Record<PauseRowState, string> = {
  'wrapping-up': 'pause-row-wrapping-up', ready: 'pause-row-ready', 'needs-you': 'pause-row-needs-you',
  paused: 'pause-row-paused', 'not-stopped': 'pause-row-not-stopped', resumed: 'pause-row-resumed',
};
const ROW_TONE: Record<PauseRowState, Tone> = {
  'wrapping-up': 'working', ready: 'finished', 'needs-you': 'needs', paused: 'plain', 'not-stopped': 'danger', resumed: 'finished',
};

export const nameOf = (agents: readonly AgentTileModel[], id: string): string => {
  const a = agents.find((x) => x.id === id);
  return visible(a?.name ?? id.slice(id.indexOf('/') + 1));
};

/** The time a wait still has, in whole minutes; at least one while the machine has not said that it is over. The end is by the machine's
 * clock, which this window does not know: never more than the longest wait. */
export const minutesLeft = (endsAtMs: number, now: number): number => Math.min(120, Math.max(1, Math.ceil((endsAtMs - now) / MINUTE)));

/** One pause of a machine as it is now: who is ready, the time left, and what the person can do about it. */
export function PausePanel({ machine, pause, agents, now, actions, live = true }: {
  machine: Pick<MachineModel, 'id' | 'name' | 'online'>;
  pause: PauseV;
  agents: readonly AgentTileModel[];
  now: number;
  /** None: this window may only look. */
  actions?: PauseActions;
  live?: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string>();
  const [stopping, setStopping] = useState(false);
  const panel = useRef<HTMLElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const askToStop = (event: MouseEvent<HTMLButtonElement>) => {
    opener.current = event.detail === 0 ? event.currentTarget : null;
    setStopping(true);
  };
  // Only the opener can ask again. Never choose an action from a newer phase.
  const returning = () => opener.current && document.activeElement === document.body;
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  // What was refused was about the phase it was pressed in.
  useEffect(() => { setFailure(undefined); }, [pause.phase]);
  const act = async (what: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setFailure(undefined);
    try { await what(); } catch (e) { if (mounted.current) setFailure(refusalSentence(e, PAUSE_OUTCOME, machine.name)); } finally { if (mounted.current) setBusy(false); }
  };
  const change = (kind: number) => { if (actions) void act(() => actions.change(machine.id, pause.id, kind)); };
  const working = pause.rows.filter((r) => r.state === 'wrapping-up' || r.state === 'needs-you').length;
  const waiting = pausedCount(pause);
  const off = busy || !live || !machine.online;
  const title = pause.phase === 'waiting' ? t('pause-title-waiting', { minutes: minutesLeft(pause.endsAtMs, now) })
    : pause.phase === 'asking' ? t('pause-title-asking', { count: working })
      : pause.phase === 'stopping' ? t('pause-title-stopping')
        : t('pause-title-paused', { count: waiting });
  return <section ref={panel} tabIndex={-1} className="kit-card grid min-w-0 gap-3" data-agents-pause={pause.phase} aria-label={t('pause-section')}>
    <div className="grid min-w-0 gap-1">
      <p role="status" className="m-0 font-semibold text-ink">{title}</p>
      {canRestart(pause) && <p className="m-0" data-pause-restart-now>{t('pause-restart-now')}</p>}
      {pause.phase === 'paused' && waiting < pause.rows.length && pause.rows.some((r) => r.state === 'not-stopped') && <p className="m-0">{t('pause-some-run')}</p>}
      {pause.phase === 'paused' && <p className="muted m-0 text-xs">{t(pause.goOn ? 'pause-goes-on' : 'pause-waits-for-you')}</p>}
      {pause.askedBy && <p className="muted m-0 text-xs" data-pause-asked-by>{t('pause-asked-by', { name: isolated(pause.askedBy) })}</p>}
    </div>
    <ul className="m-0 grid list-none gap-1 p-0">
      {pause.rows.map((r) => <li key={r.agentId} className="flex min-w-0 flex-wrap items-center gap-2" data-pause-row={r.state}>
        <a className="min-w-0 truncate" href={`#/agent/${encodeURIComponent(r.agentId)}`}>{nameOf(agents, r.agentId)}</a>
        <Pill tone={ROW_TONE[r.state]}>{t(ROW_KEY[r.state])}</Pill>
        {r.state === 'paused' && r.code && <span className="text-xs text-muted">{refusalSentence({ code: r.code }, { general: 'pause-row-not-back', notDone: 'pause-row-not-back', uncertain: 'pause-row-not-back' })}</span>}
      </li>)}
    </ul>
    {failure && <p role="alert" className="m-0 text-danger">{failure}</p>}
    {actions && <div className="flex flex-wrap gap-2">
      {pause.phase === 'asking' && <Button size="sm" variant="primary" disabled={off} onClick={() => change(CHANGE_WAIT_LONGER)}>{t('pause-wait-longer')}</Button>}
      {pause.phase === 'waiting' && <Button size="sm" disabled={off} onClick={askToStop}>{t('pause-stop-now')}</Button>}
      {pause.phase === 'asking' && <Button size="sm" variant="danger-ghost" disabled={off} onClick={askToStop}>{t('pause-stop-anyway')}</Button>}
      {(pause.phase === 'waiting' || pause.phase === 'asking') && <Button size="sm" variant="ghost" disabled={off} onClick={() => change(CHANGE_CANCEL)}>{t('pause-cancel')}</Button>}
      {pause.phase === 'paused' && waiting > 0 && <Button size="sm" variant="primary" disabled={off}
        onClick={() => { void act(() => actions.resume(machine.id, pause.id, pause.projectId)); }}>{t('pause-resume-all')}</Button>}
    </div>}
    {stopping && <ConfirmDialog open icon="history" title={t('pause-stop-title')} body={t('pause-stop-explain', { count: working })} cancel={t('pause-stop-keep')} confirm={t('pause-stop-confirm')}
      returnFocus={() => returning() ? opener.current : null} fallbackFocus={() => returning() ? panel.current : null}
      onCancel={() => setStopping(false)} onConfirm={() => { opener.current = null; setStopping(false); change(CHANGE_STOP_NOW); }} />}
  </section>;
}

/** What the dialog takes: the machine, and one project's agents there (none: every agent of the machine). */
export type PauseDialogProps = DialogReturnFocus & {
  machine: Pick<MachineModel, 'id' | 'name' | 'os' | 'online' | 'hubLocal'>; agents: readonly AgentTileModel[]; actions: PauseActions;
  project?: { id: string; name: string }; onClose: () => void;
};
// Asked for before a restart only, so it is not part of the window's first load.
export const PauseAgentsDialog = dialogPart(() => import('./PauseAgentsDialog'), ({ project, machine, onClose, returnFocus, fallbackFocus }: PauseDialogProps) => ({
  title: project ? t('pause-dialog-title-project', { project: isolated(project.name), name: isolated(machine.name) }) : t('pause-dialog-title', { name: isolated(machine.name) }),
  close: onClose, returnFocus, fallbackFocus, words: t('pause-not-asked'),
}));

/** A project's page: its open pauses, one for each machine, and pausing its agents on each machine where some run. */
export function ProjectPauses({ project, name, agents, now }: { project: string; name: string; agents: readonly AgentTileModel[]; now: number }) {
  const access = useContext(PauseAccess);
  const [asking, setAsking] = useState<{ machine: string; project: string; opener: HTMLElement }>();
  if (!access) return null;
  const { machines, actions, live } = access;
  const mine = (id: string) => id !== '' && sameProject(id, project);
  const open = machines.flatMap((m) => (m.pauses ?? []).filter((p) => mine(p.projectId)).map((p) => ({ m, p })));
  // The project as its agents there spell it. A machine with a pause of its own of this project is not asked a second time.
  const there = actions && live ? machines.flatMap((m) => {
    const id = m.online && m.capabilities?.includes(AGENTS_PAUSE_CAPABILITY) && !open.some((x) => x.m.id === m.id)
      ? agents.find((a) => a.machineId === m.id && !a.closed && a.projectId !== undefined && mine(a.projectId))?.projectId : undefined;
    return id === undefined ? [] : [{ m, id }];
  }) : [];
  const chosen = asking && machines.find((m) => m.id === asking.machine);
  if (open.length === 0 && there.length === 0 && !asking) return null;
  return <div className="grid min-w-0 gap-3" data-project-pauses="">
    {open.map(({ m, p }) => <div key={`${m.id}/${p.id}`} className="grid min-w-0 gap-1">
      <p className="m-0 text-sm text-muted">{visible(m.name)}</p>
      <PausePanel machine={m} pause={p} agents={agents} now={now} actions={actions} live={live} />
    </div>)}
    {there.length > 0 && <div className="flex flex-wrap gap-2">
      {there.map(({ m, id }) => <Button key={m.id} size="sm" className="h-auto min-h-7 max-w-full py-1 whitespace-normal wrap-anywhere" data-pause-project={m.id}
        onClick={(e) => setAsking({ machine: m.id, project: id, opener: e.currentTarget })}>{t('pause-project-menu', { name: isolated(m.name) })}</Button>)}
    </div>}
    {asking && chosen && actions && <PauseAgentsDialog machine={chosen} agents={agents} actions={actions} project={{ id: asking.project, name }}
      returnFocus={() => asking.opener} onClose={() => setAsking(undefined)} />}
  </div>;
}
