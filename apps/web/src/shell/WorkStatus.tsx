// The status bar's work in progress (t-3845, the settings-regroup audit, section 4, point 3): an agent this window started installing,
// and a machine updating that the person asked for, one at a time with "+N" for the rest; a click opens where it was started (Settings'
// Agents section, the machine in Machines). An update the machine started on its own (its `update.auto` policy) is not the person's
// work and is left out; so is anything too old to still be going. A hand-on this window sent shows until it is answered and opens its
// project's Board (t-4140). Words and a dot, as the whole status bar (ADR-0024 Amendment D decision 4).
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { handOnsAt, useHandOns, type HandOnWork } from '../net/handingOn';
import { installsAt, useInstalls, type Install } from '../net/installing';
import type { PlaceId, PlaceProps } from './place';

/** The stages a machine reports while its update is under way (ADR-0019 Amendment A); `done`, `refused`, `put_back` have ended it. */
const UPDATING = new Set(['downloading', 'verifying', 'restarting']);
/** An update stage older than this is no longer shown: the machine did not come back to say how it ended. */
export const UPDATE_MAX_MS = 15 * 60_000;

export interface WorkFact { readonly key: string; readonly text: string; readonly place: PlaceId; readonly item: string }

export function workFacts(state: Pick<PlaceProps['state'], 'machines'>, installs: readonly Install[], now: number,
  handOns: readonly HandOnWork[] = []): WorkFact[] {
  const name = (node: string) => visible(state.machines.find((m) => m.id === node)?.name ?? node);
  return [
    ...installsAt(installs, now).map((i) => ({ key: `install:${i.node}:${i.installId}`, text: t('shell-work-install', { name: visible(i.name), machine: name(i.node) }), place: 'settings' as const, item: 'agents' })),
    ...state.machines.filter((m) => m.update && UPDATING.has(m.update.stage) && !m.update.byPolicy && now - m.update.atMs < UPDATE_MAX_MS)
      .map((m) => ({ key: `update:${m.id}`, text: t('shell-work-update', { machine: visible(m.name), version: m.update?.version ?? '' }), place: 'machines' as const, item: m.id })),
    ...handOnsAt(handOns, now).map((h) => ({ key: `handon:${h.key}`, text: t('shell-work-handon', { title: visible(h.task), machine: visible(h.machine) }), place: 'board' as const, item: h.projectId })),
  ];
}

export function WorkStatus({ state, nav }: Pick<PlaceProps, 'state' | 'nav'>) {
  const installs = useInstalls();
  const handOns = useHandOns();
  const facts = workFacts(state, installs, state.now, handOns);
  const first = facts[0];
  if (!first) return null;
  const more = facts.length - 1;
  const title = facts.map((f) => f.text).join('\n');
  return <button type="button" className="shell-status__work" title={title} onClick={() => nav.go(first.place, first.item)}>
    <span aria-hidden className="shell-dot shell-dot--working" />
    <span className="truncate">{first.text}</span>
    {more > 0 && <span className="shell-status__more">{t('shell-status-plan-more', { count: more })}</span>}
  </button>;
}
