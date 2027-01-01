// ADR-0185. Match by identity, role revision and current run, never just the display name or base role.
import './setupWords';
import { Icon } from '../components/Icon';
import type { Assignments } from '../components/Specialists';
import { t } from '../i18n';
import type { SpecialistPin } from '../net/flowEnable';
import { visible } from '../net/hidden';
import { slotWord, type FlowBinding } from './flow';
import { agentChoice, type FlowSource, type FlowTeam, type ProjectFlow } from './flowSource';
import { useAssignmentLabels } from './PartRoleStart';
import { SetupFlowButton } from './SetupFlowButton';

function assignment(pin: SpecialistPin, bindings: readonly FlowBinding[], team?: FlowTeam, names?: Assignments) {
  const b = bindings.find(b => b.slot === pin.slot);
  if (!b || !('agent' in b) || !b.agent.firstRun) return {};
  const key = agentChoice(b.agent);
  const a = team?.agents.find(a => agentChoice(a) === key);
  const role = names?.get(key);
  return { agent: a, role };
}

export function confirmedSpecialist(pin: SpecialistPin, bindings: readonly FlowBinding[], team?: FlowTeam, names?: Assignments) {
  const { agent: a, role } = assignment(pin, bindings, team, names);
  if (a?.running && a.run === pin.run && role?.run === pin.run && role.id === pin.id && role.revision === pin.revision) {
    return { name: role.name, instructions: role.instructions };
  }
}

export function SpecialistNotice({ source, flow }: { source: FlowSource; flow: ProjectFlow }) {
  const labels = useAssignmentLabels(flow.key);
  const team = source.team?.(flow.key);
  const stale = labels && flow.specialists?.pins.find(pin => !confirmedSpecialist(pin, flow.bindings, team, labels.names));
  if (!stale || !labels) return null;
  // The run event carries no pause reason. Describe only the mismatch we can see now.
  const part = visible(slotWord(stale.slot));
  const { agent, role } = assignment(stale, flow.bindings, team, labels.names);
  // A team row without a tile carries the internal identifiers as fallback labels.
  const who = agent && agent.name !== agent.agent && (agent.machine === agent.node
    ? visible(agent.name) : t('flow-part-who', { agent: visible(agent.name), machine: visible(agent.machine) }));
  const reason = !agent || !who ? t('flow-specialist-stale', { part })
    : !agent.running ? t('flow-specialist-unavailable', { part, who })
    : agent.run && agent.run !== stale.run ? t('flow-specialist-session', { part, who })
    : role?.id === stale.id && role.run === stale.run && role.revision !== stale.revision
      ? t('flow-specialist-revised', { part, who, role: visible(role.name) })
      : t('flow-specialist-assignment', { part, who });
  return <div role="status" className="flex flex-wrap items-center gap-2 rounded-s border border-line bg-surface-1 px-3 py-2 text-sm">
    <Icon name="warn" className="size-4 flex-none text-muted" />
    <span className="min-w-0 grow basis-64 break-words">{reason}</span>
    <SetupFlowButton source={source} flowKey={flow.key} current={flow} label={t('flow-setup-again')} />
  </div>;
}
