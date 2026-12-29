import { Fragment, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { sharedRefusal } from '../net/errorText';
import { visible } from '../net/hidden';
import { JOB_CAPABILITY, jobsInOrder, type JobV } from '../net/jobs';
import { cpuWords, memoryWords, staleResources } from '../net/agentResources';
import { agoWords, duration } from '../net/time';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button, ListRow, Popover, StatusMark, Tag } from './kit';
import { elapsedShort } from './sessionChoice';
import { JobActionsContext, type JobActions, type JobAgent } from './jobActions';
import './machineJobs.css';

export { JobActionsContext, type JobActions, type JobAgent };

// ADR-0197 section 3 (t-12005, docs/ux/machine-jobs.md): the heavy jobs a machine runs for its agents, below "Agents on this machine". Only a
// machine whose node offers job.v1 (the owner turned jobs on) draws it. Running first, then waiting by place in line, then the ended ones folded.
// An ended job's output is read on request (JobTailRead) into a popover, as the program's own text (the node keeps a job's tail once it
// ended, so a running job offers none); the owner may cancel a waiting or running job
// (JobCancel, not signed: it only narrows). The row changes when the machine says so, never ahead of it.


const ELAPSED = (ms: number) => elapsedShort(ms) ?? duration(ms);
/** The signals whose meaning the window says in a stopped job's title (agent-272's N3). */
const SIGNAL_WORDS: Record<number, string> = { 9: 'machine-jobs-signal-killed', 15: 'machine-jobs-signal-asked' };

/** The words of a job's state, and the title that says more. */
export function jobStateWords(j: JobV, now: number): { words: string; title?: string } {
  switch (j.state) {
    // Under a minute it says "just now", as the machine's "heard now" does: "0 s" read as stuck (agent-272's N3).
    case 'running': {
      const ran = Math.max(0, now - j.startedMs);
      return { words: ran < 60_000 ? t('machine-jobs-running-now') : t('machine-jobs-running', { time: ELAPSED(ran) }) };
    }
    case 'waiting': {
      const place = (j.position ?? 0) <= 1 ? t('machine-jobs-next') : t('machine-jobs-ahead', { count: (j.position ?? 1) - 1 });
      const why = j.waitsFor === 'exclusive' ? (j.exclusive ? 'exclusive-self' : 'exclusive-other') : j.waitsFor;
      return { words: why ? `${place} · ${t(`machine-jobs-waits-${why}`)}` : place };
    }
    case 'done': {
      const exit = j.exit ?? 0;
      if (exit === 0) return { words: t('machine-jobs-finished') };
      if (exit > 0) return { words: t('machine-jobs-failed', { code: exit }) };
      const said = SIGNAL_WORDS[-exit];
      return { words: t('machine-jobs-signal', { n: -exit }), ...(said ? { title: t(said) } : {}) };
    }
    // Its reason chooses the words; none, or one this window does not know, says all it can be.
    case 'ended': {
      const [words, any] = [t('machine-jobs-not-finished', { reason: j.reason ?? '' }), t('machine-jobs-not-finished', { reason: '' })];
      return { words, ...(words === any ? { title: t('machine-jobs-not-finished-title') } : {}) };
    }
    case 'cancelled': return { words: t('machine-jobs-cancelled') };
  }
}

/** Its mark: the agents' shapes. Only a job that failed by its own exit code is the cross; one that did not finish, was stopped by a
 *  signal or was cancelled is the neutral dashed ring, since those are often not the job's fault (agent-272's N2). */
const markOf = (j: JobV) => (j.state === 'running' ? 'working' : j.state === 'waiting' ? 'idle' : j.state === 'done' && j.exit === 0 ? 'finished' : 'unknown');
const failedOf = (j: JobV) => j.state === 'done' && (j.exit ?? 0) > 0;

/** Its memory, of its cap when it has one: "1.2 GB of 8.0 GB". */
const memoryFact = (j: JobV, bytes: number) => (bytes <= 0 ? '' : j.memoryCapBytes ? t('machine-of', { used: memoryWords(bytes), total: memoryWords(j.memoryCapBytes) }) : memoryWords(bytes));

/** A running job's facts after its state: its share of the machine's processor and its memory now. A zero was not measured (macOS says no
 *  CPU), and an old reading is not drawn. */
const runningFacts = ({ use, ...j }: JobV, now: number) => (!use || staleResources(use, now) ? []
  : [use.cpuPermille > 0 ? t('agent-use-cpu', { value: cpuWords(use.cpuPermille) }) : '', memoryFact(j, use.memoryBytes)].filter(Boolean));

/** An ended job's facts after its state: how long it ran, its peak memory, when it ended. */
function endedFacts(j: JobV, now: number): string[] {
  return [
    j.startedMs > 0 && j.endedMs >= j.startedMs ? ELAPSED(j.endedMs - j.startedMs) : '',
    memoryFact(j, j.memoryPeakBytes),
    j.endedMs > 0 ? agoWords(j.endedMs, now) : '',
  ].filter(Boolean);
}

/** The machines whose ended jobs a person opened, for this page's life (agent-272: remembered per machine, for the session only). */
const endedOpen = new Set<string>();

export function MachineJobs({ m, now, agent, empty = false }: { m: Pick<MachineModel, 'id' | 'online' | 'capabilities' | 'jobs'>; now: number; agent: JobAgent;
  /** Say "No jobs right now" when there are none (a machine's own page); the Machines place's row says nothing. */
  empty?: boolean }) {
  const [open, setOpen] = useState(() => endedOpen.has(m.id));
  if (!m.online || !m.capabilities?.includes(JOB_CAPABILITY)) return null;
  const { running, waiting, ended } = jobsInOrder(m.jobs ?? []);
  if (running.length + waiting.length + ended.length === 0 && !empty) return null;
  const count = [running.length ? t('machine-jobs-count-running', { count: running.length }) : '', waiting.length ? t('machine-jobs-count-waiting', { count: waiting.length }) : ''].filter(Boolean).join(' · ');
  const row = (j: JobV) => <JobRow key={j.id} node={m.id} job={j} now={now} agent={agent} />;
  const fold = () => setOpen((o) => { if (o) endedOpen.delete(m.id); else endedOpen.add(m.id); return !o; });
  return (
    <div className="machine-jobs" data-machine-jobs="">
      <div className="machine-jobs__head"><h4>{t('machine-jobs-title')}</h4>{count && <span className="text-xs text-muted">{count}</span>}</div>
      {running.length + waiting.length + ended.length === 0 ? <p className="m-0 text-xs text-muted">{t('machine-jobs-none')}</p>
        : <>
          {running.length + waiting.length > 0 && <ul className="machine-jobs__list">{running.map(row)}{waiting.map(row)}</ul>}
          {ended.length > 0 && <div>
            {/* The kit's group head (ListGroup's label and count), as a real button that folds the ended jobs. */}
            <button type="button" className="kit-group machine-jobs__fold" aria-expanded={open} data-machine-jobs-ended="" onClick={fold}>
              <span className="kit-group__label">{t('machine-jobs-ended')}</span><span className="kit-count">{ended.length}</span>
              <Icon name="chevron" className={`size-3.5 rtl:rotate-180 ${open ? 'rotate-90!' : ''}`} />
            </button>
            {open && <ul className="machine-jobs__list">{ended.map(row)}</ul>}
          </div>}
        </>}
    </div>
  );
}

export function JobRow({ node, job: j, now, agent, context, readOnly = false }: { node: string; job: JobV; now: number; agent: JobAgent; context?: ReactNode; readOnly?: boolean }) {
  const actions = useContext(JobActionsContext);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string>();
  const keep = useRef<HTMLButtonElement>(null);
  const again = useRef<HTMLButtonElement>(null);
  const back = useRef(false);
  // The question takes the focus on its safe answer; going back from it returns the focus to Cancel.
  useEffect(() => {
    if (asking) keep.current?.focus();
    else if (back.current) { back.current = false; again.current?.focus(); }
  }, [asking]);
  const stopAsking = () => { back.current = true; setAsking(false); };
  const who = agent(j.agentId);
  const name = who?.name ?? visible(j.agentId);
  const kind = t(`machine-jobs-class-${j.jobClass}`);
  const state = jobStateWords(j, now);
  const facts = j.state === 'running' ? runningFacts(j, now) : j.state === 'waiting' ? [] : endedFacts(j, now);
  const active = j.state === 'running' || j.state === 'waiting';
  const cancel = async () => {
    if (!actions.cancel || readOnly) return;
    setBusy(true); setRefused(undefined);
    try { await actions.cancel(node, j.id); setAsking(false); }
    catch (e) {
      const code = (e as { code?: string } | null)?.code;
      setRefused(code === 'job.unknown' ? t('machine-jobs-cancel-gone') : sharedRefusal('machine-jobs-cancel-failed', 'machine-jobs-cancel-failed', e) ?? t('machine-jobs-cancel-failed'));
    } finally { setBusy(false); }
  };
  const agentName = who?.href ? <a className="machine-jobs__agent" href={who.href}>{name}</a>
    : who?.open ? <button type="button" className="machine-jobs__agent" onClick={who.open}>{name}</button>
    : <span className="machine-jobs__agent">{name}</span>;
  // Its button ends the state line, so on a phone a job takes three lines, not four (agent-272's N2); the question replaces it.
  const buttons = !asking && ((!active && actions.tail) || (active && actions.cancel)) ? <span className="machine-jobs__actions">
    {!active && actions.tail && <JobOutput node={node} job={j} name={name} now={now} readOnly={readOnly} />}
    {active && actions.cancel && <Button ref={again} size="sm" className="pointer-coarse:min-h-11" disabled={readOnly} data-job-cancel="" aria-label={t('machine-jobs-cancel-label', { kind, name })}
      onClick={() => { setRefused(undefined); setAsking(true); }}>{t('machine-jobs-cancel')}</Button>}
  </span> : null;
  return (
    <li className="machine-jobs__row" data-job={j.id} data-job-state={j.state} title={j.cpuMs > 0 ? t('machine-jobs-cpu-time', { time: duration(j.cpuMs) }) : undefined}>
      <ListRow leading={<StatusMark state={markOf(j)} failed={failedOf(j)} label={state.words} />}
        label={<>{agentName}<span className="text-muted">{' · '}</span><span className="machine-jobs__kind">{kind}</span></>}
        sub={context || j.note ? <>{context}{j.note && <bdi className="machine-jobs__note" title={j.note}>{j.note}</bdi>}</> : undefined}
        meta={<><span className="machine-jobs__state" title={state.title}>{state.words}
        {/* A line that is full ends between two facts, never inside a figure ("2.4 GB of 8.0 GB"). */}
        {facts.map((fact, i) => <Fragment key={i}>{' · '}<span className="whitespace-nowrap">{fact}</span></Fragment>)}</span>{j.exclusive && <Tag>{t('machine-jobs-alone')}</Tag>}{buttons}</>} />
      {asking
        ? <div role="alertdialog" aria-label={t('machine-jobs-cancel-ask')} className="machine-jobs__confirm flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-s border border-danger/60 bg-surface-2 px-3 py-1.5"
          onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); stopAsking(); } }}>
          <strong className="min-w-0 flex-1 text-xs">{t('machine-jobs-cancel-ask')}</strong>
          <Button ref={keep} size="sm" className="pointer-coarse:min-h-11" onClick={stopAsking}>{t('machine-jobs-cancel-keep')}</Button>
          <Button variant="danger" size="sm" className="pointer-coarse:min-h-11" disabled={busy || readOnly} aria-busy={busy || undefined} data-job-cancel-go="" onClick={() => void cancel()}>{t('machine-jobs-cancel-go')}</Button>
        </div>
        : null}
      {refused && <p role="alert" className="machine-jobs__refused">{refused}</p>}
    </li>
  );
}

function JobOutput({ node, job: j, name, now, readOnly = false }: { node: string; job: JobV; name: string; now: number; readOnly?: boolean }) {
  const { tail } = useContext(JobActionsContext);
  const button = useRef<HTMLButtonElement>(null);
  const loadGen = useRef(0);
  const [open, setOpen] = useState(false);
  const [read, setRead] = useState<{ text: string; cut: boolean; at: number } | { refused: string }>();
  useEffect(() => () => { loadGen.current += 1; }, []);
  const load = async () => {
    if (!tail || readOnly) return;
    const mine = ++loadGen.current;
    try {
      const r = await tail(node, j.id);
      if (mine !== loadGen.current) return;
      setRead({ text: visible(r.tail), cut: r.cut, at: Date.now() });
    } catch (e) {
      if (mine !== loadGen.current) return;
      const code = (e as { code?: string } | null)?.code;
      setRead({ refused: code === 'auth.forbidden' ? t('machine-jobs-output-forbidden') : code === 'job.unknown' ? t('machine-jobs-output-gone') : sharedRefusal('machine-jobs-output-failed', 'machine-jobs-output-failed', e) ?? t('machine-jobs-output-failed') });
    }
  };
  const label = t(`machine-jobs-output-${j.jobClass}`, { name });
  return <>
    <Button ref={button} size="sm" className="pointer-coarse:min-h-11" disabled={readOnly} aria-expanded={open} aria-haspopup="dialog" data-job-output=""
      onClick={() => { if (!open) { setRead(undefined); void load(); } else { loadGen.current += 1; } setOpen((o) => !o); }}>{t('machine-jobs-output')}</Button>
    {open && <Popover anchor={button} label={label} className="machine-jobs__output" data-job-output-panel=""
      onClose={(refocus) => { loadGen.current += 1; setOpen(false); if (refocus) button.current?.focus(); }}>
      <div className="grid gap-2">
        <h3 className="m-0 min-w-0 truncate text-[0.8125rem] font-semibold">{label}</h3>
        {!read ? <p className="m-0 text-xs text-muted" aria-busy="true">{t('machine-jobs-output-reading')}</p>
          : 'refused' in read ? <p role="alert" className="m-0 text-xs">{read.refused}</p>
          : <>
            {read.cut && <p className="m-0 text-xs text-muted">{t('machine-jobs-output-cut')}</p>}
            {read.text ? <pre className="machine-jobs__tail" tabIndex={0} aria-label={t('machine-jobs-output-untrusted')}
              ref={(el) => { if (el) el.scrollTop = el.scrollHeight; }}>{read.text}</pre>
              : <p className="m-0 text-xs text-muted">{t('machine-jobs-output-empty')}</p>}
            <p className="m-0 text-xs text-muted">{t('machine-jobs-output-read', { time: agoWords(read.at, Math.max(now, read.at)) })}</p>
          </>}
      </div>
    </Popover>}
  </>;
}
