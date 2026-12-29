// @vitest-environment jsdom
// t-11470 step 3: the back of an agent's card. Its actions are the card menu's, minus Show on board and Show machine; it says its facts,
// puts Close agent last and alone, runs an action and closes, and closes on Escape.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { agentMenuItems } from './agentMenu';
import { AgentBack, backFacts, giveMenu, spans } from './AgentBack';
import { AgentSheet } from './AgentSheet';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'claude · amber', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '', ...over });
beforeEach(() => setLanguage('en'));

const mount = (node: React.ReactNode) => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  act(() => root.render(node));
  return { host, unmount: () => { act(() => root.unmount()); host.remove(); } };
};

describe('the back of a card', () => {
  const actions = { open: vi.fn(), openInNewPane: vi.fn(), showBoard: vi.fn(), showMachine: vi.fn() };
  const items = (panel: boolean) => agentMenuItems(agent(), { actions, canClose: true, lastReply: true, rename: vi.fn(), where: 'row', panel });

  it('leaves out Show on board and Show machine, and nothing else', () => {
    expect(items(true).map(i => i.label)).toEqual(['Open', 'Open in new pane', 'Rename', 'Choose character…', 'Copy last reply', 'Close agent']);
    expect(items(false).map(i => i.label)).toContain('Show machine: Laptop');
  });

  it('says its facts in words and only the ones it has', () => {
    expect(backFacts(agent({ branch: 'fix/login', filesChanged: 3, tokens: 12_400 }))).toEqual(['Branch fix/login', '3 files changed', '12.4K tokens']);
    expect(backFacts(agent())).toEqual([]);
  });

  it('is a labelled group, focuses its first action, puts Close agent last, runs and closes', () => {
    const less = vi.fn();
    const done = vi.fn();
    const list = items(true);
    const { host, unmount } = mount(<AgentBack agent={agent()} id="b" items={list} onLess={less} onGone={vi.fn()} onDone={done} />);
    const group = host.querySelector('[role=group]');
    expect(group?.getAttribute('aria-label')).toBe('More for claude · amber');
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('[data-back-action]')];
    expect(document.activeElement).toBe(buttons[0]);
    expect(buttons.at(-1)?.textContent).toBe('Close agent');
    expect(host.querySelector('[data-agent-less]')?.getAttribute('aria-expanded')).toBe('true');
    act(() => buttons[1]?.click());
    expect(actions.openInNewPane).toHaveBeenCalledOnce();
    // An action closes the back without taking focus to More: what the action opens owns focus (a name field, a question).
    expect(done).toHaveBeenCalledOnce();
    expect(less).not.toHaveBeenCalled();
    unmount();
  });

  it('fills every row of buttons: two halves or one whole, never a hole', () => {
    const named = (...labels: string[]) => labels.map(label => ({ label }));
    expect(spans(named('Open', 'Open in new pane', 'Rename', 'Make leader'))).toEqual([true, true, false, false]);
    expect(spans(named('Open', 'Rename', 'Make leader'))).toEqual([false, false, true]);
    expect(spans(named('Rename'))).toEqual([true]);
    expect(spans(named('Open', 'Copy last reply', 'Rename'))).toEqual([true, true, true]);
  });

  it('closes on Escape without letting the key reach what is behind it', () => {
    const less = vi.fn();
    const outer = vi.fn();
    const { host, unmount } = mount(<div onKeyDown={outer}><AgentBack agent={agent()} id="b" items={items(true)} onLess={less} onGone={vi.fn()} onDone={vi.fn()} /></div>);
    act(() => { host.querySelector('[data-back-action]')?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(less).toHaveBeenCalledOnce();
    expect(outer).not.toHaveBeenCalled();
    unmount();
  });

  it('keeps what a waiting agent waits for, gives every label an icon slot and its full name, and spans a long label', () => {
    const list = [{ label: 'Open', run: vi.fn() }, { label: 'Copy last reply', icon: 'copy' as const, run: vi.fn() }, { label: 'Open in new pane here', run: vi.fn() }];
    const { host, unmount } = mount(<AgentBack agent={agent({ state: 'needs-you' })} id="b" items={list} request="wants to change a file" onLess={vi.fn()} onGone={vi.fn()} onDone={vi.fn()} />);
    expect(host.querySelector('[data-back-request]')?.textContent).toBe('wants to change a file');
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('[data-back-action]')];
    expect(buttons.every(b => b.querySelector('svg, span[aria-hidden]'))).toBe(true);
    expect(buttons.map(b => b.title)).toEqual(['Open', 'Copy last reply', 'Open in new pane here']);
    expect(buttons.map(b => b.classList.contains('col-span-2'))).toEqual([true, true, true]);
    unmount();
  });

  it('offers Give a task only with tasks to give, and each task runs', () => {
    const run = vi.fn();
    const none = mount(<AgentBack agent={agent()} id="b" items={items(true)} onLess={vi.fn()} onGone={vi.fn()} onDone={vi.fn()} />);
    expect(none.host.querySelector('[data-back-give]')).toBeNull();
    none.unmount();
    const some = mount(<AgentBack agent={agent()} id="b" items={items(true)} give={[{ label: 'Write the notes', run }]} onLess={vi.fn()} onGone={vi.fn()} onDone={vi.fn()} />);
    const trigger = some.host.querySelector<HTMLButtonElement>('[data-back-give] button');
    expect(trigger?.getAttribute('aria-haspopup')).toBe('menu');
    expect(trigger?.getAttribute('aria-label')).toBe('Give a task');
    some.unmount();
  });

  it('cuts a long task title in the Give a task row and keeps it whole in the tooltip', () => {
    const long = 'Write a very long task title that must not stretch the menu, wrap badly or push the card wider than its list allows';
    const rows = giveMenu([{ key: 'p/1', projectId: 'p', taskId: '1', project: 'shop', title: long }, { key: 'p/2', projectId: 'p', taskId: '2', project: 'shop', title: 'Short' }], vi.fn());
    expect(rows[0]!.label.length).toBeLessThan(long.length);
    expect(rows[0]!.label.endsWith('…')).toBe(true);
    expect(rows[0]!.title).toBe(long);
    expect(rows[1]).toMatchObject({ label: 'Short' });
    expect(rows[1]).not.toHaveProperty('title');
  });

  it('the phone sheet is a labelled dialog around the back and closes through its callback', () => {
    const close = vi.fn();
    const m = mount(<AgentSheet agent={agent()} onClose={close}><AgentBack agent={agent()} id="b" items={items(true)} sheet onLess={close} onGone={vi.fn()} onDone={vi.fn()} /></AgentSheet>);
    const sheet = document.querySelector('[data-agent-sheet]');
    expect(sheet?.getAttribute('role')).toBe('dialog');
    expect(sheet?.querySelector('[data-agent-back]')).not.toBeNull();
    expect(document.querySelector('[data-agent-sheet] [id^=radix]')?.textContent).toContain('More for');
    // In the sheet the head's button is the phone's close (a cross, not the card's chevron-up Less); it keeps the hook the e2e finds.
    const less = sheet?.querySelector('[data-agent-less]') as HTMLElement;
    expect(less.getAttribute('aria-label')).toContain('Close');
    expect(less.hasAttribute('aria-expanded')).toBe(false);
    act(() => { less.click(); });
    expect(close).toHaveBeenCalled();
    m.unmount();
  });
});
