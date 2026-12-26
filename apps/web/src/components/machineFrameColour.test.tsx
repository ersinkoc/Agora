// @vitest-environment jsdom
// ADR-0113 amendment: with two machines or more, each machine card offers its frame colour as a radio group of the palette's swatches;
// a choice is kept on this device and becomes the machine's colour. With one machine nothing is offered.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { assignMachineColours, defaultMachineColour, MACHINE_COLOURS, MACHINE_COLOURS_KEY } from '../net/machineColour';
import type { MachineModel } from '../net/view';
import { NetworkView } from './NetworkView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const machine = (id: string): MachineModel => ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 });
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); window.localStorage.clear(); });

describe('a machine card\'s frame colour', () => {
  it('is a radio group of the palette with two machines, and a choice is kept on this device', () => {
    act(() => root.render(<NetworkView now={0} machines={[machine('laptop'), machine('desk')]} agents={[]} hubName="h" />));
    const groups = host.querySelectorAll('[role=radiogroup]');
    expect(groups.length).toBe(2);
    const laptop = [...groups].find((g) => g.getAttribute('aria-label')?.includes('laptop')) as HTMLElement;
    const swatches = [...laptop.querySelectorAll<HTMLButtonElement>('[role=radio]')];
    expect(swatches.map((b) => b.dataset.colour)).toEqual([...MACHINE_COLOURS, 'custom']);
    expect(swatches.filter((b) => b.getAttribute('aria-checked') === 'true').length).toBe(1);
    const other = swatches.find((b) => b.getAttribute('aria-checked') !== 'true') as HTMLButtonElement;
    act(() => other.click());
    expect(assignMachineColours(['laptop', 'desk']).get('laptop')).toBe(other.dataset.colour);
    expect(window.localStorage.getItem(MACHINE_COLOURS_KEY)).toContain('laptop');
    expect(laptop.querySelector('[aria-checked=true]')?.getAttribute('data-colour')).toBe(other.dataset.colour);
    // The way back shows only for a chosen colour, and forgets the choice.
    act(() => laptop.querySelector<HTMLButtonElement>('[data-colour=auto]')!.click());
    expect(window.localStorage.getItem(MACHINE_COLOURS_KEY)).not.toContain('laptop');
    expect(laptop.querySelector('[data-colour=auto]')).toBeNull();
  });

  it('takes a machine\'s own colour when another machine had it first', () => {
    // blackview and laptop both hash to violet: blackview sorts first and shows it, laptop shows the next free one.
    expect(defaultMachineColour('blackview')).toBe('violet');
    expect(defaultMachineColour('laptop')).toBe('violet');
    act(() => root.render(<NetworkView now={0} machines={[machine('laptop'), machine('blackview')]} agents={[]} hubName="h" />));
    const laptop = [...host.querySelectorAll('[role=radiogroup]')].find((g) => g.getAttribute('aria-label')?.includes('laptop')) as HTMLElement;
    expect(laptop.querySelector('[aria-checked=true]')?.getAttribute('data-colour')).not.toBe('violet');
    act(() => laptop.querySelector<HTMLButtonElement>('[data-colour=violet]')?.click());
    expect(laptop.querySelector('[aria-checked=true]')?.getAttribute('data-colour')).toBe('violet');
  });

  it('is not offered with one machine', () => {
    act(() => root.render(<NetworkView now={0} machines={[machine('laptop')]} agents={[]} hubName="h" />));
    expect(host.querySelector('[role=radiogroup]')).toBeNull();
  });
});
