// @vitest-environment jsdom
// t-11886 (t-11453, agent-272's read): the phone's More says what the window's More ⋯ says. An agent not on screen that asked to open an
// address is a row (its name, its host), newest first, three and then a row counting the rest that opens Agents; a row brings the agent and
// opens nothing. The ⋯ link has the window's dot and name while an offer is not listed yet or the preview has a new suggestion; seeing
// More lists the offers, so the dot goes out and the rows stay.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { OpenUrlOffer } from '../net/openUrl';
import type { MachineModel } from '../net/view';
import { PhoneHome } from './Phone';
import { publishMoreNews, resetMoreNews } from './moreNews';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); resetMoreNews(); window.location.hash = ''; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); resetMoreNews(); window.location.hash = ''; });

const agent = (id: string): AgentTileModel =>
  ({ id: `n1/${id}`, name: `shell · ${id}`, accent: '', machine: 'laptop', machineId: 'n1', workspace: id, workspaceRef: { node: 'n1', id }, project: 'shop', state: 'working', preview: '' });
const fleet = ['a', 'b', 'c', 'd', 'e'].map(agent);
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 5, lastSeenMs: 0 }] as MachineModel[];
const offer = (id: string, at: number, over: Partial<OpenUrlOffer> = {}): OpenUrlOffer => ({
  node: 'n1', agentId: `n1/${id}`, offerId: `o-${id}-${at}`, scheme: 'https', host: `${id}.example.com`, port: 443, path: '/sign-in',
  loopback: false, callbackPort: 0, expiresAtMs: 9e15, atMs: at, ...over,
} as OpenUrlOffer);
const draw = (view: 'home' | 'more', onOpen: (id: string) => void = () => undefined) =>
  act(() => root.render(<PhoneHome view={view} agents={fleet} machines={machines} approvals={[]} link="live" onOpen={onOpen} onCommand={() => undefined} onLock={() => undefined} />));
const link = () => host.querySelector<HTMLElement>('[data-phone-more-link]');
const offerRows = () => [...host.querySelectorAll<HTMLElement>('[data-phone-more-offers] [data-more-offer]')];

describe("the phone's More and an agent asking to open an address", () => {
  it('lights the ⋯ link, named as the window names it, while an offer is not listed', () => {
    draw('home');
    expect(link()?.getAttribute('aria-label')).toBe('More');
    expect(link()?.querySelector('[data-open-new]')).toBeNull();
    act(() => publishMoreNews([offer('a', 1)], false));
    expect(link()?.getAttribute('aria-label')).toBe('More, an agent wants to open an address');
    expect(link()?.querySelector('[data-open-new]')).not.toBeNull();
    act(() => publishMoreNews([offer('a', 1)], true));
    expect(link()?.getAttribute('aria-label')).toBe('More, 2 new');
    act(() => publishMoreNews([], true));
    expect(link()?.getAttribute('aria-label')).toBe('More, a new preview suggestion');
    expect(link()?.querySelector('[data-preview-unseen]')).not.toBeNull();
  });

  it("lists the newest three agents' offers, then a row counting the rest; a loopback offer is Preview's, not a row", () => {
    act(() => publishMoreNews([offer('a', 1), offer('b', 2), offer('a', 6), offer('c', 3), offer('d', 4), offer('e', 5, { loopback: true, host: '127.0.0.1' })], false));
    draw('more');
    const rows = offerRows();
    expect(rows.map((r) => r.textContent)).toEqual(['shell · aa.example.com', 'shell · dd.example.com', 'shell · cc.example.com']);
    expect(rows[0]?.getAttribute('aria-label')).toBe('shell · a wants to open a.example.com');
    const rest = host.querySelector<HTMLAnchorElement>('[data-phone-more-offers] [data-more-offers-rest]');
    expect(rest?.textContent).toContain('1 more agent wants to open an address');
    expect(rest?.getAttribute('href')).toBe('#/agents');
    // agent-272's M1: a list of their own under a heading, after the places; Lock stays last.
    const offersList = host.querySelector('[data-phone-more-offers]') as HTMLElement;
    expect(offersList.closest('section')?.querySelector('h2')?.textContent).toBe('Asked to open an address');
    expect(host.querySelector('[data-phone-more] [data-more-offer]')).toBeNull();
    const lists = [...host.querySelectorAll('.phone-list')];
    expect(lists.indexOf(offersList)).toBe(1);
    expect(lists.at(-1)?.textContent).toContain('Lock');
  });

  it('brings the agent from its row and opens nothing; seeing More lists the offers, so the dot goes out and the row stays', () => {
    act(() => publishMoreNews([offer('b', 1)], false));
    const opened: string[] = [];
    const open = vi.spyOn(window, 'open');
    draw('more', (id) => opened.push(id));
    act(() => { offerRows()[0]?.click(); });
    expect(opened).toEqual(['n1/b']);
    expect(open).not.toHaveBeenCalled();
    draw('home');
    expect(link()?.querySelector('[data-open-new]')).toBeNull();
    expect(link()?.getAttribute('aria-label')).toBe('More');
    draw('more');
    expect(offerRows()).toHaveLength(1);
    // A new offer lights it again, away from More; one that comes while More is on screen is seen there.
    draw('home');
    act(() => publishMoreNews([offer('b', 1), offer('c', 2)], false));
    expect(link()?.querySelector('[data-open-new]')).not.toBeNull();
    draw('more');
    act(() => publishMoreNews([offer('b', 1), offer('c', 2), offer('d', 3)], false));
    expect(offerRows()).toHaveLength(3);
    draw('home');
    expect(link()?.querySelector('[data-open-new]')).toBeNull();
  });
});
