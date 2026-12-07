// @vitest-environment jsdom
// t-3845: the status bar's work in progress: an install this window started until the machine's finished event, and an update the
// person asked for while the machine reports its stage; one at a time with "+N", a click opens where it was started.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoMachines } from '../fixtures';
import { setLanguage, t } from '../i18n';
import { HANDON_MAX_MS, endHandOn, resetHandOns, startHandOn } from '../net/handingOn';
import { INSTALL_MAX_MS, installsAt, resetInstalls, settleInstalls, startInstall } from '../net/installing';
import type { MachineModel } from '../net/view';
import { UPDATE_MAX_MS, WorkStatus, workFacts } from './WorkStatus';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = 1_800_000_000_000;
let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  resetInstalls();
  resetHandOns();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  resetInstalls();
});

const machines = demoMachines as MachineModel[];
const updating = (stage: string, atMs = NOW - 60_000, byPolicy = false): MachineModel[] =>
  machines.map((m) => (m.id === 'build' ? { ...m, update: { version: '0.3.59', stage, code: '', atMs, ...(byPolicy ? { byPolicy } : {}) } } : m));
const install = (installId: string, startedMs = NOW - 1000) => ({ node: 'laptop', installId, name: 'Claude Code', startedMs });

describe('the work in progress', () => {
  it('names an install this window started, and an update the person asked for while the machine is at it', () => {
    const facts = workFacts({ machines: updating('downloading') }, [install('i1')], NOW);
    expect(facts.map((f) => f.text)).toEqual([
      t('shell-work-install', { name: 'Claude Code', machine: 'Laptop' }),
      t('shell-work-update', { machine: 'Build server', version: '0.3.59' }),
    ]);
    expect(facts.map((f) => [f.place, f.item])).toEqual([['settings', 'agents'], ['machines', 'build']]);
  });
  it('leaves out an update that ended, one the machine started on its own, and anything too old to still be going', () => {
    for (const stage of ['done', 'refused', 'put_back']) expect(workFacts({ machines: updating(stage) }, [], NOW)).toEqual([]);
    expect(workFacts({ machines: updating('restarting', NOW - 60_000, true) }, [], NOW)).toEqual([]);
    expect(workFacts({ machines: updating('verifying', NOW - UPDATE_MAX_MS) }, [], NOW)).toEqual([]);
    expect(installsAt([install('old', NOW - INSTALL_MAX_MS)], NOW)).toEqual([]);
  });
  it('keeps an install until the machine says that one is finished', () => {
    startInstall(install('i1'));
    startInstall(install('i2'));
    settleInstalls([{ node: 'laptop', installId: 'i1' }, { node: 'build', installId: 'i2' }]);
    const go = vi.fn();
    act(() => root.render(<WorkStatus state={{ machines, now: NOW } as never} nav={{ place: 'home', go }} />));
    expect(host.textContent).toBe(t('shell-work-install', { name: 'Claude Code', machine: 'Laptop' }));
    act(() => host.querySelector('button')?.click());
    expect(go).toHaveBeenCalledWith('settings', 'agents');
    act(() => settleInstalls([{ node: 'laptop', installId: 'i2' }]));
    expect(host.textContent).toBe('');
  });
  it('names a hand-on this window sent until it is answered, and a click opens that project\'s Board (t-4140)', () => {
    const handOn = { key: 'h1', task: 'Parser', machine: 'Desk', projectId: 'p', startedMs: NOW - 1000 };
    expect(workFacts({ machines }, [], NOW, [handOn]).map((f) => [f.text, f.place, f.item, f.icon]))
      .toEqual([[t('shell-work-handon', { title: 'Parser', machine: 'Desk' }), 'board', 'p', 'move']]);
    expect(workFacts({ machines }, [], NOW, [{ ...handOn, startedMs: NOW - HANDON_MAX_MS }])).toEqual([]);
    startHandOn(handOn);
    const go = vi.fn();
    act(() => root.render(<WorkStatus state={{ machines, now: NOW } as never} nav={{ place: 'home', go }} />));
    expect(host.textContent).toBe(t('shell-work-handon', { title: 'Parser', machine: 'Desk' }));
    act(() => host.querySelector('button')?.click());
    expect(go).toHaveBeenCalledWith('board', 'p');
    act(() => endHandOn('h1'));
    expect(host.textContent).toBe('');
  });
  it('shows the first and counts the rest', () => {
    startInstall(install('i1'));
    act(() => root.render(<WorkStatus state={{ machines: updating('verifying'), now: NOW } as never} nav={{ place: 'home', go: () => {} }} />));
    expect(host.textContent).toBe(`${t('shell-work-install', { name: 'Claude Code', machine: 'Laptop' })}+1`);
    expect(host.querySelector('button')?.getAttribute('title')).toContain(t('shell-work-update', { machine: 'Build server', version: '0.3.59' }));
  });
});
