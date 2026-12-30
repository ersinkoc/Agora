// @vitest-environment jsdom
// t-13750: the words typed in a chat the person then left (another agent opened) outlive a reload of the page, as the open chat's do
// (F518531), in this tab only and gone with the session; at most LEFT_DRAFTS_MAX of them, and none too long to keep whole.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { clearReloadDrafts, LEFT_DRAFT_MAX_CHARS, LEFT_DRAFTS_MAX } from '../net/reloadDrafts';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); sessionStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); clearReloadDrafts(); });

const agent = (id: string): AgentTileModel => ({ id, name: id, accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false });
const source = (): ChatSource => ({ connect(on) { on([], true); return { close() {} }; } });
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;
const type = (v: string) => act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box(), v); box().dispatchEvent(new Event('input', { bubbles: true })); });
const open = (id: string, src: ChatSource) => act(() => root.render(<PromptBox key={id} agent={agent(id)} source={src} send={async () => true} />));
// A reload: the page and its memory go; this tab's storage stays.
const reload = () => { window.dispatchEvent(new Event('pagehide')); act(() => root.unmount()); root = createRoot(host); };

describe("a chat's draft after the person left it", () => {
  it('comes back after a reload, as the open chat\'s does', () => {
    const [a, b] = [source(), source()];
    open('n/a', a);
    type('half a thought for a');
    open('n/b', b);
    type('words for b');
    reload();
    open('n/a', source());
    expect(box().value).toBe('half a thought for a');
    open('n/b', source());
    expect(box().value).toBe('words for b');
  });

  // t-13925: opening Settings takes the chat off the screen. In 0.3.97 a reload made there lost its words (mended in 0.3.98 by t-13750).
  it('comes back after the language was changed in Settings and the page reloaded there', () => {
    open('n/a', source());
    type('words of an offline chat');
    act(() => root.render(<p>Settings</p>));
    act(() => setLanguage('tr'));
    reload();
    open('n/a', source());
    expect(box().value).toBe('words of an offline chat');
  });

  // t-17828: the agent ended while the person was elsewhere.
  it('is there to read, not to send, when its agent has ended meanwhile, also after a reload', () => {
    const a = source();
    const ended = (src: ChatSource) => act(() => root.render(<PromptBox key="n/a" agent={{ ...agent('n/a'), closed: true }} source={src} send={async () => true} />));
    open('n/a', a);
    type('half a thought for a');
    open('n/b', source());
    ended(a);
    expect(box()?.value).toBe('half a thought for a');
    expect(box()?.readOnly).toBe(true);
    expect(host.querySelector('[data-send]')).toBeNull();
    open('n/b', source());
    reload();
    ended(source());
    expect(box()?.value).toBe('half a thought for a');
    // Running again, it is the draft it was.
    const again = source();
    open('n/b', source());
    open('n/a', again);
    expect(box()?.readOnly).toBe(false);
  });

  it('is gone with the session (Lock, sign-out)', () => {
    open('n/a', source());
    type('for a');
    open('n/b', source());
    clearReloadDrafts();
    reload();
    open('n/a', source());
    expect(box().value).toBe('');
  });

  it('does not bring back a sent message: a draft kept when only the chat source changed is forgotten once the box is left empty', async () => {
    const send = async () => true;
    act(() => root.render(<PromptBox key="n/a" agent={agent('n/a')} source={source()} send={send} />));
    type('sent in the end');
    // A new source for the same composer: its draft cleanup runs while it stays drawn.
    act(() => root.render(<PromptBox key="n/a" agent={agent('n/a')} source={source()} send={send} />));
    act(() => { (host.querySelector('form') as HTMLFormElement).requestSubmit(); });
    for (let i = 0; i < 5; i++) await act(async () => { await Promise.resolve(); });
    expect(box().value).toBe('');
    open('n/b', source());
    reload();
    open('n/a', source());
    expect(box().value).toBe('');
  });

  it(`keeps at most ${LEFT_DRAFTS_MAX}, the newest, and none longer than it can keep whole`, () => {
    for (let i = 0; i <= LEFT_DRAFTS_MAX; i++) { open(`n/a${i}`, source()); type(`draft ${i}`); }
    open('n/long', source());
    type('y'.repeat(LEFT_DRAFT_MAX_CHARS + 1));
    open('n/last', source());
    reload();
    open('n/a0', source());
    expect(box().value).toBe(''); // the oldest went
    open(`n/a${LEFT_DRAFTS_MAX}`, source());
    expect(box().value).toBe(`draft ${LEFT_DRAFTS_MAX}`);
    open('n/long', source());
    expect(box().value).toBe('');
  });
});
