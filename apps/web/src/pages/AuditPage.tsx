import { useEffect, useState } from 'react';
import { actionKey } from './auditWords';
import { outcomeKind, outcomeMark, personId, type AuditResult, type AuditRow } from '../net/audit';
import { errorText } from '../net/errorText';
import { visible } from '../net/hidden';
import { getLanguage, t } from '../i18n';
import { CodeDetails } from '../components/CodeDetails';
import { SettingsCard } from '../components/SettingsCard';
import { browserName, originParts } from '../components/SignedIn';

// Who did what on this hub, newest first. The hub shows it to its owner only.
export function AuditPage({ load, machines = [] }: { load: (who: string) => Promise<AuditResult>; machines?: readonly { id: string; name: string }[] }) {
  // A machine is called by its name, as on every other page; one that is gone keeps its id.
  const named = (node: string) => visible(machines.find((m) => m.id === node)?.name.trim() || node);
  // Its id is said on hover; beside the name where nothing hovers, and where another machine has the same name.
  const shared = (node: string) => machines.some((m) => m.id !== node && visible(m.name.trim()) === named(node));
  const [who, setWho] = useState('');
  const [result, setResult] = useState<AuditResult | undefined>();
  // F519064: the person the shown result was asked for, so an empty one says it of them (not of the field while it is being typed).
  const [resultWho, setResultWho] = useState('');
  useEffect(() => {
    let live = true;
    const typed = who.trim();
    // The first owner is shown in words (`person`), so those words find them too.
    const asked = personId(typed) === personId(t('audit-role-owner')) ? OWNER : typed;
    // Said as the id that was asked for (F519062: the name typed, as the hub makes an id of it), or as typed when none can come of it.
    const done = (r: AuditResult) => { if (live) { setResult(r); setResultWho(personId(asked) || asked); } };
    const timer = setTimeout(() => { void load(asked).then(done, () => done({ ok: false, reason: 'failed' })); }, who ? 250 : 0);
    return () => { live = false; clearTimeout(timer); };
  }, [who, load]);
  return (
    <SettingsCard id="audit" icon="history" title={t('audit-title')}>
      <div className="grid gap-3 p-4">
        <p className="m-0 text-sm text-muted">{t('audit-intro')}</p>
        <label className="grid min-w-0 max-w-sm gap-1 text-sm">
          {t('audit-person')}
          <input className="min-w-0" value={who} onChange={(e) => setWho(e.target.value)} autoComplete="off" spellCheck={false} />
        </label>
      </div>
      {result === undefined ? null : !result.ok ? (
        <p className="m-0 px-4 pb-4" role="alert">{t(`audit-${result.reason}`)}</p>
      ) : result.rows.length === 0 ? (
        <p className="m-0 px-4 pb-4 text-muted">{resultWho ? t('audit-empty-person', { who: person(resultWho) }) : t('audit-empty')}</p>
      ) : (
        <ul className="m-0 grid min-w-0 list-none p-0">
          {result.rows.map((r) => {
            const decision = r.action.startsWith('approval.decision.');
            const outcome = outcomeKind(r.outcome);
            const mark = decision ? outcomeMark(r.outcome) : undefined;
            const action = actionLabel(r.action, r.count);
            const role = roleLabel(r);
            return (
              <li key={r.id} className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1 border-t border-line px-4 py-3 text-sm wrap-anywhere">
                <span className="muted">{new Date(r.atMs).toLocaleString(getLanguage())}</span>
                {/* K18: a reported decision whose device this hub does not know names the device instead of a person. */}
                {mark && !r.who && r.device
                  ? <span className="muted mono min-w-0 max-w-24 wrap-anywhere" title={t('audit-reported-device-hint')}>{visible(r.device)}</span>
                  : mark
                    // A reported decision is a claim the hub did not check: its person is not shown as firmly as one who acted here.
                    ? <span className="muted min-w-0 max-w-24 wrap-anywhere">{person(r.who)}</span>
                    : <strong className={decision ? 'min-w-0 max-w-24 wrap-anywhere' : undefined}>{person(r.who)}</strong>}
                {r.session ? <span className="muted mono" title={t('audit-session-hint')}>{t('audit-session', { id: r.session })}</span> : null}
                <span className="min-w-0 flex-1 basis-36 wrap-anywhere">{decision && r.agentId
                  ? t('audit-approval-from-agent', { kind: action, agent: visible(r.agentId) })
                  : action}</span>
                {r.node ? <span className={decision ? 'muted mono min-w-0 max-w-24 wrap-anywhere' : r.action === 'settings.set' || signInWay(r.action, r.node) ? 'muted' : 'muted mono'} title={isMachine(r) && named(r.node) !== visible(r.node) ? visible(r.node) : undefined}>{isMachine(r) ? <>{named(r.node)}{named(r.node) !== visible(r.node) && <span className={shared(r.node) ? undefined : 'hidden pointer-coarse:inline'} data-audit-machine-id="">{` · ${visible(r.node)}`}</span>}</> : visible(targetLabel(r.action, r.node))}</span> : null}
                {role ? <span className="muted">{role}</span> : outcome === 'problem' ? (
                  <span className="min-w-0 wrap-anywhere">
                    {problem(r, named) ?? t('audit-outcome-problem')} <CodeDetails code={r.outcome} />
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
      {result?.ok && result.older ? <p className="m-0 border-t border-line px-4 py-3 text-sm text-muted">{t('audit-older-left-out', { count: result.rows.length })}</p> : null}
    </SettingsCard>
  );
}

// The person who set this Agora up has the id `owner` until they are given a name.
const OWNER = 'owner';
const person = (who: string): string => who === OWNER ? t('audit-role-owner') : who;

// Only these two changes put a role in the outcome. A refusal of a user command is still a refusal.
function roleLabel(r: AuditRow): string | undefined {
  if (r.action !== 'user.add' && r.action !== 'user.role') return undefined;
  if (r.outcome === 'member' || r.outcome === 'viewer' || r.outcome === 'owner') return t(`audit-role-${r.outcome}`);
  return undefined;
}

// Activity keeps the machine and agent but no other error parameters.
const problem = (r: AuditRow, named: (node: string) => string): string | undefined => errorText(r.outcome, { ...(r.node ? { node_id: isMachine(r) ? named(r.node) : r.node } : {}), ...(r.agentId ? { agent_id: r.agentId } : {}) });

// A setting's row holds its key there and a sign-in's how it was done.
const isMachine = (r: AuditRow): boolean => r.action !== 'settings.set' && r.action !== 'sign_in';

// Only a sign-in's row: another action may carry a free name there (a plugin's folder called `code x`).
const signInWay = (action: string, node: string): string | undefined => action === 'sign_in' ? /^(code|passkey) \S/.exec(node)?.[1] : undefined;

// t-935: a setting's change names the setting by its key (the hub's `user_settings::KEYS`); the page says it in words.
function targetLabel(action: string, node: string): string {
  // A sign-in names how, from where and with which browser (`code 203.0.113.1 firefox/android`), as Where you're signed in says them.
  const way = signInWay(action, node);
  if (way) {
    const { address, browser } = originParts(node);
    return [t(way === 'code' ? 'signin-code' : 'settings-passkeys'), address, browser && browserName(browser)].filter(Boolean).join(' · ');
  }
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
