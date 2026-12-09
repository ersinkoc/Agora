// @vitest-environment jsdom
// F2540 (t-5210): a link in a chat says where it goes. While the pointer is over it, or it has the keyboard's focus, the address it opens
// is shown at the bottom edge of the conversation, as the terminal shows a link's address (docs/ux/terminal-fidelity.md), and it is the
// link's tooltip; and its words never name another host than the one it opens (net/markdown.ts `linkText`).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { EarlierChat } from './EarlierChat';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

const EVIL = 'https://evil.example/steal';
const reply: ChatLine = { id: 1, atMs: 0, role: 'agent', kind: 'text', text: `Read [https://github.com/agora/agora](${EVIL}) or [the docs](https://example.com/docs).`, path: '' };
const agent: AgentTileModel = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };
const hint = (within: ParentNode = document) => within.querySelector('[data-link-hint]')?.textContent;
const over = (el: Element) => act(() => { el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); });

function check(scope: ParentNode) {
  const links = [...scope.querySelectorAll('a[href]')] as HTMLAnchorElement[];
  const evil = links.find((a) => a.getAttribute('href') === EVIL) as HTMLAnchorElement;
  const docs = links.find((a) => a.getAttribute('href') === 'https://example.com/docs') as HTMLAnchorElement;
  // Its words: the address it opens, never the one it claimed; plain words stay.
  expect(evil.textContent).toBe(EVIL);
  expect(docs.textContent).toBe('the docs');
  // Its tooltip is where it goes.
  expect(evil.title).toBe(EVIL);
  expect(hint(scope)).toBeUndefined();
  // Under the pointer: the address it opens, at the bottom edge; off it, gone.
  over(docs.querySelector('span') ?? docs);
  expect(hint(scope)).toBe('https://example.com/docs');
  over(scope.querySelector('[data-role=agent]') as Element);
  expect(hint(scope)).toBeUndefined();
  // With the keyboard's focus: the same; leaving, gone.
  act(() => evil.focus());
  expect(hint(scope)).toBe(EVIL);
  act(() => evil.blur());
  expect(hint(scope)).toBeUndefined();
}

it('the live conversation shows where a link goes, under the pointer and with focus', () => {
  const source: ChatSource = { connect(on) { on([reply], true); return { close() {} }; } };
  act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
  check(host);
});

it('an earlier conversation shows it too', async () => {
  const trigger = document.createElement('button');
  document.body.append(trigger);
  await act(async () => {
    root.render(<EarlierChat trigger={trigger} close={() => {}} load={async () => ({ lines: [reply], archiveVersion: new Uint8Array(), more: false })} />);
  });
  check(document.querySelector('[role=dialog]') as Element);
});
