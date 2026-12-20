import { t } from '../i18n';
import { cpuWords } from '../net/agentResources';
import { Icon } from './Icon';

// ADR-0197 (t-11669, docs/ux/agent-resources.md sections 3 and 4): the last readings of an agent's processor share as quiet bars, one per
// reading, newest at the right. The scale is the largest of what was seen and a tenth of the machine, so an idle agent stays flat. The
// history is kept with the agent by the window (net/agentResources.ts `withHistory`), so this draws and never counts. Fewer than two
// readings draw nothing: a line needs two points.
const SLOTS = 30;
const FLOOR = 100;

export function CpuStrip({ history, inline = false }: { history?: readonly number[]; inline?: boolean }) {
  if (!history || history.length < 2) return null;
  const top = Math.max(FLOOR, ...history);
  const label = t('card-cpu-strip', { value: cpuWords(history[history.length - 1] ?? 0), max: cpuWords(Math.max(...history)), count: history.length });
  const start = SLOTS - history.length;
  return <span className={`${inline ? '' : 'card-line '}card-activity`} data-cpu-strip role="img" aria-label={label} title={label}>
    <Icon name="gauge" className="size-3 text-muted" />
    <svg className="strip-bars" viewBox={`0 0 ${SLOTS * 2} 8`} preserveAspectRatio="none" aria-hidden="true" focusable="false">
      <line data-track x1="0" x2={SLOTS * 2} y1="7.5" y2="7.5" />
      {history.map((v, i) => {
        const h = Math.max(1, (v / top) * 6);
        return <rect key={i} data-busy={v >= top / 2 || undefined} x={(start + i) * 2} y={7 - h} width="1.5" height={h} rx="0.5" />;
      })}
    </svg>
  </span>;
}
