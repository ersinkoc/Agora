// An agent's number after its name ("#40", "mac #40" on a clash; t-2346): small, muted, never cut. Its tooltip and accessible name
// give the full id ("mac/agent-40"), which is how agents and reports name it.
import { t } from '../i18n';
import type { AgentNumberLabel } from '../net/agentNumber';

export function AgentNumber({ label, className = '' }: { label?: AgentNumberLabel; className?: string }) {
  if (!label) return null;
  // `relative` keeps the screen-reader text inside this mark, so a cut line around it never grows sideways.
  return <span className={`relative flex-none whitespace-nowrap text-xs font-normal tabular-nums text-muted ${className}`} title={label.full} data-agent-number={label.full}>
    <span aria-hidden>{label.text}</span><span className="sr-only">{t('agent-number', { id: label.full })}</span>
  </span>;
}
