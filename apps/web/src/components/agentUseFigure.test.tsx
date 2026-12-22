// @vitest-environment jsdom
// t-11669 step 3 (docs/ux/agent-resources.md section 4, agent-272's spec): the pane head's "12% CPU · 1.2 GB" and the breakdown behind it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { STALE_MS, type AgentResourcesV } from '../net/agentResources';
import { AgentUseFigure } from './AgentUse';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const NOW = 1_800_000_000_000;
const reading = (over: Partial<AgentResourcesV> = {}): AgentResourcesV => ({
  cpuPermille: 120, memoryBytes: 1.2 * 2 ** 30, memoryPeakBytes: 1.9 * 2 ** 30, processes: 14, outliving: 2, atMs: NOW - 4_000,
  children: [{ name: 'cargo', ageS: 180, cpuPermille: 90 }, { name: 'a-very-long-program-name-that-goes-on-and-on-forever', ageS: 0, cpuPermille: 0 }], ...over,
});
const show = (r?: AgentResourcesV, now = NOW, helpers?: number) => act(() => root.render(<><AgentUseFigure name="fake · mint" resources={r} cpuCount={16} now={now} helpers={helpers} /><button type="button" data-next="">next</button></>));
const figure = () => host.querySelector<HTMLButtonElement>('[data-agent-use-figure]');
const panel = () => document.querySelector<HTMLElement>('[data-agent-use-breakdown]');

describe("the pane head's figure (t-11669 step 3)", () => {
  it('draws nothing without a reading', () => {
    show(undefined);
    expect(host.textContent).toBe('next');
  });

  it('says the CPU share and the memory, with the whole sentence as its title, and goes italic once stale', () => {
    show(reading());
    expect(figure()?.textContent).toBe('12% CPU · 1.2 GB');
    expect(figure()?.title).toBe("12% of this machine's processor time · 1.2 GB of memory · about 1.9 CPUs");
    expect(figure()?.getAttribute('aria-expanded')).toBe('false');
    expect(figure()?.className).not.toContain('italic');
    show(reading({ atMs: NOW - STALE_MS - 60_000 }));
    expect(figure()?.className).toContain('italic');
    expect(figure()?.title).toMatch(/Read 3 min ago$/);
  });

  it('opens its breakdown by press, focus inside, and closes by Escape or a second press, focus back on the figure', () => {
    show(reading());
    act(() => figure()?.click());
    expect(figure()?.getAttribute('aria-expanded')).toBe('true');
    expect(panel()?.getAttribute('role')).toBe('dialog');
    expect(panel()?.getAttribute('aria-label')).toBe('What fake · mint uses');
    expect(document.activeElement).toBe(panel());
    const rows = [...(panel()?.querySelectorAll('dt') ?? [])].map((d) => `${d.textContent}: ${d.nextElementSibling?.textContent}`);
    expect(rows).toEqual(['Processor: 12% of this machine (about 1.9 CPUs)', 'Memory: 1.2 GB (most so far 1.9 GB)', 'Processes: 14', 'Left running: 2']);
    act(() => { panel()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(figure());
    act(() => figure()?.click());
    expect(panel()).not.toBeNull();
    act(() => figure()?.click());
    expect(panel()).toBeNull();
  });

  it('lists the children that ran longest as text, cut with the whole name as their title, and says when it was read', () => {
    show(reading());
    act(() => figure()?.click());
    const children = [...(panel()?.querySelectorAll('[data-agent-use-children] li') ?? [])];
    expect(children.map((li) => [...li.children].map((c) => c.textContent))).toEqual([
      ['cargo', '3 min', '9%'],
      ['a-very-long-program-name-that-g…', '', '0%'],
    ]);
    expect(children[1]?.querySelector('bdi')?.getAttribute('title')).toBe('a-very-long-program-name-that-goes-on-and-on-forever');
    expect(panel()?.querySelector('[data-agent-use-read]')?.textContent).toBe('Read 4 sec ago');
  });

  it('leaves out what is not there: no peak above the figure, nothing left running, no children', () => {
    show(reading({ memoryPeakBytes: 1.2 * 2 ** 30, outliving: 0, children: [] }));
    act(() => figure()?.click());
    expect([...(panel()?.querySelectorAll('dt') ?? [])].map((d) => d.textContent)).toEqual(['Processor', 'Memory', 'Processes']);
    expect(panel()?.querySelector('dd:nth-of-type(2)')?.textContent).toBe('1.2 GB');
    expect(panel()?.querySelector('[data-agent-use-children]')).toBeNull();
  });

  it('says how many of its helpers run, that the figures leave them out, and nothing for none (t-12691)', () => {
    show(reading(), NOW, 2);
    act(() => figure()?.click());
    const line = () => panel()?.querySelector<HTMLElement>('[data-agent-use-helpers]');
    expect(line()?.previousElementSibling?.textContent).toBe('Helpers');
    expect(line()?.textContent).toBe('2 running, not counted above');
    expect(line()?.title).toMatch(/Each has its own figures/);
    show(reading(), NOW, 0);
    expect(line()).toBeNull();
  });

  it('closes when Tab leaves its last item, and Shift+Tab from it goes back to the figure', () => {
    show(reading());
    act(() => figure()?.click());
    act(() => { panel()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(figure());
    act(() => figure()?.click());
    act(() => { panel()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })); });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(figure());
  });

  it('speaks Turkish', () => {
    setLanguage('tr');
    show(reading());
    expect(figure()?.textContent).toBe('%12 CPU · 1,2 GB');
    act(() => figure()?.click());
    expect(panel()?.getAttribute('aria-label')).toBe('fake · mint ne kullanıyor');
  });
});
