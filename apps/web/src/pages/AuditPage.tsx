import { useEffect, useState } from 'react';
import { actionKey, outcomeKind, outcomeMark, type AuditResult, type AuditRow } from '../net/audit';
import { errorText } from '../net/errorText';
import { getLanguage, t } from '../i18n';
import { CodeDetails } from '../components/CodeDetails';
import { PageFrame } from './PageFrame';

// Who did what on this hub, newest first. The hub shows it to its owner only.
export function AuditPage({ load, onBack }: { load: (who: string) => Promise<AuditResult>; onBack: () => void }) {
  const [who, setWho] = useState('');
  const [result, setResult] = useState<AuditResult | undefined>();
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => { void load(who.trim()).then((r) => { if (live) setResult(r); }, () => { if (live) setResult({ ok: false, reason: 'failed' }); }); }, who ? 250 : 0);
    return () => { live = false; clearTimeout(timer); };
  }, [who, load]);
  return (
    <PageFrame title={t('audit-title')} onBack={onBack}>
      <p className="muted">{t('audit-intro')}</p>
      <label>
        <span className="muted">{t('audit-person')}</span>{' '}
        <input value={who} onChange={(e) => setWho(e.target.value)} autoComplete="off" spellCheck={false} />
      </label>
      {result === undefined ? null : !result.ok ? (
        <p role="alert">{t(`audit-${result.reason}`)}</p>
      ) : result.rows.length === 0 ? (
        <p className="muted">{t('audit-empty')}</p>
      ) : (
        <ul className="machines">
          {result.rows.map((r) => {
            const decision = r.action.startsWith('approval.decision.');
            const outcome = outcomeKind(r.outcome);
            const mark = decision ? outcomeMark(r.outcome) : undefined;
            const action = actionLabel(r.action, r.count);
            const role = roleLabel(r);
            return (
              <li key={r.id} className={decision ? 'machine gap-x-2 gap-y-2 md:flex-nowrap' : 'machine'}>
                <span className="muted">{new Date(r.atMs).toLocaleString(getLanguage())}</span>
                {/* K18: a reported decision whose device this hub does not know names the device instead of a person. */}
                {mark && !r.who && r.device
                  ? <span className="muted mono min-w-0 max-w-24 wrap-anywhere" title={t('audit-reported-device-hint')}>{r.device}</span>
                  : mark
                    // A reported decision is a claim the hub did not check: its person is not shown as firmly as one who acted here.
                    ? <span className="muted min-w-0 max-w-24 wrap-anywhere">{r.who}</span>
                    : <strong className={decision ? 'min-w-0 max-w-24 wrap-anywhere' : undefined}>{r.who}</strong>}
                {r.session ? <span className="muted mono" title={t('audit-session-hint')}>{t('audit-session', { id: r.session })}</span> : null}
                <span className={decision ? 'min-w-0 wrap-anywhere md:flex-1' : undefined}>{decision && r.agentId
                  ? t('audit-approval-from-agent', { kind: action, agent: r.agentId })
                  : action}</span>
                {r.node ? <span className={decision ? 'muted mono min-w-0 max-w-24 wrap-anywhere' : r.action === 'settings.set' ? 'muted' : 'muted mono'}>{targetLabel(r.action, r.node)}</span> : null}
                {role ? <span className="muted">{role}</span> : outcome === 'problem' ? (
                  <span className="min-w-0 wrap-anywhere">
                    {problem(r) ?? t('audit-outcome-problem')} <CodeDetails code={r.outcome} />
                  </span>
                ) : (
                  <span className={decision ? 'muted shrink-0 whitespace-nowrap md:min-w-24 md:text-end' : 'muted'}>
                    {t(`audit-outcome-${outcome}`)}
                    {/* K18: reported by the machine, not through this window: a claim the hub did not check, said so on hover. */}
                    {mark ? <span className="muted" title={t(`audit-outcome-mark-${mark}-hint`)}>{' · '}{t(`audit-outcome-mark-${mark}`)}</span> : null}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </PageFrame>
  );
}

// Only these two changes put a role in the outcome. A refusal of a user command is still a refusal.
function roleLabel(r: AuditRow): string | undefined {
  if (r.action !== 'user.add' && r.action !== 'user.role') return undefined;
  if (r.outcome === 'member' || r.outcome === 'viewer' || r.outcome === 'owner') return t(`audit-role-${r.outcome}`);
  return undefined;
}

// Activity keeps the machine and agent but no other error parameters.
const problem = (r: AuditRow): string | undefined => errorText(r.outcome, { ...(r.node ? { node_id: r.node } : {}), ...(r.agentId ? { agent_id: r.agentId } : {}) });

// t-935: a setting's change names the setting by its key (the hub's `user_settings::KEYS`); the page says it in words.
function targetLabel(action: string, node: string): string {
  if (action !== 'settings.set') return node;
  const key = `audit-setting-${node.replace(/_/g, '-')}`;
  const text = t(key);
  return text === key ? node : text;
}

function actionLabel(action: string, count?: number): string {
  // K14: a minute of terminal input in one row, with how many inputs it stands for.
  if (count !== undefined) return t('audit-action-terminalinput-count', { count });
  const key = actionKey(action);
  const text = t(key);
  // A command this build has no words for is shown as the hub named it.
  return text === key ? action : text;
}
