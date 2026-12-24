import { createContext, useEffect, useMemo, useRef, useState } from 'react';
import { TaskRefText } from './TaskRef';
import { t } from '../i18n';
import { allAgents, audience, dimensions, limits, messageSize, type Dimension, type Draft, type EveryoneAccess, type Receipt } from '../net/everyone';
import { visible } from '../net/hidden';
import { when } from '../net/time';
import { TEAM_CHAT_MAX_BYTES } from '../net/teamChatPost';
import { draftsCleared, keepDraft, takeKeptDraft } from '../net/reloadDrafts';
import { Button } from './kit';
import { Icon } from './Icon';
import './everyone.css';

export const Everyone = createContext<EveryoneAccess | undefined>(undefined);
/** A line under the composer: its key and the words it takes. */
type Issue = { key: string; args?: Record<string, string | number> };

/** ADR-0192 (t-10734): the hub's rate refusal says how many an hour and, from a hub that sends `retry_after_s`, when the person can
 * send again (minutes rounded up from a minute on); an older hub's refusal keeps the general text. */
export function rateIssue(params: Record<string, unknown> | undefined): Issue {
  const seconds = Number(params?.retry_after_s);
  const limit = String(params?.limit ?? '6');
  if (!Number.isFinite(seconds) || seconds <= 0) return { key: 'everyone-rate' };
  const whole = Math.ceil(seconds);
  return whole < 60 ? { key: 'everyone-rate-seconds', args: { limit, seconds: whole } }
    : { key: 'everyone-rate-minutes', args: { limit, minutes: Math.ceil(whole / 60) } };
}
const headings = { projectIds: 'shell-group-projects', nodeIds: 'shell-group-machines', kinds: 'everyone-kinds' };
// Everyone is one hub-wide room. The draft owner handles hub/person changes and Lock.
const bodyDraftKey = 'everyone:body';

export function EveryoneRoom({ access, phone = false }: { access: EveryoneAccess; phone?: boolean }) {
  const [scope, setScope] = useState(allAgents);
  const [body, setBody] = useState('');
  const [minutes, setMinutes] = useState(60);
  const [wake, setWake] = useState(false);
  const [busy, setBusy] = useState(false);
  const inFlight = useRef(false);
  const retry = useRef<{ key: string; draft: Draft } | undefined>(undefined);
  const latestBody = useRef('');
  const keepOnLeave = useRef(true);
  const draftEra = useRef(draftsCleared());
  const [result, setResult] = useState<Receipt | Issue>();
  useEffect(() => {
    const saved = takeKeptDraft(bodyDraftKey);
    if (typeof saved === 'string') {
      latestBody.current = saved;
      setBody(saved);
    }
    return () => {
      if (draftEra.current === draftsCleared() && keepOnLeave.current && !inFlight.current && latestBody.current.trim()) {
        keepDraft(bodyDraftKey, latestBody.current);
      }
    };
  }, []);
  const { fleet, machines, history, runs } = access;
  const target = useMemo(() => audience(fleet, machines, scope, runs), [fleet, machines, scope, runs]);
  const { text, bytes, valid } = messageSize(body);
  const tooMany = target.matched > 1000;
  const ready = target.count > 0 || target.offline > 0;
  const canSend = valid && !tooMany && ready;
  const now = Date.now();
  const reach = t('everyone-count', { count: target.count, machines: target.machines });
  const issue: Issue | undefined = tooMany ? { key: 'everyone-limit' } : bytes > TEAM_CHAT_MAX_BYTES ? { key: 'team-chat-post-too-long' }
    : bytes && !valid ? { key: 'everyone-invalid' } : result && 'key' in result ? result : undefined;

  function edit() {
    retry.current = undefined;
    setResult(undefined);
  }
  function toggle(d: Dimension, id?: string) {
    edit();
    const list = scope[d];
    const next = !id ? [] : list.includes(id) ? list.filter(x => x !== id) : [...list, id];
    setScope({ ...scope, [d]: next });
  }
  async function send() {
    if (!canSend || inFlight.current) return;
    inFlight.current = true;
    keepOnLeave.current = false;
    keepDraft(bodyDraftKey, undefined);
    setBusy(true);
    setResult(undefined);
    try {
      // A retry preserves the deadline as well as the request key.
      const request = retry.current ??= {
        key: crypto.getRandomValues(new Uint32Array(4)).join('-'),
        draft: { scope, body: text, wake, deadlineMs: Date.now() + minutes * 60_000 },
      };
      const receipt = await access.post(request.draft, request.key);
      retry.current = undefined;
      latestBody.current = '';
      setBody('');
      setWake(false);
      setResult(receipt);
    } catch (e) {
      const error = e as { code?: string; params?: Record<string, string> } | undefined;
      // These replies prove the hub refused the post; a lost connection leaves its outcome unknown.
      keepOnLeave.current = error?.code === 'rate.limited' || error?.code === 'auth.forbidden'
        || error?.code === 'mesh.body_too_large'
        || (error?.code === 'protocol.invalid_message' && error?.params?.field === 'scope');
      setResult(error?.code === 'rate.limited' ? (String(error.params?.limit) === '32' ? { key: 'everyone-queue' } : rateIssue(error.params))
        : { key: error?.code === 'auth.forbidden' ? 'everyone-forbidden'
          : error?.params?.field === 'scope' ? 'everyone-limit'
          : error?.code === 'mesh.body_too_large' ? 'team-chat-post-too-long' : 'team-chat-post-failed' });
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  return <section className="everyone-room" data-everyone="" aria-label={t('everyone-room')}>
    <div className="everyone-inner">
      <header className="flex items-center gap-3">
        <span className="everyone-mark"><Icon name="globe" className="size-5" /></span>
        <div className="min-w-0">
          {!phone && <h2 className="m-0 text-page font-semibold">{t('everyone-room')}</h2>}
          <div className="text-muted" data-reach="">{reach}</div>
        </div>
      </header>
      <form className="everyone-form" onSubmit={e => { e.preventDefault(); void send(); }}>
        <fieldset disabled={busy} className="everyone-options">
          {dimensions.map(d => <div key={d} role="group" aria-label={t(headings[d])} className="everyone-dimension">
            <span className="font-medium">{t(headings[d])}</span>
            <div className="everyone-chips">
              <button type="button" aria-pressed={!scope[d].length} onClick={() => toggle(d)}>{t('changes-filter-all')}</button>
              {[...target.labels[d]].map(([id, label]) => {
                const selected = scope[d].includes(id);
                return <button type="button" key={id} title={visible(label)} data-dimension={d} aria-pressed={selected}
                  disabled={!selected && scope[d].length >= limits[d]} onClick={() => toggle(d, id)}>
                  {selected && <Icon name="check" className="size-3 flex-none" />}<bdi className="truncate">{visible(label)}</bdi>
                </button>;
              })}
            </div>
          </div>)}
          <label className="grid gap-1 font-medium">{t('team-chat-post-body')}
            <textarea rows={4} value={body} placeholder={t('team-chat-post-placeholder')} onChange={e => { edit(); latestBody.current = e.target.value; keepOnLeave.current = true; setBody(e.target.value); }} />
          </label>
          <div className="everyone-delivery">
            <label><input type="checkbox" checked={wake} onChange={e => { edit(); setWake(e.target.checked); }} />{t('everyone-wake')}</label>
            <label>{t('everyone-keep')}
              <select value={minutes} onChange={e => { edit(); setMinutes(Number(e.target.value)); }}>
                {[5, 15, 30, 60, 180, 360, 720, 1440].map(n => <option key={n} value={n}>{n < 60 ? t('quota-window-minutes', { minutes: n }) : t('preview-hours', { hours: n / 60 })}</option>)}
              </select>
            </label>
          </div>
          {wake && <p className="m-0 text-muted">{t('everyone-consent')}</p>}
          {target.offline > 0 && <p className="m-0 text-muted">{t('everyone-offline', { count: target.offline })}</p>}
        </fieldset>
        <footer className="flex flex-wrap items-center justify-end gap-3">
          <div className="me-auto min-w-0" role="status">
            {issue ? <span className="text-danger">{t(issue.key, issue.args)}</span>
              : result && !('key' in result) ? <span>{t('everyone-receipt', { count: result.delivered, machines: result.waiting })}</span>
              : !ready ? <span className="text-muted">{t('everyone-none')}</span> : null}
          </div>
          <span className="text-caption text-muted tabular-nums">{t('everyone-bytes', { count: bytes })}</span>
          <Button type="submit" variant="primary" title={reach} disabled={!canSend || busy}>{t('team-chat-post-send')}</Button>
        </footer>
      </form>
      <h3 className="m-0 text-strong font-semibold">{t('everyone-history')}</h3>
      {!history.length && <p className="m-0 text-muted">{t('everyone-empty')}</p>}
      {history.map(m => <article key={m.id} className="everyone-message">
        <div className="flex flex-wrap items-baseline gap-2"><strong>{visible(m.name)}</strong>
          <span className="text-muted text-caption">{when(m.at, now)}</span>
          <span className="ms-auto text-muted">{t('everyone-delivered', { count: m.delivered })}</span>
        </div>
        <p dir="auto" className="m-0 whitespace-pre-wrap"><TaskRefText text={m.body} /></p>
        <div className="text-muted text-caption">{m.wake && <Icon name="bell" className="me-1 inline size-3" />}{dimensions.map(d => m.scope[d].length ? t(headings[d]) + ' · ' + m.scope[d].map(id => visible(target.labels[d].get(id) ?? id)).join(', ') : '').filter(Boolean).join(' / ') || t('everyone-room')}</div>
      </article>)}
    </div>
  </section>;
}
