import { describe, expect, it } from 'vitest';
import { altImageKey, BAR_KEYS, clipboardImages, ctrlChar, keyBytes, withCtrl } from './keys';

describe('key bar bytes (ADR-0067 rung 2)', () => {
  it('sends Esc and Tab as themselves', () => {
    expect(keyBytes('esc')).toBe('\x1b');
    expect(keyBytes('tab')).toBe('\t');
    // Ctrl changes neither.
    expect(keyBytes('esc', { ctrl: true })).toBe('\x1b');
    expect(keyBytes('tab', { ctrl: true })).toBe('\t');
  });

  it('sends arrows in the cursor mode the program asked for', () => {
    expect(['up', 'down', 'right', 'left'].map((k) => keyBytes(k as 'up'))).toEqual(['\x1b[A', '\x1b[B', '\x1b[C', '\x1b[D']);
    expect(['up', 'down', 'right', 'left'].map((k) => keyBytes(k as 'up', { appCursor: true }))).toEqual(['\x1bOA', '\x1bOB', '\x1bOC', '\x1bOD']);
  });

  it('sends Ctrl+arrow with the modifier, whatever the cursor mode', () => {
    expect(keyBytes('left', { ctrl: true })).toBe('\x1b[1;5D');
    expect(keyBytes('right', { ctrl: true, appCursor: true })).toBe('\x1b[1;5C');
  });

  it('has the keys the rung names, Esc first', () => {
    expect(BAR_KEYS).toEqual(['esc', 'tab', 'left', 'up', 'down', 'right']);
  });

  it('turns a typed character into its control code', () => {
    expect(ctrlChar('c')).toBe('\x03');
    expect(ctrlChar('C')).toBe('\x03');
    expect(ctrlChar('a')).toBe('\x01');
    expect(ctrlChar('z')).toBe('\x1a');
    expect(ctrlChar('d')).toBe('\x04');
    expect(ctrlChar('@')).toBe('\x00');
    expect(ctrlChar(' ')).toBe('\x00');
    expect(ctrlChar('[')).toBe('\x1b');
    expect(ctrlChar('\\')).toBe('\x1c');
    expect(ctrlChar(']')).toBe('\x1d');
    expect(ctrlChar('^')).toBe('\x1e');
    expect(ctrlChar('_')).toBe('\x1f');
    expect(ctrlChar('?')).toBe('\x7f');
    expect(['2', '3', '4', '5', '6', '7', '8'].map(ctrlChar)).toEqual(['\x00', '\x1b', '\x1c', '\x1d', '\x1e', '\x1f', '\x7f']);
  });

  it('leaves characters with no control form, and longer input, as typed', () => {
    expect(ctrlChar('1')).toBe('1');
    expect(ctrlChar('ş')).toBe('ş');
    expect(withCtrl('ç')).toBe('ç');
    expect(withCtrl('c')).toBe('\x03');
    // A word the keyboard completed, or a paste: never garbled.
    expect(withCtrl('cd')).toBe('cd');
    expect(withCtrl('')).toBe('');
    // One emoji is one character but two UTF-16 units; it has no control form.
    expect(withCtrl('😀')).toBe('😀');
  });
});

import { enhancedKey, CsiUFlags, KeyboardProtocols, macLineKey, macWordKey, registerKeyboardProtocols, shortcut, terminalKey, type KeyParser } from './keys';
import { binaryBytes } from './frames';
import { DEFAULT_PREFS, parsePrefs } from './prefs';

const ev = (key: string, o: Partial<Record<'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey', boolean>> = {}) => ({ key, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, ...o });

describe('terminal window shortcuts', () => {
  it('copies with Ctrl+Shift+C or Ctrl+Insert, never with Ctrl+C (that interrupts the program)', () => {
    expect(shortcut(ev('C', { ctrlKey: true, shiftKey: true }), false)).toBe('copy');
    expect(shortcut(ev('Insert', { ctrlKey: true }), false)).toBe('copy');
    expect(shortcut(ev('c', { ctrlKey: true }), false)).toBeUndefined();
    expect(shortcut(ev('c', { ctrlKey: true, altKey: true, shiftKey: true }), false)).toBeUndefined();
  });
  it('uses Cmd+C and Cmd+F on a Mac', () => {
    expect(shortcut(ev('c', { metaKey: true }), true)).toBe('copy');
    expect(shortcut(ev('f', { metaKey: true }), true)).toBe('find');
    expect(shortcut(ev('c', { ctrlKey: true, shiftKey: true }), true)).toBeUndefined();
  });
  it('finds with Ctrl+Shift+F, leaving Ctrl+F to the program', () => {
    expect(shortcut(ev('F', { ctrlKey: true, shiftKey: true }), false)).toBe('find');
    expect(shortcut(ev('f', { ctrlKey: true }), false)).toBeUndefined();
  });
});

describe('keys a plain terminal cannot tell apart', () => {
  const off = { csiU: 0, modifyOtherKeys: 0 };
  it('sends nothing new to a program that did not ask', () => {
    expect(enhancedKey(ev('Enter', { shiftKey: true }), off)).toBeUndefined();
    expect(enhancedKey(ev('Enter', { ctrlKey: true }), off)).toBeUndefined();
  });
  it('sends the CSI u form once the program set the disambiguate flag', () => {
    const k = { csiU: 1, modifyOtherKeys: 0 };
    expect(enhancedKey(ev('Enter', { shiftKey: true }), k)).toBe('\x1b[13;2u');
    expect(enhancedKey(ev('Enter', { ctrlKey: true }), k)).toBe('\x1b[13;5u');
    expect(enhancedKey(ev('Enter', { ctrlKey: true, shiftKey: true, altKey: true }), k)).toBe('\x1b[13;8u');
    expect(enhancedKey(ev('Backspace', { ctrlKey: true }), k)).toBe('\x1b[127;5u');
    expect(enhancedKey(ev('Tab', { ctrlKey: true }), k)).toBe('\x1b[9;5u');
  });
  it('leaves a plain key, Shift+Tab and Cmd combinations alone', () => {
    const k = { csiU: 1, modifyOtherKeys: 2 };
    expect(enhancedKey(ev('Enter'), k)).toBeUndefined();
    expect(enhancedKey(ev('Tab', { shiftKey: true }), k)).toBeUndefined();
    expect(enhancedKey(ev('Enter', { metaKey: true }), k)).toBeUndefined();
    expect(enhancedKey(ev('a', { ctrlKey: true }), k)).toBeUndefined();
  });
  it('sends the modifyOtherKeys form when only that was asked for', () => {
    expect(enhancedKey(ev('Enter', { shiftKey: true }), { csiU: 0, modifyOtherKeys: 2 })).toBe('\x1b[27;2;13~');
  });
  it('keeps the CSI u flag stack: push, pop, set and the reply', () => {
    const f = new CsiUFlags();
    expect(f.reply()).toBe('\x1b[?0u');
    f.push(1); expect(f.flags).toBe(1); expect(f.reply()).toBe('\x1b[?1u');
    f.push(5); expect(f.flags).toBe(5);
    f.pop(); expect(f.flags).toBe(1);
    f.set(2, 2); expect(f.flags).toBe(3);
    f.set(1, 3); expect(f.flags).toBe(2);
    f.pop(); expect(f.flags).toBe(0);
    f.pop(5); expect(f.flags).toBe(0);
    f.push(1); f.reset(); expect(f.flags).toBe(0);
  });
});

describe('older mouse reports are bytes', () => {
  it('sends each character as one byte, not as UTF-8', () => {
    expect(Array.from(binaryBytes('\x1b[M \xc8#'))).toEqual([0x1b, 0x5b, 0x4d, 0x20, 0xc8, 0x23]);
  });
});

describe('terminal settings', () => {
  it('start like a real terminal and keep only values this version knows', () => {
    expect(DEFAULT_PREFS).toMatchObject({ lineHeight: 1, readable: false, copyOnSelect: false, gpu: false });
    expect(parsePrefs(undefined)).toEqual(DEFAULT_PREFS);
    expect(parsePrefs('not json')).toEqual(DEFAULT_PREFS);
    expect(parsePrefs(JSON.stringify({ lineHeight: 1.1, scrollback: 10000, readable: true, copyOnSelect: true, gpu: true, colours: 'light' }))).toEqual({ lineHeight: 1.1, scrollback: 10000, readable: true, copyOnSelect: true, gpu: true, colours: 'light' });
    expect(parsePrefs(JSON.stringify({ lineHeight: 3, scrollback: 7, readable: 'yes', copyOnSelect: 1, gpu: 'yes', colours: 'pink' }))).toEqual(DEFAULT_PREFS);
  });
});

describe('keyboard protocols and a full terminal reset (audit F940)', () => {
  type Csi = (a: (number | number[])[]) => boolean | Promise<boolean>;
  function rig() {
    const csi = new Map<string, Csi>();
    const esc = new Map<string, () => boolean | Promise<boolean>>();
    const parser: KeyParser = {
      registerCsiHandler: (id, cb) => { csi.set(`${id.prefix ?? ''}${id.final}`, cb); },
      registerEscHandler: (id, cb) => { esc.set(id.final, cb); },
    };
    const k = new KeyboardProtocols();
    const sent: string[] = [];
    registerKeyboardProtocols(parser, k, (d) => sent.push(d));
    return { csi, esc, k, sent };
  }
  const shiftEnter = { key: 'Enter', shiftKey: true, altKey: false, ctrlKey: false, metaKey: false };

  it('switches the protocols on and answers the query', () => {
    const { csi, k, sent } = rig();
    csi.get('>u')?.([1]);
    csi.get('>m')?.([4, 2]);
    expect(k.enhanced).toEqual({ csiU: 1, modifyOtherKeys: 2 });
    csi.get('?u')?.([]);
    expect(sent).toEqual(['\x1b[?1u']);
    expect(enhancedKey(shiftEnter, k.enhanced)).toBe('\x1b[13;2u');
  });

  it('turns both off at ESC c (RIS), and lets the terminal run its own reset', () => {
    const { csi, esc, k } = rig();
    csi.get('>u')?.([1]);
    csi.get('>u')?.([3]);
    csi.get('>m')?.([4, 2]);
    const ris = esc.get('c');
    expect(ris).toBeDefined();
    // `false`: not handled here, so xterm's own full reset still happens.
    expect(ris?.()).toBe(false);
    expect(k.enhanced).toEqual({ csiU: 0, modifyOtherKeys: 0 });
    // The flag stack went too: a pop after the reset does not bring an old value back.
    csi.get('<u')?.([2]);
    expect(k.enhanced.csiU).toBe(0);
    expect(enhancedKey(shiftEnter, k.enhanced)).toBeUndefined();
  });
});

describe('Option+arrow on a Mac (t-395 F3)', () => {
  const off = { csiU: 0, modifyOtherKeys: 0 };
  it('moves a word the way Mac terminals do: ESC b and ESC f', () => {
    expect(macWordKey(ev('ArrowLeft', { altKey: true }), true, off)).toBe('\x1bb');
    expect(macWordKey(ev('ArrowRight', { altKey: true }), true, off)).toBe('\x1bf');
  });
  it('leaves every other key, other modifiers and other systems to xterm.js', () => {
    expect(macWordKey(ev('ArrowLeft', { altKey: true }), false, off)).toBeUndefined();
    expect(macWordKey(ev('ArrowLeft'), true, off)).toBeUndefined();
    expect(macWordKey(ev('ArrowUp', { altKey: true }), true, off)).toBeUndefined();
    expect(macWordKey(ev('ArrowLeft', { altKey: true, shiftKey: true }), true, off)).toBeUndefined();
    expect(macWordKey(ev('ArrowLeft', { altKey: true, ctrlKey: true }), true, off)).toBeUndefined();
    expect(macWordKey(ev('ArrowLeft', { altKey: true, metaKey: true }), true, off)).toBeUndefined();
  });
  it('gives a program that asked for an enhanced keyboard protocol the form it asked for', () => {
    expect(macWordKey(ev('ArrowLeft', { altKey: true }), true, { csiU: 1, modifyOtherKeys: 0 })).toBeUndefined();
    expect(macWordKey(ev('ArrowRight', { altKey: true }), true, { csiU: 0, modifyOtherKeys: 2 })).toBeUndefined();
  });
});

describe('Command+arrow and Command+Backspace on a Mac (t-395 finding 7)', () => {
  const off = { csiU: 0, modifyOtherKeys: 0 };
  const csiU = { csiU: 1, modifyOtherKeys: 0 };
  const other = { csiU: 0, modifyOtherKeys: 2 };
  it('goes to the line start and end and deletes back to its start, as Mac terminals do: ^A, ^E, ^U', () => {
    expect(macLineKey(ev('ArrowLeft', { metaKey: true }), true, off)).toBe('\x01');
    expect(macLineKey(ev('ArrowRight', { metaKey: true }), true, off)).toBe('\x05');
    expect(macLineKey(ev('Backspace', { metaKey: true }), true, off)).toBe('\x15');
  });
  it('leaves each key to xterm.js under an enhanced keyboard protocol', () => {
    for (const m of [csiU, other]) {
      for (const k of ['ArrowLeft', 'ArrowRight', 'Backspace']) {
        expect(macLineKey(ev(k, { metaKey: true }), true, m)).toBeUndefined();
        expect(terminalKey(ev(k, { metaKey: true }), { mac: true, enhanced: m, focused: true })).toBeUndefined();
      }
    }
  });
  it('leaves other keys and other modifiers alone', () => {
    expect(macLineKey(ev('ArrowUp', { metaKey: true }), true, off)).toBeUndefined();
    expect(macLineKey(ev('ArrowLeft'), true, off)).toBeUndefined();
    expect(macLineKey(ev('Backspace'), true, off)).toBeUndefined();
    expect(macLineKey(ev('ArrowLeft', { metaKey: true, shiftKey: true }), true, off)).toBeUndefined();
    expect(macLineKey(ev('ArrowLeft', { metaKey: true, altKey: true }), true, off)).toBeUndefined();
    expect(macLineKey(ev('ArrowLeft', { metaKey: true, ctrlKey: true }), true, off)).toBeUndefined();
  });
  it('never takes a key on Windows or Linux: Ctrl+arrow and Ctrl+Backspace stay as they are', () => {
    for (const k of ['ArrowLeft', 'ArrowRight', 'Backspace']) {
      expect(macLineKey(ev(k, { metaKey: true }), false, off)).toBeUndefined();
      expect(macLineKey(ev(k, { ctrlKey: true }), false, off)).toBeUndefined();
      expect(terminalKey(ev(k, { metaKey: true }), { mac: false, enhanced: off, focused: true })).toBeUndefined();
      expect(terminalKey(ev(k, { ctrlKey: true }), { mac: false, enhanced: off, focused: true })).toBeUndefined();
    }
  });
  it('takes the keys only while the terminal has the focus, so elsewhere Command+arrow stays the browser\'s Back and Forward', () => {
    for (const k of ['ArrowLeft', 'ArrowRight', 'Backspace']) {
      expect(terminalKey(ev(k, { metaKey: true }), { mac: true, enhanced: off, focused: false })).toBeUndefined();
    }
    expect(terminalKey(ev('ArrowLeft', { altKey: true }), { mac: true, enhanced: off, focused: false })).toBeUndefined();
    expect(terminalKey(ev('Enter', { shiftKey: true }), { mac: true, enhanced: csiU, focused: false })).toBeUndefined();
    expect(terminalKey(ev('ArrowLeft', { metaKey: true }), { mac: true, enhanced: off, focused: true })).toBe('\x01');
  });
  it('keeps the order: an enhanced key first, then Option+arrow, then Command+key', () => {
    expect(terminalKey(ev('Enter', { shiftKey: true }), { mac: true, enhanced: csiU, focused: true })).toBe('\x1b[13;2u');
    expect(terminalKey(ev('ArrowLeft', { altKey: true }), { mac: true, enhanced: off, focused: true })).toBe('\x1bb');
    expect(terminalKey(ev('Backspace', { metaKey: true }), { mac: true, enhanced: off, focused: true })).toBe('\x15');
  });
});

// ADR-0199 step 4: Alt+V reads the clipboard in a pane that takes images; the key's own bytes otherwise.
describe('Alt+V for a clipboard image', () => {
  const key = (k: string, m: Partial<{ altKey: boolean; ctrlKey: boolean; shiftKey: boolean; metaKey: boolean }> = {}) =>
    ({ key: k, altKey: true, ctrlKey: false, shiftKey: false, metaKey: false, ...m });

  it('is Alt+V alone, off a Mac, and passes on what xterm sends for it', () => {
    expect(altImageKey(key('v'), false)).toBe('\x1bv');
    // Caps Lock: xterm still sends ESC v (it reads the key code).
    expect(altImageKey(key('V'), false)).toBe('\x1bv');
    expect(altImageKey(key('v'), true)).toBeUndefined();
    expect(altImageKey(key('V', { shiftKey: true }), false)).toBeUndefined();
    expect(altImageKey(key('v', { ctrlKey: true }), false)).toBeUndefined();
    expect(altImageKey(key('v', { metaKey: true }), false)).toBeUndefined();
    expect(altImageKey(key('v', { altKey: false }), false)).toBeUndefined();
    expect(altImageKey(key('c'), false)).toBeUndefined();
  });

  const item = (types: string[], fails = false) => ({
    types,
    getType: async (t: string) => { if (fails) throw new DOMException('', 'NotAllowedError'); return new Blob(['GIF89a'], { type: t }); },
  });
  const board = (items: unknown[] | Error) => ({ read: async () => { if (items instanceof Error) throw items; return items as ClipboardItems; } });

  it('takes the images of a clipboard with no plain text, each named for its place', async () => {
    const files = await clipboardImages(board([item(['text/html', 'image/png']), item(['image/gif'])]));
    expect(files?.map((f) => [f.name, f.type, f.size])).toEqual([['clipboard-1.png', 'image/png', 6], ['clipboard-2.gif', 'image/gif', 6]]);
  });

  it('takes nothing when there is plain text, no image, or no image that can be read; a refused read throws', async () => {
    expect(await clipboardImages(board([item(['text/plain', 'image/png'])]))).toBeUndefined();
    expect(await clipboardImages(board([item(['text/html'])]))).toBeUndefined();
    expect(await clipboardImages(board([]))).toBeUndefined();
    await expect(clipboardImages(board(new DOMException('', 'NotAllowedError')))).rejects.toThrow();
    expect(await clipboardImages(board([item(['image/png'], true)]))).toBeUndefined();
    expect((await clipboardImages(board([item(['image/png'], true), item(['image/webp'])])))?.map((f) => f.name)).toEqual(['clipboard-1.webp']);
  });
});
