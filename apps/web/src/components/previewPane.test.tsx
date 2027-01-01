// @vitest-environment jsdom
// ADR-0088 step 4: the Preview pane enters only the forwards this browser opened, in a sandboxed frame on the forward's own origin;
// opens a port with what the form says; shows a machine's suggestion as a card (never an open by itself) and a refusal in words.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import type { Forward } from '../net/preview';
import { PreviewPane } from './PreviewPane';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const machines = [{ id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 1, lastSeenMs: 1 }];
const fwd = (over: Partial<Forward> = {}): Forward => ({ node: 'mac', id: 'fwd-1', port: 5173, openedMs: 1, endsMs: Date.now() + 3_600_000, creator: 'web-me', ...over });
const state = (over: Partial<PreviewState> = {}): PreviewState => ({ forwards: [], suggestions: [], device: 'web-me', hostname: 'hub.example', ...over });
function actions(over: Partial<PreviewActions> = {}): PreviewActions {
  return {
    open: vi.fn(async (node: string, port: number) => ({ ok: true as const, forward: fwd({ node, port }) })),
    close: vi.fn(async () => undefined),
    enter: vi.fn(async () => ({ ok: true as const, port: 7451, ticket: 'T' })),
    ...over,
  };
}

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const render = async (s: PreviewState | undefined, a: PreviewActions | undefined, available = machines, preferredNode?: string) => {
  await act(async () => { root.render(<PreviewPane state={s} actions={a} machines={available} fleet={[]} preferredNode={preferredNode} />); });
};
const button = (text: string) => [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === text || b.getAttribute('aria-label') === text);
const fillPort = async (value: string) => {
  const port = host.querySelector('input') as HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(port, value);
    port.dispatchEvent(new Event('input', { bubbles: true }));
  });
};

describe('the Preview pane', () => {
  const unknown = { ok: false as const, code: 'preview.unknown', reason: '' };
  const announced = () => state({ forwards: [fwd()], announced: new Set(['mac/fwd-1']) });
  const openNew = async (a: PreviewActions) => {
    await render(state(), a);
    await fillPort('5173');
    await act(async () => { button('Open')!.click(); });
    expect(a.open).toHaveBeenCalledOnce();
  };

  it('enters once more when the Open reply beat the hub announcement', async () => {
    const a = actions({ enter: vi.fn<PreviewActions['enter']>().mockResolvedValueOnce(unknown)
      .mockResolvedValue({ ok: true, port: 7451, ticket: 'T' }) });
    await openNew(a);
    await render(state({ forwards: [fwd()] }), a);
    expect(host.querySelector('[role="alert"]')).toBeNull();
    expect(host.textContent).toContain('Opening the preview');
    await render(state({ forwards: [fwd()], announced: new Set(['other/fwd-1']) }), a);
    expect(a.enter).toHaveBeenCalledOnce();
    await render(announced(), a);
    await render(announced(), a);
    expect(a.enter).toHaveBeenCalledTimes(2);
    expect(host.querySelector('iframe')).not.toBeNull();
  });

  it('enters only once when the hub already knows the new forward', async () => {
    const a = actions();
    await openNew(a);
    await render(announced(), a);
    await render(announced(), a);
    expect(a.enter).toHaveBeenCalledOnce();
    expect(host.querySelector('iframe')).not.toBeNull();
  });

  it('stops waiting when the fresh forward ends', async () => {
    const a = actions({ enter: vi.fn(async () => unknown) });
    await openNew(a);
    await render(state({ forwards: [fwd()] }), a);
    await render(state(), a);
    expect(a.enter).toHaveBeenCalledOnce();
    expect(host.querySelector('[role="alert"]')).toBeNull();
    expect(host.querySelector('iframe')).toBeNull();
  });

  it('reports the original refusal after five seconds without an announcement', async () => {
    vi.useFakeTimers();
    try {
      const a = actions({ enter: vi.fn(async () => unknown) });
      await openNew(a);
      await render(state({ forwards: [fwd()] }), a);
      await act(async () => { vi.advanceTimersByTime(4999); });
      expect(host.querySelector('[role="alert"]')).toBeNull();
      await act(async () => { vi.advanceTimersByTime(1); });
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('This preview is unavailable. Check that the server is running, then open a new preview for its port.');
      await render(announced(), a);
      expect(a.enter).toHaveBeenCalledOnce();
    } finally { vi.useRealTimers(); }
  });

  it('does not retry a refusal of an existing forward', async () => {
    const a = actions({ enter: vi.fn(async () => unknown) });
    await render(state({ forwards: [fwd()] }), a);
    await act(async () => { button('View')!.click(); });
    await render(announced(), a);
    expect(a.enter).toHaveBeenCalledOnce();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('This preview is unavailable. Check that the server is running, then open a new preview for its port.');
  });

  it('shows a second refusal without waiting again', async () => {
    const a = actions({ enter: vi.fn(async () => unknown) });
    await openNew(a);
    await render(state({ forwards: [fwd()] }), a);
    await render(announced(), a);
    await render(announced(), a);
    expect(a.enter).toHaveBeenCalledTimes(2);
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('This preview is unavailable. Check that the server is running, then open a new preview for its port.');
  });


  // ADR-0067 Amendment A, A6: a window open at a way in says why a preview cannot open, and does not ask the hub for one.
  it('says why a preview cannot open at a tailnet name, without asking', async () => {
    const a = actions();
    await render(state({ hostname: 'mac.tail1234.ts.net', forwards: [fwd()] }), a);
    await act(async () => { button('View')?.click(); });
    expect(a.enter).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('open at a way in');
  });

  it('never says "open it again" for a refused close: it may still be open (t-13602)', async () => {
    const a = actions({ close: vi.fn(async () => 'node.offline') });
    await render(state({ forwards: [fwd()] }), a);
    await act(async () => { button('View')?.click(); });
    await act(async () => { button('Close')?.click(); });
    expect(a.close).toHaveBeenCalledOnce();
    const said = host.querySelector('[role="alert"]')?.textContent ?? '';
    expect(said).toContain(t('preview-close-uncertain'));
    expect(said).not.toContain(t('preview-uncertain'));
  });

  it('keeps the words of a refused close that are true for a close too: trust the device (agent-305)', async () => {
    const trust = actions({ close: vi.fn(async () => 'approval.signature_invalid') });
    await render(state({ forwards: [fwd()] }), trust);
    await act(async () => { button('View')?.click(); });
    await act(async () => { button('Close')?.click(); });
    const untrusted = host.querySelector('[role="alert"]')?.textContent ?? '';
    expect(untrusted).toContain('agora node trust --from-hub');
    expect(untrusted).toContain('mac');
  });

  it('says a refused close of an ended preview in its own words, not that it was not closed (agent-305)', async () => {
    const ended = actions({ close: vi.fn(async () => 'preview.expired') });
    await render(state({ forwards: [fwd()] }), ended);
    await act(async () => { button('View')?.click(); });
    await act(async () => { button('Close')?.click(); });
    const gone = host.querySelector('[role="alert"]')?.textContent ?? '';
    expect(gone).toContain(t('preview-error-unknown'));
    expect(gone).not.toContain(t('preview-not-closed'));
  });

  it('shows a later error in its own words, not those of an earlier refusal (t-13602)', async () => {
    const a = actions({ enter: vi.fn(async () => ({ ok: false as const, code: 'node.offline', reason: '' })) });
    await render(state({ forwards: [fwd()] }), a);
    await act(async () => { button('View')?.click(); });
    expect(host.querySelector('[role="alert"]')?.textContent).toContain(t('preview-uncertain'));
    await render(state({ hostname: 'mac.tail1234.ts.net', forwards: [fwd()] }), a);
    await act(async () => { button('View')?.click(); });
    const said = host.querySelector('[role="alert"]')?.textContent ?? '';
    expect(said).toContain('open at a way in');
    expect(said).not.toContain(t('preview-uncertain'));
  });

  it('says so where previews are not available', async () => {
    await render(undefined, undefined);
    expect(host.textContent).toContain('Previews are not available from this window.');
  });

  it('draws the form once the previews arrive after a first draw without them', async () => {
    // The window draws the pane before the hub's first answer: the same hooks must run on both draws (React #310 otherwise).
    await render(undefined, undefined);
    await render(state(), actions());
    expect(host.querySelector('form[aria-label="Open a port manually"]')).not.toBeNull();
  });

  it('opens the port the form names, for the hours chosen', async () => {
    const a = actions();
    await render(state(), a);
    await fillPort('5173');
    await act(async () => { button('Open')?.click(); });
    expect(a.open).toHaveBeenCalledWith('mac', 5173, 8 * 3600);
  });

  it('requires a new machine selection after an explicitly chosen machine disconnects', async () => {
    const a = actions();
    const s = state();
    const other = { ...machines[0]!, id: 'linux', name: 'Linux' };
    const both = [...machines, other];
    await render(s, a, both, 'mac');
    const select = host.querySelector('select')!;
    const chooseMachine = async (value: string) => {
      await act(async () => {
        select.value = value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
      });
    };
    await chooseMachine('linux');
    expect(select.value).toBe('linux');
    await fillPort('5173');
    await render(s, a, [...machines, { ...other, online: false }], 'mac');
    expect(select.value).toBe('');
    expect(select.selectedOptions[0]?.textContent).toBe('The machine is offline.');
    expect(button('Open')?.disabled).toBe(true);
    await render(s, a, both, 'mac');
    expect(select.value).toBe('');
    await act(async () => { button('Open')?.click(); });
    expect(a.open).not.toHaveBeenCalled();
    await chooseMachine('mac');
    await act(async () => { button('Open')?.click(); });
    expect(a.open).toHaveBeenCalledWith('mac', 5173, 8 * 3600);
  });

  it.each(['suggestion', 'manual'])('reuses an open forward on this device from the %s chooser', async (route) => {
    const existing = fwd();
    const a = actions();
    await render(state({
      forwards: [fwd({ id: 'another-device', creator: 'web-other' }), fwd({ id: 'another-machine', node: 'linux' }), existing],
      suggestions: route === 'suggestion' ? [{ node: 'mac', agentId: '', port: 5173, note: '', atMs: 1 }] : [],
    }), a);
    expect(a.enter).not.toHaveBeenCalled();
    if (route === 'manual') await fillPort('5173');
    const trigger = route === 'suggestion' ? host.querySelector<HTMLButtonElement>('.preview-suggestions[aria-label] button') : button('Open');
    expect(trigger).toBeDefined();
    if (route === 'suggestion') expect(trigger?.textContent?.trim()).toBe('View');
    await act(async () => { trigger?.click(); });
    expect(a.open).not.toHaveBeenCalled();
    expect(a.enter).toHaveBeenCalledExactlyOnceWith(existing);
  });

  it('asks for the open forwards when it is shown, once', async () => {
    const want = vi.fn();
    await render(undefined, undefined);
    expect(want).not.toHaveBeenCalled();
    await render(state(), actions({ want }));
    await render(state({ forwards: [fwd()] }), actions({ want }));
    expect(want).toHaveBeenCalledTimes(1);
  });

  it("enters a forward this browser opened in a sandboxed frame on the forward's origin", async () => {
    const a = actions();
    await render(state({ forwards: [fwd()] }), a);
    expect(a.enter).not.toHaveBeenCalled();
    await act(async () => { button('View')?.click(); });
    expect(a.enter).toHaveBeenCalledTimes(1);
    const frame = host.querySelector('iframe')!;
    expect(frame.getAttribute('src')).toBe('https://hub.example:7451/.agora-preview/enter?t=T');
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts allow-forms allow-same-origin allow-popups');
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
    expect(host.textContent).toContain('mac · port 5173');
    await act(async () => { button('Close')?.click(); });
    expect(a.close).toHaveBeenCalledWith(expect.objectContaining({ id: 'fwd-1' }));
  });

  it("lists another device's forward without entering it", async () => {
    const a = actions();
    await render(state({ forwards: [fwd({ creator: 'web-other' })] }), a);
    expect(a.enter).not.toHaveBeenCalled();
    expect(host.querySelector('iframe')).toBeNull();
    expect(host.textContent).toContain('opened on another device');
  });

  it("shows a machine's suggestion as a card that opens only when pressed", async () => {
    const a = actions();
    await render(state({ suggestions: [{ node: 'mac', agentId: '', port: 3000, note: 'vite', atMs: 1 }] }), a);
    expect(host.textContent).toContain('Port 3000 was reported on mac');
    expect(a.open).not.toHaveBeenCalled();
    const open = [...host.querySelectorAll('.preview-suggestion button')][0] as HTMLButtonElement;
    await act(async () => { open.click(); });
    expect(a.open).toHaveBeenCalledWith('mac', 3000, 8 * 3600);
  });

  // ADR-0088 Amendment B: a suggestion without a note (the machine noticed the agent's server) says the agent started a server; one
  // with a note keeps the agent's words. Dismiss hides the card and never opens anything.
  it('shows the newest five suggestions of a machine, and the rest after "N more" (t-11655)', async () => {
    const list = Array.from({ length: 8 }, (_, i) => ({ node: 'mac', agentId: '', port: 4000 + i, note: '', atMs: i + 1 }));
    await render(state({ suggestions: list }), actions());
    const ports = () => [...host.querySelectorAll('.preview-suggestion__text')].map((el) => el.textContent ?? '');
    expect(ports()).toHaveLength(5);
    expect(ports()[0]).toContain('4007');
    expect(ports().join(' ')).not.toContain('4002');
    expect(button('3 more on mac')).toBeDefined();
    await act(async () => { button('3 more on mac')?.click(); });
    expect(ports()).toHaveLength(8);
    expect(button('3 more on mac')).toBeUndefined();
  });

  it("says an agent started a server when there is no note, and dismisses a card without opening", async () => {
    const dismiss = vi.fn();
    const seen = vi.fn();
    const a = actions({ dismiss, seen });
    const fleet = [{ id: 'mac/agent-1', name: 'claude-1' }] as unknown as Parameters<typeof PreviewPane>[0]['fleet'];
    await act(async () => {
      root.render(<PreviewPane state={state({ suggestions: [
        { node: 'mac', agentId: 'mac/agent-1', port: 5173, note: '', atMs: 1 },
        { node: 'mac', agentId: 'mac/agent-1', port: 3000, note: 'the api', atMs: 2 },
      ] })} actions={a} machines={machines} fleet={fleet} />);
    });
    // Shown: the suggestions up to the newest are seen (More ⋯ drops its dot).
    expect(seen).toHaveBeenLastCalledWith('mac', 2);
    const cards = [...host.querySelectorAll('.preview-suggestion')].map((c) => c.textContent);
    expect(cards[1]).toContain('claude-1 started a server on port 5173 (mac)');
    expect(cards[0]).toContain('claude-1 says its app is on port 3000 (mac)');
    expect(cards[0]).toContain('the api');
    const close = button('Dismiss the suggestion for port 5173 on mac');
    expect(close?.textContent?.trim()).toBe('Dismiss');
    await act(async () => { close?.click(); });
    expect(dismiss).toHaveBeenCalledWith({ node: 'mac', agentId: 'mac/agent-1', port: 5173, note: '', atMs: 1 });
    expect(a.open).not.toHaveBeenCalled();
    setLanguage('tr');
    await act(async () => {
      root.render(<PreviewPane state={state({ suggestions: [{ node: 'mac', agentId: 'mac/agent-1', port: 5173, note: '', atMs: 1 }] })}
        actions={a} machines={machines} fleet={fleet} />);
    });
    expect(host.textContent).toContain(t('preview-suggested-started', { agent: 'claude-1', port: '5173', machine: 'mac' }));
    expect(host.textContent).toContain('bir sunucu başlattı');
  });

  // t-11697: a machine that does not trust this device refuses; the words name the machine and what to run there.
  it('names the machine that does not trust this device, and the command to run there', async () => {
    const enter = vi.fn<PreviewActions['enter']>().mockResolvedValue({ ok: false, code: 'node.policy_denied', reason: '' });
    await render(state({ forwards: [fwd()] }), actions({ enter }));
    await act(async () => { button('View')?.click(); });
    const alert = host.querySelector('[role="alert"]')?.textContent ?? '';
    expect(alert).toContain('mac did not accept the request');
    expect(alert).toContain('agora node trust --from-hub');
  });

  it('says in words why it could not enter', async () => {
    const enter = vi.fn<PreviewActions['enter']>()
      .mockResolvedValueOnce({ ok: false, code: 'preview.unavailable', reason: 'no_origin' })
      .mockResolvedValueOnce({ ok: true, port: 7451, ticket: 'T2' });
    await render(state({ forwards: [fwd()] }), actions({ enter }));
    await act(async () => { button('View')?.click(); });
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('through a proxy or another port');
    // t-395: the refusal is the stage's last word; it no longer says the preview is opening as well.
    expect(host.querySelector('.preview-stage [role="status"]')).toBeNull();
    await act(async () => { button('Retry now')?.click(); });
    expect(enter).toHaveBeenCalledTimes(2);
    expect(host.querySelector('iframe')?.getAttribute('src')).toContain('T2');
    await act(async () => { button('Switch app')?.click(); });
    expect(host.querySelector('iframe')).toBeNull();
    expect(button('View')).toBeDefined();
  });

  const inApp = async (invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown>, run: () => Promise<void>) => {
    const shell = window as unknown as { isTauri?: unknown; __TAURI_INTERNALS__?: unknown };
    shell.isTauri = true;
    shell.__TAURI_INTERNALS__ = { invoke };
    try { await run(); } finally { delete shell.isTauri; delete shell.__TAURI_INTERNALS__; }
  };

  it('in the desktop app shows a preview through the app\'s loopback mirror, never the hub\'s ticket address (ADR-0194)', async () => {
    const invoke = vi.fn(async (cmd: string) => cmd === 'preview_mirror_open' ? 50001 : undefined);
    await inApp(invoke, async () => {
      const a = actions();
      await render(state({ forwards: [fwd()] }), a);
      await act(async () => { button('View')?.click(); });
      expect(a.enter).toHaveBeenCalledWith(expect.objectContaining({ port: 5173 }), true);
      expect(invoke).toHaveBeenCalledWith('preview_mirror_open', { port: 7451, ticket: 'T' });
      const frame = host.querySelector('iframe');
      expect(frame?.getAttribute('src')).toBe('http://127.0.0.1:50001/');
      // The frame never gets to navigate the window, and the ticket is the app's alone.
      const sandbox = frame?.getAttribute('sandbox') ?? '';
      expect(sandbox).not.toMatch(/top-navigation|escape-sandbox/);
      expect(host.innerHTML).not.toContain('enter?t=');
      // A typed path stays on the mirror, and there is no "new tab" (the browser could not enter the mirror).
      expect(host.querySelector('[aria-label="Open in a new tab"]')).toBeNull();
      const address = host.querySelector('input[aria-label="Address"]') as HTMLInputElement;
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(address, '/a/b');
        address.dispatchEvent(new Event('input', { bubbles: true }));
      });
      await act(async () => { (host.querySelector('[aria-label="Reload"]') as HTMLButtonElement).click(); });
      expect(host.querySelector('iframe')?.getAttribute('src')).toBe('http://127.0.0.1:50001/a/b');
      // Leaving the preview ends the mirror.
      await act(async () => { button('Switch app')?.click(); });
      expect(invoke).toHaveBeenCalledWith('preview_mirror_close', { port: 50001 });
    });
  });

  it('in the desktop app an app that has no mirror sends previews to the browser (ADR-0048 Amendment B)', async () => {
    const invoke = vi.fn(async (cmd: string) => { if (cmd === 'preview_mirror_open') throw 'Command preview_mirror_open not found'; return undefined; });
    await inApp(invoke, async () => {
      const a = actions();
      await render(state({ forwards: [fwd()], suggestions: [{ node: 'mac', port: 5173, agentId: '', note: '', atMs: 1 }] }), a);
      await act(async () => { button('View')?.click(); });
      expect(host.textContent).toContain('The app could not show this preview');
      expect(host.querySelector('iframe')).toBeNull();
      await act(async () => { button('Open Agora in the browser')?.click(); });
      expect(invoke).toHaveBeenCalledWith('open_hub_in_browser', {});
      expect(host.querySelector('[role="alert"]')).toBeNull();
      expect(a.open).not.toHaveBeenCalled();
      invoke.mockRejectedValueOnce('refused');
      await act(async () => { button('Open Agora in the browser')?.click(); });
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('could not open your browser');
    });
  });

  it('in the desktop app a mirror that failed this once says so and can be retried', async () => {
    let tries = 0;
    const invoke = vi.fn(async (cmd: string) => { if (cmd !== 'preview_mirror_open') return undefined; if (tries++ === 0) throw 'entry'; return 50002; });
    await inApp(invoke, async () => {
      await render(state({ forwards: [fwd()] }), actions());
      await act(async () => { button('View')?.click(); });
      expect(host.querySelector('[role="alert"]')).not.toBeNull();
      expect(host.querySelector('iframe')).toBeNull();
      await act(async () => { button('Retry now')?.click(); });
      expect(host.querySelector('iframe')?.getAttribute('src')).toBe('http://127.0.0.1:50002/');
    });
  });

  it('prefers the focused machine and asks when there is no machine context', async () => {
    const available = [...machines, { ...machines[0]!, id: 'linux', name: 'linux' }];
    const a = actions();
    await render(state(), a, available);
    const select = host.querySelector('form select') as HTMLSelectElement;
    expect(select.value).toBe('');
    expect(button('Open')?.disabled).toBe(true);
    await render(state(), a, available, 'linux');
    expect(select.value).toBe('linux');
    await render(state(), a, available, 'offline');
    expect(select.value).toBe('');
  });

  it('ignores a second synchronous click on Open in new tab while enter is in flight', async () => {
    let resolveTabEnter!: (r: { ok: true; port: number; ticket: string }) => void;
    let enterCount = 0;
    const enter = vi.fn(async () => {
      enterCount += 1;
      if (enterCount === 1) return { ok: true as const, port: 7451, ticket: 'T1' };
      return new Promise<{ ok: true; port: number; ticket: string }>((resolve) => {
        resolveTabEnter = resolve;
      });
    });
    const fakeTab = { opener: {} as unknown, location: { href: '' }, close: vi.fn() };
    const openSpy = vi.spyOn(window, 'open').mockImplementation(() => fakeTab as unknown as Window);
    try {
      const a = actions({ enter });
      await render(state({ forwards: [fwd()] }), a);
      await act(async () => { button('View')?.click(); });
      const newTabBtn = button(t('preview-new-tab'));
      expect(newTabBtn).toBeDefined();
      await act(async () => {
        newTabBtn!.click();
        newTabBtn!.click();
      });
      expect(openSpy).toHaveBeenCalledTimes(1);
      expect(enter).toHaveBeenCalledTimes(2);
      await act(async () => { resolveTabEnter({ ok: true, port: 7451, ticket: 'T2' }); });
      expect(fakeTab.location.href).toBe('https://hub.example:7451/.agora-preview/enter?t=T2');
    } finally {
      openSpy.mockRestore();
    }
  });

  it('resets busy and ignores stale open() rejection when actions drops and recovers (F517029)', async () => {
    let rejectOpen!: (err: unknown) => void;
    const a = actions({ open: vi.fn(() => new Promise<{ ok: true; forward: Forward }>((_, rej) => { rejectOpen = rej; })) });
    await render(state(), a);
    await fillPort('5174');
    await act(async () => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
    const submitBtn = () => host.querySelector('form button[type="submit"]') as HTMLButtonElement;
    expect(submitBtn().disabled).toBe(true);

    await render(state(), undefined);
    await render(state(), a);
    expect(submitBtn().disabled).toBe(false);

    await act(async () => { rejectOpen(new Error('offline')); });
    expect(host.querySelector('[role="alert"]')).toBeNull();
  });
});
