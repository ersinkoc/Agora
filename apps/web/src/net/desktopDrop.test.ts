// @vitest-environment jsdom
// A file dropped on the desktop app's window, pure: the shell's call checked, the quoting, the point and the pane (net/desktopDrop.ts).
import { describe, expect, it, vi } from 'vitest';
import { MAX_DROP_PATHS, cssPoint, dropText, handleDrop, installDesktopDrop, paneAt, parseDrop, quotePath, registerDropPane, type DropPane } from './desktopDrop';

const call = (over: Record<string, unknown> = {}) => ({ paths: ['/Users/p/a.txt'], left_out: 0, x: 10, y: 20, width: 1000, local: 'mac', windows: false, ...over });

describe("the shell's call", () => {
  it('is read as sent', () => {
    expect(parseDrop(call())).toEqual({ paths: ['/Users/p/a.txt'], leftOut: 0, x: 10, y: 20, width: 1000, local: 'mac', windows: false });
    expect(parseDrop(call({ local: null }))?.local).toBeUndefined();
    expect(parseDrop(call({ local: '' }))?.local).toBeUndefined();
  });
  it('is no drop at all when anything is malformed', () => {
    for (const bad of [undefined, null, 'x', [], call({ paths: '/a' }), call({ paths: [1] }), call({ x: 'a' }), call({ y: Number.NaN }),
      call({ width: undefined }), call({ left_out: -1 }), call({ local: 5 }), call({ windows: 'no' }),
      call({ paths: Array.from({ length: MAX_DROP_PATHS + 1 }, (_, i) => `/f${i}`) })]) {
      expect(parseDrop(bad)).toBeUndefined();
    }
  });
});

describe('quoting on macOS and Linux, one form for sh, bash, zsh, fish and pwsh (F2425)', () => {
  it('leaves a plain path as it is', () => {
    expect(quotePath('/Users/p/notes-2026_v1.2.txt', false)).toBe('/Users/p/notes-2026_v1.2.txt');
  });
  it('puts anything else in double quotes', () => {
    expect(quotePath('/Users/p/My File.txt', false)).toBe(`"/Users/p/My File.txt"`);
    expect(quotePath('/tmp/a;b&c|d>e<f(g)#h~i=j%k@l*m?n[o]{p}^q', false)).toBe(`"/tmp/a;b&c|d>e<f(g)#h~i=j%k@l*m?n[o]{p}^q"`);
    expect(quotePath('/tmp/şğü ç.txt', false)).toBe(`"/tmp/şğü ç.txt"`);
  });
  it('quotes a comma, which pwsh would read as two words', () => {
    expect(quotePath('/tmp/a,b.txt', false)).toBe(`"/tmp/a,b.txt"`);
  });
  it("pastes a single quote of any kind as it is, plain inside double quotes in every shell", () => {
    expect(quotePath("/tmp/it's", false)).toBe(`"/tmp/it's"`);
    expect(quotePath('/Users/p/John’s file.txt', false)).toBe(`"/Users/p/John’s file.txt"`);
    for (const q of ['\u2018', '\u2019', '\u201a', '\u201b']) expect(quotePath(`/tmp/f2424/a${q}b`, false)).toBe(`"/tmp/f2424/a${q}b"`);
    // The F2425 cases, now one word with nothing run.
    expect(quotePath('/tmp/a’; echo PWNED; ’b', false)).toBe(`"/tmp/a’; echo PWNED; ’b"`);
    expect(quotePath("/tmp/a'; echo PWNED #", false)).toBe(`"/tmp/a'; echo PWNED #"`);
  });
  it('refuses what any of those shells still reads inside double quotes', () => {
    for (const p of ['/tmp/$HOME', '/tmp/a$(id)', '/tmp/a`id`', '/tmp/Hi!', '/tmp/a"b', '/tmp/a“b', '/tmp/a” ; echo PWNED ; “b', '/tmp/a„b']) {
      expect(quotePath(p, false)).toBeUndefined();
    }
  });
  it('refuses any name with a backslash (F2424)', () => {
    for (const p of ["/tmp/a\\';echo PWNED #", '/tmp/a\\', '/tmp/a\\\\b', '/tmp/a\\nb', '/tmp/plain\\name']) expect(quotePath(p, false)).toBeUndefined();
    expect(dropText(['/tmp/a\\', '/tmp/;echo PWNED #'], false)).toBeUndefined();
    expect(dropText(['/ok', "/tmp/x\\';echo PWNED #"], false)).toBeUndefined();
  });
  it('refuses a name with a line break or any other control character', () => {
    for (const p of ['/tmp/a\nb', '/tmp/a\rb', '/tmp/a\tb', '/tmp/a\u001b[201~b', '/tmp/a\u007fb', '/tmp/a\u0085b', '']) expect(quotePath(p, false)).toBeUndefined();
  });
  it('refuses a bidi control, a zero-width or other format character, a line or paragraph separator, and every hidden character', () => {
    for (const p of ['/tmp/a\u202egnp.exe', '/tmp/a\u2066b\u2069', '/tmp/a\u200bb', '/tmp/a\ufeffb', '/tmp/a\u2028b', '/tmp/a\u2029b',
      '/tmp/a\ue000b', '/tmp/a\u2800b', '/tmp/a\ufe0fb']) {
      expect(quotePath(p, false)).toBeUndefined();
      expect(quotePath(p.replace('/tmp/', 'C:\\'), true)).toBeUndefined();
    }
    expect(dropText(['/ok', '/tmp/x\u202etxt.sh'], false)).toBeUndefined();
  });
});

describe('quoting on Windows', () => {
  it('leaves a plain path as it is', () => {
    expect(quotePath('C:\\Users\\p\\notes-2026_v1.2.txt', true)).toBe('C:\\Users\\p\\notes-2026_v1.2.txt');
  });
  it('puts a path with spaces, & and the like in double quotes, which cmd and PowerShell both read as one word', () => {
    expect(quotePath('C:\\Users\\p\\My Files & More (1)\\a;b^c\'d.txt', true)).toBe(`"C:\\Users\\p\\My Files & More (1)\\a;b^c'd.txt"`);
    expect(quotePath('D:\\New folder\\', true)).toBe(`"D:\\New folder\\\\"`);
    // Every backslash before the closing quote must be doubled, not just the last one: an odd run escapes the quote.
    expect(quotePath('D:\\New folder\\\\', true)).toBe(`"D:\\New folder\\\\\\\\"`);
    expect(quotePath('D:\\New folder\\\\\\', true)).toBe(`"D:\\New folder\\\\\\\\\\\\"`);
  });
  it('refuses the typographic quotes PowerShell honours, which would close the double quotes (F2424)', () => {
    expect(quotePath('C:\\a” ; echo PWNED ; “b', true)).toBeUndefined();
    expect(quotePath('C:\\a„ ; echo PWNED', true)).toBeUndefined();
    for (const q of ['\u2018', '\u2019', '\u201a', '\u201b', '\u201c', '\u201d', '\u201e']) expect(quotePath(`C:\\My ${q}file`, true)).toBeUndefined();
    expect(dropText(['C:\\ok', 'C:\\a” & calc & “b'], true)).toBeUndefined();
    expect(quotePath('C:\\My Files\\it\'s ok', true)).toBe(`"C:\\My Files\\it's ok"`);
  });
  it('refuses what cmd or PowerShell would still expand inside double quotes', () => {
    for (const p of ['C:\\a %PATH% b', 'C:\\Hi!', 'C:\\$env:USERPROFILE', 'C:\\a`b', 'C:\\a"b', 'C:\\a\nb']) expect(quotePath(p, true)).toBeUndefined();
  });
});

describe('the pasted text', () => {
  it('is every path quoted, each followed by a space, and never a line break', () => {
    expect(dropText(['/a/b.txt', '/My File'], false)).toBe(`/a/b.txt "/My File" `);
    expect(dropText(['C:\\x y'], true)).toBe(`"C:\\x y" `);
    expect(dropText(['/a', "/b'c"], false)).not.toMatch(/[\r\n]/);
  });
  it('is nothing at all when one name cannot be pasted, or the shell left a path out', () => {
    expect(dropText(['/ok', '/bad\nname'], false)).toBeUndefined();
    expect(dropText(['/ok'], false, 1)).toBeUndefined();
    expect(dropText([], false)).toBeUndefined();
  });
});

describe('the point', () => {
  it("is scaled from the webview's logical pixels to the page's CSS pixels by its zoom", () => {
    expect(cssPoint({ x: 300, y: 200, width: 1200 }, 1200)).toEqual({ x: 300, y: 200 });
    expect(cssPoint({ x: 300, y: 200, width: 1200 }, 1000)).toEqual({ x: 250, y: 200 * (1000 / 1200) });
    expect(cssPoint({ x: 300, y: 200, width: 0 }, 1000)).toEqual({ x: 300, y: 200 });
  });
});

const pane = (machine: string): DropPane & { taken: string[]; notes: string[] } => {
  const taken: string[] = [], notes: string[] = [];
  return { machine, taken, notes, take: (t) => taken.push(t), note: (n) => notes.push(n) };
};

describe('the pane under the drop', () => {
  it('is the registered element holding the point, until it is unregistered', () => {
    const host = document.createElement('div'), inner = document.createElement('span'), outside = document.createElement('p');
    host.append(inner);
    const p = pane('mac');
    const off = registerDropPane(host, p);
    expect(paneAt(inner)).toBe(p);
    expect(paneAt(outside)).toBeUndefined();
    off();
    expect(paneAt(inner)).toBeUndefined();
  });

  it("on this machine takes the quoted paths; on another one, or with no node of this hub here, gets a note and nothing else", () => {
    const local = pane('mac'), remote = pane('laptop');
    const a = document.createElement('div'), b = document.createElement('div');
    const offs = [registerDropPane(a, local), registerDropPane(b, remote)];
    const at = (el: Element) => vi.fn(() => el);
    expect(handleDrop(call({ paths: ['/My File'] }), at(a), 1000)).toBe('pasted');
    expect(local.taken).toEqual([`"/My File" `]);
    expect(handleDrop(call(), at(b), 1000)).toBe('elsewhere');
    expect(handleDrop(call({ local: null }), at(a), 1000)).toBe('elsewhere');
    expect(remote.taken).toEqual([]);
    expect(remote.notes).toEqual(['elsewhere']);
    expect(local.notes).toEqual(['elsewhere']);
    expect(local.taken).toHaveLength(1);
    offs.forEach((f) => f());
  });

  it('gets a note and nothing else for a name that cannot be pasted or a path left out', () => {
    const p = pane('mac'), el = document.createElement('div');
    const off = registerDropPane(el, p);
    expect(handleDrop(call({ paths: ['/a\nrm -rf ~'] }), () => el, 1000)).toBe('unsafe');
    expect(handleDrop(call({ left_out: 1 }), () => el, 1000)).toBe('unsafe');
    expect(p.taken).toEqual([]);
    expect(p.notes).toEqual(['unsafe', 'unsafe']);
    off();
  });

  it('does nothing over no pane, or for a malformed call', () => {
    expect(handleDrop(call(), () => null, 1000)).toBe('none');
    expect(handleDrop({ paths: 'x' }, () => document.body, 1000)).toBe('none');
  });

  it('is asked at the point in CSS pixels', () => {
    const at = vi.fn(() => null);
    handleDrop(call({ x: 600, y: 300, width: 1200 }), at, 1000);
    expect(at).toHaveBeenCalledWith(500, 250);
  });
});

describe('installing', () => {
  it('happens only inside the desktop app', () => {
    const browser = { document } as unknown as Window & { __agoraDrop?: (raw: unknown) => void };
    installDesktopDrop(browser);
    expect(browser.__agoraDrop).toBeUndefined();
    const app = { document, innerWidth: 1000, isTauri: true, __TAURI_INTERNALS__: { invoke: () => Promise.resolve() } } as unknown as Window & { __agoraDrop?: (raw: unknown) => void };
    installDesktopDrop(app);
    expect(typeof app.__agoraDrop).toBe('function');
  });
});
