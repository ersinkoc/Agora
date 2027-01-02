// @vitest-environment jsdom
// t-5444: a window left open while its hub was updated. A lazy part whose file is gone says "Agora was updated" in its own place,
// with Reload, and the window says it once in a toast; nothing reloads by itself. Any other error inside a part is not swallowed.
import { act, Component, Suspense, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { appUpdated, installPreloadErrorHandler } from '../net/preloadError';
import { clearReloadDrafts, keepDraft, keepLeftDraft } from '../net/reloadDrafts';
import { canRun, runCommand } from '../keys/registry';
import { lazyPart, PartBoundary, PartMissing, UpdatedNotice, UpdatedToast } from './UpdatedNotice';

// The hub's page names another build for the parts below (t-19463: latePart.test.tsx has the same build); the first test asks for real.
const hub = vi.hoisted(() => ({ asked: false }));
vi.mock('../net/partFiles', async (original) => {
  const real = await original<typeof import('../net/partFiles')>();
  return { ...real, verifyPartFiles: () => (hub.asked ? real.verifyPartFiles() : Promise.resolve('updated' as const)) };
});

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en'); appUpdated.reset();
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  // React reports every error a boundary catches; the ones here are expected.
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });

const toasts = () => document.querySelectorAll('[data-updated-notice]');
const settle = async () => { for (let i = 0; i < 5; i++) await act(async () => { await Promise.resolve(); }); };

it('keeps the confirmed update toast for a script preload event outside lazyPart without replacing an already loaded view', async () => {
  const marker = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div>';
  const boot = document.createElement('div'); boot.innerHTML = `${marker}<script type="module" src="/assets/index-old.js"></script>`;
  document.body.append(boot);
  hub.asked = true;
  const events = new EventTarget(); installPreloadErrorHandler(events as unknown as Window);
  vi.stubGlobal('fetch', vi.fn().mockImplementation(() => Promise.resolve(new Response(`${marker}<script type="module" src="/assets/index-new.js"></script>`, { headers: { 'content-type': 'text/html' } }))));
  try {
    act(() => root.render(<><p data-ready="">An already loaded view</p><UpdatedNotice /></>));
    const ready = host.querySelector('[data-ready]');
    await act(async () => {
      events.dispatchEvent(Object.assign(new Event('vite:preloadError', { cancelable: true }), { payload: new TypeError('a button import failed') }));
      for (let turn = 0; turn < 20; turn++) await Promise.resolve();
    });
    await vi.waitFor(() => expect(toasts()).toHaveLength(1));
    expect(toasts()[0]?.textContent).toContain('Reload to continue.');
    expect(toasts()[0]?.querySelector('[data-updated-reload]')).not.toBeNull();
    expect(host.querySelector('[data-ready]')).toBe(ready);
  } finally { hub.asked = false; boot.remove(); vi.unstubAllGlobals(); }
});

// What caught an error before PartBoundary existed: here a boundary of the test's own.
class Outer extends Component<{ children: ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};
  static getDerivedStateFromError(error: unknown) { return { error }; }
  render() { return this.state.error ? <p data-outer="">{String((this.state.error as Error).message)}</p> : this.props.children; }
}

const part = (Lazy: ReturnType<typeof lazyPart>) => (
  <>
    <textarea defaultValue="an unsent draft" />
    <PartBoundary><Suspense fallback={<div data-loading="" />}><Lazy /></Suspense></PartBoundary>
    <UpdatedNotice />
  </>
);

it('uses the desktop status line while present, with the full accessible name, and keeps Close across a resize', () => {
  const draw = (desktop: boolean) => act(() => root.render(<>
    {desktop && <div className="shell"><footer data-region="status-line" /></div>}
    <div className="window-notices"><UpdatedNotice /></div>
  </>));
  act(() => appUpdated.mark());
  draw(true);
  const bar = document.querySelector('footer [data-updated-notice]')!;
  expect(bar.getAttribute('aria-label')).toBe('Agora was updated. Reload to continue.');
  expect(bar.querySelector('[data-updated-reload]')?.textContent).toBe('Reload');
  expect(toasts()).toHaveLength(1);
  draw(false);
  expect(document.querySelector('.window-notices [data-updated-notice]')).not.toBeNull();
  draw(true);
  act(() => document.querySelector<HTMLButtonElement>('footer [aria-label="Close"]')!.click());
  draw(false);
  expect(toasts()).toHaveLength(0);
});

it('asks on Reload for a folder left in Add a project after the notice appeared, keeping it on Escape', async () => {
  const key = 'project-folder';
  act(() => root.render(<UpdatedToast onClose={() => {}} />));
  const reload = document.querySelector<HTMLButtonElement>('[data-updated-reload]')!;
  try {
    keepDraft(key, { title: 'Unfinished' });
    reload.focus();
    act(() => reload.click());
    const keep = document.querySelector<HTMLButtonElement>('[data-danger] button');
    expect(keep?.textContent).toBe('Keep editing');
    expect(document.querySelector('[data-danger]')?.textContent).toContain('If you reload now');
    await vi.waitFor(() => expect(document.activeElement).toBe(keep));
    act(() => { keep!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    await vi.waitFor(() => expect(document.activeElement).toBe(reload));
    act(() => reload.click());
    expect(document.querySelector('[data-danger]')).not.toBeNull();
  } finally { clearReloadDrafts(); }
});

it('asks nothing for a task draft: the reload keeps it', () => {
  const reload = vi.fn();
  const real = window.location;
  Object.defineProperty(window, 'location', { configurable: true, value: { ...real, reload } });
  try {
    keepDraft(JSON.stringify(['task-editor', 'board', 't-1']), { value: { title: 'Unfinished' } });
    act(() => root.render(<UpdatedToast onClose={() => {}} />));
    act(() => document.querySelector<HTMLButtonElement>('[data-updated-reload]')!.click());
    expect(document.querySelector('[data-danger]')).toBeNull();
    expect(reload).toHaveBeenCalledTimes(1);
    expect(sessionStorage.getItem('agora.reloadDrafts.v1')).toContain('Unfinished');
  } finally { Object.defineProperty(window, 'location', { configurable: true, value: real }); clearReloadDrafts(); }
});

it('shows one quiet update notice only while the link is live', () => {
  act(() => root.render(<UpdatedNotice live={false} />));
  act(() => appUpdated.mark());
  expect(toasts()).toHaveLength(0);
  act(() => root.render(<UpdatedNotice live />));
  expect(toasts()).toHaveLength(1);
  expect(toasts()[0]?.getAttribute('role')).toBe('status');
  act(() => root.render(<UpdatedNotice live={false} />));
  expect(toasts()).toHaveLength(0);
  act(() => root.render(<UpdatedNotice live />));
  expect(toasts()).toHaveLength(1);
});

describe('a lazy part whose file is gone', () => {
  it('says in its place that Agora was updated, with Reload, and the window says it once; the rest stays as it is', async () => {
    const Gone = lazyPart(() => Promise.reject(new TypeError('Failed to fetch dynamically imported module')));
    act(() => root.render(part(Gone)));
    await settle();
    const place = host.querySelector('[data-part-updated]') as HTMLElement;
    expect(place.textContent).toContain('Agora was updated. Reload to continue.');
    expect([...place.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Reload']);
    expect(toasts()).toHaveLength(1);
    expect(toasts()[0]!.getAttribute('role')).toBe('status');
    expect(appUpdated.get()).toBe(true);
    // The draft beside it is still there: nothing reloaded or unmounted the window.
    expect((host.querySelector('textarea') as HTMLTextAreaElement).value).toBe('an unsent draft');
  });

  it('counts a load that resolves to no module as gone: what Vite\'s preload gives when its error was taken (proof5444, js-gone)', async () => {
    const Empty = lazyPart(() => Promise.resolve(undefined as unknown as { default: () => null }));
    act(() => root.render(<Outer>{part(Empty)}</Outer>));
    await settle();
    expect(host.querySelector('[data-outer]')).toBeNull();
    expect(host.querySelector('[data-part-updated]')?.textContent).toContain('Agora was updated. Reload to continue.');
    expect(toasts()).toHaveLength(1);
    expect((host.querySelector('textarea') as HTMLTextAreaElement).value).toBe('an unsent draft');
  });

  it('draws as it is when its file loads', async () => {
    const Here = lazyPart(() => Promise.resolve({ default: () => <p data-here="">here</p> }));
    act(() => root.render(part(Here)));
    await settle();
    expect(host.querySelector('[data-here]')).not.toBeNull();
    expect(host.querySelector('[data-part-updated]')).toBeNull();
    expect(toasts()).toHaveLength(0);
  });

  it('a second missing part adds no second toast, and a closed toast stays closed', async () => {
    const A = lazyPart(() => Promise.reject(new Error('gone')));
    const B = lazyPart(() => Promise.reject(new Error('gone too')));
    act(() => root.render(<>{part(A)}<PartBoundary><Suspense fallback={null}><B /></Suspense></PartBoundary></>));
    await settle();
    expect(host.querySelectorAll('[data-part-updated]')).toHaveLength(2);
    expect(toasts()).toHaveLength(1);
    act(() => (toasts()[0]!.querySelector('button[aria-label="Close"]') as HTMLButtonElement).click());
    expect(toasts()).toHaveLength(0);
    appUpdated.mark();
    await settle();
    expect(toasts()).toHaveLength(0);
  });

  it('a preload error alone (the part\'s styles gone, its script still there) shows the toast and no part notice', async () => {
    act(() => root.render(<UpdatedNotice />));
    expect(toasts()).toHaveLength(0);
    act(() => appUpdated.mark());
    expect(toasts()).toHaveLength(1);
    expect(toasts()[0]!.textContent).toContain('Agora was updated. Reload to continue.');
  });
});

describe('PartBoundary', () => {
  it('lets any other error inside the part reach what caught it before, and does not mark the window as updated', async () => {
    const Broken = () => { throw new Error('a render bug'); };
    act(() => root.render(<Outer><PartBoundary><Broken /></PartBoundary><UpdatedNotice /></Outer>));
    await settle();
    expect(host.querySelector('[data-outer]')?.textContent).toBe('a render bug');
    expect(host.querySelector('[data-part-updated]')).toBeNull();
    expect(appUpdated.get()).toBe(false);
  });

  it('draws only PartMissing as "updated"', async () => {
    const Missing = () => { throw new PartMissing(new Error('404')); };
    act(() => root.render(<Outer><PartBoundary><Missing /></PartBoundary></Outer>));
    await settle();
    expect(host.querySelector('[data-part-updated]')).not.toBeNull();
    expect(host.querySelector('[data-outer]')).toBeNull();
  });
});

describe('"Go to the notice" (t-6414)', () => {
  it('moves the keyboard to Reload while the toast is shown, and is gone with it', () => {
    act(() => { appUpdated.mark(); });
    act(() => root.render(<UpdatedNotice />));
    expect(canRun('notice.focus')).toBe(true);
    act(() => { runCommand('notice.focus'); });
    expect(document.activeElement?.hasAttribute('data-updated-reload')).toBe(true);
    expect(document.activeElement?.textContent).toBe('Reload');
    act(() => (document.querySelector('[data-updated-notice] button[aria-label="Close"]') as HTMLButtonElement).click());
    expect(toasts()).toHaveLength(0);
    expect(canRun('notice.focus')).toBe(false);
  });
  it('is not offered by the gallery\'s inline toast', () => {
    act(() => root.render(<UpdatedToast inline onClose={() => {}} />));
    expect(canRun('notice.focus')).toBe(false);
  });
});

// t-10851: Safari on macOS leaves buttons out of the Tab order unless Full Keyboard Access is on, but tabs to an element with a tabindex.
describe('the notice in the Tab order of Safari (t-10851)', () => {
  it('gives Reload and Close a tabindex, so Tab reaches both without Full Keyboard Access', () => {
    act(() => root.render(<UpdatedToast onClose={() => {}} />));
    const buttons = [...document.querySelectorAll<HTMLButtonElement>('[data-updated-notice] button')];
    expect(buttons.map((b) => b.getAttribute('tabindex'))).toEqual(['0', '0']);
  });
});

describe("a chat left whose waiting images a reload would not keep (t-13424, agent-305)", () => {
  afterEach(() => { clearReloadDrafts(); sessionStorage.clear(); });
  const big = (budget: { left: number }) => (2_000_000 > budget.left ? { missingImages: true } : { images: [] });
  const line = () => document.querySelector('[data-updated-left-images]');

  it('is named in the notice before Reload is pressed, with the way to its chat, and the line goes once it is dealt with', () => {
    const onOpen = vi.fn();
    act(() => root.render(<UpdatedNotice live agents={[{ id: 'n/a1', name: 'claude · amber' }]} onOpen={onOpen} />));
    act(() => appUpdated.mark());
    expect(line()).toBeNull();
    act(() => keepLeftDraft('prompt:n/a1', { text: 'see', imageBytes: 2_000_000, images: big }));
    expect(line()?.textContent).toContain('The images waiting in the chat with claude · amber are not kept by a reload.');
    act(() => document.querySelector<HTMLButtonElement>('[data-updated-left-images-open]')!.click());
    expect(onOpen).toHaveBeenCalledWith('n/a1');
    act(() => keepLeftDraft('prompt:n/a1'));
    expect(line()).toBeNull();
  });

  it('leaves out an agent the window knows is closed, and counts one missing from the list without a name or a way to it', () => {
    act(() => root.render(<UpdatedNotice live agents={[{ id: 'n/gone', name: 'ended', closed: true }]} onOpen={vi.fn()} />));
    act(() => appUpdated.mark());
    act(() => keepLeftDraft('prompt:n/gone', { text: '', imageBytes: 2_000_000, images: big }));
    expect(line()).toBeNull();
    act(() => keepLeftDraft('prompt:n/away', { text: '', imageBytes: 2_000_000, images: big }));
    expect(line()?.textContent).toContain('The images waiting in another chat are not kept by a reload.');
    expect(document.querySelector('[data-updated-left-images-open]')).toBeNull();
  });

  it('counts them when there are several, in Turkish too', () => {
    setLanguage('tr');
    act(() => root.render(<UpdatedNotice live agents={[]} />));
    act(() => appUpdated.mark());
    act(() => { keepLeftDraft('prompt:n/a1', { text: '', imageBytes: 2_000_000, images: big }); keepLeftDraft('prompt:n/a2', { text: '', imageBytes: 2_000_000, images: big }); });
    expect(line()?.textContent).toContain('2 başka sohbette bekleyen görseller yeniden yüklemede korunmaz.');
    expect(document.querySelector('[data-updated-left-images-open]')).toBeNull();
    // One of them opened (its composer takes its draft): the line counts down to the other.
    act(() => keepLeftDraft('prompt:n/a2'));
    expect(line()?.textContent).toContain('Başka bir sohbette bekleyen görseller yeniden yüklemede korunmaz.');
  });
});

it('keeps one notice below the phone header across page changes and leaves terminal focus alone', () => {
  const draw = (page: string) => act(() => root.render(<>
    <div key={page}><header /><div data-phone-update-slot="" /><main><textarea /></main></div>
    <div className="window-notices"><UpdatedNotice /></div>
  </>));
  draw('terminal');
  const terminal = host.querySelector('textarea')!;
  terminal.focus();
  act(() => appUpdated.mark());
  const here = '[data-phone-update-slot] [data-updated-notice]';
  expect(host.querySelector(here)).not.toBeNull();
  expect(document.activeElement).toBe(terminal);
  draw('projects');
  expect(toasts()).toHaveLength(1);
  expect(host.querySelector(here + ' [data-updated-reload]')?.textContent).toBe('Reload');
  act(() => host.querySelector<HTMLButtonElement>(here + ' [aria-label="Close"]')!.click());
  draw('home');
  expect(toasts()).toHaveLength(0);
});
