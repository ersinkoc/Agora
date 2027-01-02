// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { sessionsOf } from '../net/sessions';
import type { BoardModel } from '../net/view';
import { CardThemes } from './CardDesigns';
import { CardDesignDialog, designMatches, recordDraft } from './CardThemes';
import { CardFace, cardValue } from './CardFace';
import { cardFileBytes, cardViews, designFile, fields, layoutOf, parseDesignFile, placeField, presets, readCards, saveCards, type Layout } from './cardLayouts';
import { CardSessionSource, heldTitle, useCardSessions } from './CardSession';
import { LeaderMenu, leaderChoices } from './LeaderMenu';

import { CloseAgentMenu } from './CloseAgent';
import { agora } from '../gen/agora.js';
import { teamKey } from '../net/team';
import { TeamContext } from './teamSource';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
setLanguage('en');
const agent: AgentTileModel = {
  id: 'm/agent-1', kind: 'codex', machineId: 'm', projectId: 'p', state: 'needs-you', name: 'Nova',
  accent: 'var(--agent-sky)', machine: 'm', workspace: '/src', preview: '', skipsPermissions: true,
  firstRunId: '01'.repeat(16), runId: new Uint8Array(16).fill(1),
};

describe('agent card designs', () => {
  it('lets labels shorten without taking their counts with them', () => {
    const host = document.createElement('div');
    host.innerHTML = renderToStaticMarkup(<CardFace layout={{ ...presets.board!, lines: [['claims', 'reviews', 'leases'], ['items', 'missing']] }}
      facts={{ agent: { ...agent, sharedItems: ['a', 'b'], notGivenItems: [{ name: 'c', code: 'offline' }] }, now: 1, work: { claims: 1, reviews: 2, leases: 13 } }} preview />);
    for (const [field, n] of [['claims', 1], ['reviews', 2], ['leases', 13], ['items', 2], ['missing', 1]] as const) {
      const fact = host.querySelector(`[data-fact="${field}"]`)!;
      expect(fact.querySelector('bdi .truncate')?.textContent).toBe(t(`cards-${field}`));
      expect(fact.querySelector('bdi .shrink-0')?.textContent).toBe(` · ${n}`);
      expect(fact.querySelector('bdi')?.textContent).toBe(fact.getAttribute('title'));
      if (field !== 'items' && field !== 'missing') expect(fact.querySelector('.card-count')?.textContent).toBe(String(n));
    }
  });

  it('returns to the Settings button after Escape in the standalone editor', async () => {
    const trigger = document.body.appendChild(document.createElement('button'));
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    try {
      trigger.focus();
      act(() => root.render(<CardDesignDialog fleet={[agent]} machines={[]} approvals={[]} close={() => root.render(null)} />));
      expect(document.querySelector('[role="dialog"]')?.contains(document.activeElement)).toBe(true);
      act(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
      await act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
      expect(document.querySelector('[role="dialog"]')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    } finally {
      act(() => root.unmount());
      host.remove();
      trigger.remove();
    }
  });

  it('bounds each design history, coalesces typing and clears redo after a new edit', () => {
    const draft = { name: 'New', layout: presets.dossier! };
    let history = recordDraft({ past: [], future: [draft] }, undefined);
    expect(history).toEqual({ past: [undefined], future: [] });
    history = recordDraft(history, draft, true);
    expect(history.past).toEqual([undefined]);
    for (let i = 0; i < 60; i++) history = recordDraft(history, { ...draft, name: String(i) });
    expect(history.past).toHaveLength(50);
    expect(history.past[0]?.name).toBe('10');
    expect(history.past.at(-1)?.name).toBe('59');
  });

  it('finds designs by name, fields, rail and appearance without searching agent data', () => {
    expect(designMatches('git files', 'Team', presets.git)).toBe(true);
    expect(designMatches('Team title', 'Team', presets.git)).toBe(false);
    expect(designMatches('vertical number stripe', 'Team', presets.spine)).toBe(true);
    expect(designMatches('logo', 'Plain', presets.minimal)).toBe(false);
    expect(designMatches('Café', 'CAFE', presets.minimal)).toBe(true);
    expect(designMatches('Nova', 'Studio', presets.session)).toBe(false);
    expect(designMatches('session title', 'Studio', presets.session)).toBe(true);
    expect(designMatches('model', 'Classic')).toBe(true);
    try {
      setLanguage('tr');
      expect(designMatches('OTURUM basligi', 'Test', presets.session)).toBe(true);
      expect(designMatches('izinler', 'Test', presets.guard)).toBe(true);
      expect(designMatches('GİT DOSYA', 'Test', presets.git)).toBe(true);
    } finally { setLanguage('en'); }
  });

  it('keeps identity, state, requests and the permission warning with sparse data in every layout', () => {
    expect(Object.keys(presets).length).toBeGreaterThanOrEqual(20);
    for (const [id, layout] of Object.entries(presets)) {
      const prefs = { selected: 'user-test', custom: [{ id: 'user-test', name: id, layout }] };
      expect(layoutOf(readCards(JSON.stringify(prefs)))).toEqual(layout);
      const html = renderToStaticMarkup(<CardFace layout={layout} facts={{ agent, now: 1, doing: 'Review edits' }} preview />);
      expect(html).toContain('Nova');
      expect(html).toContain('Review edits');
      expect(html).toContain('data-no-ask');
      expect(html).toContain(t('state-needs-you'));
    }
    for (const field of fields) expect(t(`cards-${field}`)).not.toBe('cards-' + field);
  });

  it('stops the run clock at exit, keeps error codes distinct from signals and omits unavailable measurements', () => {
    const facts = { agent: { ...agent, closed: true, startedMs: 1000, endedMs: 43000, exitCode: 7 }, now: 90000 };
    expect(cardValue('age', facts)).toBe('42 s');
    expect(cardValue('age', { ...facts, now: 180000, stale: true })).toBe('42 s');
    expect(cardValue('age', { ...facts, agent: { ...facts.agent, endedMs: undefined } })).toBeUndefined();
    expect(cardValue('exit', facts)).toBe(t('fleet-exit-code', { code: 7 }));
    expect(cardValue('exit', { ...facts, agent: { ...facts.agent, exitCode: -11 } })).toBeUndefined();
    expect(cardValue('state', facts)).toBe(t('closed-failed-signal'));
    expect(cardValue('ended', { ...facts, stale: true })).toBeUndefined();
    expect(cardValue('memory', facts)).toBeUndefined();
    const machine = { id: 'm', name: 'm', online: true, agentsRunning: 2, memoryBytes: 67108864, os: 'Linux', lastSeenMs: 85000, terminalsOpen: 0 };
    expect(cardValue('memory', { ...facts, machine })).toContain('64 MB');
    expect(cardValue('terminals', { ...facts, machine })).toContain('0');
    expect(cardValue('last-seen', { ...facts, machine, stale: true })).toBeUndefined();
    const heldTooLong = { files: 1, filesSinceMs: 30000, commits: 2, commitsSinceMs: 10000 };
    const held = { ...facts, agent: { ...agent, heldTooLong } };
    expect(cardValue('files-age', held)).toBe('1 min');
    expect(cardValue('commits-age', { ...held, stale: true })).toBeUndefined();
  });

  it('shows remaining context and session choices without double counting replacement pickers', () => {
    const opt = { id: 'm', name: 'Model', description: '', skipsPermissions: false };
    const session = {
      currentMode: '', currentModel: '', contextTokens: 99, contextWindow: 100, modes: [opt], models: [opt],
      config: [{ ...opt, type: 'select' as const, category: 'model' as const, current: 'm', choices: [opt, { ...opt, id: 'n' }] }],
      commands: [{ name: 'review', description: '', inputHint: '' }],
    };
    const facts = { agent: { ...agent, session, hostKind: 'shell' }, now: 1 };
    expect(cardValue('remaining', facts)).toBe('1 token left');
    session.contextTokens = 103;
    expect(cardValue('remaining', facts)).toBe('0 tokens left');
    session.contextWindow = 0;
    expect(cardValue('remaining', facts)).toBeUndefined();
    expect(cardValue('host', facts)).toBe('Shell');
    expect(cardValue('models', facts)).toBe('2 models');
    for (const field of ['modes', 'commands', 'settings'] as const) {
      expect(cardValue(field, facts)).toMatch(/^1 /);
      expect(cardValue(field, { agent, now: 1 })).toBeUndefined();
    }
  });

  it('omits stale activity and explains only known wake reasons for pending messages', () => {
    const activity = { path: '', tool: 'Edit', step: '', sinceMs: 1000, cut: false };
    const facts = { agent: { ...agent, state: 'working' as const, activity, unreadMessages: 1, unreadWakeReason: 2 }, now: 61000 };
    expect(cardValue('activity-age', facts)).toBe('1 min');
    expect(cardValue('wake-reason', facts)).toBe(t('agent-unread-why', { reason: 2 }));
    const acknowledged = { ...facts, agent: { ...facts.agent, unreadWakeOutcome: 1 as const } };
    expect(cardValue('wake-reason', acknowledged)).toBe("Only the leader can wake this agent. A wake-up started a turn");
    expect(cardValue('wake-reason', { ...acknowledged, stale: true })).toBeUndefined();
    for (const field of ['activity-age', 'wake-reason'] as const) {
      expect(cardValue(field, { ...facts, stale: true })).toBeUndefined();
      expect(cardValue(field, { ...facts, agent: { ...facts.agent, closed: true } })).toBeUndefined();
    }
    expect(cardValue('activity-age', { ...facts, agent: { ...facts.agent, state: 'idle' } })).toBeUndefined();
    expect(cardValue('wake-reason', { ...facts, agent: { ...facts.agent, unreadMessages: 0 } })).toBeUndefined();
    expect(cardValue('wake-reason', { ...facts, agent: { ...facts.agent, unreadWakeReason: 99 } })).toBeUndefined();
  });

  it('moves and swaps fields without duplicating them or dropping the name', () => {
    const card: Layout = { frame: 'plain', fill: 'base', logo: 'small', rail: 'off', lines: [['name', 'model'], ['role']] };
    expect(placeField(card, 0, 0, '')).toBe(card);
    expect(placeField(card, 0, 0, 'state')).toBe(card);
    expect(placeField(card, 0, 0, 'role').lines).toEqual([['role', 'model'], ['name']]);
    expect(placeField(card, 0, 2, 'name').lines).toEqual([['model', 'name'], ['role']]);
    expect(placeField(card, 1, 1, 'model').lines).toEqual([['name'], ['role', 'model']]);
    expect(card.lines).toEqual([['name', 'model'], ['role']]);
  });

  it('round-trips layouts and strips extra properties in both directions', () => {
    const layout: Layout = { ...presets.dossier!, spacing: 'roomy', featured: 'model' };
    const entry = { id: 'user-local', name: 'Team', title: 'Private title', layout: { ...layout, agent } };
    const text = designFile([entry]);
    expect(text).not.toContain('Private title');
    expect(text).not.toContain('user-local');
    expect(text).not.toContain('Nova');
    expect(parseDesignFile(text)).toEqual([{ name: 'Team', layout }]);
    const incoming = JSON.stringify({ format: 'agent-cards', version: 1, designs: [entry] });
    expect(parseDesignFile(incoming)).toEqual([{ name: 'Team', layout }]);
    expect(placeField(layout, 1, 1, 'folder').featured).toBeUndefined();
    expect(placeField(layout, 1, 1, 'kind').featured).toBe('model');
  });

  it('rejects invalid files without importing a partial collection', () => {
    const one = { name: 'Theme', layout: presets.minimal! };
    const pack = (extra: object) => JSON.stringify({ format: 'agent-cards', version: 1, designs: [one, extra] });
    expect(parseDesignFile(pack({ ...one, layout: { ...one.layout, spacing: 'bad' } }))).toBeUndefined();
    expect(parseDesignFile(pack({ ...one, layout: { ...one.layout, featured: 'files' } }))).toBeUndefined();
    expect(parseDesignFile(pack({ ...one, layout: { ...one.layout, lines: [['name', 'script']] } }))).toBeUndefined();
    expect(parseDesignFile(pack({ ...one, name: '   ' }))).toBeUndefined();
    expect(parseDesignFile(designFile(Array(101).fill(one)))).toBeUndefined();
    expect(parseDesignFile(designFile([one]) + ' '.repeat(cardFileBytes))).toBeUndefined();
    expect(parseDesignFile('{')).toBeUndefined();
    expect(parseDesignFile(JSON.stringify({ format: 'agent-cards', version: 2, designs: [one] }))).toBeUndefined();
  });

  it('accepts six lines and rejects a seventh or a repeated field', () => {
    const layout = presets.dossier!;
    const restored = (lines: Layout['lines']) => layoutOf(readCards(JSON.stringify({
      selected: 'user-test', custom: [{ id: 'user-test', name: 'Test', layout: { ...layout, lines } }],
    })));
    expect(restored(layout.lines)?.lines).toHaveLength(6);
    expect(restored([...layout.lines, ['machine']])).toBeUndefined();
    expect(restored([['name'], ['name']])).toBeUndefined();
  });

  it('falls back to classic for corrupted storage and unknown fields', () => {
    expect(layoutOf(readCards('{'))).toBeUndefined();
    const layout = { ...presets.minimal, lines: [['name', 'script']] };
    expect(readCards(JSON.stringify({ selected: 'user-a', custom: [{ id: 'user-a', name: 'A', layout }] })).custom).toEqual([]);
  });

  it('preserves valid designs alongside malformed and duplicate entries', () => {
    const good = { id: 'user-ok', name: 'Good', layout: presets.minimal };
    const custom = [null, { ...good, id: 'user-' }, { ...good, id: 'user-' + 'x'.repeat(65) },
      { ...good, name: 'x'.repeat(129) }, good, { ...good, name: 'Duplicate' }];
    expect(readCards(JSON.stringify({ custom, selected: good.id }))).toEqual({ custom: [good], selected: good.id });
  });

  it('resolves state layouts independently and drops unknown references', () => {
    const custom = [{ id: 'user-test', name: 'Test', layout: presets.session! }];
    const prefs = readCards(JSON.stringify({ custom, selected: 'board',
      byState: { working: 'user-test', idle: 'classic', finished: 'git', unknown: 'toString', bogus: 'board', 'needs-you': 'user-gone' } }));
    expect(prefs.byState).toEqual({ working: 'user-test', idle: 'classic', finished: 'git' });
    const { views } = cardViews(prefs);
    expect(views.get('working')?.titles).toBe(true);
    expect(views.get('idle')?.layout).toBeUndefined();
    expect(views.get('finished')?.layout).toBe(presets.git);
    expect(views.get('needs-you')?.layout).toBe(presets.board);
    expect(views.get('unknown')?.titles).toBe(false);
  });

  it('applies state, agent, shared project and machine designs in order, even with identical labels', () => {
    const targets = { 'machine/m': 'git', 'project/github.com/org/repo#123': 'board', 'agent/m/agent-1': 'classic',
      'project/bad': 'user-gone', 'other/key': 'git', constructor: 'git' };
    const prefs = readCards(JSON.stringify({ custom: [], selected: 'minimal', byState: { working: 'session' }, targets }));
    expect(Object.keys(prefs.targets!)).toHaveLength(3);
    const { viewOf, layouts } = cardViews(prefs);
    const a = { ...agent, projectId: 'github.com/Org/Repo#123' };
    expect(viewOf({ ...a, state: 'working' }).titles).toBe(true);
    expect(viewOf(a).layout).toBeUndefined();
    expect(viewOf({ ...a, id: 'm/agent-2' }).layout).toBe(presets.board);
    expect(viewOf({ ...a, id: 'n/agent-1', machineId: 'n' }).layout).toBe(presets.board);
    expect(viewOf({ ...agent, id: 'm/agent-2' }).layout).toBe(presets.git);
    expect(viewOf({ ...agent, id: 'n/agent-2', machineId: 'n' }).layout).toBe(presets.minimal);
    expect(viewOf({ ...agent, id: 'x', machineId: undefined }).layout).toBe(presets.minimal);
    expect(layouts).toContain(presets.board);
  });

  it('merges independent assignments, warns on a stale change and removes dangling links', async () => {
    const key = 'fleet.cardThemes.v1';
    const before = localStorage.getItem(key);
    localStorage.removeItem(key);
    const empty = readCards(null);
    const read = () => readCards(localStorage.getItem(key));
    try {
      const custom = [{ id: 'user-test', name: 'Test', layout: presets.session! }];
      await saveCards(empty, { ...empty, custom, targets: { 'machine/m': 'user-test' } }, new Set());
      await saveCards(empty, { ...empty, targets: { 'project/p': 'board' } }, new Set());
      expect(read().targets).toEqual({ 'machine/m': 'user-test', 'project/p': 'board' });
      expect(await saveCards(empty, { ...empty, targets: { 'machine/m': 'git' } }, new Set())).toBe('cards-target-conflict');
      await saveCards(read(), { ...read(), custom: [] }, new Set(['user-test']));
      expect(read().targets).toEqual({ 'project/p': 'board' });
    } finally {
      if (before === null) localStorage.removeItem(key); else localStorage.setItem(key, before);
    }
  });

  it('deduplicates pins and merges changes from stale tabs without reviving removed designs', async () => {
    const key = 'fleet.cardThemes.v1';
    const before = localStorage.getItem(key);
    localStorage.removeItem(key);
    const empty = readCards(null);
    const read = () => readCards(localStorage.getItem(key));
    expect(readCards(JSON.stringify({ pinned: ['classic', 'git', 'git', 'constructor', 'user-missing', null] })).pinned)
      .toEqual(['classic', 'git']);
    try {
      const custom = [{ id: 'user-test', name: 'Test', layout: presets.session! }];
      await saveCards(empty, { ...empty, custom, pinned: ['user-test', 'git'] }, new Set());
      const stale = read();
      await saveCards(empty, { ...empty, pinned: ['board'] }, new Set());
      expect(read().pinned).toEqual(['board', 'user-test', 'git']);
      await saveCards(stale, { ...stale, custom: [], pinned: ['user-test'] }, new Set());
      expect(read().pinned).toEqual(['board', 'user-test']);
      await saveCards(read(), { ...read(), custom: [] }, new Set(['user-test']));
      expect(read().pinned).toEqual(['board']);
      expect(read().selected).toBe('classic');
    } finally {
      if (before === null) localStorage.removeItem(key); else localStorage.setItem(key, before);
    }
  });

  it('merges separate state edits, blocks conflicting assignments and clears removed designs', async () => {
    const key = 'fleet.cardThemes.v1';
    const before = localStorage.getItem(key);
    localStorage.removeItem(key);
    const empty = readCards(null);
    const read = () => readCards(localStorage.getItem(key));
    try {
      const custom = [{ id: 'user-test', name: 'Test', layout: presets.session! }];
      await saveCards(empty, { custom, selected: 'git', byState: { working: 'user-test' } }, new Set());
      await saveCards(empty, { ...empty, byState: { idle: 'minimal' } }, new Set());
      expect(read()).toEqual({ custom, selected: 'git', byState: { working: 'user-test', idle: 'minimal' } });
      expect(await saveCards(empty, { ...empty, byState: { working: 'git' } }, new Set())).toBe('cards-state-conflict');
      await saveCards(read(), { ...read(), custom: [] }, new Set(['user-test']));
      expect(read().byState).toEqual({ idle: 'minimal' });
    } finally {
      if (before === null) localStorage.removeItem(key); else localStorage.setItem(key, before);
    }
  });

  it('merges stale tabs by id, guards conflicts and never commits a failed save', async () => {
    const key = 'fleet.cardThemes.v1';
    const before = localStorage.getItem(key);
    localStorage.removeItem(key);
    const empty = readCards(null);
    const first = { id: 'user-a', name: 'First', layout: presets.minimal! };
    const second = { id: 'user-b', name: 'Second', layout: presets.git! };
    const save = (entry: typeof first) => saveCards(empty, { custom: [entry], selected: entry.id }, new Set());
    const read = () => readCards(localStorage.getItem(key));
    try {
      expect(await save(first)).toBeUndefined();
      const stale = read();
      expect(await save(second)).toBeUndefined();
      expect(read().custom).toEqual([second, first]);
      expect(await saveCards(stale, { selected: first.id, custom: [] }, new Set())).toBeUndefined();
      expect(read().custom).toEqual([second, first]);
      const changed = { ...first, name: 'Updated' };
      await saveCards(stale, { selected: first.id, custom: [changed] }, new Set());
      expect(await saveCards(stale, empty, new Set([first.id]))).toBe('cards-conflict');
      expect(read().custom).toEqual([changed, second]);
      await saveCards(read(), empty, new Set([first.id]));
      expect(read().custom).toEqual([second]);
      vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('full'); });
      expect(await save(first)).toBe('cards-save-failed');
      expect(read().custom).toEqual([second]);
    } finally {
      vi.restoreAllMocks();
      if (before === null) localStorage.removeItem(key); else localStorage.setItem(key, before);
    }
  });

  it('keeps the newest session lookup when replies arrive in reverse order', async () => {
    const host = document.createElement('div');
    const root = createRoot(host);
    const pending: ((title: string) => void)[] = [];
    const load = () => new Promise<ReturnType<typeof sessionsOf>>(resolve => {
      pending.push(title => resolve(sessionsOf([{ sessionId: 's', openAgentId: 'agent-1', openState: 2, title }])));
    });
    function Test() {
      const session = useCardSessions()({ ...agent, worktree: { path: '/src', branch: 'main' } },
        { id: 'm', name: 'm', os: 'Linux', online: true, agentsRunning: 1, lastSeenMs: 1 });
      return <button onClick={session?.action.run}>{session?.title}</button>;
    }
    try {
      await act(async () => root.render(<CardSessionSource.Provider value={load}><Test /></CardSessionSource.Provider>));
      const button = host.querySelector('button')!;
      act(() => { button.click(); button.click(); });
      await act(async () => pending[1]!('Latest'));
      await act(async () => pending[0]!('Earlier'));
      expect(button.textContent).toBe('Latest');
    } finally { act(() => root.unmount()); }
  });

  it('only uses a unique running conversation held by this agent', () => {
    const rows = sessionsOf(['agent-1', 'agent-2', 'agent-1'].map((openAgentId, i) => ({
      sessionId: String(i), title: 'Title ' + i, openState: 2, openAgentId,
    })));
    expect(heldTitle(rows, 'agent-1')).toBeUndefined();
    expect(heldTitle(rows, 'agent-2')).toBe('Title 1');
    expect(heldTitle(rows, 'agent-3')).toBeUndefined();
  });

  it('keeps the row design tied to the chosen agent when the list changes', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const other = { ...agent, id: 'm/agent-2', name: 'Vega' };
    const show = (fleet: AgentTileModel[]) => act(async () => {
      root.render(<CardThemes fleet={fleet} current={other.id} designFor={agent.id} closeDesign={() => {}} open={false} onClose={() => {}} from={{ current: null }}
        factsOf={a => ({ agent: a, now: 1 })} />);
    });
    try {
      await show([other, agent]);
      const dialog = document.querySelector<HTMLElement>('[data-row-design]')!;
      expect(dialog.textContent).toContain(agent.name);
      expect(dialog.textContent).not.toContain(other.name);
      expect(dialog.querySelector('[data-target-clear]')).toBeNull();
      await show([other]);
      expect(dialog.querySelector('[data-card-target]')).toBeNull();
      expect(dialog.querySelector<HTMLButtonElement>('[data-target-confirm]')?.disabled).toBe(true);
    } finally { act(() => root.unmount()); host.remove(); }
  });

  it('opens the role submenu and sends only after confirming for the named agent', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const board = { projectId: 'p', writer: { id: 'm', name: 'local' } } as BoardModel;
    let sends = 0;
    const source = { agents: [agent], send: async () => { sends++; }, online: new Set(['m']), speaks: () => true };
    const click = async (selector: string) => {
      const button = document.querySelector<HTMLButtonElement>(selector);
      expect(button, selector).toBeTruthy();
      await act(async () => button?.click());
    };
    try {
      const show = (version: string) => act(async () => {
        const teams = new Map([[teamKey('p', 'm'), { projectId: 'p', writer: 'm', members: [], version }]]);
        root.render(<TeamContext.Provider value={{ ...source, teams }}>
          <LeaderMenu boards={[board]}><CloseAgentMenu agent={agent} where="row" /></LeaderMenu>
        </TeamContext.Provider>);
      });
      const choose = async () => {
        await click('button[aria-haspopup="menu"]');
        await click(`[data-label="${t('team-give-role')}"]`);
        await click(`[data-label="${t('team-role-reviewer')}"]`);
      };
      await show('1');
      await choose();
      await click('[role=dialog] [data-variant=secondary]');
      expect(document.querySelector('[role=dialog]')).toBeNull();
      await choose();
      await show('2');
      expect(document.querySelector('[role=dialog]')).toBeNull();
      await choose();
      expect(sends).toBe(0);
      expect(document.querySelector('[role=dialog]')?.textContent).toContain(agent.name);
      await click('[role=dialog] [data-variant=primary]');
      expect(sends).toBe(1);
    } finally { act(() => root.unmount()); host.remove(); }
  });

  it('binds assignments to the live run and refuses ambiguous boards', () => {
    const board = { projectId: 'p', writer: { id: 'm', name: 'local' } } as BoardModel;
    const source = { agents: [agent], send: async () => {}, online: new Set(['m']), speaks: () => true };
    const choice = leaderChoices(source, [board]).get(agent.id);
    const request = choice?.request('reviewer');
    expect(request?.body.teamRoleSet?.expectedRunId).toEqual(agent.runId);
    expect(request?.body.teamRoleSet?.role).toBe(agora.v1.TeamRole.TEAM_ROLE_REVIEWER);
    expect(leaderChoices(source, [board, { ...board, writer: undefined, shared: true }]).get(agent.id)).toBeUndefined();
  });
});
