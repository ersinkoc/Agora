// @vitest-environment jsdom
// t-18853: what a person decides about a device whose answer was lost on the way may have arrived. The cards say so and where to look,
// never that it did not; a certain refusal keeps its own words, and nothing is sent again by itself.
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceRequest } from '../components/DeviceRequest';
import { initialPairCard, pairCardReducer } from '../components/pairChoice';
import { PairCardView } from '../components/PairRequest';
import { PairWindowControl, type PairingUi } from '../components/Pairing';
import { AskApproval } from '../components/TrustHint';
import { setLanguage, t } from '../i18n';
import { doneOrThrow } from './errorText';
import { CommandError, type Live } from './live';
import { usePairing } from './usePairing';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const settle = () => act(async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); });
const show = async (node: ReactNode) => { act(() => root.render(node)); await settle(); };
const press = async (label: string) => { await act(async () => { [...host.querySelectorAll('button')].find((b) => b.textContent === label)!.click(); }); await settle(); };
const alert = () => host.querySelector('[role="alert"]')?.textContent ?? '';

const LOST: [string, CommandError][] = [['the link', new CommandError('node.offline', {}, true)], ['no answer in time', new CommandError('node.timeout')], ['your Agora away', new CommandError('hub.unreachable')]];
const REFUSED = new CommandError('auth.forbidden');
const UNSENT = new CommandError('node.offline');

it('passes on only a failure that may have been done', async () => {
  for (const [, e] of LOST) await expect(doneOrThrow(async () => { throw e; })).rejects.toBe(e);
  for (const e of [REFUSED, UNSENT, new Error('x')]) expect(await doneOrThrow(async () => { throw e; })).toBe(false);
  expect(await doneOrThrow(async () => undefined)).toBe(true);
});

describe('approving another device', () => {
  const card = async (e: unknown) => {
    const send = vi.fn(async () => { throw e; });
    await show(<DeviceRequest inline request={{ id: 'd', name: 'Firefox', fingerprint: 'aa-bb' }} machines={[{ id: 'n1', name: 'laptop' }]} onApprove={() => doneOrThrow(send)} onLater={() => {}} />);
    // A press counts once the card has been looked at (AnswerButton's guard, tested on its own).
    await act(async () => { await new Promise((r) => setTimeout(r, 1600)); });
    await press(t('device-request-approve'));
    expect(send).toHaveBeenCalledTimes(1);
  };
  it.each(LOST)('may have been saved: %s', async (_, e) => { await card(e); expect(alert()).toBe(t('device-request-uncertain')); });
  it('was not saved after a refusal', async () => { await card(REFUSED); expect(alert()).toBe(t('device-request-failed')); });
});

describe('asking another device', () => {
  const ask = async (e: unknown) => {
    const send = vi.fn(async () => { throw e; });
    const again = () => doneOrThrow(send);
    await show(<AskApproval ask={again} />);
    await press(t('trust-ask'));
    expect(send).toHaveBeenCalledTimes(1);
  };
  it.each(LOST)('may have been sent: %s', async (_, e) => { await ask(e); expect(alert()).toBe(t('device-ask-uncertain')); });
  it('was not sent after a refusal', async () => { await ask(REFUSED); expect(alert()).toBe(t('device-ask-failed')); });
});

describe('the pairing card', () => {
  const request = { id: 'aa', kind: 'machine' as const, name: 'laptop', os: 'linux', address: '10.0.0.1', number: '482193' };
  it('says that an answer may have arrived, and can be answered again', () => {
    const busy = { ...initialPairCard, step: 'busy' as const };
    const after = pairCardReducer(busy, { type: 'answered', answer: 'unanswered' });
    expect(after).toMatchObject({ step: 'idle', failed: false, unsure: true });
    act(() => root.render(<PairCardView inline now={0} request={request} state={after} onApprove={() => {}} onBack={() => {}} onSend={() => {}} onReplace={() => {}} />));
    expect(alert()).toBe(t('pair-uncertain'));
    expect(pairCardReducer(after, { type: 'approve' }).unsure).toBeUndefined();
  });

  let ui: PairingUi | undefined;
  function Owner({ api }: { api: Live }) { ui = usePairing(api, 'live', 'owner').ui; return ui ? <PairWindowControl ui={ui} /> : null; }
  const live = (fail: unknown) => ({ command: vi.fn(async (_n: string, body: Record<string, unknown>) => {
    if (body.pairStatus) return { pairStatus: { open: false, closesAtMs: 0, pending: 0 } };
    throw fail;
  }) }) as unknown as Live;
  it.each(LOST)('the owner\'s answer and the switch for new machines do not know: %s', async (_, e) => {
    await show(<Owner api={live(e)} />);
    const card = { id: 'aa', pairId: 'aa', kind: 'machine', name: 'laptop' } as never;
    expect(await ui!.onAnswer(card, true, false)).toBe('unanswered');
    expect(await ui!.onAnswer(card, false, false)).toBe('unanswered');
    await expect(ui!.onOpen!()).rejects.toBe(e);
    await expect(ui!.onClose!()).rejects.toBe(e);
  });
  it('know after a refusal', async () => {
    await show(<Owner api={live(REFUSED)} />);
    const card = { id: 'aa', pairId: 'aa', kind: 'machine', name: 'laptop' } as never;
    expect(await ui!.onAnswer(card, true, false)).toBe('failed');
    expect(await ui!.onOpen!()).toBe(false);
  });
  const control = async (onClose: () => Promise<boolean>) => {
    await show(<PairWindowControl now={0} ui={{ cards: [], recent: [], window: { open: true, closesAtMs: 60_000, pending: 0 }, offline: false, onAnswer: async () => 'ok', onClose }} />);
    await press(t('pair-window-close'));
  };
  it('the switch says so', async () => {
    await control(async () => { throw LOST[0]![1]; });
    expect(alert()).toBe(t('pair-window-uncertain'));
  });
  it('the switch keeps its words for a refusal', async () => {
    await control(async () => false);
    expect(alert()).toBe(t('pair-window-failed'));
  });
});
