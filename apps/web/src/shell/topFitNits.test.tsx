// @vitest-environment jsdom
// agent-113's review notes on the 0.3.60 top-bar fix (topFit.ts), after the tag:
// N2: More's line under Retry sat right after it, also when Preview came first among the rest. Since t-5390 More has no Retry row (the
//     offline banners offer it), so More starts with Preview and draws no line above it.
// N3: the end group is not measured on a render that changed nothing in it (no layout read per window render).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · a', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true };

// jsdom lays nothing out: the end group gets a room and its items widths, so topFit.ts folds. The wide part 400, every other item 40, no
// gap: level 0 needs 520 offline, level 1 160 (with Retry), level 2 120, and level 1 without Retry 120 (+24 to open again = 144).
let room = 0;
const saved = { client: Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth'), scroll: Object.getOwnPropertyDescriptor(Element.prototype, 'scrollWidth') };
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get(this: HTMLElement) { return this.classList.contains('shell-top__end') ? room : 0; } });
  Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get(this: Element) {
    return this.parentElement?.classList.contains('shell-top__end') ? (this.classList.contains('shell-top__wide') ? 400 : 40) : 0;
  } });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
  if (saved.client) Object.defineProperty(HTMLElement.prototype, 'clientWidth', saved.client);
  if (saved.scroll) Object.defineProperty(Element.prototype, 'scrollWidth', saved.scroll);
});


const previews = { state: { previews: [], status: {} }, actions: {} } as unknown as Parameters<typeof Console>[0]['previews'];
const draw = (link: 'live' | 'offline' | 'connecting', withPreviews = false) => act(() => root.render(<Console agents={[agent]} machines={[]} approvals={[]} messages={[]}
  terminalFor={() => demoSource('x')} onOpen={() => {}} link={link} onRetry={() => {}} shell {...(withPreviews ? { previews } : {})} />));
const fold = () => host.querySelector<HTMLElement>('header.shell-top')?.dataset.fold ?? '0';
const more = () => host.querySelector<HTMLButtonElement>('.shell-top__more button') as HTMLButtonElement;

describe('More after the 0.3.60 top-bar fix (agent-113 N2, N3)', () => {
  it('starts with Preview and no line while the link is down, since Retry is not one of its rows (N2, t-5390)', () => {
    room = 150;
    draw('offline', true);
    draw('offline', true);
    expect(fold()).toBe('1');
    act(() => { more().click(); });
    const blocks = [...document.querySelectorAll<HTMLElement>('[role=menu] > div')];
    const label = (b: HTMLElement) => b.textContent?.trim() ?? '';
    expect(blocks.map(label)).not.toContain(t('link-retry'));
    expect(label(blocks[0] as HTMLElement)).toContain(t('preview-panel'));
    expect(blocks.every((b) => !b.className.includes('border-t'))).toBe(true);
  });

  it('reads no layout on a render that changed nothing in the end group (N3)', () => {
    room = 600;
    draw('live');
    draw('live');
    const spy = vi.spyOn(window, 'getComputedStyle');
    // Only the top bar's end group counts (other parts of the window, such as the pane strip, measure on their own).
    const reads = () => spy.mock.calls.filter(([e]) => (e as Element).closest?.('.shell-top__end')).length;
    draw('live');
    draw('live');
    expect(reads()).toBe(0);
    // A change in the group is measured again.
    draw('offline');
    expect(reads()).toBeGreaterThan(0);
    spy.mockRestore();
  });
});
