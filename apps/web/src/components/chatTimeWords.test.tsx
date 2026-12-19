// @vitest-environment jsdom
// t-4500 (R7-2, the round 6 close audit's gap 2): Team chat says time as the rest of the window does, "6 min ago" (no "6 min. ago",
// no "4 minutes ago"), in a message and in the room and conversation lists, with the exact time in the tooltip.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoMessages } from '../fixtures';
import { setLanguage } from '../i18n';
import type { HostActions } from '../layout/builtinPanels';
import type { PanelState } from '../layout/panels';
import { agoWords } from '../net/time';
import type { MachineModel, MessageModel } from '../net/view';
import type { PlaceProps } from '../shell/place';
import { PLACES } from '../shell/places';
import { Shell } from '../shell/Shell';
import { TeamChat } from './TeamChat';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = 1_800_000_000_000;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

describe('Team chat time words (t-4500)', () => {
  it('agoWords: "6 min ago", "15 sec ago", "2 hr ago", in the window\'s language', () => {
    expect(agoWords(NOW - 6 * 60_000, NOW)).toBe('6 min ago');
    expect(agoWords(NOW - 15_000, NOW)).toBe('15 sec ago');
    expect(agoWords(NOW - 2 * 3600_000, NOW)).toBe('2 hr ago');
    setLanguage('tr');
    expect(agoWords(NOW - 6 * 60_000, NOW)).toBe('6 dk. önce');
  });

  it.each([['en', '6 min ago'], ['tr', '6 dk. önce']])('a message and its exact time tooltip use the window language (%s)', (lang, relative) => {
    setLanguage(lang);
    const m: MessageModel = { from: 'codex · teal', fromId: 'n1/a2', to: 'claude · plum', body: 'Short.', atMs: NOW - 6 * 60_000, crossMachine: false };
    act(() => root.render(<TeamChat messages={[m]} fleet={[]} now={NOW} />));
    const time = host.querySelector('.team-msg__time');
    expect(time?.textContent).toBe(relative);
    expect(time?.getAttribute('title')).toBe(new Date(m.atMs).toLocaleString(lang));
  });

  it('the room and conversation rows say it the same way', () => {
    const now = Date.now();
    const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: demoMessages, boards: [], projects: [], now, link: 'live' };
    const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'chat', item: '', go: vi.fn() },
      host: { workspace: () => null, panel: () => null, agentList: () => null, heldMessages: demoMessages } };
    act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
    // t-11057: the time is the row's second line, under the room's or the conversation's name.
    const rows = [...host.querySelectorAll('[data-chat-room], [data-chat-talk]')].map((x) => x.closest('.kit-row'));
    const times = rows.flatMap((r) => [...(r?.querySelectorAll('.kit-row__sub time') ?? [])]);
    expect(times.length).toBeGreaterThan(0);
    for (const x of times) {
      expect(x.textContent).toMatch(/^\d+ (sec|min|hr|day|days) ago$/);
      expect(x.getAttribute('title')).toBeTruthy();
    }
  });
});
