import { useMemo, type MouseEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { machineKey, type AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { machinesHash } from '../net/paletteExtras';
import { cpuWords, memoryWords, staleResources } from '../net/agentResources';
import { ago, agoWords } from '../net/time';
import type { MachineHealth, HealthReason } from '../net/machineHealth';
import type { MachineModel } from '../net/view';
import { Icon } from '../components/Icon';
import { StateAvatar } from '../components/StateAvatar';
import { MachineFacts, OsTile } from '../components/machineFacts';
import { glanceOf } from '../components/MachineGauges';
import { systemName } from '../components/pairChoice';
import { Pill, Tooltip } from '../components/kit';
import { HealthSide, MachineHealthMeters, reasonText } from './MachineHealth';
import { useTouch } from '../terminal/KeyBar';
import { useMachineDisclosure } from './machineDisclosure';
import { MachineUpdateStatus } from '../components/MachineUpdateStatus';
import './machinesList.css';

type Controls = (id: string, where: 'row' | 'expanded') => ReactNode;

/** Use the shell's navigation for an ordinary press, retaining native link actions for another tab or window. */
function openMachinePage(event: MouseEvent<HTMLAnchorElement>, id: string, open?: (id: string) => void) {
  if (!open || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  open(id);
}

/** Local disclosure only: the row renders facts already held by the window, never a resource/grant reader. */
export function MachinesList({ machines, fleet, health, now, live, controls, onOpenMachine }: {
  machines: readonly MachineModel[]; fleet: readonly AgentTileModel[]; health: MachineHealth; now: number; live: boolean; controls?: Controls; onOpenMachine?: (id: string) => void;
}) {
  const { expanded, setExpanded, folded, setFolded } = useMachineDisclosure();
  const coarse = useTouch();
  const groups = useMemo(() => {
    const ids = new Map<string, AgentTileModel[]>();
    const names = new Map<string, AgentTileModel[]>();
    for (const agent of fleet) {
      if (agent.closed) continue;
      const by = !agent.machineId && !agent.workspaceRef ? names : ids;
      const key = machineKey(agent);
      const list = by.get(key);
      if (list) list.push(agent); else by.set(key, [agent]);
    }
    return { ids, names };
  }, [fleet]);
  return <div className="machine-list" data-machine-list>
    <div className="machine-list__columns" aria-hidden>
      <span>{t('machine-list-machine')}</span><span>{t('shell-machine-agents')}</span><span>{t('shell-machine-projects')}</span><span>{t('machine-list-now')}</span><span />
    </div>
    <HealthSide inMain health={health} machines={machines} now={now} live={live} onOpenMachine={() => {}}
      groups={{ folded, onFold: id => setFolded(previous => { const next = new Set(previous); if (!next.delete(id)) next.add(id); return next; }) }}
      renderRow={(m, reasons) => <MachineListRow m={m} agents={[...(groups.ids.get(m.id) ?? []), ...(groups.names.get(m.name) ?? [])]}
        reasons={reasons} now={now} live={live} expanded={expanded === m.id}
        toggle={() => setExpanded((id) => id === m.id ? undefined : m.id)} reveal={() => setExpanded(m.id)} controls={controls} onOpenMachine={onOpenMachine} coarse={coarse} />} />
  </div>;
}

function MachineListRow({ m, agents, reasons, now, live, expanded, toggle, reveal, controls, onOpenMachine, coarse }: {
  m: MachineModel; agents: readonly AgentTileModel[]; reasons: readonly HealthReason[]; now: number; live: boolean;
  expanded: boolean; toggle: () => void; reveal: () => void; controls?: Controls; onOpenMachine?: (id: string) => void; coarse: boolean;
}) {
  const projects = useMemo(() => [...new Map(agents.filter(a => a.project).map(a => [a.projectId ?? a.project!, { id: a.projectId, name: a.project! }])).values()], [agents]);
  const project = (p: { id?: string; name: string }) => p.id
    ? <a key={p.id} href={`#/projects/${encodeURIComponent(p.id)}`} className="machine-list__project" title={visible(p.name)}><Icon name="folder" />{visible(p.name)}</a>
    : <span key={p.name} className="machine-list__project" title={visible(p.name)}><Icon name="folder" />{visible(p.name)}</span>;
  const region = `machine-inline-${m.id}`;
  const stale = !live || !m.online;
  const heard = t(m.online ? 'network-heard' : 'network-last-seen', { when: ago(m.lastSeenMs, now) });
  const glance = m.machine && glanceOf(m.machine);
  const figureTip = glance ? [
    [t('machine-cpu'), glance.cpu], [t('usage-machine-ram'), glance.ram], [t('usage-machine-disk'), glance.disk?.used],
  ].filter(([, value]) => value !== undefined).map(([label, percent]) => `${label} ${t('usage-machine-percent', { percent: Number(percent) })}`).join(' · ') : t('usage-machine-none');
  return <article id={`machine-${m.id}`} tabIndex={-1} className="machine-list__row" data-machine-health-row={m.id} data-expanded={expanded || undefined} data-stale={stale || undefined}>
    <div className="machine-list__summary" onClick={event => {
      // Facts receive real hover events. Their pointer clicks share the disclosure; links and buttons retain their own actions.
      if (!(event.target as Element).closest('a, button') && !window.getSelection()?.toString()) toggle();
    }}>
      <button type="button" className="machine-list__toggle" aria-expanded={expanded} aria-controls={expanded ? region : undefined}
        aria-label={t('machine-list-toggle', { name: visible(m.name) })} onClick={toggle}>
        <Icon name="chevron" className={`machine-list__chevron size-3.5 rtl:rotate-180 ${expanded ? 'rotate-90!' : ''}`} />
      </button>
      <div className="machine-list__identity">
        <OsTile os={m.os} />
        <div className="min-w-0">
          <div className="machine-list__name-line"><a className="machine-list__name" data-machine-page href={machinesHash(m.id)} onClick={event => openMachinePage(event, m.id, onOpenMachine)} title={visible(m.name)}>{visible(m.name)}</a>
            {m.hubLocal ? <Pill tone="accent">{t('shell-machine-hub')}</Pill> : m.following && <Pill tone="plain">{t('shell-machine-standby')}</Pill>}
          </div>
          <Tooltip text={heard}><span className="machine-list__facts">
            <span className="sr-only"><MachineFacts m={m} now={now} /></span>
            <span className="machine-list__brief" aria-hidden><span className={`shell-dot ${!stale ? 'shell-dot--on' : ''}`} />
              <span>{systemName(m.os)}</span>{m.build && <span className="machine-list__brief-item"><code>{visible(m.build)}</code></span>}
              <span className="machine-list__brief-item"><span className="machine-list__brief-time">{m.lastSeenMs > 0 ? agoWords(m.lastSeenMs, now) : t('network-never')}</span></span>
            </span>
          </span></Tooltip>
        </div>
      </div>
      <div className="machine-list__agents">
        <div className="machine-list__faces" data-coarse={coarse || undefined}>{agents.slice(0, 3).map(a => coarse
          ? <span key={a.id} aria-hidden><StateAvatar agent={a} /></span>
          : <a key={a.id} href={`#/agent/${encodeURIComponent(a.id)}`} title={visible(a.name)} aria-label={visible(a.name)}><StateAvatar agent={a} /></a>)}
          {agents.length > 3 && (coarse ? <span className="machine-list__more" aria-hidden>+{agents.length - 3}</span>
            : <a className="machine-list__more" href={machinesHash(m.id)} onClick={event => openMachinePage(event, m.id, onOpenMachine)} aria-label={t('machine-list-all-agents', { count: agents.length })}>+{agents.length - 3}</a>)}
        </div>
        <span className="text-caption text-muted">{t('ide-status-agents', { count: agents.length })}{m.jobs?.some(j => j.state === 'running' || j.state === 'waiting') && ` · ${t('machine-list-jobs', { count: m.jobs.filter(j => j.state === 'running' || j.state === 'waiting').length })}`}</span>
      </div>
      <div className="machine-list__projects">{projects.slice(0, 2).map(project)}
        {projects.length > 2 && <button className="machine-list__more" onClick={reveal} aria-label={t('machine-list-all-projects', { count: projects.length })}>+{projects.length - 2}</button>}
      </div>
      <div className="machine-list__figures">
        <Tooltip text={figureTip}><span className="machine-list__meter-tip"><MachineHealthMeters m={m} reasons={reasons} /></span></Tooltip>
        {stale && m.machine && <span className="machine-list__age">{t('machine-figures-when', { when: ago(m.machine.atMs, now) })}</span>}
      </div>
      {controls?.(m.id, 'row')}
    </div>
    <MachineUpdateStatus machine={m} now={now} live={live} className="machine-list__update" />
    {reasons.length > 0 && <div className="machine-list__reason"><Icon name="warn" /><span>{reasons.map((r, i) => <span key={i} className={r.kind.endsWith('critical') ? 'text-danger' : r.kind === 'disk-low' ? 'text-needs-you' : 'text-muted'}>{i > 0 && ' · '}{reasonText(r)}</span>)}</span></div>}
    {!m.online && <p className="machine-list__away">{t('machine-list-away')}</p>}
    {expanded && <div className="machine-list__expanded" id={region} data-machine-inline>
      <MachineTopAgents agents={agents} now={now} machine={m.id} onOpenMachine={onOpenMachine} />
      <section><h3>{t('machine-list-about')}</h3>
        {m.build && <p className="machine-list__fact"><span>{t('machine-list-version')}</span><b>{visible(m.build)}</b></p>}
        <p className="machine-list__fact"><span>{t('machine-list-link')}</span><b>{t(m.online ? 'machine-online' : 'machine-offline')}</b></p>
        {projects.length > 0 && <div className="machine-list__all-projects">{projects.map(project)}</div>}
      </section>
      <section><h3>{t('machine-list-do-here')}</h3>{controls?.(m.id, 'expanded')}</section>
    </div>}
  </article>;
}

function MachineTopAgents({ agents, now, machine, onOpenMachine }: { agents: readonly AgentTileModel[]; now: number; machine: string; onOpenMachine?: (id: string) => void }) {
  const top = [...agents].filter(a => a.resources).sort((a, b) => b.resources!.cpuPermille - a.resources!.cpuPermille || a.name.localeCompare(b.name)).slice(0, 3);
  return <section><h3>{t('machine-list-uses-most')}</h3>
    {top.length === 0 && <p className="text-caption text-muted">{t('usage-machine-none')}</p>}
    {top.map(a => <a className="machine-list__consumer" key={a.id} href={`#/agent/${encodeURIComponent(a.id)}`} data-stale={staleResources(a.resources!, now) || undefined}>
      <StateAvatar agent={a} /><b>{visible(a.name)}</b><span>{cpuWords(a.resources!.cpuPermille)}</span><span>{memoryWords(a.resources!.memoryBytes) || '0 B'}</span>
    </a>)}
    <a className="link machine-list__all-agents" href={machinesHash(machine)} onClick={event => openMachinePage(event, machine, onOpenMachine)}>{t('machine-list-all-agents', { count: agents.length })}<Icon name="chevron" /></a>
  </section>;
}
