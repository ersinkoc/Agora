// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { CampusOverview } from './CampusOverview';
import type { campusOverview } from './overview';

type Overview = ReturnType<typeof campusOverview>;
const overview = (): Overview => ({
  online: 1, machines: 1, working: 1, idle: 0, needsYou: [], attentionByMachine: new Map(), tasks: { open: 2, claimed: 1, review: 0 },
  work: [{ id: 'id:web-shop', name: 'web-shop', count: 3, review: 0, floors: [] }], connections: [],
} as unknown as Overview);

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

// t-6019: Remove from list stood beside a Project work row as a button and, in a narrow panel, crushed the row to a letter a line. It is in
// the row's ⋯ (a project row's menu everywhere), and the row holds only its card and that ⋯.
it("keeps Project work's Remove from list in the row's ⋯, never beside the card", async () => {
  act(() => root.render(<CampusOverview overview={overview()} projects={[]} changes={[]} names={new Map()} locations={new Map()} now={0}
    onProject={() => {}} onVisit={() => {}} onBoard={() => {}} />));
  const card = [...host.querySelectorAll<HTMLButtonElement>('button.office-row')].find((b) => b.textContent?.startsWith('web-shop'))!;
  expect(card).toBeTruthy();
  // The name is one line (cut with an ellipsis in a narrow panel), and the whole name is the row's title.
  expect(card.title).toBe('web-shop');
  expect(card.querySelector('.office-work-name')?.textContent).toBe('web-shop');
  const row = card.parentElement!;
  expect([...row.querySelectorAll('button')].map((b) => b.textContent?.trim() || b.getAttribute('aria-label'))).toEqual([card.textContent?.trim(), 'Actions for web-shop']);
  expect(host.textContent).not.toContain('Remove from list');
  const more = row.querySelector<HTMLButtonElement>('button[aria-label="Actions for web-shop"]')!;
  await act(async () => more.click());
  const remove = [...document.querySelectorAll<HTMLElement>('[role^=menuitem]')].find((item) => item.textContent?.includes('Remove from list'));
  expect(remove).toBeTruthy();
  await act(async () => remove!.click());
  expect(host.querySelector('[data-project-removed]')?.textContent).toContain('Removed web-shop');
});
