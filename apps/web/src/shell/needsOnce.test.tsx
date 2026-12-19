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
    // The subjects are a row of tabs, the panel named by its tab.
    expect(host.querySelectorAll('#inspector-panel [role="tab"]').length).toBeGreaterThan(2);
    expect(host.querySelector('#inspector-panel')?.getAttribute('aria-labelledby')).toBe('rail-needs');
    draw('needs');
    expect(host.querySelector('#rail-needs')).toBeNull();
    // Home is the queue, so its sidebar leaves Needs you out and opens on the next subject, Changes, with the tab row still there.
    expect(host.querySelector('#rail-changes')?.getAttribute('aria-selected')).toBe('true');
    expect(host.querySelector('#inspector-panel [role="tablist"]')).not.toBeNull();
    // Closed, every other subject keeps its icon on its own key.
    draw('needs', false);
    expect(host.querySelector('#rail-clipboard')?.getAttribute('aria-keyshortcuts')).toBe('Alt+Shift+5');
    expect(onTab).not.toHaveBeenCalled();
  });
});
