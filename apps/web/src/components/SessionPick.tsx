import { t } from '../i18n';
import { StartRefresh } from './StartRefresh';
import { StartInfo } from './StartInfo';
import { Icon } from './Icon';
import { ago } from '../net/time';
import { startable, type SessionRow } from '../net/sessions';

// The start of a conversation's id, enough to tell two apart; the whole of it is in the row's title.
const shortId = (id: string) => id.slice(0, 8);

// ADR-0154: which conversation the agent starts with. "New conversation" (the default, value '') starts as before; an earlier one of the
// kind in this folder starts with the tool's own resume. A conversation an agent of the machine holds is shown but not offered: "Go to its agent"
// opens that agent (whose card resumes it when a restart stopped it). Render only: the choice is the parent's state.
export function SessionPick({ rows, value, onChange, onRefresh, onOpen, now, disabled }: {
  rows: readonly SessionRow[] | 'loading' | 'failed';
  value: string;
  onChange: (next: string) => void;
  onRefresh: () => void;
  // Opens an agent of this machine by its id there; absent, no "Go to its agent".
  onOpen?: (agentId: string) => void;
  now: number;
  disabled?: boolean;
}) {
  const heading = <h3 className="m-0 text-strong font-semibold normal-case tracking-normal text-ink">{t('start-session')}</h3>;
  const refresh = <StartRefresh label={t('start-session-refresh')} onClick={onRefresh} disabled={disabled || rows === 'loading'} />;
  if (rows === 'loading') return <div className="grid gap-1.5" data-start-session="loading">{heading}<p className="muted m-0 text-caption">{t('start-session-loading')}</p></div>;
  if (rows === 'failed') {
    return <div className="grid gap-1.5" data-start-session="failed">{heading}
      <div className="flex items-center gap-2"><p role="note" className="m-0 flex-1 text-caption text-muted">{t('start-session-failed')}</p>{refresh}</div>
    </div>;
  }
  if (rows.length === 0) {
    return <div className="grid gap-1.5" data-start-session="empty">{heading}
      <div className="flex items-center gap-2"><p role="note" className="m-0 flex-1 text-caption text-muted">{t('start-session-empty')}</p>{refresh}</div>
      {/* ADR-0154 Amendment A: only the kind's own storage folder is read. */}
      <p className="m-0 text-caption text-muted">{t('start-session-empty-elsewhere')}</p>
    </div>;
  }
  const picked = rows.find((r) => r.id === value);
  const badge = (r: SessionRow) => r.state === 'running' || r.state === 'still-running' ? t('start-session-open')
    : r.state === 'interrupted' ? t('start-session-interrupted') : r.state === 'recent' ? t('start-session-recent-tag') : '';
  // One column no wider than its parent (minmax(0, 1fr)), so a long title ends in an ellipsis instead of being cut at the edge (t-4533).
  return <div className="grid grid-cols-[minmax(0,1fr)] gap-1.5" data-start-session="">
    <div className="flex items-center gap-2">{heading}<span className="flex-1" />{refresh}</div>
    <ul role="radiogroup" data-scrolls={rows.length > 3 || undefined} aria-label={t('start-session')} className="m-0 grid max-h-[10.5rem] list-none grid-cols-[minmax(0,1fr)] content-start overflow-y-auto p-0">
      {rows.map((r) => {
        const free = startable(r);
        const tag = badge(r);
        return <li key={r.id} className="start-session" data-session-state={r.state} data-chosen={value === r.id ? '' : undefined} data-held={free ? undefined : ''}>
          <button type="button" role="radio" aria-checked={value === r.id} className="start-session__main" disabled={disabled || !free}
            title={r.id} onClick={() => onChange(r.id)}>
            <span className="min-w-0 flex-1">
              <span dir="auto" className="start-session__title">{r.title || t('start-session-untitled')}</span>
              <span className="flex min-w-0 gap-1.5 text-caption text-muted"><code dir="ltr" data-session-code="" className="flex-none font-mono">{shortId(r.id)}</code><span className="truncate">{ago(r.updatedAtMs, now)}{tag ? ` · ${tag}` : ''}</span></span>
            </span>
            {value === r.id && <Icon name="check" className="size-4 flex-none text-accent" />}
          </button>
          {!free && r.agentId && onOpen && <button type="button" className="start-session__go" disabled={disabled} onClick={() => onOpen(r.agentId)}><span>{t('start-session-go')}</span><Icon name="move" className="size-3.5 flex-none rtl:rotate-180" /></button>}
        </li>;
      })}
    </ul>
    {/* Two programs on one conversation can spoil it: said as a warning of one line, in red (ADR-0102:
        amber is only "needs you"), what can go wrong behind its (i). */}
    {picked?.state === 'recent' && <div data-start-session-recent="" className="start-check start-warning"><Icon name="warn" className="size-4 flex-none" /><span role="alert" className="min-w-0 flex-1">{t('start-session-recent-title')}</span>
      <StartInfo about={t('start-session-recent-title')} text={t('start-session-recent')} /></div>}
  </div>;
}
