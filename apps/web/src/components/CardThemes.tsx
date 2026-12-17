import * as Dialog from '@radix-ui/react-dialog';
import { useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { CardFace, type Facts } from './CardFace';
import { fields, fills, frames, logos, rails, layoutOf, presets, saveCards, useCards, type Field, type Layout, type Preferences } from './cardLayouts';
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

function Preview({ layout, facts }: { layout: Layout; facts: Facts }) {
  return <span className="ide-row ide-card card-preview" data-frame={layout.frame} data-fill={layout.fill} data-logo={layout.logo} data-state={facts.agent.state}>
    <CardFace layout={layout} facts={facts} preview />
  </span>;
}

export function CardThemes() {
  const [open, setOpen] = useState(false);
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger asChild><button type="button" className="ide-iconbtn flex-none" title={t('cards-heading')} aria-label={t('cards-heading')} data-card-themes=""><Icon name="palette" /></button></Dialog.Trigger>
    {open && <Editor close={() => setOpen(false)} />}
  </Dialog.Root>;
}

const options = { frame: frames, fill: fills, logo: logos, rail: rails };
function Editor({ close }: { close: () => void }) {
  const prefs = useCards();
  const [id, setId] = useState(prefs.selected);
  const [custom, setCustom] = useState(prefs.custom);
  const [name, setName] = useState(custom.find(c => c.id === id)?.name ?? '');
  const [draft, setDraft] = useState<Layout | undefined>(layoutOf(prefs));
  const [dirty, setDirty] = useState(false);
  const facts = example();
  const user = custom.find(c => c.id === id);
  const pick = (selected: string) => {
    setId(selected);
    setDraft(layoutOf({ selected, custom }));
    setName(custom.find(c => c.id === selected)?.name ?? '');
    setDirty(false);
  };
  function apply(copy: boolean) {
    const next: Preferences = { selected: id, custom };
    if (draft && (dirty || copy)) {
      const selected = user && !copy ? id : 'user-' + Date.now();
      const entry = { id: selected, name: name.trim() || t('cards-mine', { count: custom.length + 1 }), layout: draft };
      next.selected = selected;
      next.custom = [entry, ...custom.filter(c => c.id !== selected)];
    }
    saveCards(next);
    close();
  }
  function update(layout: Layout) { setDirty(true); setDraft(layout); }
  function changeField(row: number, col: number, field: Field | '') {
    if (!draft) return;
    const lines = Array.from({ length: 3 }, (_, i) => [...(draft.lines[i] ?? [])]);
    const old = lines[row]?.[col];
    for (const line of lines) {
      if (!field || !line.includes(field)) continue;
      line.splice(line.indexOf(field), 1, ...(old ? [old] : []));
    }
    lines[row]?.splice(col, 1, ...(field ? [field] : []));
    while (!lines.at(-1)?.length && lines.length > 1) lines.pop();
    update({ ...draft, lines });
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
          <button type="button" aria-pressed={id === 'classic'} onClick={() => pick('classic')}>{t('cards-classic')}</button>
          {choices.map(c => <button type="button" key={c.id} data-preset={c.id} aria-pressed={id === c.id} onClick={() => pick(c.id)}>
            <span className="flex items-center justify-between gap-2"><span className="truncate">{visible(c.name)}</span>
              <span className="flex-none font-normal text-muted">{t('cards-lines', { count: c.layout.lines.length })}</span></span>
            <Preview layout={c.layout} facts={facts} />
          </button>)}
        </div>
        <div className="grid min-w-0 content-start gap-3 overflow-auto pe-1">
          {!draft ? <>
            <p>{t('cards-classic-hint')}</p>
            {['spine', 'board', 'full'].map(key => <button key={key} type="button" className="grid gap-1 text-start" onClick={() => pick(key)}>
              <strong>{t(`cards-preset-${key}`)}</strong>
              {presets[key] && <Preview layout={presets[key]} facts={facts} />}
            </button>)}
          </> : <>
            <div className="grid gap-1"><strong>{t('cards-preview')}</strong>
              <Preview layout={draft} facts={facts} />
              <Preview layout={draft} facts={{ ...facts, agent: { ...facts.agent, name: 'Vega', kind: 'claude', state: 'needs-you', skipsPermissions: false, accent: 'var(--agent-teal)' },
                role: { role: 'leader' }, number: { text: '#17', full: 'studio/agent-17' }, doing: t('cards-example-request') }} />
            </div>
            <label>{t('cards-design-name')}<input maxLength={48} value={name} placeholder={user?.name ?? t(`cards-preset-${id}`)}
              onChange={e => { setName(e.target.value); setDirty(true); }} /></label>
            <div className="grid grid-cols-2 gap-2">
              {(Object.keys(options) as (keyof typeof options)[]).map(k => <label key={k}>{t(`cards-${k}`)}
                <select value={draft[k]} onChange={e => update({ ...draft, [k]: e.target.value })}>
                  {options[k].map(o => <option key={o} value={o}>{t(`cards-${o}`)}</option>)}
                </select>
              </label>)}
            </div>
            {[0, 1, 2].map(row => <div key={row}>{t('cards-line', { count: row + 1 })}
              <div className="grid grid-cols-3 gap-1">{[0, 1, 2].map(col => {
                const current = draft.lines[row]?.[col];
                return <select key={col} aria-label={t('cards-position', { count: row + 1, field: col + 1 })} value={current ?? ''}
                  disabled={col > (draft.lines[row]?.length ?? 0)}
                  onChange={e => changeField(row, col, e.target.value as Field | '')}>
                  <option value="" disabled={current === 'name'}>{t('cards-empty')}</option>
                  {fields.map(f => <option key={f} value={f} disabled={current === 'name' && !draft.lines.flat().includes(f)}>{t(`cards-${f}`)}</option>)}
                </select>;
              })}</div>
            </div>)}
            <p className="m-0 text-muted">{t('cards-hint')}</p>
            {draft.lines.some(line => line.includes('title')) && <p className="m-0">{t('cards-title-hint')}</p>}
          </>}
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">
        {user && <Button variant="danger-ghost" className="me-auto" onClick={() => { setCustom(custom.filter(c => c.id !== id)); pick('classic'); }}>{t('cards-remove')}</Button>}
        <Dialog.Close asChild><Button>{t('team-cancel')}</Button></Dialog.Close>
        {user && <Button onClick={() => apply(true)}>{t('cards-copy')}</Button>}
        <Button variant="primary" onClick={() => apply(false)}>{t(dirty ? 'cards-save' : 'cards-apply')}</Button>
      </div>
    </Dialog.Content>
  </Dialog.Portal>;
}
