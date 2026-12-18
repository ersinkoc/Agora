// @vitest-environment jsdom
// ADR-0155 Amendment B (t-10723): a give the hub carried for a leader that the target machine refused until the owner allows typing reaches
// the owner's Needs you as a notice; Allow typing asks the usual grant question and sends the grant only.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { agora } from '../gen/agora.js';
import type { CommandBody } from '../net/live';
import { applyTeamGiveRefused, dismissGiveRefusal, dismissedGiveRefusals, giveNotices, giveRefusalKey, GIVE_REFUSAL_SHOWN_MS,
  type GiveRefusals } from '../net/giveRefused';
import { useGrantFlow, type GrantDeps } from '../net/useGrantFlow';
import { GiveNotices, GiveRefusedCards, type GiveNoticeModel, type GiveNoticesUi } from './GiveRefusedCard';
import { GrantDialog } from './GrantDialog';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const AT = 1_797_620_000_000;
const event = (o: Partial<agora.v1.ITeamGiveRefused> = {}): agora.v1.ITeamGiveRefused =>
  ({ projectId: 'github.com/acme/shop#p', taskId: 't-42', nodeId: 'laptop', agentId: 'a-3', code: 'approval.grant_required', ...o });
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement | undefined;
const flush = () => act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); });

describe('the hub\'s notice of a give that waits for the owner\'s grant', () => {
  it('is kept only from the hub, with every id, one per project, machine, agent and task', () => {
    const map: GiveRefusals = new Map();
    applyTeamGiveRefused(map, 'laptop', event(), AT);
    applyTeamGiveRefused(map, 'hub', event({ agentId: '' }), AT);
    applyTeamGiveRefused(map, 'hub', event({ taskId: '' }), AT);
    expect(map.size).toBe(0);
    applyTeamGiveRefused(map, 'hub', event(), AT);
    // The project as the hub folds it: the same notice.
    applyTeamGiveRefused(map, 'hub', event({ projectId: 'github.com/Acme/Shop.git#p' }), AT + 5);
    applyTeamGiveRefused(map, 'hub', event(), AT + 1);
    expect(map.size).toBe(1);
    expect([...map.values()][0]!.atMs).toBe(AT + 5);
    applyTeamGiveRefused(map, 'hub', event({ taskId: 't-43' }), AT);
    expect(map.size).toBe(2);
  });

  it('is shown unless dismissed, older than an hour, for an agent the window does not know, or covered by a live grant', () => {
    const map: GiveRefusals = new Map();
    applyTeamGiveRefused(map, 'hub', event(), AT);
    applyTeamGiveRefused(map, 'hub', event({ taskId: 't-2' }), AT + 10);
    const o = { now: AT + 20, dismissed: new Map<string, number>(), known: (id: string) => id === 'laptop/a-3', covered: () => false };
    expect(giveNotices(map, o).map((r) => r.taskId)).toEqual(['t-2', 't-42']);
    expect(giveNotices(map, { ...o, dismissed: new Map([[giveRefusalKey({ projectId: 'github.com/acme/shop#p', node: 'laptop', agentId: 'a-3', taskId: 't-2' }), AT + 10]]) })
      .map((r) => r.taskId)).toEqual(['t-42']);
    expect(giveNotices(map, { ...o, now: AT + GIVE_REFUSAL_SHOWN_MS + 5 }).map((r) => r.taskId)).toEqual(['t-2']);
    expect(giveNotices(map, { ...o, known: () => false })).toEqual([]);
    expect(giveNotices(map, { ...o, covered: (r) => r.agentId === 'a-3' })).toEqual([]);
  });

  it('stays dismissed for the window\'s life when said again, and a later refusal of the same give is shown', () => {
    const map: GiveRefusals = new Map();
    applyTeamGiveRefused(map, 'hub', event({ taskId: 't-dismissed' }), AT);
    dismissGiveRefusal([...map.values()][0]!);
    const shown = (now: number) => giveNotices(map, { now, dismissed: dismissedGiveRefusals(), known: () => true, covered: () => false });
    // The same event replayed (a resubscribe from an earlier position): still hidden.
    applyTeamGiveRefused(map, 'hub', event({ taskId: 't-dismissed' }), AT);
    expect(shown(AT + 1)).toEqual([]);
    // The leader gave it again after the hub's ten minutes and was refused again: that one is shown.
    applyTeamGiveRefused(map, 'hub', event({ taskId: 't-dismissed' }), AT + 600_000);
    expect(shown(AT + 600_001).map((r) => r.atMs)).toEqual([AT + 600_000]);
  });
});

const notice = (o: Partial<GiveNoticeModel['refusal']> = {}, task?: string): GiveNoticeModel => {
  const refusal = { projectId: 'github.com/acme/shop#p', node: 'laptop', agentId: 'a-3', taskId: 't-42', code: 'approval.grant_required', atMs: AT, ...o };
  return { key: giveRefusalKey(refusal), refusal, agent: 'claude · a-3', machine: 'desk', task };
};

describe('the notice in Needs you', () => {
  it('names the task, the agent and the machine from the view, and offers Allow typing and Dismiss', () => {
    const ui: GiveNoticesUi = { notices: [notice({}, 'Write the release notes')], onAllow: vi.fn(), onDismiss: vi.fn() };
    act(() => root.render(<GiveNotices.Provider value={ui}><GiveRefusedCards /></GiveNotices.Provider>));
    expect(host.textContent).toContain('The leader could not give “Write the release notes” to claude · a-3 on desk');
    expect(host.textContent).toContain('desk asks for your OK before anyone types into claude · a-3.');
    act(() => button('Allow typing')!.click());
    expect(ui.onAllow).toHaveBeenCalledWith(ui.notices[0]);
    act(() => button('Dismiss')!.click());
    expect(ui.onDismiss).toHaveBeenCalledWith(ui.notices[0]);
  });

  it('says a task it cannot name plainly, and offers nothing for a refusal it does not know or where the window cannot sign', () => {
    act(() => root.render(<GiveNotices.Provider value={{ notices: [notice({ code: 'agent.not_found' })], onAllow: vi.fn(), onDismiss: vi.fn() }}><GiveRefusedCards /></GiveNotices.Provider>));
    expect(host.textContent).toContain('The leader could not give a task to claude · a-3 on desk');
    expect(host.textContent).toContain('desk did not take it.');
    expect(button('Allow typing')).toBeUndefined();
    act(() => root.render(<GiveNotices.Provider value={{ notices: [notice()], onDismiss: vi.fn() }}><GiveRefusedCards /></GiveNotices.Provider>));
    expect(button('Allow typing')).toBeUndefined();
    expect(button('Dismiss')).toBeDefined();
  });
});

// What App does: Allow typing opens the grant question with nothing to send again.
let flow: ReturnType<typeof useGrantFlow>;
function Harness({ command, sign }: { command: (node: string, body: CommandBody) => Promise<object>; sign: GrantDeps['sign'] }) {
  flow = useGrantFlow({ command, sign });
  const ui: GiveNoticesUi = { notices: [notice({}, 'Write the release notes')], onDismiss: () => {},
    onAllow: (n) => flow.ask(n.refusal.node, { scope: `agent:${n.refusal.agentId}`, commands: ['terminal.input'], kind: 'typing' }) };
  return <GiveNotices.Provider value={ui}>
    <GiveRefusedCards />
    {flow.question && <GrantDialog machine="desk" agent="claude · a-3" kind={flow.question.ask.kind} busy={flow.question.busy} failed={flow.question.failed} onAllow={() => void flow.allow()} onClose={flow.dismiss} />}
  </GiveNotices.Provider>;
}

describe('Allow typing on the notice', () => {
  it('asks the usual question, and its Allow signs and sends the grant for that agent on that machine only, giving nothing', async () => {
    const command = vi.fn(async (_node: string, _body: CommandBody) => ({}));
    const sign = vi.fn(async (_node: string, ask: { scope: string; commands: string[] }) => ({ grantId: 'gr-1', scope: ask.scope, commands: ask.commands }));
    act(() => root.render(<Harness command={command} sign={sign} />));
    act(() => button('Allow typing')!.click());
    // Nothing is signed or sent until the question's own Allow.
    expect(sign).not.toHaveBeenCalled();
    expect(command).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain('Allow typing into claude · a-3 for 1 hour?');
    act(() => button('Allow for 1 hour')!.click());
    await flush();
    expect(sign).toHaveBeenCalledWith('laptop', { scope: 'agent:a-3', commands: ['terminal.input'], kind: 'typing' });
    expect(command.mock.calls).toEqual([['laptop', { grantCreate: { grantId: 'gr-1', scope: 'agent:a-3', commands: ['terminal.input'] } }]]);
    expect(flow.question).toBeUndefined();
  });

  it('Not now signs and sends nothing', () => {
    const command = vi.fn(async () => ({}));
    const sign = vi.fn();
    act(() => root.render(<Harness command={command} sign={sign} />));
    act(() => button('Allow typing')!.click());
    act(() => button('Not now')!.click());
    expect(sign).not.toHaveBeenCalled();
    expect(command).not.toHaveBeenCalled();
    expect(flow.question).toBeUndefined();
  });
});
