// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { WIRE_ROLE } from '../net/team';
import { setLanguage } from '../i18n';
import type { CommandBody } from '../net/live';
import { RoleBrief } from './RoleBrief';
import Specialists from './Specialists';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const definition = { name: 'Design', icon: 'palette', instructions: 'Check keyboard access', base: WIRE_ROLE.developer,
  role: { id: 2, revision: 2 } };
const data = { projectId: 'p', teamVersion: 3, definitions: [definition] };
const identity = { agent: 'a', node: 'n', firstRun: '01'.repeat(16) };

it('assigns only a running member of the base role at the displayed version', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const send = vi.fn(async (_: { node: string; body: CommandBody }) => ({ specialistCatalogue: data }));
  await act(async () => root.render(<Specialists project="p" node="n" version="3" send={send}
    rows={[{ state: 'live', member: { identity, role: 'developer', boundRun: '02'.repeat(16) } },
      { state: 'live', member: { identity: { ...identity, agent: 'b' }, role: 'reviewer', boundRun: '03'.repeat(16) } }]} />));
  const select = host.querySelector('select')!;
  expect(select.options.length).toBe(2);
  await act(async () => {
    select.value = '0';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(send.mock.calls[1]?.[0]).toMatchObject({ node: 'n', body: { specialistRequest: {
    expectedTeamVersion: { low: 3, high: 0 }, assign: { role: definition.role,
      runId: new Uint8Array(16).fill(2), agent: { nodeId: 'n', agentId: 'a', firstRunId: new Uint8Array(16).fill(1) } },
  } } });
  act(() => root.unmount());
});

it('loads a saved brief on demand and only inserts it when chosen', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const change = vi.fn();
  const send = vi.fn(async () => ({ specialistCatalogue: data }));
  act(() => root.render(<RoleBrief role="developer" source={{ project: 'p', node: '', version: '3', send }} value="" change={change} />));
  expect(send).not.toHaveBeenCalled();
  await act(async () => { host.querySelector('button')!.click(); });
  expect(change).not.toHaveBeenCalled();
  act(() => host.querySelector('button')!.click());
  expect(change).toHaveBeenCalledWith('Design\nCheck keyboard access');
  act(() => root.unmount());
});

it('hides the editor if the hub reports an older local writer', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const send = vi.fn(async () => { throw Object.assign(new Error(), { code: 'protocol.capability_missing' }); });
  await act(async () => root.render(<Specialists project="p" node="old" version="3" send={send} rows={[]} />));
  expect(send).toHaveBeenCalledOnce();
  expect(host.childElementCount).toBe(0);
  act(() => root.unmount());
});

it('ignores rapid double-submit when creating a specialist (F516933)', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  let writes = 0;
  const send = vi.fn(async ({ body }: { node: string; body: CommandBody }) => {
    if (body.specialistRequest?.read) return { specialistCatalogue: { ...data, definitions: [] } };
    writes++;
    return new Promise<never>(() => {});
  });
  await act(async () => root.render(<Specialists project="p" node="n" version="3" send={send} rows={[]} />));
  act(() => { (host.querySelector('section button') as HTMLButtonElement).click(); });
  const input = host.querySelector('input[required]') as HTMLInputElement;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'Helper');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const form = input.closest('form') as HTMLFormElement;
  act(() => {
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  });
  expect(writes).toBe(1);
  // A submitted draft must not become eligible for a second save on the next team change.
  await act(async () => root.render(<Specialists project="p" node="n" version="4" send={send} rows={[]} />));
  expect(host.querySelector('form')).toBeNull();
  act(() => root.unmount());
});

it('keeps a new unsent draft on a team refresh, saves against the refreshed version and clears on a writer change', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  let teamVersion = 3;
  const send = vi.fn(async (_: { node: string; body: CommandBody }) => ({ specialistCatalogue: { ...data, teamVersion } }));
  const render = (node = 'n') => act(async () => root.render(
    <Specialists project="p" node={node} version={String(teamVersion)} send={send} rows={[]} />,
  ));
  const open = () => act(() => { host.querySelector<HTMLButtonElement>('section button')!.click(); });
  await render();
  open();
  const input = host.querySelector('input')!;
  const text = host.querySelector('textarea')!;
  act(() => {
    for (const [el, value] of [[input, 'Design'], [text, 'Check keyboard access']] as const) {
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')!.set!.call(el, value);
      el.dispatchEvent(new Event('input', { bubbles: true }));
    }
  });
  teamVersion++;
  await render();
  expect(host.querySelector('input')?.value).toBe('Design');
  expect(host.querySelector('textarea')?.value).toBe('Check keyboard access');
  await act(async () => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
  const writes = send.mock.calls.map(([r]) => r.body.specialistRequest).filter(r => r?.create);
  expect(writes).toMatchObject([{ expectedTeamVersion: { low: 4 }, create: { name: 'Design', instructions: 'Check keyboard access' } }]);
  open();
  expect(host.querySelector('form')).not.toBeNull();
  await render('other');
  expect(host.querySelector('form')).toBeNull();
  act(() => root.unmount());
});

it.each(['en', 'tr'] as const)('names the twelve badge choices and keeps one pressed in %s', async lang => {
  setLanguage(lang);
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    await act(async () => root.render(<Specialists project="p" node="n" version="3" rows={[]}
      send={async () => ({ specialistCatalogue: data })} />));
    act(() => host.querySelector<HTMLButtonElement>('section button')!.click());
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('[role="group"] button')];
    const names = buttons.map(button => button.getAttribute('aria-label'));
    expect(buttons).toHaveLength(12);
    expect(new Set(names).size).toBe(12);
    expect(names[0]).toBe(lang === 'en' ? 'Code file' : 'Kod dosyası');
    for (const button of buttons) {
      expect(button.getAttribute('aria-label')).toMatch(/^\p{L}[\p{L} ]+$/u);
      act(() => button.click());
      expect(buttons.filter(b => b.getAttribute('aria-pressed') === 'true')).toEqual([button]);
    }
  } finally {
    act(() => root.unmount());
    setLanguage('en');
  }
});
