// @vitest-environment jsdom
// t-18968: a tile whose agent is the same object is still drawn again when anything else it shows has changed.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { demoAgents } from '../fixtures';
import { setLanguage } from '../i18n';
import { AgentTile, type TileContext } from './AgentTile';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const now = 10_000_000;
const agent = { ...demoAgents.find((a) => a.state === 'working' && !a.closed)!, since: now - 300_000 };
const before: TileContext = { group: 'machine', now, number: { text: '#7', full: 'mac/agent-7' } };
let host: HTMLElement, root: Root;
beforeEach(() => { setLanguage('en'); host = document.body.appendChild(document.createElement('div')); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const draw = (context: TileContext, fresh = false) => { act(() => root.render(<AgentTile key={fresh ? 'fresh' : 'kept'} agent={agent} context={context} />)); return host.textContent; };

it.each<[string, TileContext]>([
  ['the link is no longer live', { ...before, stale: true }],
  ['its number says its machine too', { ...before, number: { text: 'mac #7', full: 'mac/agent-7' } }],
  ['it has no number any more', { group: 'machine', now }],
  ['the time', { ...before, now: now + 3_600_000 }],
  ['the grouping', { ...before, group: 'project' }],
  ['the short card', { ...before, short: true }],
  ['the working card', { ...before, working: true }],
])('follows when %s', (_what, after) => {
  const first = draw(before), kept = draw(after);
  expect(kept).not.toBe(first);
  expect(kept).toBe(draw(after, true));
});
