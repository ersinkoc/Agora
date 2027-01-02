// @vitest-environment jsdom
// t-19513: an error nothing caught left an empty page. The net says it, outside all the window provides, and keeps what was typed.
import { act, useEffect, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { clearReloadDrafts, keepDraft, registerReloadDraft, storeHeldDrafts, takeReloadDraft } from '../net/reloadDrafts';
import { PartMissing } from './UpdatedNotice';
import { WindowNet } from './WindowNet';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root, said: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  setLanguage('en'); clearReloadDrafts();
  host = document.createElement('div'); document.body.append(host); root = createRoot(host, { onRecoverableError: () => {} });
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
  window.location.hash = '#/machines';
  draw(new Error('a mistake'));
  const net = host.querySelector('[data-window-lost]');
  expect(net?.textContent).toContain('Something in this window went wrong');
  expect(net?.textContent).not.toContain('could not be loaded');
  expect(net?.querySelectorAll('button')).toHaveLength(2);
  expect(net?.querySelector('button')?.textContent).toContain('Reload');
  expect(net?.querySelector('[data-window-home]')?.textContent).toBe('Back to Home');
  expect(said.mock.calls.flat().some((x: unknown) => String(x).includes('a mistake'))).toBe(true);
  expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
  window.location.hash = '';
});

it('a window that fails again at once does not lose the draft it had already taken', () => {
  const end = registerReloadDraft('prompt:a', () => ({ text: 'half a thought' }));
  const draw = (error?: unknown) => root.render(<WindowNet><Taker /><Broken error={error} /></WindowNet>);
  function Taker() { const [words] = useState(() => takeReloadDraft('prompt:a') as { text: string } | undefined); return <p>{words?.text}</p>; }
  act(() => root.render(<WindowNet><Broken error={new Error('first')} /></WindowNet>));
  end();
  act(() => root.unmount()); root = createRoot(host, { onRecoverableError: () => {} });
  act(() => draw(new Error('again')));
  expect(host.querySelector('[data-window-lost]')).not.toBeNull();
  expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
});

// agent-305's case: React draws a failed window once more, and keeps it when that goes well.
it('a draw that fails once and then goes well leaves no old draft behind, and loses none', () => {
  let left = 0;
  const Once = ({ n }: { n: number }) => { if (left > 0) { left -= 1; throw new Error(`once ${n}`); } return null; };
  act(() => root.render(<WindowNet><Composer words="half a thought" /><Once n={0} /></WindowNet>));
  left = 1;
  act(() => root.render(<WindowNet><Composer words="half a thought" /><Once n={1} /></WindowNet>));
  expect(left).toBe(0);
  expect(host.querySelector('[data-window-lost]')).toBeNull();
  expect(takeReloadDraft('prompt:a')).toBeUndefined();
  act(() => root.unmount()); root = createRoot(host, { onRecoverableError: () => {} });
  // The same at the first draw, with a draft in the record: the second try takes it again, and it is not left there.
  storeHeldDrafts({ entries: [['prompt:b', { text: 'from before' }]], budget: { left: 0 } });
  const seen: unknown[] = [];
  function Taker() { const [words] = useState(() => takeReloadDraft('prompt:b') as { text: string } | undefined); useEffect(() => { seen.push(words?.text); }, [words]); return null; }
  left = 1;
  act(() => root.render(<WindowNet><Taker /><Once n={2} /></WindowNet>));
  expect(left).toBe(0);
  expect(seen).toEqual(['from before']);
  expect(takeReloadDraft('prompt:b')).toBeUndefined();
});

// agent-305's second case: thrown while the net is drawn, an error would empty the window after all.
it('a composer that cannot say what it holds takes neither the net nor the other drafts away', () => {
  const end = registerReloadDraft('prompt:broken', () => { throw new Error('cannot say'); });
  const draw = (error?: unknown) => act(() => root.render(<WindowNet><Composer words="half a thought" /><Broken error={error} /></WindowNet>));
  draw();
  draw(new Error('a mistake'));
  expect(host.querySelector('[data-window-lost]')).not.toBeNull();
  expect(takeReloadDraft('prompt:a')).toEqual({ text: 'half a thought' });
  end();
});

it('offers the way home only away from Home, and goes there only once the page is loaded anew', () => {
  const lost = () => { act(() => root.render(<WindowNet key={window.location.hash}><Broken error={new Error('x')} /></WindowNet>)); return host.querySelector<HTMLButtonElement>('[data-window-home]'); };
  // The bare address opens the last place, which may be the one that fails.
  window.location.hash = '#/';
  expect(lost()).not.toBeNull();
  window.location.hash = '#/home';
  expect(lost()).toBeNull();
  window.location.hash = '#/machines';
  const home = lost()!;
  // A form with unsaved edits: the question comes first, and the address stays.
  keepDraft('open-form:x', true);
  act(() => home.click());
  expect(window.location.hash).toBe('#/machines');
  expect(document.querySelector('[role=alertdialog], [role=dialog]')).not.toBeNull();
  keepDraft('open-form:x', undefined); window.location.hash = '';
});

it('a part of another build is called an update', () => {
  act(() => root.render(<WindowNet><Broken error={new PartMissing(undefined)} /></WindowNet>));
  expect(host.querySelector('[data-window-lost]')?.textContent).toContain('Agora was updated');
});
