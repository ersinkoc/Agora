// @vitest-environment jsdom
// t-18853: an answer to a pairing request that was already answered. The card says with what, where the refusal tells it, so nobody takes a
// machine or a browser for denied while it is in; and an answer lost together with its connection is never said to be not sent.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError, type Live } from '../net/live';
import type { PairCard } from '../net/pairing';
import { usePairing } from '../net/usePairing';
import { initialPairCard, pairCardReducer } from './pairChoice';
import { PairCardView } from './PairRequest';
import type { PairingUi } from './Pairing';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

let ui: PairingUi | undefined;
function Owner({ api }: { api: Live }) { ui = usePairing(api, 'live', 'owner').ui; return null; }
const api = (fail: () => unknown) => ({ command: vi.fn(async (_n: string, body: Record<string, unknown>) => {
  if (body.pairStatus) return { pairStatus: { open: false, closesAtMs: 0, pending: 0 } };
  throw fail();
}) }) as unknown as Live;
const draw = async (a: Live) => { await act(async () => { root.render(<Owner api={a} />); await Promise.resolve(); }); };
const card = (kind: 'machine' | 'browser') => ({ id: 'aa', pairId: new Uint8Array([1]), kind, name: 'laptop', os: 'linux', address: '10.0.0.1', number: '482193', expiresMs: 0 }) as PairCard;
/** What the card says after `answer` to a request the hub refuses with `error`. */
const said = async (kind: 'machine' | 'browser', approve: boolean, error: unknown) => {
  await draw(api(() => error));
  const answer = await ui!.onAnswer(card(kind), approve, false);
  const state = pairCardReducer({ ...initialPairCard, step: 'busy' }, { type: 'answered', answer });
  act(() => root.render(<PairCardView inline now={0} request={card(kind)} state={state} onApprove={() => {}} onBack={() => {}} onSend={() => {}} onReplace={() => {}} />));
  return host.querySelector('[role="alert"]')?.textContent ?? '';
};
const state = (name: string) => new CommandError('pair.state', { state: name });

describe('a request that was already answered', () => {
  it('denied after it was allowed: the machine may be in, and where it is taken out', async () => {
    const text = await said('machine', false, state('approved'));
    expect(text).not.toBe(t('pair-failed'));
    expect(text).toBe(t('pair-before-allowed-machine'));
    expect(text).toContain('already allowed');
    expect(text).toContain('Forget');
  });
  it('denied after it was allowed: the browser may be signed in, and where that ends', async () => {
    const text = await said('browser', false, state('approved'));
    expect(text).toBe(t('pair-before-allowed-browser'));
    expect(text).toContain(t('shell-settings-sign-in'));
  });
  it('allowed again: only that it was', async () => { expect(await said('machine', true, state('approved'))).toBe(t('pair-before-allowed')); });
  it('answered with no before', async () => { for (const yes of [true, false]) expect(await said('machine', yes, state('denied'))).toBe(t('pair-before-denied')); });
  it('no longer there: it does not say which, only where to look', async () => {
    for (const e of [state('closed'), new CommandError('pair.unknown'), new CommandError('pair.closed')])
      for (const yes of [true, false]) expect(await said('machine', yes, e)).toBe(t('pair-before-over'));
  });
  it('run out: nobody was let in, so nobody is looked for', async () => {
    for (const e of [state('expired'), new CommandError('pair.expired')])
      for (const yes of [true, false]) expect(await said('machine', yes, e)).toBe(t('pair-before-expired'));
  });
  it('a request at another step keeps the plain refusal', async () => { expect(await said('machine', true, state('awaiting_reveal'))).toBe(t('pair-failed')); });
  it('the next press takes the sentence away', () => {
    const s = pairCardReducer({ ...initialPairCard, step: 'busy' }, { type: 'answered', answer: 'before-denied' });
    expect(pairCardReducer(s, { type: 'approve' }).before).toBeUndefined();
    expect(pairCardReducer(s, { type: 'send', approve: false }).before).toBeUndefined();
  });
});

it('an answer lost together with its connection may have arrived', async () => {
  let fail: (e: unknown) => void = () => {};
  const first = { command: vi.fn((_n: string, body: Record<string, unknown>) => (body.pairStatus ? Promise.resolve({ pairStatus: { open: false } }) : new Promise((_, no) => { fail = no; }))) } as unknown as Live;
  await draw(first);
  const answer = ui!.onAnswer(card('machine'), true, false);
  await draw(api(() => new CommandError('auth.forbidden')));
  fail(new CommandError('node.offline', {}, true));
  expect(await answer).toBe('unanswered');
});
