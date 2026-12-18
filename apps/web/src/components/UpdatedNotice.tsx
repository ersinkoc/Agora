import { Component, lazy, useRef, useState, useSyncExternalStore, type ComponentType, type ReactNode } from 'react';
import { t } from '../i18n';
import { appUpdated } from '../net/preloadError';
import { saveReloadDrafts } from '../net/reloadDrafts';
import { Icon } from './Icon';
import { useCommands } from '../keys/registry';
import { Button, Callout } from './kit';

// t-5444: a window left open while its hub was updated asks for parts of itself (a terminal, the Office) under file names the hub no
// longer has. Without a boundary the rejected import unmounted the whole window. Now the part that failed says, in its place, that
// Agora was updated, with Reload; the rest of the window stays as it is, and the toast below says it once for the whole window.
// Nothing reloads by itself: an unsent draft must survive (agent-204's decision).

/** The error a lazy part's load ends in when its file is gone: only this one is drawn as "Agora was updated". */
export class PartMissing extends Error {
  constructor(readonly reason: unknown) {
    super('a lazy part of the window could not be loaded');
    this.name = 'PartMissing';
  }
}

/** `React.lazy` whose failed load marks the window as updated and ends in `PartMissing`, for `PartBoundary` to draw. A load that
 *  resolves to no module counts as failed too: Vite's preload resolves to nothing when its error was taken (net/preloadError.ts takes
 *  it only while the page is leaving or for a stylesheet, but an empty module must never reach `lazy`, which would fail on it). */
// `any` is lazy's own bound: a component of any props.
export function lazyPart<T extends ComponentType<any>>(load: () => Promise<{ default: T }>) {
  const missing = (reason: unknown): never => {
    appUpdated.mark();
    throw new PartMissing(reason);
  };
  return lazy(() => load().then(
    (m: { default: T } | undefined) => (m?.default ? m : missing(new Error('the part loaded as an empty module'))),
    missing,
  ));
}

function useReload() {
  const [problem, setProblem] = useState<'busy' | 'unavailable'>();
  const reload = () => {
    const failure = saveReloadDrafts();
    if (failure) { setProblem(failure); return; }
    window.location.reload();
  };
  return { reload, problem: problem && t(problem === 'busy' ? 'app-updated-draft-busy' : 'app-updated-draft-unavailable') };
}

/** The words and the button, in the place of the part that could not be loaded. */
export function PartUpdated() {
  const { reload, problem } = useReload();
  return (
    <div className="part-updated" data-part-updated="">
      <Callout icon="download" title={t('app-updated')} actions={<Button variant="primary" size="sm" onClick={reload}>{t('app-updated-reload')}</Button>}>{problem && <span role="status">{problem}</span>}</Callout>
    </div>
  );
}

/** Around a lazy part's `Suspense`: a `PartMissing` is drawn as `PartUpdated`; any other error goes on to whatever caught it before. */
export class PartBoundary extends Component<{ children: ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};
  static getDerivedStateFromError(error: unknown) { return { error }; }
  render() {
    const { error } = this.state;
    if (error === undefined) return this.props.children;
    if (error instanceof PartMissing) return <PartUpdated />;
    // Not ours: thrown again from here, it reaches the boundary above (or the root) as it did before this one existed.
    throw error;
  }
}

/** The window's one toast, once a part was found missing: quiet (a status, not an alert), Reload, and a close that keeps it closed. */
export function UpdatedNotice({ live = true }: { live?: boolean }) {
  const updated = useSyncExternalStore(appUpdated.subscribe, appUpdated.get);
  const [closed, setClosed] = useState(false);
  if (!live || !updated || closed) return null;
  return <UpdatedToast onClose={() => setClosed(true)} />;
}

/** The toast itself; `inline` draws it in the page's flow (the gallery), not over the window. */
export function UpdatedToast({ onClose, inline }: { onClose: () => void; inline?: boolean }) {
  const { reload, problem } = useReload();
  // t-6414: it is drawn after the panes, so Tab cannot reach it past a terminal (which keeps Tab for its program). "Go to the notice"
  // (the command palette, which Ctrl+Shift+K opens from a terminal too) moves the keyboard to its Reload.
  // t-10851: Safari on macOS leaves buttons out of the Tab order unless Full Keyboard Access is on, but it tabs to an element with a
  // tabindex: both buttons carry one, so Tab (from Reload to Close) works there without the setting.
  const box = useRef<HTMLDivElement>(null);
  useCommands({ 'notice.focus': inline ? undefined : { run: () => box.current?.querySelector<HTMLButtonElement>('[data-updated-reload]')?.focus() } });
  return (
    <div ref={box} role="status" aria-live="polite" data-updated-notice="" className={`updated-notice${inline ? ' updated-notice--inline' : ''}`}>
      <Icon name="download" className="updated-notice__icon" />
      <span className="updated-notice__text">{problem ?? t('app-updated')}</span>
      <Button data-updated-reload="" tabIndex={0} variant="primary" size="sm" onClick={reload}>{t('app-updated-reload')}</Button>
      <button type="button" tabIndex={0} className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={onClose}><Icon name="close" /></button>
    </div>
  );
}
