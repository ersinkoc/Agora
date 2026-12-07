// The desktop app's menu commands (net/desktopCommand.ts, t-3844): which ids its menu may run, and that the hook is there only inside the app.
import { describe, expect, it, vi } from 'vitest';
import { registerCommand } from '../keys/registry';
import { DESKTOP_COMMANDS, desktopCommand, installDesktopCommands } from './desktopCommand';

describe("the menu's commands", () => {
  it('runs Close Pane, Reopen Closed Tab and Settings through their handlers', () => {
    const run = vi.fn((_id: string) => true);
    for (const id of ['layout.close-pane', 'layout.reopen', 'go.settings']) expect(desktopCommand(id, run)).toBe(true);
    expect(run.mock.calls.map((c) => c[0])).toEqual(['layout.close-pane', 'layout.reopen', 'go.settings']);
  });

  it('refuses any other id, and anything that is not a string', () => {
    const run = vi.fn((_id: string) => true);
    for (const id of ['layout.close-all', 'window.safe-mode', 'palette.open', 'plugin.x.y', '', undefined, 3, ['go.settings'], { id: 'go.settings' }]) {
      expect(desktopCommand(id, run)).toBe(false);
    }
    expect(run).not.toHaveBeenCalled();
    expect(DESKTOP_COMMANDS).toEqual(['layout.close-pane', 'layout.reopen', 'go.settings']);
  });

  it("says false when the command has no handler on screen or cannot act now, and runs the handler that is there", () => {
    expect(desktopCommand('layout.reopen')).toBe(false);
    const ran = vi.fn();
    const off = registerCommand('layout.reopen', { run: ran, available: false });
    expect(desktopCommand('layout.reopen')).toBe(false);
    off();
    const off2 = registerCommand('layout.reopen', { run: ran });
    expect(desktopCommand('layout.reopen')).toBe(true);
    expect(ran).toHaveBeenCalledTimes(1);
    off2();
  });
});

describe('the hook', () => {
  it('is installed inside the desktop app only', () => {
    const browser = {} as Window & { __agoraCommand?: (id: unknown) => boolean };
    installDesktopCommands(browser);
    expect(browser.__agoraCommand).toBeUndefined();
    const app = { isTauri: true, __TAURI_INTERNALS__: { invoke: () => Promise.resolve() } } as unknown as Window & { __agoraCommand?: (id: unknown) => boolean };
    installDesktopCommands(app);
    expect(typeof app.__agoraCommand).toBe('function');
    expect(app.__agoraCommand?.('layout.close-all')).toBe(false);
  });
});
