import { searchFold } from '../searchFold';
import { useEffect, useMemo, useState } from 'react';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { terminalPrefs } from '../terminal/prefs';
import type { LastScreen } from '../terminal/lastScreen';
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
/** `ended` (t-13780): the agent has ended and its terminal has closed, as after a reload: no Terminal to go back to, and its machine may
 *  not have kept its output. */
export function TerminalHistory({ source, away, ended }: { source: TerminalSource; away?: string; ended?: boolean | 'while-reading' }) {
  const [lines, setLines] = useState<string[] | 'loading' | 'failed' | 'gone'>('loading');
  const [last, setLast] = useState<{ source: TerminalSource; screen: LastScreen; failed?: boolean }>();
  const screen = ended === true && last?.source === source ? last.screen : undefined;
  const [query, setQuery] = useState('');
  const [page, setPage] = useState(0);
  const [refresh, setRefresh] = useState(0);
  // An ended terminal cannot replace the lines already on screen, even after its machine reconnects.
  const kept = ended === 'while-reading' && Array.isArray(lines) && lines.length > 0;
  useEffect(() => {
    // Lines read before the machine went away stay shown; they are read again when it is back.
    if (kept || away !== undefined) return;
    if (!screen) setLines('loading');
    setPage(0);
    return readHistory(source, terminalPrefs().scrollback, (rows, result) => {
      if (screen && !result && rows !== 'denied') {
        setLast({ source, screen, failed: true });
        return;
      }
      setLast(result ? { source, screen: result } : undefined);
      setLines(rows === 'denied' ? 'gone' : rows ?? 'failed');
    }, ended ? 3000 : undefined, ended === true);
  }, [source, refresh, away, ended, kept]);
  const hits = useMemo(() => {
    if (!Array.isArray(lines)) return { history: [], final: [] };
    const term = searchFold(query);
    const filter = (rows: string[]) => term ? rows.filter(line => searchFold(line).includes(term)) : rows;
    return { history: filter(lines), final: filter(screen?.rows ?? []) };
  }, [lines, query, screen]);
  const pages = useMemo(() => {
    const result: { history: string; final: string }[] = [];
    let current = { history: '', final: '' }, rows = 0;
    const flush = () => {
      result.push(current);
      current = { history: '', final: '' };
      rows = 0;
    };
    for (const part of ['final', 'history'] as const) {
      const lines = hits[part];
      for (let i = lines.length - 1; i >= 0; i--) {
        let line = lines[i] ?? '';
        if (rows && (rows >= PAGE || current.history.length + current.final.length + line.length >= MAX_CHARS)) flush();
        while (line.length > MAX_CHARS) {
          let at = line.length - MAX_CHARS;
          if (line.charCodeAt(at) >= 0xdc00 && line.charCodeAt(at) <= 0xdfff) at++;
          current[part] = line.slice(at);
          flush();
          line = line.slice(0, at);
        }
        current[part] = i < lines.length - 1 && rows ? line + '\n' + current[part] : line;
        rows++;
      }
    }
    if (rows) flush();
    return result;
  }, [hits]);
  const shown = pages[page];
  // t-13964: its machine no longer has an ended agent's output, so there is nothing to find; Refresh stays, and the field with new lines.
  const gone = lines === 'gone' || lines === 'failed' && !!ended;
  return <section className="flex h-full min-h-0 min-w-0 flex-col gap-2 p-2" data-terminal-history="">
    <div className="flex flex-wrap items-center gap-2">
      <Icon name="history" /><h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('terminal-past')}</h3>
      {!gone && <input type="search" className="min-w-0 flex-1 basis-40 rounded-s border border-input-line bg-input px-2 py-1 text-sm text-ink"
        aria-label={t('terminal-find')} placeholder={t('terminal-find')} value={query} onChange={e => { setQuery(e.target.value); setPage(0); }} />}
      <button type="button" className="ide-iconbtn pointer-coarse:size-11" aria-label={t('terminal-past-refresh')} title={t('terminal-past-refresh')}
        disabled={kept || lines === 'loading' || away !== undefined} onClick={() => setRefresh(refresh + 1)}><Icon name="refresh" /></button>
    </div>
    {/* t-13964: an ended agent's note speaks of the lines shown, so it waits until there are some. */}
    {screen && <p className="m-0 text-xs text-muted">{screen.exitCode === undefined ? t('terminal-last-note') : t('terminal-last-exit', { code: screen.exitCode })}</p>}
    {screen && last?.failed && <p role="status" className="m-0 text-xs text-muted">{t('terminal-last-stale')}</p>}
    {!screen && !(lines === 'gone' || ended && !(Array.isArray(lines) && lines.length > 0)) && <p className="m-0 text-xs text-muted">{t(kept ? 'terminal-past-kept' : ended ? 'terminal-past-ended' : 'terminal-past-limit')}</p>}
    {shown ? <>
      <div className="flex items-center justify-between gap-1 text-xs tabular-nums">
        <button type="button" className="ide-chip pointer-coarse:min-h-11" disabled={page + 1 >= pages.length} onClick={() => setPage(page + 1)}>{t('terminal-past-older')}</button>
        <span aria-live="polite">{pages.length - page} / {pages.length}</span>
        <button type="button" className="ide-chip pointer-coarse:min-h-11" disabled={!page} onClick={() => setPage(page - 1)}>{t('terminal-past-newer')}</button>
      </div>
      <div key={page} tabIndex={0} dir="ltr" className="min-h-0 flex-1 overflow-auto rounded-m border border-edge bg-surface-0 p-3 text-xs leading-relaxed">
        {shown.history && <pre className="m-0 font-mono whitespace-pre-wrap [overflow-wrap:anywhere]">{visible(shown.history)}</pre>}
        {shown.final && <>
          <h4 className="my-1 text-xs text-muted normal-case tracking-normal">{t(screen?.alternate ? 'terminal-last-alternate' : 'terminal-last-screen')}</h4>
          <pre data-last-screen="" className="m-0 font-mono whitespace-pre">{visible(shown.final)}</pre>
        </>}
      </div>
    </> : <p role="status" className="m-auto max-w-sm text-center text-sm text-muted">
      {lines === 'loading' && away !== undefined ? t('terminal-past-away', { name: isolated(away) }) : t(lines === 'loading' ? 'chat-older-loading' : gone ? 'terminal-past-ended-failed' : lines === 'failed' ? 'terminal-past-failed' : lines.length || screen?.rows.length ? 'terminal-find-none' : 'terminal-past-empty')}
    </p>}
  </section>;
}
