// @vitest-environment jsdom
// t-606: the "needs signing in" card: one row per way the machine offers, nothing sent until the owner picks one, a refusal said in
// words, and how the sign-in ended once the machine says so.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { PendingSignIn } from '../net/signIn';
import { SignInRequest } from './SignInRequest';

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
    const onSignIn = vi.fn(async () => undefined);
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
    const onSignIn = vi.fn(async () => 'agent.sign_in.not_pending');
    act(() => root.render(<SignInRequest inline request={request} machine="Laptop" onSignIn={onSignIn} onLater={() => {}} />));
    act(() => buttons().find((b) => b.textContent === 'Sign in')!.click());
    await flush();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('no longer waits');
    expect(buttons().filter((b) => b.textContent === 'Sign in')).toHaveLength(2);
  });
});
