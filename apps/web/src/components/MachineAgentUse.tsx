import { useMemo, useState } from 'react';
import { t } from '../i18n';
import { cpusWords, cpuWords, machineTable, memoryWords, staleResources, type TableSort } from '../net/agentResources';
import { agoWords } from '../net/time';
import type { MachineFigures } from '../net/view';
import { visible } from '../net/hidden';
import { endedWithError, type AgentTileModel } from '../model';
import { shownState } from './StateBadge';
import { AgentAvatar, StatusPill } from './kit';
import { NoAskBadge } from './NoAskBadge';

/** Whether the machine's use table has a row for this agent: it has a reading and runs. The machine page lists the other agents beside it, so each is listed once. */
export const hasUseRow = (a: AgentTileModel) => !!a.resources && !a.closed;

// ADR-0197 (t-11669 step 2, docs/ux/agent-resources.md section 5): in a machine's row, what each of its agents uses: a table sorted by CPU
// (or memory or name), the agents' sums, and what is left of the machine's own figure ("the rest of the machine": is it the agents, or
// something else). Only agents with a reading are listed; with none, nothing is drawn (an older node, or none that measures). The agent's
// name is the link, not the row. The order is worked out again at most every 5 s, so rows do not jump between readings.
const ORDER_MS = 5000;
const SORTS: { key: TableSort; label: string }[] = [{ key: 'name', label: 'agent-use-col-agent' }, { key: 'cpu', label: 'agent-use-col-cpu' }, { key: 'memory', label: 'agent-use-col-memory' }];

export function MachineAgentUse({ agents, figures, now, open, href }: { agents: readonly AgentTileModel[]; figures?: MachineFigures; now: number; open?: (id: string) => void; href?: (id: string) => string }) {
  const [sort, setSort] = useState<TableSort>('cpu');
  const rows = agents.flatMap((a) => (hasUseRow(a) && a.resources ? [{ id: a.id, name: a.name, resources: a.resources, tile: a }] : []));
  const table = machineTable(rows, figures, sort);
  const bucket = Math.floor(now / ORDER_MS);
  const idsKey = rows.map((r) => r.id).sort().join('\u0000');
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the order is kept for a bucket on purpose: the values move, the rows do not.
  const order = useMemo(() => table.rows.map((r) => r.id), [sort, idsKey, bucket]);
  if (rows.length === 0) return null;
  const byId = new Map(rows.map((r) => [r.id, r]));
  const shown = order.flatMap((id) => { const r = byId.get(id); return r ? [r] : []; });
  const cpuTitle = (permille: number) => [t('agent-use-cpu-title', { value: cpuWords(permille) }), cpusWords(permille, figures?.cpuCount ?? 0)].filter(Boolean).join(', ');
  const left = t('agent-use-col-left-title');
  return (
    <div className="agent-use" data-agent-use>
      <h4>{t('agent-use-table')}</h4>
      <table>
        <thead>
          <tr>
            {SORTS.map((c) => (
              <th key={c.key} scope="col" aria-sort={sort === c.key ? (c.key === 'name' ? 'ascending' : 'descending') : 'none'}>
                <button type="button" className="agent-use__sort" aria-label={t('agent-use-sort', { what: t(c.label) })} onClick={() => setSort(c.key)}>{t(c.label)}</button>
              </th>
            ))}
            <th scope="col">{t('agent-use-col-processes')}</th>
            <th scope="col" title={left}>{t('agent-use-col-left')}</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((r) => {
            // A reading older than a minute (its node stopped saying it, or the machine is away) stays, in italics, with its age as words.
            const stale = staleResources(r.resources, now);
            const age = stale ? t('agent-use-read', { time: agoWords(r.resources.atMs, now) }) : undefined;
            return (
            <tr key={r.id} data-stale={stale ? '' : undefined}>
              <td><span className="agent-use__who">
                <AgentAvatar accent={r.tile.accent} kind={r.tile.kind ?? r.tile.name} size="s" />
                {href
                  ? <a className="agent-use__agent" href={href(r.id)}>{visible(r.name)}</a>
                  : <button type="button" className="agent-use__agent" onClick={() => open?.(r.id)}>{visible(r.name)}</button>}
                <NoAskBadge agent={r.tile} nested />
                <StatusPill state={shownState(r.tile).state} label={shownState(r.tile).short} failed={endedWithError(r.tile)} />
              </span></td>
              <td data-label={t('agent-use-col-cpu')} title={[cpuTitle(r.resources.cpuPermille), age].filter(Boolean).join(' · ')}>{cpuWords(r.resources.cpuPermille)}{age && <span className="sr-only"> ({age})</span>}</td>
              <td data-label={t('agent-use-col-memory')}>{memoryWords(r.resources.memoryBytes) || '0 B'}</td>
              <td data-label={t('agent-use-col-processes')}>{r.resources.processes}</td>
              <td data-label={t('agent-use-col-left')} title={r.resources.outliving > 0 ? left : undefined}>{r.resources.outliving > 0 ? r.resources.outliving : ''}</td>
            </tr>
            );
          })}
        </tbody>
        {shown.length > 1 && <tfoot>
          <tr>
            <th scope="row">{t('agent-use-total')}</th>
            <td data-label={t('agent-use-col-cpu')}>{cpuWords(table.total.cpuPermille)}</td>
            <td data-label={t('agent-use-col-memory')}>{memoryWords(table.total.memoryBytes) || '0 B'}</td>
            <td data-label={t('agent-use-col-processes')}>{table.total.processes}</td>
            <td data-label={t('agent-use-col-left')}>{table.total.outliving > 0 ? table.total.outliving : ''}</td>
          </tr>
        </tfoot>}
      </table>
      {table.rest && <p className="agent-use__rest">{t('agent-use-rest', { value: cpuWords(table.rest.cpuPermille), size: memoryWords(table.rest.memoryBytes) || '0 B' })}</p>}
    </div>
  );
}
