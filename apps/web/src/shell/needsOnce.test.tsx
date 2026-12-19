// @vitest-environment jsdom
// t-5470 (UI round 9 finish, t-5392's shots): where the main area is what needs you, nothing repeats it. Since t-11053 (ADR-0024
// Amendment C) that is Home, whose list is the queue: the right sidebar leaves out its Needs you tab there (it opens on the next subject,
// the saved choice untouched).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { Inspector } from '../components/Inspector';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });

describe('Home says what needs you once (t-5470)', () => {
  it('leaves the Needs you tab out of the right sidebar there, opening on the next subject without saving it', () => {
    const onTab = vi.fn();
    const draw = (without?: 'needs', open = true) => act(() => root.render(<Inspector open={open} attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]}
      onOpen={() => {}} onResolve={() => {}} onOpenChange={() => {}} tab="needs" onTab={onTab} {...(without ? { without } : {})} />));
    draw();
    expect(host.querySelector('#rail-needs')).not.toBeNull();
    // Two subjects: a row of tabs, the panel named by its tab.
    expect(host.querySelectorAll('#inspector-panel [role="tab"]')).toHaveLength(2);
    expect(host.querySelector('#inspector-panel')?.getAttribute('aria-labelledby')).toBe('rail-needs');
    draw('needs');
    expect(host.querySelector('#rail-needs')).toBeNull();
    // ADR-0024 Amendment C S5: the shell's sidebar has Needs you and Clipboard only, so it opens on Clipboard; with one subject left the
    // header names it, so there is no tab row and the panel is a region named by its header.
    expect(host.querySelector('#inspector-panel [role="tablist"]')).toBeNull();
    const panel = host.querySelector('#inspector-panel');
    expect(panel?.getAttribute('role')).toBe('region');
    expect(host.querySelector(`#${panel?.getAttribute('aria-labelledby') ?? 'none'}`)?.textContent).toBe('Clipboard');
    // Closed, the rail keeps Clipboard's icon, on its own key.
    draw('needs', false);
    expect(host.querySelector('#rail-clipboard')?.getAttribute('aria-keyshortcuts')).toBe('Alt+Shift+2');
    expect(onTab).not.toHaveBeenCalled();
  });
});
