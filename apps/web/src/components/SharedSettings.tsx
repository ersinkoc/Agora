import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { draftsCleared } from '../net/reloadDrafts';
import { t } from '../i18n';
import { kindLabels, plainText, readKnown } from '../net/agentKinds';
import { hasHidden } from '../net/hidden';
import { sameProject } from '../terminal/typingGrant';
import { guideItem, guideState } from '../net/guide';
import { namesSecret, parseValues, publishErrorKey, refusalWords, skillFileFrom, validShareName, deviceName, type ShareItemDef, type SharedItem, type SharedSource, type SharedResult, type SkillFileDef } from '../net/share';
import { Icon } from './Icon';
import { Button, Callout, ConfirmDialog, Pill, SegmentedControl } from './kit';
import { SettingsBlock, SettingsCard } from './SettingsCard';

/** A project a shared server can be limited to: its id (the same on every machine that has it) and how the window names it. */
export interface SharedProject { projectId: string; label: string }
/** A kind of agent an item can be limited to: its id (what a scope signs) and how the window names it. */
export interface SharedKind { kind: string; label: string }

const storage = (): Storage | undefined => { try { return window.localStorage; } catch { return undefined; } };
/** Every kind any machine has listed (what this browser heard from them, Settings → Agents), named as the chips elsewhere name them, in name
 *  order; never a plain terminal, which takes no shared item. */
export function knownKindChoices(known: ReturnType<typeof readKnown>): SharedKind[] {
  const all = new Map<string, { kind: string; name: string; level: number }>();
  for (const m of known.values()) for (const k of m.kinds) if (k.kind !== 'shell' && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(k.kind) && !all.has(k.kind)) all.set(k.kind, { kind: k.kind, name: plainText(k.name || k.kind, 48), level: k.level });
  const labels = kindLabels([...all.values()], (how) => t(`agents-runs-short-${how}`), (name, what) => t('agents-kind-named', { name, what }));
  return [...all.keys()].map((kind) => ({ kind, label: labels.get(kind) ?? kind })).sort((a, b) => a.label.localeCompare(b.label) || (a.kind < b.kind ? -1 : 1));
}

type Runs = 'program' | 'address' | 'skill' | 'prompt';
interface Draft {
  name: string; runs: Runs; command: string; args: string; env: string; url: string; headers: string; projectId: string;
  // A skill: when an agent should use it, its instructions (the body of its SKILL.md), and the files beside it kept as they were.
  description: string; instructions: string; otherFiles: SkillFileDef[];
  // The kinds of agent it is limited to (none: every kind that can use it).
  kinds: string[];
}
const EMPTY: Draft = { name: '', runs: 'program', command: '', args: '', env: '', url: '', headers: '', projectId: '', description: '', instructions: '', otherFiles: [], kinds: [] };
const MAX_KINDS = 16;
const MAX_DESCRIPTION = 512;
const MAX_SKILL_BYTES = 1024 * 1024;
const bytes = (s: string) => new TextEncoder().encode(s).length;

/** A skill's SKILL.md: the open skill format's header (its name and when to use it, the description quoted) and the instructions. */
export function skillFile(name: string, description: string, instructions: string): string {
  return `---\nname: ${name}\ndescription: ${JSON.stringify(description)}\n---\n\n${instructions}`;
}

/** The instructions of a SKILL.md, without the header [skillFile] writes (any other text is kept whole). */
export function skillInstructions(file: string): string {
  const text = file.replace(/\r\n?/g, '\n');
  const m = /^---\n(?:[^\n]*\n)*?---\n\n?/.exec(text);
  return m ? text.slice(m[0].length) : text;
}

/** The item a draft describes, or the locale key of what is wrong with it. */
export function draftItem(d: Draft): ShareItemDef | string {
  if (!validShareName(d.name)) return 'shared-check-name';
  if (d.runs === 'skill' || d.runs === 'prompt') {
    if (d.runs === 'skill' && deviceName(d.name)) return 'shared-check-skill-name';
    const description = d.description.trim();
    const instructions = d.instructions.replace(/\r\n?/g, '\n');
    if (!description || bytes(description) > MAX_DESCRIPTION || /[\u0000-\u001f\u007f-\u009f]/.test(description)) return 'shared-check-description';
    if (!instructions.trim()) return 'shared-check-instructions';
    // A file's text may hold line breaks and tabs, nothing else that does not show (the hub and every machine refuse it too).
    if (hasHidden(description) || hasHidden(instructions) || /[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/.test(instructions)) return 'shared-check-hidden';
    if (d.runs === 'prompt') {
      if (bytes(instructions) > 8192) return 'shared-prompt-size';
      return { name: d.name, kind: 'system_prompt', systemPrompt: { description, text: instructions } };
    }
    const files = [{ path: 'SKILL.md', content: skillFile(d.name, description, instructions) }, ...d.otherFiles.filter((f) => f.path.toLowerCase() !== 'skill.md')];
    if (files.length > 64 || new Set(files.map((f) => f.path.toLowerCase())).size !== files.length) return 'shared-check-files';
    if (files.reduce((n, f) => n + bytes(f.content), 0) > MAX_SKILL_BYTES) return 'shared-check-size';
    return { name: d.name, kind: 'skill', skill: { description, files } };
  }
  // What is signed is what the person sees: an invisible or direction-changing character (pasted from somewhere) is refused here, as
  // the hub and every machine refuse it (`agora_protocol::share::check_item_shown`).
  const shown = d.runs === 'program' ? [d.command, d.args, d.env] : [d.url, d.headers];
  if (shown.some(hasHidden)) return 'shared-check-hidden';
  if (d.runs === 'program') {
    const env = parseValues(d.env, '=');
    if (!d.command.trim()) return 'shared-check-command';
    if (!env) return 'shared-check-env';
    const args = d.args.split('\n').map((a) => a.trim()).filter(Boolean);
    if (args.some(namesSecret)) return 'shared-check-args-secret';
    if ([d.command, ...args, ...env.flatMap((v) => [v.name, v.value])].some(oneLineBroken)) return 'shared-check-hidden';
    return { name: d.name, kind: 'mcp_server', mcp: { command: d.command.trim(), args, env, url: '', headers: [] } };
  }
  const headers = parseValues(d.headers, ':');
  if (!/^https:\/\/\S+$/.test(d.url.trim())) return 'shared-check-url';
  if (!headers) return 'shared-check-headers';
  if ([d.url, ...headers.flatMap((v) => [v.name, v.value])].some(oneLineBroken)) return 'shared-check-hidden';
  return { name: d.name, kind: 'mcp_server', mcp: { command: '', args: [], env: [], url: d.url.trim(), headers } };
}

// A one-line value (a program, an argument, a name or value, an address) never holds a tab or a line break: one in a header value would
// add a header, and a tab reads differently from how it runs. The hub and every machine refuse them too.
const oneLineBroken = (v: string) => /[\t\n\r]/.test(v);
const usesSecret = (d: Draft) => (d.runs === 'program' ? namesSecret(d.env) : d.runs === 'address' ? namesSecret(d.headers) : false);

// Settings → Shared (ADR-0122): the MCP servers and skills the owner gives every agent at its start, on every machine that trusts the
// device that published them. Each publish and each removal is signed here, with this device's key; a machine checks the signature and
// its own policy, and what a machine refused is shown on the item in words. A server whose environment names a secret gets it through
// the machine's launcher, where that machine's policy lets it go (Amendment A); one at an address whose headers name a secret goes through
// the node's bridge (ADR-0133), which fills the secret in when it starts the server, where `share.secret_urls` lets that address have it. A skill reaches the kinds that say how they load one (Claude Code).
export function SharedSettings({ source, machineName, projects, canSign, kinds, linkLive = true, onLateFailure }: {
  onLateFailure?: (failure: { name: string; key: string }) => void;
  source: SharedSource; machineName: (id: string) => string; projects: readonly SharedProject[];
  // t-13635: whether the window's link is live; when it comes back the list is read again (a change whose answer was lost may be in it).
  linkLive?: boolean;
  // The kinds an item can be limited to; by default every kind the machines listed (this browser's memory of them).
  kinds?: readonly SharedKind[];
  // Whether this browser has a device key to sign with; without one the list is shown and nothing can be published.
  canSign: boolean;
}) {
  const [items, setItems] = useState<SharedItem[] | 'failed' | undefined>();
  const [draft, setDraft] = useState<Draft | undefined>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | undefined>();
  const [removing, setRemoving] = useState<SharedItem | undefined>();
  const removeOpener = useRef<HTMLButtonElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const nameInput = useRef<HTMLInputElement>(null);
  const changeButton = useRef<HTMLButtonElement | null>(null);
  const addFilesButton = useRef<HTMLButtonElement>(null);
  const rows = useRef<HTMLUListElement>(null);
  const afterEdit = useRef<'name' | 'back' | { saved: string } | undefined>(undefined);
  const keySubmit = useRef(false);
  useLayoutEffect(() => {
    const next = afterEdit.current;
    afterEdit.current = undefined;
    if (!next) return;
    if (next === 'name') nameInput.current?.focus();
    else if (next === 'back') {
      (changeButton.current?.isConnected ? changeButton.current : addButton.current)?.focus();
    } else if (document.activeElement === document.body && !draft) {
      const row = Array.from(rows.current?.children ?? []).find(el => el.getAttribute('data-shared-item') === next.saved);
      if (row instanceof HTMLElement) row.focus();
      else addButton.current?.focus();
    }
  }, [draft, items]);
  const [fileNote, setFileNote] = useState<{ key: string; name: string } | undefined>();
  const choices = useMemo(() => kinds ?? knownKindChoices(readKnown(storage())), [kinds]);
  const id = useId();
  // `loadGen`: this source's changes (a new source ends every answer of the old one); `listGen`: the list's reads, the last one counts.
  const loadGen = useRef(0);
  const listGen = useRef(0);
  const filesGen = useRef(0);
  const busyRef = useRef(false);
  const load = useCallback((saved?: { name: string; signal: AbortSignal }) => {
    const gen = ++listGen.current;
    return source.list().then(
      (next) => {
        if (listGen.current !== gen) return;
        if (saved && !saved.signal.aborted) afterEdit.current = { saved: saved.name };
        setItems(saved ? next.slice() : next);
      },
      // A read that fails keeps a list already shown (t-13635): it is read again when the connection is back.
      () => { if (listGen.current === gen) setItems((shown) => (Array.isArray(shown) ? shown : 'failed')); },
    );
  }, [source]);
  useEffect(() => {
    busyRef.current = false;
    filesGen.current++;
    setItems(undefined); setDraft(undefined); setError(undefined); setRemoving(undefined); setFileNote(undefined); setBusy(false);
    void load();
    return () => { loadGen.current++; listGen.current++; filesGen.current++; busyRef.current = false; };
  }, [load]);
  // t-13635: the list is read again when the link comes back; the form and what it holds stay. `liveNow` is the link as it is now, read
  // after an answer (the link of the render that sent it may have gone since).
  const liveNow = useRef(linkLive);
  useLayoutEffect(() => {
    const back = linkLive && !liveNow.current;
    liveNow.current = linkLive;
    if (back) void load();
  }, [linkLive, load]);
  // A change whose answer was lost may have been made: the list says, read at once while the link is live, else when it is back.
  const lostAnswer = (r: { ok: boolean; unanswered?: boolean }) => { if (!r.ok && r.unanswered && liveNow.current) void load(); };
  const list = Array.isArray(items) ? items : [];
  const projectLabel = (p: string) => (p ? projects.find((x) => sameProject(x.projectId, p))?.label ?? p : t('shared-scope-all'));
  const kindLabel = (k: string) => choices.find((c) => c.kind === k)?.label ?? plainText(k, 48);

  const publish = async () => {
    if (!draft || busyRef.current) return;
    const item = draftItem(draft);
    if (typeof item === 'string') { setError(item); return; }
    if (!keySubmit.current) return send(item, draft.projectId, draft.kinds);
    // The form goes away before the refreshed list arrives. A later interaction owns focus instead.
    const pending = new AbortController();
    const leave = () => pending.abort();
    for (const type of ['focusin', 'pointerdown', 'blur']) window.addEventListener(type, leave, { signal: pending.signal });
    try { await send(item, draft.projectId, draft.kinds, pending.signal); }
    finally { pending.abort(); }
  };
  // ADR-0155 point 11 (t-2126): the Agora guide as this release ships it, for every project (or, shared already, for the projects it was).
  const guide = guideState(list);
  const shareGuide = () => send(guideItem(), guide.item?.scope.projectId ?? '', []);
  // A reply after leaving Settings belongs to the window, never to the next form or the next person.
  const reportLate = (name: string) => {
    const era = draftsCleared();
    return (r: SharedResult) => {
      if (!r.ok && draftsCleared() === era) onLateFailure?.({ name, key: publishErrorKey(r) });
    };
  };
  const send = async (item: ShareItemDef, projectId: string, limit: readonly string[], signal?: AbortSignal) => {
    if (busyRef.current) return;
    busyRef.current = true;
    const gen = loadGen.current;
    const late = reportLate(item.name);
    setBusy(true);
    let settled = false;
    try {
      const before = list.find((x) => x.name === item.name);
      const r = await source.publish(item, { projectId, kinds: [...limit] }, before?.issuedMs);
      if (loadGen.current !== gen) return late(r);
      settled = true;
      busyRef.current = false;
      setBusy(false);
      if (!r.ok) { setError(publishErrorKey(r)); lostAnswer(r); return; }
      filesGen.current++;
      setDraft(undefined);
      setFileNote(undefined);
      setError(undefined);
      await load(signal ? { name: item.name, signal } : undefined);
    } catch {
      if (loadGen.current === gen) setError(publishErrorKey({ code: 'hub.unreachable' }));
      else late({ ok: false, code: 'hub.unreachable' });
    } finally {
      if (!settled && loadGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  const remove = async () => {
    if (busyRef.current) return;
    const item = removing;
    setRemoving(undefined);
    if (!item) return;
    busyRef.current = true;
    const gen = loadGen.current;
    const late = reportLate(item.name);
    setBusy(true);
    let settled = false;
    try {
      const r = await source.remove(item);
      if (loadGen.current !== gen) return late(r);
      settled = true;
      busyRef.current = false;
      setBusy(false);
      setError(r.ok ? undefined : publishErrorKey(r));
      // While the link is away the list cannot be read; it is read when the link is back.
      if (liveNow.current) void load();
    } catch {
      if (loadGen.current === gen) setError(publishErrorKey({ code: 'hub.unreachable' }));
      else late({ ok: false, code: 'hub.unreachable' });
    } finally {
      if (!settled && loadGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  const edit = (x: SharedItem) => {
    const m = x.mcp;
    filesGen.current++;
    setFileNote(undefined);
    setError(undefined);
    if (x.kind === 'system_prompt') {
      setDraft({ ...EMPTY, name: x.name, runs: 'prompt', projectId: x.scope.projectId, kinds: [...x.scope.kinds],
        description: x.systemPrompt?.description ?? '', instructions: x.systemPrompt?.text ?? '' });
      return;
    }
    if (x.kind === 'skill') {
      const files = x.skill?.files ?? [];
      const main = files.find((f) => f.path.toLowerCase() === 'skill.md');
      setDraft({ ...EMPTY, name: x.name, runs: 'skill', projectId: x.scope.projectId, kinds: [...x.scope.kinds], description: x.skill?.description ?? '',
        instructions: main ? skillInstructions(main.content) : '', otherFiles: files.filter((f) => f !== main) });
      return;
    }
    setDraft({
      ...EMPTY,
      name: x.name, runs: m?.url ? 'address' : 'program', command: m?.command ?? '', args: (m?.args ?? []).join('\n'),
      env: (m?.env ?? []).map((v) => `${v.name}=${v.value}`).join('\n'), url: m?.url ?? '',
      headers: (m?.headers ?? []).map((v) => `${v.name}: ${v.value}`).join('\n'), projectId: x.scope.projectId, kinds: [...x.scope.kinds],
    });
  };
  const set = (patch: Partial<Draft>) => setDraft((d) => (d ? { ...d, ...patch } : d));
  const fileInput = useRef<HTMLInputElement>(null);
  // Files the person picked to go beside SKILL.md: each read as text, kept under its own name, and refused in words when it cannot be shared.
  const addFiles = async (picked: File[]) => {
    const gen = ++filesGen.current;
    let note: { key: string; name: string } | undefined;
    const added: SkillFileDef[] = [];
    for (const f of picked) {
      let bytesRead: Uint8Array;
      try {
        bytesRead = new Uint8Array(await f.arrayBuffer());
      } catch {
        if (filesGen.current !== gen) return;
        continue;
      }
      if (filesGen.current !== gen) return;
      const r = skillFileFrom(f.name, bytesRead);
      if (!r.ok) { note = { key: `shared-skill-file-${r.why}`, name: f.name }; continue; }
      added.push(r.file);
    }
    if (filesGen.current !== gen) return;
    setFileNote(note);
    if (added.length > 0) setDraft((d) => (d ? { ...d, otherFiles: [...d.otherFiles.filter((o) => !added.some((a) => a.path.toLowerCase() === o.path.toLowerCase())), ...added] } : d));
  };
  const field = (name: string) => `${id}-${name}`;

  return (
    <SettingsCard id="shared" icon="puzzle" title={t('settings-shared')} description={t('shared-desc')}
      end={!draft && canSign ? <Button ref={addButton} size="sm" onClick={event => {
        changeButton.current = null;
        if (event.detail === 0) afterEdit.current = 'name';
        filesGen.current++; setFileNote(undefined); setError(undefined); setDraft(EMPTY); }}><Icon name="plus" className="size-3.5" />{t('shared-add')}</Button>
        : list.length > 0 ? <Pill>{t('shared-count', { count: list.length })}</Pill> : undefined}>
      {Array.isArray(items) && canSign && !draft && guide.state !== 'current' && <SettingsBlock>
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2" data-shared-guide={guide.state}>
          <span className="grid min-w-48 flex-1 basis-48 gap-0.5">
            <span className="text-body font-medium text-ink">{t('shared-guide-title')}</span>
            <span className="text-caption text-muted">{t(guide.state === 'none' ? 'shared-guide-line' : 'shared-guide-other')}</span>
          </span>
          <Button size="sm" disabled={busy} data-shared-guide-share="" onClick={() => { void shareGuide(); }}>
            {t(guide.state === 'none' ? 'shared-guide-share' : 'shared-guide-update')}
          </Button>
        </div>
      </SettingsBlock>}
      {items === undefined ? <SettingsBlock><p className="muted m-0" role="status">{t('shared-loading')}</p></SettingsBlock>
        : items === 'failed' ? <SettingsBlock><p className="m-0" role="status">{t('shared-load-failed')}</p></SettingsBlock>
        : list.length === 0 && !draft ? <SettingsBlock><p className="muted m-0">{t(canSign ? 'shared-empty' : 'shared-empty-no-device')}</p></SettingsBlock>
        : list.length > 0 && (
          <ul ref={rows} className="set-list" aria-label={t('settings-shared')}>
            {list.map((x) => (
              <li key={x.name} tabIndex={-1} data-shared-item={x.name} className="set-item">
                <span className="set-os" aria-hidden><Icon name={x.kind !== 'mcp_server' ? 'think' : x.mcp?.url ? 'globe' : 'terminal'} className="size-4" /></span>
                <span className="set-item__main">
                  <span className="set-item__name"><bdi>{x.name}</bdi></span>
                  <span className="set-item__meta">
                    {x.mcp ? <span className="font-mono">{x.mcp.url || [x.mcp.command, ...x.mcp.args].join(' ')}</span>
                      : x.systemPrompt ? <span>{t('shared-prompt')} · {x.systemPrompt.description} · <bdi>{x.hash.slice(0, 10)}</bdi></span>
                      : <span>{t('shared-kind-skill')}{x.skill?.description ? ` · ${x.skill.description}` : ''}</span>}
                    <span>{projectLabel(x.scope.projectId)}</span>
                    {x.scope.kinds.length > 0 && <span dir="auto">{t('shared-only-kinds', { kinds: x.scope.kinds.map(kindLabel).join(', ') })}</span>}
                  </span>
                </span>
                <span className="set-item__end">
                  {x.refused.length === 0 ? <Pill tone="finished" icon={<Icon name="check" className="size-3" />}>{t('shared-no-refusals')}</Pill>
                    : <Pill tone="plain" icon={<Icon name="warn" className="size-3" />}>{t('shared-refused-count', { count: x.refused.length })}</Pill>}
                  {canSign && <Button size="sm" variant="ghost" disabled={busy} onClick={event => {
                    changeButton.current = event.currentTarget;
                    if (event.detail === 0) afterEdit.current = 'name';
                    edit(x);
                  }}>{t('shared-change')}</Button>}
                  {canSign && <Button size="sm" variant="danger-ghost" disabled={busy} onClick={(event) => { removeOpener.current = event.currentTarget; setRemoving(x); }} aria-label={t('shared-remove-named', { name: x.name })}><Icon name="trash" className="size-3.5" /></Button>}
                </span>
                {x.refused.map((r) => {
                  const w = refusalWords(r);
                  const reason = t(w.key, w.args);
                  return <p key={r.node} className="set-item__note">{t('shared-refused-on', { machine: machineName(r.node), reason })}</p>;
                })}
              </li>
            ))}
          </ul>
        )}
      {draft && (
        <form className="set-form" aria-label={t('shared-form')} onSubmit={(e) => { e.preventDefault(); if (!busy) void publish(); }}>
          <div className="set-form__row">
            <label htmlFor={field('name')} className="set-form__label">{t('shared-name')}</label>
            <input ref={nameInput} id={field('name')} value={draft.name} onChange={(e) => set({ name: e.target.value.trim() })} placeholder="docs-search" autoComplete="off" spellCheck={false} maxLength={64} />
          </div>
          <div className="set-form__row">
            <span className="set-form__label" id={field('runs')}>{t('shared-runs')}</span>
            <SegmentedControl labelledBy={field('runs')} value={draft.runs} onChange={(runs) => set({ runs })}
              items={[{ value: 'program', label: t('shared-runs-program') }, { value: 'address', label: t('shared-runs-address') }, { value: 'skill', label: t('shared-runs-skill') }, { value: 'prompt', label: t('shared-prompt') }]} />
          </div>
          {draft.runs === 'skill' || draft.runs === 'prompt' ? <>
            <div className="set-form__row">
              <label htmlFor={field('description')} className="set-form__label">{t('shared-description')}</label>
              <input id={field('description')} value={draft.description} onChange={(e) => set({ description: e.target.value })} placeholder={t('shared-description-hint')} autoComplete="off" maxLength={MAX_DESCRIPTION} />
            </div>
            <div className="set-form__row">
              <label htmlFor={field('instructions')} className="set-form__label">{t('shared-instructions')}</label>
              <textarea id={field('instructions')} rows={8} value={draft.instructions} onChange={(e) => set({ instructions: e.target.value })} placeholder={t(draft.runs === 'prompt' ? 'shared-prompt-hint' : 'shared-instructions-hint')} spellCheck={false} />
            </div>
            {draft.runs === 'prompt' ? <p className="m-0 px-4 py-2 text-muted">{t('shared-prompt-note')}</p> : <div className="set-form__row" data-skill-files="">
              <span className="set-form__label" id={field('files')}>{t('shared-skill-files')}</span>
              <div className="grid min-w-0 gap-2" role="group" aria-labelledby={field('files')}>
                {draft.otherFiles.length > 0 && <ul className="m-0 grid list-none gap-1 p-0">
                  {draft.otherFiles.map((f) => (
                    <li key={f.path} tabIndex={-1} className="flex min-w-0 items-center gap-2 text-body">
                      <span className="min-w-0 flex-1 truncate font-mono" dir="ltr" title={f.path}>{f.path}</span>
                      <span className="text-caption text-muted tabular-nums">{t('shared-skill-file-size', { count: bytes(f.content) })}</span>
                      <Button size="sm" variant="ghost" onClick={event => {
                        if (event.detail === 0) {
                          const next = event.currentTarget.closest('li')?.nextElementSibling;
                          (next instanceof HTMLLIElement ? next : addFilesButton.current)?.focus();
                        }
                        setFileNote(undefined);
                        set({ otherFiles: draft.otherFiles.filter((x) => x !== f) });
                      }}
                        aria-label={t('shared-skill-file-remove', { name: f.path })}><Icon name="trash" className="size-3.5" /></Button>
                    </li>
                  ))}
                </ul>}
                <div className="flex flex-wrap items-center gap-2">
                  <Button ref={addFilesButton} size="sm" onClick={() => fileInput.current?.click()} disabled={busy}><Icon name="plus" className="size-3.5" />{t('shared-skill-files-add')}</Button>
                  <input ref={fileInput} type="file" multiple hidden data-skill-file-input="" aria-label={t('shared-skill-files-add')}
                    onChange={(e) => { const picked = [...(e.target.files ?? [])]; e.target.value = ''; void addFiles(picked); }} />
                </div>
                {fileNote && <p role="status" className="set-item__note m-0" dir="auto">{t(fileNote.key, { name: fileNote.name })}</p>}
              </div>
            </div>}
          </> : draft.runs === 'program' ? <>
            <div className="set-form__row">
              <label htmlFor={field('command')} className="set-form__label">{t('shared-command')}</label>
              <input id={field('command')} className="font-mono" value={draft.command} onChange={(e) => set({ command: e.target.value })} placeholder="npx" autoComplete="off" spellCheck={false} />
            </div>
            <div className="set-form__row">
              <label htmlFor={field('args')} className="set-form__label">{t('shared-args')}</label>
              <textarea id={field('args')} rows={3} value={draft.args} onChange={(e) => set({ args: e.target.value })} placeholder={t('shared-args-hint')} spellCheck={false} />
            </div>
            <div className="set-form__row">
              <label htmlFor={field('env')} className="set-form__label">{t('shared-env')}</label>
              <textarea id={field('env')} rows={2} value={draft.env} onChange={(e) => set({ env: e.target.value })} placeholder={t('shared-env-hint')} spellCheck={false} />
            </div>
          </> : <>
            <div className="set-form__row">
              <label htmlFor={field('url')} className="set-form__label">{t('shared-url')}</label>
              <input id={field('url')} type="url" className="font-mono" value={draft.url} onChange={(e) => set({ url: e.target.value })} placeholder="https://" autoComplete="off" spellCheck={false} />
            </div>
            <div className="set-form__row">
              <label htmlFor={field('headers')} className="set-form__label">{t('shared-headers')}</label>
              <textarea id={field('headers')} rows={2} value={draft.headers} onChange={(e) => set({ headers: e.target.value })} placeholder={t('shared-headers-hint')} spellCheck={false} />
            </div>
          </>}
          <div className="set-form__row">
            <label htmlFor={field('project')} className="set-form__label">{t('shared-scope')}</label>
            <select id={field('project')} value={draft.projectId} onChange={(e) => set({ projectId: e.target.value })}>
              <option value="">{t('shared-scope-all')}</option>
              {projects.map((p) => <option key={p.projectId} value={p.projectId}>{p.label}</option>)}
            </select>
          </div>
          {(choices.length > 0 || draft.kinds.length > 0) && (
            <div className="set-form__row" data-shared-kinds="">
              <span className="set-form__label" id={field('kinds')}>{t('shared-kinds')}</span>
              <div className="grid min-w-0 gap-1.5">
                <div className="flex min-w-0 flex-wrap gap-1.5" role="group" aria-labelledby={field('kinds')}>
                  {[...new Set([...choices.map((c) => c.kind), ...draft.kinds])].map((k) => {
                    const on = draft.kinds.includes(k);
                    return <button key={k} type="button" aria-pressed={on} data-kind={k} title={k} className={`kit-btn min-h-11 ${on ? 'kit-btn--primary' : ''}`}
                      onClick={() => set({ kinds: on ? draft.kinds.filter((x) => x !== k) : draft.kinds.length < MAX_KINDS ? [...draft.kinds, k] : draft.kinds })}>
                      <span dir="auto">{kindLabel(k)}</span>
                    </button>;
                  })}
                </div>
                <span className="text-caption text-muted">{t(draft.kinds.length === 0 ? 'shared-kinds-all' : 'shared-kinds-some')}</span>
              </div>
            </div>
          )}
          {(draft.runs === 'address' || draft.runs === 'skill' || usesSecret(draft)) && (
            <SettingsBlock>
              {draft.runs === 'skill' && <Callout icon="think" title={t('shared-skill-title')}>{t('shared-skill-note')}</Callout>}
              {draft.runs === 'address' && <Callout tone="danger" icon="warn" title={t('shared-url-warning-title')}>{t('shared-url-warning')}</Callout>}
              {usesSecret(draft) && <Callout icon="key" title={t('shared-secret-title')}>{t('shared-secret')}</Callout>}
            </SettingsBlock>
          )}
          <div className="set-form__row">
            <span aria-hidden className="set-form__label" />
            <div className="set-form__actions">
              <Button type="submit" variant="primary" disabled={busy} onClick={event => { keySubmit.current = event.detail === 0; }}>{t(list.some((x) => x.name === draft.name) ? 'shared-publish-change' : 'shared-publish')}</Button>
              <Button onClick={event => {
                if (event.detail === 0) afterEdit.current = 'back';
                filesGen.current++; setFileNote(undefined); setDraft(undefined); setError(undefined);
              }} disabled={busy}>{t('shared-cancel')}</Button>
            </div>
          </div>
        </form>
      )}
      {error && <SettingsBlock>{error === 'shared-error-lost'
        ? <p role="status" className="m-0 text-muted">{t(error)}</p>
        : <p role="alert" className="m-0 text-danger">{t(error)}</p>}</SettingsBlock>}
      <ConfirmDialog open={!!removing} title={t('shared-remove-title', { name: removing?.name ?? '' })} body={t('shared-remove-body')}
        returnFocus={() => removeOpener.current} fallbackFocus={() => addButton.current}
        cancel={t('shared-remove-keep')} confirm={t('shared-remove-confirm')} onCancel={() => setRemoving(undefined)} onConfirm={() => void remove()} />
    </SettingsCard>
  );
}
