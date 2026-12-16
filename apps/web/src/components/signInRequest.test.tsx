// @vitest-environment jsdom
// t-606: the "needs signing in" card: one row per way the machine offers, nothing sent until the owner picks one, a refusal said in
// words, and how the sign-in ended once the machine says so.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PendingSignIn } from '../net/signIn';
import { SignInRequest } from './SignInRequest';

// The terminal itself (xterm) is not drawn here: the card hands it a source for the terminal the machine named.
vi.mock('../terminal/TerminalView', () => ({ TerminalView: ({ label }: { label: string }) => <div data-term-view>{label}</div> }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const request: PendingSignIn = {
  node: 'laptop', agentId: 'agent-7', kind: 'claude-acp', projectId: 'p', expiresAtMs: 0,
  methods: [
    { id: 'oauth', name: 'Sign in with a browser', description: 'Opens a browser on this machine', kind: 1, args: [], envNames: [] },
    { id: 'key', name: 'API key‮', description: '', kind: 1, args: [], envNames: [] },
  ],
};
const buttons = () => [...host.querySelectorAll('button')];
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe('the sign-in card', () => {
  it('lists every way, sends nothing until one is picked, then says it runs and how it ended', async () => {
    const onSignIn = vi.fn(async () => ({}));
    const draw = (outcome?: 'started' | 'failed') => act(() => root.render(
      <SignInRequest inline request={request} machine="Laptop" agentName="Claude Agent" outcome={outcome} onSignIn={onSignIn} onLater={() => {}} />));
    draw();
    expect(host.querySelector('h2')?.textContent).toBe('Claude Agent needs signing in on Laptop');
    expect(host.textContent).toContain('Opens a browser on this machine');
    // The agent's own text is shown without its hidden characters' effect.
    expect(host.textContent).not.toContain('‮');
    expect(onSignIn).not.toHaveBeenCalled();
    const signIns = buttons().filter((b) => b.textContent === 'Sign in');
    expect(signIns).toHaveLength(2);
    act(() => signIns[0]!.click());
    await flush();
    expect(onSignIn).toHaveBeenCalledWith(request.methods[0]);
    expect(host.textContent).toContain('Signing in on Laptop');
    draw('started');
    expect(host.textContent).toContain('Claude Agent is signed in and has started.');
  });

  it('says a refusal in words and offers the ways again', async () => {
    const onSignIn = vi.fn(async () => ({ code: 'agent.sign_in.not_pending' }));
    act(() => root.render(<SignInRequest inline request={request} machine="Laptop" onSignIn={onSignIn} onLater={() => {}} />));
    act(() => buttons().find((b) => b.textContent === 'Sign in')!.click());
    await flush();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('no longer waits');
    expect(buttons().filter((b) => b.textContent === 'Sign in')).toHaveLength(2);
  });

  it('says what a terminal method runs, and shows its terminal once the machine started it', async () => {
    const term: PendingSignIn = { ...request, methods: [{ id: 'login', name: 'Terminal login', description: '', kind: 2, args: ['--login', 'two words'], envNames: ['FAKE_LOGIN'] }] };
    const source = { connect: vi.fn() };
    const terminal = vi.fn(() => source);
    const onSignIn = vi.fn(async () => ({ terminalId: 't-signin-agent-7' }));
    act(() => root.render(<SignInRequest inline request={term} machine="Laptop" agentName="Claude Agent" onSignIn={onSignIn} onLater={() => {}} terminal={terminal} />));
    expect(host.querySelector('[data-sign-in-runs]')?.textContent).toBe("Runs the agent's own program in a terminal on that machine, with: --login two words (and sets FAKE_LOGIN)");
    act(() => buttons().find((b) => b.textContent === 'Sign in')!.click());
    await flush();
    expect(terminal).toHaveBeenCalledWith('t-signin-agent-7');
    expect(host.querySelector('[data-term-view]')?.textContent).toBe('Sign-in of Claude Agent');
    // A window that reloads while it runs shows the terminal again (the snapshot names it).
    act(() => root.render(<SignInRequest key="again" inline request={{ ...term, terminalId: 't-signin-agent-7' }} machine="Laptop" onSignIn={onSignIn} onLater={() => {}} terminal={terminal} />));
    expect(host.querySelector('[data-term-view]')).not.toBeNull();
  });

  it('ignores a stale onSignIn response when request changes before it settles (F516906)', async () => {
    let resolveFirst!: (v: { code?: string; terminalId?: string }) => void;
    const firstSignIn = vi.fn(() => new Promise<{ code?: string; terminalId?: string }>((res) => { resolveFirst = res; }));
    act(() => root.render(<SignInRequest inline request={request} machine="Laptop" onSignIn={firstSignIn} onLater={() => {}} />));
    act(() => buttons().find((b) => b.textContent === 'Sign in')!.click());

    const second: PendingSignIn = { ...request, agentId: 'a2' };
    act(() => root.render(<SignInRequest inline request={second} machine="Laptop" onSignIn={async () => ({})} onLater={() => {}} />));

    resolveFirst({ code: 'agent.sign_in.not_pending' });
    await flush();
    expect(host.querySelector('[data-sign-in="n1/a2"] [role="alert"]')).toBeNull();
  });
});
