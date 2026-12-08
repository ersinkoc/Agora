// @vitest-environment jsdom
// t-4271 (the t-4232 gap audit, item 5): Needs you's main area draws the chosen request whole (the full density, the agent's full text
// open, "Allow always" where offered), and opens on the first request when none is chosen, as Board opens on a project. It is display
// only, so these pin that the answer rules hold there as on every surface (T44): the dwell, again whenever another request is shown;
// one answer, held across the window (the right sidebar's card and this share the window's holds); no answers in a viewer's window, none
// while the link is down; and choosing a row never puts the focus on Allow.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines, demoStartApproval } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import { ATTENTION_DWELL_MS, attentionPrefs } from '../net/attention';
import type { ApprovalModel, MachineModel } from '../net/view';
import { ApprovalCard } from '../components/ApprovalCard';
import { AnswerHoldsProvider } from '../components/useAnswerGuard';
import { PLACES, needsOrder } from './places';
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
type Draw = { item?: string; approvals?: ApprovalModel[]; link?: PanelState['link']; resolve?: HostActions['resolve'] | null; go?: Go & ReturnType<typeof vi.fn<Go>>; extra?: React.ReactNode };
const draw = ({ item, approvals = [ask(), later], link = 'live', resolve, go = vi.fn<Go>(), extra }: Draw = {}) => {
  const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals, attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link };
  const actions = { openAgent: () => {}, ...(resolve === null ? {} : { resolve: resolve ?? vi.fn(() => true) }) } as unknown as HostActions;
  const props: PlaceProps = { state, sources: {}, actions, nav: { place: 'needs', item, go }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<AnswerHoldsProvider listed={approvals.map((x) => x.id)}><Shell places={PLACES} props={props} start={null} end={null} />{extra}</AnswerHoldsProvider>));
  return { go, actions };
};
const main = () => host.querySelector('main') as HTMLElement;
const button = (text: string, within: ParentNode = main()) => [...within.querySelectorAll('button')].find((b) => b.textContent === text) as HTMLButtonElement | undefined;
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

describe('Needs you’s main area', () => {
  it('opens on the request that expires first, whole, and names it in the crumb', () => {
    const { go } = draw({ approvals: [later, ask()] });
    expect(go).toHaveBeenCalledWith('needs', 'n1/p1');
    const card = main().querySelector('[data-density="full"]');
    expect(card?.textContent).toContain('claude · amber wants to run a command');
    expect(card?.textContent).toContain('cargo test -p agora-hub');
    expect([...main().querySelectorAll('button')].map((b) => b.textContent)).toEqual(expect.arrayContaining(['Deny', 'Allow']));
  });

  it('puts a request with no deadline after the ones that expire, so it never opens first', () => {
    const open = ask({ id: 'n1/p3', localId: 'p3', expiresAtMs: 0 });
    expect(needsOrder({ approvals: [open, later, ask()] }).map((x) => x.id)).toEqual(['n1/p1', 'n1/p2', 'n1/p3']);
    const { go } = draw({ approvals: [open, later] });
    expect(go).toHaveBeenCalledWith('needs', 'n1/p2');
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
    const card = main().querySelector('[data-density="full"]') as HTMLElement;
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

  it('names the asking agent’s machine and project beside the title', () => {
    draw({ item: 'n1/p2' });
    expect(main().querySelector('.approval-req__where')?.textContent).toBe(`laptop · ${amber?.project}`);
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

  it('keeps the calm line when nothing waits', () => {
    const { go } = draw({ approvals: [] });
    expect(go).not.toHaveBeenCalled();
    expect(main().textContent).toContain('All calm');
  });
});
