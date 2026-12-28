// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine } from '../net/chat';
import type { FileItem, WorkspaceFiles } from '../net/files';
import { ChatActionsContext } from './chatActions';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} } as unknown as typeof ResizeObserver;

const F = (name: string, more: Partial<FileItem> = {}): FileItem => ({ name, isDir: false, size: 1, ...more });
const tree: Record<string, FileItem[]> = { '': [F('src', { isDir: true }), F('README.md'), F('.env', { secret: true }), F('my notes.md')], src: [F('cart.ts'), F('total.ts')] };
const agent = (id = 'n/a'): AgentTileModel => ({ id, name: 'claude · teal', accent: '', machineId: 'n', machine: 'Laptop', workspace: 'w', state: 'idle', worktree: { path: '/w/shop', branch: 'main' } }) as unknown as AgentTileModel;
const READ = { seq: 1, role: 'agent', text: 'read', atMs: 1, kind: 'tool', locations: [{ path: '/w/shop/src/refund.ts' }] } as unknown as ChatLine;
const said: ChatLine[] = [READ];
let host: HTMLElement; let root: Root; let list: ReturnType<typeof vi.fn>; let sent: ReturnType<typeof vi.fn>; let files: WorkspaceFiles;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  list = vi.fn(async (path: string) => { const l = tree[path]; if (!l) throw new Error('gone'); return l; });
  files = { list, read: async () => { throw new Error('no file is ever read'); } } as unknown as WorkspaceFiles;
  sent = vi.fn(async () => true);
});
afterEach(() => { act(() => root.unmount()); host.remove(); });
const draw = (a = agent(), f: WorkspaceFiles | null = files, send: unknown = sent) => act(async () => root.render(
  <ChatActionsContext.Provider value={{ files: () => f ?? undefined }}><PromptBox agent={a} source={{ connect(on) { on(said, true); return { close() {} }; } }} send={(send ?? undefined) as never} /></ChatActionsContext.Provider>));
const box = () => host.querySelector('form textarea') as HTMLTextAreaElement;
const type = (v: string) => act(async () => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box(), v); box().setSelectionRange(v.length, v.length); box().dispatchEvent(new Event('input', { bubbles: true })); });
const key = (k: string) => act(async () => { box().dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true })); });
const rows = () => [...host.querySelectorAll('[data-file-option] [dir=ltr]')].map((o) => o.textContent);

describe('"@" in the message box (t-16001)', () => {
  it('offers what the conversation named, then the folder, never a private file, and reads each folder once', async () => {
    await draw();
    expect(list).not.toHaveBeenCalled(); // nothing is asked of the machine before "@"
    await type('look at @');
    expect(rows()).toEqual(['src/refund.ts', 'src/', 'README.md', 'my notes.md']);
    await type('look at @re');
    expect(rows()).toEqual(['src/refund.ts', 'README.md']);
    expect(list).toHaveBeenCalledTimes(1);
    await type('look at @src/');
    expect(rows()).toEqual(['src/refund.ts', 'src/cart.ts', 'src/total.ts']);
    expect(list.mock.calls.map((c) => c[0])).toEqual(['', 'src']);
  });
  it('takes a row by the keyboard: a folder goes on inside it, a file ends the word, and Enter then sends only the text', async () => {
    await draw();
    await type('fix @sr');
    expect(box().getAttribute('role')).toBe('combobox');
    expect(box().getAttribute('aria-controls')).toBe('file-menu');
    await key('Enter');
    expect(box().value).toBe('fix @src/');
    await key('ArrowDown');
    expect(host.querySelector(`#${box().getAttribute('aria-activedescendant')}`)?.textContent).toContain('cart.ts');
    await key('Tab');
    expect(box().value).toBe('fix @src/cart.ts ');
    expect(host.querySelector('[data-file-menu]')).toBeNull();
    expect(sent).not.toHaveBeenCalled();
    await key('Enter');
    expect(sent.mock.calls[0]?.[1]).toBe('fix @src/cart.ts');
  });
  it('closes with Escape and leaves Enter to Send when nothing fits', async () => {
    await draw();
    await type('ask @');
    await key('Escape');
    expect(host.querySelector('[data-file-menu]')).toBeNull();
    await type('ask @zzz');
    expect(host.querySelector('[data-file-menu]')).toBeNull();
    await key('Enter');
    expect(sent).toHaveBeenCalledTimes(1);
  });
  it('keeps the highlighted row when the folder arrives and puts rows around it', async () => {
    let give: (l: FileItem[]) => void = () => {};
    list.mockImplementation(() => new Promise<FileItem[]>((r) => { give = r; }));
    said.push({ seq: 2, role: 'agent', text: 'read', atMs: 2, kind: 'tool', locations: [{ path: '/w/shop/src/a.ts' }] } as unknown as ChatLine);
    try {
      await draw();
      await type('@');
      expect(rows()).toEqual(['src/a.ts', 'src/refund.ts']);
      await key('ArrowDown');
      await act(async () => give(tree[''] as FileItem[]));
      expect(rows()).toHaveLength(5);
      await key('Enter');
      expect(box().value).toBe('@src/refund.ts ');
    } finally { said.pop(); }
  });
  it('says so when the folder has no name to offer or cannot be read, and Enter still sends', async () => {
    said.length = 0;
    try {
      list.mockImplementation(async () => { throw new Error('away'); });
      await draw();
      await type('mail a@b.c about @');
      expect(host.querySelector('[data-file-none]')?.textContent).toContain('type the path yourself');
      expect(box().getAttribute('aria-expanded')).toBe('false');
      await type('mail a@b.c about @x');
      expect(host.querySelector('[data-file-none]')).toBeNull();
      await key('Enter');
      expect(sent).toHaveBeenCalledTimes(1);
    } finally { said.push(READ); }
  });
  it('shows another agent nothing of this one\'s folder', async () => {
    await draw();
    await type('@');
    expect(rows()).toContain('README.md');
    const other = { list: () => new Promise<FileItem[]>(() => {}), read: files.read } as WorkspaceFiles;
    await draw(agent('n/b'), other);
    await type('@');
    expect(rows()).not.toContain('README.md');
  });
  it('is not there for someone who may only watch, nor without a folder to list', async () => {
    await draw(agent(), null);
    await type('@');
    expect(host.querySelector('[data-file-menu]')).toBeNull();
    expect(box().getAttribute('role')).toBeNull();
    await draw(agent(), files, null);
    if (box()) await type('@');
    expect(host.querySelector('[data-file-menu]')).toBeNull();
    expect(list).not.toHaveBeenCalled();
  });
  it('puts "@" where the caret is from "+", as a word of its own', async () => {
    await draw();
    await type('look at');
    await act(async () => { (host.querySelector('[data-composer-more] button') as HTMLElement).click(); });
    const item = [...document.querySelectorAll('[role^=menuitem]')].find((i) => i.textContent?.includes('Add a file name')) as HTMLElement;
    await act(async () => { item.click(); });
    expect(box().value).toBe('look at @');
    expect(rows()).toContain('README.md');
  });
});
