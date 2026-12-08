import { t } from '../i18n';
import { Button } from './kit';
import { NONE, statusKey, type AccountRow } from '../net/accounts';

// ADR-0134 decision 4 (M3.10): which of the machine's accounts the agent starts with. "This machine's choice" sends nothing (the start is
// signed and sent exactly as before); an account sends its id; "The tool's own sign-in" sends `none` and is offered only when the machine
// chose an account for the kind (otherwise it is what the first entry already does). Render only: the choice is the parent's state.
export function AccountPick({ rows, value, onChange, onRefresh, disabled }: {
  rows: readonly AccountRow[] | 'loading' | 'failed';
  value: string;
  onChange: (next: string) => void;
  onRefresh: () => void;
  disabled?: boolean;
}) {
  const heading = <h2 className="m-0 text-strong font-semibold normal-case tracking-normal text-ink">{t('start-account')}</h2>;
  const refresh = <Button size="sm" onClick={onRefresh} disabled={disabled || rows === 'loading'}>{t('start-account-refresh')}</Button>;
  if (rows === 'loading') return <div className="grid gap-1.5" data-start-account="loading">{heading}<p className="muted m-0 text-caption">{t('start-account-loading')}</p></div>;
  if (rows === 'failed') {
    return <div className="grid gap-1.5" data-start-account="failed">{heading}
      <div className="flex items-center gap-2"><p role="note" className="m-0 flex-1 text-caption text-muted">{t('start-account-failed')}</p>{refresh}</div>
    </div>;
  }
  if (rows.length === 0) return null;
  const chosen = rows.find((r) => r.chosen);
  // The account this start would use: the one picked, or the machine's own choice for the kind.
  const using = value === NONE ? undefined : value ? rows.find((r) => r.id === value) : chosen;
  return <div className="grid gap-1.5" data-start-account="">
    {heading}
    {/* t-4533: in a narrow column "Look again" goes under the list rather than cutting its words. */}
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <select className="min-w-0 flex-1 basis-48" value={value} disabled={disabled} aria-label={t('start-account')} onChange={(e) => onChange(e.target.value)}>
        <option value="">{chosen ? t('start-account-machine', { label: chosen.label }) : t('start-account-own')}</option>
        {rows.map((r) => <option key={r.id} value={r.id}>{t('start-account-item', { label: r.label, state: t(statusKey(r.status)) })}</option>)}
        {chosen && <option value={NONE}>{t('start-account-own')}</option>}
      </select>
      {refresh}
    </div>
    {using?.status === 'needs-login' && <div role="note" data-start-account-login="" className="grid gap-1 text-caption text-muted">
      <span>{t('start-account-needs-login', { label: using.label })}</span>
      <code className="w-fit max-w-full select-all break-all rounded-s bg-surface-2 px-1.5 py-0.5 font-mono">agora node account login {using.id}</code>
    </div>}
  </div>;
}
