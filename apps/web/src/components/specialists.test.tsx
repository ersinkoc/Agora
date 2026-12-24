// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { clearReloadDrafts } from '../net/reloadDrafts';
import { WIRE_ROLE } from '../net/team';
import { setLanguage } from '../i18n';
import type { CommandBody } from '../net/live';
import { RoleBrief } from './RoleBrief';
import Specialists from './Specialists';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
afterEach(() => clearReloadDrafts());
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

const button = (from: ParentNode, words: string) => [...from.querySelectorAll('button')].find((b) => b.textContent === words)!;
const asked = () => document.querySelector<HTMLElement>('[data-ask]');

it('asks in the window before a role is removed or changed, and only yes sends it (t-13191)', async () => {
  setLanguage('en');
  // The macOS desktop app: the browser's own question answers no without being shown.
  const native = vi.fn(() => false);
  vi.stubGlobal('confirm', native);
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const send = vi.fn(async (_: { node: string; body: CommandBody }) => ({ specialistCatalogue: data }));
  await act(async () => root.render(<Specialists project="p" node="n" version="3" send={send} rows={[]} />));
  await act(async () => { button(host, 'Delete').click(); });
  expect(asked()?.textContent).toContain('clears its assignments');
  expect(document.activeElement?.textContent).toBe('Cancel');
  await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
  await act(async () => { await new Promise((r) => setTimeout(r)); });
  expect(asked()).toBeNull();
  expect(document.activeElement).toBe(button(host, 'Delete'));
  expect(send).toHaveBeenCalledTimes(1);
  await act(async () => { button(host, 'Delete').click(); });
  await act(async () => { button(asked()!, 'Delete').click(); });
  expect(asked()).toBeNull();
  expect(send.mock.calls[1]?.[0]).toMatchObject({ body: { specialistRequest: { remove: definition.role } } });
  await act(async () => { button(host, 'Edit').click(); });
  await act(async () => { host.querySelector('form')!.requestSubmit(); });
  const before = send.mock.calls.length;
  await act(async () => { button(asked()!, 'Save').click(); });
  expect(send.mock.calls[before]?.[0]).toMatchObject({ body: { specialistRequest: { edit: { name: 'Design' } } } });
  expect(native).not.toHaveBeenCalled();
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('drops the question when the team changes under it', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const send = vi.fn(async (_: { node: string; body: CommandBody }) => ({ specialistCatalogue: data }));
  const show = (version: string) => act(async () => root.render(<Specialists project="p" node="n" version={version} send={send} rows={[]} />));
  await show('3');
  await act(async () => { button(host, 'Delete').click(); });
  expect(asked()).not.toBeNull();
  await show('4');
  expect(asked()).toBeNull();
  act(() => root.unmount());
  host.remove();
});

it('asks in the window before a saved brief is shortened (t-13191)', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const change = vi.fn();
  const long = { ...data, definitions: [{ ...definition, instructions: 'x'.repeat(9000) }] };
  act(() => root.render(<RoleBrief role="developer" source={{ project: 'p', node: '', version: '3', send: vi.fn(async () => ({ specialistCatalogue: long })) }} value="" change={change} />));
  await act(async () => { host.querySelector('button')!.click(); });
  await act(async () => { host.querySelector('button')!.click(); });
  await act(async () => { button(asked()!, 'Cancel').click(); });
  expect(change).not.toHaveBeenCalled();
  await act(async () => { host.querySelector('button')!.click(); });
  await act(async () => { button(asked()!, 'Continue').click(); });
  expect(change).toHaveBeenCalledOnce();
  expect(change.mock.calls[0]![0].length).toBeLessThan(9000);
  act(() => root.unmount());
  host.remove();
});

it('keeps edited instructions across leaving and a newer revision, without sending the old role', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  const root = createRoot(host);
  let current = data;
  const send = vi.fn(async (_: { node: string; body: CommandBody }) => ({ specialistCatalogue: current }));
  const show = (node = 'draft-node') => act(async () => root.render(
    <Specialists project="p" node={node} version={String(current.teamVersion)} send={send} rows={[]} />,
  ));
  const text = () => host.querySelector('textarea');
  await show();
  act(() => button(host, 'Edit').click());
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(text(), 'My instructions');
    text()!.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await show('another-node');
  expect(text()).toBeNull();
  await show();
  expect(text()?.value).toBe('My instructions');
  current = { ...data, teamVersion: 4, definitions: [{ ...definition, role: { id: 2, revision: 3 }, instructions: 'Latest' }] };
  await show();
  expect(text()?.value).toBe('My instructions');
  expect(button(host, 'Save').disabled).toBe(true);
  act(() => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
  expect(asked()).toBeNull();
  expect(send.mock.calls.every(([r]) => r.body.specialistRequest?.read)).toBe(true);
  act(() => button(host, 'Undo').click());
  expect(text()?.value).toBe('Latest');
  expect(button(host, 'Save').disabled).toBe(false);
  act(() => button(host, 'Cancel').click());
  act(() => root.unmount());
});

it.each(['new version', 'left', 'returned'])('keeps only an unanswered specialist until the late reply (%s)', async where => {
  setLanguage('en');
  for (const success of [false, true]) {
    const host = document.createElement('div');
    const root = createRoot(host);
    let teamVersion = 3;
    let answer!: () => void;
    const send = vi.fn(async ({ body }: { body: CommandBody }) => {
      if (!body.specialistRequest?.read) await new Promise<void>((resolve, reject) => {
        answer = () => success ? resolve() : reject({ code: 'auth.forbidden' });
      });
      return { specialistCatalogue: { ...data, teamVersion } };
    });
    const show = () => act(async () => root.render(<Specialists project="p" node="late" version={String(teamVersion)} send={send} rows={[]} />));
    await show();
    act(() => button(host, 'New specialist').click());
    act(() => {
      for (const [el, value] of [[host.querySelector('input')!, 'Test'], [host.querySelector('textarea')!, 'Original words']] as const) {
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')!.set!.call(el, value);
        el.dispatchEvent(new Event('input', { bubbles: true }));
      }
    });
    act(() => { host.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })); });
    if (where !== 'new version') act(() => root.render(null));
    teamVersion++;
    if (where !== 'left') {
      await show();
      expect(host.textContent).toContain('Original words');
      expect(host.textContent).toContain('Saving…');
      expect(host.querySelector('form')).toBeNull();
    }
    await act(async () => answer());
    if (where === 'left') await show();
    expect(host.querySelector('textarea')?.value).toBe(success ? undefined : 'Original words');
    expect(host.textContent).not.toContain('may already be saved');
    expect(send.mock.calls.filter(([r]) => r.body.specialistRequest?.create)).toHaveLength(1);
    if (!success) act(() => button(host, 'Cancel').click());
    act(() => root.unmount());
  }
});
