// @vitest-environment jsdom
// ADR-0106 (#1140): each viewer gate of the whole window, one by one. The window is connected to a stand-in hub whose first frame names the
// person's role, with a running agent that waits on a request, its helper, and a chat agent. A viewer's window offers none of what the hub
// would refuse (and write down in the owner's Activity); a member's window, on the same hub, does, so every "none" here is a real one.
// An older hub (no `Welcome`, role unspecified) keeps the window as it was.
import { savePlace } from './shell/nav';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from './gen/agora.js';
import * as usage from './net/useUsage';
import { App } from './App';
import { forgetLoaded } from './layout/store';
import { attentionPrefs } from './net/attention';
import { CONTROL_KIND, decodeFrame, encodeFrame, EVENT_KIND, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS } from './net/frame';
import { PHONE_QUERY } from './phone/nav';
import { setLanguage, t } from './i18n';

// This browser's device key, held in memory (jsdom has no IndexedDB): the devices settings list the other devices only with one.
vi.mock('./net/approval', async (original) => {
  const m = await original<typeof import('./net/approval')>();
  let held: { id: string; keys: CryptoKeyPair } | undefined;
  return {
    ...m,
    indexedDbStore: () => ({
      load: async () => (held ??= { id: 'web-me', keys: await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) }),
      save: async (d: { id: string; keys: CryptoKeyPair }) => { held = d; },
    }),
  };
});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const v1 = agora.v1;
const { OWNER, MEMBER, VIEWER, UNSPECIFIED } = {
  OWNER: v1.PersonRole.PERSON_ROLE_OWNER, MEMBER: v1.PersonRole.PERSON_ROLE_MEMBER, VIEWER: v1.PersonRole.PERSON_ROLE_VIEWER,
  UNSPECIFIED: v1.PersonRole.PERSON_ROLE_UNSPECIFIED,
};

/** The hub: answers the device list (another device of this person) and nothing else, and keeps what the window sent. */
class HubSocket {
  static last: HubSocket | undefined;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  otherName = 'Phone';
  sent: Uint8Array[] = [];
  constructor(readonly url: string, readonly protocols: string[]) { HubSocket.last = this; }
  send(d: Uint8Array) {
    this.sent.push(d);
    const f = decodeFrame(d);
    if (!f || f.streamId !== STREAM_COMMANDS || f.kind !== 0) return;
    const r = v1.CommandRequest.decode(f.payload);
    const ok = r.deviceList ? { deviceList: { devices: [{ deviceId: 'web-me', name: 'This browser' }, { deviceId: 'web-other', name: this.otherName }] } }
      : r.deviceRegister ? {}
      // t-3728: a live typing grant for a1, for the chip in its pane (t-4403: or one for its whole machine, for the status bar).
      : r.grantList ? { grantList: { grants: [{ grantId: 'g1', scope: grantScope, commands: ['terminal.input'], expiresAtMs: Date.now() + 3_600_000 }] } }
      : undefined;
    if (ok) queueMicrotask(() => this.deliver(STREAM_COMMANDS, 1, v1.CommandResponse.encode({ requestId: r.requestId, ok }).finish()));
  }
  close() {}
  deliver(streamId: number, kind: number, payload: Uint8Array) {
    const b = encodeFrame({ streamId, kind, payload });
    this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
  }
}

let grantScope = 'agent:a1';
const OLD_MS = Date.now() - 90 * 24 * 3600 * 1000;
const fleet = (): agora.v1.Snapshot.$Properties => ({
  pos: 3,
  nodes: [
    { nodeId: 'n1', hostname: 'Box', online: true, trustedDeviceIds: ['web-me'] },
    { nodeId: 'n2', hostname: 'Gone', online: false, lastEventMs: OLD_MS },
  ],
  agents: [
    { agentId: 'n1/a1', nodeId: 'n1', kind: 'codex', running: true },
    { agentId: 'n1/h1', nodeId: 'n1', kind: 'codex', running: true, parentAgentId: 'n1/a1' },
    { agentId: 'n1/c1', nodeId: 'n1', kind: 'claude', running: true, modes: [{ id: 'default', name: 'Default' }, { id: 'plan', name: 'Plan' }], currentMode: 'default' },
  ],
  terminals: [{ terminalId: 't-a1', nodeId: 'n1', agentId: 'n1/a1' }, { terminalId: 't-h1', nodeId: 'n1', agentId: 'n1/h1' }],
  approvals: [{ approvalId: 'n1/r1', agentId: 'n1/a1', action: 'Edit', detail: 'src/auth.rs' }],
});

let host: HTMLElement;
let root: Root;
let focused = false;
let phone = false;
beforeEach(() => {
  setLanguage('en');
  attentionPrefs.reset();
  forgetLoaded();
  focused = false;
  phone = false;
  window.localStorage.setItem('agora.hubToken', 'tok');
  vi.stubGlobal('WebSocket', HubSocket);
  vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } })));
  // A desktop is a wide window (the agents' tree shows); a phone matches the phone's query only.
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: phone ? q === PHONE_QUERY : q.includes('min-width'), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(document, 'hasFocus').mockImplementation(() => focused);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  grantScope = 'agent:a1';
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  window.localStorage.clear();
  window.location.hash = '';
});

/** The window at `hash`, connected as `role` (`UNSPECIFIED`: an older hub, which sends no `Welcome`). */
async function windowAs(role: agora.v1.PersonRole, hash = '#/', agents = false) {
  if (agents) {
    vi.stubGlobal('innerWidth', 1440);
    savePlace('agents');
  }
  window.location.hash = hash;
  await act(async () => { root.render(<App />); });
  const s = HubSocket.last as HubSocket;
  await act(async () => {
    s.onopen?.();
    if (role !== UNSPECIFIED) s.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, v1.Welcome.encode({ chosenGeneration: 1, personRole: role }).finish());
    s.deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, v1.Snapshot.encode(fleet()).finish());
  });
  await settle();
}

/** Lets the window draw what it has: the stand-in hub's queued answers, effects, and the timers they start at once. A few rounds of the
 * event loop, never a fixed wait: what comes late (the device key, the device list, the lazy parts) is waited for by `until`. */
const settle = async (rounds = 3) => { for (let i = 0; i < rounds; i++) await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
/** Waits until `check` holds, in short steps the window can draw in, for up to 4 s: the device key, the device list and the lazy parts
 * come late. It returns as soon as `check` holds, so a test spends only the time the window needs (t-3855: fixed 100 ms waits made each
 * test sleep about a second, and at high load the suite ran out of its 5 s). */
async function until(check: () => void) {
  const end = Date.now() + 4000;
  while (Date.now() < end) {
    try { check(); return; } catch { await act(async () => { await new Promise((r) => setTimeout(r, 10)); }); }
  }
  check();
}

/** Another window, as if opened afresh (what the last one kept in this browser, its open tabs, is gone). */
function again() {
  act(() => root.unmount());
  window.localStorage.clear();
  window.localStorage.setItem('agora.hubToken', 'tok');
  forgetLoaded();
  root = createRoot(host);
}

/** The commands this window sent the hub, by their schema field name. */
const asked = () => (HubSocket.last?.sent ?? []).map((b) => decodeFrame(b)).filter((f) => f && f.streamId === STREAM_COMMANDS && f.kind === 0)
  .map((f) => v1.CommandRequest.decode(f?.payload as Uint8Array).command ?? 'other');
const buttons = (within: ParentNode | null) => [...(within?.querySelectorAll('button') ?? [])].map((b) => b.textContent?.trim() ?? '');
// Allow, Deny and "Allow always" in both its words (ADR-0101).
const ANSWERS = [t('approval-allow'), t('approval-deny'), t('approval-allow-always'), t('approval-allow-always-kept')];
// The shell can already have opened the first agent. Clicking a focused row closes it.
async function openFirstAgent() {
  const row = document.querySelector('[data-agent-row="n1/a1"]');
  if (row?.getAttribute('aria-current') !== 'true') await click(row);
  expect(document.querySelector('[data-pane][data-agent="n1/a1"]')).not.toBeNull();
}
const answers = (within: ParentNode | null) => buttons(within).filter((b) => ANSWERS.includes(b));
const click = async (el: Element | null) => {
  if (!el) throw new Error('nothing to click');
  await act(async () => { (el as HTMLElement).click(); });
  await settle();
};

it('keeps the Windows title bar through standalone and narrow app routes', async () => {
  const invoke = vi.fn(async (command: string) => command === 'window_frame');
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  await windowAs(OWNER, '#/machines');
  const caption = () => expect(host.querySelectorAll('header[data-own-frame] .shell-window button')).toHaveLength(3);
  await until(caption);

  for (const hash of ['#/audit', '#/agent/n1%2Fa1', '#/agent/n1%2Fmissing', '#/']) {
    await act(async () => { window.location.hash = hash; });
    await settle();
    caption();
  }
  phone = true;
  await act(async () => { window.location.hash = '#/agent/n1%2Fa1'; });
  await until(() => expect(host.querySelector('.phone__top[data-own-frame]')).not.toBeNull());
  caption();

  expect(invoke.mock.calls.filter(([command]) => command === 'window_frame')).toHaveLength(1);
});

describe('a viewer\'s window shows each request with no answers (ADR-0106, #1140)', () => {
  // t-11053 (S5c): Home opens on the request, whole (NeedsRequest), from its queue.
  // t-16411: Home shows every request as a card; a card's Review (or the address) opens the request whole.
  it('Home\'s cards', async () => {
    await windowAs(MEMBER);
    await until(() => expect(answers(document.querySelector('[data-home-ask-cards]'))).toEqual([t('approval-deny'), t('approval-allow')]));
    again();
    await windowAs(VIEWER);
    await until(() => expect(document.querySelector('[data-home-ask-cards]')?.textContent).toContain('src/auth.rs'));
    expect(answers(document.body)).toEqual([]);
  });

  it('Home\'s request, whole', async () => {
    await windowAs(MEMBER, '#/home/needs/n1%2Fr1');
    await until(() => expect(answers(document.querySelector('[data-needs-page]'))).toEqual([t('approval-deny'), t('approval-allow')]));
    again();
    await windowAs(VIEWER, '#/home/needs/n1%2Fr1');
    await until(() => expect(document.querySelector('[data-needs-page]')?.textContent).toContain('src/auth.rs'));
    expect(answers(document.body)).toEqual([]);
  });

  it('the attention dialog over an agent\'s own page', async () => {
    // A page outside the shell: since S3 `#/machines` is the Machines place, where a request's home is Home and Needs you (Amendment A).
    focused = true;
    await windowAs(MEMBER, '#/agent/n1%2Fa1');
    await until(() => expect(answers(document.querySelector('.attention-card'))).toEqual([t('approval-deny'), t('approval-allow')]));
    again();
    await windowAs(VIEWER, '#/agent/n1%2Fa1');
    await until(() => expect(document.querySelector('.attention-card')?.textContent).toContain('src/auth.rs'));
    const card = document.querySelector('.attention-card');
    expect(answers(card)).toEqual([]);
    expect(card?.querySelector('[data-watching]')?.textContent).toBe(t('approval-watching'));
  });

  it('the agent\'s pane in the window and the side panel', async () => {
    const pane = () => document.querySelector('[data-pane][data-agent="n1/a1"]');
    const panel = () => document.querySelector('.inspector__panel');
    await windowAs(MEMBER, '#/', true);
    await openFirstAgent();
    await until(() => expect(answers(pane())).toEqual([t('approval-deny'), t('approval-allow')]));
    expect(answers(panel())).toEqual([t('approval-deny'), t('approval-allow')]);
    again();
    await windowAs(VIEWER, '#/', true);
    await openFirstAgent();
    await until(() => expect(pane()?.textContent).toContain('src/auth.rs'));
    expect(panel()?.textContent).toContain('src/auth.rs');
    expect(answers(document.body)).toEqual([]);
  });

  it('the agent on its own screen', async () => {
    await windowAs(MEMBER, '#/agent/n1%2Fa1');
    await until(() => expect(answers(document.body)).toEqual([t('approval-deny'), t('approval-allow')]));
    again();
    await windowAs(VIEWER, '#/agent/n1%2Fa1');
    await until(() => expect(document.body.textContent).toContain('src/auth.rs'));
    expect(answers(document.body)).toEqual([]);
  });

  // t-4269: the phone's Home shows the request once, as its card (no bar at the bottom of the list).
  it('the phone\'s list', async () => {
    phone = true;
    await windowAs(MEMBER);
    await until(() => expect(answers(document.querySelector('.phone__main'))).toEqual([t('approval-deny'), t('approval-allow')]));
    expect(document.querySelector('.phone-dock')).toBeNull();
    again();
    await windowAs(VIEWER);
    await until(() => expect(document.querySelector('.phone__main')?.textContent).toContain('src/auth.rs'));
    expect(answers(document.body)).toEqual([]);
  });

  it('the agent on the phone', async () => {
    phone = true;
    await windowAs(MEMBER, '#/agent/n1%2Fa1');
    await until(() => expect(answers(document.querySelector('.phone-dock'))).toEqual([t('approval-deny'), t('approval-allow')]));
    again();
    await windowAs(VIEWER, '#/agent/n1%2Fa1');
    // While the bar holds it, the card folds to one line (visual pass 2026-11, finding 16): opened, it is still read-only.
    await until(() => expect(document.querySelector('.phone-fold__btn')).not.toBeNull());
    expect(answers(document.body)).toEqual([]);
    await click(document.querySelector('.phone-fold__btn'));
    await until(() => expect(document.querySelector('.phone-req')?.textContent).toContain('src/auth.rs'));
    expect(answers(document.body)).toEqual([]);
  });

  it('an older hub (no role named) keeps the answers', async () => {
    await windowAs(UNSPECIFIED);
    await until(() => expect(answers(document.querySelector('[data-home-ask-cards]'))).toEqual([t('approval-deny'), t('approval-allow')]));
  });
});

describe('a viewer\'s window has nothing to type to a chat agent, and its settings are read-only (ADR-0106, #1140)', () => {
  const box = () => document.querySelector('textarea[aria-label]');
  const modeOff = async () => {
    await click(document.querySelector(`[aria-label^="${t('session-mode')}: "]`));
    const items = [...document.querySelectorAll('[role^=menuitem]')].filter((i) => i.textContent?.includes('Plan'));
    expect(items).toHaveLength(1);
    return (items[0] as HTMLButtonElement).disabled || items[0]?.getAttribute('aria-disabled') === 'true';
  };
  for (const [where, hash, open, onPhone] of [
    ['the chat in the window', '#/', true, false],
    ['the chat on its own screen', '#/agent/n1%2Fc1', false, false],
    ['the chat on the phone', '#/agent/n1%2Fc1', false, true],
  ] as const) {
    it(where, async () => {
      phone = onPhone;
      await windowAs(MEMBER, hash, open);
      if (open) await click(document.querySelector('[data-agent-row="n1/c1"]'));
      await until(() => expect(box()).not.toBeNull());
      expect(buttons(document.body)).toContain(t('prompt-send'));
      // An empty conversation invites a member to write (t-11614 F12: "Tell {name} what to do" over the agent's own commands).
      expect(document.querySelector('[data-chat-empty]')).not.toBeNull();
      expect(await modeOff()).toBe(false);
      again();
      await windowAs(VIEWER, hash, open);
      if (open) await click(document.querySelector('[data-agent-row="n1/c1"]'));
      expect(box()).toBeNull();
      expect(buttons(document.body)).not.toContain(t('prompt-send'));
      expect(document.querySelector('[data-watching]')?.textContent).toBe(t('prompt-watching'));
      // Nothing above it tells a viewer to give the agent something to do.
      expect(document.body.textContent).not.toContain(t('prompt-intro'));
      expect(document.body.textContent).not.toContain(t('chat-empty'));
      expect(document.querySelector('[data-chat-empty]')).toBeNull();
      expect(await modeOff()).toBe(true);
    });
  }
});

describe('a viewer\'s window offers no other change the hub would refuse (ADR-0106, #1141 review)', () => {
  it('a helper\'s grants are not listed to be revoked', async () => {
    await windowAs(MEMBER, '#/', true);
    await openFirstAgent();
    await until(() => expect(asked()).toContain('grantList'));
    again();
    await windowAs(VIEWER, '#/', true);
    await openFirstAgent();
    expect(document.querySelector('[data-agent-row="n1/a1"][aria-pressed="true"]')).not.toBeNull();
    expect(asked()).not.toContain('grantList');
  });

  it('keeps App idle on a repeated device poll and shows a changed device immediately', async () => {
    const timers = vi.spyOn(globalThis, 'setInterval');
    // This hook runs once per App render, including when the window is on Settings.
    const renders = vi.spyOn(usage, 'useUsageReport');
    await windowAs(MEMBER, '#/settings/devices');
    await until(() => expect(document.body.textContent).toContain('Phone'));
    await settle();
    const poll = async () => {
      const before = asked().filter((command) => command === 'deviceList').length;
      await act(async () => {
        for (const [run, delay] of timers.mock.calls) if (delay === 15_000 && typeof run === 'function') run();
      });
      await settle();
      expect(asked().filter((command) => command === 'deviceList')).toHaveLength(before + 1);
    };
    renders.mockClear();
    await poll();
    expect(renders).not.toHaveBeenCalled();
    (HubSocket.last as HubSocket).otherName = 'Tablet';
    await poll();
    expect(renders).toHaveBeenCalled();
    expect(document.body.textContent).toContain('Tablet');
  });

  it('another device is not offered for removal', async () => {
    await windowAs(MEMBER, '#/settings/devices');
    await until(() => expect(buttons(document.body)).toContain(t('device-remove')));
    again();
    await windowAs(VIEWER, '#/settings/devices');
    await until(() => expect(document.body.textContent).toContain('Phone'));
    expect(buttons(document.body)).not.toContain(t('device-remove'));
  });

  it('the typing grant chip shows in the owner\'s and a member\'s window (and an older hub\'s), never a viewer\'s: the hub refuses the list and End to a viewer (t-3728, t-3777)', async () => {
    for (const [role, shown] of [[OWNER, true], [UNSPECIFIED, true], [MEMBER, true], [VIEWER, false]] as const) {
      await windowAs(role, '#/agent/n1%2Fa1');
      await until(() => expect(document.querySelector('[data-agent-row="n1/a1"], h1')).not.toBeNull());
      if (shown) await until(() => expect(document.querySelector('[data-typing-grant]')?.textContent).toContain('You can type'));
      else {
        for (let i = 0; i < 10; i++) await act(async () => { await Promise.resolve(); });
        expect(document.querySelector('[data-typing-grant]')).toBeNull();
      }
      again();
    }
  });

  it('a grant for the whole machine shows once, in the status bar, and in no agent\'s pane (t-4403)', async () => {
    grantScope = 'node';
    await windowAs(MEMBER, '#/', true);
    await openFirstAgent();
    await click(document.querySelector('[data-agent-row="n1/h1"]'));
    await until(() => expect(document.querySelector('[data-region="status-line"] [data-typing-grant]')?.textContent).toContain('You can type · 1 h 0 min · all on Box'));
    expect(document.querySelectorAll('[data-typing-grant]')).toHaveLength(1);
    expect(document.querySelector('[data-pane] [data-typing-grant]')).toBeNull();
  });

  it('forgetting a machine is the owner\'s alone (and an older hub\'s window keeps it)', async () => {
    const forget = () => buttons(document.body).filter((b) => b.includes(t('forget-machine-action')));
    for (const [role, offered] of [[OWNER, true], [UNSPECIFIED, true], [MEMBER, false], [VIEWER, false]] as const) {
      // The machine's Updates tab in the Machines place (S3), where Forget is.
      await windowAs(role, '#/machines/n2/updates');
      await until(() => expect(document.body.textContent).toContain('Gone'));
      expect(forget().length > 0).toBe(offered);
      again();
    }
  });
});
