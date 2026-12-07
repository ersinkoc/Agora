// @vitest-environment jsdom
// ADR-0048 Amendment D: in the Mac desktop app a window as narrow as a phone has the phone's top bar as its title bar. The bar moves the
// window from anywhere but its controls (`deep`), and keeps clear of the window's buttons (phone.css). Elsewhere it carries nothing.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
const mac = vi.hoisted(() => ({ on: true }));
vi.mock('../keys/strokes', async (real) => ({
  ...(await real<typeof import('../keys/strokes')>()),
  get IS_MAC() { return mac.on; },
}));
const { PhoneAgent, PhoneHome } = await import('./Phone');

const agent: AgentTileModel = { id: 'n1/a', name: 'claude · teal', accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'p', state: 'idle', preview: '' };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
type AppWindow = { isTauri?: boolean; __TAURI_INTERNALS__?: { invoke: () => Promise<unknown> } };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  const w = window as unknown as AppWindow;
  delete w.isTauri;
  delete w.__TAURI_INTERNALS__;
  mac.on = true;
});

const inApp = () => Object.assign(window as unknown as AppWindow, { isTauri: true, __TAURI_INTERNALS__: { invoke: () => Promise.resolve(undefined) } });
const screens = {
  home: () => <PhoneHome agents={[agent]} machines={machines} approvals={[]} link="live" onOpen={() => undefined} onLock={() => undefined} />,
  agent: () => <PhoneAgent agent={agent} agents={[agent]} machines={machines} approvals={[]} onBack={() => undefined} onOpen={() => undefined} />,
};
const bar = () => host.querySelector<HTMLElement>('.phone__top');

describe("the phone's top bar in the Mac desktop app", () => {
  for (const [name, screen] of Object.entries(screens)) {
    it(`moves the window from the ${name} screen, around its buttons`, () => {
      inApp();
      act(() => root.render(screen()));
      expect(bar()?.getAttribute('data-tauri-drag-region')).toBe('deep');
      // The app's drag script leaves a press on a control to the control: every one in the bar is a button.
      for (const b of bar()?.querySelectorAll('button') ?? []) expect(b.hasAttribute('data-tauri-drag-region')).toBe(false);
    });
  }
  it('carries nothing in a browser, or in the app on another system', () => {
    act(() => root.render(screens.home()));
    expect(bar()?.hasAttribute('data-tauri-drag-region')).toBe(false);
    act(() => root.unmount());
    root = createRoot(host);
    inApp();
    mac.on = false;
    act(() => root.render(screens.home()));
    expect(bar()?.hasAttribute('data-tauri-drag-region')).toBe(false);
  });
  it('keeps clear of the window buttons only where the app sets their width', () => {
    const css = readFileSync(join(__dirname, 'phone.css'), 'utf8');
    const top = css.slice(css.indexOf('.phone__top {'), css.indexOf('}', css.indexOf('.phone__top {')));
    expect(top).toContain('padding-left: max(var(--space-2), var(--agora-traffic-lights-width, 0px));');
  });
});
