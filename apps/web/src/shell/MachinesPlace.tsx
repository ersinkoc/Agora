// Machines (t-3703, agent-191's place between Usage and Office): one machine per full-width row, its details at the start and what is open
// on it (projects, agents, terminals) at the end, wrapping under on a narrow window. The hub's machine comes first with a "Hub" badge, a
// standby says "Standby", every other one "Machine". Managing a machine (updates, forgetting, workspaces) stays on its page.
import { useId, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { MachineGauges } from '../components/MachineGauges';
import { MachineAgentUse } from '../components/MachineAgentUse';
import { FleetJobs, MachineJobs } from '../components/DeferredMachineJobs';
import { MachineTypingLine } from '../components/MachineTyping';
import { MachineKeptTeams } from '../components/KeptTeam';
import { projectNames } from '../net/chatRooms';
import { MachineFacts, MachineName, OsTile } from '../components/machineFacts';
import { shownState, StateMark } from '../components/StateBadge';
import { Button, DetailTabs, EmptyState, ListRow, Pill, RoleBadge } from '../components/kit';
import { useAgentRoles } from '../components/useAgentRole';
import { JoinSteps } from '../components/FleetConsole';
import { JoinAgain, offlineWord } from '../components/JoinAgain';
import { visible } from '../net/hidden';
import type { MachineModel } from '../net/view';
import { machineKey, type AgentTileModel } from '../model';
import type { Place, PlaceProps } from './place';
import { SideHead } from './sideHead';
import { machineRowMenu } from '../components/NetworkView';
import { ALL_MACHINES_TAB_KEYS, MACHINE_PARTS, MACHINE_PART_KEYS, machineItem, machineItemOf as itemOf, type AllMachinesTab, type MachinePart } from './machineItem';
import { machinesHash } from '../net/paletteExtras';
import { MainHead } from './mainHead';
import { HealthSide, useMachineHealth } from './MachineHealth';
import { MachinesPlans } from './places/usage';
import { MachinesList } from './MachinesList';
import { MachinesTabs } from './MachinesTabs';

export type MachineRole = 'hub' | 'standby' | 'machine';
export const machineRole = (m: Pick<MachineModel, 'hubLocal' | 'following'>): MachineRole => (m.hubLocal ? 'hub' : m.following ? 'standby' : 'machine');
const ROLE_ORDER: Record<MachineRole, number> = { hub: 0, standby: 1, machine: 2 };

/** The hub's machine first, then a standby, then online before offline, then by name. */
export function machineOrder(list: readonly MachineModel[]): MachineModel[] {
  return [...list].sort((a, b) => ROLE_ORDER[machineRole(a)] - ROLE_ORDER[machineRole(b)] || Number(b.online) - Number(a.online) || a.name.localeCompare(b.name));
}

function MachineRow({ m, agents, now, open, current, names, owner, hub }: { m: MachineModel; agents: readonly AgentTileModel[]; now: number; open: (id: string) => void; current: boolean;
  /** t-6183: the owner's window, shown how to join a machine again; anyone else reads that the owner can. `hub`: the name of the
   * machine that runs your Agora, when known. */
  owner: boolean; hub?: string;
  /** ADR-0174: each project's name, as all the window's agents give it (closed ones too), for a team this machine keeps newer. */
  names?: ReadonlyMap<string, string> }) {
  const roles = useAgentRoles();
  const role = machineRole(m);
  const projects = [...new Set(agents.map((a) => a.project).filter((p): p is string => !!p))].sort();
  return (
    <section className="shell-machine" aria-labelledby={`shell-m-${m.id}`} data-current={current ? '' : undefined}>
      <div className="shell-machine__about">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <OsTile os={m.os} />
          <MachineName m={m} id={`shell-m-${m.id}`} />
          {role !== 'machine' && <Pill tone="accent">{t(`shell-machine-${role}`)}</Pill>}
          {!m.online && <Pill tone="plain">{offlineWord(m)}</Pill>}
          <a className="kit-btn kit-btn--sm ms-auto" href={machinesHash(m.id)} aria-label={t('machine-manage-name', { name: visible(m.name) })}><Icon name="settings" className="size-3.5" />{t('shell-machine-manage')}</a>
        </div>
        <div className="text-xs text-muted"><MachineFacts m={m} now={now} /></div>
        <JoinAgain m={m} owner={owner} hub={hub} now={now} />
        <MachineTypingLine typing={m.typing} online={m.online} lastSeenMs={m.lastSeenMs} now={now} />
        <MachineKeptTeams kept={m.keptTeams} machine={m.name} names={names} />
        <MachineGauges figures={m.machine} online={m.online} now={now} />
        {m.online && <MachineAgentUse agents={agents} figures={m.machine} now={now} open={open} />}
        <MachineJobs m={m} now={now} agent={(id) => { const a = agents.find((x) => x.id === `${m.id}/${id}`); return a && { name: visible(a.name), open: () => open(a.id) }; }} />
      </div>
      <div className="shell-machine__open">
        <div className="shell-machine__col">
          <h3>{t('shell-machine-projects')}</h3>
          {projects.length === 0 ? <p className="text-muted">{t('shell-machine-none')}</p> : <ul>{projects.map((p) => <li key={p}><Icon name="folder" className="size-3.5 text-muted" /><span className="truncate">{visible(p)}</span></li>)}</ul>}
        </div>
        <div className="shell-machine__col">
          <h3>{t('shell-machine-agents')}</h3>
          {agents.length === 0 ? <p className="text-muted">{t('shell-machine-none')}</p> : <ul>{agents.map((a) => <li key={a.id}>
            <button type="button" className="shell-machine__agent" onClick={() => open(a.id)}><StateMark state={shownState(a).state} /><span className="truncate">{a.name}</span><RoleBadge {...roles.get(a.id)} />{a.project && <span className="truncate text-muted">{visible(a.project)}</span>}</button>
          </li>)}</ul>}
          {(m.terminalsOpen ?? 0) > 0 && <p className="text-xs text-muted">{t('shell-machine-terminals', { count: m.terminalsOpen ?? 0 })}</p>}
        </div>
      </div>
    </section>
  );
}

// The agents on a machine by the one rule the machine's own parts use (`machineKey`: its id, else its workspace's node), the window's
// count (not closed); an agent that names only a machine's name is matched by the name.
const agentsOn = (m: MachineModel, fleet: readonly AgentTileModel[]) => fleet.filter((a) => {
  if (a.closed) return false;
  const key = machineKey(a);
  return key === m.id || (!a.machineId && !a.workspaceRef && key === m.name);
});

// t-4271 (the t-4232 gap audit, item 12): the second area, as every other place has one: All machines (how many are online), then each
// machine in the main area's order with its state; a row shows that machine alone, and the crumb names it.
function MachinesSecond({ state, nav, actions }: PlaceProps) {
  const list = machineOrder(state.machines);
  const at = machineItem(nav.item, list.map((m) => m.id), nav.section);
  const chosen = list.some((m) => m.id === at.id);
  const online = list.filter((m) => m.online).length;
  return <>
    <SideHead labelKey="shell-place-machines" />
    <div className="shell-list">
      <ListRow current={!chosen} onClick={() => nav.go('machines')} leading={<Icon name="machine" className="size-4 text-muted" />} label={t('shell-all-machines')}
        meta={<span className="shell-meta">{`${online}/${list.length}`}</span>} />
      {list.map((m) => <ListRow key={m.id} current={at.id === m.id} onClick={() => nav.go('machines', m.id)} menu={machineRowMenu(m, actions.start)} leading={<span aria-hidden className={`shell-dot ${m.online ? 'shell-dot--on' : ''}`} />}
        label={<span className="shell-two"><b>{visible(m.name)}</b><span>{m.online ? t('ide-status-agents', { count: agentsOn(m, state.fleet).length }) : offlineWord(m, state.now)}</span></span>} />)}
    </div>
  </>;
}

// t-5295 (t-5281's newcomer walk): "Add a machine" on the Machines head, with Home's words, unfolding the same steps as Home's first run
// (a join code here, the command there, and the owner's window for new machines). Not for a guest or a viewer: adding a machine is the
// owner's setup (#904), and the hub refuses the code and the window to anyone else.
function useAddMachine({ state, actions }: Pick<PlaceProps, 'state' | 'actions'>) {
  // Unfolded while the window for new machines is open, until the person folds or unfolds it: then their choice wins.
  const [adding, setAdding] = useState<boolean>();
  const id = useId();
  if (state.guest || state.watching) return { button: undefined, steps: null };
  const open = adding ?? !!actions.pairing?.window?.open;
  return {
    button: <Button aria-expanded={open} aria-controls={id} onClick={() => setAdding(!open)}><Icon name="plus" />{t('fleet-add-machine')}</Button>,
    steps: <div id={id} hidden={!open} className="shell-machines-add">{open && <JoinSteps pairing={actions.pairing} />}</div>,
  };
}

// All machines' tabs (ADR-0024 Amendment C, S3) and a machine's item: shell/machineItem.ts, which the address reads too.
const ALL_KEYS = ALL_MACHINES_TAB_KEYS;

const PART_KEYS = MACHINE_PART_KEYS;

// ADR-0024 Amendment C (S3): a chosen machine is one detail, as every place's: one head (its system, its name, online or not, how many
// agents run there) and its parts as tabs (Overview, Updates, Permissions, Settings last), each drawn by the parts the old Manage page
// shows, with their dialogs, so the two frames never differ.
function MachineDetail({ m, part, state, nav, host }: { m: MachineModel; part: MachinePart } & Pick<PlaceProps, 'state' | 'nav' | 'host'>) {
  const role = machineRole(m);
  const facts = m.online ? t('ide-status-agents', { count: agentsOn(m, state.fleet).length }) : offlineWord(m);
  return (
    <div className="shell-scroll">
      <MainHead title={visible(m.name)} facts={facts} lead={<OsTile os={m.os} />}
        state={<>{role !== 'machine' && <Pill tone="accent">{t(`shell-machine-${role}`)}</Pill>}<Pill tone={m.online ? 'finished' : 'plain'}>{m.online ? t('machine-online') : offlineWord(m)}</Pill></>} />
      <DetailTabs label={t('machine-tabs', { name: visible(m.name) })} current={part} onSelect={(p) => nav.go('machines', itemOf(m.id, p))}
        tabs={MACHINE_PARTS.map((p) => ({ id: p, label: t(PART_KEYS[p]), settings: p === 'settings' }))} />
      <div className="shell-machine-part">{host.machine?.(m.id, part)}</div>
    </div>
  );
}

// All machines (ADR-0024 Amendment C, S3): their Health (needs a look, fine, offline), their Plans (Usage's All plans) and the Map, as
// tabs under one head; a machine's own figures are its Overview.
function AllMachines({ tab, state, nav, host, head }: { tab: AllMachinesTab; head: (fleetAction: ReactNode) => ReactNode } & Pick<PlaceProps, 'state' | 'nav' | 'host'>) {
  const health = useMachineHealth(state.machines);
  const tabs = <MachinesTabs current={tab} includeFleet={!!host.machineList} healthKey={!host.machineList ? 'machine-tab-health' : undefined}
    onSelect={x => x === 'jobs' || x === 'updates' ? nav.go('machines', undefined, false, x) : nav.go('machines', x === 'health' ? undefined : x)} />;
  return (
    <div className={tab === 'map' ? 'shell-machines-mapped' : 'shell-scroll shell-machines-all'}>
      <div className={tab === 'map' ? 'shell-scroll' : 'contents'}>
        {host.machineList ? host.machineList({ head, updates: tab === 'updates', agentsAction: host.updateAllAgents, openMachine: (id, part) => nav.go('machines', itemOf(id, part)),
          body: tab === 'health' || tab === 'jobs' || tab === 'updates' ? (controls, updates, clock) => <>{tabs}<div className="shell-machines-tab" data-machines-tab={tab}>
            {tab === 'health' ? <MachinesList machines={state.machines} fleet={state.fleet} health={health} now={clock ?? state.now} live={state.link === 'live'} controls={controls} onOpenMachine={id => nav.go('machines', id)} />
              : tab === 'jobs' ? <FleetJobs machines={state.machines} agents={state.fleet} now={state.now} live={state.link === 'live'} onOpenMachine={id => nav.go('machines', id)} /> : updates}
          </div></> : undefined }) : <>{head(undefined)}{host.machine?.(undefined, 'overview')}</>}
        {(!host.machineList || tab === 'plans' || tab === 'map') && tabs}
      </div>
      {tab === 'health' && !host.machineList && <div className="shell-machines-tab" data-machines-tab="health">
        <HealthSide health={health} machines={state.machines} now={state.now} live={state.link === 'live'} inMain onOpenMachine={id => nav.go('machines', id)} />
      </div>}
      {(tab === 'plans' || tab === 'map') && <div className="shell-machines-tab" data-machines-tab={tab}>
        {tab === 'plans' ? <MachinesPlans fleet={state.fleet} machines={state.machines} /> : host.panel('map')}
      </div>}
    </div>
  );
}

function MachinesMain({ state, actions, nav, host }: PlaceProps) {
  const all = machineOrder(state.machines);
  const keptNames = all.some((m) => m.keptTeams) ? projectNames(state.fleet) : undefined;
  const at = machineItem(nav.item, all.map((m) => m.id), nav.section);
  // A chosen machine alone; All machines, or one that is gone, every one.
  const one = all.filter((m) => m.id === at.id);
  const list = one.length ? one : all;
  const add = useAddMachine({ state, actions });
  if (one[0] && host?.machine) return <MachineDetail m={one[0]} part={at.part} state={state} nav={nav} host={host} />;
  // With the machines' own parts at hand, All machines is its tabs; a window without them keeps the rows.
  if (host?.machine && (all.length > 0 || at.all === 'jobs' || at.all === 'updates')) {
    return <AllMachines tab={at.all ?? 'health'} state={state} nav={nav} host={host}
      head={(fleetAction) => <><MainHead title={t('shell-place-machines')} facts={t('shell-machines-online', { online: all.filter((m) => m.online).length, count: all.length })} action={<span className="shell-machine-actions">{at.all !== 'updates' && <>{fleetAction}{host.updateAllAgents}</>}{add.button}</span>} />{add.steps}</>} />;
  }
  if (list.length === 0) return <div className="shell-scroll"><EmptyState icon="machine" title={t('shell-machines-empty')} line={t('shell-machines-empty-hint')} action={add.button} />{add.steps}</div>;
  // t-4422: "Machines · 2 of 3 online", or the chosen machine with its state (how many agents run there, or offline).
  const chosen = one[0];
  const head = chosen
    ? <MainHead title={visible(chosen.name)} facts={chosen.online ? t('ide-status-agents', { count: agentsOn(chosen, state.fleet).length }) : offlineWord(chosen)} />
    : <MainHead title={t('shell-place-machines')} facts={t('shell-machines-online', { online: all.filter((m) => m.online).length, count: all.length })} action={add.button} />;
  return (
    <div className="shell-scroll">
      {head}
      {!chosen && add.steps}
      <div className="shell-machines">
        {list.map((m) => <MachineRow key={m.id} m={m} now={state.now} current={nav.item === m.id} open={actions.openAgent}
          agents={agentsOn(m, state.fleet)} names={keptNames} owner={!state.guest && !state.watching} hub={all.find((x) => x.hubLocal)?.name} />)}
      </div>
    </div>
  );
}

export const machinesPlace: Place = {
  id: 'machines',
  icon: 'machine',
  labelKey: 'shell-place-machines',
  // t-3845: the breadcrumb names the machine a link chose (`#/machines/<id>`, the status bar, Home's list).
  itemLabel: (state, item) => {
    const at = machineItem(item, state.machines.map((m) => m.id));
    return at.id ? state.machines.find((m) => m.id === at.id)?.name : at.all && at.all !== 'health' ? t(ALL_KEYS[at.all]) : undefined;
  },
  Second: MachinesSecond,
  Main: MachinesMain,
};
