// @vitest-environment jsdom
// F519066 (t-13705): what a machine named in an Activity row (the device of a decision it reported, the agent, the machine) is shown
// cleaned as every shown text is (ADR-0073), its hidden and bidi characters made visible, never acting on the row's text.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AuditRow } from '../net/audit';
import { AuditPage } from './AuditPage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const RLO = '\u202e';
const PDF = '\u202c';
const BIDI = /[\u200b-\u200f\u202a-\u202e\u2066-\u2069]/u;

it('a machine-named device, agent and machine are shown without hidden characters', async () => {
  const rows: AuditRow[] = [
    { id: 1, atMs: 1, who: '', device: `web-${RLO}owner${PDF}`, session: '', action: 'approval.decision.edit', node: `m${RLO}1`, agentId: `claude-${RLO}1`, outcome: 'allowed_once:machine' },
    { id: 2, atMs: 1, who: 'owner', session: '', action: 'DirectoryInspect', node: `rm${RLO}two`, agentId: '', outcome: 'ok' },
  ];
  await act(async () => { root.render(<AuditPage load={async () => ({ ok: true, rows, older: false })} />); });
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  const items = [...host.querySelectorAll('li')];
  expect(items).toHaveLength(2);
  for (const item of items) expect(BIDI.test(item.textContent ?? '')).toBe(false);
  expect(items[0]?.querySelector('[title^="The device the machine named"]')?.textContent).toBe('web-\\u{202e}owner\\u{202c}');
  expect(items[0]?.textContent).toContain('claude-\\u{202e}1');
  expect(items[0]?.textContent).toContain('m\\u{202e}1');
  expect(items[1]?.textContent).toContain('rm\\u{202e}two');
});

// t-19127: every other page calls a machine by its name.
it('a machine is shown by its name, its id beside it on hover; one that is gone keeps its id, and a sign-in or a setting is no machine', async () => {
  const row = (id: number, action: string, node: string): AuditRow => ({ id, atMs: 1, who: 'owner', session: '', action, node, agentId: '', outcome: 'ok' });
  const rows = [row(1, 'DirectoryInspect', 'n1'), row(2, 'DirectoryInspect', 'gone'), row(3, 'sign_in', 'n1'), row(4, 'settings.set', 'n1')];
  await act(async () => { root.render(<AuditPage load={async () => ({ ok: true, rows, older: false })} machines={[{ id: 'n1', name: `Lap${RLO}top` }]} />); });
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  const items = [...host.querySelectorAll('li')];
  expect(items[0]?.textContent).toContain('Lap\\u{202e}top');
  expect(items[0]?.querySelector('[title="n1"]')).not.toBeNull();
  expect(items[1]?.textContent).toContain('gone');
  // On a touch screen nothing hovers: the id stands beside the name there.
  expect(items[0]?.querySelector('[data-audit-machine-id]')?.textContent).toBe(' · n1');
  expect(items[0]?.querySelector('[data-audit-machine-id]')?.className).toContain('hidden pointer-coarse:inline');
  expect(items[1]?.querySelector('[data-audit-machine-id]')).toBeNull();
  for (const item of items.slice(2)) { expect(item.textContent).toContain('n1'); expect(item.textContent).not.toContain('Lap'); }
});

it('two machines of one name are told apart by their ids', async () => {
  const row = (id: number, node: string): AuditRow => ({ id, atMs: 1, who: 'owner', session: '', action: 'DirectoryInspect', node, agentId: '', outcome: 'ok' });
  await act(async () => { root.render(<AuditPage load={async () => ({ ok: true, rows: [row(1, 'n1'), row(2, 'n2'), row(3, 'n3')], older: false })}
    machines={[{ id: 'n1', name: 'Laptop' }, { id: 'n2', name: 'Laptop' }, { id: 'n3', name: 'Server' }]} />); });
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  const ids = [...host.querySelectorAll('[data-audit-machine-id]')];
  expect(ids.map((e) => e.textContent)).toEqual([' · n1', ' · n2', ' · n3']);
  expect(ids.map((e) => e.className.includes('hidden'))).toEqual([false, false, true]);
});
