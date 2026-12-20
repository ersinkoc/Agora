// @vitest-environment jsdom
import { act, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { setLanguage } from '../i18n';
import { ActivityStrip } from './cardActivity';
import { CardFace } from './CardFace';
import type { AgentTileModel } from '../model';
import { cardLineCount, designFile, parseDesignFile, presets, type Layout } from './cardLayouts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const mount = (node: ReactNode) => {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  act(() => root.render(node));
  return { host, unmount: () => { act(() => root.unmount()); host.remove(); } };
};

// docs/ux/agent-cards.md section 2, density: compact is one line, rich adds an activity strip fed once a second by a store of its own.
describe('card density', () => {
  beforeEach(() => { setLanguage('en'); vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] }); });
  afterEach(() => { vi.useRealTimers(); });

  it('sizes a list row by the lines a card shows', () => {
    const base = presets.dossier!;
    expect(cardLineCount(base)).toBe(base.lines.length);
    expect(cardLineCount({ ...base, density: 'compact' })).toBe(1);
    expect(cardLineCount({ ...base, density: 'rich' })).toBe(base.lines.length + 1);
    expect(cardLineCount(undefined)).toBeUndefined();
  });

  it('keeps the density in an exported design and drops an unknown one', () => {
    const layout = { ...presets.minimal!, density: 'rich' as const };
    expect(parseDesignFile(designFile([{ name: 'Rich', layout }]))?.[0]?.layout.density).toBe('rich');
    const bad = designFile([{ name: 'Bad', layout: { ...layout, density: 'huge' as 'rich' } }]);
    expect(parseDesignFile(bad)?.length ?? 0).toBe(0);
  });

  it('counts the busy seconds, and stops its timer when the last strip goes', () => {
    const { host, unmount } = mount(<ActivityStrip id="a1" working />);
    act(() => { vi.advanceTimersByTime(3000); });
    expect(host.querySelector('[role=img]')?.getAttribute('aria-label')).toMatch(/3.*3/);
    unmount();
    vi.advanceTimersByTime(61_000);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('keeps what a scrolled-away card saw, marks the time away as unknown, and words only what it watched', () => {
    vi.setSystemTime(new Date('2026-01-01T00:00:00Z'));
    const label = (host: HTMLElement) => host.querySelector('[role=img]')?.getAttribute('aria-label');
    const first = mount(<ActivityStrip id="b1" working />);
    expect(label(first.host)).toBe('Activity shows from now');
    act(() => { vi.advanceTimersByTime(2000); });
    expect(label(first.host)).toMatch(/2 of the last 2 seconds/);
    first.unmount();
    act(() => { vi.advanceTimersByTime(5000); });
    const back = mount(<ActivityStrip id="b1" working />);
    expect(label(back.host)).toMatch(/2 of the last 2 seconds/);
    expect(back.host.querySelectorAll('rect').length).toBe(2);
    back.unmount();
  });

  it('never hides a waiting agent or a limit hit on a one-line card', () => {
    const css = readFileSync('src/components/cardThemes.css', 'utf8');
    const hiding = css.split('}').filter(rule => /data-density=compact/.test(rule) && /display:\s*none/.test(rule));
    for (const rule of hiding) {
      expect(rule).toMatch(/:not\(\[data-request\]\)/);
      expect(rule).not.toMatch(/ide-chip/);
    }
    expect(css).toMatch(/data-density=compact\] > \[data-request\]/);
  });

  it('redraws a strip and never the list around 100 of them', () => {
    let listRenders = 0;
    const List = () => { listRenders++; return <>{Array.from({ length: 100 }, (_, i) => <ActivityStrip key={i} id={`a${i}`} working={i % 2 === 0} />)}</>; };
    const { unmount } = mount(<List />);
    const first = listRenders;
    const started = performance.now();
    act(() => { vi.advanceTimersByTime(5000); });
    expect(listRenders).toBe(first);
    expect(performance.now() - started).toBeLessThan(2000);
    unmount();
  });
  it('puts the processor strip beside the activity strip on a rich card, only for a fresh reading of a running agent', () => {
    const resources = { cpuPermille: 120, memoryBytes: 2 ** 30, memoryPeakBytes: 2 ** 30, processes: 2, outliving: 0, children: [], atMs: 100_000, history: [10, 120, 60] };
    const agent = { id: 'm/a1', name: 'a1', state: 'working', resources } as unknown as AgentTileModel;
    const face = (layout: Layout = { ...presets.minimal!, density: 'rich' }, facts: object = {}) =>
      mount(<CardFace layout={layout} facts={{ agent, now: 110_000, ...facts } as never} preview />);
    let m = face();
    const line = m.host.querySelector('.card-strips');
    expect(line?.querySelector('[data-activity]')).not.toBeNull();
    expect(line?.querySelector('[data-cpu-strip]')).not.toBeNull();
    m.unmount();
    m = face(); expect(m.host.querySelectorAll('.card-strips').length).toBe(1); m.unmount();
    m = face(undefined, { now: 100_000 + 130_000 }); expect(m.host.querySelector('[data-cpu-strip]')).toBeNull(); m.unmount();
    m = face(undefined, { agent: { ...agent, closed: true } }); expect(m.host.querySelector('[data-cpu-strip]')).toBeNull(); m.unmount();
    m = face({ ...presets.minimal!, density: 'comfortable' }); expect(m.host.querySelector('[data-cpu-strip]')).toBeNull(); m.unmount();
  });
});
