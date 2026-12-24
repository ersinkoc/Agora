// @vitest-environment jsdom
// F518993: Set up a flow over a dropped link. The window's flows keep the last live source of the session while the link is away, with
// nothing it may send; the source of the return decides again.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel } from '../net/view';
import { FlowPage } from './FlowPage';
import { SetupFlowDialog } from './SetupFlow';
import { DEMO_TEAM, fixedFlowSource } from './flowDemo';
import { FLOW_TEMPLATES, LEAD_DEV_REVIEW_TOML } from './flowTemplate';
import { FlowContext, useFlowSourceOverLink, type FlowSource } from './flowSource';

const board: BoardModel = { projectId: 'p', project: 'p', folders: [], leases: [], tasks: [] };
const enc = new TextEncoder();
const running = () => ({ ...DEMO_TEAM, roles: DEMO_TEAM.roles.map((r) => (r.agent ? { ...r, agent: { ...r.agent, running: true } } : r)) });
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const setText = (el: HTMLTextAreaElement, value: string) => {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => { set.call(el, value); el.dispatchEvent(new Event('input', { bubbles: true })); });
};
function Win({ live, hub, shown = true, linkLive = live !== undefined }: { live: FlowSource | undefined; hub: object | undefined; shown?: boolean; linkLive?: boolean }) {
  return <FlowContext.Provider value={useFlowSourceOverLink(live, hub, linkLive, shown)}><FlowPage board={board} /></FlowContext.Provider>;
}
let host: HTMLDivElement;
let root: Root;
const mount = () => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); };
const render = (live: FlowSource | undefined, hub: object | undefined, shown = true) => act(() => root.render(<Win live={live} hub={hub} shown={shown} />));
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; setLanguage('en'); });

async function openAndType(source: FlowSource, hub: object): Promise<string> {
  render(source, hub);
  await act(async () => { q<HTMLButtonElement>('[data-flow-setup-open]')!.click(); for (let i = 0; i < 100 && !q('[data-flow-setup]'); i++) await new Promise((r) => setTimeout(r, 20)); });
  act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
  const typed = q<HTMLTextAreaElement>('[data-flow-text]')!.value.replace('name = "lead-dev-review"', 'name = "my-own-flow"');
  setText(q<HTMLTextAreaElement>('[data-flow-text]')!, typed);
  return typed;
}

describe('Set up a flow over a dropped link (F518993)', () => {
  it('stays open with what was typed while the link is away, Start off and saying why, and goes on when it is back', async () => {
    const enable = vi.fn(async () => {});
    const stop = vi.fn(async () => {});
    const source = { ...fixedFlowSource('p', 0), team: running, enable, stop };
    const hub = {};
    mount();
    const typed = await openAndType(source, hub);
    render(undefined, hub);
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(typed);
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(true);
    expect(q('[data-flow-setup-reason]')?.textContent).toBe(t('link-offline'));
    // Nothing the held source shows can act: no Stop drawn, and Start does nothing.
    expect(document.querySelectorAll('[data-flow-stop]')).toHaveLength(0);
    act(() => q<HTMLButtonElement>('[data-flow-start]')!.click());
    expect(q('[data-flow-sign-confirm]')).toBeNull();
    expect(enable).not.toHaveBeenCalled();
    render({ ...source }, hub);
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(typed);
    expect(q<HTMLButtonElement>('[data-flow-start]')!.disabled).toBe(false);
  });

  it('ends with the session: another sign-in, a Lock, or a return where the project is no longer offered', async () => {
    const source = { ...fixedFlowSource('p', 0), team: running };
    mount();
    await openAndType(source, {});
    // Another session (a new hub connection) while away: nothing of the last one's flows.
    render(undefined, {});
    expect(q('[data-flow-setup]')).toBeNull();
    expect(q('[data-flow-page]')).toBeNull();
    act(() => root.unmount()); host.remove();
    mount();
    const hub = {};
    await openAndType(source, hub);
    // Locked (no hub): nothing.
    render(undefined, undefined);
    expect(q('[data-flow-setup]')).toBeNull();
    render(undefined, hub);
    expect(q('[data-flow-setup]')).toBeNull();
    act(() => root.unmount()); host.remove();
    mount();
    const again = {};
    await openAndType(source, again);
    render(undefined, again);
    expect(q('[data-flow-setup]')).not.toBeNull();
    // Back, and the project is no longer offered (the person's right to it is gone): the fresh source decides, the dialog closes.
    render({ ...source, offered: () => false }, again);
    expect(q('[data-flow-setup]')).toBeNull();
   }, 20_000);

  it('says on the return that another window changed the flow while the link was away, and keeps the text', async () => {
    const source = { ...fixedFlowSource('p', 0), team: running };
    const a = source.flow('p')!;
    const other = FLOW_TEMPLATES.find((x) => x.name !== 'lead-dev-review')!;
    const changed: FlowSource = { ...source, flow: () => ({ ...a, sha: 'cd'.repeat(32), text: enc.encode(other.text) }) };
    const hub = {};
    mount();
    const typed = await openAndType({ ...source, flow: () => ({ ...a, text: enc.encode(LEAD_DEV_REVIEW_TOML) }) }, hub);
    render(undefined, hub);
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    render(changed, hub);
    expect(q<HTMLTextAreaElement>('[data-flow-text]')?.value).toBe(typed);
    expect(q('[data-flow-changed-elsewhere]')).not.toBeNull();
  });
});

describe('an enable whose answer the link lost (F518993)', () => {
  const sha = async (text: string) => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', enc.encode(text))), (x) => x.toString(16).padStart(2, '0')).join('');
  // Signing hashes the text first, off this thread: on a busy machine that takes longer than any fixed wait, so each step waits for its own result.
  // One `act` per look: what a step changed is drawn when its `act` ends.
  const until = async (done: () => boolean) => { for (let i = 0; i < 200 && !done(); i++) await act(() => new Promise<void>((r) => setTimeout(r, 20))); };
  const sign = async (enable: { mock: { calls: unknown[] } }, times: number) => {
    act(() => q<HTMLButtonElement>('[data-flow-start]')!.click());
    await until(() => q<HTMLButtonElement>('[data-flow-sign-go]')?.disabled === false);
    act(() => q<HTMLButtonElement>('[data-flow-sign-go]')!.click());
    await until(() => enable.mock.calls.length >= times);
    await act(() => new Promise<void>((r) => setTimeout(r, 0))); // its answer is handled
  };
  // The flow in force is the template itself (Change… starts from it), issued at 100; this window signs at its clock, 0.
  const setup = async (refusal: unknown, extra: Partial<FlowSource> = {}) => {
    const enable = vi.fn(async () => { throw refusal; });
    const source = { ...fixedFlowSource('p', 0), team: running, enable, ...extra };
    const a = { ...source.flow('p')!, sha: await sha(LEAD_DEV_REVIEW_TOML), text: enc.encode(LEAD_DEV_REVIEW_TOML), issuedAtMs: 100 };
    const onClose = vi.fn();
    mount();
    const show = (current: typeof a, s: FlowSource = source) => act(() => root.render(<SetupFlowDialog source={s} flowKey="p" current={current} onClose={onClose} />));
    show(a);
    await sign(enable, 1);
    expect(enable).toHaveBeenCalledTimes(1);
    return { a, show, onClose, enable, source };
  };

  it('is said as maybe done, never sent again by itself, and ends the dialog when the very statement sent comes back in force', async () => {
    const { a, show, onClose, enable } = await setup('flow-setup-answer-lost');
    expect(document.body.textContent).toContain(t('flow-setup-answer-lost'));
    // Back, and the flow in force is the same text with this window's issue time: it was done.
    show({ ...a, issuedAtMs: 0 });
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    expect(onClose).toHaveBeenCalled();
    expect(enable).toHaveBeenCalledTimes(1);
  });

  // agent-301's catch: the person types on after the lost answer; the earlier statement then arrives in force.
  it('keeps words typed after a lost answer when the earlier statement comes back in force, says so, and signs the newer ones', async () => {
    const { a, show, onClose, enable } = await setup('flow-setup-answer-lost');
    if (!q('[data-flow-text]')) act(() => q<HTMLButtonElement>('[data-flow-edit-text]')!.click());
    const draft = q<HTMLTextAreaElement>('[data-flow-text]')!.value + '\n# newer words';
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, draft);
    show({ ...a, issuedAtMs: 0 });
    expect(onClose).not.toHaveBeenCalled();
    expect(q<HTMLTextAreaElement>('[data-flow-text]')!.value).toBe(draft);
    expect(q('[data-flow-sent-in-force]')?.textContent).toBe(t('flow-setup-sent-in-force-newer'));
    expect(q('[data-flow-changed-elsewhere]')).toBeNull();
    expect(enable).toHaveBeenCalledTimes(1);
    // Undoing the change does not make it close by itself either: once edited, only the person closes it.
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, LEAD_DEV_REVIEW_TOML);
    show({ ...a, issuedAtMs: 0 });
    expect(onClose).not.toHaveBeenCalled();
    setText(q<HTMLTextAreaElement>('[data-flow-text]')!, draft);
    await sign(enable, 2);
    expect(enable).toHaveBeenCalledTimes(2);
  });

  it('stays with the maybe-done words when the return shows the old statement (the same text, its old issue time)', async () => {
    const { a, show, onClose } = await setup('flow-setup-answer-lost');
    show({ ...a });
    expect(onClose).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(t('flow-setup-answer-lost'));
  });

  it('stays and shows a real refusal, though the same text is in force', async () => {
    const { a, show, onClose } = await setup('flow-refused-forbidden');
    show({ ...a, issuedAtMs: 0 });
    expect(onClose).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(t('flow-refused-forbidden'));
  });

  it('ends the dialog when the flow sent comes back beside the one it opened on', async () => {
    const { a, show, onClose, source } = await setup('flow-setup-answer-lost');
    expect(onClose).not.toHaveBeenCalled();
    const other = { ...a, name: 'bugs', sha: 'ee'.repeat(32), issuedAtMs: 5 };
    show(other, { ...source, flows: () => [other, { ...a, issuedAtMs: 0 }] });
    expect(onClose).toHaveBeenCalled();
  });
});

describe('a Stop whose answer the link lost (F518993)', () => {
  it('says it may have stopped, not that the flow may have started', async () => {
    const live = await import('../net/flowLive');
    const send = vi.fn(async () => { throw Object.assign(new Error('x'), { code: 'node.offline', params: {}, unanswered: true }); });
    const src = live.liveFlowSource({ boards: [{ projectId: 'p', folders: [], tasks: [] }], hubCapabilities: ['flow.v1'], machines: [], agents: [], owner: true, version: 0, send });
    await expect(src.stop!('p', 'ab'.repeat(32))).rejects.toBe('flow-stop-answer-lost');
    const refused = vi.fn(async () => { throw Object.assign(new Error('x'), { code: 'auth.forbidden', params: {} }); });
    const src2 = live.liveFlowSource({ boards: [{ projectId: 'p', folders: [], tasks: [] }], hubCapabilities: ['flow.v1'], machines: [], agents: [], owner: true, version: 0, send: refused });
    await expect(src2.stop!('p', 'ab'.repeat(32))).rejects.toBe('flow-refused-forbidden');
  });
});
