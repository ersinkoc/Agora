// @vitest-environment jsdom
// Click-driven tests of the phone's bar for what needs you: they run the real screen in a DOM and press its buttons, so a change that
// lets a request to start an agent be answered from the bar, or that lets an answer go out while the link is down or twice at once, is
// caught here. Since t-4269 the bar is on an agent's own screen only (the list screens show each request once, as a card), so these run
// there; phoneFrame.test.tsx covers the list screens.
import { InitialConnection } from '../net/agentLife';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Everyone } from '../components/EveryoneRoom';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { demoStartApproval } from '../fixtures';
import type { ApprovalModel } from '../net/view';
import type { PairingUi } from '../components/Pairing';
import { chatHash, phoneScreen } from './nav';
import { msgKey, upgradeMessageKey } from '../components/TeamChatMailbox';
import { PhoneAgent, PhoneDetails, PhoneHome } from './Phone';
import { DOCK_DWELL_MS } from './PhoneRequests';
import { PhonePlaces } from './PhoneFrame';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// These tests are about request cards, not terminals: a real terminal (xterm, loaded lazily) needs browser APIs jsdom lacks
// (matchMedia, canvas), and whether its lazy import resolves inside a test depends on how warm the module cache is (#1052's CI).
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); vi.useFakeTimers(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const agent: AgentTileModel = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '' };
const ask = (id: string, over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: `n1/${id}`, node: 'n1', localId: id, agentId: 'n1/a1', agentName: 'amber', action: 'Edit src/auth.rs', detail: '+12 -3', expiresAtMs: 0, ...over });
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const dock = () => host.querySelector('.phone-dock') as HTMLElement | null;
const press = (scope: ParentNode, text: string) => {
  const b = [...scope.querySelectorAll('button')].find((x) => x.textContent === text) as HTMLButtonElement | undefined;
  if (!b) throw new Error(`no button ${text}`);
  act(() => { b.click(); });
  return b;
};
const dwell = (ms = DOCK_DWELL_MS) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const home = (approvals: ApprovalModel[], over: Partial<Parameters<typeof PhoneHome>[0]> = {}) => {
  const onResolve = vi.fn(async () => undefined);
  act(() => root.render(<PhoneHome agents={[agent]} machines={machines} approvals={approvals} onResolve={onResolve} link="live" onOpen={() => undefined} {...over} />));
  return onResolve;
};
// The agent's own screen, where the bar for its requests is (t-4269).
const screen = (approvals: ApprovalModel[], over: Partial<Parameters<typeof PhoneAgent>[0]> = {}) => {
  const onResolve = vi.fn(async () => undefined);
  const shown = over.agent ?? agent;
  act(() => root.render(<PhoneAgent agent={shown} agents={[shown]} machines={machines} approvals={approvals} onResolve={onResolve} link="live" onOpen={() => undefined} onBack={() => undefined} {...over} />));
  return onResolve;
};

describe('a switch to a mode that skips permissions on the phone', () => {
  it('is read in the node\'s own rendering, never as raw JSON, as a card of its own on Needs you (no bar repeats it)', async () => {
    const { markSkipCapable, forgetSkipCapable } = await import('../net/skipApproval');
    const detail = JSON.stringify({ node: 'n1', agent: 'a1', agent_kind: 'claude-acp', folder: '/home/dev/p', option_type: 'mode', option: 'mode', option_name: '', value: 'yolo', value_name: 'Bypass', skips: true, scope: 'session' });
    const r = ask('s1', { action: 'agent.skip_permissions', detail, skip: { node: 'n1', agent: 'a1', agentKind: 'claude-acp', folder: '/home/dev/p', optionType: 'mode', option: 'mode', optionName: '', value: 'yolo', valueName: 'Bypass' } });
    markSkipCapable('n1');
    const onResolve = home([r], { view: 'needs' });
    await dwell(DOCK_DWELL_MS + 700);
    expect(host.textContent).toContain('act without asking?');
    expect(host.textContent).toContain('/home/dev/p');
    expect(host.textContent).not.toContain('"option_type"');
    expect(dock()).toBeNull(); // the list screens have no bar (t-4269)
    press(host, 'Allow');
    expect(onResolve.mock.calls.map((c) => c.slice(0, 2))).toEqual([[r, true]]);
    forgetSkipCapable();
  });
});

describe('the phone bar for what needs you', () => {
  it('answers a short plain request with one press, and the card does not repeat the buttons', async () => {
    const r = ask('p1');
    const onResolve = screen([r]);
    await dwell();
    expect(dock()?.textContent).toContain('Edit src/auth.rs · +12 -3');
    expect(host.querySelectorAll('button.kit-btn--primary').length).toBe(1);
    press(dock()!, 'Allow');
    expect(onResolve).toHaveBeenCalledWith(r, true);
    press(dock()!, 'Deny');
  });
  it('a second press waits for the first', async () => {
    let done: () => void = () => undefined;
    const onResolve = vi.fn(() => new Promise<void>((res) => { done = res; }));
    act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} onBack={() => undefined} approvals={[ask('p1')]} onResolve={onResolve} link="live" onOpen={() => undefined} />));
    await dwell();
    press(dock()!, 'Allow');
    press(dock()!, 'Allow');
    press(dock()!, 'Deny');
    expect(onResolve).toHaveBeenCalledTimes(1);
    await act(async () => { done(); });
  });
  it('never offers Allow or Deny in the bar for a request to start an agent; its own card answers it', () => {
    const onResolve = screen([{ ...(demoStartApproval as ApprovalModel), agentId: agent.id }]);
    const d = dock()!;
    expect([...d.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Review and decide']);
    press(d, 'Review and decide');
    expect(onResolve).not.toHaveBeenCalled();
  });
  it('does not answer long, multi-line or hidden-character text from the bar', () => {
    for (const over of [{ detail: 'x'.repeat(200) }, { detail: 'a\nb' }, { action: 'rm‮ -rf' }]) {
      screen([ask('p9', over)]);
      expect([...dock()!.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Review and decide']);
    }
  });
  it('is disabled with its reason while the link is down, and sends nothing', () => {
    const onResolve = screen([ask('p1')], { link: 'offline' });
    const d = dock()!;
    expect(d.textContent).toContain('Cannot answer while the connection is down.');
    for (const b of d.querySelectorAll('button')) { expect((b as HTMLButtonElement).disabled).toBe(true); (b as HTMLButtonElement).click(); }
    expect(onResolve).not.toHaveBeenCalled();
    // The card in the list is held back the same way.
    expect([...host.querySelectorAll('.phone-card button')].filter((b) => /^(Allow|Deny)$/.test(b.textContent ?? '')).every((b) => (b as HTMLButtonElement).disabled)).toBe(true);
  });
  it('a machine that asks to join is a card of its own on the list, with no bar, and nothing is approved by drawing it', () => {
    const answers: unknown[] = [];
    const pairing: PairingUi = { cards: [{ id: 'aa', kind: 'machine', name: 'new-box', os: 'linux', address: '10.0.0.9', number: '482193', expiresMs: Date.now() + 300_000 }], recent: [], offline: false, onAnswer: async (...a: unknown[]) => { answers.push(a); return 'ok'; }, onWindow: async () => true } as unknown as PairingUi;
    home([], { agents: [{ ...agent, state: 'working' }], pairing });
    expect(dock()).toBeNull();
    expect(host.querySelector('#phone-pair')?.textContent).toContain('new-box');
    expect(answers).toEqual([]);
  });
  it('on an agent, the bar answers its first plain request and the top card keeps no second pair of buttons', async () => {
    const r = ask('p1');
    const onResolve = vi.fn(async () => undefined);
    act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} approvals={[r]} machines={machines} onResolve={onResolve} onOpen={() => undefined} onBack={() => undefined} />));
    expect(host.querySelectorAll('button.kit-btn--primary').length).toBe(1);
    await dwell();
    press(dock()!, 'Allow');
    expect(onResolve).toHaveBeenCalledTimes(1);
  });

  describe('when the request on the bar changes', () => {
    const A = ask('A');
    const B = ask('B', { action: 'Run sudo reboot', detail: '' });
    const show = (approvals: ApprovalModel[], onResolve: (a: ApprovalModel, ok: boolean) => unknown) =>
      act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} onBack={() => undefined} approvals={approvals} onResolve={onResolve} link="live" onOpen={() => undefined} />));
    it('a tap right after the swap answers nothing, and the new request shows its buttons disabled', async () => {
      const onResolve = vi.fn(async () => undefined);
      show([A, B], onResolve);
      await dwell();
      const old = [...dock()!.querySelectorAll('button')].find((b) => b.textContent === 'Allow') as HTMLButtonElement;
      show([B], onResolve);
      expect(dock()!.textContent).toContain('Run sudo reboot');
      expect(dock()!.querySelector('button.kit-btn--primary')?.getAttribute('aria-disabled')).toBe('true');
      act(() => { old.click(); });
      press(dock()!, 'Allow');
      expect(onResolve).not.toHaveBeenCalled();
    });
    it('a tap after the dwell answers the new request, with its own id', async () => {
      const onResolve = vi.fn(async () => undefined);
      show([A, B], onResolve);
      await dwell();
      show([B], onResolve);
      await dwell(DOCK_DWELL_MS - 1);
      press(dock()!, 'Allow');
      expect(onResolve).not.toHaveBeenCalled();
      await dwell(1);
      press(dock()!, 'Allow');
      expect(onResolve).toHaveBeenCalledTimes(1);
      expect((onResolve.mock.calls[0] as unknown[])[0]).toBe(B);
    });
    it('a tap on A and a second one on B within the window answers only A', async () => {
      let done: () => void = () => undefined;
      const onResolve = vi.fn(() => new Promise<void>((res) => { done = res; }));
      show([A, B], onResolve);
      await dwell();
      press(dock()!, 'Allow');
      show([B], onResolve);
      await dwell();
      press(dock()!, 'Allow');
      press(dock()!, 'Deny');
      expect(onResolve).toHaveBeenCalledTimes(1);
      expect((onResolve.mock.calls[0] as unknown[])[0]).toBe(A);
      await act(async () => { done(); });
    });
  });
  describe('the dwell starts again after any interlude', () => {
    const A = ask('A');
    const B = ask('B', { action: 'Run ls', detail: '' });
    const R = ask('R', { detail: 'x'.repeat(200) });
    const show = (approvals: ApprovalModel[], onResolve: (a: ApprovalModel, ok: boolean) => unknown) =>
      act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} onBack={() => undefined} approvals={approvals} onResolve={onResolve} link="live" onOpen={() => undefined} />));
    it('A ready, a review item shown for a while, then A again: a tap at once answers nothing, one after the dwell answers A', async () => {
      const onResolve = vi.fn(async () => undefined);
      show([A], onResolve);
      await dwell();
      show([R, A], onResolve);
      await dwell(1500);
      show([A], onResolve);
      press(dock()!, 'Allow');
      press(dock()!, 'Deny');
      expect(onResolve).not.toHaveBeenCalled();
      await dwell();
      press(dock()!, 'Allow');
      expect(onResolve).toHaveBeenCalledTimes(1);
      expect((onResolve.mock.calls[0] as unknown[])[0]).toBe(A);
    });
    it('A, B, A within the dwell: a tap 50 ms after A came back answers nothing', async () => {
      const onResolve = vi.fn(async () => undefined);
      show([A], onResolve);
      await dwell();
      show([B], onResolve);
      await dwell(100);
      show([A], onResolve);
      await dwell(50);
      press(dock()!, 'Allow');
      expect(onResolve).not.toHaveBeenCalled();
      await dwell();
      press(dock()!, 'Allow');
      expect(onResolve).toHaveBeenCalledTimes(1);
    });
    it('Deny waits out the dwell too, and after it sends a deny with the id on screen', async () => {
      const onResolve = vi.fn(async () => undefined);
      show([A], onResolve);
      await dwell(DOCK_DWELL_MS - 1);
      press(dock()!, 'Deny');
      expect(onResolve).not.toHaveBeenCalled();
      await dwell(1);
      press(dock()!, 'Deny');
      expect(onResolve).toHaveBeenCalledTimes(1);
      expect(onResolve.mock.calls[0]).toEqual([A, false]);
    });
  });
  describe('what a screen reader and the keyboard get', () => {
    it('is a polite status (never an alert), and its reason is inside it', () => {
      screen([ask('p1')], { link: 'offline' });
      const says = dock()!.querySelector('[role=status]')!;
      expect(says.getAttribute('aria-live')).toBe('polite');
      expect(says.getAttribute('aria-atomic')).toBe('true');
      expect(says.textContent).toContain('Cannot answer while the connection is down.');
      expect(dock()!.querySelector('[role=alert]')).toBeNull();
    });
    it('keeps the time left in sight and out of what is announced, for a request it answers and one it leads to', async () => {
      const left = { requestedAtMs: Date.now(), expiresAtMs: Date.now() + 50_000 };
      for (const over of [{}, { action: 'Write', detail: JSON.stringify({ path: 'a.rs', content: 'x' }) }]) {
        screen([ask('p1', { ...left, ...over })]);
        const time = () => dock()!.querySelector('[data-ask-left]')!;
        const says = dock()!.querySelector('[role=status]')!;
        expect(time().closest('[aria-live], [role=status], [role=alert]')).toBeNull();
        const was = [time().textContent, says.textContent];
        expect(says.textContent).toContain('claude · amber');
        await dwell(3000);
        expect(time().textContent).not.toBe(was[0]);
        expect(says.textContent).toBe(was[1]);
      }
    });
    it('moves a focus that was on the request that went to the bar, not to the page; takes no focus otherwise', async () => {
      const r = vi.fn(async () => undefined);
      const show = (a: ApprovalModel[]) => act(() => root.render(<PhoneAgent agent={agent} agents={[agent]} machines={machines} onBack={() => undefined} approvals={a} onResolve={r} link="live" onOpen={() => undefined} />));
      show([ask('A'), ask('B', { action: 'Run ls' })]);
      await dwell();
      const allow = [...dock()!.querySelectorAll('button')].find((b) => b.textContent === 'Allow') as HTMLButtonElement;
      act(() => { allow.focus(); });
      expect(document.activeElement).toBe(allow);
      show([ask('B', { action: 'Run ls' })]);
      expect(document.activeElement).toBe(dock());
      show([ask('C', { action: 'Run pwd' })]);
      // Focus elsewhere: a new request does not take it.
      const other = document.createElement('input'); document.body.append(other);
      act(() => { other.focus(); });
      show([ask('D', { action: 'Run id' })]);
      expect(document.activeElement).toBe(other);
      other.remove();
      // A click on a blank area blurs the answer without a related target.
      const last = dock()!.querySelector('button')!;
      act(() => { last.focus(); });
      expect(document.activeElement).toBe(last);
      act(() => { last.blur(); });
      show([ask('E', { action: 'Run ls' })]);
      expect(document.activeElement).toBe(document.body);
      // Switching windows sends focusout with no related target but keeps the active element.
      const current = dock()!.querySelector('button')!;
      act(() => { current.focus(); current.dispatchEvent(new FocusEvent('focusout', { bubbles: true })); });
      expect(document.activeElement).toBe(current);
      show([ask('F', { action: 'Run pwd' })]);
      expect(document.activeElement).toBe(dock());
    });
  });
  it('writes the agent and machine names in the bar with hidden characters visible, and the machine the agent header names', () => {
    screen([ask('p1')], { agent: { ...agent, name: 'claude\u202e amber', machine: 'Laptop' } });
    const head = dock()!.textContent!;
    expect(head).toContain('claude\\u{202e} amber');
    expect(head).toContain('Laptop');
    expect(head).not.toContain('n1');
  });
  it('keeps the first connection visible and waits two seconds across retries after a snapshot', async () => {
    const show = (link: 'connecting' | 'offline' | 'live', cached = true) => act(() => root.render(
      <PhonePlaces current="home" needs={0} link={link} cached={cached} onRetry={() => undefined}>
        <PhoneHome agents={[agent]} machines={machines} approvals={[]} onResolve={async () => undefined} link={link} onOpen={() => undefined} />
      </PhonePlaces>));
    const row = () => host.querySelector('.phone-link');
    show('connecting', false);
    expect(row()).not.toBeNull();
    show('offline', false);
    expect(row()?.querySelector('button')).toBeTruthy();
    show('live');
    show('offline');
    await dwell(1000);
    expect(row()).toBeNull();
    show('live');
    await dwell(200);
    show('offline');
    await dwell(800);
    show('connecting');
    await dwell(1199);
    expect(row()).toBeNull();
    await dwell(1);
    expect(row()).not.toBeNull();
    show('offline');
    await dwell(1000);
    expect(row()?.querySelector('button')).toBeTruthy();
    show('live');
    expect(row()).toBeNull();
    show('offline');
    expect(row()).toBeNull();
  });
  it('shows one notice of the offline link, not two banners', async () => {
    const retry = vi.fn();
    act(() => root.render(<PhonePlaces current="home" needs={1} link="offline" cached onRetry={retry}>
      <PhoneHome agents={[agent]} machines={machines} approvals={[ask('p1')]} onResolve={async () => undefined} link="offline" onOpen={() => undefined} />
    </PhonePlaces>));
    await dwell(2000);
    expect(host.querySelectorAll('.phone-link button')).toHaveLength(1);
    act(() => host.querySelector<HTMLButtonElement>('.phone-link button')!.click());
    expect(retry).toHaveBeenCalledOnce();
    expect(host.querySelectorAll('[role=status]:not(.phone-dock *)').length).toBe(1);
    expect(host.textContent).not.toContain('Cannot reach your Agora');
  });
});

// A phone has no side panel: Projects and Team chat are places of its bottom bar (S7a, t-11055), each a screen of its own; drawn without
// the bar they have Back to the list.
describe('Projects, Team chat and Usage on a phone', () => {
  it('are reached from the bottom bar: Projects and Team chat; More is no tab', () => {
    home([]);
    expect(host.querySelector('nav a[data-phone-tab="projects"]')?.getAttribute('href')).toBe('#/board');
    expect(host.querySelector('nav a[data-phone-tab="chat"]')?.getAttribute('href')).toBe('#/messages');
    expect(host.querySelector('nav a[data-phone-tab="more"]')).toBeNull();
  });

  it('draw what the side panel draws, under a title and Back', () => {
    const onBack = vi.fn();
    act(() => root.render(<PhoneDetails tab="messages" agents={[agent]} boards={[]} messages={[]} onOpen={() => undefined} onBack={onBack} />));
    expect(host.querySelector('h1')?.textContent).toBe('Team chat');
    expect(host.textContent).toContain('No messages yet');
    act(() => { (host.querySelector('button[aria-label="Back to the list"]') as HTMLButtonElement).click(); });
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("has no Back on Team chat's folders when they are the bar's place", () => {
    act(() => root.render(<PhoneDetails tab="messages" agents={[agent]} boards={[]} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<a href="#/messages">Team chat</a>} />));
    expect(host.querySelector('.phone__top button[aria-label^="Back"]')).toBeNull();
    expect(host.querySelector('nav.phone__bottom')).not.toBeNull();
  });
});

// t-6063: Team chat on a phone is the window's mailbox as a stack: its folders, rooms and threads, then one of them.
describe('Team chat on a phone', () => {
  const said = [
    { from: 'claude · amber', fromId: 'a1', to: 'you', atMs: Date.now() - 60_000, crossMachine: false, body: 'The login form is merged.' },
    { from: 'codex · teal', fromId: 'a2', to: 'claude · amber', toId: 'a1', atMs: Date.now() - 120_000, crossMachine: false, body: 'Tests pass.' },
  ];
  it('explains an empty folder list without hiding All messages', () => {
    const onChat = vi.fn();
    act(() => root.render(<PhoneDetails tab="messages" agents={[]} boards={[]} messages={[]} onChat={onChat} onOpen={() => undefined} onBack={() => undefined} />));
    expect(host.textContent).toContain('No messages yet');
    expect(host.textContent).toContain('When agents write to each other');
    press(host, 'All messages');
    expect(onChat).toHaveBeenCalledWith('all');
  });
  it('does not claim the separate Everyone room is empty', () => {
    act(() => root.render(<Everyone.Provider value={{ fleet: [], machines: [], history: [], post: vi.fn() }}>
      <PhoneDetails tab="messages" agents={[]} boards={[]} messages={[]} onChat={() => undefined} onOpen={() => undefined} onBack={() => undefined} />
    </Everyone.Provider>));
    expect(host.textContent).toContain('Everyone');
    expect(host.textContent).not.toContain('No messages yet');
  });
  it('first lists the folders, none of them open, and opens the one tapped', () => {
    const onChat = vi.fn();
    act(() => root.render(<PhoneDetails tab="messages" agents={[agent]} boards={[]} messages={said} onChat={onChat} onOpen={() => undefined} onBack={() => undefined} />));
    expect(host.querySelector('h1')?.textContent).toBe('Team chat');
    expect(host.querySelector('[data-phone-chat="folders"]')).not.toBeNull();
    expect(host.textContent).not.toContain('No messages yet');
    expect(host.querySelector('[aria-current]')).toBeNull();
    expect(host.querySelector('button[aria-label="Back to the list"]')).not.toBeNull();
    const row = (label: string) => [...host.querySelectorAll('button')].find((b) => b.textContent?.startsWith(label)) as HTMLButtonElement;
    // t-11057: the filters are chips above the messages, no longer folders in the list.
    expect(row('To me')).toBeUndefined();
    act(() => row('All messages').click());
    expect(onChat.mock.calls).toEqual([['all']]);
  });

  it('shows a folder as the mailbox under the folder\'s name, with Back to Team chat', () => {
    const onBack = vi.fn();
    act(() => root.render(<PhoneDetails tab="messages" item="all" agents={[agent]} boards={[]} messages={said} onChat={() => undefined} onOpen={() => undefined} onBack={onBack} />));
    expect(host.querySelector('h1')?.textContent).toBe('All messages');
    // The screen's bar names the folder; the mailbox does not repeat it.
    expect(host.querySelector('.chat-mailbox h2')).toBeNull();
    expect(host.querySelectorAll('.chat-mailbox__row').length).toBe(2);
    act(() => { (host.querySelector('button[aria-label="Back to Team chat"]') as HTMLButtonElement).click(); });
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it('resolves an old ordinal against the history still available when the link first opens', () => {
    const m = said[1]!;
    const old = `${m.atMs}:${m.from}:${m.to}`;
    const recent = { ...m, body: 'recent' };
    const middle = { ...m, body: 'middle' };
    expect(upgradeMessageKey([recent, middle, m], old)).toBe(msgKey(m));
    expect(upgradeMessageKey([recent, middle], old)).toBe(msgKey(middle));
    expect(upgradeMessageKey([recent, middle], `${old}~2`)).toBe(msgKey(recent));
    expect(upgradeMessageKey([recent, middle], `${old}~3`)).toBeUndefined();
  });

  it('upgrades an old message address once and follows its body as the oldest message leaves', () => {
    const burst = ['latest', 'middle', 'first'].map((body) => ({ ...said[1]!, body }));
    const m = burst[1]!;
    const legacy = chatHash('all', `${m.atMs}:${m.from}:${m.to}~2`);
    const draw = (messages: typeof burst) => {
      const screen = phoneScreen(window.location.hash);
      if (screen.kind !== 'details' || !screen.message) throw new Error('expected a message address');
      act(() => root.render(<PhoneDetails tab="messages" item="all" message={screen.message} agents={[agent]} boards={[]}
        messages={messages} onChat={() => undefined} onOpen={() => undefined} onBack={() => undefined} />));
    };
    const original = window.location.href;
    try {
      window.history.replaceState(null, '', legacy);
      draw([]);
      expect(window.location.hash).toBe(legacy);
      draw(burst);
      expect(window.location.hash).toBe(chatHash('all', msgKey(m)));
      draw(burst.slice(0, 2));
      expect(host.querySelector('.chat-mailbox--reading .chat-mailbox__reader-pane')?.textContent).toContain('middle');
      expect(host.querySelector('h1')?.textContent).toBe(m.from);
      draw(burst.slice(0, 1));
      expect(host.querySelector('.chat-mailbox--reading')).toBeNull();
    } finally {
      window.history.replaceState(null, '', original);
    }
  });

  it('opens a message at an address of its own, with Back to messages', () => {
    const onChat = vi.fn();
    const draw = (message?: string) => act(() => root.render(<PhoneDetails tab="messages" item="all" {...(message ? { message } : {})} agents={[agent]} boards={[]} messages={said}
      onChat={onChat} onOpen={() => undefined} onBack={() => undefined} />));
    draw();
    act(() => (host.querySelectorAll('.chat-mailbox__row')[1] as HTMLButtonElement).click());
    expect(onChat).toHaveBeenLastCalledWith('all', msgKey(said[1]!));
    draw(msgKey(said[1]!));
    expect(host.querySelector('.chat-mailbox--reading .chat-mailbox__reader-pane')?.textContent).toContain('Tests pass.');
    // The bar names the sender, with the folder under it.
    expect(host.querySelector('h1')?.textContent).toBe('codex · teal');
    expect(host.querySelector('[data-phone-chat-folder]')?.textContent).toBe('All messages');
    expect(host.querySelector('button[aria-label="Back to messages"]')).not.toBeNull();
  });
});

describe('a disk running low on the phone', () => {
  it('says the machine, the disk and what is free in one line under the agents, as on the desktop\'s Home, and nothing when every disk has room', () => {
    const GB = 1024 ** 3;
    const laptop = { id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 };
    const figures = (free: number) => ({ cpuCount: 4, cpuBusy: 100, memTotal: 8 * GB, memAvailable: 4 * GB, workspaces: 0, atMs: 1,
      disks: [{ mount: '/home', total: 100 * GB, free, data: true, workspaces: true }] });
    home([], { machines: [{ ...laptop, machine: figures(2 * GB) }] });
    const block = host.querySelector('[data-disk-line]');
    expect(block?.textContent).toContain('laptop');
    expect(block?.textContent).toContain('/home');
    expect(block?.querySelector('a')?.getAttribute('href')).toBe('#/machines/n1');
    home([], { machines: [{ ...laptop, machine: figures(50 * GB) }] });
    expect(host.querySelector('[data-disk-line]')).toBeNull();
    home([], { machines: [{ ...laptop, online: false, machine: figures(2 * GB) }] });
    expect(host.querySelector('[data-disk-line]')).toBeNull();
  });
});

it.each([
  ['agent', 'That agent is not here any more.'],
  ['changes', 'All clean'],
  ['board', 'No projects yet'],
  ['messages', 'No messages yet'],
] as const)('waits for the first view before declaring %s empty', (tab, empty) => {
  const back = vi.fn();
  const show = (initial?: 'connecting' | 'offline') => act(() => root.render(
    <InitialConnection.Provider value={initial}>
      <PhonePlaces needs={0} link={initial ?? 'live'} onRetry={vi.fn()}>
        {tab === 'agent'
          ? <PhoneAgent agent={undefined} agents={[]} machines={[]} approvals={[]} onResolve={vi.fn()} onOpen={vi.fn()} onBack={back} />
          : <PhoneDetails tab={tab} agents={[]} boards={[]} messages={[]} onOpen={vi.fn()} onBack={back} />}
      </PhonePlaces>
    </InitialConnection.Provider>,
  ));
  for (const state of ['connecting', 'offline'] as const) {
    show(state);
    expect(host.textContent).not.toContain(empty);
    expect(host.querySelectorAll('.phone-link')).toHaveLength(1);
    expect(host.querySelector('.phone-iconbtn')).toBeTruthy();
  }
  show();
  expect(host.textContent).toContain(empty);
});

it('does not announce a quiet Needs you page before the first view', () => {
  const show = (initial?: 'connecting' | 'offline') => act(() => root.render(
    <InitialConnection.Provider value={initial}>
      <PhoneHome view="needs" agents={[]} machines={[]} approvals={[]} onResolve={vi.fn()} link={initial ?? 'live'} onOpen={vi.fn()} />
    </InitialConnection.Provider>,
  ));
  show('connecting');
  expect(host.textContent).not.toContain('All calm.');
  show('offline');
  expect(host.textContent).not.toContain('All calm.');
  show();
  expect(host.textContent).toContain('All calm.');
});
