// @vitest-environment jsdom
// t-3741: the composer under Team chat. It shows only while the hub offers posting to this window, lists each project's "everyone" and
// its running agents, keeps one key per draft (a retry after a refusal is the same post), and says in words what became of it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { markMine, setTeamChatPostAccess, type TeamChatPostAccess } from '../net/teamChatPost';
import type { MessageModel } from '../net/view';
import { fromLabel, toLabel } from './TeamChat';
import { recipients, TeamChatComposer } from './TeamChatComposer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setTeamChatPostAccess(undefined); });

const tile = (id: string, name: string, projectId: string, project: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name, kind: 'claude', accent: 'var(--agent-plum)', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', projectId, project, ...over });
const fleet = [
  tile('n/b', 'codex · teal', 'p1', 'agora'), tile('n/a', 'claude · plum', 'p1', 'agora'),
  tile('n/c', 'claude · amber', 'p2', 'blog'), tile('n/d', 'gone', 'p1', 'agora', { closed: true }), tile('n/e', 'loose', '', ''),
];

function type(el: HTMLTextAreaElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => { set.call(el, value); el.dispatchEvent(new Event('input', { bubbles: true })); });
}
const status = () => host.querySelector('[role="status"]')?.textContent;
const send = () => host.querySelector<HTMLButtonElement>('button[type="submit"]')!;

describe('the Team chat composer (t-3741)', () => {
  it('lists each project with a running agent: everyone first, then its agents by name', () => {
    expect(recipients(fleet).map((g) => [g.project, g.options.map((o) => [o.agentId, o.label])])).toEqual([
      ['agora', [['', 'Everyone in agora'], ['n/a', 'claude · plum'], ['n/b', 'codex · teal']]],
      ['blog', [['', 'Everyone in blog'], ['n/c', 'claude · amber']]],
    ]);
  });

  it('takes two spellings of one project (the hub folds them) as one place to write to', () => {
    const groups = recipients([tile('n/a', 'claude · plum', 'github.com/O/Shop.git#1', 'Shop'), tile('m/b', 'codex · teal', 'github.com/o/shop#1', 'shop')]);
    expect(groups.map((g) => [g.projectId, g.project, g.options.map((o) => o.agentId)])).toEqual([['github.com/O/Shop.git#1', 'Shop', ['', 'n/a', 'm/b']]]);
  });

  it('is not there while the hub does not offer posting, or when no project has a running agent', () => {
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    expect(host.querySelector('form')).toBeNull();
    setTeamChatPostAccess({ post: vi.fn() });
    act(() => root.render(<TeamChatComposer fleet={[tile('n/e', 'loose', '', '')]} />));
    expect(host.querySelector('form')).toBeNull();
  });

  it('sends the trimmed text to the chosen place and says how many agents got it', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(async () => ({ messageId: 'tc-1', delivered: 2 }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    expect(send().disabled).toBe(true);
    type(host.querySelector('textarea')!, '  stand-up at ten  ');
    expect(send().disabled).toBe(false);
    await act(async () => { send().click(); });
    expect(post).toHaveBeenCalledWith('p1', '', 'stand-up at ten', expect.any(String));
    expect(status()).toBe('Sent to 2 agents.');
    expect(host.querySelector('textarea')!.value).toBe('');
  });

  it('keeps the key when the same draft is sent again after a refusal, and takes a new one for a changed draft', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(async () => { throw { code: 'rate.limited' }; });
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    const select = host.querySelector('select')!;
    act(() => { select.value = 'p2\nn/c'; select.dispatchEvent(new Event('change', { bubbles: true })); });
    type(host.querySelector('textarea')!, 'hi');
    await act(async () => { send().click(); });
    expect(status()).toBe('Too many messages in a minute. Wait a moment, then send it again.');
    expect(host.querySelector('.team-composer__said')?.classList.contains('text-danger')).toBe(true);
    await act(async () => { send().click(); });
    type(host.querySelector('textarea')!, 'hi there');
    post.mockResolvedValueOnce({ messageId: 'tc-2', delivered: 0 });
    await act(async () => { send().click(); });
    const keys = post.mock.calls.map((c) => c[3]);
    expect(post.mock.calls.map((c) => [c[0], c[1]])).toEqual([['p2', 'n/c'], ['p2', 'n/c'], ['p2', 'n/c']]);
    expect(keys[0]).toBe(keys[1]);
    expect(keys[2]).not.toBe(keys[1]);
    expect(status()).toBe('Nobody got it: no agent it was for can be reached now.');
  });

  it('says a text over 4096 bytes is too long and does not send it', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    type(host.querySelector('textarea')!, 'é'.repeat(2049));
    expect(send().disabled).toBe(true);
    expect(status()).toBe('Too long: a message is at most 4096 bytes.');
  });

  it('names a person\'s row: "You" for this window\'s own post, else the name, else who they are', () => {
    const row = (personId: string, name: string, messageId: string): MessageModel =>
      ({ from: name, to: '#team', body: 'b', atMs: 1, crossMachine: false, person: { messageId, personId, name, delivered: 1, projectId: 'p1', project: 'agora' } });
    markMine('tc-mine');
    expect(fromLabel(row('u-2', 'Deniz', 'tc-mine'))).toBe('You');
    expect(fromLabel(row('u-2', 'Deniz', 'tc-9'))).toBe('Deniz');
    expect(fromLabel(row('owner', '', 'tc-9'))).toBe('Owner');
    expect(fromLabel(row('u-3', '', 'tc-9'))).toBe('A person');
    expect(toLabel(row('u-3', '', 'tc-9'))).toBe('to everyone in agora');
    expect(toLabel({ ...row('u-3', '', 'tc-9'), to: 'claude · plum' })).toBe('to claude · plum');
  });
});
