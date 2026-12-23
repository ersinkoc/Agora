// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { WindowCutOff } from '../net/agentLife';
import { QuietNote, StateAvatar } from './StateAvatar';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const T = 1_800_000_000_000;
let host: HTMLElement, root: Root;
beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(T); setLanguage('en'); host = document.createElement('div'); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); vi.useRealTimers(); });
const agent = (over: Partial<AgentTileModel>) => ({ id: 'n/a', name: 'claude · amber', accent: '', machine: '', workspace: '', state: 'working', preview: '', ...over }) as AgentTileModel;
const ring = (over: Partial<AgentTileModel>, say = true) => {
  act(() => root.render(<><StateAvatar agent={agent(over)} say={say} /><QuietNote agent={agent(over)} /></>));
  const r = host.querySelector('.state-ring') as HTMLElement;
  return [r.dataset.ring, r.title, r.querySelector('.state-ring__tail') !== null];
};

describe("an agent's logo in its state's ring", () => {
  it('has a shape and a word for every state, and only a working one turns', () => {
    expect(ring({})).toEqual(['working', 'Working', true]);
    expect(ring({ state: 'needs-you' })).toEqual(['needs-you', 'Needs you', false]);
    expect(ring({ state: 'idle' })).toEqual(['idle', 'Idle', false]);
    expect(ring({ state: 'finished', closed: true, exitCode: 0 })).toEqual(['finished', 'Finished', false]);
    expect(ring({ state: 'finished', closed: true, exitCode: 2 })).toEqual(['failed', 'Failed', false]);
    expect(ring({ away: true })).toEqual(['away', 'Machine away', false]);
    expect(ring({ state: 'finished', closed: true, interrupted: { resumable: true, stillRunning: false } })).toEqual(['stopped', 'Stopped with its machine', false]);
  });

  it('claims nothing while the window itself is cut off: no ring turns, and the last word stays', () => {
    const cut = (over: Partial<AgentTileModel>, off = true) => {
      act(() => root.render(<WindowCutOff.Provider value={off}><StateAvatar agent={agent(over)} say /></WindowCutOff.Provider>));
      const r = host.querySelector('.state-ring') as HTMLElement;
      return [r.dataset.ring, r.title, r.querySelector('.state-ring__tail') !== null, host.querySelector('[data-state-words]')?.textContent];
    };
    expect(cut({})).toEqual(['away', 'Working', false, 'Working']);
    expect(cut({ life: { signMs: T - 4 * 60_000, cpuMs: T, tells: true }, terminal: false })[0]).toBe('away');
    expect(cut({ state: 'finished', closed: true, exitCode: 0 })[0]).toBe('finished');
    expect(cut({}, false)).toEqual(['working', 'Working', true, 'Working']);
  });

  it('stands still and says for how long once a working agent has been quiet', () => {
    const life = { signMs: T - 4 * 60_000, cpuMs: T, tells: true };
    expect(ring({ life, terminal: false })).toEqual(['quiet', 'Working, quiet for 4 min', false]);
    expect(host.querySelector('[data-quiet]')?.textContent).toBe('Quiet 4 min');
    // A terminal agent may be waiting for a tool its machine does not name: its row says so only after half an hour.
    expect(ring({ life, terminal: true })).toEqual(['quiet', 'Working. No sign from it for 4 min; it may be waiting for a tool.', false]);
    expect(host.querySelector('[data-quiet]')).toBeNull();
    ring({ life: { ...life, signMs: T - 30 * 60_000 }, terminal: true });
    expect(host.querySelector('[data-quiet]')?.textContent).toBe('Quiet 30 min');
    expect(ring({ life: { ...life, signMs: T } })).toEqual(['working', 'Working', true]);
    expect(host.querySelector('[data-quiet]')).toBeNull();
    expect(ring({ life, away: true })[0]).toBe('away');
  });

  it('says which tool it waits for where its machine says one runs, and never a plan step', () => {
    const life = { signMs: T - 6 * 60_000, cpuMs: T, tells: true };
    const act = (over: object) => ({ path: '', tool: '', step: '', cut: false, sinceMs: T, ...over });
    expect(ring({ life, activity: act({ tool: 'inbox_wait' }) })[1]).toBe('Waiting for inbox_wait, 6 min');
    expect(ring({ life, activity: act({ kind: 'run' }) })[1]).toBe('Running a command, 6 min');
    expect(ring({ life, terminal: false, activity: act({ step: 'Write tests' }) })[1]).toBe('Working, quiet for 6 min');
    expect(ring({ life: { ...life, signMs: T }, activity: act({ tool: 'inbox_wait' }) })[1]).toBe('Working');
  });

  it('says nothing itself where the word is drawn beside it', () => {
    expect(ring({}, false)[1]).toBe('Working');
    expect(host.querySelector('[data-state-words]')).toBeNull();
  });
});
