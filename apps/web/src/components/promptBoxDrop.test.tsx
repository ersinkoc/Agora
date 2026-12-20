// @vitest-environment jsdom
// A file dropped on a chat in the desktop app (net/desktopDrop.ts): the quoted path goes into the message box and is not sent; a chat of
// another machine says so; a closed chat takes no drop.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { handleDrop } from '../net/desktopDrop';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); empty = { connect(on) { on([], true); return { close() {} }; } }; });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'mac/agent-1', name: 'a', accent: '#fff', machine: 'Mac', machineId: 'mac', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
// A fresh conversation for each test: one source is one window connection, which keeps an agent's unsent draft (t-11898).
let empty: ChatSource;
const call = (local: string | null, paths = ['/Users/p/My File.txt']) => ({ paths, left_out: 0, x: 1, y: 1, width: 100, local, windows: false });
const box = () => host.querySelector('textarea') as HTMLTextAreaElement;

describe('a file dropped on a chat', () => {
  it("of this machine's agent goes into the message box, quoted, and is not sent", () => {
    const send = vi.fn(async () => ({ ok: true as const }));
    act(() => root.render(<PromptBox agent={agent()} source={empty} send={send} />));
    let result = '';
    act(() => { result = handleDrop(call('mac'), () => box(), 100); });
    expect(result).toBe('pasted');
    expect(box().value).toBe(`"/Users/p/My File.txt" `);
    act(() => { handleDrop(call('mac', ['/tmp/b.txt']), () => box(), 100); });
    expect(box().value).toBe(`"/Users/p/My File.txt" /tmp/b.txt `);
    expect(send).not.toHaveBeenCalled();
    expect(host.querySelector('[data-drop-note]')).toBeNull();
  });

  it('of another machine gets a note, and the box stays as it was', () => {
    act(() => root.render(<PromptBox agent={agent()} source={empty} send={async () => ({ ok: true as const })} />));
    act(() => { handleDrop(call('laptop'), () => box(), 100); });
    expect(box().value).toBe('');
    expect(host.querySelector('[data-drop-note]')?.textContent).toBe(t('drop-elsewhere'));
  });

  it('that is closed takes no drop', () => {
    act(() => root.render(<PromptBox agent={agent({ closed: true })} source={empty} send={async () => ({ ok: true as const })} />));
    let result = '';
    act(() => { result = handleDrop(call('mac'), () => host.firstElementChild, 100); });
    expect(result).toBe('none');
  });
});
