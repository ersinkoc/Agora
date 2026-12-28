// @vitest-environment jsdom
// t-11614, slice 1 (docs/ux/agent-chat.md): the composer starts at one row, says "Sent." for a while only, takes no request from an
// ended agent (a draft stays readable), and a narrow composer draws the agent's settings as one chip whose menu holds the same menus.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel, ConfigCategory, ConfigOptionModel, SessionModel } from '../model';
import { PromptBox, SENT_NOTE_MS } from './PromptBox';
import { SessionBar } from './SessionBar';
import { clearedBanner, clearOf } from './composerClear';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
const box = () => host.querySelector('textarea') as HTMLTextAreaElement | null;
const type = (v: string) => act(() => {
  const el = box() as HTMLTextAreaElement;
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(el, v);
  el.dispatchEvent(new Event('input', { bubbles: true }));
});

describe('the composer', () => {
  it('starts at one row and grows with the text up to eight, and to twelve in the large box', () => {
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    expect(box()?.rows).toBe(1);
    type('a\nb\nc');
    expect(box()?.rows).toBe(3);
    type(Array.from({ length: 20 }, (_, i) => `line ${i}`).join('\n'));
    expect(box()?.rows).toBe(12);
  });

  it('says "Sent." for a while, then nothing; a second send says it for its whole time again', async () => {
    vi.useFakeTimers();
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    const sent = () => [...host.querySelectorAll('[role=status]')].some((e) => e.textContent === 'Sent.');
    type('one');
    await act(async () => { (host.querySelector('[data-send]') as HTMLElement).click(); });
    expect(sent()).toBe(true);
    act(() => { vi.advanceTimersByTime(SENT_NOTE_MS - 1000); });
    type('two');
    await act(async () => { (host.querySelector('[data-send]') as HTMLElement).click(); });
    act(() => { vi.advanceTimersByTime(SENT_NOTE_MS - 500); });
    expect(sent()).toBe(true);
    act(() => { vi.advanceTimersByTime(600); });
    expect(sent()).toBe(false);
  });

  it('grows with the lines its text wraps to, not only the ones typed', () => {
    // A one-line text in a narrow pane wraps; the box shows it whole (e2e-plugin-prepare reads that too).
    const scroll = vi.spyOn(HTMLTextAreaElement.prototype, 'scrollHeight', 'get').mockReturnValue(72);
    const client = vi.spyOn(HTMLTextAreaElement.prototype, 'clientHeight', 'get').mockReturnValue(24);
    try {
      act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
      type('Delete the build folder and everything under it');
      expect(box()?.rows).toBe(1);
      expect(box()?.style.height).toBe('72px');
    } finally { scroll.mockRestore(); client.mockRestore(); }
  });

  it('keeps the box at its rows when the text fits them', () => {
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    type('short');
    expect(box()?.style.height).toBe('');
  });

  it('is the large box by itself for a text over eight rows, until it is empty or the person chooses', () => {
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    const counted = () => /characters/.test(host.querySelector('form')?.textContent ?? '');
    const choose = (word: string) => {
      act(() => (host.querySelector('[data-composer-more] button') as HTMLElement).click());
      act(() => ([...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((r) => r.textContent === word))?.click());
    };
    type(Array(8).fill('a').join('\n'));
    expect([box()?.rows, counted()]).toEqual([8, false]);
    type(Array(10).fill('a').join('\n'));
    expect([box()?.rows, counted()]).toEqual([10, true]);
    choose('Small editor');
    expect([box()?.rows, counted()]).toEqual([8, false]);
    choose('Large editor');
    expect(box()?.rows).toBe(12);
  });

  it('is the large box for one long line that wraps past eight rows, and small again once empty', () => {
    const style = vi.spyOn(window, 'getComputedStyle').mockReturnValue({ lineHeight: '20px' } as CSSStyleDeclaration);
    let tall = 180;
    const scroll = vi.spyOn(HTMLTextAreaElement.prototype, 'scrollHeight', 'get').mockImplementation(() => tall);
    try {
      act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
      tall = 170; type('eight rows');
      expect(box()?.className).toContain('24dvh');
      tall = 190; type('nine rows');
      expect(box()?.className).toContain('36dvh');
      tall = 20; type('');
      expect(box()?.className).toContain('24dvh');
    } finally { style.mockRestore(); scroll.mockRestore(); }
  });

  it('opens the agent\'s commands from the "+" menu, in front of what is typed', () => {
    const session = { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0, commands: [{ name: 'review', description: '', inputHint: '' }] };
    act(() => root.render(<PromptBox agent={agent({ session } as never)} send={async () => true} />));
    type('the cart');
    act(() => (host.querySelector('[data-composer-more] button') as HTMLElement).click());
    act(() => ([...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((r) => r.textContent?.startsWith('Commands')))?.click());
    expect(box()?.value).toBe('/ the cart');
    expect(host.querySelectorAll('[data-slash-option]')).toHaveLength(1);
  });

  it('keeps a failure until the next send', async () => {
    vi.useFakeTimers();
    act(() => root.render(<PromptBox agent={agent()} send={async () => false} />));
    type('one');
    await act(async () => { (host.querySelector('[data-send]') as HTMLElement).click(); });
    const failed = () => host.querySelector('[role=status].text-danger');
    expect(failed()).not.toBeNull();
    act(() => { vi.advanceTimersByTime(SENT_NOTE_MS * 3); });
    expect(failed()).not.toBeNull();
  });

  it('has no box and no Send for an ended agent, only the line that says so', () => {
    act(() => root.render(<PromptBox agent={agent({ closed: true })} send={async () => true} />));
    expect(box()).toBeNull();
    expect(host.querySelector('[data-send]')).toBeNull();
    expect(host.querySelector('[data-closed-line]')?.textContent).toBe('This agent has ended, so it cannot take a request.');
  });

  it('keeps a draft readable once its agent ends, and sends nothing', async () => {
    const send = vi.fn(async () => true);
    act(() => root.render(<PromptBox agent={agent()} send={send} />));
    type('half a thought');
    act(() => root.render(<PromptBox agent={agent({ closed: true })} send={send} />));
    expect(box()?.value).toBe('half a thought');
    expect(box()?.readOnly).toBe(true);
    expect(host.querySelector('[data-send]')).toBeNull();
    await act(async () => { box()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
    expect(send).not.toHaveBeenCalled();
  });

  it('keeps the hint as the box\'s description', () => {
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    const hint = host.querySelector('[data-prompt-hint]') as HTMLElement;
    expect(hint.textContent).toBe('Enter sends, Shift+Enter starts a new line.');
    expect(box()?.getAttribute('aria-describedby')).toBe(hint.id);
    expect(hint.className).toBe('sr-only');
    expect(host.querySelector('[data-send]')?.getAttribute('title')).toBe('Send. Enter sends, Shift+Enter starts a new line.');
  });
});

const opt = (id: string, name: string, skips = false) => ({ id, name, description: '', skipsPermissions: skips });
const select = (id: string, category: ConfigCategory, current: string, choices: ReturnType<typeof opt>[]): ConfigOptionModel => ({ id, name: id, description: '', category, type: 'select', current, skipsPermissions: false, choices });
const session: SessionModel = {
  modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0,
  config: [
    select('model', 'model', 'large', [opt('large', 'Opus 5.5'), opt('small', 'Haiku 5')]),
    select('mode', 'mode', 'plan', [opt('plan', 'Plan'), opt('yolo', 'Bypass', true)]),
    select('effort', 'thought_level', 'high', [opt('low', 'Low'), opt('high', 'High')]),
    { id: 'compact', name: 'Auto compact', description: '', category: 'custom', type: 'boolean', current: 'true', skipsPermissions: false, choices: [] },
  ],
};

describe('the settings of a narrow composer', () => {
  it('are one chip that names the values in use, and its menu holds the same menus as the row', () => {
    const setConfig = vi.fn(async () => true);
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" session={session} setConfig={setConfig} compact />));
    const chips = [...host.querySelectorAll<HTMLButtonElement>('button[aria-haspopup=menu]')];
    expect(chips).toHaveLength(1);
    // In the row's own order.
    expect(chips[0]?.getAttribute('aria-label')).toBe('Session settings: Plan · Opus 5.5 · High');
    expect(chips[0]?.textContent).toBe('Plan · Opus 5.5 · High');
    act(() => chips[0]?.click());
    const rows = [...document.querySelectorAll('[role=menuitem]')].map((e) => e.textContent);
    expect(rows.join('|')).toMatch(/Mode: Plan.*Model: Opus 5\.5.*Effort: High.*Auto compact: On/);
    // A row opens its own choices, and choosing one is sent as from the row.
    act(() => ([...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((e) => e.textContent?.startsWith('Effort')))?.click());
    act(() => ([...document.querySelectorAll<HTMLElement>('[role=menuitemradio]')].find((e) => e.textContent?.includes('Low')))?.click());
    expect(setConfig).toHaveBeenCalledWith('n/a', 'effort', 'low');
  });

  it('keep the acts-without-asking sign beside the chip, never inside its menu', () => {
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" session={session} setConfig={async () => true} launchedFree compact />));
    const group = host.querySelector('[data-session-compact]') as HTMLElement;
    expect(group.querySelectorAll("button[aria-haspopup=menu]")).toHaveLength(1);
    const sign = group.querySelector('[data-no-ask]');
    expect(sign).not.toBeNull();
    expect(sign?.closest('button[aria-haspopup=menu]')).toBeNull();
  });

  it('put the model and its effort in one menu when the composer is wide, each under its name', () => {
    const setConfig = vi.fn(async () => true);
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" session={session} setConfig={setConfig} />));
    const chip = host.querySelector<HTMLButtonElement>('button[aria-label="Model and effort: Opus 5.5, High"]');
    expect(chip?.textContent).toBe('Opus 5.5, High');
    act(() => chip?.click());
    expect([...document.querySelectorAll('[data-menu-heading]')].map((h) => h.textContent)).toEqual(['Model', 'Effort']);
    act(() => ([...document.querySelectorAll<HTMLElement>('[role=menuitemradio]')].find((e) => e.textContent === 'Low'))?.click());
    expect(setConfig).toHaveBeenCalledWith('n/a', 'effort', 'low');
  });

  it('say whose a default is, in the chip of two as in a chip of one', () => {
    const config = (session.config ?? []).map((o) => (o.category === 'thought_level' ? { ...o, current: 'default', choices: [{ ...o.choices[0]!, id: 'default', name: 'Default' }, ...o.choices] } : o));
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" session={{ ...session, config }} setConfig={async () => true} />));
    expect(host.querySelector('button[aria-label^="Model and effort:"]')?.textContent).toBe('Opus 5.5, Effort Default');
  });

  it('keep a second setting whose id is the older picker\'s name', () => {
    const model = session.config!.find((o) => o.category === 'model')!;
    const older = [{ id: 'build', name: 'Build', description: '', skipsPermissions: false }, { id: 'plan', name: 'Plan', description: '', skipsPermissions: false }];
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" setConfig={async () => true} choose={async () => true}
      session={{ ...session, modes: older, currentMode: 'build', config: [...session.config!.filter((o) => o.category !== 'mode'), { ...model, id: 'mode', name: 'Helper model' }] }} />));
    const names = [...host.querySelectorAll('button[aria-haspopup=menu]')].map((b) => b.getAttribute('aria-label') ?? '');
    expect(names.filter((n) => /Build$/.test(n))).toHaveLength(1);
    expect(names.filter((n) => /Opus 5\.5$/.test(n))).toHaveLength(1);
  });

  it('are the usual row of chips when the composer is wide', () => {
    act(() => root.render(<SessionBar part="controls" agentKey="n/a" session={session} setConfig={async () => true} />));
    expect(host.querySelectorAll('button[aria-haspopup=menu]').length).toBeGreaterThan(1);
    expect(host.querySelector('[data-session-compact]')).toBeNull();
  });
});

describe('the banner keeps clear of a composer in its corner (F5)', () => {
  it('stands above a composer that ends under its place, and leaves one elsewhere alone', () => {
    const view = { width: 1280, height: 800 };
    // The full page's composer, centred, reaching the bottom right: the banner stands 8 px above its top.
    expect(clearOf({ top: 690, bottom: 790, right: 1120 }, view)).toBe(118);
    // A composer that ends left of the banner's place, or well above the window's bottom, changes nothing.
    expect(clearOf({ top: 690, bottom: 790, right: 700 }, view)).toBe(0);
    expect(clearOf({ top: 300, bottom: 400, right: 1200 }, view)).toBe(0);
    // The banner is sized in rem: with 20 px text it reaches further left, over a composer that ends at 750.
    expect(clearOf({ top: 690, bottom: 790, right: 750 }, view)).toBe(0);
    expect(clearOf({ top: 690, bottom: 790, right: 750 }, view, 20)).toBe(118);
  });
  it('stands above what is stacked over the composer too: the request pinned in an open chat (t-11614, 1440)', () => {
    const view = { width: 1440, height: 900 };
    const composer = { top: 790, bottom: 886, right: 1400 };
    // A pinned request card right above the composer, reaching the banner's place: the banner stands 8 px above the card, not on it.
    expect(clearOf(composer, view, 16, [{ top: 640, bottom: 782, right: 1400 }])).toBe(268);
    // Without it, as before: 8 px above the composer.
    expect(clearOf(composer, view)).toBe(118);
    // A box above that ends left of the banner's place, or has no height, changes nothing; nor does anything when the composer is elsewhere.
    expect(clearOf(composer, view, 16, [{ top: 640, bottom: 782, right: 900 }, { top: 500, bottom: 500, right: 1400 }])).toBe(118);
    expect(clearOf({ top: 790, bottom: 886, right: 900 }, view, 16, [{ top: 640, bottom: 782, right: 1400 }])).toBe(0);
  });
  it('tells the banner while such a composer is drawn, a banner that comes later too, and writes nothing on the page itself (t-16363)', () => {
    const banner = document.createElement('div');
    const said = () => banner.style.getPropertyValue('--composer-clear');
    const onPage = vi.spyOn(document.documentElement.style, 'setProperty');
    const rect = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue({ top: 600, bottom: 760, right: 1000, left: 300, width: 700, height: 160, x: 300, y: 600, toJSON: () => ({}) } as DOMRect);
    Object.assign(window, { innerWidth: 1024, innerHeight: 768 });
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    expect(said()).toBe('');
    clearedBanner(banner);
    expect(said()).toBe('176px');
    // Another agent is picked: its composer comes, this one goes.
    act(() => root.render(<PromptBox key="b" agent={agent({ id: 'n/b' })} send={async () => true} />));
    expect(said()).toBe('176px');
    act(() => root.render(<div />));
    expect(said()).toBe('');
    clearedBanner(null);
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    expect(onPage).not.toHaveBeenCalled();
    expect(document.documentElement.getAttribute('style') ?? '').not.toContain('--composer-clear');
    onPage.mockRestore();
    rect.mockRestore();
  });
  it('stands over the highest of two composers in a split, and over the other once that one goes', () => {
    const banner = document.createElement('div');
    clearedBanner(banner);
    const tall = (el: Element) => !!el.closest('[data-tall]') || !!el.querySelector('[data-tall]');
    const rect = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = tall(this) ? 500 : 700;
      return { top, bottom: 760, right: 1000, left: 300, width: 700, height: 760 - top, x: 300, y: top, toJSON: () => ({}) } as DOMRect;
    });
    Object.assign(window, { innerWidth: 1024, innerHeight: 768 });
    const pane = (id: string, high = false) => <div key={id} {...(high ? { 'data-tall': '' } : {})}><PromptBox agent={agent({ id })} send={async () => true} /></div>;
    act(() => root.render(<>{pane('n/a')}{pane('n/b', true)}</>));
    expect(banner.style.getPropertyValue('--composer-clear')).toBe('276px');
    act(() => root.render(<>{pane('n/a')}</>));
    expect(banner.style.getPropertyValue('--composer-clear')).toBe('76px');
    clearedBanner(null);
    rect.mockRestore();
  });
  it('learns of a composer that moves without resizing, when what stands beside it or above it resizes (a split opening, the sidebar folding)', () => {
    const banner = document.createElement('div');
    clearedBanner(banner);
    const watched = new Set<Element>();
    const callbacks: Array<() => void> = [];
    class Watch { constructor(cb: () => void) { callbacks.push(cb); } observe(el: Element) { watched.add(el); } unobserve() {} disconnect() { watched.clear(); } }
    vi.stubGlobal('ResizeObserver', Watch);
    let top = 500;
    const rect = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(() => ({ top, bottom: top + 60, right: 1000, left: 300, width: 700, height: 60, x: 300, y: top, toJSON: () => ({}) } as DOMRect));
    Object.assign(window, { innerWidth: 1024, innerHeight: 768 });
    const above = document.createElement('div');
    host.before(above);
    act(() => root.render(<PromptBox agent={agent()} send={async () => true} />));
    expect(banner.style.getPropertyValue('--composer-clear')).toBe('');
    // A pane above the composer closes and the composer drops to the bottom: its own box keeps its size, and so does its parent; only the box above it changes.
    top = 700;
    expect(watched.has(above)).toBe(true);
    for (const cb of callbacks) cb();
    expect(banner.style.getPropertyValue('--composer-clear')).toBe('76px');
    act(() => root.render(<div />));
    clearedBanner(null);
    above.remove();
    rect.mockRestore();
    vi.unstubAllGlobals();
  });
});
