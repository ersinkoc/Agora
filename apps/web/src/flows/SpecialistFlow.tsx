// ADR-0185. Match by identity, role revision and current run, never just the display name or base role.
import type { Assignments } from '../components/Specialists';
import { t } from '../i18n';
import type { SpecialistPin } from '../net/flowEnable';
import { visible } from '../net/hidden';
import { slotWord, type FlowBinding } from './flow';
import { agentChoice, type FlowSource, type FlowTeam, type ProjectFlow } from './flowSource';
import { useAssignmentLabels } from './PartRoleStart';
import { SetupFlowButton } from './SetupFlowButton';

export function confirmedSpecialist(pin: SpecialistPin, bindings: readonly FlowBinding[], team?: FlowTeam, names?: Assignments) {
  const b = bindings.find(b => b.slot === pin.slot);
  if (!b || !('agent' in b) || !b.agent.firstRun) return;
  const key = agentChoice(b.agent);
  const a = team?.agents.find(a => agentChoice(a) === key);
  const role = names?.get(key);
  if (a?.running && a.run === pin.run && role?.run === pin.run && role.id === pin.id && role.revision === pin.revision) {
    return { name: role.name, instructions: role.instructions };
  }
}

export function SpecialistNotice({ source, flow }: { source: FlowSource; flow: ProjectFlow }) {
  const labels = useAssignmentLabels(flow.key);
  const team = source.team?.(flow.key);
  const stale = labels && flow.specialists?.pins.find(pin => !confirmedSpecialist(pin, flow.bindings, team, labels.names));
  if (!stale) return null;
  return <div role="status" className="flex flex-wrap items-center gap-2 rounded-s border border-line bg-surface-1 px-3 py-2 text-sm">
    <span className="min-w-0 flex-1 break-words">{t('flow-specialist-stale', { part: visible(slotWord(stale.slot)) })}</span>
    <SetupFlowButton source={source} flowKey={flow.key} current={flow} label={t('flow-setup-again')} />
  </div>;
}
