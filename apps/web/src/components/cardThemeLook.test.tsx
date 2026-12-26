// @vitest-environment jsdom
// t-11470 step 5, build step 2 (ADR-0113 amendment of 2026-12-20): "Follow the theme" in Agent card designs. A reserved design id, chosen
// only for all cards; its cards show Classic's facts as lines, in the shape the active theme's `card` block suggests, and a theme with no
// block draws Classic. A design set for a state, agent, project or machine still comes first.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { themeStore } from '../themes/store';
import type { CardLook } from '../themes/look';
import { CardThemes } from './CardDesigns';
import { cardEdge } from './CardFace';
import { THEME_DESIGN, cardViews, layoutOf, presets, readCards, saveCards, themeLayout, themeLines } from './cardLayouts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
setLanguage('en');
const agent: AgentTileModel = {
  id: 'm/agent-1', kind: 'codex', machineId: 'm', projectId: 'p', state: 'working', name: 'Nova',
  accent: 'var(--agent-sky)', machine: 'm', workspace: '/src', preview: '', skipsPermissions: false,
  firstRunId: '01'.repeat(16), runId: new Uint8Array(16).fill(1),
};
const look: CardLook = { frame: 'aura', fill: 'agent-colour', density: 'rich' };
const KEY = 'fleet.cardThemes.v1';
afterEach(() => { vi.restoreAllMocks(); });

describe('following the theme (t-11470 step 5)', () => {
  it('draws Classic\'s facts in the shape the theme suggests, list defaults for the words it leaves out', () => {
    const layout = themeLayout(look)!;
    expect(layout).toEqual({ frame: 'aura', fill: 'agent-colour', rail: 'off', logo: 'none', density: 'rich', lines: themeLines.map((l) => [...l]) });
    // The theme never says what a card shows: the lines are always Classic's facts, whatever the block holds.
    expect(themeLayout({ ...look, lines: [['task']] } as CardLook)!.lines).toEqual([['name', 'number', 'role'], ['model', 'effort', 'context']]);
    // Defaults stay absent, as the designs keep them.
    expect(themeLayout({ density: 'comfortable', spacing: 'normal', frame: 'ring' })).toEqual({ frame: 'ring', fill: 'base', rail: 'off', logo: 'none', lines: layout.lines });
  });

  it('draws Classic for a theme with no block, an empty one, or a word off its list', () => {
    expect(themeLayout(undefined)).toBeUndefined();
    expect(themeLayout({})).toBeUndefined();
    expect(themeLayout({ frame: 'glass' } as unknown as CardLook)).toBeUndefined();
    const prefs = readCards(JSON.stringify({ selected: THEME_DESIGN }));
    expect(layoutOf(prefs)).toBeUndefined();
    expect(layoutOf(prefs, undefined, look)).toEqual(themeLayout(look));
  });

  it('is a choice for all cards only: kept as the selection, dropped from states, targets and pins', () => {
    const prefs = readCards(JSON.stringify({ selected: THEME_DESIGN, pinned: [THEME_DESIGN, 'git'], byState: { idle: THEME_DESIGN, working: 'git' },
      targets: { 'machine/m': THEME_DESIGN, 'project/p': 'board' } }));
    expect(prefs.selected).toBe(THEME_DESIGN);
    expect(prefs.pinned).toEqual(['git']);
    expect(prefs.byState).toEqual({ working: 'git' });
    expect(prefs.targets).toEqual({ 'project/p': 'board' });
  });

  it('comes after a design set for a state, then one for an agent, project or machine', () => {
    const prefs = readCards(JSON.stringify({ selected: THEME_DESIGN, byState: { 'needs-you': 'watch' }, targets: { 'machine/m': 'git' } }));
    const { viewOf } = cardViews(prefs, look);
    // The state's design wins over the machine's, which wins over the theme's (the order the editor's hints name).
    expect(viewOf({ ...agent, state: 'needs-you' }).layout).toBe(presets.watch);
    expect(viewOf(agent).layout).toBe(presets.git);
    expect(viewOf({ ...agent, id: 'n/agent-1', machineId: 'n' }).layout).toEqual(themeLayout(look));
    // One object for every card and state that follows the theme, so rows keep their memo.
    const followed = viewOf({ ...agent, id: 'n/agent-1', machineId: 'n' }).layout;
    expect(viewOf({ ...agent, id: 'n/agent-2', machineId: 'n', state: 'idle' }).layout).toBe(followed);
    expect(cardViews(prefs, look).layouts).toContain(followed);
    // Without the theme's block the same card is Classic's row.
    expect(cardViews(prefs).viewOf({ ...agent, id: 'n/agent-1', machineId: 'n' }).layout).toBeUndefined();
  });

  it('changes nothing for a person who has not chosen it, whatever the theme suggests', () => {
    for (const selected of ['classic', 'cockpit']) {
      const prefs = readCards(JSON.stringify({ selected, byState: { idle: 'minimal' }, targets: { 'machine/m': 'git' } }));
      const plain = cardViews(prefs);
      const themed = cardViews(prefs, look);
      for (const a of [agent, { ...agent, state: 'idle' as const }, { ...agent, id: 'n/x', machineId: 'n' }]) {
        expect(themed.viewOf(a).layout).toBe(plain.viewOf(a).layout);
      }
      expect(layoutOf(prefs, undefined, look)).toBe(layoutOf(prefs));
    }
  });

  it('keeps the colour rule: an amber or rose agent\'s colour never reaches a theme\'s agent-colour fill or frame', () => {
    expect(themeLayout(look)!.fill).toBe('agent-colour');
    for (const accent of ['var(--agent-amber)', 'var(--agent-rose)']) expect(cardEdge(accent)).toEqual({ '--agent-edge': 'var(--border)' });
    expect(cardEdge('var(--agent-sky)')).toEqual({ '--agent-edge': 'var(--agent-sky)' });
  });

  it('is saved as the selection, and a pin of it is refused', async () => {
    const before = localStorage.getItem(KEY);
    localStorage.removeItem(KEY);
    const empty = readCards(null);
    try {
      expect(await saveCards(empty, { ...empty, selected: THEME_DESIGN }, new Set())).toBeUndefined();
      expect(readCards(localStorage.getItem(KEY)).selected).toBe(THEME_DESIGN);
      const now = readCards(localStorage.getItem(KEY));
      expect(await saveCards(now, { ...now, pinned: [THEME_DESIGN] }, new Set())).toBe('cards-conflict');
    } finally {
      if (before === null) localStorage.removeItem(KEY); else localStorage.setItem(KEY, before);
    }
  });
});

describe('the editor\'s "Follow the theme"', () => {
  async function open(card?: CardLook) {
    const theme = { ...themeStore.active(), card };
    vi.spyOn(themeStore, 'active').mockReturnValue(theme);
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    await act(async () => {
      root.render(<CardThemes fleet={[agent]} current={agent.id} closeDesign={() => {}} factsOf={(a) => ({ agent: a, now: 1 })} />);
    });
    // The editor is loaded when it is opened.
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-card-themes]')!.click(); await import('./CardThemes'); });
    const choice = document.querySelector<HTMLButtonElement>('[data-design-theme]')!;
    await act(async () => { choice.click(); });
    return { choice, close: () => { act(() => root.unmount()); host.remove(); } };
  }

  it('is listed after Classic with no pin, and shows the theme\'s card look', async () => {
    const { choice, close } = await open(look);
    try {
      const names = [...document.querySelectorAll('.card-choice-name > .truncate')].map((n) => n.textContent);
      expect(names.slice(0, 2)).toEqual([t('cards-classic'), t('cards-theme')]);
      expect(choice.closest('.card-choice')!.querySelector('[data-design-pin]')).toBeNull();
      expect(choice.getAttribute('aria-pressed')).toBe('true');
      expect(choice.hasAttribute('data-preset')).toBe(false);
      const panel = document.querySelector<HTMLElement>('[data-theme-design]')!;
      expect(panel.textContent).toContain(t('cards-theme-hint'));
      expect(panel.querySelector('.ide-card, [data-frame]')).not.toBeNull();
      expect(panel.textContent).not.toContain(t('cards-theme-none'));
    } finally { close(); }
  });

  it('says the theme suggests none, and cards stay Classic', async () => {
    const { close } = await open(undefined);
    try {
      const panel = document.querySelector<HTMLElement>('[data-theme-design]')!;
      expect(panel.textContent).toContain(t('cards-theme-none'));
      expect(panel.querySelector('[data-frame]')).toBeNull();
      // Compare opens on a design with a card, not on this one.
      await act(async () => { document.querySelector<HTMLButtonElement>('[data-card-compare]')!.click(); });
      expect(document.querySelector('[data-compare-side="0"]')).not.toBeNull();
    } finally { close(); }
  });
});
