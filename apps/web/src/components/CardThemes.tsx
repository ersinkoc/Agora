import { searchFold } from '../searchFold';
import * as Dialog from '@radix-ui/react-dialog';
import { createContext, useContext, useRef, useState } from 'react';
import { restoreDialogFocus } from './kit/dialogFocus';
import { getLanguage, t } from '../i18n';
import { visible } from '../net/hidden';
import { plain } from './boardColumns';
import { endedWithError, machineKey } from '../model';
import { agentNumberLabels } from '../net/agentNumber';
import { projectBoard, type ApprovalModel, type MachineModel } from '../net/view';
import { agentDoing } from '../office/model';
import { askKind } from './ApprovalRequest';
import { useAgentRoles } from './useAgentRole';
import { CardBoards, CardFace, cardEdge, cardValue, useCardWork, type Facts } from './CardFace';
import {
  cardFileBytes, cardLimit, cardStates, densities, designFile, fields, fills, frames, logos, rails, maxLines, parseDesignFile, placeField,
  presets, saveCards, showsEnd, spacing, targetKey, targetKinds, targetMatch, THEME_DESIGN, themeLayout, useCardLook, useCards, withLines, type Field, type Layout, type Preferences, type StateDesigns, type TargetDesigns,
} from './cardLayouts';
import { Icon } from './Icon';
import { Button, FilterField, StatusMark } from './kit';
import { foldName } from './startPins';

function example(): Facts {
  const choice = (id: string) => ({ id, name: id, description: '', skipsPermissions: false });
  return {
    work: { claims: 1, reviews: 2, leases: 3, taskId: 'T-41', task: t('cards-example-title') },
    now: 1000000, number: { text: '#42', full: 'studio/agent-42' }, role: { role: 'developer' },
    doing: t('cards-example-step'), title: t('cards-example-title'),
    machine: { id: 'studio', name: 'Studio', os: 'Linux', online: true, agentsRunning: 5, terminalsOpen: 8, memoryBytes: 67108864, build: '1.2.0', lastSeenMs: 999000 },
    agent: {
      id: 'studio/agent-42', name: 'Nova', kind: 'codex', machine: 'Studio', workspace: '~/Atlas', project: 'Atlas',
      state: 'working', since: 880000, startedMs: 400000, preview: '', accent: 'var(--agent-violet)', model: 'GPT-5', effort: 'high',
      provider: 'OpenAI', branch: 'feat/search', filesChanged: 4, tokens: 12400, unreadMessages: 2, unreadWakeReason: 4, unreadSinceMs: 910000, shared: true,
      heldTooLong: { files: 2, commits: 1, filesSinceMs: 360000, commitsSinceMs: 500000 },
      activity: { tool: 'Edit', path: 'search.ts', step: t('cards-example-step'), cut: false, sinceMs: 880000 },
      session: {
        modes: [choice('Auto'), choice('Plan')], models: [choice('GPT-5'), choice('GPT-5 mini')],
        commands: [{ name: 'review', description: '', inputHint: '' }],
        config: [{ ...choice('mode'), category: 'mode', type: 'select', current: 'Auto', choices: [choice('Auto'), choice('Plan')] }],
        currentMode: 'Auto', currentModel: '', contextTokens: 42000, contextWindow: 100000,
      },
      confinement: 'worktree', terminal: true, skipsPermissions: true,
      resources: { cpuPermille: 120, memoryBytes: 1288490189, memoryPeakBytes: 1610612736, processes: 4, outliving: 0, children: [], atMs: 995000 },
    },
  };
}

function Preview({ layout, facts, live }: { layout: Layout; facts: Facts; live?: boolean }) {
  return <span className="ide-row ide-card card-preview" data-frame={layout.frame} data-fill={layout.fill} data-logo={layout.logo} data-state={endedWithError(facts.agent) ? 'failed' : facts.agent.state} style={cardEdge(facts.agent.accent)}>
    <CardFace layout={layout} facts={facts} preview={!live} />
  </span>;
}

function waitingSample(facts: Facts): Facts {
  return { ...facts, agent: { ...facts.agent, id: 'studio/agent-17', name: 'Vega', kind: 'claude', state: 'needs-you', skipsPermissions: false, accent: 'var(--agent-teal)' },
    role: { role: 'leader' }, number: { text: '#17', full: 'studio/agent-17' }, doing: t('cards-example-request') };
}

function closedSample(facts: Facts): Facts {
  return { ...facts, doing: undefined, work: undefined, number: { text: '#35', full: 'studio/agent-35' },
    agent: { ...facts.agent, id: 'studio/agent-35', name: 'Atlas', state: 'finished', closed: true,
      activity: undefined, since: 940000, endedMs: 940000, exitCode: 1, skipsPermissions: false } };
}

interface PreviewSource {
  fleet: readonly Facts['agent'][];
  current?: string;
  factsOf: (a: Facts['agent']) => Facts;
}

export const OpenCardDesigns = createContext<(() => void) | undefined>(undefined);

// The agent list may be unmounted when opened from Appearance or the command palette.
export function CardDesignDialog({ fleet, machines, approvals, close }: {
  fleet: PreviewSource['fleet']; machines: readonly MachineModel[]; approvals: readonly ApprovalModel[]; close: () => void;
}) {
  const roles = useAgentRoles();
  const boards = useContext(CardBoards);
  const numbers = agentNumberLabels(fleet);
  const [width] = useState(() => document.querySelector<HTMLElement>('[data-agent-row]')?.clientWidth || 280);
  return <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
    <Editor standalone fleet={fleet} width={width} close={close} factsOf={agent => {
      const ask = agent.state === 'needs-you' && approvals.find(a => a.agentId === agent.id);
      const tasks = agent.projectId ? projectBoard(boards, agent.projectId)?.tasks : undefined;
      return { agent, now: Date.now(), machine: machines.find(m => m.id === machineKey(agent)),
        number: numbers.get(agent.id), role: roles.get(agent.id),
        doing: ask ? t(`office-asks-${askKind(ask)}`) : agentDoing(agent, tasks ?? [], agent, 60) };
    }} />
  </Dialog.Root>;
}

export function CardThemes({ designFor, closeDesign, ...source }: PreviewSource & { designFor?: string; closeDesign: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const [width, setWidth] = useState(0);
  return <Dialog.Root open={width > 0} onOpenChange={open => {
    const row = button.current?.closest('aside')?.querySelector('[data-agent-row]');
    setWidth(open ? row?.clientWidth || 280 : 0);
  }}>
    <Dialog.Trigger asChild><button ref={button} type="button" className="ide-iconbtn flex-none" title={t('cards-open-hint')} aria-label={t('cards-heading')} data-card-themes=""><Icon name="idCard" /></button></Dialog.Trigger>
    {designFor && <RowDesign key={designFor} {...source} current={designFor} close={closeDesign} />}
    {width > 0 && <Editor {...source} width={width} close={() => setWidth(0)} />}
  </Dialog.Root>;
}

const options = { frame: frames, fill: fills, logo: logos, rail: rails, density: densities, spacing };
const optionDefaults: Record<string, string> = { density: 'comfortable' };
type Draft = { name: string; layout: Layout };
type Revision = Draft | undefined;
type CardHistory = { past: Revision[]; future: Revision[] };

// An undefined revision restores the original without creating a copy of a preset on Apply.
export function recordDraft(history: CardHistory, current: Revision, mergeTyping = false): CardHistory {
  return { past: mergeTyping ? history.past : [...history.past.slice(-49), current], future: [] };
}

// Search the design, never the values supplied by the preview agent.
export function designMatches(query: string, name: string, layout?: Layout) {
  const words = foldName(query).trim().split(/\s+/);
  if (!words[0]) return true;
  const keys = layout ? [
    ...layout.lines.flat(), ...(layout.lines.some(line => line.includes('permissions')) ? ['permission-terms'] : []), layout.frame, layout.fill, layout.density ?? 'comfortable', layout.spacing ?? 'normal',
    ...(layout.logo === 'none' ? [] : ['logo', layout.logo]),
    ...(layout.rail === 'off' ? [] : ['rail', layout.rail]),
  ] : ['name', 'number', 'role', 'parent', 'model', 'effort', 'kind', 'context', 'doing', 'logo'];
  const haystack = foldName([visible(name), ...keys.map(key => t(`cards-${key}`))].join(' '));
  return words.every(word => haystack.includes(word));
}

function AgentChoices({ agents }: { agents: PreviewSource['fleet'] }) {
  return agents.map(a => <option key={a.id} value={a.id}>
    {visible(a.name)} · {visible(a.machine)} · {visible(a.id.split('/').at(-1) ?? '')}{a.closed && ` · ${t('closed-section')}`}
  </option>);
}

function Editor({ close, width, fleet, current, factsOf, standalone }: PreviewSource & { width: number; close: () => void; standalone?: boolean }) {
  // The standalone editor has no Dialog.Trigger for Radix to return to.
  const opener = useRef<HTMLElement | null>(null);
  const prefs = useCards();
  const [base] = useState(prefs);
  const [targets, setTargets] = useState<TargetDesigns>(base.targets ?? {});
  const [rules, setRules] = useState<StateDesigns>(base.byState ?? {});
  const [removed, setRemoved] = useState(new Set<string>());
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [id, setId] = useState(prefs.selected);
  const [pinned, setPinned] = useState(base.pinned ?? []);
  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState('');
  function clearSearch() {
    setSearch('');
    setFilter('');
  }
  const [imports, setImports] = useState<Preferences['custom']>([]);
  const custom = [...imports, ...base.custom.filter(c => !removed.has(c.id))];
  const [edits, setEdits] = useState(new Map<string, Draft>());
  const [histories, setHistories] = useState(new Map<string, CardHistory>());
  const history = histories.get(id) ?? { past: [], future: [] };
  const typing = useRef(false);
  const [slot, setSlot] = useState<{ row: number; col: number }>();
  const lastSlot = useRef<HTMLButtonElement>(null);
  function closePicker() {
    setSlot(undefined);
    lastSlot.current?.focus();
  }
  const [agentId, setAgentId] = useState(current ?? '');
  const agents = fleet.filter(a => !a.closed);
  const sources = fleet.filter(a => !a.interrupted);
  const agent = sources.find(a => a.id === agentId);
  const user = custom.find(c => c.id === id);
  const edit = edits.get(id);
  const name = edit?.name ?? user?.name ?? '';
  const draft = edit?.layout ?? user?.layout ?? presets[id];
  // "Follow the theme" is not a design to edit: it shows the active theme's suggestion, or Classic where the theme has none.
  const themed = themeLayout(useCardLook());
  const facts = example();
  // The picker lists board data even when the design does not use any yet.
  const work = useCardWork(presets.board);
  function previewFacts(a: Facts['agent']) {
    const data = factsOf(a);
    return a.closed ? { ...data, doing: undefined, title: undefined } : { ...data, work: work?.get(a.id) };
  }
  const live = agent && previewFacts(agent);
  const fromFile = imports.some(c => c.id === id);
  const changes = edits.size + imports.filter(c => !edits.has(c.id)).length;
  function addDesigns(designs: Draft[]) {
    const stamp = crypto.getRandomValues(new Uint32Array(3)).join('-');
    const added = designs.map((design, i) => ({ ...design, id: `user-${stamp}-${i}` }));
    if (!added[0]) return;
    setError(undefined);
    setImports([...added, ...imports]);
    clearSearch();
    setId(added[0].id);
  }
  function remove() {
    setRevision(undefined);
    const rest = new Map(histories);
    rest.delete(id);
    setHistories(rest);
    setPinned(pinned.filter(key => key !== id));
    setTargets(Object.fromEntries(Object.entries(targets).filter(([, value]) => value !== id)));
    setRules(Object.fromEntries(Object.entries(rules).filter(([, value]) => value !== id)));
    if (fromFile) setImports(imports.filter(c => c.id !== id));
    else setRemoved(new Set(removed).add(id));
    setId('classic');
  }
  function setRevision(next: Revision) {
    const revisions = new Map(edits);
    if (next) revisions.set(id, next);
    else revisions.delete(id);
    setEdits(revisions);
    setError(undefined);
  }
  function change(next: Revision, mergeTyping = false) {
    setHistories(new Map(histories).set(id, recordDraft(history, edit, mergeTyping)));
    setRevision(next);
  }
  function step(undo: boolean) {
    const stack = undo ? history.past : history.future;
    if (!stack.length) return;
    const next = undo
      ? { past: stack.slice(0, -1), future: [...history.future, edit] }
      : { past: [...history.past, edit], future: stack.slice(0, -1) };
    setHistories(new Map(histories).set(id, next));
    setRevision(stack.at(-1));
  }
  async function apply(copy: boolean) {
    if (saving) return;
    const byState = { ...rules };
    const next: Preferences = { selected: id, custom: [], pinned, byState, targets: { ...targets } };
    const pending = new Map(edits);
    for (const design of imports) if (!pending.has(design.id)) pending.set(design.id, design);
    if (copy && draft) pending.set(id, { name, layout: draft });
    const stamp = crypto.getRandomValues(new Uint32Array(3)).join('-');
    let serial = 0;
    for (const [key, change] of pending) {
      const existing = custom.some(c => c.id === key);
      const selected = existing && !(key === id && copy) ? key : `user-${stamp}-${serial++}`;
      const label = change.name.trim() || t('cards-mine', { count: custom.length + next.custom.length + 1 });
      const entry = { id: selected, name: copy && key === id ? t('cards-copy-name', { name: label.slice(0, 48) }) : label, layout: change.layout };
      if (key === id) next.selected = selected;
      // Edited presets become named designs. A copy leaves the original assignments intact.
      if (!existing) {
        next.pinned = next.pinned?.map(pin => pin === key ? selected : pin);
        for (const state of cardStates) if (byState[state] === key) byState[state] = selected;
        for (const target of Object.keys(targets)) if (targets[target] === key) next.targets![target] = selected;
      }
      next.custom.push(entry);
    }
    setSaving(true);
    const failure = await saveCards(base, next, removed);
    setSaving(false);
    if (failure) setError(failure);
    else close();
  }
  function update(layout: Layout) {
    change({ name, layout });
  }
  function moveLine(row: number, offset: number) {
    if (!draft || !draft.lines[row + offset]) return;
    const lines = [...draft.lines];
    const [line] = lines.splice(row, 1);
    if (!line) return;
    lines.splice(row + offset, 0, line);
    update({ ...draft, lines });
  }
  const choices = designChoices(custom);
  const gallery: GalleryItem[] = [
    { id: 'classic', name: t('cards-classic') },
    { id: THEME_DESIGN, name: t('cards-theme'), layout: themed },
    ...choices.map(c => {
      const edit = edits.get(c.id);
      return { id: c.id, name: visible(edit?.name.trim() || c.name), layout: edit?.layout ?? c.layout, pending: !!edit || imports.includes(c) };
    }),
  ];
  const rank = new Map(pinned.map((key, index) => [key, index]));
  const results = gallery.filter(c => {
    if (filter === 'pinned') {
      if (!rank.has(c.id)) return false;
    } else if (filter === 'mine') {
      if (!c.id.startsWith('user-') && !c.pending) return false;
    } else if (filter && (c.layout?.lines.length ?? 2) !== Number(filter)) return false;
    return designMatches(search, c.name, c.layout);
  }).sort((a, b) => (rank.get(a.id) ?? pinned.length) - (rank.get(b.id) ?? pinned.length));
  function togglePin(key: string, button: HTMLButtonElement) {
    setPinned(rank.has(key) ? pinned.filter(pin => pin !== key) : [key, ...pinned]);
    const list = button.closest('.card-gallery');
    requestAnimationFrame(() => {
      const target = button.isConnected ? button : list?.querySelector<HTMLButtonElement>('[data-design-pin]');
      if (target) {
        target.focus({ preventScroll: true });
        target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      } else list?.closest('.card-library')?.querySelector<HTMLElement>('[data-design-filter]')?.focus();
    });
  }
  return <Dialog.Portal>
    <Dialog.Overlay className="fixed inset-0 z-50 bg-surface-0/70 backdrop-blur-sm" />
    <Dialog.Content className="kit-dialog card-editor" aria-describedby={undefined}
      onOpenAutoFocus={() => { if (standalone && document.activeElement instanceof HTMLElement) opener.current = document.activeElement; }}
      onCloseAutoFocus={event => restoreDialogFocus(event, () => opener.current)}>
      <div className="card-editor-head">
        <Dialog.Title className="kit-dialog__title me-auto">{t('cards-heading')}</Dialog.Title>
        <CardFiles key={id} saved={base.custom} remaining={cardLimit - custom.length} onImport={addDesigns}
          selected={draft && { layout: draft, name: name.trim() || user?.name || t(`cards-preset-${id}`) }} />
        <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
        <div className="flex flex-wrap gap-2">
          <CompareCards gallery={gallery} pinned={pinned} current={id} fleet={sources} initialAgent={agent?.id}
            factsOf={previewFacts}
            choose={(design, source) => { clearSearch(); setId(design); setAgentId(source); }} />
          <StateCards rules={rules} change={setRules} fallback={id} choices={choices} edits={edits} themed={themed} />
          <TargetCards agents={agents} current={agentId} rules={rules} targets={targets} change={setTargets}
            fallback={id} choices={choices} edits={edits} factsOf={previewFacts} themed={themed} />
        </div>
      </div>
      <div className="card-studio">
        <div className="card-library">
          <div className="card-filter-row">
            <FilterField data-design-search="" label={t('cards-find-design')} value={search} onChange={setSearch} />
            <select data-design-filter="" aria-label={t('cards-filter-design')} value={filter} onChange={e => setFilter(e.target.value)}>
              <option value="">{t('cards-all-designs')}</option>
              <option value="pinned">{t('cards-pinned')}</option>
              <option value="mine">{t('cards-my-designs')}</option>
              {Array.from({ length: maxLines }, (_, i) => <option key={i} value={i + 1}>{t('cards-line-count', { count: i + 1 })}</option>)}
            </select>
          </div>
          {(search || filter) && <div className="card-result-count">
            <span role="status">{t('cards-results', { count: results.length })}</span>
            <Button size="sm" variant="ghost" data-clear-designs="" onClick={clearSearch}>{t('cards-clear-filters')}</Button>
          </div>}
          <div className="card-gallery" key={search + '/' + filter}>
            {results.map(c => {
              const pinned = rank.has(c.id);
              const label = t(pinned ? 'cards-unpin' : 'cards-pin', { name: c.name });
              return <div key={c.id} className="card-choice">
                <button type="button" className="card-choice-main" data-preset={c.layout && c.id !== THEME_DESIGN ? c.id : undefined}
                  data-design-theme={c.id === THEME_DESIGN ? '' : undefined}
                  aria-pressed={id === c.id} onClick={() => setId(c.id)}>
                  <span className="card-choice-name">
                    <span className="truncate">{c.name}{c.pending && ' •'}</span>
                    {c.layout && <span className="flex-none font-normal text-muted">{t('cards-lines', { count: c.layout.lines.length })}</span>}
                  </span>
                  {c.layout && <Preview layout={c.layout} facts={showsEnd(c.layout) ? closedSample(facts) : facts} />}
                </button>
                {/* Following the theme is a choice for all cards, not a design to keep at hand: it has no pin. */}
                {c.id !== THEME_DESIGN && <button type="button" className="ide-iconbtn card-choice-pin" data-design-pin={c.id} data-pinned={pinned}
                  aria-label={label} title={label} onClick={e => togglePin(c.id, e.currentTarget)}><Icon name="pin" /></button>}
              </div>;
            })}
          </div>
        </div>
        <div className="grid min-w-0 content-start gap-3 overflow-auto pe-1">
          {fromFile && <p role="status" className="m-0 text-muted">{t('cards-import-pending', { count: imports.length })}</p>}
          {id === THEME_DESIGN ? <div className="grid gap-2" data-theme-design="">
            <p className="m-0">{t('cards-theme-hint')}</p>
            {themed ? <Preview layout={themed} facts={facts} /> : <p className="m-0 text-muted">{t('cards-theme-none')}</p>}
          </div> : !draft ? <>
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
                  <AgentChoices agents={sources} />
                </select>
              </label>
            </div>
            <div className="card-preview-area" data-live={live ? true : undefined}>
              <div className="mx-auto w-full min-w-0" style={{ maxWidth: width }}>
              <Preview layout={draft} facts={live ?? facts} live={!!live} />
              {!live && <Preview layout={draft} facts={showsEnd(draft) ? closedSample(facts) : waitingSample(facts)} />}
              </div>
            </div>
            {showsEnd(draft) && <p className="m-0 text-muted">{t('cards-end-hint')}</p>}
            <div className="flex flex-wrap items-center gap-1">
              <Button size="sm" data-card-undo="" disabled={!history.past.length} onClick={() => step(true)}>
                <Icon name="wentBack" />{t('cards-undo')}
              </Button>
              <Button size="sm" data-card-redo="" disabled={!history.future.length} onClick={() => step(false)}>
                <Icon name="wentBack" className="size-4 -scale-x-100" />{t('cards-redo')}
              </Button>
              {edit && <Button size="sm" variant="ghost" onClick={() => change(undefined)}>{t('cards-reset')}</Button>}
            </div>
            <label>{t('cards-design-name')}<input data-design-name="" maxLength={48} value={name} placeholder={user?.name ?? t(`cards-preset-${id}`)}
              onBlur={() => { typing.current = false; }}
              onChange={e => {
                change({ layout: draft, name: e.target.value }, typing.current);
                typing.current = true;
              }} /></label>
            <div className="grid grid-cols-2 gap-2">
              {(Object.keys(options) as (keyof typeof options)[]).map(k => <label key={k}>{t(`cards-${k}`)}
                <select data-card-option={k} value={draft[k] ?? optionDefaults[k] ?? 'normal'} onChange={e => update({ ...draft, [k]: e.target.value })}>
                  {options[k].map(o => <option key={o} value={o}>{t(`cards-${o}`)}</option>)}
                </select>
              </label>)}
              <label>{t('cards-featured')}
                <select data-card-option="featured" value={draft.featured ?? ''}
                  onChange={e => update({ ...draft, featured: (e.target.value || undefined) as Field | undefined })}>
                  <option value="">{t('cards-off')}</option>
                  {draft.lines.flat().map(field => <option key={field} value={field}>{t(`cards-${field}`)}</option>)}
                </select>
              </label>
            </div>
            {draft.lines.map((line, row) => <div key={row}>
              <div className="flex items-center gap-1">
                <span className="me-auto">{t('cards-line', { count: row + 1 })}</span>
                {draft.lines.length > 1 && [-1, 1].map(offset => {
                  const label = t(offset < 0 ? 'cards-line-up' : 'cards-line-down', { count: row + 1 });
                  return <button key={offset} type="button" className="ide-iconbtn size-6"
                    data-move-line={offset} disabled={!draft.lines[row + offset]} aria-label={label} title={label}
                    onClick={() => moveLine(row, offset)}>
                    <Icon name="arrowUp" className={offset < 0 ? 'size-3.5' : 'size-3.5 rotate-180'} />
                  </button>;
                })}
                {!line.includes('name') && <button type="button" className="ide-iconbtn size-6"
                  aria-label={t('cards-remove-line', { count: row + 1 })}
                  onClick={() => update(withLines(draft, draft.lines.filter((_, i) => row !== i)))}><Icon name="trash" className="size-3.5" /></button>}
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
        {user && <Button variant="danger-ghost" className="me-auto" onClick={remove}>{t('cards-remove')}</Button>}
        <Dialog.Close asChild><Button>{t('team-cancel')}</Button></Dialog.Close>
        {user && !fromFile && changes <= (edit ? 1 : 0) && <Button disabled={saving} onClick={() => void apply(true)}>{t('cards-copy')}</Button>}
        <Button variant="primary" disabled={saving} onClick={() => void apply(false)}>{changes > (edit || fromFile ? 1 : 0) ? t('cards-save-all', { count: changes }) : t(changes ? 'cards-save' : 'cards-apply')}</Button>
      </div>
    </Dialog.Content>
  </Dialog.Portal>;
}

type GalleryItem = { id: string; name: string; layout?: Layout; pending?: boolean };

function CompareCards({ gallery, current, pinned, fleet, initialAgent, factsOf, choose }: {
  gallery: GalleryItem[]; current: string; pinned: string[]; initialAgent?: string;
  fleet: PreviewSource['fleet']; factsOf: PreviewSource['factsOf']; choose: (design: string, agent: string) => void;
}) {
  const [pair, setPair] = useState<[string, string]>();
  const [source, setSource] = useState('');
  const [width, setWidth] = useState(288);
  function open() {
    // A choice drawn as Classic (Classic itself, or following a theme with no card look) has no card to compare.
    const first = gallery.some(c => c.id === current && c.layout) ? current : pinned.find(id => id !== 'classic') ?? 'minimal';
    const second = pinned.find(id => id !== first && id !== 'classic') ?? (first === 'cockpit' ? 'minimal' : 'cockpit');
    setSource(initialAgent ?? '');
    setPair([first, second]);
  }
  const agent = pair && fleet.find(a => a.id === source);
  const sample = example();
  const layouts = gallery.filter((c): c is GalleryItem & { layout: Layout } => !!c.layout);
  const columns = pair?.map(id => layouts.find(c => c.id === id)!);
  const rows = agent ? [factsOf(agent)] : [sample, columns?.some(c => showsEnd(c.layout)) ? closedSample(sample) : waitingSample(sample)];
  const fieldsOf = (layout: Layout) => new Set([...layout.lines.flat(), ...(layout.rail === 'off' ? [] : [layout.rail])]);
  return <Dialog.Root open={!!pair} onOpenChange={show => show ? open() : setPair(undefined)}>
    <Dialog.Trigger asChild><Button size="sm" data-card-compare="">{t('cards-compare')}</Button></Dialog.Trigger>
    {pair && columns && <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog card-states card-compare">
        <div className="flex items-center justify-between">
          <Dialog.Title className="kit-dialog__title">{t('cards-compare-heading')}</Dialog.Title>
          <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
        </div>
        <Dialog.Description className="m-0 text-muted">{t('cards-compare-hint')}</Dialog.Description>
        <div className="grid min-w-0 grid-cols-1 content-start gap-3 overflow-auto pe-1">
          <div className="card-compare-options">
            <label>{t('cards-preview-source')}
              <select data-compare-source="" value={agent?.id ?? ''} onChange={e => setSource(e.target.value)}>
                <option value="">{t('cards-preview')}</option>
                <AgentChoices agents={fleet} />
              </select>
            </label>
            <label>{t('cards-compare-width')}
              <select data-compare-width="" value={width} onChange={e => setWidth(Number(e.target.value))}>
                {[220, 288, 390].map(px => <option key={px} value={px}>{t('cards-width-px', { count: px })}</option>)}
              </select>
            </label>
          </div>
          <div className="card-compare-grid">
            {columns.map((c, i) => {
              const other = fieldsOf(columns[1 - i]!.layout);
              const extra = [...fieldsOf(c.layout)].filter(f => !other.has(f));
              return <section key={i} className="card-compare-column">
                <label>{t('cards-compare-side', { count: i + 1 })}
                  <select data-compare-side={i} value={c.id} onChange={e => {
                    const next: [string, string] = [...pair];
                    next[i] = e.target.value;
                    setPair(next);
                  }}>
                    {layouts.map(item => <option key={item.id} value={item.id} disabled={item.id === pair[1 - i]}>{item.name}{item.pending && ' •'}</option>)}
                  </select>
                </label>
                <div className="card-compare-samples" style={{ maxWidth: width }}>
                  {rows.map(f => <Preview key={f.agent.id} layout={c.layout} facts={f} live={!!agent} />)}
                </div>
                <div className="grid gap-1">
                  <strong>{t('cards-line-count', { count: c.layout.lines.length })}</strong>
                  <span className="text-muted">{t('cards-compare-extra')}</span>
                  <div className="flex flex-wrap gap-1" data-extra-fields={i}>
                    {extra.length ? extra.map(f => <span key={f} className="card-extra-field">{t(`cards-${f}`)}</span>) : t('cards-compare-no-extra')}
                  </div>
                </div>
                <Button data-compare-choose={i} onClick={() => { setPair(undefined); choose(c.id, agent?.id ?? ''); }}>{t('cards-compare-pick')}</Button>
              </section>;
            })}
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Portal>}
  </Dialog.Root>;
}

function designChoices(custom: Preferences['custom']) {
  return [...custom, ...Object.entries(presets).map(([id, layout]) => ({ id, layout, name: t(`cards-preset-${id}`) }))];
}

// The design an id names, "Follow the theme" included: its card is the active theme's suggestion, or none (Classic) without one.
type Choice = { id: string; name: string; layout?: Layout };
function pick(id: string, choices: Preferences['custom'], themed: Layout | undefined): Choice | undefined {
  return id === THEME_DESIGN ? { id, name: t('cards-theme'), layout: themed } : choices.find(c => c.id === id);
}

// Keep a single dialog outside the windowed rows. A disappearing agent must never switch the edit to a neighbour.
function RowDesign({ fleet, current, factsOf, close }: PreviewSource & { current: string; close: () => void }) {
  const prefs = useCards();
  const [base] = useState(prefs);
  const themed = themeLayout(useCardLook());
  const work = useCardWork(presets.board);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string>();
  const agent = fleet.find(a => a.id === current && !a.closed);
  async function apply(targets: TargetDesigns) {
    if (!agent || saving) return;
    setSaving(true);
    const failure = await saveCards(base, { ...base, targets, custom: [] }, new Set());
    setSaving(false);
    if (failure) setError(failure);
    else close();
  }
  return <TargetCards agents={agent ? [agent] : []} current={current} rules={base.byState ?? {}} targets={base.targets ?? {}}
    fallback={base.selected} choices={designChoices(base.custom)} edits={new Map()} change={apply} themed={themed}
    direct={{ close, saving, error }} factsOf={a => ({ ...factsOf(a), work: work?.get(a.id) })} />;
}

function TargetCards({ agents, current, factsOf, rules, targets, change, fallback, choices, edits, direct, themed }: {
  direct?: { close: () => void; saving: boolean; error?: string };
  agents: Facts['agent'][]; current: string; factsOf: PreviewSource['factsOf'];
  rules: StateDesigns; targets: TargetDesigns; change: (next: TargetDesigns) => void;
  fallback: string; choices: Preferences['custom']; edits: Map<string, Draft>; themed: Layout | undefined;
}) {
  const [draft, setDraft] = useState<TargetDesigns | undefined>(direct ? targets : undefined);
  const [selected, setSelected] = useState(current);
  const count = Object.keys(targets).length;
  const agent = draft && (agents.find(a => a.id === selected) ?? agents[0]);
  const stateDesign = agent && rules[agent.state];
  const active = agent && draft && (stateDesign ?? targetMatch(draft, agent) ?? fallback);
  const choice = active && pick(active, choices, themed);
  const layout = choice && (edits.get(choice.id)?.layout ?? choice.layout);
  const label = (c: Choice) => visible(edits.get(c.id)?.name.trim() || c.name);
  return <Dialog.Root open={!!draft} onOpenChange={open => {
    if (direct && !open) return direct.close();
    setSelected(current);
    setDraft(open ? targets : undefined);
  }}>
    {!direct && <Dialog.Trigger asChild><Button size="sm" data-card-targets="">{t('cards-targets')}{count > 0 && <span>{count}</span>}</Button></Dialog.Trigger>}
    {draft && <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog card-states card-targets" data-row-design={direct ? current : undefined}>
        <div className="flex items-center justify-between">
          <Dialog.Title className="kit-dialog__title">{t(direct ? 'cards-row-design' : 'cards-targets')}</Dialog.Title>
          <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
        </div>
        <Dialog.Description className="m-0 text-muted">{t(direct ? 'cards-row-hint' : 'cards-target-hint')}</Dialog.Description>
        <div className="grid min-w-0 grid-cols-1 content-start gap-3 overflow-auto pe-1">
          {agent ? <>
            {direct ? <strong className="truncate">{visible(agent.name)} · {visible(agent.machine)}</strong> : <label>{t('cards-preview-source')}
              <select data-card-subject="" value={agent.id} onChange={event => setSelected(event.target.value)}>
                <AgentChoices agents={agents} />
              </select>
            </label>}
            <div className="card-target-preview grid gap-2" aria-live="polite">
              <strong className="flex min-w-0 items-center gap-2"><StatusMark state={agent.state} />
                <span className="truncate">{stateDesign ? t('cards-state-wins') : t('cards-active-design')} · {choice ? label(choice) : t('cards-classic')}</span>
              </strong>
              {layout && <Preview layout={layout} facts={factsOf(agent)} live />}
            </div>
            {targetKinds.map(kind => {
              const key = targetKey(agent, kind);
              if (!key) return null;
              const title = kind === 'agent' ? agent.name : kind === 'project' ? agent.project ?? agent.workspace : agent.machine;
              return <label className="card-state-row" data-assigned={!!draft[key]} key={kind}>
                <span className="grid gap-1"><strong>{t(`cards-${kind}`)}</strong><span className="truncate text-muted">{visible(title)}</span></span>
                <select data-card-target={kind} value={draft[key] ?? ''} onChange={event => {
                  const next = { ...draft };
                  if (event.target.value) next[key] = event.target.value;
                  else delete next[key];
                  setDraft(next);
                }}>
                  <option value="">{t('cards-inherit')}</option>
                  <option value="classic">{t('cards-classic')}</option>
                  {choices.map(c => <option key={c.id} value={c.id}>{label(c)}</option>)}
                </select>
              </label>;
            })}
          </> : <p>{t('cards-target-empty')}</p>}
          {!direct && <Button size="sm" variant="ghost" data-target-clear="" disabled={!Object.keys(draft).length} onClick={() => setDraft({})}>{t('cards-target-clear')}</Button>}
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          {direct?.error && <p role="alert" className="m-0 w-full text-danger">{t(direct.error)}</p>}
          <Dialog.Close asChild><Button>{t('team-cancel')}</Button></Dialog.Close>
          <Button data-target-confirm="" variant="primary" disabled={!!direct && (!agent || direct.saving)} onClick={() => {
            change(draft);
            if (!direct) setDraft(undefined);
          }}>{t(direct ? 'cards-apply' : 'cards-confirm-states')}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>}
  </Dialog.Root>;
}

function StateCards({ rules, change, fallback, choices, edits, themed }: {
  rules: StateDesigns; change: (next: StateDesigns) => void; fallback: string;
  choices: Preferences['custom']; edits: Map<string, Draft>; themed: Layout | undefined;
}) {
  const [draft, setDraft] = useState<StateDesigns>();
  const count = Object.keys(rules).length;
  const label = (choice: Choice) => visible(edits.get(choice.id)?.name.trim() || choice.name);
  const main = pick(fallback, choices, themed);
  return <Dialog.Root open={!!draft} onOpenChange={open => setDraft(open ? rules : undefined)}>
    <Dialog.Trigger asChild><Button size="sm" data-card-states="">{t('cards-states')}{count > 0 && <span>{count}</span>}</Button></Dialog.Trigger>
    {draft && <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog card-states">
        <div className="flex items-center justify-between">
          <Dialog.Title className="kit-dialog__title">{t('cards-states')}</Dialog.Title>
          <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
        </div>
        <Dialog.Description className="m-0 text-muted">{t('cards-states-hint')}</Dialog.Description>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" data-card-suggest="" onClick={() => setDraft({ 'needs-you': 'watch', working: 'cockpit', idle: 'minimal', finished: 'git' })}>{t('cards-suggest')}</Button>
          <Button size="sm" variant="ghost" data-card-clear="" onClick={() => setDraft({})}>{t('cards-clear-states')}</Button>
        </div>
        <div className="grid min-w-0 content-start gap-2 overflow-auto pe-1">
          {cardStates.map(state => {
            const choice = pick(draft[state] ?? fallback, choices, themed);
            const layout = choice && (edits.get(choice.id)?.layout ?? choice.layout);
            const sample = state === 'finished' && showsEnd(layout) ? closedSample(example()) : example();
            sample.agent.state = state;
            if (state !== 'working') {
              sample.doing = state === 'needs-you' ? t('cards-example-request') : undefined;
              sample.agent.activity = undefined;
            }
            return <div key={state} className="card-state-row" data-assigned={!!draft[state]}>
              <label>
                <span className="flex items-center gap-2 font-semibold"><StatusMark state={state} />{t(`state-${state}`)}</span>
                <select data-card-state={state} value={draft[state] ?? ''} onChange={event => {
                  const next = { ...draft };
                  if (event.target.value) next[state] = event.target.value;
                  else delete next[state];
                  setDraft(next);
                }}>
                  <option value="">{t('cards-default', { name: main ? label(main) : t('cards-classic') })}</option>
                  <option value="classic">{t('cards-classic')}</option>
                  {choices.map(c => <option key={c.id} value={c.id}>{label(c)}</option>)}
                </select>
              </label>
              {layout ? <Preview layout={layout} facts={sample} /> : <span className="text-muted">{t('cards-classic')}</span>}
            </div>;
          })}
        </div>
        <div className="flex justify-end gap-2">
          <Dialog.Close asChild><Button>{t('team-cancel')}</Button></Dialog.Close>
          <Button data-card-confirm="" variant="primary" onClick={() => { change(draft); setDraft(undefined); }}>{t('cards-confirm-states')}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>}
  </Dialog.Root>;
}

function FieldPicker({ layout, facts, row, col, close, choose }: {
  layout: Layout; facts: Facts; row: number; col: number; close: () => void; choose: (field: Field | '') => void;
}) {
  const search = useRef<HTMLInputElement>(null);
  const [filter, setFilter] = useState('');
  const [available, setAvailable] = useState(false);
  const current = layout.lines[row]?.[col];
  const query = searchFold(filter.trim());
  const choices = fields.flatMap(field => {
    const label = t(`cards-${field}`);
    const value = visible(plain(cardValue(field, facts) ?? '', 160));
    const used = layout.lines.findIndex(line => line.includes(field));
    if (available && !value || current === 'name' && used < 0) return [];
    if (query && !searchFold(`${label} ${value}`).includes(query)) return [];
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

function CardFiles({ selected, saved, remaining, onImport }: {
  selected?: Draft; saved: Draft[]; remaining: number; onImport: (designs: Draft[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string>();
  const input = useRef<HTMLInputElement>(null);
  const request = useRef(0);
  function download(designs: Draft[]) {
    try {
      const link = document.createElement('a');
      const url = URL.createObjectURL(new Blob([designFile(designs)], { type: 'application/json' }));
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      link.href = url;
      link.download = 'agent-cards.json';
      link.click();
      setOpen(false);
    } catch { setError('cards-export-error'); }
  }
  async function read(file: File) {
    const token = ++request.current;
    try {
      const designs = file.size <= cardFileBytes && parseDesignFile(await file.text());
      if (token !== request.current) return;
      if (!designs) { setError('cards-import-error'); return; }
      if (designs.length > remaining) { setError('cards-limit'); return; }
      setOpen(false);
      onImport(designs);
    } catch { if (token === request.current) setError('cards-import-error'); }
  }
  return <Dialog.Root open={open} onOpenChange={next => { request.current++; setError(undefined); setOpen(next); }}>
    <Dialog.Trigger asChild><button type="button" className="ide-iconbtn" data-card-files="" title={t('cards-files-heading')} aria-label={t('cards-files-heading')}>
      <Icon name="download" />
    </button></Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-[60] bg-surface-0/70" />
      <Dialog.Content className="kit-dialog z-[70]" aria-describedby={undefined}>
        <div className="col-span-2 grid min-w-0 gap-3">
          <div className="flex items-center justify-between">
            <Dialog.Title className="kit-dialog__title">{t('cards-files-heading')}</Dialog.Title>
            <Dialog.Close asChild><button type="button" className="ide-iconbtn" aria-label={t('team-cancel')}><Icon name="close" /></button></Dialog.Close>
          </div>
          <p className="m-0 text-sm text-muted">{t('cards-file-info')}</p>
          <Button data-export-card="" disabled={!selected} onClick={() => selected && download([selected])}>
            <Icon name="download" />{t('cards-export-current')}
          </Button>
          <Button data-export-library="" disabled={!saved.length} onClick={() => download(saved)}>
            <Icon name="download" />{t('cards-export-saved', { count: saved.length })}
          </Button>
          <input ref={input} hidden type="file" accept=".json,application/json" onChange={e => {
            const file = e.target.files?.[0];
            e.target.value = '';
            if (file) void read(file);
          }} />
          <Button data-import-card="" variant="primary" onClick={() => input.current?.click()}><Icon name="upload" />{t('cards-import')}</Button>
          {error && <p className="m-0 text-sm text-danger" role="alert">{t(error)}</p>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
