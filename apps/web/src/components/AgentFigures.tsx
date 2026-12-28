import type { AgentTileModel } from '../model';
import { getLanguage, t } from '../i18n';
import { cpuWords, memoryWords, staleResources } from '../net/agentResources';
import { visible } from '../net/hidden';
import { CONTEXT_WARN_PERCENT, contextLabel, contextPercent, shortCount } from './sessionChoice';

// The figures of the agent in the focused pane, under what waits in the right panel (t-15766). Under the requests on purpose: a figure
// that comes or changes never moves an answer (T44). Only what the agent or its machine reports; what is missing has no row, never a
// zero, and with nothing reported there is no block. No money (docs/ux/main-window.md, Usage).
/** A short number. In Turkish with its word ("84 bin"): the short form, "84 B", reads as bytes, and here it stands above the memory. */
const figure = (n: number) => getLanguage() === 'tr' ? new Intl.NumberFormat('tr', { notation: 'compact', compactDisplay: 'long', maximumFractionDigits: 1 }).format(n) : shortCount(n);

export function AgentFigures({ agent: a, now }: { agent: AgentTileModel; now: number }) {
  const percent = contextPercent(a.session);
  const r = a.closed || (a.resources && staleResources(a.resources, now)) ? undefined : a.resources;
  const rows = [
    ...(a.tokens ? [[t('agent-figures-tokens'), figure(a.tokens)]] : []),
    ...(r ? [[t('agent-use-processor'), cpuWords(r.cpuPermille)], [t('agent-use-col-memory'), memoryWords(r.memoryBytes) || '0 B']] : []),
  ];
  if (percent === undefined && rows.length === 0) return null;
  const name = visible(a.name);
  return <section className="agent-figures" data-agent-figures="" aria-label={t('agent-figures-label', { name })}>
    <h3 className="agent-figures__name"><bdi>{name}</bdi></h3>
    {percent !== undefined && a.session && <div className="agent-figures__context">
      <svg viewBox="0 0 40 40" aria-hidden="true" focusable="false" data-high={percent >= CONTEXT_WARN_PERCENT ? '' : undefined}>
        <circle cx="20" cy="20" r="16" pathLength="100" /><circle cx="20" cy="20" r="16" pathLength="100" strokeDasharray={`${Math.min(percent, 100)} 100`} />
      </svg>
      <span><b>{contextLabel(a.session)?.key === 'session-context-under-one' ? t('agent-use-cpu-under-one') : t('quota-percent', { percent })}</b>
        <span>{t('agent-figures-context', { used: figure(a.session.contextTokens), size: figure(a.session.contextWindow) })}</span></span>
    </div>}
    {rows.length > 0 && <dl>{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>}
  </section>;
}
