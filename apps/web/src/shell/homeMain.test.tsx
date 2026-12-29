// @vitest-environment jsdom
// t-11053 (ADR-0024 Amendment C): Home holds the queue the Needs you place had. t-4271 (the t-4232 gap audit, item 5): the main area draws the chosen request whole (the full density, the agent's full text
// open, "Allow always" where offered), and opens on the first request when none is chosen, as Board opens on a project. It is display
// only, so these pin that the answer rules hold there as on every surface (T44): the dwell, again whenever another request is shown;
// one answer, held across the window (the right sidebar's card and this share the window's holds); no answers in a viewer's window, none
// while the link is down; and choosing a row never puts the focus on Allow.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoStartApproval, galleryPairing } from '../fixtures';
import type { PairingUi } from '../components/Pairing';
import { GiveNotices, type GiveNoticeModel } from '../components/GiveRefusedCard';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import { ATTENTION_DWELL_MS, attentionPrefs } from '../net/attention';
import type { ApprovalModel, MachineModel } from '../net/view';
import { ApprovalCard } from '../components/ApprovalCard';
import { AnswerHoldsProvider } from '../components/useAnswerGuard';
import { FlowEnds } from '../components/FlowEndCard';
import type { FlowEnd } from '../net/flowEnds';
import { SideShownContext } from './sideShown';
import { PLACES } from './places';
import { HOME_NEEDS_ALL, homeNeedsItem, needsQueue } from '../net/homeQueue';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  attentionPrefs.reset();
  vi.spyOn(document, 'hasFocus').mockImplementation(() => true);
  vi.useFakeTimers();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const amber = demoAgents.find((a) => a.id === 'a1');
const ask = (over: Partial<ApprovalModel> = {}): ApprovalModel =>
  ({ id: 'n1/p1', node: 'n1', localId: 'p1', agentId: 'a1', agentName: 'claude · amber', machineName: 'laptop', action: 'run_command', detail: 'cargo test -p agora-hub', expiresAtMs: 2_000, ...over });
const later = ask({ id: 'n1/p2', localId: 'p2', action: 'Edit src/auth.rs', detail: '+12 −3', expiresAtMs: 9_000 });
// An edit's input as the agent sent it: the card names the file, and the whole input (its old and new text) is the full request.
const edit = JSON.stringify({ file_path: 'src/auth.rs', old_string: 'let token = req.header("x-token")?;', new_string: 'let token = req.cookie("session")?;' });

type Go = PlaceProps['nav']['go'];
type Draw = { item?: string; approvals?: ApprovalModel[]; link?: PanelState['link']; resolve?: HostActions['resolve'] | null; go?: Go & ReturnType<typeof vi.fn<Go>>; extra?: React.ReactNode; fleet?: PanelState['fleet']; pairing?: PairingUi; notice?: string; flowEnds?: number; gives?: GiveNoticeModel[] };
const draw = ({ item, approvals = [ask(), later], link = 'live', resolve, go = vi.fn<Go>(), extra, fleet = demoAgents, pairing, notice, flowEnds, gives = [] }: Draw = {}) => {
  const state: PanelState = { fleet, machines: demoMachines as MachineModel[], approvals, attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link, notice, flowEnds };
  const actions = { openAgent: () => {}, pairing, ...(resolve === null ? {} : { resolve: resolve ?? vi.fn(() => true) }) } as unknown as HostActions;
  const props: PlaceProps = { state, sources: {}, actions, nav: { place: 'home', item: item === undefined || item === 'overview' ? item : item === 'all' ? HOME_NEEDS_ALL : homeNeedsItem(item), go }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<GiveNotices.Provider value={{ notices: gives, onDismiss: () => {} }}><AnswerHoldsProvider listed={approvals.map((x) => x.id)}><Shell places={PLACES} props={props} start={null} end={null} />{extra}</AnswerHoldsProvider></GiveNotices.Provider>));
  return { go, actions };
};
const main = () => host.querySelector('main') as HTMLElement;
const button = (text: string, within: ParentNode = main()) => [...within.querySelectorAll('button')].find((b) => b.textContent === text) as HTMLButtonElement | undefined;
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

describe('Home’s main area, a request', () => {
  // t-16411 (the new look, slice 6): with nothing chosen Home is the page of every request as a card, the one that runs out first first;
  // it no longer opens one by itself. A card's Review opens the request whole (needs/<key>), as before.
  it('shows every request as a card, the one that expires first first, and opens one whole only when it is chosen', () => {
    const { go } = draw({ approvals: [later, ask()] });
    expect(go).not.toHaveBeenCalled();
    const cards = [...main().querySelectorAll('[data-home-ask-cards] .approval-req')];
    expect(cards.map((c) => c.querySelector('.approval-req__ask')?.textContent)).toEqual(['claude · amber wants to run a command', 'claude · amber wants to change a file']);
    expect(main().querySelector('[data-needs-page]')).toBeNull();
    draw({ item: 'n1/p1', approvals: [later, ask()] });
    const page = main().querySelector('[data-needs-page]');
    expect(page?.querySelector('h2')?.textContent).toBe('claude · amber wants to run a command');
    expect(page?.textContent).toContain('cargo test -p agora-hub');
    expect([...main().querySelectorAll('button')].map((b) => b.textContent)).toEqual(expect.arrayContaining(['Deny', 'Allow']));
  });

  it('puts a request with no deadline after the ones that expire, so it is never the first card', () => {
    const open = ask({ id: 'n1/p3', localId: 'p3', expiresAtMs: 0, detail: 'make lint' });
    expect(needsQueue([open, later, ask()], []).map((x) => x.key)).toEqual(['n1/p1', 'n1/p2', 'n1/p3']);
    draw({ approvals: [open, later] });
    const cards = [...main().querySelectorAll('[data-home-ask-cards] .approval-req')];
    expect(cards.map((c) => c.textContent?.includes('make lint'))).toEqual([false, true]);
  });

  it('shows the chosen one, with the agent’s full text open, not one click away', () => {
    draw({ item: 'n1/p2' });
    expect(main().textContent).toContain('wants to change a file');
    // An input that is not one edit tool's whole shape (here a key no edit tool sends) is shown as it came, open.
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'Edit', detail: JSON.stringify({ ...JSON.parse(edit), note: 'and b.rs' }) }] });
    const full = main().querySelector('details');
    expect(full?.hasAttribute('open')).toBe(true);
    expect(full?.textContent).toContain('new_string');
    expect(full?.textContent).toContain('and b.rs');
    expect(main().querySelector('[data-edit-diff]')).toBeNull();
  });

  // t-4362 (a), the round 3 close audit's gap 7: the frame shows the change itself (the file and its lines) above the answers.
  it('draws an edit as the lines it removes and adds, from its own input, with the input as it came one click away', () => {
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'Edit', detail: edit }] });
    const diff = main().querySelector('[data-edit-diff]');
    expect(diff?.querySelector('figcaption')?.textContent).toContain('src/auth.rs');
    expect(diff?.textContent).toContain('1 line added, 1 removed');
    const lines = [...(diff?.querySelectorAll('[data-line]') ?? [])].map((l) => `${l.getAttribute('data-line')} ${l.lastElementChild?.textContent}`);
    expect(lines).toEqual(['del let token = req.header("x-token")?;', 'add let token = req.cookie("session")?;']);
    const full = main().querySelector('details');
    expect(full?.hasAttribute('open')).toBe(false);
    expect(full?.textContent).toContain('new_string');
    // Above the answers, inside the card the answers belong to.
    const card = main().querySelector('[data-needs-card]') as HTMLElement;
    expect(card.contains(diff as Node)).toBe(true);
    expect(diff?.compareDocumentPosition(button('Allow') as Node)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('draws no lines for a cut input, for a request that is not an edit, or anywhere but the main area', () => {
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'Edit', detail: `${edit.slice(0, 40)}\u2026` }] });
    expect(main().querySelector('[data-edit-diff]')).toBeNull();
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'run_command', detail: edit }] });
    expect(main().querySelector('[data-edit-diff]')).toBeNull();
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'Edit', detail: edit }],
      extra: <ApprovalCard approval={{ ...later, action: 'Edit', detail: edit }} onResolve={() => true} /> });
    expect(host.querySelectorAll('[data-edit-diff]')).toHaveLength(1);
  });

  // t-4418 (R5-1, the round 4 close audit's gap 1): the chosen request is the page, not a card in the middle of it. The ask is its title,
  // with who and where and how long ago it asked beside it; under it one card across the width holds the change (an edit's file and
  // lines), the input as it came one click away, and the answers at its foot. The kind and the file are said once.
  it('is the page: the ask as its title with where and when, then one card across the width with the change and the answers', () => {
    const now = Date.now();
    draw({ item: 'n1/p2', approvals: [ask(), { ...later, action: 'Edit', detail: edit, requestedAtMs: now - 8 * 60_000, expiresAtMs: 0 }] });
    const page = main().querySelector('[data-needs-page]') as HTMLElement;
    expect(page.querySelector('h2')?.textContent).toBe('claude · amber wants to change a file');
    expect(page.querySelector('[data-needs-facts]')?.textContent).toBe(`laptop · ${amber?.project} · asked 8 min ago`);
    // Across the main area, not in a narrow column; no request frame (callout) inside it.
    expect(main().querySelector('.max-w-3xl')).toBeNull();
    expect(page.querySelector('.approval-req')).toBeNull();
    const card = page.querySelector('[data-needs-card]') as HTMLElement;
    // The kind is the title's and the file the diff's: no "Edit · src/auth.rs" chip, the file named once outside the closed input.
    expect(card.querySelector('.approval-req__cmd')).toBeNull();
    const shown = card.cloneNode(true) as HTMLElement;
    shown.querySelectorAll('details').forEach((d) => d.remove());
    expect(shown.textContent?.split('src/auth.rs').length).toBe(2);
    // The answers right after the change; t-4478 (R6-4): with lines drawn, the input as it came is the card's foot, under the answers.
    const answers = card.querySelector('[data-needs-answers]') as HTMLElement;
    expect([...answers.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Deny', 'Allow']);
    const diff = card.querySelector('[data-edit-diff]') as HTMLElement;
    expect(diff.compareDocumentPosition(answers)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    const foot = card.querySelector('[data-needs-foot]') as HTMLElement;
    expect(foot.querySelector('details')?.open).toBe(false);
    expect(answers.compareDocumentPosition(foot)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(foot.parentElement).toBe(card);
  });

  it('keeps the input open above the answers when no lines were drawn, and draws no empty foot', () => {
    draw({ item: 'n1/p1' });
    const card = main().querySelector('[data-needs-card]') as HTMLElement;
    expect(card.querySelector('[data-needs-foot]')).toBeNull();
    const answers = card.querySelector('[data-needs-answers]') as HTMLElement;
    const input = card.querySelector('details');
    if (input) {
      expect(input.open).toBe(true);
      expect(input.compareDocumentPosition(answers)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    }
  });

  it('says how long is left beside when it asked, and keeps a command whole in the card', () => {
    const now = Date.now();
    draw({ item: 'n1/p1', approvals: [ask({ requestedAtMs: now - 3 * 60_000, expiresAtMs: now + 2 * 60_000 }), later] });
    expect(main().querySelector('[data-needs-facts]')?.textContent).toBe(`laptop · ${amber?.project} · asked 3 min ago · 2 min left`);
    expect(main().querySelector('[data-needs-card] .approval-req__cmd')?.textContent).toBe('run_command · cargo test -p agora-hub');
  });

  it('names the machine first on a list row, so a narrow list cuts the request’s words, not where it runs (t-5394)', () => {
    draw();
    // The two requests lead the list (the agents that wait without one and the Overview follow).
    const lines = [...host.querySelectorAll('[data-home-queue] .kit-row__sub')].map((x) => x.textContent).slice(0, 2);
    expect(lines.length).toBe(2);
    for (const line of lines) expect(line).toMatch(/^laptop · \S/);
  });

  it('names the asking agent’s machine and project beside the title', () => {
    draw({ item: 'n1/p2' });
    expect(main().querySelector('[data-needs-facts]')?.textContent).toBe(`laptop · ${amber?.project}`);
  });

  it('offers Allow always only where the request does', () => {
    draw({ item: 'n1/p1' });
    expect(button('Allow always')).toBeUndefined();
    draw({ item: 'n1/p1', approvals: [ask({ always: { label: 'cargo test' } as ApprovalModel['always'] }), later] });
    expect(main().textContent).toContain('Allow always');
  });

  it('keeps Allow off for the dwell, and again whenever another request is shown', async () => {
    const resolve = vi.fn(() => true);
    draw({ item: 'n1/p1', resolve });
    act(() => button('Allow')!.click());
    expect(resolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    expect(button('Allow')!.getAttribute('aria-disabled')).toBeNull();
    draw({ item: 'n1/p2', resolve });
    expect(button('Allow')!.getAttribute('aria-disabled')).toBe('true');
    act(() => button('Allow')!.click());
    expect(resolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow')!.click());
    act(() => button('Allow')?.click());
    expect(resolve).toHaveBeenCalledTimes(1);
    expect(resolve).toHaveBeenCalledWith(later, true, undefined, undefined);
  });

  it('holds a request answered in the right sidebar, as one answer for the window', async () => {
    const resolve = vi.fn(() => new Promise<boolean>(() => {}));
    const side = <div data-side><ApprovalCard approval={ask()} agent={amber} onResolve={() => resolve()} /></div>;
    draw({ item: 'n1/p1', resolve, extra: side });
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', host.querySelector('[data-side]') as HTMLElement)!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
    act(() => button('Allow')!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
    expect(button('Allow')!.getAttribute('aria-disabled')).toBe('true');
  });

  it('has no answers in a viewer’s window, and none while the link is down', async () => {
    draw({ item: 'n1/p1', resolve: null });
    expect(main().textContent).toContain('cargo test -p agora-hub');
    expect(button('Allow')).toBeUndefined();
    const resolve = vi.fn(() => true);
    draw({ item: 'n1/p1', resolve, link: 'offline' });
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow')?.click());
    expect(resolve).not.toHaveBeenCalled();
  });

  it('never puts the focus on Allow when a request is shown', () => {
    draw({ item: 'n1/p1' });
    draw({ item: 'n1/p2' });
    expect(document.activeElement?.textContent).not.toBe('Allow');
  });

  it('draws a start as Review draws it, all it asks for before Allow', () => {
    draw({ item: 'demo/2', approvals: [demoStartApproval as unknown as ApprovalModel] });
    expect(main().querySelector('[data-density="full"]')?.textContent).toContain('asks to start');
    expect(main().querySelector('[data-review-dialog]')).toBeNull();
  });

  // t-4362 (a): the second area's rows carry the asking agent's avatar and the needs dot, after how long each waited.
  it('draws each row with the agent’s avatar and the needs dot, the bell only for an agent the window does not know', () => {
    draw({ approvals: [ask(), { ...later, agentId: 'gone', agentName: 'codex · rose' }] });
    const rows = [...host.querySelectorAll('aside .shell-list > *')].filter((r) => r.textContent?.includes('wants to'));
    expect(rows).toHaveLength(2);
    expect(rows[0]?.querySelector('.kit-avatar')).not.toBeNull();
    expect(rows.map((r) => !!r.querySelector('.shell-dot--needs'))).toEqual([true, true]);
    expect(rows[1]?.querySelector('.kit-avatar')).toBeNull();
    expect(rows[1]?.textContent).toContain('codex · rose');
  });

  it('opens the Overview when nothing waits, without writing it as a choice, and the page of requests when one comes', () => {
    // Nothing waits: no request, and no agent waiting in its terminal (an agent that waits is a card on the page of requests too).
    const fleet = demoAgents.map((a) => (a.state === 'needs-you' ? { ...a, state: 'idle' as const } : a));
    const { go } = draw({ approvals: [], fleet });
    expect(go).not.toHaveBeenCalled();
    expect(main().querySelector('[data-home-head]')).not.toBeNull();
    expect(draw({ approvals: [ask()], fleet }).go).not.toHaveBeenCalled();
    expect(main().querySelector('[data-home-asks]')).not.toBeNull();
    // The Overview the person chose stays, and a request that was answered gives way to Home alone.
    expect(draw({ item: 'overview' }).go).not.toHaveBeenCalled();
    expect(draw({ item: 'gone', approvals: [] }).go).toHaveBeenCalledWith('home', undefined, true);
  });

  it('keeps a request named in the address until the hub’s lists have come: a reload or a copied link opens it, not the first', () => {
    // A reload of #/home/needs/n1/p2 draws before the snapshot: nothing is listed yet, and the address must stay.
    const go = vi.fn<Go>();
    draw({ item: 'n1/p2', approvals: [], link: 'connecting', go });
    expect(go).not.toHaveBeenCalled();
    // The lists come with the link: the named request opens, though n1/p1 runs out first.
    draw({ item: 'n1/p2', approvals: [ask(), later], link: 'live', go });
    expect(go).not.toHaveBeenCalled();
    expect(main().querySelector('[data-needs-page]')?.textContent).toContain('+12 −3');
  });
});

// t-15686: a flow's end is in Home's list; with the list folded it stands in the main area, whatever that shows, and never in both.
describe('a flow that ends, on Home', () => {
  const end: FlowEnd = { key: 'e', at: 'demo-login', sha: 'aa', projectId: 'demo-login', name: 'bugs', over: false, endsAtMs: 9, sinceMs: 0, tasks: 1 };
  const home = PLACES.find((x) => x.id === 'home')!;
  const { Main, Second } = home as { Main: React.ComponentType<PlaceProps>; Second: React.ComponentType<PlaceProps> };
  it.each([['a request', homeNeedsItem('n1/p1'), true], ['the Overview', 'overview', true], ['a request', homeNeedsItem('n1/p1'), false], ['the Overview', 'overview', false]])('beside %s (%s), list shown: %s', (_, item, listed) => {
    const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [ask()], attention: [], changed: [], flowEnds: 1, messages: [], boards: [], projects: [], now: 0, link: 'live' };
    const props = { state, sources: {}, actions: { openAgent: () => {} }, nav: { place: 'home', item, go: vi.fn() }, host: {} } as unknown as PlaceProps;
    act(() => root.render(<AnswerHoldsProvider listed={['n1/p1']}><FlowEnds.Provider value={{ ends: [end], onOpen: () => {} }}><SideShownContext.Provider value={listed}>
      {listed && <Second {...props} />}<div data-main=""><Main {...props} /></div></SideShownContext.Provider></FlowEnds.Provider></AnswerHoldsProvider>));
    expect(host.querySelectorAll('[data-flow-end]')).toHaveLength(1);
    expect(host.querySelectorAll('[data-main] [data-flow-end]')).toHaveLength(listed ? 0 : 1);
  });
});

// t-16411 (the new look, slice 6): Home with something waiting is one page of cards. Its title counts the agents that wait (a machine
// asking to join and a flow at its end are named beside it), and the cards share one answer guard: a card that moves under the pointer,
// because one was answered or the page itself came, restarts every card's dwell (T44).
describe('Home, the page of every request', () => {
  const waits = demoAgents.map((a) => (a.id === 'a1' ? { ...a, state: 'needs-you' as const } : a.state === 'needs-you' ? { ...a, state: 'idle' as const } : a));
  const calm = demoAgents.map((a) => (a.state === 'needs-you' ? { ...a, state: 'idle' as const } : a));
  const other = ask({ id: 'n1/p3', localId: 'p3', detail: 'make lint', expiresAtMs: 5_000 });
  const title = () => main().querySelector('[data-home-asks] h1')?.textContent;
  const facts = () => main().querySelector('.home-asks__facts')?.textContent ?? '';
  const cards = () => [...main().querySelectorAll<HTMLElement>('[data-home-ask-cards] .approval-req')];

  for (const [page, item] of [['Home', undefined], ['All', 'all']] as const) {
    it(page + ' holds a join answer when a request above it goes away', async () => {
      vi.setSystemTime(0);
      const onAnswer = vi.fn<PairingUi['onAnswer']>(async () => 'ok');
      const pairing = { ...galleryPairing, onAnswer, cards: galleryPairing.cards.map(c => ({ ...c, expiresMs: 8_000 })) };
      const show = (approvals: ApprovalModel[]) => draw({ item, approvals, pairing, fleet: waits });
      const join = () => main().querySelector<HTMLElement>('.pair-card')!;
      const deny = () => button('Deny', join())!;
      show([ask(), later]);
      const first = join();
      await wait(ATTENTION_DWELL_MS + 10);
      expect(deny().disabled).toBe(false);
      show([later]);
      expect(join()).toBe(first);
      act(() => deny().click());
      expect(onAnswer).not.toHaveBeenCalled();
      act(() => button('Numbers match…', join())!.click());
      expect(button('Yes, they match', join())).toBeUndefined();
      await wait(ATTENTION_DWELL_MS - 1);
      act(() => deny().click());
      expect(onAnswer).not.toHaveBeenCalled();
      await wait(1);
      act(() => deny().click());
      await wait(0);
      expect(onAnswer).toHaveBeenCalledTimes(1);
      expect(onAnswer.mock.calls[0]?.[1]).toBe(false);
    });

    for (const cause of ['expiry', 'name taken']) it(page + ' holds an answer after the join above changes height on ' + cause, async () => {
      vi.setSystemTime(0);
      // jsdom has no layout. Report the two sizes when Replace appears or goes away.
      const heights = new Map<Element, (height: number) => void>();
      vi.stubGlobal('ResizeObserver', class {
        notify: ResizeObserverCallback;
        constructor(notify: ResizeObserverCallback) { this.notify = notify; }
        observe(el: Element) {
          heights.set(el, height => this.notify([{ target: el, borderBoxSize: [{ blockSize: height }] } as unknown as ResizeObserverEntry], this));
        }
        unobserve(el: Element) { heights.delete(el); }
        disconnect() { heights.clear(); }
      });
      try {
        const resolve = vi.fn(() => true);
        const show = (nameTaken: boolean) => draw({ item, resolve, fleet: waits, approvals: [later], pairing: {
          ...galleryPairing, cards: galleryPairing.cards.map(c => ({ ...c, expiresMs: 2_000, nameTaken })),
        } });
        const expiry = cause === 'expiry';
        show(expiry);
        const pair = main().querySelector('.pair-card')!;
        const box = () => !!pair.querySelector('input[type=checkbox]');
        const size = () => act(() => { heights.get(pair)?.(box() ? 200 : 150); });
        expect(box()).toBe(expiry);
        await wait(1_000);
        size();
        size();
        expect(button('Allow')!.hasAttribute('aria-disabled')).toBe(false);
        if (expiry) await wait(1_000);
        else show(true);
        expect(box()).toBe(!expiry);
        size();
        act(() => button('Allow')!.click());
        expect(resolve).not.toHaveBeenCalled();
        await wait(ATTENTION_DWELL_MS + 10);
        act(() => button('Allow')!.click());
        expect(resolve).toHaveBeenCalledTimes(1);
      } finally { vi.unstubAllGlobals(); }
    });
  }


  it('keeps joining machines and requests in the same expiry order as the side list', async () => {
    const resolve = vi.fn(() => true);
    vi.setSystemTime(0);
    const approvals = [other, ask()];
    const pairing = (expiresMs: number): PairingUi => ({
      ...galleryPairing, cards: galleryPairing.cards.map(c => ({ ...c, expiresMs })),
    });
    const check = (expected: string[]) => {
      const side = [...host.querySelectorAll('[data-home-queue] .kit-row__label')].slice(0, 3)
        .map(row => row.textContent?.includes('desk') ? 'machine' : 'request');
      const grid = [...main().querySelectorAll('[data-home-ask-cards] > *')]
        .map(card => card.matches('.pair-card') ? 'machine' : 'request');
      expect(side).toEqual(expected);
      expect(grid).toEqual(side);
    };
    draw({ approvals, fleet: waits, pairing: pairing(3_000), resolve });
    check(['request', 'machine', 'request']);
    await wait(ATTENTION_DWELL_MS + 10);
    expect(button('Allow', cards()[0])!.hasAttribute('aria-disabled')).toBe(false);
    // Only the join moves. The two requests retain their own relative order.
    draw({ approvals, fleet: waits, pairing: pairing(1_000), resolve });
    check(['machine', 'request', 'request']);
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  it('counts one agent with two requests as one, and names a machine that wants to join beside it, not in the count', () => {
    draw({ approvals: [ask(), other], fleet: waits, pairing: galleryPairing });
    expect(cards()).toHaveLength(2);
    expect(title()).toBe('One agent needs you');
    expect(facts()).toContain('1 machine wants to join');
  });

  it('names what waits when no agent does: a machine that wants to join', () => {
    draw({ approvals: [], fleet: calm, pairing: galleryPairing });
    expect(title()).toBe('1 machine wants to join');
    expect(facts()).not.toContain('wants to join');
    act(() => setLanguage('tr'));
    try { draw({ approvals: [], fleet: calm, pairing: galleryPairing }); expect(title()).toBe('1 makine katılmak istiyor'); } finally { act(() => setLanguage('en')); }
  });

  it('restarts the dwell on the cards left when one is answered and goes, so a second quick press never lands on a card that moved', async () => {
    const resolve = vi.fn(() => true);
    draw({ approvals: [ask(), other], fleet: waits, resolve });
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
    // The answered request leaves the lists: the other card moves up under the pointer.
    draw({ approvals: [other], fleet: waits, resolve });
    expect(cards()).toHaveLength(1);
    expect(button('Allow', cards()[0])!.getAttribute('aria-disabled')).toBe('true');
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).toHaveBeenCalledTimes(2);
    expect(resolve).toHaveBeenLastCalledWith(other, true, undefined, undefined);
  });

  it('holds a press when the page itself comes under the person reading the calm Home', async () => {
    const resolve = vi.fn(() => true);
    draw({ approvals: [], fleet: calm, resolve });
    expect(main().querySelector('[data-home-head]')).not.toBeNull();
    await wait(ATTENTION_DWELL_MS + 10);
    draw({ approvals: [ask()], fleet: waits, resolve });
    expect(main().querySelector('[data-home-asks]')).not.toBeNull();
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).not.toHaveBeenCalled();
    await wait(ATTENTION_DWELL_MS + 10);
    act(() => button('Allow', cards()[0])!.click());
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  // On this page and on "All" alike: what comes above the cards moves them, so a press on its way lands on nothing.
  const give = { key: 'g1', refusal: { code: 'agent.not_found' }, agent: 'claude · rose', machine: 'Laptop', task: 't-1' } as unknown as GiveNoticeModel;
  for (const [page, item] of [['Home', undefined], ['All', 'all']] as const) for (const [what, more] of [
    ['the window’s notice', { notice: 'Something went wrong' }], ['a refused give', { gives: [give] }], ['a flow at its end', { flowEnds: 1 }]] as const) {
    if (item && what === 'a flow at its end') continue; // "All" names no flow above its cards.
    it(`${page}: ${what} that comes above the cards restarts their dwell`, async () => {
      const resolve = vi.fn(() => true);
      const shown = { item, approvals: [ask(), other], fleet: waits, resolve };
      draw(shown);
      await wait(ATTENTION_DWELL_MS + 10);
      draw({ ...shown, ...more, gives: 'gives' in more ? [...more.gives] : [] });
      act(() => button('Allow')!.click());
      expect(resolve).not.toHaveBeenCalled();
      await wait(ATTENTION_DWELL_MS + 10);
      act(() => button('Allow')!.click());
      expect(resolve).toHaveBeenCalledTimes(1);
    });
  }

  it('counts working as the status bar does: an agent on an offline machine is not working', () => {
    const fleet = waits.map((a, i) => (a.state === 'working' && i === waits.findIndex((b) => b.state === 'working') ? { ...a, away: true } : a));
    const live = fleet.filter((a) => a.state === 'working' && !a.closed);
    const working = live.filter((a) => !a.away).length;
    const away = live.filter((a) => a.away).length;
    expect(away).toBeGreaterThan(0);
    draw({ approvals: [ask()], fleet });
    const jump = main().querySelector<HTMLAnchorElement>('.home-asks__working');
    expect(jump?.textContent).toBe(`${working} working · ${away} away`);
  });

  it('jumps to Working now at once and gives its head the focus', () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    draw({ approvals: [ask()], fleet: waits });
    act(() => main().querySelector<HTMLAnchorElement>('.home-asks__working')!.click());
    const head = main().querySelector('#home-working .home-working');
    expect(document.activeElement).toBe(head);
    expect(scroll).toHaveBeenCalledWith({ block: 'start', behavior: 'instant' });
  });
});
