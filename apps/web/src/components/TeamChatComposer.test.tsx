// @vitest-environment jsdom
// t-3741: the composer under Team chat. It shows only while the hub offers posting to this window, lists each project's "everyone" and
// its running agents, keeps one key per draft (a retry after a refusal is the same post), and says in words what became of it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { clearReloadDrafts, saveReloadDrafts } from '../net/reloadDrafts';
import { markMine, setTeamChatPostAccess, type TeamChatPostAccess } from '../net/teamChatPost';
import type { MessageModel } from '../net/view';
import { fromLabel, toLabel } from './TeamChat';
import { recipients, TeamChatComposer } from './TeamChatComposer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setTeamChatPostAccess(undefined); clearReloadDrafts(); });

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
const toButton = () => host.querySelector<HTMLButtonElement>('.team-composer__to button[aria-haspopup="menu"]')!;
const item = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('[role="menu"] [role="menuitemradio"]')].find((b) => b.textContent?.includes(name))!;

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

  it('names a project the same whatever order its agents came in, as Team chat’s rooms do (t-4476)', () => {
    const a = tile('n/a', 'claude · plum', 'github.com/o/rev', 'rev');
    const b = tile('m/b', 'codex · teal', 'github.com/o/rev', 'desk-rev');
    expect(recipients([a, b]).map((g) => g.options[0]?.label)).toEqual(['Everyone in desk-rev']);
    expect(recipients([b, a]).map((g) => g.options[0]?.label)).toEqual(['Everyone in desk-rev']);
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
    act(() => { toButton().click(); });
    act(() => { item('claude · amber').click(); });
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

  it('keeps an interrupted post apart from drafts and checks whose words appeared in this conversation', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise(() => {}));
    setTeamChatPostAccess({ post });
    const draw = (messages: MessageModel[] = []) => act(() => root.render(<TeamChatComposer fleet={fleet} messages={messages} />));
    draw();
    type(host.querySelector('textarea')!, 'check this');
    await act(async () => { send().click(); });
    expect(saveReloadDrafts()).toBe('busy');
    window.dispatchEvent(new Event('pagehide'));
    const snapshot = sessionStorage.getItem('agora.reloadDrafts.v1')!;
    window.dispatchEvent(new Event('pageshow'));
    act(() => root.unmount());
    clearReloadDrafts();
    sessionStorage.setItem('agora.reloadDrafts.v1', snapshot);
    root = createRoot(host);
    const row: MessageModel = { from: '', to: '#team', body: 'check this', atMs: 1, crossMachine: false,
      person: { messageId: 'check-1', personId: 'me', name: '', delivered: 1, projectId: 'p1' } };
    draw([row]);
    const note = () => host.querySelector('[data-team-check]');
    expect(note()?.textContent).toContain('Check Team chat');
    expect(note()?.textContent).toContain('check this');
    expect(host.querySelector('textarea')!.value).toBe('');
    expect(send().disabled).toBe(true);
    act(() => markMine('check-1'));
    draw([{ ...row, toId: 'n/a' }, { ...row, person: { ...row.person!, projectId: 'p2' } }]);
    expect(note()?.textContent).toContain('Check Team chat');
    draw([row]);
    expect(note()?.textContent).toContain('same text');
    expect(post).toHaveBeenCalledTimes(1);
    type(host.querySelector('textarea')!, 'new draft');
    act(() => note()!.querySelector('button')!.click());
    expect(note()).toBeNull();
    expect(host.querySelector('textarea')!.value).toBe('new draft');
    expect(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '').not.toContain('check this');
  });

  it('keeps only the interrupted copy after changing rooms and forgets it on Lock', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise(() => {}));
    setTeamChatPostAccess({ post });
    const room = (projectId: string) => act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId }} place="chat" />));
    room('p1');
    type(host.querySelector('textarea')!, 'original');
    await act(async () => { send().click(); });
    room('p2');
    window.dispatchEvent(new Event('pagehide'));
    const snapshot = sessionStorage.getItem('agora.reloadDrafts.v1')!;
    window.dispatchEvent(new Event('pageshow'));
    expect(snapshot).toContain('team-check:chat:');
    expect(snapshot).not.toContain('team-chat:chat:');
    act(() => root.unmount());
    clearReloadDrafts();
    sessionStorage.setItem('agora.reloadDrafts.v1', snapshot);
    root = createRoot(host);
    room('p2');
    expect(host.querySelector('[data-team-check]')?.textContent).toContain('Everyone in agora');
    act(() => clearReloadDrafts());
    expect(host.querySelector('[data-team-check]')).toBeNull();
    expect(post).toHaveBeenCalledTimes(1);
  });

  it('removes the temporary copy if the answer arrives while hidden', async () => {
    let finish!: () => void;
    setTeamChatPostAccess({ post: () => new Promise(resolve => { finish = () => resolve({ messageId: 'done', delivered: 1 }); }) });
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    type(host.querySelector('textarea')!, 'answered');
    await act(async () => { send().click(); });
    window.dispatchEvent(new Event('pagehide'));
    expect(sessionStorage.getItem('agora.reloadDrafts.v1')).toContain('answered');
    await act(async () => finish());
    expect(sessionStorage.getItem('agora.reloadDrafts.v1') ?? '').not.toContain('answered');
    window.dispatchEvent(new Event('pageshow'));
  });

  it('restores a draft with its original recipient and retry key after Reload', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>().mockRejectedValueOnce({ code: 'rate.limited' })
      .mockResolvedValueOnce({ messageId: 'restored', delivered: 1 });
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} place="chat" />));
    act(() => { toButton().click(); });
    act(() => { item('claude · amber').click(); });
    type(host.querySelector('textarea')!, 'unsent');
    await act(async () => { send().click(); });
    expect(saveReloadDrafts()).toBeUndefined();

    act(() => root.unmount());
    root = createRoot(host);
    act(() => root.render(<TeamChatComposer fleet={fleet} place="chat" />));
    expect(host.querySelector('textarea')?.value).toBe('unsent');
    expect(toButton().textContent).toContain('claude · amber');
    await act(async () => { send().click(); });
    expect(post).toHaveBeenNthCalledWith(2, 'p2', 'n/c', 'unsent', post.mock.calls[0]?.[3]);
  });

  // t-4240: the recipient is the window's own menu (as "All projects ▾"), not the browser's select: the project names head their groups,
  // the chosen one is checked, the keyboard opens it (ArrowDown), and it cannot change while a post is on its way.
  it('chooses the recipient in the window\'s own menu, grouped by project', async () => {
    let done: (v: { messageId: string; delivered: number }) => void = () => {};
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise((r) => { done = r; }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    expect(host.querySelector('select')).toBeNull();
    expect(toButton().getAttribute('aria-label')).toBe('To: Everyone in agora');
    expect(toButton().textContent).toContain('Everyone in agora');
    act(() => { toButton().dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })); });
    expect([...document.querySelectorAll('[role="menu"] [data-menu-heading]')].map((h) => h.textContent)).toEqual(['agora', 'blog']);
    expect([...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')].map((b) => [b.textContent, b.getAttribute('aria-checked')])).toEqual([
      ['Everyone in agora', 'true'], ['claude · plum', 'false'], ['codex · teal', 'false'], ['Everyone in blog', 'false'], ['claude · amber', 'false'],
    ]);
    act(() => { item('Everyone in blog').click(); });
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(toButton().getAttribute('aria-label')).toBe('To: Everyone in blog');
    type(host.querySelector('textarea')!, 'hello');
    act(() => { send().click(); });
    expect(post).toHaveBeenCalledWith('p2', '', 'hello', expect.any(String));
    expect(toButton().disabled).toBe(true);
    await act(async () => { done({ messageId: 'tc-3', delivered: 1 }); });
    expect(toButton().disabled).toBe(false);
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

// t-4360: under a room the composer writes to that room's Everyone; a draft keeps the target it was typed for.
describe('the Team chat composer in a room (t-4360)', () => {
  it('writes to the room’s Everyone, two spellings of its project id as one', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(async () => ({ messageId: 'tc-1', delivered: 1 }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in blog');
    type(host.querySelector('textarea')!, 'hi');
    await act(async () => { send().click(); });
    expect(post).toHaveBeenCalledWith('p2', '', 'hi', expect.any(String));
  });

  it('never retargets a typed draft when another room is chosen, and follows the room again once it is sent', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(async () => ({ messageId: 'tc-1', delivered: 1 }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(host.querySelector('textarea')!, 'for the blog');
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p1' }} />));
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in blog');
    await act(async () => { send().click(); });
    expect(post).toHaveBeenLastCalledWith('p2', '', 'for the blog', expect.any(String));
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
  });

  // F518902: a post that went while another room was chosen leaves the box; else it reads as unsent and, once touched, goes twice.
  it('clears a post that went while another room was chosen, and its target follows the room again', async () => {
    let answer: (r: { messageId: string; delivered: number }) => void = () => {};
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise((r) => { answer = r; }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(host.querySelector('textarea')!, 'for the blog');
    await act(async () => { send().click(); });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p1' }} />));
    await act(async () => { answer({ messageId: 'tc-1', delivered: 1 }); });
    expect(host.querySelector('textarea')!.value).toBe('');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
  });

  it('keeps other words typed after the room change when the first post\'s answer comes', async () => {
    let answer: (r: { messageId: string; delivered: number }) => void = () => {};
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise((r) => { answer = r; }));
    setTeamChatPostAccess({ post });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(host.querySelector('textarea')!, 'for the blog');
    await act(async () => { send().click(); });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p1' }} />));
    type(host.querySelector('textarea')!, 'for the blog, and more');
    await act(async () => { answer({ messageId: 'tc-1', delivered: 1 }); });
    expect(host.querySelector('textarea')!.value).toBe('for the blog, and more');
  });

  it('is not there for a room no running agent offers, so it never falls back to another project', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p9' }} />));
    expect(host.querySelector('form')).toBeNull();
  });

  it('sends nowhere once the target it was typed for is gone, until another is picked', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(host.querySelector('textarea')!, 'for the blog');
    act(() => root.render(<TeamChatComposer fleet={fleet.filter((a) => a.projectId !== 'p2')} />));
    expect(send().disabled).toBe(true);
    expect(status()).toBe('That agent is not running in this project any more.');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Choose');
  });

  // t-6063: the phone's message screen folds the composer to one line until Reply.
  it('folded, is one line saying whom it replies to, opens on it, and stays open while it holds a draft', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    const onOpen = vi.fn();
    const draw = (open: boolean, nonce = 0) => act(() => root.render(
      <TeamChatComposer fleet={fleet} place="chat" replyToAgentId="n/b" replyNonce={nonce} folded={{ open, onOpen }} />,
    ));
    draw(false);
    const bar = host.querySelector<HTMLButtonElement>('[data-team-composer-bar]');
    expect(bar?.textContent).toBe('Reply to codex · teal');
    expect(host.querySelector('form')).toBeNull();
    act(() => bar!.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
    draw(true, 1);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('codex · teal');
    expect(document.activeElement).toBe(host.querySelector('textarea'));
    type(host.querySelector('textarea')!, 'Looks good.');
    // Folded again (another message) with a draft: the draft stays in sight.
    draw(false, 1);
    expect(host.querySelector<HTMLTextAreaElement>('textarea')?.value).toBe('Looks good.');
    type(host.querySelector('textarea')!, '');
    expect(host.querySelector('[data-team-composer-bar]')).not.toBeNull();
  });

  it('keeps the picked recipient when fleet updates without a new replyNonce (F516907)', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    const draw = (f: AgentTileModel[], nonce: number) => act(() => root.render(
      <TeamChatComposer fleet={f} place="chat" replyToAgentId="n/b" replyNonce={nonce} folded={{ open: true, onOpen: vi.fn() }} />,
    ));
    draw(fleet, 1);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('codex · teal');
    act(() => toButton().click());
    const item = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"], [role="menuitem"]'))
      .find((b) => b.textContent?.includes('claude · plum'));
    act(() => item!.click());
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('claude · plum');
    draw(fleet.map((a) => ({ ...a })), 1);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('claude · plum');
    draw(fleet.map((a) => ({ ...a })), 2);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('codex · teal');
  });

  // t-11057: a room's composer writes to the room; Reply on one message aims it at that message's sender and says so, with a × back to
  // the room; sending the reply goes back to the room too.
  it('in a room, says whom a reply goes to, goes back to the room on its ×, and after the reply is sent', async () => {
    const post = vi.fn<TeamChatPostAccess['post']>(async () => ({ messageId: 'tc-r', delivered: 1 }));
    setTeamChatPostAccess({ post });
    const draw = (nonce: number) => act(() => root.render(
      <TeamChatComposer fleet={fleet} place="chat" room={{ projectId: 'p1' }} replyToAgentId="n/b" replyNonce={nonce} replySubject="Release status" />));
    draw(0);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
    expect(host.querySelector('[data-team-reply]')).toBeNull();
    draw(1);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('codex · teal');
    expect(host.querySelector('[data-team-reply]')?.textContent).toBe('Reply to codex · teal · Release status');
    const cancel = host.querySelector<HTMLButtonElement>('[data-team-reply-cancel]')!;
    expect(cancel.getAttribute('aria-label')).toBe('Write to Everyone in agora instead');
    act(() => cancel.click());
    expect(host.querySelector('[data-team-reply]')).toBeNull();
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
    draw(2);
    type(host.querySelector('textarea')!, 'on it');
    await act(async () => { send().click(); });
    expect(post).toHaveBeenCalledWith('p1', 'n/b', 'on it', expect.any(String));
    expect(host.querySelector('[data-team-reply]')).toBeNull();
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
  });

  // agent-272's read (t-11057): in All messages the target is the room of the message being read, never another project's; a message
  // no running agent's project holds leaves the target to the person.
  it('in All messages, follows the open message\'s room, and has no target for a message no room offers', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    const draw = (projectId: string | undefined) => act(() => root.render(<TeamChatComposer fleet={fleet} place="chat" follow={{ projectId }} />));
    draw('p2');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in blog');
    draw('p1');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Everyone in agora');
    draw('gone');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Choose');
    expect(status()).toBe('Choose whom to write to.');
    type(host.querySelector('textarea')!, 'hello');
    expect(send().disabled).toBe(true);
    draw(undefined);
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('Choose');
  });
});

// F518903: a draft is kept in memory while its composer is not drawn (another tab, another place), by place and by the room of the project
// it is for, with its target and its key; gone once sent and on sign-out; a post on its way is settled by its answer (as F518901).
describe('the Team chat composer keeps a draft while it is not drawn (F518903)', () => {
  const box = () => host.querySelector('textarea')!;
  const away = () => act(() => root.render(<div />));
  const answering = () => {
    const answers: ((r: { messageId: string; delivered: number }) => void)[] = [];
    const fails: ((e: unknown) => void)[] = [];
    const post = vi.fn<TeamChatPostAccess['post']>(() => new Promise((r, j) => { answers.push(r); fails.push(j); }));
    setTeamChatPostAccess({ post });
    const settle = (f: () => void) => act(async () => { f(); for (let i = 0; i < 5; i++) await Promise.resolve(); });
    return { post, ok: () => settle(() => answers.at(-1)?.({ messageId: 'tc', delivered: 1 })), fail: () => settle(() => fails.at(-1)?.({ code: 'rate.limited' })) };
  };

  it('finds the draft again, with its target and key, after another tab', async () => {
    const { post, ok } = answering();
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    act(() => { toButton().click(); });
    act(() => { item('claude · amber').click(); });
    type(box(), 'look at this');
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    expect(box().value).toBe('look at this');
    expect(host.querySelector('[data-team-to]')?.textContent).toBe('claude · amber');
    await act(async () => { send().click(); });
    await ok();
    expect(post.mock.calls.map((c) => [c[0], c[1], c[2]])).toEqual([['p2', 'n/c', 'look at this']]);
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} />));
    expect(box().value).toBe('');
  });

  it('keeps it by the room it was written for, never in another project\'s room, and forgets it on sign-out', () => {
    setTeamChatPostAccess({ post: vi.fn<TeamChatPostAccess['post']>() });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(box(), 'for the blog');
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p1' }} />));
    expect(box().value).toBe('');
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('for the blog');
    away();
    clearReloadDrafts();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('');
  });

  it('a post left on its way: one that went is not kept, one that did not is the draft again, retried under its key', async () => {
    for (const went of [true, false]) {
      const { post, ok, fail } = answering();
      act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
      type(box(), 'for the blog');
      await act(async () => { send().click(); });
      away();
      await (went ? ok() : fail());
      act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
      expect(box().value, String(went)).toBe(went ? '' : 'for the blog');
      if (!went) {
        await act(async () => { send().click(); });
        expect(post.mock.calls[1]?.[3]).toBe(post.mock.calls[0]?.[3]);
      }
      away();
      clearReloadDrafts();
    }
  });

  // Lock, a sign-out or a refused token forget the drafts before the composer goes: its unmount and a late answer then keep nothing.
  it('keeps nothing when the drafts were forgotten before it went', () => {
    setTeamChatPostAccess({ post: vi.fn<TeamChatPostAccess['post']>() });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(box(), 'for the blog');
    clearReloadDrafts();
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('');
  });
  it('keeps nothing from a post whose failure comes after the drafts were forgotten, for the next person', async () => {
    const { fail } = answering();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(box(), 'secret');
    await act(async () => { send().click(); });
    clearReloadDrafts();
    away();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('');
    away();
    await fail();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('');
  });

  it('after a room change while it was on its way, a box left with the post that then went is not kept', async () => {
    const { ok } = answering();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    type(box(), 'for the blog');
    await act(async () => { send().click(); });
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p1' }} />));
    away();
    await ok();
    act(() => root.render(<TeamChatComposer fleet={fleet} room={{ projectId: 'p2' }} />));
    expect(box().value).toBe('');
  });
});
