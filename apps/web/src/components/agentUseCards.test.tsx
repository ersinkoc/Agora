// @vitest-environment jsdom
// The row until 0.3.107, kept as the design Classic (t-15603); the list's views have agentViews.test.tsx.
// t-11669 step 4 (ADR-0197, docs/ux/agent-resources.md section 3): what an agent uses on the Agents list. The default card (no design
// chosen) says "12% · 1.2 GB" on its second line while its machine reads it (the maintainer asked to see it), with the whole words in its
// title; a design can show the `cpu` and `ram` fields, and the Agent resources design puts them on its own last line. Absent is absent: no
// reading, an ended agent or an agent asking for you draws nothing; a reading gone old is drawn in italics with when it was read.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { STALE_MS, type AgentResourcesV } from '../net/agentResources';
import type { MachineModel } from '../net/view';
import { CardFace, cardValue } from './CardFace';
import { fields, presets } from './cardLayouts';
import { Explorer } from './Explorer';
import { chooseListView } from '../net/listView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { chooseListView('design'); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const noop = () => {};
const reading = (over: Partial<AgentResourcesV> = {}): AgentResourcesV =>
  ({ cpuPermille: 123, memoryBytes: 1288490189, memoryPeakBytes: 1288490189, processes: 3, outliving: 0, children: [], atMs: Date.now(), ...over });
const base = { machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', preview: '', accent: 'var(--agent-teal)' } as const;
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now(),
  machine: { cpuCount: 10, cpuBusy: 0, memTotal: 0, memAvailable: 0, disks: [], workspaces: 0, atMs: Date.now() } }] as unknown as MachineModel[];

function list(fleet: AgentTileModel[], doingOf?: (a: AgentTileModel) => string | undefined) {
  act(() => root.render(<Explorer doingOf={doingOf} by="machine" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]}
    projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
}
const use = (id: string) => host.querySelector(`[data-agent-row="${id}"] [data-agent-use-line]`);

describe("what an agent uses, on the Agents list's default card", () => {
  it('says "12% · 1.2 GB" on line two, with what each is of in its title', () => {
    list([{ ...base, id: 'laptop/a1', name: 'codex · teal', state: 'working', model: 'GPT-5', resources: reading() }]);
    const figure = use('laptop/a1');
    expect(figure?.textContent).toBe('12% · 1.2 GB');
    expect(figure?.closest('[data-agent-facts]')).not.toBeNull();
    expect(figure?.getAttribute('title')).toBe("12% of this machine's processor time · 1.2 GB of memory · about 1.2 CPUs");
    // It is the first to give way on a narrow line, and its figures keep their width while they change.
    expect(figure?.className).toMatch(/\bhidden\b.*@\[14rem\]:inline/);
    expect(figure?.className).toContain('tabular-nums');
    expect(figure?.classList.contains('italic')).toBe(false);
  });

  it('draws nothing without a reading, for an ended agent, or where line two says what the agent asks', () => {
    list([
      { ...base, id: 'laptop/none', name: 'shell · mint', state: 'working' },
      { ...base, id: 'laptop/ended', name: 'gemini · rose', state: 'finished', closed: true, endedMs: Date.now(), resources: reading() },
      { ...base, id: 'laptop/asks', name: 'claude · amber', state: 'needs-you', resources: reading() },
    ], (a) => a.id === 'laptop/asks' ? 'Allow editing parser.rs?' : undefined);
    expect(host.querySelector('[data-agent-row="laptop/none"]')).not.toBeNull();
    expect(use('laptop/none')).toBeNull();
    expect(use('laptop/ended')).toBeNull();
    expect(use('laptop/asks')).toBeNull();
    expect(host.querySelector('[data-agent-row="laptop/asks"] [data-agent-doing]')?.textContent).toBe('Allow editing parser.rs?');
    expect(host.textContent).not.toContain('·  ·');
  });

  it('draws an old reading in italics, saying when it was read', () => {
    list([{ ...base, id: 'laptop/old', name: 'codex · teal', state: 'idle', resources: reading({ atMs: Date.now() - STALE_MS - 60_000 }) }]);
    const figure = use('laptop/old');
    expect(figure?.classList.contains('italic')).toBe(true);
    expect(figure?.getAttribute('title')).toMatch(/ · Read 3 min ago$/);
  });
});

describe("what an agent uses, as a card design's fields", () => {
  const facts = (resources?: AgentResourcesV, over: Partial<AgentTileModel> = {}) => ({
    agent: { ...base, id: 'laptop/a1', name: 'codex · teal', state: 'working', resources, ...over } as AgentTileModel,
    machine: machines[0], now: Date.now(),
  });

  it('are two fields of their own, named apart from the machine service memory', () => {
    expect(fields).toContain('cpu');
    expect(fields).toContain('ram');
    expect(t('cards-cpu')).toBe('Agent CPU');
    expect(t('cards-ram')).toBe('Agent memory');
    expect(t('cards-memory')).not.toBe(t('cards-ram'));
    expect(cardValue('cpu', facts(reading()))).toBe('12% CPU');
    expect(cardValue('ram', facts(reading()))).toBe('1.2 GB');
    expect(cardValue('cpu', facts(reading({ cpuPermille: 4 })))).toBe('<1% CPU');
    expect(cardValue('cpu', facts(undefined))).toBeUndefined();
    expect(cardValue('ram', facts(reading(), { closed: true }))).toBeUndefined();
    expect(cardValue('cpu', facts(reading(), { closed: true }))).toBeUndefined();
  });

  it('the Agent resources design puts them on its own last line, and only there among the built-in designs', () => {
    expect(t('cards-preset-footprint')).toBe('Agent resources');
    expect(presets.footprint?.lines.at(-1)).toEqual(['cpu', 'ram']);
    const others = Object.entries(presets).filter(([k]) => k !== 'footprint').flatMap(([, l]) => l.lines.flat());
    expect(others).not.toContain('cpu');
    expect(others).not.toContain('ram');
    act(() => root.render(<span><CardFace layout={presets.footprint!} facts={facts(reading())} /></span>));
    const line = [...host.querySelectorAll('.card-line')].at(-1);
    expect(line?.querySelector('[data-fact=cpu]')?.textContent).toBe('12% CPU');
    expect(line?.querySelector('[data-fact=ram]')?.textContent).toBe('1.2 GB');
    expect(line?.querySelector('[data-fact=ram]')?.getAttribute('title')).toContain('1.2 GB of memory');
  });

  it('an old reading is drawn in italics; none leaves the line empty', () => {
    act(() => root.render(<span><CardFace layout={presets.footprint!} facts={facts(reading({ atMs: Date.now() - STALE_MS - 1000 }))} /></span>));
    expect(host.querySelector('[data-fact=cpu]')?.classList.contains('italic')).toBe(true);
    expect(host.querySelector('[data-fact=cpu]')?.hasAttribute('data-stale')).toBe(true);
    act(() => root.render(<span><CardFace layout={presets.footprint!} facts={facts(undefined)} /></span>));
    expect(host.querySelector('[data-fact=cpu]')).toBeNull();
    expect([...host.querySelectorAll('.card-line')].at(-1)?.childElementCount).toBe(0);
  });
});
