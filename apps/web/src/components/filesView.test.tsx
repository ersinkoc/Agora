// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { t } from '../i18n';
import { FilesView } from './FilesView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
  root = createRoot(host);
});

// Unmount every root (a second unmount is a no-op), so no test leaves its effects' timers or a pending render to React's scheduler,
// which would run them after this file's jsdom is torn down: "window is not defined" at the end of a full run (t-3356).
afterEach(() => {
  act(() => { root.unmount(); });
  host.remove();
});

describe('root listing in Files', () => {
  const open = async () => {
    const list = vi.fn(async (path: string) => path === ''
      ? [{ name: 'src', isDir: true, size: 0 }, { name: 'readme.txt', isDir: false, size: 0 }]
      : [{ name: 'main.ts', isDir: false, size: 0 }]);
    const files = { list, read: async () => new Uint8Array() };
    await act(async () => { root.render(<FilesView files={files} />); });
    expect(host.querySelector('[data-path="readme.txt"]')).not.toBeNull();
    return list;
  };
  const click = async (selector: string) => {
    const row = host.querySelector<HTMLElement>(selector);
    expect(row).not.toBeNull();
    await act(async () => { row!.click(); });
  };

  it('only requests the root once when opened', async () => {
    const list = await open();
    expect(list.mock.calls, 'one initial files.list request').toEqual([['']]);
  });

  it('keeps subfolder reads lazy', async () => {
    const list = await open();
    expect(list.mock.calls.filter(([path]) => path !== '')).toEqual([]);
    await click('[data-path="src"]');
    expect(list.mock.calls.filter(([path]) => path !== '')).toEqual([['src']]);
    expect(host.querySelector('[data-path="src/main.ts"]')).not.toBeNull();
  });

  it('refreshes the root once even when the name filter replaces the tree', async () => {
    const list = await open();
    const filter = host.querySelector<HTMLInputElement>(`input[aria-label="${t('files-filter')}"]`)!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(filter, 'readme');
      filter.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('[data-path="src"]')).toBeNull();
    list.mockClear();
    await click(`button[aria-label="${t('files-refresh')}"]`);
    expect(list.mock.calls).toEqual([['']]);
    expect(host.querySelector('[data-path="readme.txt"]')).not.toBeNull();
  });
});

describe('FilesView', () => {
  it.each([
    ['one final LF', '\n', 1],
    ['one trailing blank line', '\n\n', 2],
    ['two trailing CRLF blank lines', '\r\n\r\n\r\n', 3],
  ])('keeps syntax colours with %s', async (_label, ending, lineCount) => {
    vi.useFakeTimers();
    try {
      const source = 'const answer = 42;';
      const bytes = new TextEncoder().encode(source + ending);
      const files = {
        list: async () => [{ name: 'answer.ts', isDir: false, size: bytes.length }],
        read: async () => bytes,
      };
      await act(async () => { root.render(<FilesView files={files} />); });
      await act(async () => { host.querySelector<HTMLElement>('[data-path="answer.ts"]')!.click(); });
      const code = host.querySelector('[role="region"]');
      expect(code?.textContent).toContain(source);
      const rows = () => [...(code?.querySelectorAll('span.select-none') ?? [])].map((n) => n.textContent);
      expect(rows()).toEqual(Array.from({ length: lineCount }, (_, i) => String(i + 1)));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
        await vi.dynamicImportSettled();
      });
      expect(code?.querySelector('.hljs-keyword')?.textContent, 'const should still receive syntax colouring').toBe('const');
      expect(rows()).toEqual(Array.from({ length: lineCount }, (_, i) => String(i + 1)));
    } finally {
      vi.useRealTimers();
    }
  });

  it('makes changed-only file paths visible', async () => {
    const raw = 'src/Grü\u3164ße\u2800.ts';
    const diff = `diff --git a/${raw} b/${raw}\n--- a/${raw}\n+++ b/${raw}\n@@ -1 +1 @@\n-a\n+b\n`;
    const files = { list: () => Promise.resolve([]), read: () => Promise.resolve(new Uint8Array()) };
    await act(async () => { root.render(<FilesView files={files} load={() => Promise.resolve(diff)} changed={1} />); await Promise.resolve(); });
    const changed = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('changed')) as HTMLButtonElement;
    await act(async () => { changed.click(); });
    const shown = host.textContent ?? '';
    expect([...shown].some((c) => ['\u3164', '\u2800'].includes(c))).toBe(false);
    expect(shown).toContain('src/Grü\\u{3164}ße\\u{2800}.ts');
  });
  it('verifies changed-only display while preserving the raw path identity', async () => {
    const raw = 'src/漢\u202e字\u3164.rs';
    const diff = `diff --git a/${raw} b/${raw}\n--- a/${raw}\n+++ b/${raw}\n@@ -1 +1 @@\n-a\n+b\n`;
    const files = { list: () => Promise.resolve([]), read: () => Promise.resolve(new Uint8Array()) };
    await act(async () => { root.render(<FilesView files={files} load={() => Promise.resolve(diff)} changed={1} />); await Promise.resolve(); });
    const changed = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('changed')) as HTMLButtonElement;
    await act(async () => { changed.click(); });
    const row = host.querySelector('[role=treeitem]') as HTMLElement;
    expect(row.textContent).toContain('src/漢\\u{202e}字\\u{3164}.rs');
    expect(row.dataset.path).toBe(raw);
  });

  it('makes open-file tabs, breadcrumbs, and region labels visible', async () => {
    const raw = 'Grü\u3164ße\u2800.ts';
    const files = { list: () => Promise.resolve([{ name: raw, isDir: false, size: 1 }]), read: () => Promise.resolve(new TextEncoder().encode('x')) };
    await act(async () => { root.render(<FilesView files={files} />); });
    await act(async () => { host.querySelector<HTMLElement>(`[data-path="${raw}"]`)!.click(); await Promise.resolve(); });
    const shown = host.textContent ?? '';
    expect([...shown].some((c) => ['\u3164', '\u2800'].includes(c))).toBe(false);
    expect(shown).toContain('Grü\\u{3164}ße\\u{2800}.ts');
    expect(host.querySelector('[role=region]')?.getAttribute('aria-label')).toBe('Grü\\u{3164}ße\\u{2800}.ts');
  });
  it('verifies open-file chrome while reading the raw path', async () => {
    const raw = '漢\u202e字\u3164.rs';
    const read = vi.fn(() => Promise.resolve(new TextEncoder().encode('x')));
    const files = { list: () => Promise.resolve([{ name: raw, isDir: false, size: 1 }]), read };
    await act(async () => { root.render(<FilesView files={files} />); });
    await act(async () => { host.querySelector<HTMLElement>(`[data-path="${raw}"]`)!.click(); await Promise.resolve(); });
    expect(host.querySelector('[role=tab]')?.textContent).toContain('漢\\u{202e}字\\u{3164}.rs');
    expect(host.querySelector('[role=region]')?.getAttribute('aria-label')).toBe('漢\\u{202e}字\\u{3164}.rs');
    expect(read).toHaveBeenCalledWith(raw);
  });

  it('makes listed file names visible', async () => {
    const files = { list: () => Promise.resolve([{ name: 'Grü\u3164ße\u2800.ts', isDir: false, size: 1 }]), read: () => Promise.resolve(new Uint8Array()) };
    await act(async () => { root.render(<FilesView files={files} />); });
    const shown = host.textContent ?? '';
    expect([...shown].some((c) => ['\u3164', '\u2800'].includes(c))).toBe(false);
    expect(shown).toContain('Grü\\u{3164}ße\\u{2800}.ts');
  });
  it('verifies multilingual display while preserving the raw file path', async () => {
    const raw = '漢\u202e字\u3164.rs';
    const files = { list: () => Promise.resolve([{ name: raw, isDir: false, size: 1 }]), read: () => Promise.resolve(new Uint8Array()) };
    await act(async () => { root.render(<FilesView files={files} />); });
    expect(host.textContent).toContain('漢\\u{202e}字\\u{3164}.rs');
    expect(host.querySelector('[role=treeitem]')?.getAttribute('data-path')).toBe(raw);
  });

  it('cancels pending list retries when unmounted', async () => {
    vi.useFakeTimers();
    try {
      let calls = 0;
      const files = {
        list: () => { calls++; return Promise.reject(new Error('not ready')); },
        read: () => Promise.resolve(new Uint8Array()),
      };
      await act(async () => { root.render(<FilesView files={files} />); });
      await act(async () => { await Promise.resolve(); });
      const beforeUnmount = calls;
      expect(beforeUnmount).toBeGreaterThanOrEqual(1);

      await act(async () => { root.unmount(); });
      await act(async () => { vi.advanceTimersByTime(5000); await Promise.resolve(); });
      expect(calls).toBe(beforeUnmount);
    } finally {
      vi.useRealTimers();
    }
  });

  it('shows a file whose read was still on its way when the tree was refreshed', async () => {
    let finish!: (b: Uint8Array) => void;
    const files = {
      list: () => Promise.resolve([{ name: 'a.txt', isDir: false, size: 5 }]),
      read: () => new Promise<Uint8Array>((r) => { finish = r; }),
    };
    await act(async () => { root.render(<FilesView files={files} />); });
    const row = host.querySelector<HTMLElement>('[data-path="a.txt"]');
    expect(row).not.toBeNull();
    await act(async () => { row!.click(); });
    const refresh = host.querySelector<HTMLElement>(`button[aria-label="${t('files-refresh')}"]`);
    expect(refresh).not.toBeNull();
    await act(async () => { refresh!.click(); });
    await act(async () => { finish(new TextEncoder().encode('hello')); await Promise.resolve(); });
    expect(host.textContent).toContain('hello');
    expect(host.querySelector('[aria-busy="true"]')).toBeNull();
    await act(async () => { root.unmount(); });
  });

  it('negative control: a read for workspace files that were replaced is not shown', async () => {
    let finish!: (b: Uint8Array) => void;
    const old = {
      list: () => Promise.resolve([{ name: 'a.txt', isDir: false, size: 5 }]),
      read: () => new Promise<Uint8Array>((r) => { finish = r; }),
    };
    const next = { list: old.list, read: () => Promise.resolve(new TextEncoder().encode('fresh')) };
    await act(async () => { root.render(<FilesView files={old} />); });
    await act(async () => { host.querySelector<HTMLElement>('[data-path="a.txt"]')!.click(); });
    await act(async () => { root.render(<FilesView files={next} />); });
    await act(async () => { finish(new TextEncoder().encode('stale')); await Promise.resolve(); });
    expect(host.textContent).not.toContain('stale');
    await act(async () => { root.unmount(); });
  });
});

describe('FilesView clipboard', () => {
  it.each([
    ['LF with a final newline', 'first\nsecond\n'],
    ['CRLF', 'first\r\nsecond\r\n'],
    ['no final newline', 'first\nsecond'],
    ['an empty file', ''],
  ] as const)('copies the original text for %s', async (_label, text) => {
    const bytes = new TextEncoder().encode(text);
    const files = { list: async () => [{ name: 'note.txt', isDir: false, size: bytes.length }], read: async () => bytes };
    const writeText = vi.fn(async (_text: string) => {});
    const clipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    try {
      await act(async () => { root.render(<FilesView files={files} />); });
      await act(async () => { host.querySelector<HTMLElement>('[data-path="note.txt"]')!.click(); });
      const copy = host.querySelector<HTMLButtonElement>(`button[aria-label="${t('files-copy')}"]`);
      expect(copy?.disabled).toBe(false);
      await act(async () => { copy!.click(); });
      expect(writeText).toHaveBeenCalledExactlyOnceWith(text);
    } finally {
      if (clipboard) Object.defineProperty(navigator, 'clipboard', clipboard);
      else Reflect.deleteProperty(navigator, 'clipboard');
    }
  });
});

describe('FilesView search navigation', () => {
  it.each([
    ['Next button', true, false, 1],
    ['Previous button', true, true, 2],
    ['Enter', true, false, 1],
    ['Shift+Enter', true, true, 2],
    ['Next with no tab change', false, false, 1],
  ] as const)('moves from the displayed match with %s', async (action, switchTab, previous, expected) => {
    const files = {
      list: async () => ['many.txt', 'few.txt'].map((name) => ({ name, isDir: false, size: 60 })),
      read: async (path: string) => new TextEncoder().encode('needle\n'.repeat(path === 'many.txt' ? 5 : 3)),
    };
    const click = async (selector: string) => {
      const target = host.querySelector<HTMLElement>(selector);
      expect(target).not.toBeNull();
      await act(async () => { target!.click(); });
    };
    const button = (key: string) => `button[aria-label="${t(key)}"]`;
    const count = () => host.querySelector('[aria-live=polite]')?.textContent;
    await act(async () => { root.render(<FilesView files={files} />); });
    await click('[data-path="few.txt"]');
    await click('[data-path="many.txt"]');
    await click(button('files-find'));
    const input = host.querySelector<HTMLInputElement>(`input[aria-label="${t('files-find')}"]`)!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'needle');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(count()).toBe(t('files-find-at', { used: 1, total: 5 }));
    await click(button('files-find-prev'));
    expect(count()).toBe(t('files-find-at', { used: 5, total: 5 }));
    if (switchTab) {
      await click('[role=tab][title="few.txt"]');
      expect(count()).toBe(t('files-find-at', { used: 3, total: 3 }));
    }
    if (action === 'Enter' || action === 'Shift+Enter') {
      const e = new KeyboardEvent('keydown', { key: 'Enter', shiftKey: previous, bubbles: true, cancelable: true });
      act(() => { input.dispatchEvent(e); });
      expect(e.defaultPrevented).toBe(true);
    } else await click(button(previous ? 'files-find-prev' : 'files-find-next'));
    expect(count()).toBe(t('files-find-at', { used: expected, total: switchTab ? 3 : 5 }));
  });

  it('clears secretNote when files prop changes (F516995)', async () => {
    const filesA = { list: async () => [{ name: '.env', isDir: false, size: 10, secret: true }], read: async () => new Uint8Array() };
    const filesB = { list: async () => [{ name: 'README.md', isDir: false, size: 20 }], read: async () => new Uint8Array() };
    await act(async () => { root.render(<FilesView files={filesA} />); });
    await act(async () => { host.querySelector<HTMLElement>('[data-path=".env"]')!.click(); });
    expect(host.querySelector('[role="status"]')?.textContent).toContain('.env');
    await act(async () => { root.render(<FilesView files={filesB} />); });
    expect(host.querySelector('[role="status"]')).toBeNull();
  });
});

describe('files an agent writes while they are open (F518756)', () => {
  const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };
  const text = () => host.querySelector('[role="region"]')?.textContent ?? '';
  const tab = (name: string) => [...host.querySelectorAll('[role="tab"]')].find((x) => x.textContent?.includes(name));

  it('shows the file, its marks and the folder as they are now, and keeps the text when the machine does not answer', async () => {
    const disk: Record<string, string> = { 'a.txt': 'one\n', 'b.txt': 'other\n' };
    let error: unknown;
    const files = {
      list: async () => Object.keys(disk).map((name) => ({ name, isDir: false, size: 1 })),
      read: async (path: string) => { if (error) throw error; return new TextEncoder().encode(disk[path]); },
    };
    const load = async () => ({ diff: 'diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1,2 @@\n+new\n one\n' });
    // Each draw is a while after the last: a view reads again by itself at most every few seconds (`useReadAgain`).
    let clock = Date.now();
    vi.spyOn(Date, 'now').mockImplementation(() => clock);
    const draw = (changed: number, since: number, mark?: string) => act(async () => { clock += 60_000; root.render(<FilesView files={files} load={load} changed={changed} mark={mark} since={since} />); });
    await draw(1, 1);
    await click(host.querySelector('[data-path="b.txt"]'));
    await click(host.querySelector('[data-path="a.txt"]'));
    expect(text()).toContain('one');
    disk['a.txt'] = 'new\none\n'; disk['c.txt'] = 'x\n';
    await draw(2, 1);
    expect(text()).toContain('new');
    expect(host.querySelector('[data-path="c.txt"]')).not.toBeNull();
    // Another edit of a file that counts as changed already: seen when the agent's state changes.
    disk['a.txt'] = 'newer\none\n';
    await draw(2, 2);
    expect(text()).toContain('newer');
    // Within one turn: the lines counted move, the number of files does not (t-14323).
    disk['a.txt'] = 'newest\none\n';
    await draw(2, 2, '2/0/a');
    expect(text()).toContain('newest');
    disk['b.txt'] = 'other now\n';
    await click(tab('b.txt'));
    expect(text()).toContain('other now');
    error = new Error('not reached');
    await draw(3, 3);
    expect(text()).toContain('other now');
    error = Object.assign(new Error('x'), { code: 'files.not_found' });
    await draw(4, 4);
    expect(host.textContent).toContain(t('files-gone'));
    vi.restoreAllMocks();
  });
});

it('says when the name filter lists only the first files (F518760)', async () => {
  const files = { list: async () => Array.from({ length: 501 }, (_, i) => ({ name: `f${i}`, isDir: false, size: 1 })), read: async () => new Uint8Array() };
  await act(async () => { root.render(<FilesView files={files} />); });
  const type = (v: string) => act(async () => {
    const box = host.querySelector<HTMLInputElement>(`input[aria-label="${t('files-filter')}"]`)!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(box, v);
    box.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await type('f');
  expect(host.querySelectorAll('[role=treeitem]')).toHaveLength(500);
  expect(host.querySelector('[data-files-more]')?.textContent).toContain('500 of 501');
  await type('f5');
  expect(host.querySelector('[data-files-more]')).toBeNull();
});
