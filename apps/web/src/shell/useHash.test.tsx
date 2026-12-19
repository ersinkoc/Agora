// @vitest-environment jsdom
// t-11532: the window's address is read as each change arrives. The shell's own write (a click on a place) followed at once by another
// change back to the address the window had before must still be read as two changes, so the window goes where the last one says.
import { act, useEffect, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ownAddress, useHash, writeAddress } from './nav';

// What App's place effect does with each address: its own write is left alone, any other one moves the window.
function Probe({ seen }: { seen: Array<[string, boolean]> }) {
  const [hash] = useHash();
  useEffect(() => { seen.push([hash, ownAddress(hash)]); }, [hash, seen]);
  return null;
}

// Both hashchange events of two changes made in one moment, delivered after the second change, with no render between them.
const changesArrive = () => act(async () => { await new Promise((r) => setTimeout(r, 30)); });

let root: Root | undefined;
const render = (el: ReactElement) => act(() => { root = createRoot(document.body.appendChild(document.createElement('div'))); root.render(el); });

describe('useHash (t-11532)', () => {
  beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; history.replaceState(null, '', '#/chat'); ownAddress(''); });
  afterEach(() => { act(() => root?.unmount()); root = undefined; document.body.replaceChildren(); history.replaceState(null, '', '#'); });

  it('reads the shell’s own write and an address set right after it as two changes, even back to where the window was', async () => {
    const seen: Array<[string, boolean]> = [];
    render(<Probe seen={seen} />);
    await changesArrive();
    expect(seen).toEqual([['#/chat', false]]);
    // A click on Home: the shell writes Home's address, and a link (or a script) sets #/chat before the first event is handled.
    act(() => { writeAddress('#/home'); });
    act(() => { window.location.hash = '#/chat'; });
    await changesArrive();
    expect(window.location.hash).toBe('#/chat');
    expect(seen).toEqual([['#/chat', false], ['#/home', true], ['#/chat', false]]);
    // The own write was taken once: an address set to Home from outside later is a move like any other.
    act(() => { window.location.hash = '#/home'; });
    await changesArrive();
    expect(seen.at(-1)).toEqual(['#/home', false]);
  });

  it('takes one change once, and the shell’s own write once', async () => {
    const seen: Array<[string, boolean]> = [];
    render(<Probe seen={seen} />);
    act(() => { writeAddress('#/agents', true); });
    await changesArrive();
    act(() => { window.location.hash = '#/usage'; });
    await changesArrive();
    expect(seen).toEqual([['#/chat', false], ['#/agents', true], ['#/usage', false]]);
  });
});
