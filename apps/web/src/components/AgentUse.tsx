// ADR-0197 section 1, window step 3 (t-11669, docs/ux/agent-resources.md section 4): what a running agent uses, in its pane's head. A quiet
// "12% CPU · 1.2 GB" (the same words as the machine's table and, later, the cards), a button that opens the breakdown behind it: processor,
// memory and the most so far, processes, those left running after the agent, the children that have run longest, and when it was read.
// Absent is absent: no reading draws nothing. A reading older than STALE_MS stays, in italics, with its age in its title.
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { cpusWords, cpuWords, figureWords, memoryWords, staleResources, type AgentResourcesV } from '../net/agentResources';
import { visible } from '../net/hidden';
import { agoWords, duration } from '../net/time';
import { Popover } from './kit/Popover';
import { elapsedShort } from './sessionChoice';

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

export function AgentUseFigure({ name, resources: r, cpuCount, now: given, className = '' }: { name: string; resources?: AgentResourcesV; cpuCount: number; now?: number; className?: string }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const now = useClock(given, !!r);
  if (!r) return null;
  const stale = staleResources(r, now);
  const read = r.atMs > 0 ? t('agent-use-read', { time: agoWords(r.atMs, now) }) : undefined;
  const title = [t('agent-use-figure-title', { value: cpuWords(r.cpuPermille), size: memoryWords(r.memoryBytes) || '0 B' }), cpusWords(r.cpuPermille, cpuCount), stale ? read : undefined].filter(Boolean).join(' · ');
  return <>
    <button ref={button} type="button" className={`${className}${stale ? ' italic' : ''}`} title={title} aria-expanded={open} aria-haspopup="dialog"
      data-agent-use-figure="" data-stale={stale ? '' : undefined} onClick={() => setOpen((o) => !o)}>
      {figureWords(r)}
    </button>
    {open && <Popover anchor={button} label={t('agent-use-breakdown-title', { name })} data-agent-use-breakdown=""
      onClose={(refocus) => { setOpen(false); if (refocus) button.current?.focus(); }}>
      <AgentUseBreakdown name={name} resources={r} cpuCount={cpuCount} now={now} />
    </Popover>}
  </>;
}

export function AgentUseBreakdown({ name, resources: r, cpuCount, now }: { name: string; resources: AgentResourcesV; cpuCount: number; now: number }) {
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
    </dl>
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
