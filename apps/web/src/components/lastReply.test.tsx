// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { LAST_REPLY_CAPABILITY, lastReplyAsk, lastReplyReasonKey, offersLastReply, type LastReplyAnswer } from '../net/lastReply';
import { MAX_OFFER, showableText } from '../terminal/clipboard';
import { CloseAgentMenu } from './CloseAgent';
import { ClipboardShare } from './clipboardShare';
import { copyHistory } from '../net/copyHistory';
import { LastReplyContext, LastReplyDialog, type LastReplyAccess } from './LastReply';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); lastReplyAsk.cancel(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); lastReplyAsk.cancel(); document.body.replaceChildren(); vi.unstubAllGlobals(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n1/a-1', machineId: 'n1', kind: 'wrongstack', name: 'WrongStack', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: true, ...over });
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const click = (el: Element | null | undefined) => { if (!el) throw new Error('missing element'); act(() => { (el as HTMLElement).click(); }); };
const byText = (text: string, scope: ParentNode = document) => [...scope.querySelectorAll('button,[role=menuitem],[role=menuitemcheckbox]')].find((b) => b.textContent?.trim() === text);
const dialog = () => document.querySelector('[data-last-reply]') as HTMLElement | null;
const access = (answer: LastReplyAnswer, offered = true) => ({ offered: vi.fn(() => offered), read: vi.fn(async () => answer) }) satisfies LastReplyAccess;

describe('Copy last reply: when it is offered', () => {
  const caps = (list?: string[]) => () => list;
  it('only for a running agent whose machine publishes the capability and whose kind has a reply reader', () => {
    const yes = () => true;
    expect(offersLastReply(agent(), caps([LAST_REPLY_CAPABILITY]), yes)).toBe(true);
    expect(offersLastReply(agent({ closed: true }), caps([LAST_REPLY_CAPABILITY]), yes)).toBe(false);
    expect(offersLastReply(agent({ machineId: undefined }), caps([LAST_REPLY_CAPABILITY]), yes)).toBe(false);
    expect(offersLastReply(agent({ kind: undefined }), caps([LAST_REPLY_CAPABILITY]), yes)).toBe(false);
    // An older machine (no capability, or none reported) and a kind without `[reply]`.
    expect(offersLastReply(agent(), caps(['agent.default_login.v1']), yes)).toBe(false);
    expect(offersLastReply(agent(), caps(undefined), yes)).toBe(false);
    const kindReplies = vi.fn((node: string, kind: string) => node === 'n1' && kind === 'claude');
    expect(offersLastReply(agent(), caps([LAST_REPLY_CAPABILITY]), kindReplies)).toBe(false);
    expect(kindReplies).toHaveBeenCalledWith('n1', 'wrongstack');
    // An agent a person started by hand inside a Shell is read by the Shell's kind, which has no reader.
    const inShell = vi.fn((_node: string, kind: string) => kind === 'claude-code');
    expect(offersLastReply(agent({ kind: 'claude-code', hostKind: 'shell' }), caps([LAST_REPLY_CAPABILITY]), inShell)).toBe(false);
    expect(inShell).toHaveBeenCalledWith('n1', 'shell');
  });

  it('says why there is nothing to show in the web\'s own words, never the code', () => {
    expect(lastReplyReasonKey('agent.no_reply')).toBe('last-reply-none');
    expect(lastReplyReasonKey('agent.reply_unsupported')).toBe('last-reply-unsupported');
    // An older machine and a kind without a reader are told apart: only the first is fixed by an update.
    expect(lastReplyReasonKey('protocol.capability_missing')).toBe('last-reply-old');
    expect(lastReplyReasonKey('agent.not_found')).toBe('last-reply-gone');
    expect(lastReplyReasonKey('something.new')).toBe('last-reply-failed');
  });

  it('is in the agent\'s menu where it is offered, and choosing it opens the dialog for that agent', () => {
    const a = access({ text: 'x', cut: false });
    act(() => root.render(<LastReplyContext.Provider value={a}><CloseAgentMenu agent={agent()} /></LastReplyContext.Provider>));
    click(host.querySelector('button[aria-haspopup=menu]'));
    click(byText(t('last-reply-copy')));
    expect(lastReplyAsk.get()).toBe('n1/a-1');
  });

  it('is not in the menu where it is not offered (and without a hub the menu has nothing to show for it)', () => {
    act(() => root.render(<LastReplyContext.Provider value={access({ text: 'x', cut: false }, false)}><CloseAgentMenu agent={agent()} /></LastReplyContext.Provider>));
    expect(host.querySelector('button[aria-haspopup=menu]')).toBeNull();
    act(() => root.render(<CloseAgentMenu agent={agent()} />));
    expect(host.querySelector('button[aria-haspopup=menu]')).toBeNull();
  });
});

describe('Copy last reply: the dialog', () => {
  const show = async (answer: LastReplyAnswer, agents = [agent()], share?: React.ContextType<typeof ClipboardShare>) => {
    const a = access(answer);
    act(() => root.render(<ClipboardShare.Provider value={share}>
      <LastReplyDialog agents={agents} access={a} />
    </ClipboardShare.Provider>));
    expect(dialog()).toBeNull();
    act(() => lastReplyAsk.ask('n1/a-1'));
    await flush();
    return a;
  };

  it('shows the whole reply with its line count and what a pasted line does, and copies it only on Copy', async () => {
    const writeText = vi.fn(async () => undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const reply = Array.from({ length: 120 }, (_, i) => `line ${i + 1}`).join('\r\n');
    const a = await show({ text: reply, cut: false });
    expect(a.read).toHaveBeenCalledTimes(1);
    const box = dialog()!;
    expect(box.querySelector('h2')?.textContent).toBe(t('last-reply-title', { name: 'WrongStack' }));
    // `\r\n` is one line break, as in the clipboard offer.
    const normal = reply.replace(/\r\n/g, '\n');
    expect(box.querySelector('pre')?.textContent).toBe(normal);
    expect(box.textContent).toContain(`(120 lines, ${normal.length} characters)`);
    expect(box.textContent).toContain(t('terminal-copy-offer-lines-warning', { lines: 120 }));
    expect(box.textContent).not.toContain(t('last-reply-cut'));
    expect(writeText).not.toHaveBeenCalled();
    click(byText(t('last-reply-copy-button'), box));
    await flush();
    expect(writeText).toHaveBeenCalledWith(normal);
    expect(dialog()).toBeNull();
    // t-6197: the Clipboard tab lists it as the agent's, not as "This window" (the dialog's Copy is outside the agent's pane).
    expect(copyHistory.state().items[0]).toMatchObject({ text: normal, source: 'WrongStack' });
    copyHistory.clear();
  });

  it('stages the reviewed reply and its agent only when Copy to your devices is pressed', async () => {
    const writeText = vi.fn(async () => undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const share = vi.fn(() => true);
    await show({ text: 'one\r\ntwo', cut: false }, [agent()], share);
    expect(share).not.toHaveBeenCalled();
    click(byText(t('clipboard-window-copy-devices'), dialog()!));
    expect(share).toHaveBeenCalledWith({ text: 'one\ntwo', source: { agent: 'WrongStack' } });
    expect(writeText).not.toHaveBeenCalled();
    expect(dialog()).toBeNull();

    await show({ text: 'one line', cut: false }, [agent()], share);
    click(byText(t('last-reply-copy-button'), dialog()!));
    await flush();
    expect(writeText).toHaveBeenCalledWith('one line');
    expect(share).toHaveBeenCalledTimes(1);
  });

  it('keeps sharing unavailable without enrollment or for refused or oversized text', async () => {
    const action = () => byText(t('clipboard-window-copy-devices'), dialog()!);
    const share = vi.fn(() => true);
    await show({ text: 'local only', cut: false });
    expect(action()).toBeUndefined();
    act(() => lastReplyAsk.cancel());

    await show({ text: 'bad\u202e', cut: false }, [agent()], share);
    expect(action()).toBeUndefined();
    act(() => lastReplyAsk.cancel());

    await show({ text: '🧪'.repeat(16_384) + 'x', cut: false }, [agent()], share);
    expect(action()).toBeUndefined();
    expect(byText(t('last-reply-copy-button'), dialog()!)).toBeDefined();
    act(() => lastReplyAsk.cancel());

    await show({ text: '🧪'.repeat(16_384), cut: false }, [agent()], share);
    expect(action()).toBeDefined();
    expect(share).not.toHaveBeenCalled();
  });

  it('Close copies nothing, and a reply that was cut says so', async () => {
    const writeText = vi.fn(async () => undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    await show({ text: 'done\n', cut: true });
    expect(dialog()!.textContent).toContain(t('last-reply-cut'));
    expect(dialog()!.textContent).toContain(t('terminal-copy-offer-ends-with-break'));
    click(byText(t('last-reply-close'), dialog()!));
    expect(dialog()).toBeNull();
    expect(writeText).not.toHaveBeenCalled();
  });

  it('a reply with hidden or direction-changing characters is shown spelled out and never offered for copying', async () => {
    await show({ text: 'run this‮ hs.lave​', cut: false });
    const box = dialog()!;
    expect(box.textContent).toContain(t('last-reply-refused'));
    expect(box.querySelector('pre')?.textContent).toBe('run this\\u{202e} hs.lave\\u{200b}');
    expect(byText(t('last-reply-copy-button'), box)).toBeUndefined();
  });

  it('cuts a longer answer than an offer may be, on a character, and says so', async () => {
    await show({ text: 'é'.repeat(MAX_OFFER), cut: false });
    const shown = dialog()!.querySelector('pre')?.textContent ?? '';
    expect(shown.length).toBe(MAX_OFFER / 2);
    expect(dialog()!.textContent).toContain(t('last-reply-cut'));
  });

  // agent-113's decision on ADR-0150 with T106: an emoji sequence is offered; a joiner outside one still refuses the reply.
  it('offers a reply with emoji sequences, and refuses one with a stray joiner', async () => {
    const reply = 'Done \u2714\ufe0f \u{1f469}\u200d\u{1f4bb}';
    await show({ text: reply, cut: false });
    expect(dialog()!.querySelector('pre')?.textContent).toBe(reply);
    expect(byText(t('last-reply-copy-button'), dialog()!)).toBeDefined();
    act(() => lastReplyAsk.cancel());
    await show({ text: 'a\u200db', cut: false });
    expect(dialog()!.textContent).toContain(t('last-reply-refused'));
    expect(byText(t('last-reply-copy-button'), dialog()!)).toBeUndefined();
  });

  it('says why when there is no reply, in words', async () => {
    await show({ code: 'agent.no_reply' });
    expect(dialog()!.textContent).toContain(t('last-reply-none', { name: 'WrongStack' }));
    expect(dialog()!.querySelector('pre')).toBeNull();
    expect(byText(t('last-reply-copy-button'), dialog()!)).toBeUndefined();
  });

  it('a browser that refuses the copy says so and keeps the dialog open', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: vi.fn(async () => { throw new Error('denied'); }) } });
    await show({ text: 'one line', cut: false });
    click(byText(t('last-reply-copy-button'), dialog()!));
    await flush();
    expect(dialog()!.textContent).toContain(t('last-reply-copy-failed'));
  });

  it('an answer for an agent asked before is never shown for another', async () => {
    let answerFirst: (a: LastReplyAnswer) => void = () => {};
    const read = vi.fn((a: AgentTileModel) => a.id === 'n1/a-1' ? new Promise<LastReplyAnswer>((r) => { answerFirst = r; }) : Promise.resolve({ text: 'second reply', cut: false }));
    act(() => root.render(<LastReplyDialog agents={[agent(), agent({ id: 'n1/a-2', name: 'Other' })]} access={{ offered: () => true, read }} />));
    act(() => lastReplyAsk.ask('n1/a-1'));
    act(() => lastReplyAsk.ask('n1/a-2'));
    await flush();
    answerFirst({ text: 'first reply', cut: false });
    await flush();
    expect(dialog()!.querySelector('pre')?.textContent).toBe('second reply');
  });
});

it('the clipboard check keeps line breaks and tabs and refuses a lone carriage return', () => {
  expect(showableText('a\r\nb\tc')).toBe('a\nb\tc');
  expect(showableText('a\rb')).toBeUndefined();
  expect(showableText('\n\t')).toBeUndefined();
});
