import { searchFold } from '../searchFold';
import { useEffect, useMemo, useState } from 'react';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { terminalPrefs } from '../terminal/prefs';
import { readHistory } from '../terminal/readHistory';
import type { TerminalSource } from '../terminal/source';
import { Icon } from './Icon';
import { isolated } from './pairChoice';

// Limit work even for one very long wrapped line or hidden controls that
// expand to escape sequences. Search covers the complete retained text.
const PAGE = 100;
const MAX_CHARS = 16384;

/** `away`: the agent's machine's name while it is not connected (t-10753). Its kept lines are asked for once it is back, never in the
 *  meantime (a request would wait for a machine that is not there), and the view says so instead of loading for ever. */
/** `ended` (t-13780): the agent has ended and its terminal is gone, as after a reload: no Terminal to go back to, and its machine may
 *  not have kept its output. */
export function TerminalHistory({ source, away, ended }: { source: TerminalSource; away?: string; ended?: boolean | 'while-reading' }) {
  const [lines, setLines] = useState<string[] | 'loading' | 'failed' | 'gone'>('loading');
  const [query, setQuery] = useState('');
  const [page, setPage] = useState(0);
  const [refresh, setRefresh] = useState(0);
  // An ended terminal cannot replace the lines already on screen, even after its machine reconnects.
  const kept = ended === 'while-reading' && Array.isArray(lines) && lines.length > 0;
  useEffect(() => {
    // Lines read before the machine went away stay shown; they are read again when it is back.
    if (kept || away !== undefined) return;
    setLines('loading');
    setPage(0);
    // agent-305: an ended agent's terminal is no longer in its machine's list: a short wait, it is the common case, not an error.
    return readHistory(source, terminalPrefs().scrollback, rows => setLines(rows ?? 'failed'), ended ? 3000 : undefined);
  }, [source, refresh, away, ended, kept]);
  const hits = useMemo(() => {
    if (!Array.isArray(lines)) return [];
    const term = searchFold(query);
    return term ? lines.filter(line => searchFold(line).includes(term)) : lines;
  }, [lines, query]);
  const pages = useMemo(() => {
    const result: string[] = [];
    let current = '', rows = 0;
    for (let i = hits.length - 1; i >= 0; i--) {
      let line = hits[i] ?? '';
      if (rows && (rows >= PAGE || current.length + line.length >= MAX_CHARS)) {
        result.push(current); current = ''; rows = 0;
      }
      while (line.length > MAX_CHARS) {
        let at = line.length - MAX_CHARS;
        if (line.charCodeAt(at) >= 0xdc00 && line.charCodeAt(at) <= 0xdfff) at++;
        result.push(line.slice(at));
        line = line.slice(0, at);
      }
      current = rows++ ? line + '\n' + current : line;
    }
    if (rows) result.push(current);
    return result;
  }, [hits]);
  return <section className="flex h-full min-h-0 min-w-0 flex-col gap-2 p-2" data-terminal-history="">
    <div className="flex flex-wrap items-center gap-2">
      <Icon name="history" /><h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('terminal-past')}</h3>
      <input type="search" className="min-w-0 flex-1 basis-40 rounded-s border border-line bg-surface-1 px-2 py-1 text-sm text-ink"
        aria-label={t('terminal-find')} placeholder={t('terminal-find')} value={query} onChange={e => { setQuery(e.target.value); setPage(0); }} />
      <button type="button" className="ide-iconbtn pointer-coarse:size-11" aria-label={t('terminal-past-refresh')} title={t('terminal-past-refresh')}
        disabled={kept || lines === 'loading' || away !== undefined} onClick={() => setRefresh(refresh + 1)}><Icon name="refresh" /></button>
    </div>
    {/* t-13964: an ended agent's note speaks of the lines shown, so it waits until there are some. */}
    {!(lines === 'gone' || ended && !(Array.isArray(lines) && lines.length > 0)) && <p className="m-0 text-xs text-muted">{t(kept ? 'terminal-past-kept' : ended ? 'terminal-past-ended' : 'terminal-past-limit')}</p>}
    {hits.length ? <>
      <div className="flex items-center justify-between gap-1 text-xs tabular-nums">
        <button type="button" className="ide-chip pointer-coarse:min-h-11" disabled={page + 1 >= pages.length} onClick={() => setPage(page + 1)}>{t('terminal-past-older')}</button>
        <span aria-live="polite">{pages.length - page} / {pages.length}</span>
        <button type="button" className="ide-chip pointer-coarse:min-h-11" disabled={!page} onClick={() => setPage(page - 1)}>{t('terminal-past-newer')}</button>
      </div>
      <pre key={page} tabIndex={0} dir="ltr" className="m-0 min-h-0 flex-1 overflow-auto rounded-m border border-line bg-surface-0 p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap [overflow-wrap:anywhere]">{visible(pages[page] ?? '')}</pre>
    </> : <p role="status" className="m-auto max-w-sm text-center text-sm text-muted">
      {lines === 'loading' && away !== undefined ? t('terminal-past-away', { name: isolated(away) }) : t(lines === 'loading' ? 'chat-older-loading' : lines === 'gone' || lines === 'failed' && ended ? 'terminal-past-ended-failed' : lines === 'failed' ? 'terminal-past-failed' : lines.length ? 'terminal-find-none' : 'terminal-past-empty')}
    </p>}
  </section>;
}
