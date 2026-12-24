// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { it, expect, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { allAgents, audience, canMessageEveryone, EVERYONE_CAPABILITY, everyonePost, messageSize, type EveryoneAccess, type Draft } from '../net/everyone';
import { applyEvent, emptyView, fromSnapshot } from '../net/view';
import { clearReloadDrafts } from '../net/reloadDrafts';
import { ChatFolders } from '../shell/ChatPlace';
import { PhoneChat } from '../phone/PhoneChat';
import { Everyone, EveryoneRoom, rateIssue } from './EveryoneRoom';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
setLanguage('en');
const base = { name: 'Test', machine: 'A', machineId: 'n1', state: 'idle', workspace: '/', accent: '', preview: '', kind: 'codex' } as const;
const fleet = [
  { ...base, id: 'a', projectId: 'p', project: 'one' },
  { ...base, id: 'b', projectId: 'q', project: 'one', hostKind: 'shell' },
  { ...base, id: 'c', machineId: 'n2' },
  { ...base, id: 'd', closed: true },
  { ...base, id: 'e', machineId: 'old' },
  { ...base, id: 'f', machineId: 'away' },
];
const node = { name: 'A', online: true, agentsRunning: 1, os: 'linux', lastSeenMs: 1 };
const machines = [
  { ...node, id: 'n1', capabilities: [EVERYONE_CAPABILITY] },
  { ...node, id: 'n2', capabilities: ['team_chat.post.v1'] },
  { ...node, id: 'old' },
  { ...node, id: 'away', online: false },
];

it('requires a connected owner and the capability', () => {
  for (const role of ['unspecified', 'member', 'viewer'] as const) expect(canMessageEveryone(role, true, [EVERYONE_CAPABILITY])).toBe(false);
  expect(canMessageEveryone('owner', false, [EVERYONE_CAPABILITY])).toBe(false);
  expect(canMessageEveryone('owner', true, [])).toBe(false);
  expect(canMessageEveryone('owner', true, [EVERYONE_CAPABILITY])).toBe(true);
});

it('counts active recipients by intersecting dimensions, distinguishes names and keeps disappeared selections', () => {
  const all = audience(fleet, machines, allAgents());
  expect(all).toMatchObject({ count: 3, matched: 5, machines: 2, offline: 1 });
  expect(all.labels.kinds.get("shell")).toBe("Shell");
  expect(audience(fleet, machines, { ...allAgents(), projectIds: ['p'] }).offline).toBe(0);
  expect(all.labels.projectIds.get('p')).not.toBe(all.labels.projectIds.get('q'));
  const scope = { projectIds: ['q'], nodeIds: ['n1'], kinds: ['shell'] };
  expect(audience(fleet, machines, scope)).toMatchObject({ count: 1, machines: 1, offline: 0 });
  expect(audience(fleet, machines, { ...scope, kinds: ['codex'] }).count).toBe(0);
  expect(audience([], machines, scope).labels.projectIds.has('q')).toBe(true);
});

it('folds project aliases like the hub and includes offline matches in the cap', () => {
  const projectId = 'github.com/acme/shop#r';
  const aliases = [
    { ...base, id: 'a', projectId },
    { ...base, id: 'b', projectId: 'github.com/Acme/Shop.git#r', machineId: 'away' },
  ];
  const matched = audience(aliases, machines, { ...allAgents(), projectIds: [projectId] });
  expect([...matched.labels.projectIds.keys()]).toEqual([projectId]);
  expect(matched).toMatchObject({ matched: 2, count: 1, offline: 1 });
});

it('uses the launch project before a folder is known and never assigns a project to an unscoped run', () => {
  const v = fromSnapshot({ pos: 1, agents: [{ agentId: 'n1/a', nodeId: 'n1', projectId: 'p', running: true }] });
  applyEvent(v, 2, { producerId: 'n1', body: 'agentStarted', agentStarted: { agentId: 'b', nodeId: 'n1', projectId: '' } });
  const partial = [{ ...base, id: 'n1/a' }, { ...base, id: 'n1/b', projectId: 'p' }];
  const scope = { ...allAgents(), projectIds: ['p'] };
  expect(audience(partial, machines, scope, v.agents).count).toBe(1);
  expect(audience(partial.slice(1), machines, scope, v.agents).count).toBe(0);
});

it('groups a moved repository under its current project', () => {
  const projectId = 'github.com/agorawing/agora#root';
  const target = audience([{ ...base, id: 'a', projectId: 'github.com/ersinkoc/agora#root' }], machines, { ...allAgents(), projectIds: [projectId] });
  expect([...target.labels.projectIds.keys()]).toEqual([projectId]);
  expect(target.count).toBe(1);
});

it('counts trimmed UTF-8 bytes and rejects empty and NUL text', () => {
  expect(messageSize('  ' + 'ğ'.repeat(2048) + '  ')).toMatchObject({ valid: true, bytes: 4096 });
  for (const bad of ['ğ'.repeat(2049), 'x\0y', '  ']) expect(messageSize(bad).valid).toBe(false);
});

it('addresses only the hub and requires the expected answer', async () => {
  const draft = { body: 'test', wake: false, deadlineMs: 123, scope: allAgents() };
  const command = vi.fn(async () => ({ broadcastPosted: { broadcastId: 'r', deliveredTo: 4, waitingNodes: 1 } }));
  expect(await everyonePost(command)(draft, 'k')).toEqual({ id: 'r', delivered: 4, waiting: 1 });
  expect(command).toHaveBeenCalledWith('', { broadcastPost: draft }, 'k');
  await expect(everyonePost(async () => ({}))(draft, 'k')).rejects.toMatchObject({ code: 'protocol.invalid_message' });
});

it('keeps only hub records, distinct from project chat, once across snapshot and live events', () => {
  const event = { producerId: 'hub', body: 'broadcastPosted' as const, broadcastPosted: { broadcastId: 'x', body: 'note', deliveredTo: 3 } };
  const v = fromSnapshot({ pos: 1, recentMessages: [{ pos: 1, event }] });
  expect(v.everyone?.length).toBe(1);
  applyEvent(v, 2, event);
  applyEvent(v, 3, { ...event, producerId: 'n', broadcastPosted: { broadcastId: 'fake' } });
  expect(v.everyone?.map(m => m.id)).toEqual(['x']);
  expect(v.messages).toEqual([]);
  expect(emptyView().everyone).toBeUndefined();
});

it('makes Everyone the first room only with access and blocks a stale phone link without it', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const props = { fleet, messages: [], now: 1, pick: vi.fn() };
  try {
    await act(async () => root.render(<ChatFolders {...props} />));
    expect([...host.querySelectorAll('button')].map(b => b.textContent)).not.toContain(t('everyone-room'));
    await act(async () => root.render(<Everyone.Provider value={{ fleet, machines, history: [], post: vi.fn() }}><ChatFolders {...props} /></Everyone.Provider>));
    // t-11057: All messages is the list's overview row, first; Everyone comes right after it.
    const buttons = [...host.querySelectorAll('button')];
    expect(buttons.map(b => b.textContent)[1]).toBe(t('everyone-room'));
    buttons[1]!.click();
    expect(props.pick).toHaveBeenCalledWith('everyone');
    await act(async () => root.render(<PhoneChat fleet={fleet} messages={[]} item="everyone" onFolder={vi.fn()} onBack={vi.fn()} onOpen={vi.fn()} />));
    expect(host.querySelector('textarea')).toBeNull();
    expect(host.textContent).toBe(t('everyone-unavailable'));
  } finally { await act(async () => root.unmount()); }
});

it('keeps a failed draft and its deadline and key, ignores duplicate submit, clears wake on success', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const post = vi.fn<EveryoneAccess['post']>().mockRejectedValueOnce({ code: 'rate.limited' })
    .mockResolvedValue({ id: 'done', delivered: 2, waiting: 1 });
  try {
    await act(async () => root.render(<EveryoneRoom access={{ fleet, machines, history: [], post }} />));
    const input = host.querySelector('textarea')!;
    const wake = host.querySelector<HTMLInputElement>('input')!;
    const submit = () => host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    expect(wake.checked).toBe(false);
    expect(host.querySelector('select')?.value).toBe('60');
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, ' hello ');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      wake.click();
    });
    const before = Date.now();
    await act(async () => { submit(); submit(); });
    expect(post).toHaveBeenCalledTimes(1);
    expect(input.value).toBe(' hello ');
    const draft: Draft = post.mock.calls[0]![0];
    expect(draft).toMatchObject({ body: 'hello', wake: true, scope: allAgents() });
    expect(draft.deadlineMs).toBeGreaterThanOrEqual(before + 3600000);
    await act(async () => { submit(); });
    expect(post.mock.calls[1]).toEqual(post.mock.calls[0]);
    expect(input.value).toBe('');
    expect(wake.checked).toBe(false);
  } finally { await act(async () => root.unmount()); }
});

it('keeps only unsent Everyone words when the room is left, then forgets them on Lock', async () => {
  clearReloadDrafts();
  const host = document.createElement('div');
  const root = createRoot(host);
  const access = { fleet, machines, history: [], post: vi.fn() };
  const input = () => host.querySelector('textarea')!;
  try {
    await act(async () => root.render(<EveryoneRoom access={access} />));
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), '  private words  ');
      input().dispatchEvent(new Event('input', { bubbles: true }));
      host.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
      host.querySelector<HTMLButtonElement>('button[data-dimension=projectIds]')!.click();
    });
    await act(async () => root.render(null));
    await act(async () => root.render(<EveryoneRoom access={access} />));
    expect(input().value).toBe('  private words  ');
    expect(host.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(false);
    expect(host.querySelector('select')!.value).toBe('60');
    expect(host.querySelector<HTMLButtonElement>('button[data-dimension=projectIds]')!.getAttribute('aria-pressed')).toBe('false');
    await act(async () => root.render(null));
    clearReloadDrafts();
    await act(async () => root.render(<EveryoneRoom access={access} />));
    expect(input().value).toBe('');
  } finally { await act(async () => root.unmount()); clearReloadDrafts(); }
});

it('does not keep Everyone words while a post is in flight', async () => {
  clearReloadDrafts();
  const host = document.createElement('div');
  const root = createRoot(host);
  let reject!: (reason: unknown) => void;
  const post = vi.fn<EveryoneAccess['post']>().mockImplementation(() => new Promise((_resolve, fail) => { reject = fail; }));
  const access = { fleet, machines, history: [], post };
  try {
    await act(async () => root.render(<EveryoneRoom access={access} />));
    const input = host.querySelector('textarea')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, 'maybe sent');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
    expect(post).toHaveBeenCalledTimes(1);
    await act(async () => root.render(null));
    await act(async () => root.render(<EveryoneRoom access={access} />));
    expect(host.querySelector('textarea')!.value).toBe('');
    await act(async () => reject({ code: 'rate.limited' }));
  } finally { await act(async () => root.unmount()); clearReloadDrafts(); }
});

it('returns refused Everyone words, but never restores a send whose outcome is unknown', async () => {
  clearReloadDrafts();
  const host = document.createElement('div');
  const root = createRoot(host);
  const post = vi.fn<EveryoneAccess['post']>()
    .mockRejectedValueOnce({ code: 'rate.limited' })
    .mockRejectedValueOnce({ code: 'transport.unavailable', params: { field: 'scope' } });
  const access = { fleet, machines, history: [], post };
  const input = () => host.querySelector('textarea')!;
  const type = async (value: string) => act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), value);
    input().dispatchEvent(new Event('input', { bubbles: true }));
  });
  const send = async () => act(async () => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
  try {
    await act(async () => root.render(<EveryoneRoom access={access} />));
    await type('refused');
    await send();
    await act(async () => root.render(null));
    await act(async () => root.render(<EveryoneRoom access={access} />));
    expect(input().value).toBe('refused');
    await type('unknown');
    await send();
    await act(async () => root.render(null));
    await act(async () => root.render(<EveryoneRoom access={access} />));
    expect(input().value).toBe('');
  } finally { await act(async () => root.unmount()); clearReloadDrafts(); }
});

it('says when the person can message everyone again, and keeps the general text for an older hub (t-10734)', async () => {
  expect(rateIssue({ limit: '6', retry_after_s: '42' })).toEqual({ key: 'everyone-rate-seconds', args: { limit: '6', seconds: 42 } });
  expect(rateIssue({ limit: '6', retry_after_s: '59' })).toEqual({ key: 'everyone-rate-seconds', args: { limit: '6', seconds: 59 } });
  expect(rateIssue({ limit: '6', retry_after_s: '59.5' })).toEqual({ key: 'everyone-rate-minutes', args: { limit: '6', minutes: 1 } });
  expect(rateIssue({ limit: '6', retry_after_s: '60' })).toEqual({ key: 'everyone-rate-minutes', args: { limit: '6', minutes: 1 } });
  expect(rateIssue({ limit: '6', retry_after_s: '3240' })).toEqual({ key: 'everyone-rate-minutes', args: { limit: '6', minutes: 54 } });
  expect(rateIssue({ limit: '6', retry_after_s: '3241' })).toEqual({ key: 'everyone-rate-minutes', args: { limit: '6', minutes: 55 } });
  for (const old of [{ limit: '6' }, { limit: '6', retry_after_s: '' }, { limit: '6', retry_after_s: '0' }, undefined]) {
    expect(rateIssue(old)).toEqual({ key: 'everyone-rate' });
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  const post = vi.fn<EveryoneAccess['post']>()
    .mockRejectedValueOnce({ code: 'rate.limited', params: { limit: '6', retry_after_s: '42' } })
    .mockRejectedValueOnce({ code: 'rate.limited', params: { limit: '6' } })
    .mockRejectedValueOnce({ code: 'rate.limited', params: { limit: '32', retry_after_s: '5' } });
  try {
    await act(async () => root.render(<EveryoneRoom access={{ fleet, machines, history: [], post }} />));
    const input = host.querySelector('textarea')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, 'hello');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const status = () => host.querySelector('footer [role=status]')!.textContent;
    const submit = async () => act(async () => {
      host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    });
    await submit();
    expect(status()).toBe(t('everyone-rate-seconds', { limit: '6', seconds: 42 }));
    expect(status()).toContain('once a minute and 6 times an hour');
    expect(status()).toContain('42 seconds');
    await submit();
    expect(status()).toBe(t('everyone-rate'));
    await submit();
    expect(status()).toBe(t('everyone-queue'));
  } finally { await act(async () => root.unmount()); }
});
