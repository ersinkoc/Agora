// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { sessionsOf } from '../net/sessions';
import type { BoardModel } from '../net/view';
import { CardFace } from './CardFace';
import { fields, layoutOf, placeField, presets, readCards, type Layout } from './cardLayouts';
import { heldTitle } from './CardSession';
import { LeaderMenu, leaderChoices } from './LeaderMenu';

import { CloseAgentMenu } from './CloseAgent';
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

  it('only uses a unique running conversation held by this agent', () => {
    const rows = sessionsOf(['agent-1', 'agent-2', 'agent-1'].map((openAgentId, i) => ({
      sessionId: String(i), title: 'Title ' + i, openState: 2, openAgentId,
    })));
    expect(heldTitle(rows, 'agent-1')).toBeUndefined();
    expect(heldTitle(rows, 'agent-2')).toBe('Title 1');
    expect(heldTitle(rows, 'agent-3')).toBeUndefined();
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
      await act(async () => root.render(<TeamContext.Provider value={source}>
        <LeaderMenu boards={[board]}><CloseAgentMenu agent={agent} where="row" /></LeaderMenu>
      </TeamContext.Provider>));
      await click('button[aria-haspopup="menu"]');
      await click(`[data-label="${t('team-give-role')}"]`);
      await click(`[data-label="${t('team-role-reviewer')}"]`);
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
    expect(request?.body.teamRoleSet?.role).not.toEqual(choice?.request().body.teamRoleSet?.role);
    expect(leaderChoices(source, [board, { ...board, writer: undefined, shared: true }]).get(agent.id)).toBeUndefined();
  });
});
