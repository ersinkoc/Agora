// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { withRequestHistory } from './changes';
import { ChangeList, MessageRoute, routeNameParts } from './ChangeList';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// Office round 5: a message row's route shortens each name's kind and keeps the colour word that tells two agents of one kind apart.
describe('a message route on one line', () => {
  it('splits a name at its last " · ", and leaves a name without one whole', () => {
    expect(routeNameParts('acp-chat · amber')).toEqual(['acp-chat', '· amber']);
    expect(routeNameParts('shell · rose 2')).toEqual(['shell', '· rose 2']);
    expect(routeNameParts('a · b · c')).toEqual(['a · b', '· c']);
    expect(routeNameParts('release-bot')).toEqual(['release-bot', '']);
    expect(routeNameParts(' · x')).toEqual([' · x', '']);
  });

  it('draws the names with their colour words kept, and says the whole route to a reader', () => {
    setLanguage('en');
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(<MessageRoute from="acp-chat · mint" to="acp-chat · amber" />));
    const route = host.querySelector('.office-change-route')!;
    expect(route.getAttribute('title')).toBe('acp-chat · mint → acp-chat · amber');
    expect(route.querySelector('.sr-only')?.textContent).toBe('acp-chat · mint → acp-chat · amber');
    expect([...route.querySelectorAll('.office-route-tail')].map((x) => x.textContent)).toEqual(['· mint', '· amber']);
    expect(route.querySelector('.office-route-names')?.getAttribute('aria-hidden')).toBe('true');
    act(() => root.unmount());
  });
});

// Office round 5: a state's row in "Just now" says what the agent does in it, as its desk tag does. t-5498: on one line, beside its state's
// mark; the state's word is read out, and drawn only when the row says nothing else.
describe('a state row in "Just now"', () => {
  it("says what the agent does after its state, and nothing more when it does nothing the window knows", () => {
    setLanguage('en');
    const host = document.createElement('div');
    const root = createRoot(host);
    const now = 1_000_000;
    const changes = [
      { key: 'a', kind: 'state' as const, atMs: now - 10_000, agentId: 'm/a', state: 'working' as const },
      { key: 'b', kind: 'state' as const, atMs: now - 10_000, agentId: 'm/b', state: 'idle' as const },
    ];
    const names = new Map([['m/a', 'shell · mint'], ['m/b', 'shell · rose']]);
    const asked: string[] = [];
    const doing = (id: string, state: string) => { asked.push(`${id}:${state}`); return id === 'm/a' ? 'Fix the login' : undefined; };
    act(() => root.render(<ChangeList changes={changes} names={names} locations={new Map()} now={now} onVisit={() => {}} doing={doing} />));
    expect([...host.querySelectorAll('.office-row small')].map((x) => x.textContent)).toEqual(['Fix the login · just now', 'Idle · just now']);
    expect([...host.querySelectorAll('.office-row .sr-only')].map((x) => x.textContent)).toEqual([' · Working']);
    expect([...host.querySelectorAll('.office-row')].map((x) => x.getAttribute('title'))).toEqual(['shell · mint · Working · Fix the login · just now', 'shell · rose · Idle · just now']);
    expect(asked).toEqual(['m/a:working', 'm/b:idle']);
    // The time is one piece that wraps whole.
    expect([...host.querySelectorAll('.office-change-when')].map((x) => x.textContent)).toEqual(['· just now', '· just now']);
    act(() => root.render(<ChangeList changes={changes} names={names} locations={new Map()} now={now} onVisit={() => {}} />));
    expect(host.querySelector('.office-row small')?.textContent).toBe('Working · just now');
    // t-4478 (R6-4): each row's mark is drawn in its state's colour (the state class around it), Working blue as everywhere else.
    expect([...host.querySelectorAll('[data-change-mark]')].map((x) => x.className)).toEqual(['state state--working', 'state state--idle']);
    act(() => root.unmount());
  });
});

it('distinguishes an earlier request from another one still pending for the same agent', () => {
  setLanguage('en');
  const host = document.createElement('div');
  const root = createRoot(host);
  const changes = withRequestHistory([
    { key: 'approval:m/new', kind: 'approval' as const, agentId: 'm/a', atMs: 200 },
    { key: 'approval:m/old', kind: 'approval' as const, agentId: 'm/a', atMs: 100 },
  ], [{ id: 'm/new' }]);
  try {
    act(() => root.render(<ChangeList changes={changes} names={new Map([['m/a', 'Amber']])} locations={new Map()} now={300} onVisit={() => {}} />));
    const rows = [...host.querySelectorAll('.office-row')];
    expect(rows.map(row => row.getAttribute('title'))).toEqual(['Amber · Needs you · just now', 'Amber · Asked earlier · just now']);
    expect(rows[0]?.querySelector('.state--needs-you')).not.toBeNull();
    expect(rows[1]?.querySelector('.state--needs-you')).toBeNull();
  } finally { act(() => root.unmount()); }
});
