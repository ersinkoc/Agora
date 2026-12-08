import { t } from '../i18n';
import { Button } from './kit';
import { Icon } from './Icon';
import { ago } from '../net/time';
import { startable, type SessionRow } from '../net/sessions';

// ADR-0154: which conversation the agent starts with. "New conversation" (the default, value '') starts as before; an earlier one of the
// kind in this folder starts with the tool's own resume. A conversation an agent of the machine holds is shown but not offered: "Go to it"
// opens that agent (whose card resumes it when a restart stopped it). Render only: the choice is the parent's state.
export function SessionPick({ rows, value, onChange, onRefresh, onOpen, now, disabled, fill }: {
  rows: readonly SessionRow[] | 'loading' | 'failed';
  value: string;
  onChange: (next: string) => void;
  onRefresh: () => void;
  // Opens an agent of this machine by its id there; absent, no "Go to it".
  onOpen?: (agentId: string) => void;
  now: number;
  disabled?: boolean;
  // t-4533: in the wide start window the list takes the rest of its column and scrolls inside itself, so the column does not.
  fill?: boolean;
}) {
  const heading = <h2 className="m-0 text-strong font-semibold normal-case tracking-normal text-ink">{t('start-session')}</h2>;
  const refresh = <Button size="sm" onClick={onRefresh} disabled={disabled || rows === 'loading'}>{t('start-session-refresh')}</Button>;
  if (rows === 'loading') return <div className="grid gap-1.5" data-start-session="loading">{heading}<p className="muted m-0 text-caption">{t('start-session-loading')}</p></div>;
  if (rows === 'failed') {
    return <div className="grid gap-1.5" data-start-session="failed">{heading}
      <div className="flex items-center gap-2"><p role="note" className="m-0 flex-1 text-caption text-muted">{t('start-session-failed')}</p>{refresh}</div>
    </div>;
  }
  if (rows.length === 0) return null;
  const picked = rows.find((r) => r.id === value);
  const badge = (r: SessionRow) => r.state === 'running' || r.state === 'still-running' ? t('start-session-open')
    : r.state === 'interrupted' ? t('start-session-interrupted') : r.state === 'recent' ? t('start-session-recent-tag') : '';
  // One column no wider than its parent (minmax(0, 1fr)), so a long title ends in an ellipsis instead of being cut at the edge (t-4533).
  return <div className={`grid grid-cols-[minmax(0,1fr)] gap-1.5${fill ? ' min-[56rem]:min-h-36 min-[56rem]:flex-1 min-[56rem]:grid-rows-[auto_minmax(0,1fr)_auto]' : ''}`} data-start-session="">
    <div className="flex items-center gap-2">{heading}<span className="flex-1" />{refresh}</div>
    <ul role="radiogroup" aria-label={t('start-session')} className={`m-0 grid max-h-56 list-none grid-cols-[minmax(0,1fr)] content-start gap-0.5 overflow-y-auto p-0${fill ? ' min-[56rem]:max-h-none' : ''}`}>
      <li><button type="button" role="radio" aria-checked={value === ''} aria-current={value === '' ? 'true' : undefined} className="kit-row py-1.5" disabled={disabled} onClick={() => onChange('')}>
        <Icon name="plus" className="size-4 text-muted" /><span className="kit-row__label">{t('start-session-new')}</span>
        {value === '' && <Icon name="check" className="size-4 text-accent" />}
      </button></li>
      {rows.map((r) => {
        const free = startable(r);
        const tag = badge(r);
        return <li key={r.id} className="flex items-center gap-1" data-session-state={r.state}>
          <button type="button" role="radio" aria-checked={value === r.id} aria-current={value === r.id ? 'true' : undefined} className={`kit-row min-w-0 flex-1 py-1.5${free ? '' : ' opacity-70'}`} disabled={disabled || !free}
            title={r.id} onClick={() => onChange(r.id)}>
            <Icon name="history" className="size-4 text-muted" />
            <span className="min-w-0 flex-1">
              <span dir="auto" className="block truncate">{r.title || t('start-session-untitled')}</span>
              <span className="block truncate text-caption text-muted">{ago(r.updatedAtMs, now)}{tag ? ` · ${tag}` : ''}</span>
            </span>
            {value === r.id && <Icon name="check" className="size-4 text-accent" />}
          </button>
          {!free && r.agentId && onOpen && <Button size="sm" disabled={disabled} onClick={() => onOpen(r.agentId)}>{t('start-session-go')}</Button>}
        </li>;
      })}
    </ul>
    {picked?.state === 'recent' && <p role="note" data-start-session-recent="" className="m-0 text-caption text-muted">{t('start-session-recent')}</p>}
  </div>;
}
