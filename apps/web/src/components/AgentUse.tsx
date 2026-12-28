// ADR-0197 section 1, window step 3 (t-11669, docs/ux/agent-resources.md section 4): what a running agent uses, in its pane's head. A quiet
// "12% CPU · 1.2 GB" (the same words as the machine's table and, later, the cards), a button that opens the breakdown behind it: processor,
// memory and the most so far, processes, those left running after the agent, the children that have run longest, and when it was read.
// Absent is absent: no reading draws nothing. A reading older than STALE_MS stays, in italics, with its age in its title.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { cpusWords, cpuWords, figureTitle, figureWords, memoryWords, staleResources, type AgentResourcesV } from '../net/agentResources';
import { visible } from '../net/hidden';
import { machinePartHash } from '../net/paletteExtras';
import { agoWords, duration } from '../net/time';
import { CpuStrip } from './CpuStrip';
import { Popover } from './kit/Popover';
import { elapsedShort } from './sessionChoice';

/** The machine's name in the jobs line's words, set apart as its own direction (`bdi`): the words are said around this mark. */
const NAME_MARK = '\u2063';
const aroundName = (words: string, name: string) => { const [pre = '', post = ''] = words.split(NAME_MARK); return <>{pre}<bdi>{name}</bdi>{post}</>; };

/** A child's program name is cut here in the breakdown; its whole name is its title. */
const NAME_SHOWN = 32;

/** The window's clock where the place has none of its own (the agent shown full size): every 10 s, only while a reading is shown. */
function useClock(given: number | undefined, on: boolean): number {
  const [own, setOwn] = useState(() => Date.now());
  useEffect(() => {
    if (given !== undefined || !on) return;
    setOwn(Date.now());
    const timer = setInterval(() => setOwn(Date.now()), 10_000);
    return () => clearInterval(timer);
  }, [given, on]);
  return given ?? own;
}

/** ADR-0197 (t-12005): an agent's jobs running and waiting on its machine, and that machine, for the breakdown's jobs line. */
export interface AgentJobs { running: number; waiting: number; machineId?: string; machine?: string }

export function AgentUseFigure({ name, resources: r, cpuCount, now: given, className = '', jobs, helpers }: { name: string; resources?: AgentResourcesV; cpuCount: number; now?: number; className?: string; jobs?: AgentJobs; helpers?: number }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const now = useClock(given, !!r);
  if (!r) return null;
  const stale = staleResources(r, now);
  const title = figureTitle(r, cpuCount, now);
  return <>
    <button ref={button} type="button" className={`${className}${stale ? ' italic' : ''}`} title={title} aria-expanded={open} aria-haspopup="dialog"
      data-agent-use-figure="" data-stale={stale ? '' : undefined} onClick={() => setOpen((o) => !o)}>
      <span className="truncate">{figureWords(r)}</span>
    </button>
    {open && <Popover anchor={button} label={t('agent-use-breakdown-title', { name })} data-agent-use-breakdown=""
      onClose={(refocus) => { setOpen(false); if (refocus) button.current?.focus(); }}>
      <AgentUseBreakdown name={name} resources={r} cpuCount={cpuCount} now={now} jobs={jobs} helpers={helpers} onLeave={() => setOpen(false)} />
    </Popover>}
  </>;
}

export function AgentUseBreakdown({ name, resources: r, cpuCount, now, jobs, helpers = 0, onLeave }: { name: string; resources: AgentResourcesV; cpuCount: number; now: number; jobs?: AgentJobs;
  /** The agents it started that run now (t-12691). */
  helpers?: number;
  /** The jobs line's link was followed: the popover closes before the window moves. */
  onLeave?: () => void }) {
  const cpus = cpusWords(r.cpuPermille, cpuCount);
  const label = 'text-xs text-muted';
  const value = 'min-w-0 text-[0.8125rem] tabular-nums';
  return <div className="grid gap-2">
    <h3 className="m-0 text-[0.8125rem] font-semibold">{t('agent-use-breakdown-title', { name })}</h3>
    <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] items-baseline gap-x-3 gap-y-1">
      <dt className={label}>{t('agent-use-processor')}</dt>
      <dd className={`${value} m-0`}>{t('agent-use-of-machine', { value: cpuWords(r.cpuPermille) })}{cpus && <span className="text-muted">{` (${cpus})`}</span>}</dd>
      <dt className={label}>{t('agent-use-col-memory')}</dt>
      <dd className={`${value} m-0`}>{memoryWords(r.memoryBytes) || '0 B'}{r.memoryPeakBytes > r.memoryBytes && <span className="text-muted">{` (${t('agent-use-memory-peak', { size: memoryWords(r.memoryPeakBytes) })})`}</span>}</dd>
      <dt className={label}>{t('agent-use-col-processes')}</dt>
      <dd className={`${value} m-0`}>{r.processes}</dd>
      {r.outliving > 0 && <>
        <dt className={label} title={t('agent-use-col-left-title')}>{t('agent-use-col-left')}</dt>
        <dd className={`${value} m-0`}>{r.outliving}</dd>
      </>}
      {/* ADR-0197 (t-12005): its jobs run apart from it, so the figures above leave them out, and the line says so. */}
      {jobs && jobs.running + jobs.waiting > 0 && <>
        <dt className={label}>{t('machine-jobs-title')}</dt>
        <dd className={`${value} m-0`} data-agent-use-jobs="">
          <span title={t('agent-use-jobs-apart-title')}>{t('agent-use-jobs-apart', { list: [jobs.running ? t('machine-jobs-count-running', { count: jobs.running }) : '', jobs.waiting ? t('machine-jobs-count-waiting', { count: jobs.waiting }) : ''].filter(Boolean).join(' · ') })}</span>
          {jobs.machineId && <a className="block w-fit text-xs" data-agent-use-jobs-machine="" href={machinePartHash(jobs.machineId, 'overview')} onClick={onLeave}>
            {aroundName(t('agent-use-jobs-machine', { machine: NAME_MARK }), visible(jobs.machine || jobs.machineId))}</a>}
        </dd>
      </>}
      {/* ADR-0197 section 3 (t-12691): a helper is an agent of its own with its own figure, so the figures above leave it out. */}
      {helpers > 0 && <>
        <dt className={label}>{t('agent-use-helpers')}</dt>
        <dd className={`${value} m-0`} data-agent-use-helpers="" title={t('agent-use-helpers-title')}>{t('agent-use-helpers-count', { count: helpers })}</dd>
      </>}
    </dl>
    <CpuStrip history={r.history} />
    {r.children.length > 0 && <div className="grid gap-1" data-agent-use-children="">
      <h4 className={`m-0 font-normal ${label}`}>{t('agent-use-longest')}</h4>
      <ul className="m-0 grid list-none gap-0.5 p-0">
        {r.children.map((c, i) => {
          const whole = visible(c.name);
          const shown = [...whole].length > NAME_SHOWN ? `${[...whole].slice(0, NAME_SHOWN - 1).join('')}…` : whole;
          return <li key={`${i}:${whole}`} className={`grid grid-cols-[minmax(0,1fr)_auto_auto] items-baseline gap-3 ${value}`}>
            <bdi className="truncate font-mono" title={whole}>{shown}</bdi>
            <span className="text-end text-muted">{c.ageS > 0 ? elapsedShort(c.ageS * 1000) ?? duration(c.ageS * 1000) : ''}</span>
            <span className="text-end">{cpuWords(c.cpuPermille)}</span>
          </li>;
        })}
      </ul>
    </div>}
    {r.atMs > 0 && <p className={`m-0 ${label}`} data-agent-use-read="">{t('agent-use-read', { time: agoWords(r.atMs, now) })}</p>}
  </div>;
}
