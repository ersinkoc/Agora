// @vitest-environment jsdom
// t-5516 step 5 (docs/reviews/2026-12-09-settings-audit.md §F, §G): rare rows wait under More, a fold never hides a change or a row Find
// a setting reveals, and Agents keeps the agents a machine cannot find folded behind their count, with a field that finds one by name.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { AgentsSettings } from '../components/AgentsSettings';
import { TerminalSection } from '../shell/places/settings/SelfSections';
import { setLanguage, t } from '../i18n';
import { DEFAULT_PREFS, setTerminalPrefs } from '../terminal/prefs';
import { revealSetting } from './FindSettings';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  localStorage.clear();
  setLanguage('en');
  setTerminalPrefs(DEFAULT_PREFS);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setTerminalPrefs(DEFAULT_PREFS);
});

const fold = () => host.querySelector<HTMLDetailsElement>('details[data-settings-more]');
const row = (id: string) => host.querySelector(`[data-setting-row="${id}"]`);

describe('More in a section', () => {
  it('folds Terminal’s rare rows and keeps its common ones open', () => {
    act(() => root.render(<TerminalSection />));
    const more = fold();
    expect(more?.open).toBe(false);
    expect(more?.querySelector('summary')?.textContent).toBe(t('settings-more'));
    expect(more?.contains(row('terminal-history'))).toBe(true);
    expect(more?.contains(row('readable-colors'))).toBe(true);
    expect(more?.contains(row('line-spacing'))).toBe(false);
    expect(more?.contains(row('copy-on-select'))).toBe(false);
  });

  it('opens by itself while a row inside differs from its default', () => {
    act(() => root.render(<TerminalSection />));
    expect(fold()?.open).toBe(false);
    act(() => setTerminalPrefs({ scrollback: 20000 }));
    expect(fold()?.open).toBe(true);
    // Its dot stays in sight: the changed row is not hidden behind a closed fold.
    expect(row('terminal-history')?.querySelector('.settings-changed-dot')).not.toBeNull();
  });

  it('opens when Find a setting reveals a row inside it', () => {
    act(() => root.render(<TerminalSection />));
    expect(fold()?.open).toBe(false);
    act(() => { expect(revealSetting(host, 'readable-colors')).toBe(true); });
    expect(fold()?.open).toBe(true);
    expect(row('readable-colors')?.closest('.kit-setting')?.hasAttribute('data-setting-revealed')).toBe(true);
  });
});

describe('Agents, folded', () => {
  const machines = [{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 1 }];
  const kinds = [
    { kind: 'claude', name: 'Claude Code', installed: true, level: 1 },
    { kind: 'codex', name: 'Codex', installed: true, level: 1 },
    { kind: 'registry-kilo', name: 'Kilo', installed: true, level: 2 },
    { kind: 'aider', name: 'Aider', installed: false, level: 1 },
    { kind: 'goose', name: 'Goose', installed: false, level: 1 },
  ];
  async function draw() {
    await act(async () => root.render(<AgentsSettings machines={machines} loadKinds={async () => kinds} />));
  }
  const names = () => [...host.querySelectorAll('.set-kind__title')].map((n) => n.textContent);
  const add = () => host.querySelector<HTMLElement>('.set-kinds-add:has(#add-laptop)');
  const untried = () => host.querySelector<HTMLElement>('.set-kinds-add:has(#untried-laptop)');
  function find(text: string) {
    const input = host.querySelector<HTMLInputElement>(`input[aria-label="${t('agents-find')}"]`);
    expect(input).not.toBeNull();
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, text);
      input?.dispatchEvent(new Event('input', { bubbles: true }));
    });
  }

  it('shows the agents a machine has, and folds the untried ones and the ones it cannot find behind their counts', async () => {
    await draw();
    expect(untried()?.tagName).toBe('DETAILS');
    expect((untried() as HTMLDetailsElement).open).toBe(false);
    expect(untried()?.querySelector('.set-kinds-add__count')?.textContent).toBe('1');
    expect(untried()?.textContent).toContain('Kilo');
    expect(host.querySelector('#here-laptop')?.parentElement?.textContent).not.toContain('Kilo');
    const group = add();
    expect(group?.tagName).toBe('DETAILS');
    expect((group as HTMLDetailsElement).open).toBe(false);
    expect(group?.querySelector('.set-kinds-add__count')?.textContent).toBe('2');
    expect(host.querySelector('#here-laptop')?.textContent).toContain(t('agents-group-here'));
  });

  it('finds an agent by name in both groups, the folded one shown open with its matches', async () => {
    await draw();
    find('goo');
    expect(names()).toEqual(['Goose']);
    const group = add();
    expect(group?.tagName).toBe('SECTION');
    expect(group?.querySelector('.set-kinds-add__count')?.textContent).toBe('1');
    find('co');
    expect(names()).toEqual(['Claude Code', 'Codex']);
    expect(add()).toBeNull();
    expect(untried()).toBeNull();
    find('kil');
    expect(names()).toEqual(['Kilo']);
    expect(untried()?.tagName).toBe('SECTION');
    find('nothing like it');
    expect(names()).toEqual([]);
    expect(host.textContent).toContain(t('agents-find-none'));
    find('');
    expect(names()).toHaveLength(5);
    expect(add()?.tagName).toBe('DETAILS');
  });
});
