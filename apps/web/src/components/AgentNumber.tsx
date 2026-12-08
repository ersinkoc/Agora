// An agent's number after its name ("#40", "mac #40" on a clash; t-2346): small, muted, never cut. Its tooltip and accessible name
// give the full id ("mac/agent-40"), which is how agents and reports name it.
import { t } from '../i18n';
import type { AgentNumberLabel } from '../net/agentNumber';

export function AgentNumber({ label, className = '', fit = false }: { label?: AgentNumberLabel; className?: string; fit?: boolean }) {
  if (!label) return null;
  // `fit` (t-4239, a pane's tab): the name beside it must never shrink to a stub, so here the number gives way. The machine before "#N"
  // may shrink to its first letters, "#N" stays whole; the full id stays the tooltip and the accessible name.
  const cut = fit ? label.text.lastIndexOf(' #') : -1;
  if (cut > 0) {
    // Never narrower than " #N" and an ellipsis's room: the machine is what gives way, never the number.
    return <span className={`relative flex min-w-0 truncate text-xs font-normal tabular-nums text-muted ${className}`} style={{ minWidth: `${label.text.length - cut + 1.5}ch` }} title={label.full} data-agent-number={label.full}>
      <span aria-hidden className="flex min-w-0"><span className="min-w-0 truncate">{label.text.slice(0, cut)}</span><span className="flex-none whitespace-pre">{label.text.slice(cut)}</span></span>
      <span className="sr-only">{t('agent-number', { id: label.full })}</span>
    </span>;
  }
  // `relative` keeps the screen-reader text inside this mark, so a cut line around it never grows sideways.
  return <span className={`relative flex-none whitespace-nowrap text-xs font-normal tabular-nums text-muted ${className}`} title={label.full} data-agent-number={label.full}>
    <span aria-hidden>{label.text}</span><span className="sr-only">{t('agent-number', { id: label.full })}</span>
  </span>;
}
