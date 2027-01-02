// The window shell (t-3703): the top bar (search, Tools, the theme and Lock), the icon bar of places, the place's second area and its
// main area. Everything comes in as props; the shell keeps no state of its own beyond what nav.ts remembers.
import { InitialConnection } from '../net/agentLife';
import { backgroundCount, workingCounts } from '../net/fleet';
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { getLanguage, t } from '../i18n';
import { ResetButton } from './places/usage';
import { Icon } from '../components/Icon';
import { badgeText } from '../components/rail';
import { ALL_BOARDS, type Crumb, type Place, type PlaceId, type PlaceProps } from './place';
import { SIDE_DEFAULT, SIDE_MIN, saveSideWidth, shownSideWidth, sideMax, useBarVariant, useSideWidth } from './nav';
import { SideFold, SideHead } from './sideHead';
import { SideShownContext } from './sideShown';
import { Resizer } from '../components/Resizer';
import { useSelectionSlide } from '../components/kit/useSelectionSlide';
import { inDesktopApp } from '../net/desktopNotify';
import { IS_MAC } from '../keys/strokes';
import { WindowFrame } from '../net/desktopFrame';
import { WindowButtons } from './WindowButtons';
import { useTopFit } from './topFit';
import { WorkStatus } from './WorkStatus';
import { useRootMark } from '../design/rootMark';
import { HealthRing, HealthSide, healthSummary, useMachineHealth } from './MachineHealth';
import { subscribeFleetSideRequests, takeFleetSideRequest } from '../layout/requests';
import { FleetRing, FleetSide, useFleetCounts } from './FleetRing';
import { SETTINGS_FIND_INPUT, useSettingsFindShortcut } from '../settings/FindSettings';
import { machinesOnlineWords } from '../net/counts';
import './shell.css';

// `start`, `search`, `end`: the header's mark (before where you are), its search field (centred in the window) and what follows it at
// the end (the old title bar's right side, t-3974, and Lock); `status`: the window's own notes for the status line (an error, the public
// link, plugins), after the shell's live facts.
// `side`: whether the second area shows; clicking the current place's icon again (or Ctrl B) folds it (`onSide`).
// ADR-0048 Amendment D: in the Mac desktop app the window's title bar is drawn over the page, so the top bar's empty parts move the
// window and a double-click on them zooms it, as a title bar's do (the app's drag script; its buttons, crumb and field stay clickable).
// The bar and each of its three boxes carry it, as the script only takes a press on the element that has it. Nowhere else: a browser
// has no such script, and the app on other systems keeps its own title bar.
const topDrag = (): { 'data-tauri-drag-region'?: '' } => (IS_MAC && inDesktopApp() ? { 'data-tauri-drag-region': '' } : {});
// ADR-0048 Amendment E: in the Windows desktop app the top bar is the window's title bar once the app gave the page the frame:
// its empty parts are the system's caption (CSS `app-region`, shell.css), and the window's own three buttons follow Lock.

// `aside`: the right sidebar (t-3974 part 1), beside the main area and never over it; the window draws it in the `shell-end` column.
// `sideRoom`: the widest the second area may be drawn and dragged so the panes keep their floor beside the right sidebar (t-4132,
// `sideCap`); without it, its own cap.
// Only the badge subscribes to a place’s clock. Its tick must not re-render the workspace.
function LiveBadge({ useCount, state, draw }: {
  useCount: NonNullable<Place['useCount']>; state: PlaceProps['state']; draw: (n: number) => ReactNode;
}) {
  return <>{draw(useCount(state) ?? 0)}</>;
}

export function Shell({ places, props, start, search, end, status, side = true, onSide, aside, sideRoom }: { places: readonly Place[]; props: PlaceProps; start: ReactNode; search?: ReactNode; end: ReactNode; status?: ReactNode; side?: boolean; onSide?: (open: boolean) => void; aside?: ReactNode; sideRoom?: number }) {
  const variant = useBarVariant();
  const ownFrame = useContext(WindowFrame);
  // The top bar's right side folds into More by fit (topFit.ts), whatever it holds: never two of its controls on each other.
  const [endRef, fold] = useTopFit(props.state.link !== 'live');
  // The rail's selection slide (ADR-0024 Amendment B): going to another place, its tint moves there from the place left.
  const barRef = useRef<HTMLElement | null>(null);
  useSelectionSlide(barRef, '.shell-place[aria-current]', props.nav.place, 'shell-place__ghost');
  const dragged = useSideWidth();
  const room = sideRoom ?? sideMax();
  const sideWidth = shownSideWidth(dragged, room);
  const counts = new Map(places.map((p) => [p.id, p.count?.(props.state) ?? 0]));
  const place = places.find((p) => p.id === props.nav.place) ?? places[0];
  // #1280: the ring's view of every machine's health in the second area, over the place's own list, while the main area stays as it is.
  // Folding the area, or going to any place, gives the area back to the place.
  const initial = useContext(InitialConnection);
  const live = !initial && props.state.link === 'live';
  const health = useMachineHealth(props.state.machines);
  // The ring's words through Fluent only when the health, the link or the language changed, not on every render of the shell (a new list
  // of machines with the same figures has the same key). While the link is down the figures are the last ones known: the ring is grey
  // and empty, and its words say so.
  const healthKey = useMemo(() => JSON.stringify(health), [health]);
  const language = getLanguage();
  const healthWords = useMemo(() => (live ? healthSummary(health) : t('machine-health-stale', { reason: healthSummary(health) })), [healthKey, language, live]); // eslint-disable-line react-hooks/exhaustive-deps
  // t-17929: the ring of agents above it opens the same way; one of the two views at a time.
  const agents = useFleetCounts(props.state.fleet);
  const [glance, setGlance] = useState<'health' | 'agents' | undefined>();
  const healthOn = glance === 'health' && side;
  const agentsOn = glance === 'agents' && side;
  const glanceOn = healthOn || agentsOn;
  useEffect(() => { if (!side) setGlance(undefined); }, [side]);
  // Another place takes the area back, but not the place an agent of this list opened in: whoever goes through the idle ones keeps the list.
  const openedIn = useRef<PlaceId | undefined>(undefined);
  useEffect(() => { if (openedIn.current !== place?.id) setGlance(undefined); openedIn.current = undefined; }, [place?.id]);
  // Asked for from outside the shell; after the line above, so a request made before the shell was drawn is not cleared by its first draw.
  useEffect(() => {
    const take = () => { if (takeFleetSideRequest()) { setGlance('agents'); if (!glanceNow.current.side) glanceNow.current.onSide?.(true); } };
    take();
    return subscribeFleetSideRequests(take);
  }, []);
  const focusFind = useRef(false);
  useSettingsFindShortcut(place?.id === 'settings' && (glanceOn || (!side && !!onSide)), () => {
    focusFind.current = true;
    setGlance(undefined);
    if (!side) onSide?.(true);
  });
  useEffect(() => {
    if (side && !glanceOn && focusFind.current) {
      focusFind.current = false;
      if (place?.id === 'settings') document.querySelector<HTMLInputElement>(SETTINGS_FIND_INPUT)?.focus();
    }
  }, [side, glanceOn, place?.id]);
  // One click handler each for the life of the shell, reading the latest state, so a ring (a memo) is not drawn again for a new handler.
  const glanceNow = useRef({ glance, side, onSide });
  // Kept after each draw, not during it (a render only reads it); a click comes after the draw, so it reads the state on screen.
  useLayoutEffect(() => { glanceNow.current = { glance, side, onSide }; });
  const toggle = useCallback((which: 'health' | 'agents') => {
    const now = glanceNow.current;
    if (now.side && now.glance === which) { setGlance(undefined); return; }
    setGlance(which);
    if (!now.side) now.onSide?.(true);
  }, []);
  const toggleHealth = useCallback(() => toggle('health'), [toggle]);
  const toggleAgents = useCallback(() => toggle('agents'), [toggle]);
  useRootMark('shell', !!place);
  if (!place) return null;
  const { Main } = place;
  // t-5470: a place whose second area would be empty has none (its icon then folds nothing).
  // The lists, counts and empty states all need the first view. Keep local settings and navigation usable.
  const waiting = initial && place.id !== 'settings';
  const second = place.empty?.(props.state) ? undefined : place.Second;
  const Second = side ? second : undefined;
  // The breadcrumb (t-3845): the place, what its second area chose, the item; every part but the last leads back to its level.
  const itemLabel = props.nav.item !== undefined ? place.itemLabel?.(props.state, props.nav.item) : undefined;
  const trail: readonly Crumb[] = place.trail ? place.trail(props) : itemLabel ? [{ label: itemLabel }] : [];
  // t-5390: while the link is down nothing here is known to be online. The status bar says so with the time the window last heard from
  // the hub, the same through every retry (`shownLink`); only a window that never had the hub says it is connecting.
  const online = live ? props.state.machines.filter((m) => m.online).length : 0;
  const since = props.host.offlineSince;
  const machinesWords = live
    ? machinesOnlineWords(props.state.machines)
    : props.state.machines.length === 0 && props.state.link === 'connecting' ? t('shell-link-connecting')
      : since === undefined ? t('shell-status-offline-unknown')
        : t('shell-status-offline', { time: new Intl.DateTimeFormat(getLanguage(), { timeStyle: 'short' }).format(since) });
  // The project that is open: the one Projects shows, the chosen agent's, or the Agents list's filter.
  const openId = place.id === 'board' ? (props.nav.item === ALL_BOARDS ? undefined : props.nav.item)
    : place.id === 'agents' ? props.state.fleet.find((a) => a.id === props.nav.item)?.projectId ?? (props.host.project?.id || undefined) : undefined;
  const openName = agentsOn && openId ? props.state.fleet.find((a) => a.projectId === openId)?.project : undefined;
  // The status bar's live facts (t-3977): the agents working, those that need you (Needs you's count) and Team chat's unread.
  const { working, away } = workingCounts(props.state.fleet), background = backgroundCount(props.state.fleet);
  const needs = counts.get('home') ?? 0;
  const unread = counts.get('chat') ?? 0;
  const drawButton = (p: Place, n: number) => {
    const name = t(p.labelKey);
    const shown = p.shortKey ? t(p.shortKey) : name;
    const here = p.id === place.id;
    return (
      <button key={p.id} type="button" className={`shell-place${p.foot ? ' shell-place--foot' : ''}`} aria-current={here ? 'page' : undefined}
        aria-label={n > 0 ? `${name}, ${n}` : name} title={name} aria-expanded={here && second ? side : undefined}
        onClick={() => { if (glanceOn) { setGlance(undefined); if (here) return; } if (here && second && onSide) onSide(!side); else { props.nav.go(p.id); if (!side && !p.empty?.(props.state)) onSide?.(true); } }}>
        <Icon name={p.icon} className="size-5" />
        <em aria-hidden>{shown}</em>
        {n > 0 && <span key={n} aria-hidden className={`shell-badge${p.tone === 'needs' ? ' shell-badge--needs' : ''}${p.tone === 'warn' ? ' shell-badge--warn' : ''}`}>{p.tone === 'warn' ? '!' : badgeText(n)}</span>}
      </button>
    );
  };
  const button = (p: Place) => p.useCount
    ? <LiveBadge key={p.id} useCount={p.useCount} state={props.state} draw={n => drawButton(p, n)} />
    : drawButton(p, counts.get(p.id) ?? 0);
  return (
    <div className="shell" data-shell-place={place.id} data-bar={variant} data-link={props.state.link}>
      <header className="shell-top" data-own-frame={ownFrame ? '' : undefined} data-fold={fold > 0 ? String(fold) : undefined} {...topDrag()}>
        <div className="shell-top__start" {...topDrag()}>
        {start}
        <nav className={`shell-crumb${trail.length > 0 ? '' : ' sr-only'}`} aria-label={t('shell-crumb')}>
          {trail.length > 0
            ? <button type="button" className="shell-crumb__place" onClick={() => { place.leave?.(props); props.nav.go(place.id); }}>{t(place.labelKey)}</button>
            : <span className="shell-crumb__place" aria-current="location">{t(place.labelKey)}</span>}
          {trail.map((c, i) => {
            const last = i === trail.length - 1;
            // A name no longer than its floor (shell.css) is never cut and holds no empty room (mac/agent-67).
            const short = [...c.label].length <= (last ? 6 : 8);
            return <span key={i} className={`shell-crumb__part${last ? ' shell-crumb__part--here' : ''}${short ? ' shell-crumb__part--short' : ''}`}>
              <Icon name="chevron" className="size-3.5 flex-none text-muted rtl:-scale-x-100" />
              {!last && c.go ? <button type="button" className="truncate" title={c.label} onClick={c.go}>{c.label}</button>
                : <span className="truncate" title={c.label} aria-current={last ? 'location' : undefined}>{c.label}</span>}
            </span>;
          })}
        </nav>
        </div>
        <div className="shell-top__search" {...topDrag()}>{search}</div>
        <div className="shell-top__end" ref={endRef} {...topDrag()}><div data-reset-slot="" {...topDrag()}><ResetButton state={props.state} /></div>{end}{ownFrame && <WindowButtons />}</div>
      </header>
      <nav ref={barRef} className="shell-bar" aria-label={t('shell-places')}>
        {places.filter((p) => !p.foot).map(button)}
        <span className="shell-bar__gap" />
        {/* t-17929: how many agents work and stand idle. The gap above gives it its room, so no place moves while the bar is tall enough. */}
        <FleetRing {...agents} background={background} live={live} shown={agentsOn} onClick={toggleAgents} />
        {/* #1280: every machine's health at a glance, above the foot, where Machines is one click away. */}
        {places.some((p) => p.id === 'machines') && props.state.machines.length > 0 &&
          <HealthRing level={live ? health.level : 'none'} percent={live ? health.percent : 0} summary={healthWords} shown={healthOn} onClick={toggleHealth} />}
        {places.filter((p) => p.foot).map(button)}
      </nav>
      {/* The second area at the width dragged on its inner edge (arrows, Home and End on the edge too; a double-click resets it). */}
      {(glanceOn || Second) && <div className="shell-side-wrap" style={{ ['--shell-side-w' as string]: `${sideWidth}px` }}>
        <SideFold.Provider value={onSide ? () => onSide(false) : undefined}>
          {healthOn && <aside key="machine-health" className="shell-side" aria-label={t('machine-health-title')}>
            <HealthSide health={health} machines={props.state.machines} now={props.state.now} live={live} onOpenMachine={(id) => props.nav.go('machines', id)} />
          </aside>}
          {agentsOn && <aside key="fleet-glance" className="shell-side" aria-label={t('console-agents')}>
            <FleetSide fleet={props.state.fleet} boards={props.state.boards} now={props.state.now} live={live} project={openId && openName ? { id: openId, name: openName } : undefined}
              onOpen={(id) => { openedIn.current = 'agents'; props.nav.go('agents', id); }} />
          </aside>}
          {/* Kept while a ring's view covers it, so what the person typed or folded there is as they left it. */}
          {Second && <aside key={place.id} className="shell-side" hidden={glanceOn} aria-label={t(place.labelKey)}>{waiting ? <SideHead labelKey={place.labelKey} /> : <Second {...props} />}</aside>}
        </SideFold.Provider>
        <div className="shell-side__edge"><Resizer side="start" value={sideWidth} min={SIDE_MIN} max={room} reset={SIDE_DEFAULT} onChange={saveSideWidth} /></div>
      </div>}
      <main data-place={place.id} className={`shell-main${glanceOn || Second ? '' : ' shell-main--wide'}`} aria-label={t(place.labelKey)}><SideShownContext.Provider value={!!Second && !glanceOn}>
        {waiting && place.id !== 'home' ? <div className="shell-scroll" role="status">
          <p className="muted">{t(initial === 'offline' ? 'link-offline' : 'loading-label')}</p>
          {initial === 'offline' && props.actions.retry && <button type="button" className="button" onClick={props.actions.retry}>{t('link-retry')}</button>}
        </div> : <Main key={place.id} {...props} />}
      </SideShownContext.Provider></main>
      {aside}
      <footer className="shell-status" data-region="status-line" aria-label={t('console-activity')}>
        <button type="button" onClick={() => props.nav.go('machines')}><span aria-hidden className={`shell-dot ${online > 0 ? 'shell-dot--on' : ''}`} />{machinesWords}</button>
        {working + background + away > 0 && <button type="button" onClick={() => props.nav.go('agents')}
          aria-description={working + background === 0 ? t('shell-status-away-name', { count: away }) : [working > 0 && t('shell-status-working-name', { count: working }), background > 0 && t('shell-status-background-name', { count: background }), away > 0 && t('shell-status-and-away', { count: away })].filter(Boolean).join(', ')}>
          <span aria-hidden className={`shell-dot ${working > 0 ? 'shell-dot--working' : ''}`} />
          {[working > 0 && t('shell-status-working', { count: working }), background > 0 && t('shell-status-background', { count: background }), away > 0 && t('count-away', { count: away })].filter(Boolean).join(' · ')}</button>}
        {needs > 0 && <button type="button" className="shell-status__needs" aria-description={t('shell-status-needs-name', { count: needs })} onClick={() => props.nav.go('home')}><span aria-hidden className="shell-dot shell-dot--asking" />{t('shell-status-needs', { count: needs })}</button>}
        {unread > 0 && <button type="button" aria-description={t('shell-status-unread-name', { count: unread })} onClick={() => props.nav.go('chat')}>{t('shell-status-unread', { count: unread })}</button>}
        <WorkStatus state={props.state} nav={props.nav} />
        <span className="shell-status__gap" aria-hidden />
        {places.map((p) => p.Status && <p.Status key={p.id} {...props} />)}
        {status}
      </footer>
    </div>
  );
}
