// @vitest-environment jsdom
// ADR-0157 Amendment A: the owner's Projects screen lists, under each machine, the folders of its own projects it could not open.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { applyEvent, fromSnapshot, machines, missingOf, type MachineModel } from '../net/view';
import { Details } from './Inspector';
import { MissingProjects } from './MissingProjects';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.replaceChildren(); });

const machine = (over: Partial<MachineModel> = {}): MachineModel => ({ id: 'laptop', name: 'Laptop', os: 'macos', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });

describe('a machine\'s missing project folders (ADR-0157 Amendment A)', () => {
  it('come from the snapshot and each start, which replaces them; a start that names none clears them', () => {
    const v = fromSnapshot({ nodes: [
      { nodeId: 'laptop', hostname: 'Laptop', online: true, missingProjects: ['/Users/eda/gone', '/Users/eda/no-commit'] },
      { nodeId: 'build', hostname: 'build', online: true },
    ] });
    const of = (id: string) => machines(v).find((m) => m.id === id)?.missingProjects;
    expect(of('laptop')).toEqual(['/Users/eda/gone', '/Users/eda/no-commit']);
    expect(of('build')).toBeUndefined();
    const start = (folders: string[]) => ({ producerId: 'laptop', seq: 1, atMs: 900, body: 'nodeOnline' as const, nodeOnline: { nodeId: 'laptop', hostname: 'Laptop', missingProjects: folders } });
    applyEvent(v, 1, start(['/Users/eda/moved']));
    expect(of('laptop')).toEqual(['/Users/eda/moved']);
    applyEvent(v, 2, start([]));
    expect(of('laptop')).toBeUndefined();
  });

  it('keep the hub\'s caps: the first 64, an empty or over-long folder left out', () => {
    expect(missingOf(undefined)).toBeUndefined();
    expect(missingOf([''])).toBeUndefined();
    const many = Array.from({ length: 70 }, (_, i) => `/p/${i}`);
    many.splice(1, 0, 'x'.repeat(4097));
    const kept = missingOf(many);
    expect(kept?.length).toBe(63);
    expect(kept?.at(-1)).toBe('/p/62');
  });

  it('show one row per folder under its machine, with why and what to do, and nothing when none is missing', () => {
    act(() => root.render(<MissingProjects machines={[machine(), machine({ id: 'build', name: 'Build' })]} />));
    expect(host.textContent).toBe('');
    act(() => root.render(<MissingProjects machines={[machine({ missingProjects: ['/Users/eda/gone', '/Users/eda/no-commit'] }), machine({ id: 'build', name: 'Build' })]} />));
    const section = host.querySelector('section');
    expect(section?.getAttribute('aria-label')).toBe(t('projects-missing-machine', { machine: 'Laptop' }));
    expect(host.querySelectorAll('section').length).toBe(1);
    const rows = [...host.querySelectorAll('li')];
    expect(rows.map((r) => r.querySelector('[dir="ltr"]')?.textContent)).toEqual(['/Users/eda/gone', '/Users/eda/no-commit']);
    expect(rows.every((r) => r.textContent?.includes(t('projects-missing-why')))).toBe(true);
    expect(host.textContent).toContain(t('projects-missing-fix'));
    // A fact of the machine: nothing to start or open.
    expect(host.querySelectorAll('button, a').length).toBe(0);
  });

  it('take the place of "No projects yet" on the Projects tab when a machine has only missing folders', () => {
    const none = { attention: [], approvals: [], changed: [], boards: [], messages: [], onOpen: () => {} };
    act(() => root.render(<Details tab="board" {...none} machines={[machine()]} />));
    expect(host.textContent).toContain(t('empty-board-title'));
    act(() => root.render(<Details tab="board" {...none} machines={[machine({ missingProjects: ['/Users/eda/gone'] })]} />));
    expect(host.textContent).not.toContain(t('empty-board-title'));
    expect(host.querySelector('[data-missing-projects]')?.textContent).toContain('/Users/eda/gone');
  });
});
