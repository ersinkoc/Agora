// The status bar's work in progress (t-3845, the settings-regroup audit, section 4, point 3): an agent this window started installing,
// and a machine updating that the person asked for, one at a time with "+N" for the rest; a click opens where it was started (Settings'
// Agents section, the machine in Machines). An update the machine started on its own (its `update.auto` policy) is not the person's
// work and is left out; so is anything too old to still be going.
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { visible } from '../net/hidden';
import { installsAt, useInstalls, type Install } from '../net/installing';
import type { PlaceId, PlaceProps } from './place';

/** The stages a machine reports while its update is under way (ADR-0019 Amendment A); `done`, `refused`, `put_back` have ended it. */
const UPDATING = new Set(['downloading', 'verifying', 'restarting']);
/** An update stage older than this is no longer shown: the machine did not come back to say how it ended. */
export const UPDATE_MAX_MS = 15 * 60_000;

export interface WorkFact { readonly key: string; readonly text: string; readonly place: PlaceId; readonly item: string }

export function workFacts(state: Pick<PlaceProps['state'], 'machines'>, installs: readonly Install[], now: number): WorkFact[] {
  const name = (node: string) => visible(state.machines.find((m) => m.id === node)?.name ?? node);
  return [
    ...installsAt(installs, now).map((i) => ({ key: `install:${i.node}:${i.installId}`, text: t('shell-work-install', { name: visible(i.name), machine: name(i.node) }), place: 'settings' as const, item: 'agents' })),
    ...state.machines.filter((m) => m.update && UPDATING.has(m.update.stage) && !m.update.byPolicy && now - m.update.atMs < UPDATE_MAX_MS)
      .map((m) => ({ key: `update:${m.id}`, text: t('shell-work-update', { machine: visible(m.name), version: m.update?.version ?? '' }), place: 'machines' as const, item: m.id })),
  ];
}

export function WorkStatus({ state, nav }: Pick<PlaceProps, 'state' | 'nav'>) {
  const installs = useInstalls();
  const facts = workFacts(state, installs, state.now);
  const first = facts[0];
  if (!first) return null;
  const more = facts.length - 1;
  const title = facts.map((f) => f.text).join('\n');
  return <button type="button" className="shell-status__work" title={title} onClick={() => nav.go(first.place, first.item)}>
    <Icon name="download" className="size-3.5" />
    <span className="truncate">{first.text}</span>
    {more > 0 && <span className="shell-status__more">{t('shell-status-plan-more', { count: more })}</span>}
  </button>;
}
