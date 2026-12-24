// @vitest-environment jsdom
// The window's font arrives after a part measured itself in the fallback: the part's own box keeps its size, so no resize says so. Each of
// these kept what it chose in the fallback (found by a sweep of the window with its fonts 0.9 s late, in Chrome and WebKit).
import { readFileSync } from 'node:fs';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LinkChip } from '../components/LinkChip';
import { PromptBox } from '../components/PromptBox';
import { TeamChat } from '../components/TeamChat';
import { fixedFlowSource } from '../flows/flowDemo';
import { SetupFlowDialog } from '../flows/SetupFlow';
import { setLanguage } from '../i18n';
import { ChipStrip } from '../layout/ChipStrip';
import { MenuList } from '../layout/Menu';
import type { AgentTileModel } from '../model';
import type { MessageModel } from '../net/view';
import { useTopFit } from '../shell/topFit';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
/** The font in use: what every measurement below depends on. */
let late = true;
const faces = new EventTarget() as EventTarget & { ready?: Promise<void> };

const measured = (proto: object, name: string, get: (el: HTMLElement) => number | undefined) => {
  const own = Object.getOwnPropertyDescriptor(proto, name);
  vi.spyOn(proto as Record<string, number>, name, 'get').mockImplementation(function (this: unknown) { return get(this as HTMLElement) ?? (own?.get?.call(this) as number); });
};
const draw = (node: ReactNode) => act(() => root.render(node));
/** The font arrives; the frame `onFontsLoaded` waits for goes by. */
const arrive = async () => {
  late = false;
  await act(async () => { faces.dispatchEvent(new Event('loadingdone')); await new Promise((r) => setTimeout(r, 40)); });
};

beforeEach(() => {
  setLanguage('en');
  late = true;
  faces.ready = new Promise(() => {});
  // No box changes its size here, which is the point: the observer never says a word.
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  Object.defineProperty(document, 'fonts', { configurable: true, value: faces });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  delete (document as { fonts?: unknown }).fonts;
});

const agent: AgentTileModel = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };

describe('a font that arrives late', () => {
  it('shows More steps below when another line wraps inside a fixed flow dialog', async () => {
    // At 900 × 1430 the last 1 px became 20 px after Inter loaded, without a resize.
    measured(Element.prototype, 'clientHeight', (el) => el.hasAttribute('data-flow-setup') ? 1396 : 0);
    measured(Element.prototype, 'scrollHeight', (el) => el.hasAttribute('data-flow-setup') ? (late ? 1397 : 1416) : 0);
    const source = fixedFlowSource('p', 1000);
    draw(<SetupFlowDialog source={source} flowKey="p" current={source.flow('p')} onClose={() => {}} />);
    expect(document.querySelector('[data-flow-scroll-cue]')).toBeNull();
    await arrive();
    expect(document.querySelector('[data-flow-scroll-cue]')).not.toBeNull();
  });

  it('gives a chip of an agent\'s header its place back', async () => {
    measured(HTMLElement.prototype, 'offsetWidth', (el) => (el.dataset.chipSlot ? (late ? 60 : 40) : 0));
    measured(Element.prototype, 'clientWidth', (el) => (el.dataset?.chipStrip !== undefined ? 90 : 0));
    draw(<ChipStrip cutFirst={['b']} slots={[{ key: 'a', node: <span>A</span> }, { key: 'b', node: <span>B</span> }]} />);
    expect(host.querySelectorAll('[data-chip-cut]')).toHaveLength(1);
    await arrive();
    expect(host.querySelectorAll('[data-chip-cut]')).toHaveLength(0);
  });

  it('takes "Show all" from a Team chat message that is whole now', async () => {
    measured(Element.prototype, 'scrollHeight', () => (late ? 54 : 36));
    measured(Element.prototype, 'clientHeight', () => 36);
    const message = { from: 'codex', to: 'claude', body: 'The sign-in test passes.', atMs: 900, crossMachine: false } satisfies MessageModel;
    draw(<TeamChat messages={[message]} now={1000} />);
    expect(host.textContent).toContain('Show all');
    await arrive();
    expect(host.textContent).not.toContain('Show all');
  });

  it('opens the top bar\'s link word again', async () => {
    measured(Element.prototype, 'clientWidth', (el) => (el.dataset?.end !== undefined ? 140 : 0));
    measured(Element.prototype, 'scrollWidth', (el) => (el.classList.contains('shell-top__label') ? 40 : el.dataset?.linkState ? (late ? 120 : 40) : 0));
    const Bar = () => { const [ref, fold] = useTopFit(true); return <div ref={ref} data-end="" data-fold={fold}><LinkChip state="offline" /></div>; };
    draw(<Bar />);
    expect(host.querySelector<HTMLElement>('[data-end]')?.dataset.fold).toBe('2');
    await arrive();
    expect(host.querySelector<HTMLElement>('[data-end]')?.dataset.fold).toBe('0');
  });

  it('shows the chat box\'s hint again where it fits now', async () => {
    measured(Element.prototype, 'clientWidth', () => 400);
    measured(HTMLElement.prototype, 'offsetHeight', () => 20);
    measured(HTMLElement.prototype, 'offsetTop', (el) => (el.dataset.promptHint !== undefined && late ? 24 : 0));
    draw(<PromptBox agent={agent} send={async () => true} />);
    const hint = () => host.querySelector<HTMLElement>('[data-prompt-hint]')?.className;
    expect(hint()).toBe('sr-only');
    await arrive();
    expect(hint()).not.toBe('sr-only');
  });

  it('fits the chat box to the lines its text takes now', async () => {
    measured(Element.prototype, 'clientHeight', () => 24);
    measured(Element.prototype, 'scrollHeight', () => (late ? 24 : 48));
    draw(<PromptBox agent={agent} send={async () => true} />);
    const box = () => host.querySelector('textarea')?.style.height;
    expect(box()).toBe('');
    await arrive();
    expect(box()).toBe('48px');
  });

  it('moves an open menu with its button', async () => {
    const anchor = () => new DOMRect(late ? 300 : 200, 10, 40, 20);
    draw(<MenuList label="More" root={[{ label: 'One', run: () => {} }]} anchor={anchor} align="start" onClose={() => {}} />);
    const left = () => document.querySelector<HTMLElement>('[role=menu]')?.style.left;
    const before = left();
    await arrive();
    expect(left()).not.toBe(before);
  });
});

// With reduced motion every style change was a 0.01 ms transition: a part that measured itself right after the font came read the size of
// before (an Agents-list head's counts, the chat box's hint).
it('reduced motion runs no transition at all', () => {
  const css = readFileSync(`${process.cwd()}/src/design/app.css`, 'utf8');
  const rule = css.match(/@media \(prefers-reduced-motion: reduce\) \{\s*(?:\/\*[\s\S]*?\*\/\s*)?\*, ::before, ::after \{([^}]*)\}/)?.[1];
  expect(rule).toContain('transition-duration: 0s !important');
});
