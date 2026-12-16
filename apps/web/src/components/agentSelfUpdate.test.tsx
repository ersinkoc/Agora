// @vitest-environment jsdom
// ADR-0166: "Update agents on this machine". Each agent the machine has offers Check and Update; the dialog shows the machine's own plan,
// signs only a plan whose hash the window computed from the fields shown, asks a new plan to update while agents run, then shows the
// updater's lines and how it ended.
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { actionBytes, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdateLine, type SelfUpdatePlan } from '../net/agentSelfUpdate';
import { SelfUpdateDialog, SelfUpdateList, type SelfUpdateActions } from './AgentSelfUpdate';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const unhex = (s: string) => new Uint8Array((s.match(/../g) ?? []).map((x) => parseInt(x, 16)));
const fixture = JSON.parse(readFileSync('../../schema/fixtures/signing/agent-self-update-v1.json', 'utf8')) as { cases: { action: Record<string, unknown>; action_hash: string }[] };
const c = fixture.cases[0]!;
const a = c.action;
// The first vector: `claude update` on machine `laptop`, with the hash the node computed.
const PLAN: SelfUpdatePlan = {
  action: {
    nodeId: a.node_id, kind: a.kind, check: a.check, executable: a.executable, argv: a.argv, fromVersion: a.from_version,
    allowWhileRunning: a.allow_while_running,
  } as SelfUpdateAction,
  running: [],
  hash: unhex(c.action_hash),
};
const MACHINE = { id: 'laptop', name: 'laptop' };
const KIND = { kind: 'claude-code', name: 'Claude Code' };
const hashOf = async (action: SelfUpdateAction) => new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource));

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
const until = async (shown: string) => { for (let i = 0; i < 100 && !text().includes(shown); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;

describe('updating an agent from the window', () => {
  it('only uses the last version reported by this machine for this kind', () => {
    const actions: SelfUpdateActions = { plan: async () => PLAN, start: async () => 'su-1-0' };
    const f = { node: MACHINE.id, kind: KIND.kind, updateId: '1', check: false, code: '', exitCode: 0, detail: '', from: '1.0', to: '1.1' };
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[{ ...KIND, check: false }]} actions={actions} log={undefined}
      finished={[f, { ...f, node: 'other', to: '2.0' }]} />));
    expect(text()).toContain('Last seen version 1.1');
    expect(text()).toContain('Cannot check for updates');
    expect(text()).not.toContain('2.0');
  });

  it('offers Check and Update for each agent the machine has', () => {
    const actions: SelfUpdateActions = { plan: async () => PLAN, start: async () => 'su-1-0' };
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[KIND, { kind: 'codex', name: 'Codex' }]} actions={actions} log={undefined} finished={[]} />));
    expect(text()).toContain('Update agents on this machine');
    expect(text()).toContain('Not checked');
    // t-5518 (1): with more than one agent, "Update all" too.
    expect([...document.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Read versions', 'Update all', 'Check for update', 'Update', 'Check for update', 'Update']);
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[KIND]} actions={actions} log={undefined} finished={[]} />));
    expect([...document.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Read versions', 'Check for update', 'Update']);
  });

  it('shows the plan, signs it, then shows the updater\'s lines and how it ended', async () => {
    const plan = vi.fn(async () => PLAN);
    const start = vi.fn(async () => 'su-1-0');
    const lines: SelfUpdateLine[] = [{ seq: 1, stderr: false, text: 'Checking for updates...', cut: false }];
    const draw = (finished: SelfUpdateFinished[]) => root.render(
      <SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={{ plan, start }} log={new Map([['su-1-0', lines]])} finished={finished} onClose={() => {}} />,
    );
    act(() => draw([]));
    await until('/home/a/.local/bin/claude');
    expect(plan).toHaveBeenCalledWith('laptop', 'claude-code', false, false);
    expect(text()).toContain('claude update');
    expect(text()).toContain('2.1.341');
    await act(async () => { button(/^Update$/)!.click(); });
    await until('Checking for updates...');
    expect(start).toHaveBeenCalledWith('laptop', PLAN);
    expect(text()).toContain('Running on laptop');
    act(() => draw([{ node: 'laptop', updateId: 'su-1-0', kind: 'claude-code', check: false, from: '2.1.341', to: '2.1.400', code: '', detail: '', exitCode: 0 }]));
    expect(text()).toContain('Updated Claude Code from 2.1.341 to 2.1.400.');
  });

  it('signs nothing when the hash does not match the fields shown', async () => {
    const start = vi.fn(async () => 'su-1-0');
    const forged = { ...PLAN, action: { ...PLAN.action, argv: ['claude', 'update', '--extra'] } };
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={{ plan: async () => forged, start }} log={undefined} finished={[]} onClose={() => {}} />));
    await until('does not match');
    expect(button(/^Update$/)).toBeUndefined();
    expect(start).not.toHaveBeenCalled();
  });

  it('asks the machine for a new plan to update while its agents run, never flips the choice itself', async () => {
    const busy: SelfUpdatePlan = { ...PLAN, running: ['agent-4'] };
    const allowed = { ...PLAN.action, allowWhileRunning: true };
    const allowedPlan: SelfUpdatePlan = { action: allowed, running: ['agent-4'], hash: await hashOf(allowed) };
    const plan = vi.fn(async (_n: string, _k: string, _c: boolean, allow: boolean) => (allow ? allowedPlan : busy));
    const start = vi.fn(async () => 'su-2-0');
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={{ plan, start }} log={undefined} finished={[]} onClose={() => {}} />));
    await until('One Claude Code agent is running');
    act(() => (document.querySelector('input[type=checkbox]') as HTMLInputElement).click());
    await until('Update even while they run');
    for (let i = 0; i < 100 && plan.mock.calls.length < 2; i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    expect(plan).toHaveBeenLastCalledWith('laptop', 'claude-code', false, true);
    await until('/home/a/.local/bin/claude');
    await act(async () => { button(/^Update$/)!.click(); });
    expect(start).toHaveBeenCalledWith('laptop', allowedPlan);
  });

  it('drops a plan that answers an earlier question and arrives late, so it signs only what is on screen', async () => {
    const checkAction = { ...PLAN.action, check: true };
    const checkPlan: SelfUpdatePlan = { action: checkAction, running: [], hash: await hashOf(checkAction) };
    // The first answer (a real update) is held back until after the second (a check) arrived.
    let releaseFirst: (p: SelfUpdatePlan) => void = () => {};
    const plan = vi.fn((_n: string, _k: string, check: boolean) => (check
      ? Promise.resolve(checkPlan)
      : new Promise<SelfUpdatePlan>((r) => { releaseFirst = r; })));
    const start = vi.fn(async () => 'su-4-0');
    const actions = { plan, start };
    const draw = (check: boolean) => root.render(<SelfUpdateDialog machine={MACHINE} kind={KIND} check={check} actions={actions} log={undefined} finished={[]} onClose={() => {}} />);
    act(() => draw(false));
    act(() => draw(true));
    await until('/home/a/.local/bin/claude');
    await act(async () => { releaseFirst(PLAN); await new Promise((r) => setTimeout(r, 20)); });
    await act(async () => { button(/^Check$/)!.click(); });
    expect(start).toHaveBeenCalledTimes(1);
    expect(start).toHaveBeenCalledWith('laptop', checkPlan);
  });

  it('says why an update ended badly, an interrupted one too', async () => {
    const draw = (done: SelfUpdateFinished) => root.render(
      <SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={{ plan: async () => PLAN, start: async () => 'su-3-0' }} log={undefined}
        finished={[done]} onClose={() => {}} initial={PLAN} initialRun="su-3-0" />,
    );
    const base = { node: 'laptop', updateId: 'su-3-0', kind: 'claude-code', check: false, from: '2.1.341', to: '' };
    act(() => draw({ ...base, code: 'agent.update.failed', detail: 'exit_status', exitCode: 2 }));
    expect(text()).toContain('The updater ended with an error.');
    expect(text()).toContain('exit code 2');
    expect(text()).not.toContain('exit_status');
    act(() => draw({ ...base, code: 'agent.update.failed', detail: 'interrupted', exitCode: 0 }));
    expect(text()).toContain('The machine stopped while the updater ran.');
    expect(text()).not.toContain('interrupted');
    // t-6694: the refusal because agents of the kind run says it in words, and its detail word `agents` is not shown as a tag.
    act(() => draw({ ...base, code: 'agent.update.running', detail: 'agents', exitCode: 0 }));
    expect(text()).toContain('Agents of this kind are running.');
    const done = [...document.querySelectorAll('[data-done] *')];
    expect(done.some((e) => e.textContent?.trim() === 'agents')).toBe(false);
    // The only tag a failed update can have is the exit code.
    expect(done.filter((e) => e.children.length === 0).map((e) => e.textContent)).toEqual(['Agents of this kind are running. Stop them first, or choose to update even while they run.']);
    // t-6307: a program that does not start after its update is said so, never "updated", and no internal word is shown.
    act(() => draw({ ...base, code: 'agent.update.probe_failed', detail: 'no_longer_starts', exitCode: 0 }));
    expect(text()).toContain('Claude Code no longer starts after its update.');
    expect(text()).not.toContain('no_longer_starts');
    act(() => draw({ ...base, code: 'agent.update.failed', detail: 'no_longer_starts', exitCode: 1 }));
    expect(text()).toContain('Claude Code no longer starts after its update.');
    expect(text()).toContain('exit code 1');
  });

  it('says why npm would break the update and gives the command that updates it by hand', async () => {
    const refused = { code: 'agent.update.no_updater', params: { kind: 'claude-code', detail: 'npm_scripts', package: '@anthropic-ai/claude-code', allowed: 'canvas' } };
    const start = vi.fn(async () => 'su-1-0');
    const onClose = vi.fn();
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={{ plan: async () => { throw refused; }, start }} log={undefined} finished={[]} onClose={onClose} />));
    await until('was installed with npm');
    expect(text()).toContain('Claude Code was installed with npm');
    expect(text()).toContain('@anthropic-ai/claude-code is not in npm’s allow-scripts setting');
    // The lasting fix first (npm's list kept), then the one-time update by hand.
    expect([...document.querySelectorAll('code')].map((c) => c.textContent)).toEqual([
      'npm config set allow-scripts=canvas,@anthropic-ai/claude-code --location=user',
      'npm install -g --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code@latest',
    ]);
    expect(button(/^Update$/)).toBeUndefined();
    expect(start).not.toHaveBeenCalled();
    // A refused plan leaves Close to press.
    await act(async () => { button(/^Close$/)!.click(); });
    expect(onClose).toHaveBeenCalled();
    // Without npm's list, the lasting fix is said in words, and the one-time command stays.
    const unlisted = { ...refused, params: { ...refused.params, allowed: undefined } };
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={{ kind: 'gemini', name: 'Gemini' }} check={false} actions={{ plan: async () => { throw unlisted; }, start }} log={undefined} finished={[]} onClose={() => {}} />));
    await until('Gemini was installed with npm');
    expect(text()).toContain('add @anthropic-ai/claude-code to npm’s allow-scripts setting on that machine');
    expect([...document.querySelectorAll('code')].map((c) => c.textContent)).toEqual(['npm install -g --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code@latest']);
    // A package name npm could not make gives no command to copy.
    const odd = { ...refused, params: { ...refused.params, package: 'x; rm -rf ~' } };
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={{ kind: 'codex', name: 'Codex' }} check={false} actions={{ plan: async () => { throw odd; }, start }} log={undefined} finished={[]} onClose={() => {}} />));
    await until('Codex was installed with npm');
    expect(document.querySelector('code')).toBeNull();
  });

  it('clears measured versions when machine.id changes (F516989)', async () => {
    const actions: SelfUpdateActions = { plan: async () => PLAN, start: async () => 'su-1-0' };
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[KIND]} actions={actions} log={undefined} finished={[]} />));
    await act(async () => { button(/Read versions/)?.click(); });
    await until(String(a.from_version));
    expect(text()).toContain(String(a.from_version));
    act(() => root.render(<SelfUpdateList machine={{ id: 'other', name: 'Other' }} kinds={[KIND]} actions={actions} log={undefined} finished={[]} />));
    expect(text()).not.toContain(String(a.from_version));
  });

  it('resets SelfUpdateList reading when kinds becomes empty and recovers (F517022)', async () => {
    const actions: SelfUpdateActions = { plan: () => new Promise(() => {}), start: async () => 'su-1-0' };
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[KIND]} actions={actions} log={undefined} finished={[]} />));
    const readBtn = () => button(/Read versions|Reading versions/)!;
    await act(async () => { readBtn().click(); });
    expect(readBtn().disabled).toBe(true);

    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[]} actions={actions} log={undefined} finished={[]} />));
    act(() => root.render(<SelfUpdateList machine={MACHINE} kinds={[KIND]} actions={actions} log={undefined} finished={[]} />));
    expect(readBtn().disabled).toBe(false);
  });

  it('resets SelfUpdateDialog busy and ignores stale start() when kind changes in flight (F517022)', async () => {
    let resolveStart!: (id: string) => void;
    const codexAction = { ...PLAN.action, kind: 'codex' };
    const codexPlan: SelfUpdatePlan = { ...PLAN, action: codexAction, hash: await hashOf(codexAction) };
    const actions: SelfUpdateActions = {
      plan: async (_node, k) => (k === KIND.kind ? PLAN : codexPlan),
      start: () => new Promise((res) => { resolveStart = res; }),
    };
    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={KIND} check={false} actions={actions} log={undefined} finished={[]} onClose={() => {}} />));
    await until('0.10.0');
    await act(async () => { button(/^Update$/)!.click(); });
    expect(button(/^Update$/)!.disabled).toBe(true);

    act(() => root.render(<SelfUpdateDialog machine={MACHINE} kind={{ kind: 'codex', name: 'Codex' }} check={false} actions={actions} log={undefined} finished={[]} onClose={() => {}} />));
    await until('Codex');
    for (let i = 0; i < 6 && !button(/^Update$/); i++) await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    expect(button(/^Update$/)!.disabled).toBe(false);

    await act(async () => { resolveStart('u-stale'); });
    expect(button(/^Close$/)).toBeUndefined();
    expect(button(/^Update$/)!.disabled).toBe(false);
  });
});
