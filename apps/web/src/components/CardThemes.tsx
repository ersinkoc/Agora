import * as Dialog from '@radix-ui/react-dialog';
import { useRef, useState } from 'react';
import { getLanguage, t } from '../i18n';
import { visible } from '../net/hidden';
import { plain } from './boardColumns';
import { CardFace, cardValue, useCardWork, type Facts } from './CardFace';
import { fields, fills, frames, logos, rails, maxLines, placeField, presets, saveCards, useCards, type Field, type Layout, type Preferences } from './cardLayouts';
import { Icon } from './Icon';
import { Button } from './kit';

function example(): Facts {
  return {
    work: { claims: 1, reviews: 2, leases: 3, taskId: 'T-41', task: t('cards-example-title') },
    now: 1000000, number: { text: '#42', full: 'studio/agent-42' }, role: { role: 'developer' },
    doing: t('cards-example-step'), title: t('cards-example-title'),
    machine: { id: 'studio', name: 'Studio', os: 'Linux', online: true, agentsRunning: 5, build: '1.2.0', lastSeenMs: 999000 },
    agent: {
      id: 'studio/agent-42', name: 'Nova', kind: 'codex', machine: 'Studio', workspace: '~/Atlas', project: 'Atlas',
      state: 'working', since: 880000, startedMs: 400000, preview: '', accent: 'var(--agent-violet)', model: 'GPT-5', effort: 'high',
      provider: 'OpenAI', branch: 'feat/search', filesChanged: 4, tokens: 12400, unreadMessages: 2, shared: true,
      activity: { tool: 'Edit', path: 'search.ts', step: t('cards-example-step'), cut: false, sinceMs: 880000 },
      session: { modes: [], models: [], currentMode: 'Auto', currentModel: '', contextTokens: 42000, contextWindow: 100000 },
      confinement: 'worktree', terminal: true, skipsPermissions: true,
    },
  };
}

function Preview({ layout, facts, live }: { layout: Layout; facts: Facts; live?: boolean }) {
  return <span className="ide-row ide-card card-preview" data-frame={layout.frame} data-fill={layout.fill} data-logo={layout.logo} data-state={facts.agent.state}>
    <CardFace layout={layout} facts={facts} preview={!live} />
  </span>;
}

interface PreviewSource {
  fleet: readonly Facts['agent'][];
  current?: string;
  factsOf: (a: Facts['agent']) => Facts;
}

export function CardThemes(source: PreviewSource) {
  const button = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = useState(0);
  return <Dialog.Root open={width > 0} onOpenChange={open => {
    const row = button.current?.closest('aside')?.querySelector('[data-agent-row]');
    setWidth(open ? row?.clientWidth || 280 : 0);
  }}>
    <Dialog.Trigger asChild><button ref={button} type="button" className="ide-iconbtn flex-none" title={t('cards-heading')} aria-label={t('cards-heading')} data-card-themes=""><Icon name="palette" /></button></Dialog.Trigger>
    {width > 0 && <Editor {...source} width={width} close={() => setWidth(0)} />}
  </Dialog.Root>;
}

const options = { frame: frames, fill: fills, logo: logos, rail: rails };
type Draft = { name: string; layout: Layout };
function Editor({ close, width, fleet, current, factsOf }: PreviewSource & { width: number; close: () => void }) {
  const prefs = useCards();
  const [base] = useState(prefs);
  const [removed, setRemoved] = useState(new Set<string>());
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [id, setId] = useState(prefs.selected);
  const custom = base.custom.filter(c => !removed.has(c.id));
  const [edits, setEdits] = useState(new Map<string, Draft>());
  const [slot, setSlot] = useState<{ row: number; col: number }>();
  const lastSlot = useRef<HTMLButtonElement>(null);
  function closePicker() {
    setSlot(undefined);
    lastSlot.current?.focus();
  }
  const [agentId, setAgentId] = useState(current ?? '');
  const agents = fleet.filter(a => !a.closed);
  const agent = agents.find(a => a.id === agentId);
  const user = custom.find(c => c.id === id);
  const edit = edits.get(id);
  const name = edit?.name ?? user?.name ?? '';
  const draft = edit?.layout ?? user?.layout ?? presets[id];
  const facts = example();
  // The picker lists board data even when the design does not use any yet.
  const work = useCardWork(presets.board);
  const live = agent && { ...factsOf(agent), work: work?.get(agent.id) };
  function reset() {
    const remaining = new Map(edits);
    remaining.delete(id);
    setEdits(remaining);
  }
  async function apply(copy: boolean) {
    if (saving) return;
    const next: Preferences = { selected: id, custom: [] };
    const pending = new Map(edits);
    if (copy && draft) pending.set(id, { name, layout: draft });
    const stamp = crypto.getRandomValues(new Uint32Array(3)).join('-');
    let serial = 0;
    for (const [key, change] of pending) {
      const existing = custom.some(c => c.id === key);
      const selected = existing && !(key === id && copy) ? key : `user-${stamp}-${serial++}`;
      const label = change.name.trim() || t('cards-mine', { count: custom.length + next.custom.length + 1 });
      const entry = { id: selected, name: copy && key === id ? t('cards-copy-name', { name: label.slice(0, 48) }) : label, layout: change.layout };
      if (key === id) next.selected = selected;
      next.custom.push(entry);
    }
    setSaving(true);
    const failure = await saveCards(base, next, removed);
    setSaving(false);
    if (failure) setError(failure);
    else close();
  }
  function update(layout: Layout, nextName = name) {
    setEdits(new Map(edits).set(id, { name: nextName, layout }));
  }
  const choices = [...custom, ...Object.entries(presets).map(([id, layout]) => ({ id, layout, name: t(`cards-preset-${id}`) }))];
  return <Dialog.Portal>
    <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
    <Dialog.Content className="kit-dialog card-editor" aria-describedby={undefined}>
      <div className="flex items-center justify-between">
        <Dialog.Title className="kit-dialog__title">{t('cards-heading')}</Dialog.Title>
        <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
      </div>
      <div className="card-studio">
        <div className="card-gallery">
          <button type="button" aria-pressed={id === 'classic'} onClick={() => setId('classic')}>{t('cards-classic')}</button>
          {choices.map(c => <button type="button" key={c.id} data-preset={c.id} aria-pressed={id === c.id} onClick={() => setId(c.id)}>
            <span className="flex items-center justify-between gap-2"><span className="truncate">{visible(edits.get(c.id)?.name || c.name)}{edits.has(c.id) && ' •'}</span>
              <span className="flex-none font-normal text-muted">{t('cards-lines', { count: (edits.get(c.id)?.layout ?? c.layout).lines.length })}</span></span>
            <Preview layout={edits.get(c.id)?.layout ?? c.layout} facts={facts} />
          </button>)}
        </div>
        <div className="grid min-w-0 content-start gap-3 overflow-auto pe-1">
          {!draft ? <>
            <p>{t('cards-classic-hint')}</p>
            {['spine', 'board', 'full'].map(key => <button key={key} type="button" className="grid gap-1 text-start" onClick={() => setId(key)}>
              <strong>{t(`cards-preset-${key}`)}</strong>
              {presets[key] && <Preview layout={presets[key]} facts={facts} />}
            </button>)}
          </> : <>
            <div className="grid min-w-0 gap-1">
              <label>{t('cards-preview-source')}
                <select data-preview-source="" value={agent?.id ?? ''} onChange={e => setAgentId(e.target.value)}>
                  <option value="">{t('cards-preview')}</option>
                  {agents.map(a => <option key={a.id} value={a.id}>{visible(a.name)} · {visible(a.machine)} · {visible(a.id.split('/').at(-1) ?? '')}</option>)}
                </select>
              </label>
            </div>
            <div className="card-preview-area" data-live={live ? true : undefined}>
              <div className="mx-auto w-full min-w-0" style={{ maxWidth: width }}>
              <Preview layout={draft} facts={live ?? facts} live={!!live} />
              {!live && <Preview layout={draft} facts={{ ...facts, agent: { ...facts.agent, name: 'Vega', kind: 'claude', state: 'needs-you', skipsPermissions: false, accent: 'var(--agent-teal)' },
                role: { role: 'leader' }, number: { text: '#17', full: 'studio/agent-17' }, doing: t('cards-example-request') }} />}
              </div>
            </div>
            <label>{t('cards-design-name')}<input maxLength={48} value={name} placeholder={user?.name ?? t(`cards-preset-${id}`)}
              onChange={e => update(draft, e.target.value)} /></label>
            <div className="grid grid-cols-2 gap-2">
              {(Object.keys(options) as (keyof typeof options)[]).map(k => <label key={k}>{t(`cards-${k}`)}
                <select value={draft[k]} onChange={e => update({ ...draft, [k]: e.target.value })}>
                  {options[k].map(o => <option key={o} value={o}>{t(`cards-${o}`)}</option>)}
                </select>
              </label>)}
            </div>
            {draft.lines.map((line, row) => <div key={row}>
              <div className="flex items-center justify-between">{t('cards-line', { count: row + 1 })}
                {!line.includes('name') && <button type="button" className="ide-iconbtn size-6"
                  aria-label={t('cards-remove-line', { count: row + 1 })}
                  onClick={() => update({ ...draft, lines: draft.lines.filter((_, i) => row !== i) })}><Icon name="trash" className="size-3.5" /></button>}
              </div>
              <div className="grid grid-cols-3 gap-1">{[0, 1, 2].map(col => {
                const field = line[col];
                const label = field ? t(`cards-${field}`) : t('cards-empty');
                return <button type="button" className="card-slot" key={col} title={label} aria-haspopup="dialog"
                  aria-label={`${t('cards-position', { count: row + 1, field: col + 1 })} · ${label}`}
                  disabled={col > line.length} onClick={e => { lastSlot.current = e.currentTarget; setSlot({ row, col }); }}>
                  <span className="truncate">{label}</span><Icon name={field ? 'chevronDown' : 'plus'} className="size-3" />
                </button>;
              })}</div>
            </div>)}
            {draft.lines.length < maxLines && <Button size="sm" onClick={() => update({ ...draft, lines: [...draft.lines, []] })}>
              <Icon name="plus" />{t('cards-add-line')}
            </Button>}
            {slot && <FieldPicker layout={draft} facts={live ?? facts} {...slot} close={closePicker}
              choose={field => { update(placeField(draft, slot.row, slot.col, field)); closePicker(); }} />}
            <p className="m-0 text-muted">{t('cards-hint')}</p>
            {draft.lines.some(line => line.includes('title')) && <p className="m-0">{t('cards-title-hint')}</p>}
          </>}
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">
        {error && <p role="alert" className="m-0 w-full text-danger">{t(error)}</p>}
        {user && <Button variant="danger-ghost" className="me-auto" onClick={() => { reset(); setRemoved(new Set(removed).add(id)); setId('classic'); }}>{t('cards-remove')}</Button>}
        {edit && <Button variant="ghost" onClick={reset}>{t('cards-reset')}</Button>}
        <Dialog.Close asChild><Button>{t('team-cancel')}</Button></Dialog.Close>
        {user && edits.size <= (edit ? 1 : 0) && <Button disabled={saving} onClick={() => void apply(true)}>{t('cards-copy')}</Button>}
        <Button variant="primary" disabled={saving} onClick={() => void apply(false)}>{edits.size > (edit ? 1 : 0) ? t('cards-save-all', { count: edits.size }) : t(edit ? 'cards-save' : 'cards-apply')}</Button>
      </div>
    </Dialog.Content>
  </Dialog.Portal>;
}

function FieldPicker({ layout, facts, row, col, close, choose }: {
  layout: Layout; facts: Facts; row: number; col: number; close: () => void; choose: (field: Field | '') => void;
}) {
  const search = useRef<HTMLInputElement>(null);
  const [filter, setFilter] = useState('');
  const [available, setAvailable] = useState(false);
  const current = layout.lines[row]?.[col];
  const query = filter.trim().toLocaleLowerCase(getLanguage());
  const choices = fields.flatMap(field => {
    const label = t(`cards-${field}`);
    const value = visible(plain(cardValue(field, facts) ?? '', 160));
    const used = layout.lines.findIndex(line => line.includes(field));
    if (available && !value || current === 'name' && used < 0) return [];
    if (query && !`${label} ${value}`.toLocaleLowerCase(getLanguage()).includes(query)) return [];
    return [{ field, label, value, used }];
  });
  return <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog card-picker" aria-describedby={undefined}
        onOpenAutoFocus={e => { e.preventDefault(); search.current?.focus(); }}>
        <div className="flex items-center justify-between">
          <Dialog.Title className="kit-dialog__title">{t('cards-position', { count: row + 1, field: col + 1 })}</Dialog.Title>
          <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
        </div>
        <input type="search" ref={search} aria-label={t('cards-search')} placeholder={t('cards-search')} value={filter} onChange={e => setFilter(e.target.value)} />
        <div className="flex items-center justify-between gap-2">
          <label className="flex items-center gap-2"><input type="checkbox" checked={available} onChange={e => setAvailable(e.target.checked)} />{t('cards-available')}</label>
          {current && current !== 'name' && <Button variant="ghost" size="sm" onClick={() => choose('')}>{t('cards-clear')}</Button>}
        </div>
        <div className="card-fields">
          {!choices.length && <p role="status">{t('cards-no-match')}</p>}
          {choices.map(({ field, label, value, used }) => <button key={field} type="button" data-choice={field}
            aria-pressed={field === current} onClick={() => choose(field)}>
            <span className="flex items-center justify-between gap-1">
              <strong className="truncate">{label}</strong>
              {used >= 0 && <span className="flex-none text-xs text-muted">{t('cards-line', { count: used + 1 })}</span>}
            </span>
            <bdi className="truncate text-xs text-muted" title={value}>{value || t('session-not-reported')}</bdi>
          </button>)}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
