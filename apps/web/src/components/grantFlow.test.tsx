// @vitest-environment jsdom
// The grant question while a task waits for it (ADR-0041 with ADR-0095): what the owner sees must match what happened.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetGiveSupport, giveTask, type GiveTask } from '../net/give';
import type { CommandBody } from '../net/live';
import { useGrantFlow, type GrantDeps } from '../net/useGrantFlow';
import { GiveDialog, type GiveApi } from './GiveTask';
import { GrantDialog } from './GrantDialog';
import { agora } from '../gen/agora.js';
import { CONTROL_KIND, decodeFrame, encodeFrame, STREAM_COMMANDS, STREAM_CONTROL } from '../net/frame';
import { connectLive, type Socket } from '../net/live';
import { TypingBar } from '../terminal/TypingBar';
import { TypingOkContext, TypingOwnerContext } from '../terminal/typingOk';
import { grantsGiven } from '../terminal/typingGrant';
import type { TypingPlaces } from '../terminal/typingChoice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); forgetGiveSupport(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a-1', machineId: 'n1', name: 'claude · a-1', kind: 'claude', accent: '#fff', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', projectId: 'p' };
const task: GiveTask = { key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'shop', title: 'Write the release notes' };
const flush = () => act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); });
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
const give = () => document.querySelector('[data-give-dialog]') as HTMLElement;

// What App does: the live connection reports the refusal to the grant flow, the Give dialog sends through the same command.
let flow: ReturnType<typeof useGrantFlow>;
function Harness({ command, sign }: { command: (node: string, body: CommandBody) => Promise<object>; sign: GrantDeps['sign'] }) {
  const wrapped = async (node: string, body: CommandBody) => {
    try { return await command(node, body); } catch (e) { if ((e as { code?: string }).code === 'approval.grant_required') flow.request(node, body); throw e; }
  };
  flow = useGrantFlow({ command: wrapped, sign });
  const api: GiveApi = { agents: [agent], machines: [{ id: 'n1', name: 'laptop' }], send: (a, t) => giveTask(wrapped, a, t) };
  return <>
    <GiveDialog task={task} give={api} onClose={() => {}} />
    {flow.question && <GrantDialog machine="laptop" agent="claude · a-1" kind={flow.question.ask.kind} busy={flow.question.busy} failed={flow.question.failed} onAllow={() => void flow.allow()} onClose={flow.dismiss} />}
  </>;
}

function setup() {
  let dispatches = 0;
  const command = vi.fn(async (_node: string, body: CommandBody) => {
    if (body.grantCreate) return {};
    dispatches++;
    if (dispatches === 1) throw { code: 'approval.grant_required', params: {} };
    return { taskDispatch: { queued: false } };
  });
  let signed!: () => void;
  const sign = vi.fn(() => new Promise<{ grantId: string }>((resolve) => { signed = () => resolve({ grantId: 'gr-1' }); }));
  act(() => root.render(<Harness command={command} sign={sign} />));
  act(() => { give().querySelector<HTMLButtonElement>('[data-agent-id] button')!.click(); });
  act(() => { button('Give the task')!.click(); });
  return { command, sign, sign_done: () => signed() };
}
const dispatchCalls = (command: ReturnType<typeof vi.fn>) => command.mock.calls.filter(([, b]) => (b as CommandBody).taskDispatch).length;

describe('the grant question for a task', () => {
  it('ignores Not now, Escape and a click outside while Allow is signing, and then shows that the task was sent', async () => {
    const s = setup();
    await flush();
    expect(give().textContent).toContain('This machine needs your permission first.');
    act(() => { button('Allow for 1 hour')!.click(); });
    expect(button('Allowing…')?.disabled).toBe(true);
    expect(button('Not now')?.disabled).toBe(true);
    // Every way to dismiss it while the signature is being made.
    act(() => { button('Not now')!.click(); });
    act(() => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    act(() => { document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); });
    act(() => { flow.dismiss(); });
    expect(button('Allowing…')).toBeDefined();
    expect(give().textContent).not.toContain('nothing was sent');
    await act(async () => { s.sign_done(); for (let i = 0; i < 6; i++) await Promise.resolve(); });
    await flush();
    expect(dispatchCalls(s.command)).toBe(2);
    expect(button('Allowing…')).toBeUndefined();
    expect(give().textContent).toContain('Sent to claude · a-1.');
  });

  it('says nothing was sent when the owner says Not now, and sends nothing', async () => {
    const s = setup();
    await flush();
    act(() => { button('Not now')!.click(); });
    await flush();
    expect(give().textContent).toContain('nothing was sent. You can try again.');
    expect(dispatchCalls(s.command)).toBe(1);
    expect(s.sign).not.toHaveBeenCalled();
    expect(button('Allow for 1 hour')).toBeUndefined();
  });
});

// A refused terminal or chat subscription asks for that agent only, and the window subscribes again on its own stream.
function WatchHarness({ command, sign }: { command: GrantDeps['command']; sign: GrantDeps['sign'] }) {
  flow = useGrantFlow({ command, sign });
  return flow.question ? <GrantDialog machine="laptop" agent="claude · a-1" kind={flow.question.ask.kind} busy={flow.question.busy} failed={flow.question.failed} onAllow={() => void flow.allow()} onClose={flow.dismiss} /> : null;
}

describe('the grant question for watching', () => {
  for (const body of [{ terminalSubscribe: { terminalId: 't-a-1' } }, { chatSubscribe: { agentId: 'a-1' } }] as CommandBody[]) {
    it(`asks to watch that agent and does not resend ${Object.keys(body)[0]}`, async () => {
      const command = vi.fn(async (_node: string, _body: CommandBody) => ({}));
      const sign = vi.fn(async (_node: string, ask: { scope: string; commands: string[] }) => ({ grantId: 'gr-1', ...ask }));
      act(() => root.render(<WatchHarness command={command} sign={sign as unknown as GrantDeps['sign']} />));
      act(() => flow.request('n1', body));
      expect(document.body.textContent).toContain('Allow watching claude · a-1 for 1 hour?');
      await act(async () => { button('Allow for 1 hour')!.click(); for (let i = 0; i < 6; i++) await Promise.resolve(); });
      await flush();
      expect(sign.mock.calls[0]?.[1].scope).toBe('agent:a-1');
      expect(command.mock.calls.map(([, b]) => Object.keys(b)[0])).toEqual(['grantCreate']);
    });
  }
});

// t-3728: typing into a terminal whose machine wants the owner's OK. The real connection (live.ts) and the terminal's own bar.
class TypingHub implements Socket {
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  granted = false;
  grants = 0;
  /** The machine's refusal of a grant, when set (a device it does not trust). */
  refuse?: string;
  typed: string[] = [];
  send(d: Uint8Array) {
    const f = decodeFrame(d);
    if (!f || f.streamId !== STREAM_COMMANDS || f.kind !== 0) return;
    const c = agora.v1.CommandRequest.decode(f.payload);
    const answer = (r: agora.v1.ICommandResponse) => queueMicrotask(() => this.deliver(STREAM_COMMANDS, 1, agora.v1.CommandResponse.encode({ requestId: c.requestId, ...r }).finish()));
    if (c.grantCreate && this.refuse) { answer({ err: { code: this.refuse } }); return; }
    if (c.grantCreate) { this.granted = true; this.grants++; answer({ ok: {} }); return; }
    if (c.terminalInput) {
      if (!this.granted) { answer({ err: { code: 'approval.grant_required' } }); return; }
      this.typed.push(new TextDecoder().decode(c.terminalInput.data ?? new Uint8Array()));
      answer({ ok: {} });
    }
  }
  close() { this.onclose?.(); }
  deliver(streamId: number, kind: number, payload: Uint8Array) {
    const b = encodeFrame({ streamId, kind, payload });
    this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
  }
}

describe('typing into an agent whose machine asks first (t-3728)', () => {
  const open = (withKey = true, places?: TypingPlaces, owner = true, terminal = 't-a-1') => {
    let hub!: TypingHub;
    const asked: string[] = [];
    const live = connectLive({ url: 'ws://hub/', token: 't', backoffMs: () => 0, socket: () => (hub = new TypingHub()), onState: () => {}, onView: () => {},
      onGrantRequired: (_n, b) => asked.push(Object.keys(b)[0] ?? '') });
    hub.onopen?.();
    hub.deliver(STREAM_CONTROL, CONTROL_KIND.WELCOME, agora.v1.Welcome.encode({ chosenGeneration: 1, personRole: agora.v1.PersonRole.PERSON_ROLE_OWNER }).finish());
    const session = live.terminal('n1', terminal).connect(() => {});
    const give = vi.fn(async (node: string, ask: { scope: string; commands: string[] }) => {
      await live.command(node, { grantCreate: { grantId: 'gr-1', scope: ask.scope, commands: ask.commands, expiresAtMs: 1, signerDeviceId: 'd', signature: new Uint8Array() } });
    });
    act(() => root.render(<TypingOkContext.Provider value={withKey ? give : undefined}><TypingOwnerContext.Provider value={owner}><TypingBar gate={session.typing} agent="claude · a-1" places={places} onAnswered={() => {}} /></TypingOwnerContext.Provider></TypingOkContext.Provider>));
    const type = (text: string) => { for (const k of text) session.sendInput(new TextEncoder().encode(k)); };
    return { hub: () => hub, asked, session, give, type, live };
  };
  const bar = () => document.querySelector('[data-typing-bar]');

  it('keeps every key typed before Allow and types them all, in order, once it is given; no window-wide question', async () => {
    const o = open();
    o.type('hel');
    await flush();
    expect(bar()?.textContent).toContain('Typing into claude · a-1 needs your OK.');
    expect(bar()?.textContent).toContain('3 keys are waiting');
    o.type('lo');
    await flush();
    expect(bar()?.textContent).toContain('5 keys are waiting');
    // Enter typed ahead goes to the terminal's queue, never to Allow: the bar takes no keyboard focus.
    expect(document.activeElement).toBe(document.body);
    expect(o.give).not.toHaveBeenCalled();
    await act(async () => { button('Allow')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.hub().grants).toBe(1);
    expect(o.hub().typed.join('')).toBe('hello');
    expect(bar()).toBeNull();
    expect(o.asked).toEqual([]);
    o.live.close();
  });

  it('signs the length, the reach and the messages chosen, says exactly that, and asks next time from this choice', async () => {
    localStorage.removeItem('agora.typingOk.v1');
    const o = open(true, { projectId: 'p-9', project: 'shop-api', machine: 'laptop' });
    o.type('ls');
    await flush();
    const means = () => bar()?.querySelector('[data-typing-means]')?.textContent;
    expect(means()).toBe('Allows typing into claude · a-1 and sending it messages for 1 hour.');
    // Typing into this agent covers its messages: no switch until the grant reaches further.
    expect(bar()!.querySelector('[role="switch"]')).toBeNull();
    act(() => { button('4 h')!.click(); });
    act(() => { button('All on laptop')!.click(); });
    act(() => { (bar()!.querySelector('[role="switch"]') as HTMLButtonElement).click(); });
    expect(means()).toBe('Allows typing into every agent on laptop and sending them messages for 4 hours.');
    // Choosing does not take the keyboard from the terminal.
    act(() => { button('All in shop-api')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true })); });
    expect(document.activeElement).toBe(document.body);
    await act(async () => { button('Allow')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.give).toHaveBeenCalledWith('n1', { scope: 'node', commands: ['terminal.input', 'agent.prompt'], kind: 'typing', ttlMs: 4 * 3_600_000 });
    expect(o.hub().typed.join('')).toBe('ls');
    expect(JSON.parse(localStorage.getItem('agora.typingOk.v1') ?? '{}')).toEqual({ minutes: 240, scope: 'machine', messages: true });
    o.live.close();
    act(() => root.render(<></>));
    const next = open(true, { projectId: 'p-9', project: 'shop-api', machine: 'laptop' });
    next.type('x');
    await flush();
    expect(means()).toBe('Allows typing into every agent on laptop and sending them messages for 4 hours.');
    next.live.close();
    localStorage.removeItem('agora.typingOk.v1');
  });

  it('a member\'s bar allows its own agent or project, never the whole machine, and falls back from a remembered machine (t-3777)', async () => {
    // A machine-wide choice remembered from an owner's window on this device is not offered to a member: it asks for this agent.
    localStorage.setItem('agora.typingOk.v1', JSON.stringify({ minutes: 60, scope: 'machine', messages: false }));
    const o = open(true, { projectId: 'p-9', project: 'shop-api', machine: 'laptop' }, false);
    o.type('ls');
    await flush();
    const means = () => bar()?.querySelector('[data-typing-means]')?.textContent;
    expect(means()).toBe('Allows typing into claude · a-1 and sending it messages for 1 hour.');
    expect(button('All in shop-api')).toBeDefined();
    expect(button('All on laptop')).toBeUndefined();
    act(() => { button('All in shop-api')!.click(); });
    await act(async () => { button('Allow')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.give).toHaveBeenCalledWith('n1', { scope: 'project:p-9', commands: ['terminal.input'], kind: 'typing', ttlMs: 3_600_000 });
    expect(o.hub().typed.join('')).toBe('ls');
    o.live.close();
    localStorage.removeItem('agora.typingOk.v1');
  });

  it('a member\'s Allow from a device the machine does not trust says so, keeps the keys and allows once it is trusted (t-3777)', async () => {
    const o = open(true, { projectId: 'p-9', project: 'shop-api', machine: 'laptop' }, false);
    o.hub().refuse = 'approval.signature_invalid';
    o.type('ls');
    await flush();
    await act(async () => { button('Allow')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(bar()?.querySelector('[role="alert"]')?.textContent).toBe(
      'This device is not trusted by that machine yet. Open Settings > Devices and trust and run the command it shows on the machine.');
    expect(o.hub().typed.join('')).toBe('');
    o.hub().refuse = undefined; // the machine now trusts this device
    await act(async () => { button('Allow')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.hub().typed.join('')).toBe('ls');
    o.live.close();
  });

  it('a member\'s bar for a terminal that names no agent (a machine-wide ask) offers no Allow and keeps Try again (t-3777)', async () => {
    const o = open(true, { machine: 'laptop' }, false, 'shell-1');
    o.type('ls');
    await flush();
    expect(bar()?.textContent).toContain('Only the owner can allow typing here.');
    expect(button('Allow')).toBeUndefined();
    expect(bar()?.querySelector('[role="radiogroup"]')).toBeNull();
    o.hub().granted = true; // the owner allowed it from their window
    await act(async () => { button('Try again')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.hub().typed.join('')).toBe('ls');
    expect(o.give).not.toHaveBeenCalled();
    o.live.close();
  });

  it('a viewer\'s bar (no OK to give) says only the owner can allow it', async () => {
    const o = open(false, { projectId: 'p-9', project: 'shop-api', machine: 'laptop' }, false);
    o.type('ls');
    await flush();
    expect(bar()?.textContent).toContain('Only the owner can allow typing here.');
    expect(bar()?.textContent).not.toContain('it has no key on this device');
    expect(button('Allow')).toBeUndefined();
    o.live.close();
  });

  it('Not now drops what waits and types nothing; the next key asks again', async () => {
    const o = open();
    o.type('rm');
    await flush();
    act(() => { button('Not now')!.click(); });
    expect(bar()).toBeNull();
    o.type('x');
    await flush();
    expect(bar()?.textContent).toContain('1 key is waiting');
    expect(o.hub().typed).toEqual([]);
    o.live.close();
  });

  it('a window that cannot sign says so and offers no Allow', async () => {
    const o = open(false);
    o.type('a');
    await flush();
    expect(bar()?.textContent).toContain('it has no key on this device');
    expect(button('Allow')).toBeUndefined();
    expect(bar()?.querySelector('[role="radiogroup"]')).toBeNull();
    // Allowed from another device: Try again types what waits, without a question here.
    o.hub().granted = true;
    await act(async () => { button('Try again')!.click(); for (let i = 0; i < 10; i++) await Promise.resolve(); });
    await flush();
    expect(o.hub().typed.join('')).toBe('a');
    expect(bar()).toBeNull();
    o.live.close();
  });

  it('a bar holding keys types them once grants are given on its machine (the restore card, t-3818), and asks again if still refused', async () => {
    const o = open();
    o.type('ls');
    await flush();
    expect(bar()).not.toBeNull();
    // Given on another machine: nothing here.
    act(() => grantsGiven('n2'));
    await flush();
    expect(o.hub().typed).toEqual([]);
    // Given here but not covering it: typed again, refused again, still waiting, no loop.
    act(() => grantsGiven('n1'));
    await flush();
    expect(o.hub().typed).toEqual([]);
    expect(bar()?.textContent).toContain('2');
    o.hub().granted = true;
    act(() => grantsGiven('n1'));
    await flush();
    expect(o.hub().typed.join('')).toBe('ls');
    expect(bar()).toBeNull();
    expect(o.give).not.toHaveBeenCalled();
    o.live.close();
  });
});
