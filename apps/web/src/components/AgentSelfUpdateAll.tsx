import * as Dialog from '@radix-ui/react-dialog';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { plainText } from '../net/agentKinds';
import type { SelfUpdateFinished } from '../net/agentSelfUpdate';
import { checkStatus, collectPlans, runMachine, runnable, type FleetActions, type FleetMachine, type FleetRow, type Refusal, type RowState } from '../net/agentSelfUpdateAll';
import { NpmFix, selfUpdateEnded } from './AgentSelfUpdate';
import { Icon } from './Icon';
import { Button } from './kit';
import { isolated } from './pairChoice';

/** How long the window waits for a machine to say how a run ended: the node's own limit (600 s) and a minute more. */
export const ANSWER_WAIT_MS = 660_000;

const agentOf = (r: FleetRow) => r.kinds.map((k) => plainText(k.name || k.kind, 40)).join(' · ');

// ADR-0166 item 6, t-5518 (1): "Update all agents" on one machine or several. Each machine's plans are asked one after another and shown
// before anything runs; agents whose plans run the same program with the same words are one row. Running agents are left alone unless
// ticked. One press runs them: each plan is asked again and signed just before it starts, a machine runs one at a time, machines run at
// once, and each row says how its run ended. Closing the dialog starts nothing more.
export function SelfUpdateAllDialog({ machines, actions, finished, onClose, answerWaitMs = ANSWER_WAIT_MS }: {
  machines: readonly FleetMachine[];
  actions: FleetActions;
  finished: readonly SelfUpdateFinished[];
  onClose: () => void;
  /** Tests: how long a run's answer is waited for. */
  answerWaitMs?: number;
}) {
  const [allow, setAllow] = useState(false);
  const [rows, setRows] = useState<ReadonlyMap<string, FleetRow[]>>();
  const [states, setStates] = useState<ReadonlyMap<string, RowState>>(new Map());
  const [phase, setPhase] = useState<'review' | 'running' | 'done'>('review');
  const [stopping, setStopping] = useState(false);
  const stop = useRef(false);
  const runningRef = useRef(false);
  const mounted = useRef(true);
  const waiters = useRef(new Map<string, (f: SelfUpdateFinished | undefined) => void>());
  const finishedNow = useRef(finished);
  finishedNow.current = finished;
  useEffect(() => {
    mounted.current = true;
    const pending = waiters.current;
    return () => {
      mounted.current = false;
      stop.current = true;
      runningRef.current = false;
      for (const w of pending.values()) w(undefined);
      pending.clear();
    };
  }, []);
  // The machines' plans, asked again when the choice about running agents changes (the plan's hash names it).
  const latest = useRef(machines);
  latest.current = machines;
  const asked = JSON.stringify(machines.map((m) => [m.id, m.kinds.map((k) => k.kind)]));
  useEffect(() => {
    let live = true;
    setRows(undefined);
    void Promise.all(latest.current.map(async (m) => [m.id, await collectPlans(m, actions, allow, () => live && mounted.current)] as const))
      .then((all) => { if (live && mounted.current) setRows(new Map(all)); });
    return () => { live = false; };
  }, [asked, actions, allow]);
  // A run's end, as the machine records it; a waiter is told at once when the end is already here.
  useEffect(() => {
    for (const f of finished) {
      const key = `${f.node}\n${f.updateId}`;
      const w = waiters.current.get(key);
      if (w) { waiters.current.delete(key); w(f); }
    }
  }, [finished]);
  const waitFor = useCallback((node: string, updateId: string) => new Promise<SelfUpdateFinished | undefined>((resolve) => {
    const done = finishedNow.current.find((f) => f.node === node && f.updateId === updateId);
    if (done) { resolve(done); return; }
    const key = `${node}\n${updateId}`;
    const timer = setTimeout(() => { if (waiters.current.delete(key)) resolve(undefined); }, answerWaitMs);
    waiters.current.set(key, (f) => { clearTimeout(timer); resolve(f); });
  }), [answerWaitMs]);
  const all = rows ? [...rows.values()].flat() : [];
  const [onlyKnown, setOnlyKnown] = useState(false);
  const available = (row: FleetRow) => rowCheck(row, finished).status === 'self-update-available';
  const include = (row: FleetRow) => runnable(row, allow) && (!onlyKnown || available(row));
  const count = all.filter(include).length;
  const hasNewer = all.some(r => runnable(r, allow) && available(r));
  const anyRunning = all.some((r) => r.plan && r.running.length > 0);
  const go = async () => {
    if (!rows || phase !== 'review' || count === 0 || runningRef.current) return;
    runningRef.current = true;
    stop.current = false;
    setPhase('running');
    setStates(new Map(all.filter(include).map((r) => [r.key, { state: 'waiting' } as RowState])));
    const set = (key: string, s: RowState) => { if (mounted.current) setStates((prev) => new Map(prev).set(key, s)); };
    try {
      await Promise.allSettled([...rows].map(([node, list]) =>
        runMachine(node, list.filter(include), actions, allow, waitFor, set, () => stop.current,
          onlyKnown ? r => rowCheck(r, finishedNow.current).status === 'self-update-available' : undefined)));
    } finally {
      runningRef.current = false;
    }
    if (mounted.current) setPhase('done');
  };
  const title = machines.length === 1
    ? t('self-update-all-title-one', { name: isolated(machines[0]!.name) })
    : t('self-update-all-title', { count: machines.length });
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="self-update-all-explain" data-self-update-all
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog install-dialog">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{title}</Dialog.Title>
              <p id="self-update-all-explain" className="muted m-0">{t('self-update-all-explain')}</p>
            </div>
          </div>
          {!rows ? <p className="muted m-0 text-sm" role="status">{t('self-update-all-collecting', { count: machines.length })}</p> : (
            <div className="flex max-h-[60vh] flex-col gap-3 overflow-auto">
              {machines.map((m) => {
                const list = rows.get(m.id) ?? [];
                return (
                  <section key={m.id} className="grid gap-1" aria-label={plainText(m.name, 24)}>
                    {machines.length > 1 && <h4 className="m-0 text-sm font-semibold">{plainText(m.name, 24)}</h4>}
                    {list.length === 0 && <p className="muted m-0 text-sm">{t('self-update-all-machine-none')}</p>}
                    <ul className="m-0 grid list-none gap-2 p-0">
                      {list.map((r) => <Row key={r.key} row={r} finished={finished} allow={allow} state={states.get(r.key)} />)}
                    </ul>
                  </section>
                );
              })}
            </div>
          )}
          {rows && phase === 'review' && (hasNewer || onlyKnown) && (
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={onlyKnown} onChange={(e) => setOnlyKnown(e.target.checked)} />
              {t('self-update-only-known')}
            </label>
          )}
          {rows && phase === 'review' && anyRunning && (
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={allow} onChange={(e) => setAllow(e.target.checked)} />
              {t('self-update-all-allow')}
            </label>
          )}
          {rows && phase === 'review' && count === 0 && <p className="m-0 text-sm" role="status">{t('self-update-all-none')}</p>}
          <div className="flex flex-wrap justify-end gap-2">
            {phase === 'review' && <>
              <Button data-keep onClick={onClose}>{t('self-update-not-now')}</Button>
              <Button variant={hasNewer ? 'primary' : 'secondary'} disabled={!rows || count === 0} onClick={() => void go()}>
                <Icon name="download" className="size-3.5" />{t('self-update-all-go', { count })}
              </Button>
            </>}
            {phase === 'running' && (
              <Button data-keep disabled={stopping} onClick={() => { stop.current = true; setStopping(true); }}>{t('self-update-all-stop')}</Button>
            )}
            {phase === 'done' && <Button data-keep onClick={onClose}>{t('self-update-close')}</Button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Why a row did not or will not run. Before anything runs it is a fact about the machine: muted, or plain where you can fix it
 *  (npm's; amber stays "needs you", ADR-0102). Once a run was asked for, red. npm's case is one line, its commands behind "How to fix". */
function RefusalText({ refusal, agent, ran }: { refusal: Refusal; agent: string; ran: boolean }) {
  const tone = ran ? 'text-danger' : refusal.key === 'self-update-err-npm-scripts' ? 'text-ink' : 'text-muted';
  if (refusal.key === 'self-update-err-npm-scripts') {
    return (
      <div className="grid gap-1">
        <p className={`m-0 text-sm ${tone}`}>{t('self-update-all-npm')}</p>
        <details className="text-sm" data-how-to-fix>
          <summary className="cursor-pointer text-muted">{t('self-update-all-how-to-fix')}</summary>
          <div className="mt-2 grid gap-2">
            <p className="muted m-0 text-sm">{t(refusal.key, { agent, package: plainText(refusal.pkg, 80) })}</p>
            <NpmFix pkg={refusal.pkg} allowed={refusal.allowed} wrap />
          </div>
        </details>
      </div>
    );
  }
  return <p className={`m-0 text-sm ${tone}`}>{t(refusal.key, { agent, package: plainText(refusal.pkg, 80) })}</p>;
}

function rowCheck(row: FleetRow, finished: readonly SelfUpdateFinished[]) {
  let last: SelfUpdateFinished | undefined;
  for (const result of finished) {
    if (result.node === row.node && result.kind === row.plan?.action.kind) last = result;
  }
  const support = row.kinds.find(k => k.kind === row.plan?.action.kind)?.check;
  return { status: checkStatus(support, row.plan?.action.fromVersion, last, row.programHash), version: last?.latest ?? '' };
}

/** One row: the agents, the program's version now, and where its run stands (or why it is left out). */
function Row({ row, allow, state, finished }: { finished: readonly SelfUpdateFinished[]; row: FleetRow; allow: boolean; state: RowState | undefined }) {
  const agent = agentOf(row);
  const from = row.plan?.action.fromVersion ? plainText(row.plan.action.fromVersion, 24) : '';
  const check = rowCheck(row, finished);
  let status: ReactNode;
  if (row.refusal) status = <RefusalText refusal={row.refusal} agent={agent} ran={false} />;
  else if (!state) status = <p className="muted m-0 text-sm">{runnable(row, allow) ? t('self-update-all-version', { version: from || t('self-update-fact-version-unknown') }) : t('self-update-all-running-skip', { count: row.running.length })}</p>;
  else if (state.state === 'waiting') status = <p className="muted m-0 text-sm">{t('self-update-all-waiting')}</p>;
  else if (state.state === 'running') status = <p className="m-0 text-sm" role="status">{from ? t('self-update-all-working-from', { version: from }) : t('self-update-all-working')}</p>;
  else if (state.state === 'done') status = <p className={`m-0 text-sm ${state.finished.code ? 'text-danger' : ''}`} role="status">{selfUpdateEnded(state.finished, agent)}</p>;
  else if (state.state === 'failed') status = <RefusalText refusal={state.refusal} agent={agent} ran />;
  else if (state.state === 'skipped') status = <p className="muted m-0 text-sm">{t('self-update-all-running-skip', { count: state.running })}</p>;
  else status = <p className="muted m-0 text-sm">{t('self-update-all-stopped')}</p>;
  return (
    <li className="grid min-w-0 gap-1 rounded-s border border-line px-3 py-2.5" data-row={row.key.replace('\n', '/')} data-state={state?.state ?? (row.refusal ? 'refused' : 'planned')}>
      <span className="min-w-0 truncate font-medium">{agent}</span>
      {status}
      {!state && row.plan && <span className="text-xs text-muted">{t(check.status, { version: check.version })}</span>}
    </li>
  );
}
