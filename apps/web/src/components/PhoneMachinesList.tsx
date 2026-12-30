import { useMemo, type HTMLAttributes, type ReactNode } from 'react';
import { t } from '../i18n';
import { machineKey, type AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { openPlaceLink } from '../net/placeLink';
import { machinePartHash, machinesHash } from '../net/paletteExtras';
import { startGrantOffered, useStartGrantAccess } from '../net/startGrant';
import type { MachinePart } from '../shell/machineItem';
import type { MachineModel } from '../net/view';
import type { HealthReason, MachineHealth } from '../net/machineHealth';
import { ago } from '../net/time';
import { STALE_MS } from '../net/agentResources';
import { HealthSide, MachineHealthMeters, reasonText } from '../shell/MachineHealth';
import { useMachineDisclosure } from '../shell/machineDisclosure';
import { MachineFacts, MachineName, OsTile } from './machineFacts';
import { StateAvatar } from './StateAvatar';
import { useMachineStartGrants } from './StartGrants';
import { Icon } from './Icon';
import { Tooltip } from './kit';
import './phoneMachinesList.css';

/** The full reason list on Overview; the phone row keeps only its first reason. No readers or timers. */
export function MachineHealthReasons({ machine, health }: { machine: MachineModel; health: MachineHealth }) {
  return <Reasons reasons={health.reasons.filter(reason => reason.machineId === machine.id)} />;
}

function Reasons({ reasons }: { reasons: readonly HealthReason[] }) {
  return reasons.length ? <ul className="m-0 grid gap-1 ps-4 text-xs text-muted" data-machine-health-reasons>
    {reasons.map((reason, i) => <li key={i} data-kind={reason.kind}>{reasonText(reason)}</li>)}
  </ul> : null;
}

/** Facts held by the window, with the same four groups. A press goes to the machine's page; permission marks reuse the existing reader. */
export function PhoneMachinesList({ machines, agents, health, now, live, openMachine, controls, notices, menu, more, colour }: {
  machines: readonly MachineModel[]; agents: readonly AgentTileModel[]; now: number; live: boolean;
  health: MachineHealth;
  openMachine: (id: string, part?: MachinePart) => void; controls: (machine: MachineModel) => ReactNode; notices: (machine: MachineModel) => ReactNode;
  menu: (machine: MachineModel) => HTMLAttributes<HTMLElement>;
  more: (machine: MachineModel) => ReactNode; colour: (machine: MachineModel) => ReactNode;
}) {
  const { folded, setFolded } = useMachineDisclosure();
  const startAccess = useStartGrantAccess();
  const duplicateNames = useMemo(() => {
    const counts = new Map<string, number>();
    for (const machine of machines) counts.set(visible(machine.name), (counts.get(visible(machine.name)) ?? 0) + 1);
    return new Set([...counts].filter(([, count]) => count > 1).map(([name]) => name));
  }, [machines]);
  const byMachine = useMemo(() => {
    const result = new Map<string, AgentTileModel[]>();
    for (const agent of agents) {
      if (agent.closed) continue;
      const id = machineKey(agent), held = result.get(id);
      if (held) held.push(agent); else result.set(id, [agent]);
    }
    return result;
  }, [agents]);
  return <div className="machine-phone-list" data-phone-machine-list>
    <HealthSide inMain machines={machines} health={health} now={now} live={live} onOpenMachine={id => { if (id) openMachine(id); }}
      groups={{ folded, onFold: id => setFolded(previous => { const next = new Set(previous); if (!next.delete(id)) next.add(id); return next; }) }}
      renderRow={(m, reasons) => {
        const held = byMachine.get(m.id) ?? [];
        const stale = !live || !m.online;
        const count = Math.max(m.agentsRunning, held.length);
        const name = m.name === m.id ? visible(m.name) : t('machine-name-id', { name: visible(m.name), id: visible(m.id) });
        const facts = stale || m.lastSeenMs <= 0 || now - m.lastSeenMs > STALE_MS;
        return <article id={`machine-${m.id}`} tabIndex={-1} className="machine-card machine-phone-row" data-phone-machine-row={m.id}
          data-stale={stale || undefined} aria-labelledby={`phone-machine-${m.id}-name`} {...menu(m)}
          onClick={event => {
            if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey
              || (event.target as Element).closest('a, button, input, select, textarea, summary, label, form, [role=button], [role=dialog], [role=alertdialog], [role=menu]') || window.getSelection()?.toString()) return;
            openMachine(m.id);
          }}>
          <div className="machine-phone-row__head">
            <OsTile os={m.os} />
            <a className="machine-phone-row__name" href={machinesHash(m.id)} aria-label={t('machine-manage-name', { name })}
              onClick={event => openPlaceLink(event, () => openMachine(m.id))}>
              <span className={`shell-dot ${!stale ? 'shell-dot--on' : ''}`} aria-hidden />
              <MachineName m={m} id={`phone-machine-${m.id}-name`} forceId={duplicateNames.has(visible(m.name))} />
            </a>
            {m.online && (m.takeOver?.allowed || (startAccess && startGrantOffered(m)))
              ? <PhonePermissionMark machine={m} live={live} openMachine={openMachine} />
              : m.build && <code className="machine-phone-row__version" dir="ltr">{visible(m.build)}</code>}
            {more(m)}
          </div>
          {facts && <div className="machine-phone-row__facts">
            {live && <span>{t(m.online ? 'machine-online' : 'machine-offline')}</span>}
            {m.hubLocal && <span>{t('shell-machine-hub')}</span>}
            {m.following && !m.hubLocal && <span>{t('shell-machine-standby')}</span>}
            <span><MachineFacts m={m} now={now} includeBuild={false} /></span>
          </div>}
          <div className="machine-phone-row__second">
          <a className="machine-phone-row__agents" href={machinesHash(m.id)} aria-label={m.online ? t('machine-phone-agents', { name, count }) : t('machine-away-agents', { count })} title={m.online ? t('machine-phone-agents', { name, count }) : t('machine-away-agents', { count })} onClick={event => openPlaceLink(event, () => openMachine(m.id))}>
            <span className="machine-phone-row__faces" aria-hidden>{held.slice(0, 3).map(agent => <StateAvatar key={agent.id} agent={agent} />)}</span>
            <span aria-hidden>{count}</span>
          </a>
          {colour(m)}
          {controls(m)}
          </div>
          <MachineHealthMeters m={m} reasons={reasons} />
          {stale && m.machine && <p className="machine-phone-row__note">{t('machine-figures-when', { when: ago(m.machine.atMs, now) })}</p>}
          {reasons[0] && <p className="machine-phone-row__reason" data-kind={reasons[0].kind} title={reasonText(reasons[0])}>{reasonText(reasons[0])}</p>}
          {notices(m)}
        </article>;
      }} />
  </div>;
}

/** Preserve the existing card's installed permission facts and its reader's unknown state. A press only visits Permissions. */
function PhonePermissionMark({ machine: m, live, openMachine }: {
  machine: MachineModel; live: boolean; openMachine: (id: string, part?: MachinePart) => void;
}) {
  const { grants, known } = useMachineStartGrants(m, live);
  const takeover = !!m.takeOver?.allowed;
  const version = m.build ? <code className="machine-phone-row__version" dir="ltr">{visible(m.build)}</code> : null;
  if (!takeover && known && grants.length === 0) return version;
  const details = [m.build ? visible(m.build) : '', takeover ? t('take-over-line') : '', !known ? t('start-grant-unknown')
    : grants.length > 0 ? t('machine-phone-start-grants', { count: grants.length }) : ''].filter(Boolean).join(' · ');
  const label = t('machine-phone-permissions', { name: visible(m.name), details });
  return <Tooltip text={label}><a className="machine-phone-row__permissions" href={machinePartHash(m.id, 'permissions')}
    data-machine-permissions aria-label={label}
    onClick={event => openPlaceLink(event, () => openMachine(m.id, 'permissions'))}>
    {version}
    <span className="machine-phone-row__permission-marks" aria-hidden>{takeover && <Icon name="restore" />}
      {(!known || grants.length > 0) && <><Icon name="agents" /><span>{known ? grants.length : '?'}</span></>}
    </span>
    <span className="sr-only">{label}</span>
  </a></Tooltip>;
}
