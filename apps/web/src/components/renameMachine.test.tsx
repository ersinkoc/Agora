// @vitest-environment jsdom
// ADR-0073 Amendment A (t-6196): the rename dialog sends the trimmed name, offers the host name back for a named machine, refuses a
// name over the hub's limit before it is sent, and says why the hub refused one.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { RenameMachine } from './RenameMachine';
import { MachineFacts, MachineName } from './machineFacts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machine = { id: 'blackview', name: 'Build server', displayName: 'Build server', hostname: 'workstation', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 };
const field = () => document.querySelector<HTMLInputElement>('[data-rename-input]');
const button = (text: string) => [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(text));
const type = (value: string) => act(() => {
  const input = field();
  if (!input) throw new Error('no field');
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
});

it('sends the trimmed name and closes', async () => {
  const sent: [string, string][] = [];
  let closed = false;
  act(() => root.render(<RenameMachine m={machine} onRename={async (id, name) => { sent.push([id, name]); return undefined; }} onClose={() => { closed = true; }} />));
  type('  Studio ');
  await act(async () => { button('Save')?.click(); });
  expect(sent).toEqual([['blackview', 'Studio']]);
  expect(closed).toBe(true);
});

it('offers the host name back, refuses a long name before sending, and says a refusal', async () => {
  const sent: string[] = [];
  act(() => root.render(<RenameMachine m={machine} onRename={async (_id, name) => { sent.push(name); return name === 'bad' ? 'protocol.invalid_message' : undefined; }} onClose={() => {}} />));
  expect(button('Use the host name')?.textContent).toContain('workstation');
  type('x'.repeat(65));
  expect(document.body.textContent).toContain('at most 64 characters');
  expect(button('Save')?.disabled).toBe(true);
  type('bad');
  await act(async () => { button('Save')?.click(); });
  expect(document.body.textContent).toContain('characters a name cannot have');
  await act(async () => { button('Use the host name')?.click(); });
  expect(sent).toEqual(['bad', '']);
});

it('keeps a named machine\'s name alone on its title, and says its host name and id on the facts line', () => {
  const m = { ...machine, id: 'lap-1', hostname: 'Laptop', online: true, lastSeenMs: 0 };
  act(() => root.render(<><MachineName m={m} /><span data-facts><MachineFacts m={m} now={4000} /></span></>));
  expect(document.querySelector('strong')?.textContent).toBe('Build server');
  expect(document.querySelector('code')).toBeNull();
  expect(document.querySelector('[data-facts]')?.textContent).toMatch(/^Linux · Laptop · lap-1 · heard/);
  // The id once, when it is the host name.
  act(() => root.render(<span data-facts><MachineFacts m={{ ...m, id: 'laptop' }} now={4000} /></span>));
  expect(document.querySelector('[data-facts]')?.textContent).toMatch(/^Linux · Laptop · heard/);
});

it('ignores rapid double-submit before re-render (F516922)', () => {
  const onRename = vi.fn(() => new Promise<string | undefined>(() => {}));
  act(() => root.render(<RenameMachine m={machine} onRename={onRename} onClose={() => {}} />));
  type('New Name');
  const form = field()?.closest('form') as HTMLFormElement;
  act(() => {
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  });
  expect(onRename).toHaveBeenCalledTimes(1);
});
