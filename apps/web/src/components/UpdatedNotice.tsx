import { Component, lazy, useLayoutEffect, useRef, useState, useSyncExternalStore, type ComponentType, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n';
import { appUpdated } from '../net/preloadError';
import { askAnew } from '../net/reloadPage';
import { useDiscardChanges } from './kit/useDiscardChanges';
import { hasUnsavedForm, leftImagesNotKept, onDraftMoved, saveReloadDrafts } from '../net/reloadDrafts';
import { Icon } from './Icon';
import { useCommands } from '../keys/registry';
import { Button, Callout } from './kit';
import { usePhoneNoticeDocked } from './phoneNoticeContext';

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
  const [problem, setProblem] = useState<ReturnType<typeof saveReloadDrafts>>();
  const asking = useRef(false);
  const { requestClose: reload, question } = useDiscardChanges(hasUnsavedForm, () => {
    if (asking.current) return;
    asking.current = true;
    // The drafts are kept last: what is typed while the files are asked for goes with them.
    askAnew(() => {
      asking.current = false;
      const failure = saveReloadDrafts();
      if (failure) { setProblem(failure); return; }
      window.location.reload();
    });
  });
  return { reload, question, problem: problem && t(problem === 'busy' ? 'app-updated-draft-busy'
    : problem === 'images' ? 'app-updated-draft-images' : 'app-updated-draft-unavailable') };
}

/** The words and the button, in the place of the part that could not be loaded. `screen`: that part is all there is on the page, so they
 *  stand in its middle, clear of the window's own notice at the edge. */
export function PartUpdated({ screen }: { screen?: boolean }) {
  const { reload, problem, question } = useReload();
  return (
    <div className={screen ? 'part-updated part-updated--screen' : 'part-updated'} data-part-updated="">
      <Callout icon="download" title={t('app-updated')} actions={<Button variant="primary" size="sm" onClick={reload}>{t('app-updated-reload')}</Button>}>{problem && <span role="status">{problem}</span>}</Callout>
      {question}
    </div>
  );
}

/** Around a lazy part's `Suspense`: a `PartMissing` is drawn as `PartUpdated`; any other error goes on to whatever caught it before. */
export class PartBoundary extends Component<{ children: ReactNode; screen?: boolean; around?: (note: ReactNode) => ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};
  static getDerivedStateFromError(error: unknown) { return { error }; }
  render() {
    const { error } = this.state;
    if (error === undefined) return this.props.children;
    if (error instanceof PartMissing) {
      const note = <PartUpdated screen={this.props.screen} />;
      return this.props.around ? this.props.around(note) : note;
    }
    // Not ours: thrown again from here, it reaches the boundary above (or the root) as it did before this one existed.
    throw error;
  }
}

/** t-13424, agent-305: the chats left whose waiting images a reload would not keep, said before Reload is pressed, not only after. */
export interface LeftImages {
  agents?: readonly { id: string; name: string; closed?: boolean }[];
  onOpen?: (agentId: string) => void;
  /** The gallery's fixed list of reload keys, in place of this tab's drafts. */
  notKept?: readonly string[];
}
const notKeptNow = () => leftImagesNotKept().join('\n');
function useLeftImages({ agents, notKept }: LeftImages) {
  const live = useSyncExternalStore(onDraftMoved, notKeptNow);
  const keys = notKept ? notKept.join('\n') : live;
  // agent-305: an agent the window knows is closed has no composer to deal with its images, so it is not named; one that is only missing
  // from the list now (its machine away, the list not here yet) still counts, without a name and without the way to it.
  const listed = (id: string) => agents?.find((a) => a.id === id);
  const ids = (keys ? keys.split('\n').map((key) => key.replace(/^prompt:/, '')) : []).filter((id) => !listed(id)?.closed);
  if (ids.length === 0) return undefined;
  const last = ids[ids.length - 1];
  return { count: ids.length, name: ids.length === 1 && ids[0] ? listed(ids[0])?.name : undefined, open: last && listed(last) ? last : undefined };
}

/** The window's one toast, once a part was found missing: quiet (a status, not an alert), Reload, and a close that keeps it closed. */
export function UpdatedNotice({ live = true, agents, onOpen }: { live?: boolean } & LeftImages) {
  const updated = useSyncExternalStore(appUpdated.subscribe, appUpdated.get);
  const [closed, setClosed] = useState(false);
  if (!live || !updated || closed) return null;
  return <UpdatedToast onClose={() => setClosed(true)} agents={agents} onOpen={onOpen} />;
}

/** The toast itself; `inline` draws it in the page's flow (the gallery), not over the window. */
export function UpdatedToast({ onClose, inline, agents, onOpen, notKept }: { onClose: () => void; inline?: boolean } & LeftImages) {
  const phoneDocked = usePhoneNoticeDocked();
  const { reload, problem, question } = useReload();
  const left = useLeftImages({ agents, notKept });
  // t-6414: it is drawn after the panes, so Tab cannot reach it past a terminal (which keeps Tab for its program). "Go to the notice"
  // (the command palette, which Ctrl+Shift+K opens from a terminal too) moves the keyboard to its Reload.
  // t-10851: Safari on macOS leaves buttons out of the Tab order unless Full Keyboard Access is on, but it tabs to an element with a
  // tabindex: both buttons carry one, so Tab (from Reload to Close) works there without the setting.
  const box = useRef<HTMLDivElement>(null);
  useCommands({ 'notice.focus': inline ? undefined : { run: () => box.current?.querySelector<HTMLButtonElement>('[data-updated-reload]')?.focus() } });
  // The notice can outlive the current page. Find its place after React attaches the
  // new header. A phone has room for the full notice, including a draft warning.
  const [target, setTarget] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const next = inline || phoneDocked ? null : document.querySelector<HTMLElement>('[data-phone-update-slot]')
      ?? (left || problem ? null : document.querySelector<HTMLElement>('.shell > [data-region="status-line"]'));
    if (next !== target) setTarget(next);
  });
  if (target?.hasAttribute('data-region')) return createPortal(
    <div ref={box} role="status" aria-live="polite" aria-label={t('app-updated')} data-updated-notice="" className="shell-update">
      <Icon name="download" className="size-4 shrink-0 text-accent" />
      <span className="sr-only">{t('app-updated')}</span>
      <span aria-hidden className="truncate" title={t('app-updated')}>{t('app-updated-short')}</span>
      <button type="button" data-updated-reload="" tabIndex={0} onClick={reload}>{t('app-updated-reload')}</button>
      <button type="button" tabIndex={0} aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={onClose}><Icon name="close" /></button>
      {question}
    </div>, target);
  const notice = (
    <div ref={box} role="status" aria-live="polite" data-updated-notice="" className={`updated-notice${inline || target ? ' updated-notice--inline' : ''}${left ? ' updated-notice--stacked' : ''}`}>
      <Icon name="download" className="updated-notice__icon" />
      {/* agent-305: with a chat's images named, the sentence, the warning and its link stand in one column (stacked), so a phone does
          not squeeze the warning beside the update sentence; without it the notice is as it was. */}
      {left ? (
        <div className="updated-notice__text flex flex-col items-start gap-1">
          <span>{problem ?? t('app-updated')}</span>
          <span data-updated-left-images="">{left.name ? t('app-updated-left-images-named', { name: left.name }) : t('app-updated-left-images', { count: left.count })}</span>
          {onOpen && left.open && <button type="button" tabIndex={0} className="text-start underline pointer-coarse:min-h-11" onClick={() => left.open && onOpen(left.open)} data-updated-left-images-open="">{t('app-updated-left-images-open')}</button>}
        </div>
      ) : <span className="updated-notice__text">{problem ?? t('app-updated')}</span>}
      <Button data-updated-reload="" tabIndex={0} variant="primary" size="sm" onClick={reload}>{t('app-updated-reload')}</Button>
      <button type="button" tabIndex={0} className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={onClose}><Icon name="close" /></button>
      {question}
    </div>
  );
  return target ? createPortal(notice, target) : notice;
}
