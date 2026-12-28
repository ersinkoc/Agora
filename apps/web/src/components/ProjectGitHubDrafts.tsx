import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { agora } from '../gen/agora.js';
import { getLanguage, t } from '../i18n';
import { useWindowDraft } from './useWindowDraft';
import { keepDraft, keptDraft } from '../net/reloadDrafts';
import { mayHaveHappened } from '../net/errorText';
import { answerLost } from '../net/requestKey';
import { visible } from '../net/hidden';
import { CommandError, type CommandBody } from '../net/live';
import { num } from '../net/view';
import { signGitHubAction } from '../net/githubAction';
import type { Device } from '../net/approval';

const Kind = agora.v1.GitHubItemKind;
const Op = agora.v1.GitHubActionOperation;
const Delivery = agora.v1.GitHubDeliveryState;
const OPERATIONS = {
  [Op.GIT_HUB_ACTION_OPERATION_PULL_APPROVE]: 'github-action-approve',
  [Op.GIT_HUB_ACTION_OPERATION_PULL_REQUEST_CHANGES]: 'github-action-request-changes',
  [Op.GIT_HUB_ACTION_OPERATION_PULL_COMMENT]: 'github-action-review-comment',
  [Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT]: 'github-action-issue-comment',
  [Op.GIT_HUB_ACTION_OPERATION_ISSUE_CLOSE]: 'github-action-close',
  [Op.GIT_HUB_ACTION_OPERATION_ISSUE_REOPEN]: 'github-action-reopen',
};
const PULL = [Op.GIT_HUB_ACTION_OPERATION_PULL_APPROVE, Op.GIT_HUB_ACTION_OPERATION_PULL_REQUEST_CHANGES, Op.GIT_HUB_ACTION_OPERATION_PULL_COMMENT] as const;
const ISSUE = [Op.GIT_HUB_ACTION_OPERATION_ISSUE_COMMENT, Op.GIT_HUB_ACTION_OPERATION_ISSUE_CLOSE] as const;

function deliveryState(state?: number | null) {
  if (state === Delivery.GIT_HUB_DELIVERY_STATE_COMPLETED) return 'completed';
  if (state === Delivery.GIT_HUB_DELIVERY_STATE_OBSERVED) return 'observed';
  return 'unknown';
}

type DraftInput = agora.v1.GitHubActionDraftInput.$Properties;
type DraftRequest = agora.v1.ProjectGitHubDrafts.$Properties;
type DraftScope = Pick<DraftRequest, 'projectId' | 'repositoryId' | 'bindingNodeId'>;
type PreparedAction = agora.v1.GitHubPreparedAction.$Properties;
export type DraftTarget = { number: number; pull: boolean; trigger?: HTMLButtonElement };

type SaveResult = boolean | 'uncertain';
type Words = { text: string; uncertain: boolean; pending?: Promise<SaveResult> };
type EditorProps = {
  scope: string;
  target: DraftTarget;
  busy: boolean;
  ready: boolean;
  onCancel: () => void;
  onSave: (input: DraftInput) => Promise<SaveResult>;
};

// A draft can return only the words of the chosen operation. No selection, preparation or approval is restored.
export function GitHubDraftEditor(props: EditorProps) {
  const choices = props.target.pull ? PULL : ISSUE;
  const [operation, setOperation] = useState<(typeof choices)[number]>(choices[0]);
  const scope = JSON.stringify(['github-text', props.scope, props.target.pull, props.target.number, operation]);
  return <Editor key={scope} {...props} scope={scope} operation={operation} setOperation={setOperation} />;
}

function Editor({ scope, target, busy: writing, ready, onCancel, onSave, operation, setOperation }: EditorProps & {
  operation: (typeof PULL | typeof ISSUE)[number];
  setOperation: (operation: (typeof PULL | typeof ISSUE)[number]) => void;
}) {
  const choices = target.pull ? PULL : ISSUE;
  const [left] = useState(() => keptDraft(scope) as Words | undefined);
  const [text, setText] = useState(left?.text ?? '');
  const [restored, restore] = useState(!!left);
  const [uncertain, warn] = useState(!!left?.uncertain);
  const [pending, wait] = useState(left?.pending);
  const busy = writing || !!pending;
  const cancelled = useRef(false);
  const undo = () => { setText(''); restore(false); warn(false); };
  useLayoutEffect(() => { keepDraft(scope, undefined); }, [scope]);
  useWindowDraft(scope, () => {
    if (text && !cancelled.current) return { key: scope, value: { text, uncertain, pending } satisfies Words };
  });
  useLayoutEffect(() => {
    if (!pending) return;
    let active = true;
    void pending.then(result => {
      if (!active) return;
      wait(undefined);
      if (result === true) undo();
      else if (result === 'uncertain') warn(true);
    });
    return () => { active = false; };
  }, [pending]);
  const select = useRef<HTMLSelectElement>(null);
  useEffect(() => { select.current?.focus(); }, [target]);
  const hasText = operation !== Op.GIT_HUB_ACTION_OPERATION_ISSUE_CLOSE;
  const requiresText = hasText && operation !== Op.GIT_HUB_ACTION_OPERATION_PULL_APPROVE;
  const tooLong = hasText && new TextEncoder().encode(text).byteLength > 8192;
  return <form className="kit-card min-w-0 gap-3" onSubmit={event => {
    event.preventDefault();
    if (busy || !ready || tooLong || (requiresText && !text.trim())) return;
    const reply = onSave({ kind: target.pull ? Kind.GIT_HUB_ITEM_KIND_PULL_REQUEST : Kind.GIT_HUB_ITEM_KIND_ISSUE,
      number: target.number, operation, text: hasText ? text : '' });
    wait(reply);
    void reply.then(result => {
      const kept = keptDraft(scope) as Words | undefined;
      if (kept?.pending !== reply) return;
      keepDraft(scope, result === true ? undefined : { text, uncertain: uncertain || result === 'uncertain' });
    });
  }}>
    <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-action-draft-for', { id: target.number })}</h3>
    <label className="grid max-w-md gap-1 text-sm">
      {t('github-action-operation')}
      <select className="min-h-10" ref={select} value={operation} disabled={busy}
        onChange={event => setOperation(Number(event.target.value) as typeof operation)}>
        {choices.map(choice => <option key={choice} value={choice}>{t(OPERATIONS[choice])}</option>)}
      </select>
    </label>
    {hasText && (restored || uncertain) && <div data-github-text="" className="flex flex-wrap items-center gap-2 text-sm text-muted">
      <span role="status">{t(pending ? 'specialists-saving' : uncertain ? 'github-action-text-uncertain' : 'github-action-text-kept')}</span>
      <button type="button" className="kit-btn kit-btn--sm" disabled={busy} onClick={undo}>{t('board-draft-undo')}</button>
    </div>}
    {hasText && <label className="grid gap-1 text-sm">
      {t('github-action-text')}
      <textarea className="kit-textarea min-h-24 min-w-0 resize-y" rows={4} dir="auto" value={text} required={requiresText} disabled={busy}
        onChange={event => setText(event.target.value)} />
    </label>}
    {tooLong && <p className="m-0 text-xs text-danger" role="alert">{t('github-action-text-too-long')}</p>}
    <div className="flex flex-wrap gap-2">
      <button className="kit-btn kit-btn--sm" type="submit" disabled={busy || !ready || tooLong || (requiresText && !text.trim())}>{t('github-action-save-draft')}</button>
      <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button" disabled={busy} onClick={() => { cancelled.current = true; onCancel(); }}>{t('start-cancel')}</button>
    </div>
  </form>;
}

export function ActionPreview({ action, onClose, onApprove, busy }: {
  action: PreparedAction; onClose: () => void; onApprove?: () => void; busy: boolean;
}) {
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => { close.current?.focus(); }, [action]);
  const input = action.input;
  const label = input?.operation && OPERATIONS[input.operation as keyof typeof OPERATIONS];
  const expires = num(action.expiresAtMs);
  // ADR-0146 (t-6185): the machine may end the text with a receipt marker (hidden on GitHub). The whole text is what is signed and
  // sent; the marker is shown as its own line, named for what it is, so nothing of the body is left out of the preview.
  const text = input?.text ?? '';
  const suffix = action.receiptSuffix ?? '';
  const marked = suffix !== '' && text.endsWith(suffix);
  const saved = marked ? text.slice(0, text.length - suffix.length) : text;
  return <section className="kit-card min-w-0 gap-3" aria-label={t('github-action-preview')}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-action-preview')}</h3>
      <button ref={close} className="kit-btn kit-btn--ghost kit-btn--sm" type="button" onClick={onClose}>{t('approval-review-close')}</button>
    </div>
    <dl className="m-0 grid gap-x-4 gap-y-2 text-sm sm:grid-cols-2">
      <div className="min-w-0"><dt className="text-muted">{t('github-action-target')}</dt>
        <dd className="m-0 break-words" dir="ltr">{visible(action.repository ?? '')} #{input?.number}</dd></div>
      <div className="min-w-0"><dt className="text-muted">{t('github-action-operation')}</dt><dd className="m-0">{label && t(label)}</dd></div>
      <div className="min-w-0"><dt className="text-muted">{t('github-action-machine')}</dt>
        <dd className="m-0 break-words">{visible(action.nodeId ?? '')}</dd></div>
      <div className="min-w-0"><dt className="text-muted">{t('github-action-app')}</dt><dd className="m-0">{action.appId?.toString()}</dd></div>
      <div className="min-w-0 sm:col-span-2"><dt className="text-muted">{t('github-action-revision')}</dt>
        <dd className="m-0 break-all font-mono" dir="ltr">{visible(action.providerRevision ?? '')}</dd></div>
    </dl>
    {text && <div className="grid min-w-0 gap-1 text-sm">
      <span className="text-muted">{t('github-action-text')}</span>
      {saved && <p className="m-0 whitespace-pre-wrap break-words rounded-s border border-edge bg-surface-0 p-2" dir="auto">{visible(saved)}</p>}
      {marked && <div className="grid min-w-0 gap-1" data-github-receipt>
        <span className="text-xs text-muted">{t('github-action-receipt')}</span>
        <code className="block break-all rounded-s border border-edge bg-surface-0 p-2 font-mono text-xs" dir="ltr">{visible(suffix.trim())}</code>
      </div>}
      {saved.includes('@') && <p className="m-0 text-xs text-muted">{t('github-action-mentions')}</p>}
    </div>}
    {expires > 0 && expires < 8.64e15 && <p className="m-0 text-xs text-muted">{t('github-action-preview-expires', {
      time: new Intl.DateTimeFormat(getLanguage(), { timeStyle: 'medium' }).format(expires),
    })}</p>}
    {onApprove && <button className="kit-btn kit-btn--sm justify-self-start" type="button" disabled={busy}
      onClick={onApprove}>{t('github-action-sign-and-send')}</button>}
  </section>;
}

export function ProjectGitHubDrafts({ scope, command, canPrepare, canReadStatus, device, target, onCloseEditor }: {
  scope: DraftScope;
  command: (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
  canPrepare: boolean;
  canReadStatus: boolean;
  device?: Device;
  target?: DraftTarget;
  onCloseEditor: (target: DraftTarget) => void;
}) {
  const { projectId, repositoryId, bindingNodeId } = scope;
  const [drafts, setDrafts] = useState<readonly agora.v1.GitHubActionDraft.$Properties[]>();
  const [error, setError] = useState<'load' | 'save' | 'dismiss' | 'prepare' | 'check'>();
  const [prepared, setPrepared] = useState<PreparedAction>();
  const [delivery, setDelivery] = useState<'completed' | 'unknown' | 'refused' | 'observed'>();
  const [reopenNumber, setReopenNumber] = useState<string>();
  const [history, setHistory] = useState<readonly agora.v1.GitHubDraftDelivery.$Properties[]>([]);
  const [refreshHistory, setRefreshHistory] = useState(0);
  const previewTrigger = useRef<HTMLButtonElement>(null);
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(0);
  const writing = useRef(false);
  const generation = useRef(0);
  useEffect(() => {
    const token = ++generation.current;
    setBusy(false);
    setError(undefined);
    setDrafts(undefined);
    setPrepared(undefined);
    setDelivery(undefined);
    void command('', { projectGithubDrafts: { projectId, repositoryId, bindingNodeId } }).then(result => {
      if (!result.projectGithubDrafts) throw new Error();
      if (token === generation.current) setDrafts(result.projectGithubDrafts.drafts ?? []);
    }).catch(() => { if (token === generation.current) setError('load'); });
    return () => { generation.current++; writing.current = false; };
  }, [command, projectId, repositoryId, bindingNodeId, reload]);

  useEffect(() => {
    setHistory([]);
    setReopenNumber(undefined);
  }, [projectId, repositoryId, bindingNodeId]);

  useEffect(() => {
    if (!canReadStatus) { setHistory([]); return; }
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const read = async () => {
      try {
        const result = await command('', { githubActionStatuses: { projectId, repositoryId, bindingNodeId } });
        if (active && result.githubActionStatuses) setHistory(result.githubActionStatuses.deliveries ?? []);
      } catch { /* The next check can recover after a connection loss. */ }
      if (active) timer = setTimeout(() => void read(), 15_000);
    };
    void read();
    return () => { active = false; clearTimeout(timer); };
  }, [command, projectId, repositoryId, bindingNodeId, canReadStatus, refreshHistory]);

  const close = (shown: DraftTarget) => {
    onCloseEditor(shown);
    if (shown.trigger?.isConnected) shown.trigger.focus();
  };
  const change = async (update?: Pick<DraftRequest, 'create' | 'dismiss'>, shown?: DraftTarget): Promise<SaveResult> => {
    if (writing.current || !drafts) return false;
    writing.current = true;
    const token = generation.current;
    setBusy(true);
    setError(undefined);
    try {
      const result = await command('', { projectGithubDrafts: { projectId, repositoryId, bindingNodeId, ...update } });
      if (!result.projectGithubDrafts) throw new Error();
      if (token === generation.current) {
        setDrafts(result.projectGithubDrafts.drafts ?? []);
        if (update?.dismiss) setPrepared(current => current?.draftId === update.dismiss ? undefined : current);
        if (shown) close(shown);
        return true;
      }
      // A late successful save still settles its local text, even when another page owns the list.
      return !!shown;
    } catch (error) {
      if (shown && (answerLost(error ?? {}) || mayHaveHappened(error))) return 'uncertain';
      if (token === generation.current) setError(!update ? 'load' : shown ? 'save' : 'dismiss');
    }
    finally { if (token === generation.current) { writing.current = false; setBusy(false); } }
    return false;
  };

  const prepare = async (draftId: string, trigger: HTMLButtonElement) => {
    if (writing.current || !canPrepare) return;
    writing.current = true;
    const token = generation.current;
    setBusy(true);
    setError(undefined);
    setPrepared(undefined);
    setDelivery(undefined);
    try {
      const result = await command('', { projectGithubActionPrepare: { projectId, repositoryId, bindingNodeId, draftId } });
      const action = result.githubPreparedAction;
      if (!action || action.draftId !== draftId || action.nodeId !== bindingNodeId || action.repositoryId?.toString() !== repositoryId?.toString()) throw new Error();
      if (token === generation.current) {
        previewTrigger.current = trigger;
        setPrepared(action);
      }
    } catch { if (token === generation.current) setError('prepare'); }
    finally { if (token === generation.current) { writing.current = false; setBusy(false); } }
  };

  const approve = async (action: PreparedAction) => {
    if (writing.current || !device || !action.canExecute || !canPrepare) return;
    writing.current = true;
    const token = generation.current;
    let sent = false;
    setBusy(true);
    setDelivery(undefined);
    try {
      const decision = await signGitHubAction(device, action);
      if (token !== generation.current) return;
      sent = true;
      const result = await command('', { githubActionExecute: { projectId, repositoryId, bindingNodeId, decision } });
      if (token === generation.current) {
        setDelivery(deliveryState(result.githubActionDelivery?.state));
        setPrepared(undefined);
      }
    } catch (error) {
      if (token === generation.current) {
        const unsure = sent && (!(error instanceof CommandError) || ['node.offline', 'node.timeout', 'auth.forbidden'].includes(error.code)
          || ['delivery', 'binding', 'unknown_previous_attempt'].includes(error.params.field ?? ''));
        setDelivery(unsure ? 'unknown' : 'refused');
        setPrepared(undefined);
      }
    } finally { if (token === generation.current) {
      writing.current = false;
      setBusy(false);
      if (sent) setRefreshHistory(value => value + 1);
    } }
  };

  const checkDelivery = async (actionId: Uint8Array) => {
    if (writing.current || !canReadStatus) return;
    const token = generation.current;
    writing.current = true;
    setBusy(true);
    setDelivery(undefined);
    setError(undefined);
    try {
      const { githubActionStatuses } = await command('', { githubActionStatuses: { projectId, repositoryId, bindingNodeId, checkActionId: actionId } });
      if (!githubActionStatuses) throw new Error();
      if (token === generation.current) {
        setHistory(githubActionStatuses.deliveries ?? []);
        setRefreshHistory(value => value + 1);
      }
    } catch { if (token === generation.current) setError('check'); }
    finally { if (token === generation.current) { writing.current = false; setBusy(false); } }
  };
  const reopen = Number(reopenNumber);
  const validReopen = Number.isInteger(reopen) && reopen >= 1 && reopen <= 2_147_483_647;
  const visibleHistory = history.filter((record, index) => index >= history.length - 24
    || deliveryState(record.delivery?.state) === 'unknown').reverse();

  const editorScope = JSON.stringify([projectId, bindingNodeId, repositoryId?.toString()]);
  return <>
    {target && <GitHubDraftEditor key={JSON.stringify([editorScope, target.pull, target.number])} scope={editorScope} target={target} busy={busy} ready={!!drafts}
      onCancel={() => close(target)} onSave={input => change({ create: input }, target)} />}
    {drafts && reopenNumber === undefined && <button className="kit-btn kit-btn--ghost kit-btn--sm justify-self-start" type="button"
      disabled={busy} onClick={() => setReopenNumber('')}>{t('github-action-draft-reopen')}</button>}
    {reopenNumber !== undefined && <form className="kit-card min-w-0 gap-2" onSubmit={event => {
      event.preventDefault();
      if (!validReopen || busy) return;
      void change({ create: { kind: Kind.GIT_HUB_ITEM_KIND_ISSUE, operation: Op.GIT_HUB_ACTION_OPERATION_ISSUE_REOPEN,
        number: reopen, text: '' } }).then(saved => { if (saved === true) setReopenNumber(undefined); });
    }}>
      <label className="grid max-w-xs gap-1 text-sm">{t('github-action-closed-issue-number')}
        <input autoFocus type="number" min="1" max="2147483647" step="1" required value={reopenNumber} disabled={busy}
          onChange={event => setReopenNumber(event.target.value)} />
      </label>
      <div className="flex gap-2">
        <button className="kit-btn kit-btn--sm" type="submit" disabled={busy || !validReopen}>{t('github-action-save-draft')}</button>
        <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button" disabled={busy}
          onClick={() => setReopenNumber(undefined)}>{t('start-cancel')}</button>
      </div>
    </form>}
    {error && <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-danger">
      {t(`github-action-${error}-failed`)}
      {error === 'load' && <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button"
        onClick={() => { setError(undefined); setReload(reload + 1); }}>{t('changes-retry')}</button>}
    </div>}
    {delivery && <p className="m-0 text-sm" role="status">{t(`github-action-delivery-${delivery}`)}</p>}
    {prepared && canPrepare && <ActionPreview action={prepared} busy={busy}
      onApprove={prepared.canExecute && device ? () => void approve(prepared) : undefined} onClose={() => {
      setPrepared(undefined);
      previewTrigger.current?.focus();
    }} />}
    {drafts && <section className="kit-card min-w-0 gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-action-drafts')}</h3>
        <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button" aria-disabled={busy || !!prepared}
          onClick={() => { if (!prepared) void change(); }}>{t('github-action-refresh-drafts')}</button>
      </div>
      {drafts.length > 0 ? <ul className="m-0 grid list-none gap-2 p-0">
        {drafts.map(({ draftId, input, investigationTaskId }) => {
          const label = input?.operation && OPERATIONS[input.operation as keyof typeof OPERATIONS];
          if (!draftId || !label || !input?.number) return null;
          return <li key={draftId} className="grid min-w-0 gap-1 border-t border-edge pt-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-sm font-medium">#{input.number} · {t(label)}</span>
              <div className="flex flex-wrap gap-1">
                {canPrepare && !history.some(record => record.draftId === draftId) && <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button" disabled={busy}
                  aria-label={t('github-action-prepare-number', { id: input.number })}
                  onClick={event => void prepare(draftId, event.currentTarget)}>{t('github-action-prepare')}</button>}
                <button className="kit-btn kit-btn--ghost kit-btn--sm" type="button" disabled={busy}
                  aria-label={t('github-action-dismiss-number', { id: input.number })} onClick={() => void change({ dismiss: draftId })}>{t('github-action-dismiss')}</button>
              </div>
            </div>
            {investigationTaskId && <p className="m-0 text-xs text-muted">
              {t('github-action-investigation-source', { id: investigationTaskId })}
            </p>}
            {input.text && <p dir="auto" className="m-0 whitespace-pre-wrap break-words text-sm text-muted">{visible(input.text)}</p>}
          </li>;
        })}
      </ul> : <p className="m-0 text-sm text-muted">{t('github-action-no-drafts')}</p>}
    </section>}
    {history.length > 0 && <section className="kit-card min-w-0 gap-2">
      <h3 className="m-0 text-sm font-semibold normal-case tracking-normal">{t('github-action-history')}</h3>
      <ul className="m-0 grid list-none gap-2 p-0">
        {visibleHistory.map(record => {
          const label = record.operation && OPERATIONS[record.operation as keyof typeof OPERATIONS];
          if (!label || !record.number || !record.draftId) return null;
          const state = deliveryState(record.delivery?.state);
          const id = record.delivery?.actionId;
          return <li key={record.draftId} className="grid min-w-0 gap-1 border-t border-edge pt-2 text-sm">
            <span className="font-medium">#{record.number} · {t(label)}</span>
            <span className="text-muted" role="status">{t(`github-action-delivery-${state}`)}</span>
            {state === 'unknown' && canReadStatus && id instanceof Uint8Array && id.length === 16
              && <button className="kit-btn kit-btn--ghost kit-btn--sm justify-self-start" type="button" disabled={busy}
                onClick={() => void checkDelivery(id)}>{t('github-action-check-delivery')}</button>}
          </li>;
        })}
      </ul>
    </section>}
  </>;
}
