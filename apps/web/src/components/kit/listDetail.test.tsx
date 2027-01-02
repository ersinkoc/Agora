// @vitest-environment jsdom
// ADR-0024 Amendment C (t-11049, S2): the kit's list and detail parts every place draws with.
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../../i18n';
import { MainHead } from '../../shell/mainHead';
import { AppliesTo, BulkBar, DetailTabs, ListGroup, ListRow, SegmentedControl, useRowChoice } from '.';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const render = (el: React.ReactNode) => act(() => root.render(el));
const all = (sel: string) => Array.from(host.querySelectorAll<HTMLElement>(sel));
const click = (el: Element | null | undefined) => act(() => { (el as HTMLElement).click(); });

const TABS = [
  { id: 'settings', label: 'Settings', settings: true, href: '#/projects/p1/settings' },
  { id: 'overview', label: 'Overview', href: '#/projects/p1' },
  { id: 'tasks', label: 'Tasks', count: 3, href: '#/projects/p1/tasks' },
  { id: 'changes', label: 'Changes', count: 0, href: '#/projects/p1/changes' },
] as const;

describe('detail tabs', () => {
  it('are links in a named navigation, Settings last whatever the order given, the current one aria-current="page"', () => {
    render(<DetailTabs label="Project sections" tabs={TABS} current="tasks" attrs={(id) => ({ 'data-project-view': id })} />);
    const nav = host.querySelector('nav');
    expect(nav?.getAttribute('aria-label')).toBe('Project sections');
    const tabs = all('nav > a');
    expect(tabs.map((a) => a.dataset.tab)).toEqual(['overview', 'tasks', 'changes', 'settings']);
    expect(tabs.map((a) => a.getAttribute('href'))).toEqual(['#/projects/p1', '#/projects/p1/tasks', '#/projects/p1/changes', '#/projects/p1/settings']);
    expect(tabs.filter((a) => a.getAttribute('aria-current') === 'page').map((a) => a.dataset.tab)).toEqual(['tasks']);
    expect(tabs[3]?.className).toContain('kit-tabs__tab--settings');
    // A count shows after its label; 0 shows none. The places' own test hooks are kept.
    expect(tabs[1]?.textContent).toBe('Tasks3');
    expect(tabs[2]?.textContent).toBe('Changes');
    expect(tabs.map((a) => a.dataset.projectView)).toEqual(['overview', 'tasks', 'changes', 'settings']);
    // Never a tab panel: no tablist, no tab roles, nothing folded into a More.
    expect(host.querySelector('[role="tablist"], [role="tab"]')).toBeNull();
  });

  it('without addresses are buttons that choose, and say which is current', () => {
    function Demo() {
      const [on, setOn] = useState<'a' | 'b'>('a');
      return <DetailTabs label="Sections" tabs={[{ id: 'a', label: 'A' }, { id: 'b', label: 'B' }]} current={on} onSelect={setOn} />;
    }
    render(<Demo />);
    const [a, b] = all('nav > button');
    expect(a?.getAttribute('aria-current')).toBe('page');
    expect(b?.getAttribute('aria-current')).toBeNull();
    click(b);
    expect(all('nav > button').map((x) => x.getAttribute('aria-current'))).toEqual([null, 'page']);
  });

  // t-12865: a tab that grows after the first draw (a font or a count that arrives late). jsdom has no layout, so the row is 100 px wide,
  // the current tab ends at `edge`, and the observer is fired by hand; e2e-phone-frame.mjs holds the real font back.
  describe('when a tab changes its size after the row was scrolled', () => {
    let grow: () => void;
    let watched: Element[];
    let edge: number;
    let wide: number;
    beforeEach(() => {
      watched = [];
      vi.stubGlobal('ResizeObserver', class {
        constructor(fire: () => void) { grow = fire; }
        observe(el: Element) { watched.push(el); }
        disconnect() { watched = []; }
      });
      vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(100);
      vi.spyOn(Element.prototype, 'scrollWidth', 'get').mockImplementation(() => wide);
      vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
        const row = this.closest('nav');
        return (this === row ? new DOMRect(0, 0, 100, 40) : new DOMRect(edge - 60 - (row?.scrollLeft ?? 0), 0, 60, 40));
      });
      wide = 160; edge = 160;
      render(<DetailTabs label="Sections" tabs={TABS} current="changes" />);
      act(() => grow());
    });
    afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });
    const row = () => host.querySelector('nav')!;

    it('shows a partly visible tab at either edge on keyboard focus without changing the selection', () => {
      wide = 400;
      const link = host.querySelector<HTMLElement>('[data-tab=tasks]')!;
      for (const end of [145, 15]) {
        row().scrollLeft = 100;
        edge = 100 + end;
        act(() => link.focus());
        const rect = link.getBoundingClientRect();
        expect(rect.left).toBeGreaterThanOrEqual(0);
        expect(rect.right).toBeLessThanOrEqual(100);
        expect(link.getAttribute('aria-current')).toBeNull();
        link.blur();
      }
    });
    it('has an arrow at each edge that hides tabs, for a mouse only', () => {
      const arrows = () => all('[data-tabs-more]').map((x) => x.getAttribute('data-tabs-more'));
      const scrollBy = vi.fn(); row().scrollBy = scrollBy; vi.stubGlobal('matchMedia', () => ({ matches: true }));
      const at = (left: number) => act(() => { row().scrollLeft = left; row().dispatchEvent(new Event('scroll', { bubbles: true })); });
      wide = 400; at(0); expect(arrows()).toEqual(['end']);
      act(() => host.querySelector<HTMLElement>('[data-tabs-more]')!.click());
      expect(scrollBy).toHaveBeenCalledWith({ left: 70, behavior: 'auto' });
      at(100); expect(arrows()).toEqual(['start', 'end']);
      act(() => host.querySelector<HTMLElement>('[data-tabs-more="start"]')!.click());
      expect(scrollBy).toHaveBeenLastCalledWith({ left: -70, behavior: 'auto' });
      at(300); expect(arrows()).toEqual(['start']);
      for (const x of all('[data-tabs-more]')) expect([x.getAttribute('aria-hidden'), x.tabIndex]).toEqual(['true', -1]);
      wide = 100; at(0); expect(arrows()).toEqual([]);
    });
    it('watches the row and every tab, and brings the current tab back into sight', () => {
      expect(watched).toEqual([row(), ...all('nav > a')]);
      expect(row().scrollLeft).toBe(60);
      wide = edge = 163.4;
      act(() => grow());
      expect(row().scrollLeft).toBe(64);
    });

    it('leaves a row the person scrolled where it is, until another tab is chosen', () => {
      row().scrollLeft = 10;
      wide = edge = 164;
      act(() => grow());
      expect(row().scrollLeft).toBe(10);
      render(<DetailTabs label="Sections" tabs={TABS} current="tasks" />);
      act(() => grow());
      expect(row().scrollLeft).toBe(64);
    });

    it('goes on after tabs that shrank made the browser move the row back', () => {
      wide = edge = 150;
      row().scrollLeft = 50;
      act(() => grow());
      wide = edge = 170;
      act(() => grow());
      expect(row().scrollLeft).toBe(70);
    });
  });
});

describe('list parts', () => {
  it('the overview row is marked and bolder; a row with a second line keeps its label its name', () => {
    render(<><ListRow overview label="All projects" sub="9 tasks" href="#/projects" /><ListRow current label="login-fix" sub="6 tasks" href="#/projects/p1" /></>);
    const [overview, row] = all('a.kit-row');
    expect(overview?.className).toContain('kit-row--overview');
    expect(overview?.hasAttribute('data-overview')).toBe(true);
    expect(row?.hasAttribute('data-overview')).toBe(false);
    expect(row?.getAttribute('aria-current')).toBe('page');
    expect(row?.querySelector('.kit-row__label')?.textContent).toBe('login-fix');
    expect(row?.querySelector('.kit-row__sub')?.textContent).toBe('6 tasks');
  });

  it('a group says its count; only a group of what needs you takes that colour', () => {
    render(<><ListGroup label="Needs you" count={1} tone="needs" /><ListGroup label="Quiet" count={3} /><ListGroup label="Other" /></>);
    const counts = all('.kit-count');
    expect(counts.map((c) => c.textContent)).toEqual(['1', '3']);
    expect(counts.map((c) => c.classList.contains('kit-count--needs'))).toEqual([true, false]);
  });

  it('filter chips are the one-choice control: a radio group with one tab stop', () => {
    render(<SegmentedControl variant="chips" label="Show" value="all" onChange={() => {}} items={[{ value: 'all', label: 'All' }, { value: 'mine', label: 'Mine' }]} />);
    const group = host.querySelector('[role="radiogroup"]');
    expect(group?.className).toContain('kit-seg--chips');
    expect(all('[role="radio"]').map((r) => r.tabIndex)).toEqual([0, -1]);
  });

  it('the bulk bar shows only while rows are chosen, says how many through a status line there from the start, and clears', () => {
    function Demo() {
      const choice = useRowChoice<string>();
      return <>
        {['a', 'b', 'c'].map((id) => <button key={id} type="button" data-row={id} aria-pressed={choice.has(id)} onClick={() => choice.toggle(id)}>{id}</button>)}
        <button type="button" data-keep onClick={() => choice.keep(['b'])}>keep</button>
        <BulkBar count={choice.chosen.size} onClear={choice.clear}><button type="button">Accept</button></BulkBar>
      </>;
    }
    render(<Demo />);
    const status = host.querySelector('[role="status"]');
    expect(status?.textContent).toBe('');
    expect(host.querySelector('[data-bulk]')).toBeNull();
    click(host.querySelector('[data-row="a"]'));
    click(host.querySelector('[data-row="b"]'));
    // The same status element, now with its words.
    expect(host.querySelector('[role="status"]')).toBe(status);
    expect(status?.textContent).toBe('2 chosen');
    const bar = host.querySelector('[data-bulk]');
    expect(bar?.getAttribute('role')).toBe('toolbar');
    expect(bar?.getAttribute('aria-label')).toBe('2 chosen');
    // A row that is gone is no longer chosen.
    click(host.querySelector('[data-keep]'));
    expect(status?.textContent).toBe('1 chosen');
    click(host.querySelector('[aria-label="Clear the choice"]'));
    expect(host.querySelector('[data-bulk]')).toBeNull();
    expect(status?.textContent).toBe('');
    setLanguage('tr');
    click(host.querySelector('[data-row="c"]'));
    expect(status?.textContent).toBe('1 seçildi');
  });

  it('"Applies to" names the scope, then where the same setting is for more', () => {
    render(<AppliesTo scope="Build server only" wider={<a href="#/settings/agents">Every machine</a>} />);
    const line = host.querySelector('[data-applies-to]');
    expect(line?.textContent).toBe('Applies to: Build server only · Every machine');
    expect(line?.querySelector('b')?.textContent).toBe('Build server only');
    setLanguage('tr');
    render(<AppliesTo scope="Yalnızca Build server" />);
    expect(host.querySelector('[data-applies-to]')?.textContent).toBe('Uygulandığı yer: Yalnızca Build server');
  });
});

describe('detail head', () => {
  it('names the thing once, with its state beside the name, its facts under it and one action at the end', () => {
    render(<MainHead lead={<span data-lead />} title="login-fix" state={<span data-state>Working</span>} facts="6 tasks" action={<button type="button">Start</button>} />);
    const head = host.querySelector('header');
    expect(head?.className).toContain('shell-main-head--detail');
    expect(all('h2').map((h) => h.textContent)).toEqual(['login-fix']);
    expect(head?.querySelector('.shell-main-head__line [data-state]')).not.toBeNull();
    expect(head?.querySelector('.shell-meta')?.textContent).toBe('6 tasks');
    expect(head?.querySelectorAll('button').length).toBe(1);
  });

  it('without a lead or a state is the place head it was', () => {
    render(<MainHead title="Home" facts="10 agents" />);
    expect(host.querySelector('header')?.className).toBe('shell-main-head');
  });
});
