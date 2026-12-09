// @vitest-environment jsdom
// t-4699 (ADR-0161 on Home): a working agent's card says what it reports it is doing ("Editing src/auth.rs") ahead of its preview, as the
// Agents list, the Office and the phone already do. A request it waits on and why it stopped keep their place; a closed agent or one that
// does not work keeps the line it had. A live window's preview is always empty (net/view.ts), so before this Home showed no line at all.
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { AgentTile, type TileContext } from './AgentTile';

const NOW = 1_000_000_000;
const working: AgentTileModel = {
  id: 'n1/a1', name: 'claude · amber', accent: 'var(--agent-amber)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'login-fix',
  project: 'login-fix', state: 'working', preview: '', activity: { kind: 'edit', path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 1 },
};
const home: TileContext = { group: 'project', now: NOW, short: true };
const compact: TileContext = { group: 'machine', now: NOW };
// The card's one line (`tile__line` on Home's short card, `tile__activity` on the compact tile), or '' without one.
const lineOf = (agent: AgentTileModel, context: TileContext): string => {
  const host = document.createElement('div');
  host.innerHTML = renderToStaticMarkup(<AgentTile agent={agent} context={context} />);
  return host.querySelector('.tile__line, .tile__activity')?.textContent ?? '';
};

beforeEach(() => setLanguage('en'));

describe('Home says what a working agent is doing (ADR-0161, t-4699)', () => {
  it('on its card, in the window words, on Home and on the compact tile', () => {
    expect(lineOf(working, home)).toBe('Editing src/auth.rs');
    expect(lineOf(working, compact)).toBe('Editing src/auth.rs');
  });

  it('ahead of its preview', () => {
    expect(lineOf({ ...working, preview: 'Running cargo test' }, home)).toBe('Editing src/auth.rs');
  });

  it('without a reported line, the preview as before', () => {
    const { activity: _, ...plain } = working;
    expect(lineOf({ ...plain, preview: 'Running cargo test' }, home)).toBe('Running cargo test');
    expect(lineOf(plain, home)).toBe('');
  });

  it('a request it waits on keeps its place', () => {
    expect(lineOf({ ...working, state: 'needs-you' }, { ...home, ask: 'Edit src/auth.rs' })).toBe('Asks: Edit src/auth.rs');
  });

  it('not for a closed agent or one that does not work', () => {
    expect(lineOf({ ...working, closed: true, state: 'finished' }, home)).toBe('');
    expect(lineOf({ ...working, state: 'idle', interrupted: { resumable: false } }, home)).toBe(lineOf({ ...working, state: 'idle', interrupted: { resumable: false }, activity: undefined }, home));
    expect(lineOf({ ...working, state: 'idle', preview: 'done' }, home)).toBe('done');
  });
});
