// @vitest-environment jsdom
import { act, type Context, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root, online = false;
let CutOff: Context<boolean>, appUpdated: typeof import('../net/preloadError')['appUpdated'];
let Jobs: typeof import('./DeferredMachineJobs')['MachineJobs'];
const settle = async () => { for (let i = 0; i < 12; i++) await act(async () => { await Promise.resolve(); }); };
beforeEach(async () => {
  vi.resetModules(); ({ WindowCutOff: CutOff } = await import('../net/agentLife'));
  ({ appUpdated } = await import('../net/preloadError')); appUpdated.reset();
  (await import('../i18n')).setLanguage('en'); online = false;
  vi.spyOn(navigator, 'onLine', 'get').mockImplementation(() => online);
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('network down')));
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.doUnmock('./MachineJobs'); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
async function prepare(load: () => Promise<unknown>) {
  vi.doMock('./MachineJobs', async () => await load() as Record<string, unknown>);
  ({ MachineJobs: Jobs } = await import('./DeferredMachineJobs'));
}
function show(cutOff = true) {
  act(() => root.render(<CutOff.Provider value={cutOff}><textarea defaultValue="unfinished" />
    <Jobs m={{ id: 'n1', online: true, capabilities: ['job.v1'], jobs: [] }} empty now={0} agent={() => undefined} />
  </CutOff.Provider>));
}
it('first opening Jobs offline says Cannot reach and Retry now and never claims an update', async () => {
  const load = vi.fn().mockRejectedValue(new TypeError('Failed to fetch dynamically imported module'));
  await prepare(load); show(); await settle();
  expect(host.textContent).toContain('Cannot reach your Agora. Retrying…');
  expect(host.querySelector('button')?.textContent).toBe('Retry now');
  expect(host.querySelector('[data-part-updated]')).toBeNull();
  expect(appUpdated.get()).toBe(false); expect(load).toHaveBeenCalledTimes(1);
});
it('browser online retries only Jobs and retains the same unsent textarea', async () => {
  const load = vi.fn().mockRejectedValueOnce(new TypeError('network')).mockResolvedValue({ MachineJobs: () => <p data-ready="">Jobs</p> });
  await prepare(load); show(); await settle(); const draft = host.querySelector('textarea')!; draft.value = 'do not lose this';
  await act(async () => { online = true; window.dispatchEvent(new Event('online')); }); await settle();
  expect(host.querySelector('[data-ready]')).not.toBeNull();
  expect(host.querySelector('textarea')).toBe(draft); expect(draft.value).toBe('do not lose this');
  expect(load).toHaveBeenCalledTimes(2); expect(appUpdated.get()).toBe(false);
});
it('hub recovery retries even when the browser stayed online; manual retry is deduplicated', async () => {
  online = true; let arrive: (value: { MachineJobs: () => ReactElement }) => void = () => {};
  const pending = new Promise<{ MachineJobs: () => ReactElement }>(resolve => { arrive = resolve; });
  const load = vi.fn().mockRejectedValueOnce(new TypeError('hub down')).mockReturnValueOnce(pending);
  await prepare(load); show(); await settle(); show(false); await settle(); expect(load).toHaveBeenCalledTimes(2);
  act(() => { host.querySelector<HTMLButtonElement>('button')?.click(); host.querySelector<HTMLButtonElement>('button')?.click(); });
  expect(load).toHaveBeenCalledTimes(2);
  await act(async () => { arrive({ MachineJobs: () => <p data-ready="">Jobs</p> }); }); await settle();
  expect(host.querySelector('[data-ready]')).not.toBeNull(); expect(appUpdated.get()).toBe(false);
});

it('uses the existing Updated/Reload boundary only when the server names a different bootstrap', async () => {
  const { capturePartFiles } = await import('../net/partFiles');
  const boot = document.createElement('div');
  boot.innerHTML = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-old.js"></script>';
  document.body.append(boot); capturePartFiles(); boot.remove();
  vi.mocked(fetch).mockImplementation(() => Promise.resolve(new Response('<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-new.js"></script>', { headers: { 'content-type': 'text/html' } })));
  await prepare(vi.fn().mockRejectedValue(new TypeError('missing old Jobs chunk'))); show();
  await vi.waitFor(() => { expect(host.querySelector('[data-part-updated]')).not.toBeNull(); });
  expect(host.querySelector('button')?.textContent).toBe('Reload'); expect(appUpdated.get()).toBe(true);
  expect(host.querySelector('textarea')?.value).toBe('unfinished');
});

it('a late failed-attempt diagnosis cannot replace a successful retry', async () => {
  const { capturePartFiles } = await import('../net/partFiles');
  const boot = document.createElement('div');
  boot.innerHTML = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-old.js"></script>';
  document.body.append(boot); capturePartFiles(); boot.remove();
  let answer: (value: Response) => void = () => {};
  const pending = new Promise<Response>(resolve => { answer = resolve; }); vi.mocked(fetch).mockReturnValueOnce(pending);
  const load = vi.fn().mockRejectedValueOnce(new TypeError('offline')).mockResolvedValue({ MachineJobs: () => <p data-ready="">Jobs</p> });
  await prepare(load); show(); await settle();
  await act(async () => { online = true; window.dispatchEvent(new Event('online')); }); await settle();
  expect(host.querySelector('[data-ready]')).not.toBeNull();
  await act(async () => { answer(new Response('<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-new.js"></script>', { headers: { 'content-type': 'text/html' } })); });
  await settle(); expect(host.querySelector('[data-ready]')).not.toBeNull(); expect(appUpdated.get()).toBe(false);
});

it('a successful first Jobs load makes no bootstrap request', async () => {
  await prepare(vi.fn().mockResolvedValue({ MachineJobs: () => <p data-ready="">Jobs</p> })); show(); await settle();
  expect(host.querySelector('[data-ready]')).not.toBeNull(); expect(fetch).not.toHaveBeenCalled();
});

it('retries once after a successful same-build probe when online was signalled before the transport recovered', async () => {
  const { capturePartFiles } = await import('../net/partFiles');
  const html = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-old.js"></script>';
  const boot = document.createElement('div'); boot.innerHTML = html; document.body.append(boot); capturePartFiles(); boot.remove();
  vi.mocked(fetch).mockRejectedValueOnce(new TypeError('still offline'))
    .mockImplementation(() => Promise.resolve(new Response(html, { headers: { 'content-type': 'text/html' } })));
  const load = vi.fn().mockRejectedValueOnce(new TypeError('offline')).mockRejectedValueOnce(new TypeError('online before transport'))
    .mockResolvedValue({ MachineJobs: () => <p data-ready="">Jobs</p> });
  await prepare(load); show(false); await settle();
  await act(async () => { online = true; window.dispatchEvent(new Event('online')); }); await settle();
  expect(host.querySelector('[data-ready]')).not.toBeNull();
  expect(load).toHaveBeenCalledTimes(3); expect(appUpdated.get()).toBe(false);
});

it('does not loop when the hub answers with the same build but the Jobs file remains unavailable', async () => {
  online = true;
  const { capturePartFiles } = await import('../net/partFiles');
  const html = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-old.js"></script>';
  const boot = document.createElement('div'); boot.innerHTML = html; document.body.append(boot); capturePartFiles(); boot.remove();
  vi.mocked(fetch).mockImplementation(() => Promise.resolve(new Response(html, { headers: { 'content-type': 'text/html' } })));
  const load = vi.fn().mockRejectedValue(new TypeError('file remains missing')); await prepare(load); show(false);
  await vi.waitFor(() => expect(load).toHaveBeenCalledTimes(2)); await settle();
  expect(load).toHaveBeenCalledTimes(2); expect(fetch).toHaveBeenCalledTimes(2);
  expect(host.querySelector('[data-part-unavailable]')).not.toBeNull(); expect(appUpdated.get()).toBe(false);
});
