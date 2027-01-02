// @vitest-environment jsdom
// t-19513: an error nothing caught left an empty page. The net says it, outside all the window provides, and keeps what was typed.
import { act, useEffect, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { clearReloadDrafts, registerReloadDraft, takeReloadDraft } from '../net/reloadDrafts';
import { PartMissing } from './UpdatedNotice';
import { WindowNet } from './WindowNet';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root, said: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  setLanguage('en'); clearReloadDrafts();
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  said = vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); clearReloadDrafts(); });

function Composer({ words }: { words: string }) {
  useEffect(() => registerReloadDraft('prompt:a', () => ({ text: words })), [words]);
  return <p>{words}</p>;
}
const Broken = ({ error }: { error?: unknown }) => { if (error) throw error; return null; };

it('draws the window as it is', () => {
  act(() => root.render(<WindowNet><p data-inside="" /></WindowNet>));
  expect(host.innerHTML).toBe('<p data-inside=""></p>');
});

it('says it in plain words, keeps the error in the console and the draft for the reload', () => {
  const draw = (error?: unknown) => act(() => root.render(<WindowNet><Composer words="half a thought" /><Broken error={error} /></WindowNet>));
  draw();
  draw(new Error('a mistake'));
  const net = host.querySelector('[data-window-lost]');
  expect(net?.textContent).toContain('Something in this window went wrong');
  expect(net?.textContent).not.toContain('could not be loaded');
  expect(net?.querySelectorAll('button')).toHaveLength(1);
  expect(net?.querySelector('button')?.textContent).toContain('Reload');
  expect(said.mock.calls.flat().some((x: unknown) => String(x).includes('a mistake'))).toBe(true);
  expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
});

it('a window that fails again at once does not lose the draft it had already taken', () => {
  const end = registerReloadDraft('prompt:a', () => ({ text: 'half a thought' }));
  const draw = (error?: unknown) => root.render(<WindowNet><Taker /><Broken error={error} /></WindowNet>);
  function Taker() { const [words] = useState(() => takeReloadDraft('prompt:a') as { text: string } | undefined); return <p>{words?.text}</p>; }
  act(() => root.render(<WindowNet><Broken error={new Error('first')} /></WindowNet>));
  end();
  act(() => root.unmount()); root = createRoot(host);
  act(() => draw(new Error('again')));
  expect(host.querySelector('[data-window-lost]')).not.toBeNull();
  expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
});

it('a part of another build is called an update', () => {
  act(() => root.render(<WindowNet><Broken error={new PartMissing(undefined)} /></WindowNet>));
  expect(host.querySelector('[data-window-lost]')?.textContent).toContain('Agora was updated');
});
