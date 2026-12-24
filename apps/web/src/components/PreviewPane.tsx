import { fadeSetup } from './kit/scrollFade';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { getLanguage, t } from '../i18n';
import type { PreviewActions, PreviewState } from '../layout/panels';
import type { AgentTileModel } from '../model';
import { openHubInBrowser } from '../net/desktopBrowser';
import { closeMirror, openMirror } from '../net/desktopMirror';
import { inDesktopApp } from '../net/desktopNotify';
import { SUGGESTIONS_PER_MACHINE, entryUrl, mirrorUrl, newestPerMachine, originUrl, previewErrorKey, previewWords, type Forward, type PreviewError } from '../net/preview';
import { PublicNames, viaWayIn } from '../net/wayIn';
import type { MachineModel } from '../net/view';
import { visible } from '../net/view';
import { PreviewInspection, type InspectionState, type InspectionTarget } from '../net/previewInspection';
import { Icon } from './Icon';
import { PreviewReview } from './PreviewReview';
import { createPreviewReviewSession } from './previewReviewSession';
import { Button, SegmentedControl } from './kit';
import type { Refusal } from '../net/errorText';

type Size = 'full' | 'tablet' | 'phone';
const WIDTH: Record<Size, string | undefined> = { full: undefined, tablet: '820px', phone: '390px' };
const HOURS = [1, 8, 24] as const;
const DEFAULT_HOURS = 8;
const keyOf = (f: Pick<Forward, 'node' | 'id'>) => `${f.node}/${f.id}`;
const clock = (ms: number) => new Date(ms).toLocaleTimeString(getLanguage(), { hour: '2-digit', minute: '2-digit' });

// ADR-0088 step 4: the Preview pane. The forwards this browser opened are shown in a frame on their own origin (a port of the hub's),
// entered with a ticket the hub gives only to their opener; a port is opened on a machine with this device's signature; the machines'
// "my app is on port N" suggestions open or focus a preview only when chosen. The frame is sandboxed without
// `allow-popups-to-escape-sandbox`, and its address is the path this pane set (a page on another origin cannot be read).
export function PreviewPane({ state, actions, machines, fleet, preferredNode }: {
  state?: PreviewState; actions?: PreviewActions; machines: readonly MachineModel[]; fleet: readonly AgentTileModel[];
  preferredNode?: string;
}) {
  const id = useId();
  const mine = useMemo(() => (state?.forwards ?? []).filter((f) => f.creator === state?.device), [state]);
  const others = useMemo(() => (state?.forwards ?? []).filter((f) => f.creator !== state?.device), [state]);
  const [chosen, setChosen] = useState<string | undefined>();
  const current = mine.find((f) => keyOf(f) === chosen);
  const [src, setSrc] = useState<{ key: string; url: string; port: number; n: number; mirror?: number } | undefined>();
  const [closing, setClosing] = useState<string | undefined>();
  useEffect(() => { if (closing && !mine.some((f) => keyOf(f) === closing)) setClosing(undefined); }, [closing, mine]);
  const [path, setPath] = useState('/');
  const [size, setSize] = useState<Size>('full');
  // t-13602: what went wrong, in one value so a key and the refusal behind it cannot part (agent-305): a refusal without words of its own
  // says what happened, and a refused close says that it may still be open.
  const [error, setShownError] = useState<PreviewError>();
  const setError = useCallback((key?: string, refusal?: Refusal, closing?: boolean) => setShownError(key ? { key, refusal, closing } : undefined), []);
  // t-11697: the machine an error came from, so "does not trust this device" can say where to trust it.
  const [errorMachine, setErrorMachine] = useState('');
  // The forward whose entry was refused: its stage no longer says it is opening (the refusal says why above it).
  const [refused, setRefused] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const genRef = useRef(0);
  const openBusy = useRef(false);
  const closingBusy = useRef(false);
  const newTabBusy = useRef(false);
  const hasStateAndActions = !!(state && actions);
  // Set on every mount (StrictMode mounts, cleans up and mounts again in development), cleared when it goes or loses state/actions.
  useEffect(() => {
    mounted.current = true;
    genRef.current += 1;
    openBusy.current = false;
    closingBusy.current = false;
    newTabBusy.current = false;
    setBusy(false);
    setError(undefined);
    return () => { mounted.current = false; genRef.current += 1; openBusy.current = false; closingBusy.current = false; newTabBusy.current = false; };
  }, [hasStateAndActions]);
  const online = machines.filter((m) => m.online);
  const [machineChoice, setMachineChoice] = useState<{ id: string; disconnected?: true }>();
  const contextualNode = online.find((m) => m.id === preferredNode)?.id ?? (online.length === 1 ? online[0]?.id : undefined);
  const chosenOffline = !!machineChoice && !online.some((m) => m.id === machineChoice.id);
  const selectedNode = machineChoice
    ? chosenOffline || machineChoice.disconnected ? '' : machineChoice.id
    : contextualNode ?? '';
  useEffect(() => {
    if (machineChoice && chosenOffline && !machineChoice.disconnected) {
      setMachineChoice({ id: machineChoice.id, disconnected: true });
    }
  }, [chosenOffline, machineChoice]);
  const [port, setPort] = useState('');
  const [hours, setHours] = useState<number>(DEFAULT_HOURS);
  const fresh = useRef<{ key: string; until: number } | undefined>(undefined);
  const [waiting, setWaiting] = useState<{ key: string; until: number }>();
  const [entryAttempt, setEntryAttempt] = useState(0);
  // ADR-0194: inside the desktop app a preview enters through a loopback mirror the app opens; an app that cannot (older, or the mirror
  // was refused) sends previews to the person's browser as before (ADR-0048 Amendment B).
  const desktop = useMemo(() => inDesktopApp(), []);
  const [mirrorFailed, setMirrorFailed] = useState(false);
  // The machines whose suggestions the person asked to see all of (the others show their newest few).
  const [expandedMachines, setExpandedMachines] = useState<ReadonlySet<string>>(() => new Set());

  // Entering the forward in view (again when it changes): a fresh ticket, single use.
  const currentRef = useRef(current);
  currentRef.current = current;
  const actionsRef = useRef(actions);
  actionsRef.current = actions;
  const currentKey = current ? keyOf(current) : undefined;
  const hostname = state?.hostname;
  // ADR-0067 Amendment A, A6: a preview lives on its own port of the hub, which a way in (a tailnet or tunnel name) does not carry.
  const wayIn = viaWayIn(hostname ?? '', useContext(PublicNames));
  const hasActions = !!actions;
  const frame = useRef<HTMLIFrameElement>(null);
  const getTarget = useRef<() => InspectionTarget | undefined>(() => undefined);
  const [inspection, setInspection] = useState<InspectionState>({ phase: 'idle' });
  // Whether the framed page carries the inspector (asked when it loads, with no click): Select element acts only on one that does; on any
  // other it stays, quiet, and leads to the note and "How to enable".
  const [selectable, setSelectable] = useState<boolean | undefined>(undefined);
  const [bridge] = useState(() => new PreviewInspection(() => getTarget.current(), setInspection, setSelectable));
  const inspectionOrigin = src ? new URL(src.url).origin : undefined;
  const device = state?.device;
  const fallbackSession = useMemo(createPreviewReviewSession, [device]);
  const reviewSession = actions?.reviewSession ?? fallbackSession;
  const { instruction, escapedInstruction } = useSyncExternalStore(reviewSession.subscribe, reviewSession.getSnapshot);
  const frameKey = src?.key === currentKey && src ? `${src.key}:${src.n}` : undefined;
  useLayoutEffect(() => {
    getTarget.current = () => {
      const el = frame.current;
      if (!el?.isConnected || !device || !hasActions || !current || !frameKey || !inspectionOrigin
        || closing === currentKey || current.endsMs > 0 && current.endsMs <= Date.now() || document.hidden
        || el.checkVisibility?.({ checkVisibilityCSS: true, checkOpacity: true }) === false) return;
      const { width, height } = el.getBoundingClientRect();
      if (width <= 0 || height <= 0) return;
      return { frame: el, origin: inspectionOrigin, node: current.node, forward: current.id, device, width, height };
    };
    bridge.check();
  });
  useLayoutEffect(() => () => bridge.stop(), [bridge]);
  useLayoutEffect(() => { bridge.invalidate(); }, [bridge, reviewSession]);
  useLayoutEffect(() => {
    const el = frame.current;
    if (!el) return;
    const check = () => bridge.check();
    const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(check);
    observer?.observe(el);
    document.addEventListener('visibilitychange', check);
    return () => {
      observer?.disconnect();
      document.removeEventListener('visibilitychange', check);
    };
  }, [bridge, frameKey]);
  const ends = current?.endsMs;
  useEffect(() => {
    if (!ends) return;
    const timer = setTimeout(() => bridge.check(), Math.max(0, ends - Date.now()));
    return () => clearTimeout(timer);
  }, [bridge, ends]);
  const selecting = inspection.phase === 'connecting' || inspection.phase === 'picking';
  const review = inspection.phase === 'review' ? inspection : undefined;
  const inspectionMessage = inspection.phase === 'connecting' || inspection.phase === 'picking'
    ? inspection.phase : inspection.phase === 'ended' && inspection.reason !== 'cancelled' ? inspection.reason : undefined;
  const selectElement = () => selecting ? bridge.cancel() : bridge.start();
  const cancelReview = (reason?: 'escape') => {
    reviewSession.update(reason === 'escape' && instruction.trim()
      ? { instruction: '', escapedInstruction: instruction }
      : { instruction: '' });
    bridge.cancel();
    document.getElementById(`${id}-inspect`)?.focus();
  };
  // The node can answer Open before the hub has recorded PreviewChanged. Only that new
  // forward can wait for its announcement. A second refusal is final until the person retries.
  const announced = !!currentKey && state?.announced?.has(currentKey);
  useEffect(() => {
    if (!waiting) return;
    if (waiting.key !== currentKey || !hasStateAndActions || closing === currentKey) {
      setWaiting(undefined);
      return;
    }
    if (announced) {
      setWaiting(undefined);
      setEntryAttempt((a) => a + 1);
      return;
    }
    const timer = setTimeout(() => {
      setWaiting(undefined);
      setError('preview-error-unknown');
      setRefused(waiting.key);
    }, Math.max(0, waiting.until - Date.now()));
    return () => clearTimeout(timer);
  }, [waiting, currentKey, hasStateAndActions, closing, announced]);

  // Shown: now the machines are asked which forwards they hold (`usePreviews`).
  useEffect(() => { if (hasActions) actionsRef.current?.want?.(); }, [hasActions]);
  // Shown: the suggestions on it are seen (More ⋯ drops its dot).
  // The newest suggestion of each machine, by that machine's own time (one string, so the effect runs when one of them changes).
  const newest = [...(state?.suggestions ?? []).reduce((m, s) => m.set(s.node, Math.max(m.get(s.node) ?? 0, s.atMs)), new Map<string, number>())]
    .map(([node, ms]) => `${ms}:${node}`).sort().join('\n');
  useEffect(() => {
    if (!hasActions) return;
    for (const line of newest.split('\n')) {
      const at = line.indexOf(':');
      if (at > 0) actionsRef.current?.seen?.(line.slice(at + 1), Number(line.slice(0, at)));
    }
  }, [hasActions, newest]);
  useEffect(() => {
    const f = currentRef.current;
    const act = actionsRef.current;
    if (!f || !act || hostname === undefined || closing === currentKey) return;
    if (src?.key === currentKey) return;
    if (wayIn) { setError('preview-error-way-in'); setRefused(keyOf(f)); return; }
    if (desktop && mirrorFailed) return;
    let live = true;
    void (desktop ? act.enter(f, true) : act.enter(f)).then(async (r) => {
      if (!live) return;
      const opened = fresh.current;
      fresh.current = undefined;
      if (!r.ok && r.code === 'preview.unknown' && opened?.key === keyOf(f) && opened.until > Date.now()) {
        setWaiting(opened);
        return;
      }
      if (!r.ok) { setErrorMachine(f.node); setError(previewErrorKey(r.code, r.reason), { code: r.code }); setRefused(keyOf(f)); return; }
      let next = { key: keyOf(f), url: entryUrl(hostname, r.port, r.ticket), port: r.port, n: 0 } as NonNullable<typeof src>;
      if (desktop) {
        const m = await openMirror(r.port, r.ticket);
        if (!live) { if (m.ok) void closeMirror(m.port); return; }
        // An app that does not take the command (older) or refuses us sends this pane's previews to the browser until the pane is opened again;
        // a mirror that failed for a reason of its own (the four codes) says so, and Retry enters again.
        if (!m.ok) { if (['limit', 'port', 'ticket', 'entry'].includes(m.code)) { setError('preview-unavailable'); setRefused(keyOf(f)); } else setMirrorFailed(true); return; }
        next = { ...next, url: mirrorUrl(m.port, '/'), mirror: m.port };
      }
      setSrc(next); setPath('/'); setError(undefined); setRefused(undefined);
    }, () => { if (live) { setError('preview-unavailable'); setRefused(keyOf(f)); } });
    return () => { live = false; };
  }, [currentKey, src?.key, hasActions, hostname, closing, entryAttempt, wayIn, desktop, mirrorFailed]);
  // The mirror ends with the frame it served: another forward, the pane closing, or the page going away.
  const mirrorPort = src?.mirror;
  useEffect(() => {
    if (!mirrorPort) return;
    const end = () => { void closeMirror(mirrorPort); };
    window.addEventListener('pagehide', end);
    return () => { window.removeEventListener('pagehide', end); end(); };
  }, [mirrorPort]);

  const [browserFailed, setBrowserFailed] = useState(false);
  if (!state || !actions) return <div className="preview-pane preview-pane--empty"><p className="muted m-0">{t('preview-unavailable')}</p></div>;

  const machineName = (n: string) => visible(machines.find((m) => m.id === n)?.name ?? n);
  const agentName = (key: string) => visible(fleet.find((a) => a.id === key)?.name ?? '');
  const feedbackReview = (inline: boolean) => device && <PreviewReview key={device}
    review={review} hidden={selecting} inline={inline} session={reviewSession}
    machineName={current ? machineName(current.node) : ''}
    isCurrent={(target) => bridge.reviewIsCurrent(target)} cancel={cancelReview}
    agents={fleet} machines={machines} feedback={actions.feedback} />;

  const choose = (key?: string, opened = false) => {
    fresh.current = opened && key ? { key, until: Date.now() + 5000 } : undefined;
    setWaiting(undefined);
    bridge.invalidate();
    setChosen(key);
    setSrc(undefined);
    setRefused(undefined);
    setError(undefined);
  };
  const matchingForward = (node: string, port: number) => {
    const now = Date.now();
    return mine.find((f) =>
      f.node === node && f.port === port && keyOf(f) !== closing && (f.endsMs === 0 || f.endsMs > now));
  };
  const open = async (n: string, p: number, duration: number) => {
    if (openBusy.current) return;
    const existing = matchingForward(n, p);
    if (existing) {
      choose(keyOf(existing));
      setPort('');
      return;
    }
    openBusy.current = true;
    const gen = genRef.current;
    setBusy(true);
    setError(undefined);
    try {
      const r = await actions.open(n, p, duration * 3600);
      if (!mounted.current || genRef.current !== gen) return;
      if (!r.ok) { setErrorMachine(n); setError(previewErrorKey(r.code, r.reason), { code: r.code }); return; }
      choose(keyOf(r.forward), true);
      setPort('');
    } catch {
      if (mounted.current && genRef.current === gen) setError('preview-unavailable');
    } finally {
      if (genRef.current === gen) {
        openBusy.current = false;
        if (mounted.current) setBusy(false);
      }
    }
  };
  const portNumber = Number(port);
  const portOk = Number.isInteger(portNumber) && portNumber >= 1 && portNumber <= 65535;
  const go = () => {
    if (!src || !state) return;
    bridge.invalidate();
    setSrc({ ...src, url: src.mirror ? mirrorUrl(src.mirror, path || '/') : originUrl(state.hostname, src.port, path || '/'), n: src.n + 1 });
  };
  // The tab opens in the click itself (a browser blocks one opened after a wait), cut off from this window, and goes to the entry once
  // the ticket comes.
  const newTab = async () => {
    if (!current || newTabBusy.current) return;
    newTabBusy.current = true;
    const gen = genRef.current;
    const targetKey = keyOf(current);
    const tab = window.open('', '_blank');
    if (tab) tab.opener = null;
    try {
      const r = await actions.enter(current);
      if (!mounted.current || genRef.current !== gen || !currentRef.current || keyOf(currentRef.current) !== targetKey) { tab?.close(); return; }
      if (r.ok && tab) tab.location.href = entryUrl(state.hostname, r.port, r.ticket);
      else {
        tab?.close();
        if (!r.ok) { setErrorMachine(current.node); setError(previewErrorKey(r.code, r.reason), { code: r.code }); }
      }
    } catch {
      tab?.close();
      if (mounted.current && genRef.current === gen) setError('preview-unavailable');
    } finally {
      if (genRef.current === gen) newTabBusy.current = false;
    }
  };
  const close = async (f: Forward) => {
    if (closingBusy.current) return;
    if (keyOf(f) === currentKey) bridge.invalidate();
    closingBusy.current = true;
    const gen = genRef.current;
    setBusy(true);
    try {
      const code = await actions.close(f);
      if (!mounted.current || genRef.current !== gen) return;
      if (code) { setErrorMachine(f.node); setError(previewErrorKey(code), { code }, true); return; }
      const k = keyOf(f);
      setClosing(k);
      if (chosen === k) choose();
    } catch {
      if (mounted.current && genRef.current === gen) setError('preview-unavailable');
    } finally {
      if (genRef.current === gen) {
        closingBusy.current = false;
        if (mounted.current) setBusy(false);
      }
    }
  };

  const form = (
    <form className="preview-open" aria-label={t('preview-open-title')} onSubmit={(e) => { e.preventDefault(); if (portOk && selectedNode && !busy) void open(selectedNode, portNumber, hours); }}>
      <label htmlFor={`${id}-node`}>{t('preview-machine')}</label>
      <select id={`${id}-node`} value={selectedNode} onChange={(e) => setMachineChoice({ id: e.target.value })}>
        {!selectedNode && <option value="" disabled>{t(chosenOffline ? 'preview-error-offline' : 'preview-choose-machine')}</option>}
        {online.map((m) => <option key={m.id} value={m.id}>{visible(m.name)}</option>)}
      </select>
      <label htmlFor={`${id}-port`}>{t('preview-port')}</label>
      <input id={`${id}-port`} inputMode="numeric" value={port} onChange={(e) => setPort(e.target.value.replace(/\D/g, '').slice(0, 5))} placeholder="5173" autoComplete="off" />
      <details className="preview-duration">
        <summary>{t('preview-for')} · {t('preview-hours', { hours })}</summary>
        <select aria-label={t('preview-for')} value={hours} onChange={(e) => setHours(Number(e.target.value))}>
          {HOURS.map((h) => <option key={h} value={h}>{t('preview-hours', { hours: h })}</option>)}
        </select>
      </details>
      <Button type="submit" variant="primary" disabled={!portOk || !selectedNode || busy}>{t('preview-open')}</Button>
    </form>
  );

  const { shown: shownSuggestions, hidden: hiddenSuggestions } = newestPerMachine(state.suggestions, SUGGESTIONS_PER_MACHINE, expandedMachines);
  const suggestions = state.suggestions.length > 0 && (
    <ul className="preview-suggestions" aria-label={t('preview-suggestions')}>
      {shownSuggestions.flatMap((s, at) => {
        const existing = matchingForward(s.node, s.port);
        const last = shownSuggestions[at + 1]?.node !== s.node;
        const hiddenOfNode = last ? hiddenSuggestions.get(s.node) : undefined;
        return [(
          <li key={`${s.node}:${s.port}`} className="preview-suggestion">
            <span className="preview-suggestion__text">
              {s.agentId && agentName(s.agentId)
                // No note: the machine noticed the agent's server by itself (ADR-0088 Amendment B), or the agent said nothing more.
                ? t(s.browser ? 'preview-suggested-browser' : s.note ? 'preview-suggested' : s.fromOpen ? 'preview-suggested-open' : 'preview-suggested-started', { agent: agentName(s.agentId), port: String(s.port), machine: machineName(s.node) })
                : t('preview-suggested-machine', { port: String(s.port), machine: machineName(s.node) })}
              {s.note && <span className="muted"> · {s.note}</span>}
            </span>
            <Button size="sm" variant="primary" disabled={busy}
              onClick={() => existing ? choose(keyOf(existing)) : void open(s.node, s.port, DEFAULT_HOURS)}>
              {t(existing ? 'preview-view' : 'preview-open')}
            </Button>
            {actions.dismiss && <Button size="sm" variant="ghost" onClick={() => actions.dismiss?.(s)}
              aria-label={t('preview-suggestion-dismiss-port', { port: String(s.port), machine: machineName(s.node) })}>
              {t('preview-suggestion-dismiss')}
            </Button>}
          </li>
        ), ...(hiddenOfNode ? [(
          <li key={`more:${s.node}`} className="preview-suggestion preview-suggestion--more">
            <Button size="sm" variant="ghost" onClick={() => setExpandedMachines((m) => new Set(m).add(s.node))}>
              {t('preview-suggestions-more', { count: hiddenOfNode, machine: machineName(s.node) })}
            </Button>
          </li>
        )] : [])];
      })}
    </ul>
  );

  const elsewhere = others.length > 0 && (
    <ul className="preview-others" aria-label={t('preview-others')}>
      {others.map((f) => (
        <li key={keyOf(f)} className="preview-other">
          <span>{t('preview-forward', { machine: machineName(f.node), port: String(f.port) })} · <span className="muted">{t('preview-other-device')}</span></span>
          <Button size="sm" variant="danger-ghost" disabled={busy} onClick={() => void close(f)}>{t('preview-close')}</Button>
        </li>
      ))}
    </ul>
  );

  const chooser = (<>
    {mine.length > 0 && <section>
      <h2 className="preview-section-title">{t('preview-open-list')}</h2>
      <ul className="preview-suggestions">
        {mine.map((f) => <li className="preview-suggestion" key={keyOf(f)}>
          <span className="preview-suggestion__text">{t('preview-forward', { machine: machineName(f.node), port: String(f.port) })}</span>
          <Button size="sm" disabled={busy} onClick={() => choose(keyOf(f))}>{t('preview-view')}</Button>
        </li>)}
      </ul>
    </section>}
    {suggestions && <section><h2 className="preview-section-title">{t('preview-suggestions')}</h2>{suggestions}</section>}
    {!mine.length && !suggestions && <p className="muted m-0">{t('preview-none')}</p>}
    {online.length > 0 ? <details className="preview-manual">
      <summary>{t('preview-open-title')}</summary>
      {form}
    </details> : <p className="muted m-0">{t(chosenOffline ? 'preview-error-offline' : 'machines-empty')}</p>}
    {elsewhere}
  </>);

  if (desktop && mirrorFailed) return (
    <div className="preview-pane">
      <div className="preview-pane--empty preview-chooser">
        <p className="m-0">{t('preview-desktop-browser')}</p>
        <div>
          <Button variant="primary" onClick={() => void openHubInBrowser().then((ok) => { if (mounted.current) setBrowserFailed(!ok); })}>
            {t('preview-desktop-open')}
          </Button>
        </div>
        {browserFailed && <p role="alert" className="preview-error m-0 text-danger">{t('preview-desktop-open-failed')}</p>}
        {elsewhere}
      </div>
    </div>
  );

  return (
    <div className="preview-pane">
      {current && <div className="preview-bar" role="toolbar" aria-label={t('preview-panel')}>
        <Button size="sm" disabled={busy} onClick={() => choose()}>{t('preview-switch')}</Button>
        <span className="preview-bar__name">{t('preview-forward', { machine: machineName(current.node), port: String(current.port) })}</span>
        <form className="preview-address" onSubmit={(e) => { e.preventDefault(); go(); }}>
          <input aria-label={t('preview-address')} value={path} onChange={(e) => setPath(e.target.value)} spellCheck={false} autoComplete="off" />
        </form>
        <button type="button" className="ide-iconbtn" onClick={go} aria-label={t('preview-reload')} title={t('preview-reload')} disabled={!src}><Icon name="restore" /></button>
        {!desktop && <button type="button" className="ide-iconbtn" onClick={() => void newTab()} aria-label={t('preview-new-tab')} title={t('preview-new-tab')}><Icon name="maximize" /></button>}
        <SegmentedControl label={t('preview-size')} value={size} onChange={(next) => { if (next !== size) bridge.invalidate(); setSize(next); }}
          items={[{ value: 'full', label: t('preview-size-full') }, { value: 'tablet', label: t('preview-size-tablet') }, { value: 'phone', label: t('preview-size-phone') }]} />
        {/* Always here, so the setup steps stay one click away. While the probe still asks (about 3 s) it does nothing and says so to a
            screen reader (aria-disabled); on a page that did not answer it is quiet but works: it leads to the one-line note and the steps. */}
        <Button id={`${id}-inspect`} size="sm" variant={selectable === true || selecting || review ? undefined : 'ghost'} disabled={!frameKey || busy} aria-pressed={selecting}
          aria-disabled={selectable === undefined && !selecting && !review ? true : undefined} title={selectable === false ? t('preview-inspect-unsupported') : undefined}
          onClick={selectable === undefined && !selecting && !review ? undefined : selectElement}
          onKeyDown={(event) => { if (event.key === 'Escape' && selecting) { event.stopPropagation(); bridge.cancel(); } }}>
          {t('preview-inspect-select')}
        </Button>
        {current.endsMs > 0 && <span className="preview-bar__until muted">{t('preview-until', { time: clock(current.endsMs) })}</span>}
        <Button size="sm" variant="danger-ghost" disabled={busy} onClick={() => void close(current)}>{t('preview-close')}</Button>
      </div>}
      {error && <p role="alert" className="preview-error m-0 text-danger">{previewWords(error, errorMachine ? machineName(errorMachine) : '')}</p>}
      {/* Between the bar and the frame, never over the page: the app stays usable under it (preview-selection-bridge.md). */}
      {escapedInstruction && <details className="preview-inspect-setup" data-preview-note="">
        <summary className="pointer-coarse:min-h-11 pointer-coarse:content-center">{t('preview-review-last-note')}</summary>
        <textarea readOnly rows={3} className="kit-textarea my-1 w-full" aria-label={t('preview-review-last-note')}
          value={escapedInstruction} onFocus={(event) => event.currentTarget.select()} />
        <Button size="sm" onClick={() => reviewSession.update({ escapedInstruction: undefined })}>{t('preview-review-forget')}</Button>
      </details>}
      {current && inspectionMessage === 'unsupported' && <div ref={fadeSetup} className="preview-inspect-setup">
        <div className="flex items-center gap-2">
          <p role="status" className="m-0 flex-1">{t('preview-inspect-unsupported')}</p>
          <button type="button" className="ide-iconbtn" onClick={() => bridge.cancel()} aria-label={t('preview-inspect-dismiss')} title={t('preview-inspect-dismiss')}><Icon name="close" /></button>
        </div>
        <details>
          <summary>{t('preview-inspect-setup')}</summary>
          <p>{t('preview-inspect-setup-dev')}</p>
          <p><code>packages/preview-inspector/inspector.mjs</code></p>
          <p>{t('preview-inspect-setup-origin')}</p>
          <p><code>{`installPreviewInspector({ parentOrigin: ${JSON.stringify(window.location.origin)} })`}</code></p>
        </details>
      </div>}
      <div className={current ? 'preview-stage' : 'preview-pane--empty preview-chooser'}>
        {current ? <>
          {src && src.key === keyOf(current) ? (
            <iframe ref={frame} key={frameKey} onLoad={() => { bridge.invalidate(); bridge.probe(); }} className="preview-frame" style={{ width: WIDTH[size] }} src={src.url}
              title={t('preview-forward', { machine: machineName(current.node), port: String(current.port) })}
              sandbox="allow-scripts allow-forms allow-same-origin allow-popups" referrerPolicy="no-referrer" />
          ) : refused === keyOf(current) ? (
            <Button size="sm" onClick={() => { setRefused(undefined); setError(undefined); setEntryAttempt((a) => a + 1); }}>{t('link-retry')}</Button>
          ) : <p className="muted m-0" role="status">{t('preview-entering')}</p>}
          {inspectionMessage && inspectionMessage !== 'unsupported' && (selecting || !instruction) && (
            <p className="preview-inspect-status" role="status">
              {t(`preview-inspect-${inspectionMessage}`)}
            </p>
          )}
        </> : chooser}
        {feedbackReview(!current)}
      </div>
    </div>
  );
}
