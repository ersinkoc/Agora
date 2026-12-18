// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { sessionsOf } from '../net/sessions';
import type { BoardModel } from '../net/view';
import { CardThemes } from './CardThemes';
import { CardFace } from './CardFace';
import { cardFileBytes, cardViews, designFile, fields, layoutOf, parseDesignFile, placeField, presets, readCards, saveCards, type Layout } from './cardLayouts';
import { CardSessionSource, heldTitle, useCardSessions } from './CardSession';
import { LeaderMenu, leaderChoices } from './LeaderMenu';

import { CloseAgentMenu } from './CloseAgent';
import { agora } from '../gen/agora.js';
import { teamKey } from '../net/team';
import { TeamContext } from './ProjectTeam';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
setLanguage('en');
const agent: AgentTileModel = {
  id: 'm/agent-1', kind: 'codex', machineId: 'm', projectId: 'p', state: 'needs-you', name: 'Nova',
  accent: 'var(--agent-sky)', machine: 'm', workspace: '/src', preview: '', skipsPermissions: true,
  firstRunId: '01'.repeat(16), runId: new Uint8Array(16).fill(1),
};

describe('agent card designs', () => {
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
      root.render(<CardThemes fleet={fleet} current={other.id} designFor={agent.id} closeDesign={() => {}}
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
