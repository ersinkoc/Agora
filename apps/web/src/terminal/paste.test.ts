import { describe, expect, it, vi } from 'vitest';
import { PasteGate, pasteLines, type PasteConfirm } from './paste';

describe('pasted line counts', () => {
  it('counts CR, LF and CRLF as logical breaks without counting a final empty line', () => {
    for (const [text, lines] of [
      ['', 1], ['one', 1], ['one\n', 1], ['one\r', 1], ['one\r\n', 1],
      ['one\ntwo', 2], ['one\rtwo', 2], ['one\r\ntwo\r\n', 2],
      ['one\r\ntwo\rthree\nfour\n', 4], ['\n', 1], ['\r\n', 1], ['\n\n', 2], ['\n\r', 2], ['\r\n\r\n', 2],
    ] as const) expect(pasteLines(text), JSON.stringify(text)).toBe(lines);
  });
});

describe('terminal paste confirmation', () => {
  const setup = () => {
    const gate = new PasteGate();
    const send = vi.fn<(text: string) => void>();
    const confirm = vi.fn<PasteConfirm>();
    const paste = (text: string, bracketed = false) => gate.paste(text, bracketed, send, confirm);
    const decide = (yes: boolean, index = 0) => confirm.mock.calls[index]?.[1](yes);
    return { gate, send, confirm, paste, decide };
  };

  it('sends an ordinary one-line paste immediately, after cleaning, and ignores empty text', () => {
    const { paste, send, confirm } = setup();
    paste('héllo\tworld ✓\x1b[201~\u009b31m\x00');
    expect(send.mock.calls).toEqual([['héllo\tworld ✓[201~31m']]);
    paste(''); paste('\x1b\x00\u009b');
    expect(send).toHaveBeenCalledTimes(1);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('lets a bracketed multi-line paste through, with no ESC or C1 that could end its framing', () => {
    const { paste, send, confirm } = setup();
    paste('a\x1b[201~do something\r\nb\u009b', true);
    expect(send.mock.calls).toEqual([['a[201~do something\r\nb']]);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('sends no part of an unbracketed paste before the answer, including a final or lone break', () => {
    for (const text of ['one\ntwo', 'one\rtwo', 'one\r\ntwo', 'one\n', 'one\r', 'one\r\n', '\n', '\r', '\r\n']) {
      const { paste, send, confirm, decide } = setup();
      paste(text);
      expect(confirm.mock.calls[0]?.[0], JSON.stringify(text)).toBe(text);
      expect(send).not.toHaveBeenCalled();
      decide(true);
      expect(send.mock.calls).toEqual([[text]]);
    }
  });

  it('asks about and sends exactly the same sanitized text', () => {
    const { paste, send, confirm, decide } = setup();
    paste('a\x1b[201~\x07\x00\u009b31m\nb');
    expect(confirm.mock.calls[0]?.[0]).toBe('a[201~31m\nb');
    expect(send).not.toHaveBeenCalled();
    decide(true);
    expect(send.mock.calls).toEqual([['a[201~31m\nb']]);
  });

  it('fails closed without a confirmation handler and can accept a later paste', () => {
    const { gate, send, paste, confirm, decide } = setup();
    gate.paste('one\ntwo', false, send);
    expect(send).not.toHaveBeenCalled();
    paste('new\npaste');
    expect(confirm.mock.calls[0]?.[0]).toBe('new\npaste');
    decide(true);
    expect(send.mock.calls).toEqual([['new\npaste']]);
  });

  it('never replaces a pending paste, and blocks even safe pastes until it is answered', () => {
    const { paste, send, confirm, decide } = setup();
    paste('first\npaste');
    paste('replacement\npaste'); paste('one line'); paste('bracketed\npaste', true);
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(send).not.toHaveBeenCalled();
    decide(true);
    expect(send.mock.calls).toEqual([['first\npaste']]);
    paste('next');
    expect(send.mock.calls).toEqual([['first\npaste'], ['next']]);
  });

  it('cancels without sending and makes each answer one-shot, even after another question opened', () => {
    const { paste, send, confirm, decide } = setup();
    paste('first\npaste'); decide(false); decide(true);
    expect(send).not.toHaveBeenCalled();
    paste('second\npaste');
    expect(confirm).toHaveBeenCalledTimes(2);
    decide(false); // The first question cannot resolve the second.
    paste('third\npaste');
    expect(confirm).toHaveBeenCalledTimes(2);
    decide(true, 1); decide(true, 1); decide(false, 1);
    expect(send.mock.calls).toEqual([['second\npaste']]);
  });

  it('an answer and every later paste are inert after this renderer is disposed', () => {
    const { gate, paste, send, confirm, decide } = setup();
    paste('old\nterminal');
    gate.dispose();
    decide(true); decide(true);
    paste('plain'); paste('new\npaste'); paste('bracketed\npaste', true);
    expect(send).not.toHaveBeenCalled();
    expect(confirm).toHaveBeenCalledTimes(1);
  });

  it('uses the send callback at approval, so the renderer can use the program\'s current framing', () => {
    const gate = new PasteGate();
    const confirm = vi.fn<PasteConfirm>();
    const sent: string[] = [];
    let bracketed = false;
    gate.paste('one\ntwo', bracketed, (text) => sent.push(bracketed ? `\x1b[200~${text}\x1b[201~` : text), confirm);
    bracketed = true;
    confirm.mock.calls[0]?.[1](true);
    expect(sent).toEqual(['\x1b[200~one\ntwo\x1b[201~']);
  });
});
