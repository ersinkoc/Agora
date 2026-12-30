import { Fragment, memo, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { t } from '../i18n';
import { useLanguage } from '../useLanguage';
import { levelOf, machineHealth, nextCpuStreak, type CpuStreak, type HealthLevel, type HealthReason, type MachineHealth } from '../net/machineHealth';
import { bytesLabel, type MachineModel } from '../net/view';
import { glanceOf } from '../components/MachineGauges';
import { Icon } from '../components/Icon';
import { ago } from '../net/time';
import { visible } from '../net/hidden';
import { SideHead } from './sideHead';

// #1280: the icon bar's machine health, above its foot. A ring that every online machine's figures (ADR-0136) fill and
// colour: green when all is well, grey for incomplete figures, neutral when memory is high or CPU stays busy, amber only when a disk runs low (ADR-0102), red when a
// disk or the memory is almost full, and the same in words as its name and tooltip (colour is never the only sign). A click shows every machine's gauges in the second area, as a place's list is shown there,
// and leaves the main area as it is: the work in front stays in front (Shell.tsx).
//
// Cost: the summary is a few comparisons per machine when the list of machines changes; the ring is a memo of plain values, so it draws only
// when what it shows changed (a machine reports at most once a minute). Its second area exists only while it is shown. No timer, no
// request.

/** Free space in words; a full disk says 0 B (`bytesLabel` has no word for nothing). */
const freeLabel = (bytes: number) => bytesLabel(bytes) || '0 B';

/** A reason in words, without its machine (a row under the machine's name says it). */
export function reasonText(r: HealthReason): string {
  switch (r.kind) {
    case 'disk-low': return t('machine-health-disk-low', { mount: r.mount, free: freeLabel(r.free) });
    case 'disk-critical': return t('machine-health-disk-critical', { mount: r.mount, free: freeLabel(r.free) });
    case 'ram-high': return t('machine-health-ram-high', { percent: r.percent });
    case 'ram-critical': return t('machine-health-ram-critical', { percent: r.percent });
    case 'cpu-high': return t('machine-health-cpu-high', { percent: r.percent });
  }
}

/** The ring's words: the worst reason and how many more, or whether every online machine reported. */
export function healthSummary(h: MachineHealth): string {
  const [first, ...rest] = h.reasons;
  if (h.level === 'none') return t('machine-health-none');
  if (h.level === 'partial') return t('machine-health-partial');
  if (!first) return t('machine-health-ok');
  const worst = t('machine-health-on', { machine: first.machine, reason: reasonText(first) });
  return rest.length > 0 ? t('machine-health-more', { reason: worst, count: rest.length }) : worst;
}

/** Every online machine's health, worked out when the list of machines changes. The CPU streak moves on from the last one drawn, and is
 *  kept after the draw: a render only reads it, so one that is repeated or thrown away changes nothing. */
export function useMachineHealth(machines: readonly MachineModel[]): MachineHealth {
  const kept = useRef<CpuStreak>(new Map());
  const { streak, health } = useMemo(() => {
    const next = nextCpuStreak(kept.current, machines);
    return { streak: next, health: machineHealth(machines, next) };
  }, [machines]);
  useEffect(() => { kept.current = streak; }, [streak]);
  return health;
}

const R = 8;
const C = 2 * Math.PI * R;

/** The bar's button. `shown`: its second area is the one on screen (as the current place's icon is marked). */
export const HealthRing = memo(function HealthRing({ level, percent, summary, shown, onClick }: {
  level: HealthLevel; percent: number; summary: string; shown: boolean; onClick: () => void;
}) {
  useLanguage();
  const name = t('machine-health-title');
  return (
    <button type="button" className="shell-place shell-place--foot machine-health" data-health={level} aria-label={`${name}: ${summary}`}
      title={`${name}: ${summary}`} aria-pressed={shown} onClick={onClick}>
      <svg className="machine-health__ring size-5" viewBox="0 0 20 20" aria-hidden>
        <circle className="machine-health__track" cx="10" cy="10" r={R} />
        <circle className="machine-health__fill" cx="10" cy="10" r={R} strokeDasharray={C}
          style={{ strokeDashoffset: C * (1 - (level === 'none' ? 0 : percent) / 100) } as CSSProperties} />
      </svg>
      <em aria-hidden>{t('machine-health-short')}</em>
    </button>
  );
});

/** One machine's CPU, memory and fullest disk on one line, each a word, a value and a thin bar (the glance's figures, ADR-0136). The
 *  CPU's and the memory's bars take the tone of their reasons, so the words and the bars never disagree. */
export function MachineHealthMeters({ m, reasons = [] }: { m: MachineModel; reasons?: readonly HealthReason[] }) {
  const g = m.machine && glanceOf(m.machine);
  if (!g) return <span className="text-caption text-muted">{t('usage-machine-none')}</span>;
  const meter = (label: string, percent: number | undefined, tone = '') => percent === undefined ? null :
    <span className="machine-health-meter" data-tone={tone || undefined}>
      <span className="machine-health-meter__words"><span className="text-muted">{label}</span> {t('usage-machine-percent', { percent })}</span>
      <span className="machine-meter__bar" aria-hidden><span style={{ '--share': `${percent}%` } as CSSProperties} /></span>
    </span>;
  return <span className="machine-health-meters">
    {meter(t('machine-cpu'), g.cpu, reasons.some((r) => r.kind === 'cpu-high') ? 'busy' : '')}
    {meter(t('usage-machine-ram'), g.ram, reasons.some((r) => r.kind === 'ram-critical') ? 'critical' : reasons.some((r) => r.kind === 'ram-high') ? 'busy' : '')}
    {g.disk && meter(t('usage-machine-disk'), g.disk.used, g.disk.level === 'ok' ? '' : g.disk.level)}
  </span>;
}

/** A foldable group of machines, as the Agents list's groups are: a head with its name and count, a body of rows. */
export function SideGroup({ id, label, count, open, onFold, children, headless = false }: { id: string; label: string; count: number; open: boolean; onFold: () => void; children: ReactNode; headless?: boolean }) {
  if (count === 0) return null;
  return <section className="ide-group" data-health-group={id}>
    {!headless && <div className="ide-group__head flex items-center">
      <button type="button" className="ide-row min-w-0 flex-1 font-medium" aria-expanded={open} onClick={onFold}>
        <Icon name="chevron" className={`size-3.5 text-muted transition-transform duration-150 ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
        <span className="min-w-0 flex-1 truncate">{label}</span>
        <span className="text-xs font-normal text-muted">{count}</span>
      </button>
    </div>}
    {(open || headless) && <div className="ide-group__body">{children}</div>}
  </section>;
}

/** The second area while the ring is chosen. Machines in four groups so many of them stay readable: those that need a look (worst
 *  first, each with its reasons in words), those that are fine, those without figures, and those offline (folded at first, when last seen). A
 *  row opens its machine in Machines. */
export function HealthSide({ health, machines, now, live, onOpenMachine, inMain = false, renderRow, groups }: {
  health: MachineHealth; machines: readonly MachineModel[]; now: number;
  /** Machines' Health tab (ADR-0024 Amendment C, S3): the same groups in the main area, under the place's head, without the side's head and foot. */
  inMain?: boolean;
  /** The window hears from the hub: without it the figures are the last ones known, said as such, and no machine is marked online. */
  live: boolean;
  onOpenMachine: (id?: string) => void;
  renderRow?: (machine: MachineModel, reasons: readonly HealthReason[]) => ReactNode;
  /** All keeps its group choices with its row disclosure for this window; other Health views keep their local folds. */
  groups?: { folded: ReadonlySet<string>; onFold: (id: string) => void };
}) {
  const [localFolded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['offline']));
  const folded = groups?.folded ?? localFolded;
  const fold = (id: string) => groups ? groups.onFold(id) : setFolded((f) => { const n = new Set(f); if (!n.delete(id)) n.add(id); return n; });
  const byMachine = new Map<string, HealthReason[]>();
  for (const r of health.reasons) byMachine.set(r.machineId, [...(byMachine.get(r.machineId) ?? []), r]);
  const worst = (id: string) => (levelOf(byMachine.get(id) ?? []) === 'critical' ? 0 : 1);
  const byName = (a: MachineModel, b: MachineModel) => a.name.localeCompare(b.name);
  const online = machines.filter((m) => m.online);
  const attention = online.filter((m) => byMachine.has(m.id)).sort((a, b) => worst(a.id) - worst(b.id) || byName(a, b));
  const fine = online.filter((m) => m.machine && !byMachine.has(m.id)).sort(byName);
  const missing = online.filter((m) => !m.machine).sort(byName);
  const offline = machines.filter((m) => !m.online).sort(byName);
  const headless = !!renderRow && fine.length > 0 && fine.length === machines.length;
  const row = (m: MachineModel, body?: ReactNode) => renderRow
    ? <Fragment key={m.id}>{renderRow(m, byMachine.get(m.id) ?? [])}</Fragment> :
    <button key={m.id} type="button" className="ide-card machine-health-row" data-machine-health-row={m.id} onClick={() => onOpenMachine(m.id)}>
      <span className="machine-health-row__name"><span aria-hidden className={`shell-dot ${live && m.online ? 'shell-dot--on' : ''}`} /><b>{visible(m.name)}</b></span>
      {body}
    </button>;
  return <>
    {!inMain && <SideHead labelKey="machine-health-title" />}
    <div className={`machine-health-side${inMain ? ' machine-health-side--main' : ''}`} data-machine-health-side={inMain ? 'main' : ''}>
      {!live ? <p className="m-0 px-1 text-caption text-muted" data-health-stale="">{t('machine-health-stale-note')}</p>
        : health.reasons.length === 0 && <p className="m-0 px-1 text-caption text-muted">{healthSummary(health)}</p>}
      <SideGroup id="attention" label={t('machine-health-group-attention')} count={attention.length} open={!folded.has('attention')} onFold={() => fold('attention')} headless={headless}>
        {attention.map((m) => {
          const reasons = byMachine.get(m.id) ?? [];
          return row(m, <>
            <span className="machine-health-row__reasons">{reasons.map((r, i) => <span key={i} data-kind={r.kind}>{reasonText(r)}</span>)}</span>
            <MachineHealthMeters m={m} reasons={reasons} />
          </>);
        })}
      </SideGroup>
      <SideGroup id="fine" label={t('machine-health-group-fine')} count={fine.length} open={!folded.has('fine')} onFold={() => fold('fine')} headless={headless}>
        {fine.map((m) => row(m, <MachineHealthMeters m={m} />))}
      </SideGroup>
      <SideGroup id="missing" label={t('usage-machine-none')} count={missing.length} open={!folded.has('missing')} onFold={() => fold('missing')} headless={headless}>
        {missing.map((m) => row(m))}
      </SideGroup>
      <SideGroup id="offline" label={t('machine-health-group-offline')} count={offline.length} open={!folded.has('offline')} onFold={() => fold('offline')} headless={headless}>
        {offline.map((m) => row(m, m.lastSeenMs > 0 && <span className="text-caption text-muted" data-last-seen="">{t('machine-last-seen', { when: ago(m.lastSeenMs, now) })}</span>))}
      </SideGroup>
    </div>
    {/* Pinned at the area's foot, as the Agents list's "Add a project" is. */}
    {!inMain && <div className="flex-none border-t border-edge p-1">
      <button type="button" className="ide-row text-muted hover:text-ink" onClick={() => onOpenMachine()} data-machine-health-open=""><Icon name="machine" className="size-3.5" />{t('machine-health-open-machines')}</button>
    </div>}
  </>;
}
