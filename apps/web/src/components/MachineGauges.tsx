import type { CSSProperties, ReactNode } from 'react';
import { t } from '../i18n';
import { bytesLabel, diskLevel, type DiskAlert, type DiskFigures, type MachineFigures, type MachineModel } from '../net/view';
import { visible } from '../net/hidden';
import { Callout } from './kit';
import { Icon } from './Icon';
import { ago } from '../net/time';

// ADR-0136: a machine's CPU, memory and every disk, as its node last reported them: a row of words and a bar each. A disk that runs low
// takes the needs-you colour, a critical one the danger colour, and says so in words too (colour is never the only sign). An offline
// machine's figures are its last ones, with when they were measured. Nothing when the machine reports none (an older node, or a platform
// without a reader yet).
// A part of a whole in whole percent: never 0 for something that is there, never over 100.
export const share = (part: number, whole: number) => (whole > 0 ? Math.min(100, Math.max(part > 0 ? 1 : 0, Math.round((part / whole) * 100))) : 0);
export function MachineGauges({ figures, online, now }: { figures?: MachineFigures; online: boolean; now: number }) {
  if (!figures) return <p className="machine-gauges__none">{t('machine-figures-none')}</p>;
  const memUsed = Math.max(0, figures.memTotal - figures.memAvailable);
  const cpu = Math.round(figures.cpuBusy / 10);
  const bar = (percent: number, label: string, tone = '') => (
    <div className={`machine-meter__bar${tone ? ` machine-meter__bar--${tone}` : ''}`} role="img" aria-label={label}>
      <span style={{ '--share': `${percent}%` } as CSSProperties} />
    </div>
  );
  return (
    <div className="machine-gauges" data-machine-gauges>
      {figures.cpuCount > 0 && <div className="machine-meter">
        <div className="machine-meter__row"><span>{t('machine-cpu')}</span><span>{t('machine-cpu-value', { percent: cpu, count: figures.cpuCount })}</span></div>
        {bar(cpu, t('machine-cpu-label', { percent: cpu }))}
      </div>}
      {figures.memTotal > 0 && <div className="machine-meter">
        <div className="machine-meter__row"><span>{t('machine-ram')}</span><span>{t('machine-of', { used: bytesLabel(memUsed), total: bytesLabel(figures.memTotal) })}</span></div>
        {bar(share(memUsed, figures.memTotal), t('machine-ram-label', { percent: share(memUsed, figures.memTotal) }))}
      </div>}
      {figures.disks.map((d) => {
        const level = diskLevel(d);
        const used = share(d.total - d.free, d.total);
        return (
          <div key={d.mount} className="machine-meter" data-disk-level={level}>
            <div className="machine-meter__row">
              <span className="min-w-0 truncate"><bdi className="font-mono">{d.mount}</bdi>{d.workspaces && figures.workspaces > 0 ? ` · ${t('machine-disk-workspaces', { size: bytesLabel(figures.workspaces) })}` : ''}</span>
              <span className={level === 'critical' ? 'text-danger' : level === 'low' ? 'text-needs-you' : undefined}>
                {t(level === 'ok' ? 'machine-disk-free' : level === 'low' ? 'machine-disk-low' : 'machine-disk-critical', { free: bytesLabel(d.free) || '0 B', total: bytesLabel(d.total) })}
              </span>
            </div>
            {bar(used, t('machine-disk-label', { mount: d.mount, percent: used }), level === 'ok' ? '' : level)}
          </div>
        );
      })}
      {!online && figures.atMs > 0 && <p className="machine-gauges__when">{t('machine-figures-when', { when: ago(figures.atMs, now) })}</p>}
    </div>
  );
}

// ADR-0136: disks of online machines that run low, at the top of Home's "Needs you": the machine, the disk, what is free of its size,
// and where to look (the machine's card). Nothing when every disk has room. The node already cleans up the workspaces it made and
// refuses new ones below its minimum; this says what it cannot free on its own.
export function DiskAlertsBlock({ alerts }: { alerts: readonly DiskAlert[] }) {
  if (alerts.length === 0) return null;
  const critical = alerts.some((a) => a.level === 'critical');
  return (
    <div data-disk-alerts>
      <Callout tone={critical ? 'danger' : 'needs'} icon="warn" title={t('disk-alerts-title', { count: alerts.length })}>
        <ul className="m-0 grid list-none gap-1 p-0">
          {alerts.map((a) => (
            <li key={`${a.machine}\u0000${a.mount}`}>
              <a className="link" href={`#/machines/${encodeURIComponent(a.machine)}`}>{a.machineName}</a>
              {' · '}<bdi className="font-mono">{a.mount}</bdi>{' · '}
              <span className={a.level === 'critical' ? 'text-danger' : 'text-needs-you'}>{t('disk-alerts-free', { free: bytesLabel(a.free) || '0 B', total: bytesLabel(a.total) })}</span>
            </li>
          ))}
        </ul>
        <p className="m-0 mt-1 text-xs text-muted">{t('disk-alerts-hint')}</p>
      </Callout>
    </div>
  );
}

// t-4241: the window shell's Home says a low disk as one quiet line below the agents, not as the first card (the request is Home's first
// thing): the warning sign in the level's colour, then each machine (a link to its card), disk and what is free; the hint is its tooltip.
export function DiskAlertsLine({ alerts }: { alerts: readonly DiskAlert[] }) {
  if (alerts.length === 0) return null;
  const critical = alerts.some((a) => a.level === 'critical');
  return (
    <p className="m-0 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-muted" title={t('disk-alerts-hint')} data-disk-line={critical ? 'critical' : 'low'}>
      <Icon name="warn" className={`size-3.5 flex-none ${critical ? 'text-danger' : 'text-needs-you'}`} />
      <span>{t('disk-alerts-title', { count: alerts.length })}:</span>
      {alerts.map((a, i) => (
        <span key={`${a.machine}\u0000${a.mount}`}>
          <a className="link" href={`#/machines/${encodeURIComponent(a.machine)}`}>{a.machineName}</a>
          {' · '}<bdi className="font-mono">{a.mount}</bdi>{' · '}{t('disk-alerts-free', { free: bytesLabel(a.free) || '0 B', total: bytesLabel(a.total) })}{i < alerts.length - 1 ? ';' : ''}
        </span>
      ))}
    </p>
  );
}

// The one disk a glance names: the one that runs lowest (critical, then low), else the one holding the workspaces, else the fullest.
const RANK = { critical: 2, low: 1, ok: 0 } as const;
export function glanceDisk(disks: readonly DiskFigures[]): DiskFigures | undefined {
  const full = (d: DiskFigures) => (d.total > 0 ? (d.total - d.free) / d.total : 0);
  return [...disks].sort((a, b) => RANK[diskLevel(b)] - RANK[diskLevel(a)] || Number(b.workspaces) - Number(a.workspaces) || full(b) - full(a))[0];
}

/** A machine's figures as a glance draws them: CPU busy and memory used in percent, and the disk it names, with its level. */
export interface Glance { cpu?: number; ram?: number; disk?: { mount: string; used: number; free: number; total: number; level: 'ok' | 'low' | 'critical' } }
export function glanceOf(f: MachineFigures): Glance {
  const d = glanceDisk(f.disks);
  return {
    cpu: f.cpuCount > 0 ? Math.round(f.cpuBusy / 10) : undefined,
    ram: f.memTotal > 0 ? share(Math.max(0, f.memTotal - f.memAvailable), f.memTotal) : undefined,
    disk: d && { mount: d.mount, used: share(d.total - d.free, d.total), free: d.free, total: d.total, level: diskLevel(d) },
  };
}

// The Usage panel's Machines section: every machine, online first, one row each with CPU, memory and its fullest disk at a glance (the
// machines page has the full gauges; a row opens its machine there). A low disk takes the needs-you colour, a critical one the danger
// colour, and says so in words too. An offline machine's last figures are muted, with when they were measured.
export function MachinesGlance({ machines, now }: { machines: readonly MachineModel[]; now: number }) {
  if (machines.length === 0) return null;
  const list = [...machines].sort((a, b) => Number(b.online) - Number(a.online));
  return <section className="grid gap-1.5" aria-label={t('usage-machines')} data-machines-glance>
    <h3 className="panel-section-title">{t('usage-machines')}</h3>
    <ul className="m-0 grid list-none divide-y divide-line p-0">
      {list.map((m) => <li key={m.id}><GlanceRow m={m} now={now} /></li>)}
    </ul>
  </section>;
}

function GlanceRow({ m, now }: { m: MachineModel; now: number }) {
  const g = m.machine && glanceOf(m.machine);
  const away = !m.online;
  const meter = (label: string, value: ReactNode, percent: number | undefined, aria: string, tone = '', title?: string) => (
    <div className="machine-glance__meter" title={title}>
      <span className="machine-glance__value"><span className="text-muted">{label}</span> <span className={`${typeof value === 'string' ? 'whitespace-nowrap ' : ''}${!tone || away ? '' : tone === 'low' ? 'text-needs-you' : 'text-danger'}`.trim() || undefined}>{value}</span></span>
      {percent === undefined ? <div className="machine-meter__bar" aria-hidden /> : <div className={`machine-meter__bar${tone ? ` machine-meter__bar--${tone}` : ''}`} role="img" aria-label={aria}>
        <span style={{ '--share': `${percent}%` } as CSSProperties} />
      </div>}
    </div>
  );
  const d = g?.disk;
  return <a className="machine-glance" href={`#/machines/${encodeURIComponent(m.id)}`} data-online={m.online} data-machine-glance={m.id}>
    <span className="machine-glance__head">
      <span aria-hidden className={`size-1.5 flex-none rounded-full ${m.online ? 'bg-finished' : 'bg-idle'}`} />
      <span className="min-w-0 flex-1 truncate text-ink">{visible(m.name)}</span>
      {m.online ? <span className="sr-only">{t('machine-online')}</span>
        : <span className="machine-glance__when">{m.machine?.atMs ? t('usage-machine-offline-as-of', { when: ago(m.machine.atMs, now, 'short') }) : t('machine-offline')}</span>}
    </span>
    {!g ? <span className="machine-glance__none">{t('usage-machine-none')}</span> : <div className="machine-glance__meters">
      {meter(t('machine-cpu'), g.cpu === undefined ? '—' : t('usage-machine-percent', { percent: g.cpu }), g.cpu, t('machine-cpu-label', { percent: g.cpu ?? 0 }))}
      {meter(t('usage-machine-ram'), g.ram === undefined ? '—' : t('usage-machine-percent', { percent: g.ram }), g.ram, t('machine-ram-label', { percent: g.ram ?? 0 }), '',
        m.machine && m.machine.memTotal > 0 ? t('machine-of', { used: bytesLabel(Math.max(0, m.machine.memTotal - m.machine.memAvailable)), total: bytesLabel(m.machine.memTotal) }) : undefined)}
      {meter(t('usage-machine-disk'), d ? <>{d.level !== 'ok' && `${t(d.level === 'low' ? 'usage-machine-disk-low' : 'usage-machine-disk-critical')} · `}<span className="whitespace-nowrap">{t('usage-machine-disk-free', { free: bytesLabel(d.free) || '0 B' })}</span></> : '—',
        d?.used, t('machine-disk-label', { mount: d?.mount ?? '', percent: d?.used ?? 0 }), d && d.level !== 'ok' ? d.level : '',
        d ? `${d.mount} · ${t('machine-disk-free', { free: bytesLabel(d.free) || '0 B', total: bytesLabel(d.total) })}` : undefined)}
    </div>}
  </a>;
}
