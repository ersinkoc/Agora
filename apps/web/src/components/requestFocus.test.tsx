// @vitest-environment jsdom
// t-16991: a request answered with the keyboard goes, and the next card takes the focus, never one of its answers.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { galleryPairing } from '../fixtures';
import { setLanguage } from '../i18n';
import { ATTENTION_DWELL_MS } from '../net/attention';
import type { ApprovalModel } from '../net/view';
import { Details } from './Inspector';
import type { PairingUi } from './Pairing';

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.useFakeTimers();
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); vi.unstubAllGlobals(); });

const ask = (id: string): ApprovalModel => ({ id: `n1/${id}`, localId: id, node: 'n1', agentId: 'n1/a', agentName: 'worker', action: 'Run', detail: `make ${id}`, expiresAtMs: 9e12 }) as unknown as ApprovalModel;
const resolve = vi.fn();
const draw = (approvals: ApprovalModel[], pairing?: PairingUi) => act(() => root.render(<main><h1>Needs you</h1><button type="button">Elsewhere</button>
  <Details tab="needs" attention={[]} approvals={approvals} changed={[]} boards={[]} messages={[]} onOpen={() => {}} onResolve={resolve} pairing={pairing} /></main>));
const dwell = () => act(async () => { await vi.advanceTimersByTimeAsync(ATTENTION_DWELL_MS + 10); });
const cards = () => [...host.querySelectorAll<HTMLElement>('.approval-req, .pair-card')];
const button = (text: string, within: ParentNode = host) => [...within.querySelectorAll('button')].find((b) => b.textContent === text)!;
const settle = () => act(async () => { await Promise.resolve(); });
const at = () => document.activeElement as HTMLElement;

it('the next card takes the focus, then the one before it, then the title', async () => {
  draw([ask('a'), ask('b'), ask('c')]);
  await dwell();
  act(() => button('Allow', cards()[1]).focus());
  draw([ask('a'), ask('c')]);
  await settle();
  expect(at()).toBe(cards()[1]);
  draw([ask('a')]);
  await settle();
  expect(at()).toBe(cards()[0]);
  draw([]);
  await settle();
  expect(at().tagName).toBe('H1');
});

it('a button that loses the focus before its card goes still hands it on, but not after a press of the pointer', async () => {
  for (const pointer of [false, true]) for (const off of [false, true]) {
    draw([ask('a'), ask('b')]);
    await dwell();
    const allow = button('Allow', cards()[0]);
    act(() => allow.focus());
    if (pointer) act(() => { document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })); });
    // Switched off, or taken away and put back, with the card still there and not drawn again.
    act(() => { allow.disabled = off; allow.blur(); });
    expect(at()).toBe(document.body);
    draw([ask('b')]);
    await settle();
    expect(at()).toBe(pointer ? document.body : cards()[0]);
    act(() => at().blur());
    draw([]);
    await settle();
  }
});

it('a page that takes the place of the page whose title has the focus gives its own title, unless the person moved on', async () => {
  const page = (key: string, title: string, asks: ApprovalModel[]) => act(() => root.render(<main><button type="button">Elsewhere</button><div key={key}><h1>{title}</h1>
    <Details tab="needs" attention={[]} approvals={asks} changed={[]} boards={[]} messages={[]} onOpen={() => {}} onResolve={resolve} /></div></main>));
  const lastAnswered = async () => {
    page('asks', 'One agent needs you', [ask('a')]);
    await dwell();
    act(() => button('Allow', cards()[0]).focus());
    page('asks', 'One agent needs you', []);
    await settle();
    expect(at().textContent).toBe('One agent needs you');
  };
  await lastAnswered();
  page('calm', 'Home', []);
  await settle();
  expect(at().textContent).toBe('Home');
  await lastAnswered();
  act(() => button('Elsewhere').focus());
  page('calm', 'Home', []);
  await settle();
  expect(at()).toBe(button('Elsewhere'));
  // A press on an empty spot takes the focus to nothing.
  await lastAnswered();
  act(() => { document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })); at().blur(); });
  page('calm', 'Home', []);
  await settle();
  expect(at()).toBe(document.body);
});

it('a press out of habit answers nothing, and the card is no stop of its own once left', async () => {
  resolve.mockClear();
  draw([ask('a'), ask('b')]);
  await dwell();
  act(() => { button('Allow', cards()[0]).focus(); button('Allow', cards()[0]).click(); });
  expect(resolve).toHaveBeenCalledTimes(1);
  draw([ask('b')]);
  await dwell();
  const card = at();
  expect(card).toBe(cards()[0]);
  for (const key of ['Enter', ' ']) act(() => { card.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })); });
  expect(resolve).toHaveBeenCalledTimes(1);
  act(() => button('Elsewhere').focus());
  expect(card.hasAttribute('tabindex')).toBe(false);
});

it('the card keeps the focus while the person looks at another window', async () => {
  draw([ask('a'), ask('b')]);
  await dwell();
  act(() => button('Allow', cards()[0]).focus());
  draw([ask('b')]);
  await settle();
  const card = cards()[0]!;
  expect(at()).toBe(card);
  // The window losing the focus is a blur too, with the card still the active element.
  const away = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
  act(() => { card.dispatchEvent(new FocusEvent('blur')); });
  expect(card.hasAttribute('tabindex')).toBe(true);
  away.mockRestore();
  act(() => button('Elsewhere').focus());
  expect(card.hasAttribute('tabindex')).toBe(false);
});

it('takes no focus from a person who types elsewhere', async () => {
  const field = document.createElement('textarea');
  draw([ask('a'), ask('b')]);
  await dwell();
  host.querySelector('main')!.append(field);
  act(() => { button('Allow', cards()[0]).focus(); button('Allow', cards()[0]).click(); field.focus(); });
  draw([ask('b')]);
  await dwell();
  expect(at()).toBe(field);
  draw([]);
  await dwell();
  expect(at()).toBe(field);
});

it('moves nothing when the focus was elsewhere, or came with the pointer', async () => {
  draw([ask('a'), ask('b')]);
  await dwell();
  act(() => button('Elsewhere').focus());
  draw([ask('b')]);
  await settle();
  expect(at()).toBe(button('Elsewhere'));
  const allow = button('Allow', cards()[0]);
  vi.spyOn(allow, 'matches').mockImplementation((s) => s !== ':focus-visible' && Element.prototype.matches.call(allow, s));
  act(() => allow.focus());
  draw([]);
  await settle();
  expect(at()).toBe(document.body);
});

it('a join keeps the focus on its card through its steps, never on the yes', async () => {
  const onAnswer = vi.fn<PairingUi['onAnswer']>(async () => 'ok');
  const pairing = { ...galleryPairing, onAnswer, cards: galleryPairing.cards.slice(0, 1).map((c) => ({ ...c, expiresMs: 9e12 })) } satisfies PairingUi;
  draw([ask('b')], pairing);
  await dwell();
  const join = cards()[0];
  const open = button('Numbers match…', join);
  act(() => open.focus());
  act(() => open.click());
  expect(at()).toBe(join);
  await dwell();
  act(() => button('Yes, they match', join).focus());
  await act(async () => { button('Yes, they match', join).click(); });
  expect(onAnswer).toHaveBeenCalledTimes(1);
  expect(at()).toBe(join);
  draw([ask('b')], { ...pairing, cards: [] });
  await settle();
  expect(at()).toBe(cards()[0]);
  expect(at().classList.contains('approval-req')).toBe(true);
});
