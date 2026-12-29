// @vitest-environment jsdom
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { GALLERY_NOW, galleryMachines, galleryPairing } from '../fixtures';
import { setLanguage } from '../i18n';
import { NetworkView } from './NetworkView';
import { PhoneHome } from '../phone/PhoneHome';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { UpdateActions } from '../net/nodeUpdate';
import { MachinesTabs } from '../shell/MachinesTabs';
import type { AllMachinesTab } from '../shell/machineItem';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom has no layout. Model border boxes from the actual rendered rows and deliver only changes, as ResizeObserver does.
// The join's own box keeps its height when rows above it move; observing that box alone must not make these tests pass.
function layoutChanges() {
  let extra = 0;
  const observers = new Set<{ notify: ResizeObserverCallback; targets: Map<Element, number> }>();
  const box = (el: Element) => {
    const header = document.querySelector('[data-movement-header]');
    const rows = el.querySelectorAll('p, button, li, h1, h2, h3, code').length;
    return new DOMRect(0, 0, 600, rows * 20 + (header && el.contains(header) ? extra : 0));
  };
  const entry = (el: Element) => ({ target: el, contentRect: box(el), borderBoxSize: [{ blockSize: box(el).height, inlineSize: 600 }] }) as unknown as ResizeObserverEntry;
  const rect = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) { return box(this); });
  vi.stubGlobal('ResizeObserver', class {
    targets = new Map<Element, number>();
    constructor(readonly notify: ResizeObserverCallback) { observers.add(this); }
    observe(el: Element) {
      this.targets.set(el, box(el).height);
      this.notify([entry(el)], this as unknown as ResizeObserver);
    }
    unobserve(el: Element) { this.targets.delete(el); }
    disconnect() { observers.delete(this); this.targets.clear(); }
  });
  return {
    growHeader: () => { extra += 40; },
    notify: () => {
      for (const observer of [...observers]) {
        const entries: ResizeObserverEntry[] = [];
        for (const [el, before] of observer.targets) {
          const height = box(el).height;
          if (height !== before) { observer.targets.set(el, height); entries.push(entry(el)); }
        }
        if (entries.length) observer.notify(entries, observer as unknown as ResizeObserver);
      }
    },
    dispose: () => { rect.mockRestore(); vi.unstubAllGlobals(); },
  };
}

for (const change of ['phone notice', 'release reply', 'add machine']) {
  it('holds a join answer when the ' + change + ' moves the card', async () => {
    setLanguage('en');
    vi.useFakeTimers();
    vi.setSystemTime(GALLERY_NOW);
    const geometry = layoutChanges();
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const onAnswer = vi.fn(async () => 'ok' as const);
    const pairing = { ...galleryPairing, onAnswer };
    let reply: () => void = () => {};
    const updates: UpdateActions = {
      releases: () => new Promise(resolve => { reply = () => resolve({ releases: [], hubVersion: '0.3.50' }); }),
      update: async () => {},
    };
    const machines = [{ ...galleryMachines[0]!, online: true, build: '0.3.45', releaseTarget: 'x86_64-unknown-linux-gnu', updateChannel: 'stable', takesUpdates: true }];
    const draw = (notice?: string) => act(() => root.render(change === 'phone notice'
      ? <PhoneHome agents={[]} machines={machines} approvals={[]} onResolve={async () => undefined} link="live" onOpen={() => {}} pairing={pairing} notice={notice} />
      : <NetworkView machines={machines} agents={[]} hubName="test" pairing={pairing} updates={updates} />));
    const button = (text: string) => [...host.querySelectorAll('button')].find(b => b.textContent === text)!;
    const wait = () => act(async () => { await vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS); });
    try {
      draw('It failed');
      if (change === 'add machine') act(() => button('Add a machine').click());
      act(() => geometry.notify());
      await wait();
      const deny = button('Deny');
      expect(deny.disabled).toBe(false);
      expect(deny.getAttribute('aria-disabled')).toBeNull();
      if (change === 'phone notice') draw();
      if (change === 'release reply') {
        await act(async () => { reply(); await vi.advanceTimersByTimeAsync(0); });
        expect(host.querySelector('.machines-updates-none')).not.toBeNull();
      }
      if (change === 'add machine') {
        expect(host.querySelector('#machines-add')).not.toBeNull();
        act(() => button('Add a machine').click());
        expect(host.querySelector('#machines-add')).toBeNull();
      }
      act(() => geometry.notify());
      expect(button('Deny')).toBe(deny);
      act(() => deny.click());
      expect(onAnswer).not.toHaveBeenCalled();
      await wait();
      await act(async () => deny.click());
      expect(onAnswer).toHaveBeenCalledTimes(1);
    } finally {
      act(() => root.unmount());
      host.remove();
      geometry.dispose();
      vi.useRealTimers();
    }
  });
}

for (const initial of ['health', 'updates'] as const) {
  it('holds Deny across a fleet-tab change that moves the header from ' + initial, async () => {
    setLanguage('en');
    vi.useFakeTimers();
    vi.setSystemTime(GALLERY_NOW);
    const geometry = layoutChanges();
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    const onAnswer = vi.fn(async (_card: unknown, _approve: boolean) => 'ok' as const);
    const pairing = { ...galleryPairing, onAnswer };
    const machines = [galleryMachines[0]!];
    function Window() {
      const [tab, select] = useState<AllMachinesTab>(initial);
      return <NetworkView machines={machines} agents={[]} hubName="test" pairing={pairing} fleetLines
        list={{ updates: tab === 'updates',
          head: (_fleet, add) => <div data-movement-header>{tab !== 'updates' && <button type="button">Update machines</button>}{add}</div>,
          body: () => <MachinesTabs current={tab} onSelect={select} />,
        }} />;
    }
    const deny = () => [...host.querySelectorAll<HTMLButtonElement>('button')].find(button => button.textContent === 'Deny')!;
    try {
      act(() => root.render(<Window />));
      await act(async () => vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS));
      const button = deny();
      expect(button.disabled).toBe(false);
      expect(button.getAttribute('aria-disabled')).toBeNull();
      act(() => host.querySelector<HTMLButtonElement>(`[data-machine-fleet-tab=${initial === 'health' ? 'updates' : 'health'}]`)!.click());
      expect(deny()).toBe(button);
      // The callback clears readiness synchronously, including a press queued before React draws the disabled state.
      act(() => { geometry.notify(); button.click(); });
      expect(onAnswer).not.toHaveBeenCalled();
      expect(button.disabled).toBe(false);
      expect(button.getAttribute('aria-disabled')).toBe('true');
      await act(async () => vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS - 1));
      act(() => button.click());
      expect(onAnswer).not.toHaveBeenCalled();
      await act(async () => vi.advanceTimersByTimeAsync(1));
      expect(button.getAttribute('aria-disabled')).toBeNull();
      await act(async () => button.click());
      expect(onAnswer).toHaveBeenCalledTimes(1);
      expect(onAnswer.mock.calls[0]?.[1]).toBe(false);
    } finally {
      act(() => root.unmount()); host.remove(); geometry.dispose(); vi.useRealTimers();
    }
  });
}

for (const change of ['header grows', 'clock and resource reply'] as const) {
  it('a join dwell follows geometry when the ' + change, async () => {
    setLanguage('en');
    vi.useFakeTimers();
    vi.setSystemTime(GALLERY_NOW);
    const geometry = layoutChanges();
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    const onAnswer = vi.fn(async (_card: unknown, _approve: boolean) => 'ok' as const);
    const pairing = { ...galleryPairing, onAnswer };
    const original = galleryMachines[0]!;
    const draw = (tick = 0) => act(() => root.render(<NetworkView machines={[{ ...original,
      machine: original.machine && { ...original.machine, atMs: original.machine.atMs + tick, cpuBusy: original.machine.cpuBusy + tick },
    }]} agents={[]} hubName="test" pairing={pairing} now={GALLERY_NOW + tick} fleetLines list={{
      head: (_fleet, add) => <div data-movement-header>{add}</div>, body: () => null,
    }} />));
    try {
      draw();
      await act(async () => vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS));
      const deny = [...host.querySelectorAll<HTMLButtonElement>('button')].find(button => button.textContent === 'Deny')!;
      expect(deny.disabled).toBe(false);
      expect(deny.getAttribute('aria-disabled')).toBeNull();
      if (change === 'header grows') geometry.growHeader(); else draw(1_000);
      act(() => { geometry.notify(); deny.click(); });
      if (change === 'header grows') {
        expect(onAnswer).not.toHaveBeenCalled();
        expect(deny.disabled).toBe(false);
        expect(deny.getAttribute('aria-disabled')).toBe('true');
        await act(async () => vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS));
        expect(deny.getAttribute('aria-disabled')).toBeNull();
        await act(async () => deny.click());
      }
      expect(onAnswer).toHaveBeenCalledTimes(1);
      expect(onAnswer.mock.calls[0]?.[1]).toBe(false);
    } finally {
      act(() => root.unmount()); host.remove(); geometry.dispose(); vi.useRealTimers();
    }
  });
}
