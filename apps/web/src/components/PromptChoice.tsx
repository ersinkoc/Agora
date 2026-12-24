import { useEffect, useState } from 'react';
import { keptDraft, keepDraft } from '../net/reloadDrafts';
import { useWindowDraft } from './useWindowDraft';
import { Button } from './kit';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { sharedRevision } from '../net/share';
import { sameProject } from '../terminal/typingGrant';
import type { PromptSelection, SharedItem, SharedSource } from '../net/share';

// Only compare a local preference with the current library. Never take instructions or a launch choice from storage.
const versionKey = (x: SharedItem) => JSON.stringify([x.name, x.hash, x.signer, x.issuedMs, x.scope.projectId, x.scope.kinds]);

export function PromptChoice({ source, project, kind, value, change, disabled, role, draftScope }: {
  draftScope?: string;
  role?: string;
  source: SharedSource; project: string; kind: string; value?: PromptSelection;
  change: (choice?: PromptSelection) => void; disabled: boolean;
}) {
  const key = role && project ? 'role-prompt-v1.' + JSON.stringify([project, kind, role]) : '';
  const [suggestion, setSuggestion] = useState('');
  const [saveFailed, setSaveFailed] = useState(false);
  useEffect(() => {
    setSaveFailed(false);
    try { setSuggestion(key ? localStorage.getItem(key) ?? '' : ''); }
    catch { setSuggestion(''); }
  }, [key]);
  function suggest(next: string) {
    try {
      if (next) localStorage.setItem(key, next);
      else localStorage.removeItem(key);
      setSuggestion(next);
      setSaveFailed(false);
    } catch { setSaveFailed(true); }
  }
  const [items, setItems] = useState<SharedItem[]>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    setFailed(false);
    setItems(undefined);
    source.list().then(rows => {
      if (active) {
        setFailed(false);
        setItems(rows.filter(x => x.kind === 'system_prompt' && x.systemPrompt
          && (!x.scope.projectId || sameProject(x.scope.projectId, project)) && (!x.scope.kinds.length || x.scope.kinds.includes(kind))));
      }
    }, () => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [source, project, kind]);
  const shared = value?.edit === undefined ? value?.item : undefined;
  const [revision, setRevision] = useState<{item: SharedItem; id: string}>();
  useEffect(() => {
    let active = true;
    if (shared) void sharedRevision(shared).then(id => {
      if (active) setRevision({item: shared, id});
    }, () => { if (active) setRevision(undefined); });
    return () => { active = false; };
  }, [shared]);
  // A draft never selects a prompt, makes a launch choice or belongs to a different revision.
  const draftKey = value && draftScope ? JSON.stringify(['private-prompt', draftScope, versionKey(value.item)]) : '';
  useWindowDraft(draftKey, () => {
    if (draftKey && !disabled && value?.edit !== undefined && value.edit !== value.item.systemPrompt?.text) {
      return { key: draftKey, value: value.edit };
    }
  });
  const draft = draftKey && shared ? keptDraft(draftKey) : undefined;
  if (failed) return <p role="status">{t('shared-load-failed')}</p>;
  if (!items?.length) return null;
  const text = value?.edit ?? value?.item.systemPrompt?.text ?? '';
  return <div className="grid min-w-0 gap-2 text-sm">
    <label className="grid gap-1">{t('shared-prompt')}
      <select className="min-w-0" disabled={disabled} value={value?.item.name ?? ''} onChange={event => {
        const item = items.find(x => x.name === event.target.value);
        change(item ? { item } : undefined);
      }}>
        <option value="">{t('prompt-none')}</option>
        {items.map(x => <option key={x.name} value={x.name}>{visible(x.name)}{key && suggestion === versionKey(x) ? ' · ' + t('prompt-suggested') : ''}</option>)}
      </select>
    </label>
    {value && <>
      <span className="break-words text-muted">{visible(value.item.systemPrompt?.description ?? '')}{shared && revision?.item === shared && <bdi> · {revision.id.slice(0,10)}</bdi>}</span>
      <details>
        <summary className="cursor-pointer break-words">{visible(text.slice(0,96))}{text.length > 96 ? '…' : ''}</summary>
        <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words">{visible(text)}</pre>
      </details>
      {typeof draft === 'string' && <div data-prompt-draft="" className="flex flex-wrap items-center gap-2 text-muted">
        <span role="status">{t('prompt-draft')}</span>
        <Button type="button" size="sm" disabled={disabled} onClick={() => {
          keepDraft(draftKey, undefined);
          change({ item: value.item, edit: draft });
        }}>{t('prompt-draft-restore')}</Button>
      </div>}
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={value.edit !== undefined} disabled={disabled}
          onChange={e => {
            if (draftKey) keepDraft(draftKey, undefined);
            change(e.target.checked ? {item: value.item, edit: typeof draft === 'string' ? draft : text} : {item: value.item});
          }} />
        {t('prompt-private')}
      </label>
      {key && shared && <label className="flex items-center gap-2">
        <input type="checkbox" disabled={disabled} checked={suggestion === versionKey(shared)}
          onChange={e => suggest(e.target.checked ? versionKey(shared) : '')} />
        {t('prompt-role-suggest', { role: t(`team-role-${role}`) })}
      </label>}
      {saveFailed && <span role="alert">{t('prompt-suggest-failed')}</span>}
      {value.edit !== undefined && <textarea className="kit-textarea min-w-0" aria-label={t('shared-instructions')} disabled={disabled} rows={5} value={value.edit}
        onChange={e => change({item: value.item, edit: e.target.value})} />}
      <span className="text-muted">{t('prompt-snapshot')}</span>
    </>}
  </div>;
}
