// @vitest-environment jsdom
// t-19410: while the person writes to an agent that waits, with the touch keyboard open, the bar is one line; it comes back when the press
// that left the field is over, with its answers held back (T44), from its top.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { ApprovalModel } from '../net/view';
import { AnswerHoldsProvider } from '../components/useAnswerGuard';
import { PhoneAgent } from './Phone';
import { LOW_PX, PRESS_OVER_MS } from './useWriting';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '', terminal: false };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const ask: ApprovalModel = { id: 'r1', node: 'n1', localId: 'r1', agentId: 'n1/a', agentName: 'claude · teal', machineName: 'laptop', action: 'Edit', detail: 'a.rs', expiresAtMs: 0 };
const chat = { connect: (on: (items: never[], live: boolean) => void) => { on([], true); return { close() {} }; } } as never;
const view = Object.assign(new EventTarget(), { height: 568, offsetTop: 0 });

let host: HTMLElement;
let root: Root;
let sent: string[];
const wait = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const seen = (px: number) => act(() => { view.height = px; view.dispatchEvent(new Event('resize')); });
const field = () => host.querySelector('.phone-pane form textarea') as HTMLTextAreaElement;
const line = () => host.querySelector<HTMLButtonElement>('[data-dock-brief]');
const allow = () => [...host.querySelectorAll<HTMLButtonElement>('.phone-dock button')].find((b) => b.textContent === 'Allow');
const pointer = (type: string, on: Element) => act(() => { on.dispatchEvent(new Event(type, { bubbles: true })); });
const write = () => { act(() => field().focus()); seen(308); };

beforeEach(() => {
  setLanguage('en'); vi.useFakeTimers(); view.height = 568; vi.stubGlobal('visualViewport', view); sent = [];
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  act(() => root.render(<AnswerHoldsProvider listed={['r1']}><PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[ask]} chatSource={chat} sendPrompt={async () => true}
    onResolve={(x) => { sent.push(x.id); }} link="live" onOpen={() => {}} onBack={() => {}} /></AnswerHoldsProvider>));
  wait(ATTENTION_DWELL_MS);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); vi.useRealTimers(); });

describe('the phone bar while the person writes (t-19410)', () => {
  it('is one line that says a request waits, with no answer in it, only once the keyboard is open', () => {
    act(() => field().focus());
    wait(1000);
    expect(line()).toBeNull();
    expect(allow()).toBeTruthy();
    seen(LOW_PX + 1);
    expect(line()).toBeNull();
    seen(LOW_PX);
    expect(line()?.textContent).toBe('Needs you1');
    expect(line()?.getAttribute('aria-label')).toMatch(/^Needs you · .*1.*claude · teal/);
    expect(host.querySelector('.phone-dock .approval-req')).toBeNull();
    expect(allow()).toBeUndefined();
  });

  it('comes back only when the press that left the field is over, and its answers wait out their pause', () => {
    write();
    pointer('pointerdown', document.body);
    act(() => field().blur());
    wait(5000);
    expect(line()).not.toBeNull();
    pointer('pointerup', document.body);
    pointer('click', document.body);
    expect(line()).not.toBeNull();
    wait(PRESS_OVER_MS);
    expect(line()).toBeNull();
    act(() => allow()!.click());
    wait(ATTENTION_DWELL_MS - 1);
    act(() => allow()!.click());
    expect(sent).toEqual([]);
    wait(1);
    act(() => allow()!.click());
    expect(sent).toEqual(['r1']);
  });

  it('comes back from a press on its line, which leaves the field and takes the focus into the bar', () => {
    write();
    act(() => line()!.click());
    expect(document.activeElement).not.toBe(field());
    wait(PRESS_OVER_MS);
    expect(line()).toBeNull();
    expect(document.activeElement).toBe(host.querySelector('.phone-dock'));
    act(() => allow()!.click());
    expect(sent).toEqual([]);
  });

  it('comes back when the keyboard is put away and the field keeps the focus', () => {
    write();
    seen(568);
    wait(PRESS_OVER_MS);
    expect(line()).toBeNull();
    expect(document.activeElement).toBe(field());
  });

  it('stays one line when a press ends in the field again', () => {
    write();
    pointer('pointerdown', document.body);
    act(() => field().blur());
    pointer('pointerup', document.body);
    act(() => field().focus());
    wait(1000);
    expect(line()).not.toBeNull();
  });
});
