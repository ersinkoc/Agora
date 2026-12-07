// Machines (t-3703, agent-191's place between Usage and Office): one machine per full-width row, its details at the start and what is open
// on it (projects, agents, terminals) at the end, wrapping under on a narrow window. The hub's machine comes first with a "Hub" badge, a
// standby says "Standby", every other one "Machine". Managing a machine (updates, forgetting, workspaces) stays on its page.
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { MachineGauges } from '../components/MachineGauges';
import { MachineTypingLine } from '../components/MachineTyping';
import { MachineFacts, MachineName, OsTile } from '../components/machineFacts';
import { StateMark } from '../components/StateBadge';
import { EmptyState, Pill } from '../components/kit';
import { visible } from '../net/hidden';
import type { MachineModel } from '../net/view';
import type { AgentTileModel } from '../model';
import type { Place, PlaceProps } from './place';

export type MachineRole = 'hub' | 'standby' | 'machine';
export const machineRole = (m: Pick<MachineModel, 'hubLocal' | 'following'>): MachineRole => (m.hubLocal ? 'hub' : m.following ? 'standby' : 'machine');
const ROLE_ORDER: Record<MachineRole, number> = { hub: 0, standby: 1, machine: 2 };

/** The hub's machine first, then a standby, then online before offline, then by name. */
export function machineOrder(list: readonly MachineModel[]): MachineModel[] {
  return [...list].sort((a, b) => ROLE_ORDER[machineRole(a)] - ROLE_ORDER[machineRole(b)] || Number(b.online) - Number(a.online) || a.name.localeCompare(b.name));
}

function MachineRow({ m, agents, now, open, current }: { m: MachineModel; agents: readonly AgentTileModel[]; now: number; open: (id: string) => void; current: boolean }) {
  const role = machineRole(m);
  const projects = [...new Set(agents.map((a) => a.project).filter((p): p is string => !!p))].sort();
  return (
    <section className="shell-machine" aria-labelledby={`shell-m-${m.id}`} data-current={current ? '' : undefined}>
      <div className="shell-machine__about">
        <div className="flex min-w-0 items-center gap-2">
          <OsTile os={m.os} />
          <MachineName m={m} id={`shell-m-${m.id}`} />
          <Pill tone={role === 'machine' ? 'plain' : 'accent'}>{t(`shell-machine-${role}`)}</Pill>
          {!m.online && <Pill tone="plain">{t('shell-machine-offline')}</Pill>}
        </div>
        <div className="text-xs text-muted"><MachineFacts m={m} now={now} /></div>
        <MachineTypingLine typing={m.typing} online={m.online} lastSeenMs={m.lastSeenMs} now={now} />
        <MachineGauges figures={m.machine} online={m.online} now={now} />
        <a className="kit-btn kit-btn--sm self-start" href={`#/machines/${encodeURIComponent(m.id)}`}><Icon name="settings" className="size-3.5" />{t('shell-machine-manage')}</a>
      </div>
      <div className="shell-machine__open">
        <div className="shell-machine__col">
          <h3>{t('shell-machine-projects')}</h3>
          {projects.length === 0 ? <p className="text-muted">{t('shell-machine-none')}</p> : <ul>{projects.map((p) => <li key={p}><Icon name="folder" className="size-3.5 text-muted" /><span className="truncate">{visible(p)}</span></li>)}</ul>}
        </div>
        <div className="shell-machine__col">
          <h3>{t('shell-machine-agents')}</h3>
          {agents.length === 0 ? <p className="text-muted">{t('shell-machine-none')}</p> : <ul>{agents.map((a) => <li key={a.id}>
            <button type="button" className="shell-machine__agent" onClick={() => open(a.id)}><StateMark state={a.state} /><span className="truncate">{a.name}</span>{a.project && <span className="truncate text-muted">{visible(a.project)}</span>}</button>
          </li>)}</ul>}
          {(m.terminalsOpen ?? 0) > 0 && <p className="text-xs text-muted">{t('shell-machine-terminals', { count: m.terminalsOpen ?? 0 })}</p>}
        </div>
      </div>
    </section>
  );
}

function MachinesMain({ state, actions, nav }: PlaceProps) {
  const list = machineOrder(state.machines);
  if (list.length === 0) return <div className="shell-scroll"><EmptyState icon="machine" title={t('shell-machines-empty')} line={t('shell-machines-empty-hint')} /></div>;
  return (
    <div className="shell-scroll">
      <div className="shell-machines">
        {list.map((m) => <MachineRow key={m.id} m={m} now={state.now} current={nav.item === m.id} open={actions.openAgent}
          agents={state.fleet.filter((a) => !a.closed && (a.machineId ? a.machineId === m.id : a.machine === m.name))} />)}
      </div>
    </div>
  );
}

export const machinesPlace: Place = {
  id: 'machines',
  icon: 'machine',
  labelKey: 'shell-place-machines',
  // t-3845: the breadcrumb names the machine a link chose (`#/machines/<id>`, the status bar, Home's list).
  itemLabel: (state, item) => state.machines.find((m) => m.id === item)?.name,
  Main: MachinesMain,
};
