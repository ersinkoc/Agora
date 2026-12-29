// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { GALLERY_NOW, galleryMachines, galleryPairing } from '../fixtures';
import { setLanguage } from '../i18n';
import { NetworkView } from './NetworkView';
import { PhoneHome } from '../phone/PhoneHome';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { UpdateActions } from '../net/nodeUpdate';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

for (const change of ['phone notice', 'release reply', 'add machine']) {
  it('holds a join answer when the ' + change + ' moves the card', async () => {
    setLanguage('en');
    vi.useFakeTimers();
    vi.setSystemTime(GALLERY_NOW);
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
      await wait();
      const deny = button('Deny');
      expect(deny.disabled).toBe(false);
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
      expect(button('Deny')).toBe(deny);
      act(() => deny.click());
      expect(onAnswer).not.toHaveBeenCalled();
      await wait();
      await act(async () => deny.click());
      expect(onAnswer).toHaveBeenCalledTimes(1);
    } finally {
      act(() => root.unmount());
      host.remove();
      vi.useRealTimers();
    }
  });
}
