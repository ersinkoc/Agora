import { Component, createContext, lazy, Suspense, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type ComponentProps, type ComponentType, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n';
import { WindowCutOff } from '../net/agentLife';
import { verifyPartFiles } from '../net/partFiles';
import { appUpdated, pageLeaving, pageRemains } from '../net/preloadError';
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
// t-19463: a file that did not come is no proof of that. The hub is asked first, and only another build is called an update; with the same
// build the part is fetched once more, and if it still does not come its place says so and offers another try.
// Nothing reloads by itself: an unsent draft must survive (agent-204's decision).

/** The error a lazy part's load ends in when its file is gone: only this one is drawn as "Agora was updated". */
export class PartMissing extends Error {
  constructor(readonly reason: unknown) {
    super('a lazy part of the window could not be loaded');
    this.name = 'PartMissing';
  }
}

/** What `PartBoundary` puts around the words that stand in a part's place, for a part that says itself that it did not come. */
interface Place {
  /** That part is all there is on the page: the words stand in its middle, clear of the window's own notice at the edge. */
  screen?: boolean;
  /** A small thing among others: one quiet line with these classes (its own size), so what is beside it does not move. */
  small?: string;
  around?: (note: ReactNode) => ReactNode;
}
const PartPlace = createContext<Place>({});

/** The words and the button that stand in a part's place. */
function PartNote({ mark, icon, title, action, children, more }: { mark: 'unavailable' | 'updated'; icon: 'info' | 'download'; title: string; action: ReactNode; children?: ReactNode; more: ReactNode }) {
  const { screen, small } = useContext(PartPlace);
  const marked = { [`data-part-${mark}`]: '', role: mark === 'unavailable' ? 'status' : undefined };
  if (small !== undefined) return <div {...marked} className={`flex flex-wrap items-center gap-2 text-sm text-muted ${small}`}>
    <span className="min-w-0 break-words">{title}</span>{children}{action}{more}
  </div>;
  return <div {...marked} className={screen ? 'part-updated part-updated--screen' : 'part-updated'}>
    <Callout icon={icon} title={title} actions={action}>{children}</Callout>{more}
  </div>;
}

/** `React.lazy` for a part whose file may not come, inside a boundary of its own (t-19513: a load that failed with none around it took the
 *  whole window away). This is the one place of the window that calls `lazy` (latePartRule.test.ts). Another build on the hub: `PartMissing`, for `PartBoundary` to draw. The same build, or a
 *  hub that does not answer: one more try, then the part's place says so and tries again on the button, when the network is back and when
 *  the page returns; one that stays away after the button was pressed offers a reload of the window. React keeps what a lazy load ended in,
 *  so the part that comes late is drawn by `Recover`, not by a second load. A load that resolves to no module counts as failed too: Vite's
 *  preload resolves to nothing when its error was taken (net/preloadError.ts).
 *  `atOnce`: the place says so at the first failure, while the second try goes on (Jobs, a list a person is waiting for). */
// `any` is lazy's own bound: a component of any props.
export function lazyPart<T extends ComponentType<any>>(load: () => Promise<{ default: T }>, atOnce = false) {
  let ready: T | undefined, pending: Promise<void> | undefined, reason: unknown;
  let version = 0, attempt = 0, failure = 0, changed = false, unreachable = false, provenRetryUsed = false, pressed = false, stuck = false;
  const listeners = new Set<() => void>();
  const notify = () => { version++; for (const listener of [...listeners]) listener(); };
  const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; };
  const read = () => version;
  // What came is drawn even while the page seems to be leaving: a mailto: link, a download or a stopped load begins to leave and stays.
  const fetchPart = async () => {
    const module = await load() as { default: T } | undefined;
    if (!module?.default) throw new Error('the part loaded as an empty module');
    return module;
  };
  const retry = () => {
    if (pending || ready || changed || pageLeaving()) return;
    attempt++;
    pending = fetchPart().then(module => { ready = module.default; }, error => { reason = error; failure++; })
      .finally(() => { pending = undefined; notify(); });
    notify();
  };
  const tryAgain = () => { provenRetryUsed = false; retry(); };
  function Recover(props: any) {
    useSyncExternalStore(subscribe, read);
    const cutOff = useContext(WindowCutOff), wasCutOff = useRef(cutOff), Ready = ready;
    const { around } = useContext(PartPlace), { reload, problem, question } = useReload();
    useEffect(() => {
      if (Ready || changed || pageLeaving()) return;
      const generation = attempt; let current = true;
      void verifyPartFiles().then(result => {
        if (!current || generation !== attempt || ready || pageLeaving()) return;
        if (result === 'updated') { changed = true; appUpdated.mark(); notify(); }
        else {
          if (unreachable !== (result === 'unreachable')) { unreachable = result === 'unreachable'; notify(); }
          // Online may precede the transport. A successful response permits one further try, never an idle loop.
          if (result === 'same' && !cutOff && navigator.onLine && !provenRetryUsed) { provenRetryUsed = true; retry(); }
          // Asked for by hand, twice more, and the hub answers: this engine keeps the failed load (WebKit does), so only a reload brings it.
          else if (result === 'same' && pressed && !stuck) { stuck = true; notify(); }
        }
      });
      return () => { current = false; };
    }, [failure, Ready]);
    useEffect(() => {
      if (Ready || changed) return;
      const online = tryAgain;
      const shown = (event: PageTransitionEvent) => { if (event.persisted) tryAgain(); };
      window.addEventListener('online', online); window.addEventListener('pageshow', shown);
      return () => { window.removeEventListener('online', online); window.removeEventListener('pageshow', shown); };
    }, [Ready]);
    useEffect(() => { if (wasCutOff.current && !cutOff) tryAgain(); wasCutOff.current = cutOff; }, [cutOff]);
    // Opened again later, it may try once more by itself.
    useEffect(() => () => { provenRetryUsed = false; }, []);
    if (changed) throw new PartMissing(reason);
    if (Ready) return <Ready {...props} />;
    const away = cutOff || !navigator.onLine || unreachable, last = stuck && !away;
    // `aria-disabled`, not `disabled`: a button that is pressed and waits keeps the keyboard.
    const note = <PartNote mark="unavailable" icon="info" title={t(away ? 'link-offline' : 'part-unavailable')} more={question}
      action={<Button variant="primary" size="sm" data-part-again="" aria-disabled={!!pending || undefined}
        onClick={() => { if (pending) return; if (last) { reload(); return; } pageRemains(); pressed = true; tryAgain(); }}>
        {t(last ? 'app-updated-reload' : 'link-retry')}</Button>}>{(problem || last) && <span>{problem || t('part-reload-brings')}</span>}</PartNote>;
    return around ? around(note) : note;
  }
  const Later = lazy(async () => {
    try { return await fetchPart(); } catch (error) { reason = error; failure++; }
    if (!atOnce && !pageLeaving()) {
      const result = await verifyPartFiles();
      if (result === 'updated') { appUpdated.mark(); throw new PartMissing(reason); }
      unreachable = result === 'unreachable';
      if (!unreachable) {
        provenRetryUsed = true;
        try { return await fetchPart(); } catch (error) { reason = error; failure++; }
      }
    }
    return { default: Recover as unknown as T };
  }) as ComponentType<any>;
  // A boundary further out still says how the words look (`screen`, `small`, `around`).
  return function LazyPart(props: ComponentProps<T>) {
    return <PartBoundary {...useContext(PartPlace)}><Later {...props} /></PartBoundary>;
  };
}

/** A late part that brings its `Suspense` too: for one that is drawn in the middle of other things, or over them (`dialogPart`). Nothing
 *  shows while it is on its way. */
export function latePart<T extends ComponentType<any>>(load: () => Promise<{ default: T }>, { small, around }: { small?: string; around?: (note: ReactNode, props: ComponentProps<T>) => ReactNode } = {}) {
  const Later = lazyPart(load) as ComponentType<any>;
  return function LatePart(props: ComponentProps<T>) {
    return <PartBoundary small={small} around={around && ((note) => around(note, props))}><Suspense fallback={null}><Later {...props} /></Suspense></PartBoundary>;
  };
}

/** `before`: run once the drafts are kept and the page is about to be loaded anew. */
export function useReload(before?: () => void) {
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
      before?.();
      window.location.reload();
    });
  });
  return { reload, question, problem: problem && t(problem === 'busy' ? 'app-updated-draft-busy'
    : problem === 'images' ? 'app-updated-draft-images' : 'app-updated-draft-unavailable') };
}

/** The words and the button, in the place of the part that is gone with its build. */
export function PartUpdated() {
  const { reload, problem, question } = useReload();
  return <PartNote mark="updated" icon="download" title={t('app-updated')} more={question}
    action={<Button variant="primary" size="sm" data-part-again="" onClick={reload}>{t('app-updated-reload')}</Button>}>{problem && <span role="status">{problem}</span>}</PartNote>;
}

/** Around a lazy part's `Suspense`: a `PartMissing` is drawn as `PartUpdated`; any other error goes on to whatever caught it before. */
export class PartBoundary extends Component<Place & { children?: ReactNode }, { error?: unknown }> {
  state: { error?: unknown } = {};
  static getDerivedStateFromError(error: unknown) { return { error }; }
  render() {
    const { error } = this.state;
    if (error === undefined) return <PartPlace.Provider value={this.props}>{this.props.children}</PartPlace.Provider>;
    if (error instanceof PartMissing) {
      const note = <PartUpdated />;
      return <PartPlace.Provider value={this.props}>{this.props.around ? this.props.around(note) : note}</PartPlace.Provider>;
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
