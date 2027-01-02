import { memo, useMemo, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { useLanguage } from '../useLanguage';
import type { AgentTileModel } from '../model';
import { agentTasks } from '../net/agentTasks';
import { badgeText } from '../components/rail';
import { shownState } from '../components/StateBadge';
import { fleetParts, fleetPart, type FleetPart } from '../net/fleet';
import { isolated } from '../components/pairChoice';
import { SegmentedControl } from '../components/kit/SegmentedControl';
import { agoShort } from '../net/time';
import { visible, type BoardModel } from '../net/view';
import { SideGroup } from './MachineHealth';
import { SideHead } from './sideHead';

// t-17929 (the maintainer, 2026-12-30): how many agents work and how many stand idle, at a glance. A ring above Health in the icon bar: its
// parts are the agents that work, stand idle and wait for the person; under it are the two numbers, those that work and those that stand
// idle (with their words where the bar has labels), and its name says every count in words. The parts differ by more than
// colour: a full band, a thin line and a thick band. Amber only for what waits for the person.
// A press lists them in the second area, as Health does, the idle ones first.
//
// Cost: one pass over the fleet when it changes; the ring is a memo of plain values, so it draws only when a count changed. No timer, no
// request.

export type FleetCounts = Record<FleetPart, number>;

/** "4 idle", or "4 idle, 1 of them busy in the background" (t-19505). */
const idleWords = (count: number, background: number) => (background > 0 ? t('fleet-idle-background', { total: count, count: background }) : t('fleet-idle', { count }));

/** The counts in words: "9 working, 4 idle, 1 needs you, 2 away", the ones that are not zero. */
export function fleetWords(c: FleetCounts, background = 0): string {
  return [c.working > 0 && t('shell-status-working', { count: c.working }), c.idle > 0 && idleWords(c.idle, background),
    c.waiting > 0 && t('shell-status-needs', { count: c.waiting }), c.away > 0 && t('count-away', { count: c.away })].filter(Boolean).join(', ');
}

const R = 12;
const C = 2 * Math.PI * R;
const GAP = 2.5;
/** The shortest a part is drawn, so one agent of a hundred is still seen. */
const LEAST = 5;
const PARTS = ['working', 'idle', 'waiting'] as const;

/** Where each part of the ring starts and how long it is, in the circle's own length. */
export function fleetArcs(c: FleetCounts): { part: (typeof PARTS)[number]; at: number; length: number }[] {
  const parts = PARTS.filter((p) => c[p] > 0);
  const total = parts.reduce((n, p) => n + c[p], 0);
  if (parts.length < 2) return parts.map((part) => ({ part, at: 0, length: C }));
  const room = C - parts.length * (GAP + LEAST);
  let at = GAP / 2;
  return parts.map((part) => {
    const length = LEAST + room * (c[part] / total);
    const arc = { part, at, length };
    at += length + GAP;
    return arc;
  });
}

/** The bar's button; nothing while no agent runs. `shown`: its second area is the one on screen. */
export const FleetRing = memo(function FleetRing({ working, idle, waiting, away, background = 0, live, shown, onClick }: FleetCounts & { background?: number; live: boolean; shown: boolean; onClick: () => void }) {
  useLanguage();
  const counts = { working, idle, waiting, away };
  const known = working + idle + waiting;
  if (known + away === 0) return null;
  const said = fleetWords(counts, background), words = live ? said : t('machine-health-stale', { reason: said });
  // Without the word Agents in front: that is the name of the place in the same bar, and two buttons must not share it.
  const name = words;
  // No number where nobody knows one: every agent's machine is away.
  const count = (part: 'working' | 'idle', n: number, words: string) => <span data-part={part} title={words}><b>{known === 0 ? '–' : badgeText(n)}</b><em>{words}</em></span>;
  return (
    <button type="button" className="shell-place shell-place--foot fleet-ring" data-fleet-ring={live ? 'live' : 'stale'} aria-label={name} title={`${name}\n${t('fleet-opens')}`}
      aria-description={t('fleet-opens')} aria-pressed={shown} onClick={onClick}>
      <svg className="fleet-ring__svg" viewBox="0 0 30 30" aria-hidden>
        {known === 0 && <circle className="machine-health__track" cx="15" cy="15" r={R} />}
        {fleetArcs(counts).map((a) => <circle key={a.part} className="fleet-ring__part" data-part={a.part} cx="15" cy="15" r={R} transform="rotate(-90 15 15)"
          strokeDasharray={`${a.length} ${C - a.length}`} strokeDashoffset={-a.at} />)}
      </svg>
      <span className="fleet-ring__counts" aria-hidden>
        {count('working', working, t('shell-status-working', { count: working }))}
        {count('idle', idle, t('fleet-idle', { count: idle }))}
      </span>
    </button>
  );
});

/** What the agent had in hand last, by the boards the window holds. */
function lastTask(boards: readonly BoardModel[] | undefined, a: AgentTileModel): string | undefined {
  const m = agentTasks(boards, a, () => false);
  return (m.now[0] ?? m.judged[0] ?? m.done[0])?.task.title;
}

const byIdleTime = (a: AgentTileModel, b: AgentTileModel) => (a.since ?? Infinity) - (b.since ?? Infinity);

/** The second area while the ring is chosen: the idle agents first, the longest idle at the top, then those that wait for the person, those
 *  that work, and those whose machine is away (folded). `project`: the project that is open in the window, if one is. */
export function FleetSide({ fleet, boards, now, live, project, onOpen }: {
  fleet: readonly AgentTileModel[]; boards: readonly BoardModel[] | undefined; now: number; live: boolean;
  project?: { id: string; name: string }; onOpen: (id: string) => void;
}) {
  const [folded, setFolded] = useState<ReadonlySet<string>>(() => new Set(['away']));
  const [one, setOne] = useState(false);
  const only = one && project ? project.id : undefined;
  const by = useMemo(() => {
    const m: Record<FleetPart, AgentTileModel[]> = { working: [], idle: [], waiting: [], away: [] };
    for (const a of fleet) { const p = (only === undefined || a.projectId === only) && fleetPart(a); if (p) m[p].push(a); }
    m.idle.sort(byIdleTime);
    m.waiting.sort(byIdleTime);
    return m;
  }, [fleet, only]);
  const row = (a: AgentTileModel, time?: ReactNode) => {
    const task = lastTask(boards, a);
    const where = [isolated(a.machine), a.project && isolated(a.project)].filter(Boolean).join(' · ');
    return <button key={a.id} type="button" className="ide-card machine-health-row fleet-row" data-fleet-row={a.id} onClick={() => onOpen(a.id)}>
      <span className="machine-health-row__name"><span aria-hidden className="fleet-row__dot" data-part={fleetPart(a)} /><b dir="auto" className="min-w-0 flex-1 truncate">{visible(a.name)}</b>
        {time && <span className="flex-none text-caption font-normal text-muted">{time}</span>}</span>
      <span className="truncate text-caption text-muted">{where}</span>
      {a.background && <span className="truncate text-caption" data-fleet-background="">{shownState(a).word}</span>}
      {task && <span dir="auto" className="truncate text-caption" title={visible(task)}>{t('fleet-last-task', { task: visible(task) })}</span>}
    </button>;
  };
  const group = (id: FleetPart, label: string, rows: ReactNode) => <SideGroup id={`fleet-${id}`} label={label} count={by[id].length} open={!folded.has(id)}
    onFold={() => setFolded((f) => { const n = new Set(f); if (!n.delete(id)) n.add(id); return n; })}>{rows}</SideGroup>;
  const since = (a: AgentTileModel) => (a.since ? agoShort(a.since, now) : undefined);
  return <>
    <SideHead labelKey="console-agents" />
    <div className="machine-health-side" data-fleet-side="">
      {project && <div data-fleet-which=""><SegmentedControl items={[{ value: 'all', label: t('shell-all-projects') }, { value: 'one', label: visible(project.name) }]} value={one ? 'one' : 'all'}
        onChange={(v) => setOne(v === 'one')} label={t('fleet-which')} /></div>}
      {!live && <p className="m-0 px-1 text-caption text-muted" data-fleet-stale="">{t('machine-health-stale-note')}</p>}
      {by.idle.length === 0 && <p className="m-0 px-1 text-caption text-muted" data-fleet-none-idle="">{t('fleet-none-idle')}</p>}
      {group('idle', t('state-idle'), by.idle.map((a) => row(a, since(a))))}
      {group('waiting', t('state-needs-you'), by.waiting.map((a) => row(a, since(a))))}
      {group('working', t('state-working'), by.working.map((a) => row(a)))}
      {group('away', t('fleet-away'), by.away.map((a) => row(a)))}
    </div>
  </>;
}

/** The fleet's counts, kept while nothing in them changed. */
export const useFleetCounts = (fleet: readonly AgentTileModel[]): FleetCounts => useMemo(() => fleetParts(fleet), [fleet]);
