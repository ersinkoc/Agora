// @vitest-environment jsdom
// S7c (t-11055, ADR-0024 Amendment C): a machine on the phone's Machines page has the window's tabs, each the window's address.
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MachinesPage } from '../screens';

describe("a machine's tabs on the phone's Machines page (S7c, t-11055)", () => {
  const machine = { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 };
  const draw = (focus?: string, part?: 'overview' | 'updates' | 'permissions' | 'settings') => renderToStaticMarkup(
    <MachinesPage machines={[machine, { ...machine, id: 'desk', name: 'Desk' }]} onBack={() => undefined} {...(focus ? { focus } : {})} {...(part ? { part } : {})} />);
  it("shows the window's four tabs, as links to the window's addresses, with the named one current and Settings last", () => {
    const html = draw('laptop', 'permissions');
    const tabs = [...html.matchAll(/data-machine-part="(\w+)"/g)].map((m) => m[1]);
    expect(tabs).toEqual(['overview', 'updates', 'permissions', 'settings']);
    expect(html).toContain('href="#/machines/laptop/updates"');
    expect(html).toContain('href="#/machines/laptop"');
    expect(html).toMatch(/aria-current="page"[^>]*data-machine-part="permissions"|data-machine-part="permissions"[^>]*aria-current="page"/);
    expect(html).toContain('data-part="permissions"');
  });
  it("says what the card's head said: online or not, and Hub where it is", () => {
    const html = draw('laptop');
    expect(html).toContain('data-machine-head');
    expect(html).toContain('Online');
    expect(renderToStaticMarkup(<MachinesPage machines={[{ ...machine, hubLocal: true, online: false }]} onBack={() => undefined} focus="laptop" />)).toMatch(/Hub[\s\S]*(offline|join again)/i);
  });
  it('opens on Overview, and the list of machines has no tabs', () => {
    expect(draw('laptop')).toContain('data-part="overview"');
    expect(draw()).not.toContain('data-machine-part');
  });
  it('explains a missing machine only after the list is live and preserves the way back', () => {
    const page = (focus: string, live: boolean, items: typeof machine[] = []) => renderToStaticMarkup(
      <MachinesPage machines={items} focus={focus} live={live} onBack={() => undefined} />);
    const html = page('gone', true);
    expect(html).toContain('This machine is no longer on the list.');
    expect(html).toContain('href="#/machines"');
    expect(html).not.toContain('data-machine-part');
    expect(page('gone', true, [machine])).toContain('Laptop');
    expect(page('gone', false)).not.toContain('data-missing-machine');
    expect(page('laptop', true, [{ ...machine, online: false }])).not.toContain('data-missing-machine');
    for (const tab of ['plans', 'map', 'health']) expect(page(tab, true)).not.toContain('data-missing-machine');
  });
});
