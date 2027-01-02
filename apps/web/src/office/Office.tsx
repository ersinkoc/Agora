import { assignMachineColours, knownMachineIds, useMachineColours, machineColourVar } from '../net/machineColour';
import { Fragment, useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import './officeWords';
import { MiddleEllipsis } from '../components/MiddleEllipsis';
import { MachineDirectory } from './MachineDirectory';
import { useAgentMenu, useAgentMenuAt } from '../components/agentMenu';
import { SidebarNeeds } from './sidebarNeeds';
import { useTouch } from '../terminal/KeyBar';
import { PHONE_QUERY } from '../phone/nav';
import { Menu, type MenuItem } from '../layout/Menu';
import { BoardView } from '../shell/DeferredBoard';
import { Icon } from '../components/Icon';
import { AgentAvatar } from '../components/kit/AgentAvatar';
import { askKind } from '../components/ApprovalRequest';
import { requestShown, useAnswerGuard } from '../components/useAnswerGuard';
import { Mark, StateBadge } from '../components/StateBadge';
import { t } from '../i18n';
import type { PanelSources, PanelState } from '../layout/panels';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { sameProject } from '../terminal/typingGrant';
import { boardKey as projectBoardKey, messageFor, type ApprovalModel } from '../net/view';
import { agoShort } from '../net/time';
import type { UiState } from '../model';
import { attentionList } from '../net/fleet';
import { isDismissedUnknown, useSkipMemory } from '../net/skipApproval';
import { agentDoing, stateDoing, checkpointNote, floorChangedFiles, sharingWorkspace, buildingCounts, buildingProjects, floorRows, needsYouTarget, labelModeFrom, campusTagged, NARROW_CAMPUS_ROOM, NARROW_CAMPUS_TAGS, mapLabelModeFrom, officeLabels, projectChips, officeActivity, officeMessageKey, officePlan, onBreak, stalled, stateCounts, taskColumns, type OfficeActivity, type OfficeAgent, type OfficeBuilding, type OfficeFloor, type OfficeSelection, type LabelMode, type MapLabelMode, type StateCounts, LABEL_LIMIT, NARROW_LABEL_LIMIT } from './model';
import type { OfficeScene, WalkTarget } from './scene';
import type { Renderer as SceneLoader } from './rendererPart';
import { boardKey, officeKey } from './sceneKeys';
import { isTimeOfDayMode, resolveTimeOfDay, TIME_OF_DAY_STORAGE_KEY, type TimeOfDayMode } from './timeOfDay';
import { planTour, type TourStop } from './tour';
import { trafficKeys, unseenCount } from './trafficModel';
import { CHANGE_FEED_LIMIT, CHANGE_WINDOW_MS, campusChanges, clipText, diffChanges, mergeChanges, notListed, officeSnapshot, seedChanges, withRequestHistory, type OfficeChange, type OfficeSnapshot } from './changes';
import { changeAgo } from './ChangeList';
import { askWaited, firstAskedAt, inAttentionOrder, needsWaited, withChanges, OfficeAsk, officeAskLayout, requestsByAgent, type OfficeResolve } from './OfficeAsk';
import { CAMPUS_LIMIT, DESK_LIMIT, FLOOR_LIMIT, officePlaces, shownBuildings, shownDesks, shownFloors } from './directory';
import { PlaceSearch } from './PlaceSearch';
import { Traffic } from './Traffic';
import { WalkHud } from './WalkHud';
import { CampusOverview } from './CampusOverview';
import { RepositoryOffice } from './RepositoryOffice';
import type { RepositoryDelivery } from './repository';
import { campusOverview, campusProjects } from './overview';
import { isProjectRemoved, useProjectList } from '../net/projectList';
import { boardCounts, boardWords } from './boardTag';
import { buildingUnread, officeUnread } from './unread';
import type { RecallCue } from './recall';
import './office.css';

export type OfficeState = Pick<PanelState, 'fleet' | 'machines' | 'approvals' | 'boards' | 'messages' | 'link' | 'locations' | 'notice'>;

/** t-3339: the locked files a floor lists before the rest are counted. */
const LEASE_ROWS = 6;

// How many agents in a place need you, work, or rest, as the state shapes of the rest of the window (visual-language.md); none of a zero.
/** The floor's board wall, named, with the count of each column the wall draws (it shows at most four cards a column). t-3326 (gap 20):
    in words while the stage has room ("3 in backlog · 2 in progress", a column at 0 left out), the coloured marks on a narrow one. */
function BoardTag({ point, tasks, onOpen }: { point: string; tasks: OfficeFloor["tasks"]; onOpen?: (trigger: HTMLElement) => void }) {
  const counts = boardCounts(tasks);
  const words = boardWords(counts).map(([status, count]) => t(`office-board-count-${status}`, { count }));
  const label = counts.map(([status, n]) => `${t(`office-task-${status}`)} ${n}`).join(', ');
  return <button type="button" className="office-tag office-board-tag" data-point={point} hidden data-sig={JSON.stringify(counts)}
    disabled={!onOpen} aria-label={`${t('office-board')}: ${label}`} onClick={(event) => onOpen?.(event.currentTarget)}>
    <Icon name="board" /><span className="office-tag-name">{t('office-board')}</span>
    <span className="office-board-words office-wide-only" aria-hidden="true">{words.join(' · ')}</span>
    <span className="office-board-counts office-narrow-only" aria-hidden="true">
      {counts.map(([status, n]) => <span key={status} data-status={status} title={t(`office-task-${status}`)}>{n}</span>)}
    </span>
  </button>;
}

// t-3326 (gap 18): "N unread" beside an agent's name, as on its tile: inside a tag or a row (a button), so not a stop of its own; its
// title says what it counts.
// A campus building's count of its agents with unread mail: a mark and the number, the words for screen readers and on hover.
function UnreadAgents({ count }: { count: number }) {
  if (count === 0) return null;
  const words = t('office-unread-agents', { count });
  return <span className="office-unread office-building-unread" title={words}><Icon name="chat" />
    <span aria-hidden="true">{count}</span><span className="sr-only">{words}</span></span>;
}

function UnreadMark({ count }: { count: number }) {
  if (count === 0) return null;
  return <span className="office-unread" title={t('agent-unread-explain', { count })}>{t('agent-unread', { count })}</span>;
}

// `chip`: the place's "N need you" chip says that count, so the tally leaves it out (one count per agent, t-2951).
// `words`: a campus with room for them (TALLY_WORDS_LIMIT buildings or fewer, t-3116) writes "2 working" after a mark, not a bare 2.
// t-4502: finished agents are counted apart from idle ones (one meaning of idle, as the Campus's), by the finished mark and the count
// only, with the words in the title, so the tag keeps its project chips whole.
const TALLY_WORDS_LIMIT = 4;
function Tally({ counts, chip, words }: { counts: StateCounts; chip?: boolean; words?: boolean }) {
  const parts = [['needs-you', chip ? 0 : counts.needsYou], ['working', counts.working], ['idle', counts.idle], ['finished', counts.finished]] as const;
  return <span className="office-tally" data-words={words ? '' : undefined}>
    {parts.filter(([, count]) => count > 0).map(([state, count]) => (
      <span key={state} className={`state state--${state}`} title={t(`office-tally-${state}`, { count })}>
        <Mark state={state} />{words && state !== 'needs-you' && state !== 'finished'
          ? <><span className="office-wide-only" aria-hidden="true">{t(`office-campus-${state}`, { count })}</span><span className="office-narrow-only" aria-hidden="true">{count}</span></>
          : <span aria-hidden="true">{count}</span>}
        <span className="sr-only">{t(`office-tally-${state}`, { count })}</span>
      </span>
    ))}
  </span>;
}

// "N need you" on a machine or a floor tag: its own button, so a click flies to the first such desk instead of opening the place.
function NeedsYouChip({ point, count, machine, short, onFocus }: { point: string; machine?: string; short?: boolean; count: number; onFocus: () => void }) {
  if (count === 0) return null;
  // t-3145: a narrow stage shows the mark and the count only (office.css); the words stay the button's name.
  const words = t('shell-status-needs-name', { count });
  return <button type="button" className="office-tag office-needs-chip" data-point={point} data-sig={`needs-you:${count}`} hidden={machine === undefined}
    title={machine ?? t('state-needs-you')} aria-label={machine ? (short ? `${machine} · ${words}` : `${words} · ${machine}`) : words} onClick={onFocus}>
    {short && machine && <MiddleEllipsis name={machine} />}
    <Mark state="needs-you" />
    <span className="office-wide-only" aria-hidden="true">{words}</span><span className="office-narrow-only" aria-hidden="true">{count}</span>
  </button>;
}

// What each picture means, and what each state looks like: the office's legend.
function Legend() {
  return <details className="office-legend">
    <summary><span className="office-legend-words">{t('office-legend')}</span></summary>
    <dl>
      <div><dt>{t('office-legend-building')}</dt><dd>{t('office-legend-building-means')}</dd></div>
      <div><dt>{t('office-legend-floor')}</dt><dd>{t('office-legend-floor-means')}</dd></div>
      <div><dt>{t('office-legend-desk')}</dt><dd>{t('office-legend-desk-means')}</dd></div>
      <div><dt>{t('office-legend-lights')}</dt><dd>{t('office-legend-lights-means')}</dd></div>
      <div><dt>{t('office-legend-garden')}</dt><dd>{t('office-legend-garden-means')}</dd></div>
      <div><dt>{t('office-legend-board')}</dt><dd>{t('office-legend-board-means')}</dd></div>
      <div><dt>{t('map-hub')}</dt><dd>{t('office-legend-hub-means')}</dd></div>
      <div><dt>GitHub</dt><dd>{t('office-legend-github-means')}</dd></div>
      <div className="office-legend-keys"><dt>{t('office-legend-keys')}</dt><dd>{t('office-legend-keys-means')}</dd></div>
    </dl>
    <ul className="office-legend-states">
      {(['needs-you', 'working', 'idle', 'finished'] as const).map((state) => <li key={state} className={`state state--${state}`}><Mark state={state} />{t(`state-${state}`)}</li>)}
      <li className="office-legend-offline"><span className="office-dot" data-online="false" aria-hidden="true" />{t('office-legend-offline')}</li>
    </ul>
  </details>;
}

// `onResolve`: the panels' own answer to a request (t-2950); without it (a viewer's window) a request's card is read-only. `whole`: the
// Office covers the window (its cards move when that changes).
// `onHandOff` (a phone, the maintainer's option (b), 2026-12-06): every Answer opens the agent's own screen, whose cards and bar answer
// with the phone's guard; the Office draws no request card and answers nothing. A close-up's Answer is then in a bar at the bottom of the
// screen (t-3326, gap 19), as the agent screen's own Allow and Deny are.
// `onMessages`: Team chat at the messages written to an agent, as its tile's unread chip opens it (t-3326, gap 18).
export default function Office({ Renderer, planOnly = false, onShowScene, state, onOpen, onResolve, onHandOff, onOpenChanges, onMessages, whole, loadHistory, onBoardNavigate }: { Renderer: typeof SceneLoader; planOnly?: boolean; onShowScene?: () => void; state: OfficeState; onOpen: (agentId: string) => void; onResolve?: OfficeResolve; onHandOff?: (agentId: string) => void; onMessages?: (agentId: string) => void; onOpenChanges?: (agentId: string) => void; whole?: boolean; loadHistory?: PanelSources['loadHistory']; onBoardNavigate?: () => void }) {
  const { fleet, machines, approvals, boards, messages, link, locations, notice } = state;
  // t-4478: the shell's right sidebar draws the requests while it is open; the campus column then points to it.
  const inSidebar = useContext(SidebarNeeds);
  const choices = useMachineColours();
  const colours = useMemo(() => assignMachineColours(knownMachineIds(machines, fleet), choices), [machines, fleet, choices]);
  const buildings = useMemo(() => officePlan(machines, fleet, boards, approvals, locations), [machines, fleet, boards, approvals, locations]);
  const activity = useMemo(() => officeActivity(buildings, messages, boards), [buildings, messages, boards]);
  const places = useMemo(() => officePlaces(buildings), [buildings]);
  const agents = useMemo(() => new Map(places.flatMap((place) => place.location.agent ? [[place.location.agent, place] as const] : [])), [places]);
  const routes = useMemo(() => new Map(activity.filter((item) => item.kind !== 'task').map((item) => [item.key, item])), [activity]);
  const projectList = useProjectList();
  const visibleBoards = useMemo(() => boards.filter((b) => !isProjectRemoved(projectList, b.projectId)), [boards, projectList]);
  const allCampusProjects = useMemo(() => campusProjects(buildings, boards), [buildings, boards]);
  const projects = useMemo(() => allCampusProjects.filter((p) => !isProjectRemoved(projectList, p.id)), [allCampusProjects, projectList]);
  const removedProjects = useMemo(() => allCampusProjects.filter((p) => isProjectRemoved(projectList, p.id)), [allCampusProjects, projectList]);
  const [pane, setPane] = useState<'campus' | 'places' | 'traffic' | 'github'>('campus');
  const [projectId, setProjectId] = useState('');
  const [repository, setRepository] = useState<{ projectId: string; node?: string }>();
  const [investigation, setInvestigation] = useState<{ projectId: string; point: string; machine: string }>();
  const project = projects.find((entry) => entry.id === projectId);
  const overview = useMemo(() => campusOverview(project?.buildings ?? buildings,
    project ? visibleBoards.filter((board) => sameProject(board.projectId, project.id)) : visibleBoards, messages, routes),
    [project, buildings, visibleBoards, messages, routes]);
  const [routeKey, setRouteKey] = useState<string>();
  const [openedBoard, setOpenedBoard] = useState<{ id: string; trigger: HTMLElement }>();
  const [recallCues, setRecallCues] = useState<readonly RecallCue[]>([]);
  const [picked, setPicked] = useState<OfficeSelection>();
  const [walkKey, setWalkKey] = useState<string>();
  const [walkTarget, setWalkTarget] = useState<WalkTarget>();
  const [plan, setPlan] = useState(false);
  const [paused, setPaused] = useState(false);
  // t-3145: the stage is narrow (under 28rem): the busiest labels are fewer (NARROW_LABEL_LIMIT). Set where the insets are measured.
  const [narrowStage, setNarrowStage] = useState(false);
  const [unavailable, setUnavailable] = useState(false);
  const directoryOnly = planOnly || unavailable;
  const [expanded, setExpanded] = useState(false);
  const [filtering, setFiltering] = useState(false);
  const [searchKey, resetSearch] = useState(0);
  const inspector = useRef<HTMLElement>(null);
  const phone = !!onHandOff;
  const phoneScene = phone && !directoryOnly;
  const collapsed = phoneScene && !expanded;
  const resetDirectory = useCallback(() => {
    resetSearch((key) => key + 1);
    setFiltering(false);
    setExpanded(true);
  }, []);
  const [fullscreen, setFullscreen] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  // t-3145: a touch screen gets the controls in its own words (tap, pinch), not a mouse's.
  const touch = useTouch() || (typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY)?.matches);
  const [labelMode, setLabelMode] = useState<LabelMode>(() => {
    try { return labelModeFrom(localStorage.getItem('agora.office.labels')); } catch { return 'busiest'; }
  });
  // t-5495: the campus's and a building's tags have their own Labels choice; a floor's stays its own.
  const [mapLabels, setMapLabels] = useState<MapLabelMode>(() => {
    try { return mapLabelModeFrom(localStorage.getItem('agora.office.mapLabels')); } catch { return 'compact'; }
  });
  const [timeMode, setTimeMode] = useState<TimeOfDayMode>(() => {
    try {
      const saved = localStorage.getItem(TIME_OF_DAY_STORAGE_KEY);
      return isTimeOfDayMode(saved) ? saved : 'auto';
    } catch { return 'auto'; }
  });
  const [timeTick, setTimeTick] = useState(0);
  const [tour, setTour] = useState<{ stops: TourStop[]; index: number; moreInPlaces: number }>();
  const timeInitialized = useRef(false);
  const focusTimer = useRef<number | undefined>(undefined);
  const shell = useRef<HTMLDivElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const labels = useRef<HTMLDivElement>(null);
  const [Scene, setScene] = useState<typeof OfficeScene>();
  const engine = useRef<OfficeScene | null>(null);
  const topBar = useRef<HTMLDivElement>(null);
  const hud = useRef<HTMLDivElement>(null);
  // t-10688: on a narrow stage the Time and Labels fields fold behind one button, so the controls leave the campus its room.
  const [fieldsOpen, setFieldsOpen] = useState(false);
  const fieldsId = useId();
  const previous = useRef(new Set<string>());
  const booted = useRef(false);

  const visit = useCallback((location?: OfficeSelection) => {
    window.clearTimeout(focusTimer.current);
    resetDirectory();
    setPicked(location);
    setWalkKey((key) => location?.floor && key === officeKey(location.machine, location.floor) ? key : undefined);
    setRouteKey(undefined);
    setPane('places');
    setRepository(undefined);
    setInvestigation(undefined);
  }, [resetDirectory]);
  // A search visit replaces the focused field or result, even when choosing the same place again.
  const placeHeading = useRef<HTMLHeadingElement>(null);
  const focusPlace = useRef(false);
  const visitFromSearch = (location: OfficeSelection, keyboard: boolean) => {
    focusPlace.current = keyboard;
    visit(location);
  };
  useLayoutEffect(() => {
    if (!focusPlace.current) return;
    focusPlace.current = false;
    placeHeading.current?.focus({ preventScroll: true });
  }, [searchKey]);

  /** Fly to a machine's (or a floor's) first agent that needs you: its floor first, then its desk a beat later. */
  const focusNeedsYou = useCallback((entry: OfficeBuilding, floorId?: string) => {
    const target = needsYouTarget(entry, floorId);
    if (!target) return;
    if (picked?.machine === target.machine && picked?.floor === target.floor) { visit(target); return; }
    visit({ machine: target.machine, floor: target.floor });
    focusTimer.current = window.setTimeout(() => visit(target), 700);
  }, [picked?.machine, picked?.floor, visit]);
  const showCampus = () => {
    resetDirectory();
    setPicked(undefined);
    setWalkKey(undefined);
    setRouteKey(undefined);
    setPane('campus');
    setRepository(undefined);
    setInvestigation(undefined);
  };
  const showRepository = useCallback(() => {
    resetDirectory();
    setPicked(undefined);
    setRouteKey(undefined);
    setWalkKey(undefined);
    setPane('github');
  }, [resetDirectory]);
  // The way into the GitHub pane: on top of that pane, at the end of Campus (audit round 3 Gap 11: Campus leads with what is live).
  const githubRow = <div className="office-section office-provider">
    <button type="button" className="office-row" aria-pressed={pane === 'github'} onClick={showRepository}>
      <Icon name="branch" /><span>GitHub<small>{t('github-pull-requests')} · {t('github-issues')}</small></span><Icon name="chevron" />
    </button>
  </div>;
  const reportRepository = useCallback((projectId: string, node?: string, deliveries?: RepositoryDelivery[]) => {
    setRepository((old) => old?.projectId === projectId && old.node === node ? old : { projectId, node });
    if (node && deliveries?.length) engine.current?.deliverRepository(node, deliveries.length);
  }, []);
  const showRoute = (next?: OfficeActivity) => {
    if (next) {
      setWalkKey(undefined);
      if (planOnly) onShowScene?.();
    }
    setRouteKey(next?.key);
  };
  const route = routeKey ? routes.get(routeKey) : undefined;
  const scopedCampus = (pane === 'campus' || pane === 'github') && !!project && !route;
  const sceneBuildings = scopedCampus ? project.buildings : buildings;
  const campusPlaces = useMemo(() => project ? officePlaces(project.buildings) : places, [project, places]);
  const repositoryBoard = pane === 'github' && project ? boards.find((entry) => !entry.writer && sameProject(entry.projectId, project.id)) : undefined;
  const investigationTarget = pane === 'github' && project && investigation && sameProject(investigation.projectId, project.id) ? investigation : undefined;
  const investigationPoint = investigationTarget?.point;
  const investigationMachine = sceneBuildings.find(({ id }) => id === investigationTarget?.machine);
  const board = boards.find((entry) => projectBoardKey(entry) === openedBoard?.id);
  const building = buildings.find((entry) => entry.id === picked?.machine);
  const floor = building?.floors.find((entry) => entry.id === picked?.floor);
  const agent = floor?.agents.find((entry) => entry.id === picked?.agent);
  const selection = building ? { machine: building.id, floor: floor?.id, agent: agent?.id } : undefined;
  const routeMachine = route?.fromMachine;
  const sceneSelection = route ? (routeMachine && routeMachine === route.toMachine ? { machine: routeMachine } : undefined) : selection;
  const endpoints = [...new Set([route?.from, route?.to])].flatMap((id) => {
    const place = id ? agents.get(id) : undefined;
    return place ? [place] : [];
  });
  const taskBoard = floor?.board ? boards.find((entry) => projectBoardKey(entry) === floor.board) : undefined;
  const tile = fleet.find((entry) => entry.id === agent?.id);
  const recalling = recallCues.flatMap((cue) => {
    const place = agents.get(cue.id);
    return place?.location.floor ? [{ ...cue, place, point: officeKey(place.location.machine, place.location.floor, cue.id) }] : [];
  });
  // "Just now": seed what the rows can date, then keep one short feed of the states that turn, the tasks that move and the requests
  // that arrive while this window is open (t-2535). Nothing new crosses the protocol.
  const names = useMemo(() => new Map(fleet.map((agent) => [agent.id, visible(agent.name)])), [fleet]);
  const changeLocations = useMemo(() => new Map([...agents].map(([id, place]) => [id, place.location] as const)), [agents]);
  const snapshot = useMemo(() => officeSnapshot(fleet, boards, approvals), [fleet, boards, approvals]);
  // Approvals in `changes` are kept as history after they are answered; only the requests pending now suppress a duplicate state row.
  const pendingAgents = useMemo(() => new Set(approvals.map((approval) => approval.agentId)), [approvals]);
  const previousSnapshot = useRef<OfficeSnapshot | undefined>(undefined);
  const [feed, setChanges] = useState<OfficeChange[]>(() => seedChanges(snapshot, Date.now()));
  const changes = useMemo(() => withRequestHistory(feed, approvals), [feed, approvals]);
  useEffect(() => {
    if (!previousSnapshot.current) { previousSnapshot.current = snapshot; return; }
    const fresh = diffChanges(previousSnapshot.current, snapshot, Date.now());
    previousSnapshot.current = snapshot;
    if (fresh.length) setChanges((feed) => mergeChanges(feed, fresh, CHANGE_FEED_LIMIT, pendingAgents));
  }, [snapshot, pendingAgents]);
  // The last change on each machine (its campus tag) and on each floor (`officeKey(machine, floor)`, the building rail's rows).
  const lastChanges = useMemo(() => {
    const byPlace = new Map<string, number>();
    const note = (key: string, atMs: number) => byPlace.set(key, Math.max(byPlace.get(key) ?? 0, atMs));
    for (const change of changes) {
      const location = change.agentId ? agents.get(change.agentId)?.location : undefined;
      if (!location?.machine) continue;
      note(location.machine, change.atMs);
      if (location.floor) note(officeKey(location.machine, location.floor), change.atMs);
    }
    return byPlace;
  }, [changes, agents]);
  const floorChanges = useMemo(() => new Map(building && !floor ? building.floors.flatMap((item) => {
    const at = lastChanges.get(officeKey(building.id, item.id));
    return at === undefined ? [] : [[item.id, at] as const];
  }) : []), [building, floor, lastChanges]);
  // Campus also lists the messages, dated by themselves, so a reload keeps them (t-2949).
  // Office round 5: what "Needs you" lists right above is not repeated in "Just now".
  const needsIds = overview.needsYou.map((entry) => entry.location.agent ?? '').join('\n');
  const campusFeed = useMemo(() => campusChanges(notListed(changes, new Set(needsIds.split('\n').filter(Boolean))), messages, now, CHANGE_FEED_LIMIT, pendingAgents),
    [changes, messages, now, needsIds, pendingAgents]);
  // t-3115: Traffic's badge counts only what arrived since its pane was last open (what was listed when the Office opened counts as
  // seen), and reads 0 while the pane is open.
  const trafficItems = useMemo(() => trafficKeys(messages, changes), [messages, changes]);
  const [trafficSeen, setTrafficSeen] = useState(() => new Set(trafficItems));
  useEffect(() => { if (pane === 'traffic') setTrafficSeen(new Set(trafficItems)); }, [pane, trafficItems]);
  const trafficNew = pane === 'traffic' ? 0 : unseenCount(trafficItems, trafficSeen);
  // Desk labels: needs you first, then working, then the rest; the Labels control and the cap keep a full floor readable.
  const deskAgents = building && floor ? shownDesks(building, floor, DESK_LIMIT, { selection }) : [];
  const labelAgents = deskAgents.filter((entry) => !recalling.some((cue) => cue.id === entry.id));
  const labelLimit = narrowStage ? NARROW_LABEL_LIMIT : LABEL_LIMIT;
  const labelPlan = floor && !agent ? officeLabels(labelAgents, labelMode, labelLimit, (floor?.agents.length ?? 0) - deskAgents.length) : undefined;
  const currentFloorKey = building && floor ? officeKey(building.id, floor.id) : undefined;
  const walking = !directoryOnly && !!currentFloorKey && currentFloorKey === walkKey && !route && !unavailable;
  // The camera's own controls: buttons on a wide stage, one View menu on a narrow one (t-3145), the same words and actions.
  const stopTour = useCallback(() => setTour(undefined), []);
  const startTour = useCallback(() => {
    const planResult = planTour(sceneBuildings);
    if (!planResult.stops.length) return;
    setWalkKey(undefined);
    setRouteKey(undefined);
    setTour({ stops: planResult.stops, index: 0, moreInPlaces: planResult.moreInPlaces });
    visit(planResult.stops[0]!.location);
  }, [sceneBuildings, visit]);
  const viewActions: { key: string; label: string; pressed?: boolean; run: () => void }[] = [
    { key: 'reset', label: t(walking ? 'office-walk-reset' : 'office-reset'), run: () => engine.current?.reset() },
    ...(!walking && !route ? [{ key: 'tour', label: t(tour ? 'office-tour-stop' : 'office-tour'), pressed: !!tour, run: () => (tour ? stopTour() : startTour()) }] : []),
    ...(!walking ? [{ key: 'plan', label: t(plan ? 'office-camera-perspective' : 'office-camera-plan'), pressed: plan, run: () => setPlan(!plan) }] : []),
    ...(currentFloorKey && !route ? [{ key: 'walk', label: t(walking ? 'office-walk-exit' : 'office-walk-enter'), pressed: walking,
      run: () => setWalkKey(walking ? undefined : currentFloorKey) }] : []),
    ...(document.fullscreenEnabled ? [{ key: 'fullscreen', label: t(fullscreen ? 'office-exit-fullscreen' : 'office-fullscreen'), pressed: fullscreen,
      run: () => { const change = fullscreen ? document.exitFullscreen() : shell.current?.requestFullscreen(); void change?.catch(() => undefined); } }] : []),
    { key: 'motion', label: t(paused ? 'office-play' : 'office-pause'), pressed: paused, run: () => setPaused(!paused) },
  ];
  const aimedAgent = walkTarget?.kind === 'agent' ? agents.get(walkTarget.id) : undefined;
  const prompt = walkTarget?.kind === 'board' ? t('office-open-board')
    : aimedAgent ? t('office-walk-inspect-agent', { name: visible(aimedAgent.name) }) : undefined;
  const assigned = agent ? floor?.tasks.filter((task) => task.ownerId === agent.id && task.status !== 'done') ?? [] : [];
  const held = agent ? floor?.leases?.filter((lease) => lease.holderId === agent.id) ?? [] : [];
  const hasBuildings = buildings.length > 0;
  const recent = (agent ? messages.filter((message) => message.fromId === agent.id || message.toId === agent.id) : messages).slice(0, 3);
  const spoken = agent && recent.find((message) => message.fromId === agent.id && !message.via)?.body.split('\n')[0];
  // The close-up's last two messages to or from the agent, a channel post that reached it included.
  const lastMessages = agent ? messages.filter((message) => message.fromId === agent.id || messageFor(message, agent.id)).slice(0, 2) : [];
  // Every request an agent waits on (t-3012), less an unknown-shape switch dismissed here: redrawn when one is.
  const skipMemory = useSkipMemory();
  const asking = useMemo(() => requestsByAgent(approvals, isDismissedUnknown), [approvals, skipMemory]);
  const tiles = useMemo(() => new Map(fleet.map((entry) => [entry.id, entry])), [fleet]);
  // t-5511: an agent's own menu on a right click, as its card has elsewhere: on its floor tag, and on its avatar or desk in the scene.
  const agentMenu = useAgentMenu('row', true);
  const agentMenuAt = useAgentMenuAt('row');
  const sceneMenu = useRef<(agentId: string, x: number, y: number) => void>(() => {});
  sceneMenu.current = (agentId, x, y) => {
    const tile = tiles.get(agentId);
    if (tile) agentMenuAt(tile, x, y, host.current?.querySelector('canvas') ?? null);
  };
  const openSceneAgentMenu = useCallback((agentId: string, x: number, y: number) => sceneMenu.current(agentId, x, y), []);
  // Office round 5: the floor's agents that share a workspace; its changed files are said once, by the floor, not on each of their tags.
  const sharing = useMemo(() => (floor ? sharingWorkspace(floor.agents, tiles) : new Set<string>()), [floor, tiles]);
  // Office round 5: Campus's "Needs you" in the window's own order, the request that runs out first, then who has waited longest.
  const campus = useMemo(() => {
    const order = attentionList(approvals, fleet).flatMap((item) => item.kind === 'approval' ? [item.approval.agentId] : item.kind === 'agent' ? [item.agent.id] : []);
    return { ...overview, needsYou: inAttentionOrder(overview.needsYou, order) };
  }, [overview, approvals, fleet]);
  // The line under an agent's name at its desk: what it asks you, else what it does, else how long it has been in its state (from a
  // minute on, so the line changes at most once a minute).
  const sinceLine = (entry: OfficeAgent) => {
    const since = tiles.get(entry.id)?.since;
    return since && now - since >= 60_000 ? agoShort(since, now) : undefined;
  };
  const doingNow = (entry: OfficeAgent, max?: number) => {
    const ask = entry.state === 'needs-you' ? asking.get(entry.id)?.[0] : undefined;
    if (ask) return t(`office-asks-${askKind(ask)}`);
    const what = floor ? agentDoing(entry, floor.tasks, tiles.get(entry.id), max) : undefined;
    if (what) return what;
    // An agent with nothing to do is not at its desk: it takes a break in the garden (the desk the label stands on is empty).
    if (onBreak(entry, true)) return t('office-on-break');
    return undefined;
  };
  // Office round 5: a "Just now" row about an agent's state says what it does in it, its desk tag's line, while that state is still its own.
  const feedDoing = (agentId: string, state: UiState) => stateDoing(buildings, agents.get(agentId)?.location, state, tiles.get(agentId));
  // Since when an agent's requests have waited: the first one's own time when the window knows it, else when it began to need you.
  const askedSince = (id: string) => firstAskedAt(asking.get(id) ?? []) ?? tiles.get(id)?.since;
  const doing = (entry: OfficeAgent, waited = true) => {
    // Audit round 4 Gap 17: a stalled agent's line is its task and for how long it has been idle with it. Office round 5: on its desk tag
    // an agent that asks says for how long it has waited, as its Campus row does (not in Places, whose narrow line would cut what it asks).
    const what = stalled(entry, true) ? [doingNow(entry), sinceLine(entry)].filter(Boolean).join(' · ') || undefined
      : waited && entry.state === 'needs-you' ? [doingNow(entry), needsWaited(askedSince(entry.id), now)].filter(Boolean).join(' · ') || undefined
      : doingNow(entry) ?? sinceLine(entry);
    // Audit round 4 Gap 16: what the work changed, after the line: the files with changes in the agent's workspace.
    return withChanges(what, sharing.has(entry.id) ? 0 : tiles.get(entry.id)?.filesChanged);
  };
  // The close-up says what the agent does now in full: what it asks, the task it took, what it last said, or its break. A request is
  // the window's own card, answerable here (t-2950); every request it waits on, each its own card (t-3012).
  const agentAsks = agent && building?.online && agent.state === 'needs-you' ? asking.get(agent.id) : undefined;
  const agentNow = agent && building?.online && !agentAsks ? doingNow(agent, 160) : undefined;
  const stalledFor = agent && building?.online && stalled(agent, true) ? sinceLine(agent) : undefined;
  const waited = agent && agentAsks && tile?.state === 'needs-you' ? askWaited(askedSince(agent.id), now) : undefined;
  // t-3326 (gap 18): the Team chat messages it has not read yet.
  const agentUnread = agent && building ? officeUnread(tile, building.online) : 0;
  // The request open under its Campus row (t-2950).
  const [answering, setAnswering] = useState<string>();
  const onFiltering = (active: boolean) => {
    setFiltering(active);
    if (active) setAnswering(undefined);
  };
  const requestAgent = (id: string) => { const who = tiles.get(id); return who && { id: who.id, accent: who.accent, kind: who.kind, name: who.name }; };
  // T44 (`useAnswerGuard`, as the side panel's): one guard for every card the Office draws. Their answers do nothing for a short dwell
  // after anything that moves them changed: the Campus rows above them (the recall cues too) and the one open, the agent in its close-up, the rail's tab,
  // the Office covering the window or not, the notice above them, a card's request or status, a card gone (answered, or an unknown switch
  // dismissed); and nothing answers while the link is down.
  const guard = useAnswerGuard(approvals.map((approval) => approval.id), (status) => officeAskLayout({
    whole: whole ?? false, pane: JSON.stringify([pane, directoryOnly, collapsed, filtering, projectId]), closeUp: agentAsks?.map((approval) => approval.id).join(' '), answering, rows: campus.needsYou.map((entry) => entry.location.agent ?? ''),
    notice, recalls: recalling.map((cue) => [cue.id, cue.phase, cue.task ?? '']), route: !!route, unavailable,
    requests: [...asking.values()].flat().map((approval) => [requestShown(approval, requestAgent(approval.agentId)), status(approval.id)]),
  }), link !== 'live');
  const askCard = (approval: ApprovalModel) =>
    // t-4475: Review on a request the card cannot show whole opens the agent that asks.
    <OfficeAsk key={approval.id} approval={approval} agent={requestAgent(approval.agentId)} guard={guard} onResolve={onResolve} onOpen={() => onOpen(approval.agentId)} />;
  // A refused answer says why where it was given: the window's notice is under the side panel, which the whole-window Office covers.
  const askNotice = notice && (agentAsks || (pane === 'campus' && answering)) ? <p role="alert" className="office-ask-notice">{notice}</p> : null;
  // An offline machine's agents keep the state they were last reported in, said as such: it may have changed since.
  const lastKnown = (entry: OfficeAgent) => t('office-last-known', { state: t(`state-${entry.state}`) });
  // An offline machine's picture is as old as the last time the hub heard from it.
  const lastSeen = (entry: OfficeBuilding) => !entry.online && entry.lastSeenMs ? t('machine-last-seen', { when: agoShort(entry.lastSeenMs, now) }) : undefined;

  const openBoard = useCallback(async (id: string, trigger: HTMLElement) => {
    if (shell.current === document.fullscreenElement) {
      // The shared board uses a document portal, outside the fullscreen stage.
      try { await document.exitFullscreen(); } catch { return; }
    }
    setOpenedBoard({ id, trigger });
  }, []);
  const openProjectBoard = (id: string, trigger: HTMLElement) => {
    const board = boards.find((entry) => !entry.writer && sameProject(entry.projectId, id))
      ?? boards.find((entry) => sameProject(entry.projectId, id));
    if (board) void openBoard(projectBoardKey(board), trigger);
  };
  const followInvestigation = (id: string, node?: string) => {
    if (!project || !sameProject(project.id, id)) return;
    const destinations = shownBuildings(project.buildings).filter((entry) => entry.floors[0]?.hasBoard);
    const destination = destinations.find((entry) => entry.id === node && entry.online)
      ?? destinations.find((entry) => entry.online) ?? destinations[0];
    const floor = destination?.floors[0];
    if (!destination || !floor) return;
    const point = boardKey(destination.id, floor.id);
    setInvestigation({ projectId: id, point, machine: destination.id });
    engine.current?.deliverRepository(destination.id, 1, point);
  };
  const openSceneBoard = useCallback((id: string) => {
    const canvas = host.current?.querySelector('canvas');
    if (canvas) void openBoard(id, canvas);
  }, [openBoard]);
  const leaveWalk = useCallback(() => setWalkKey(undefined), []);

  useEffect(() => { if (routeKey && !route) setRouteKey(undefined); }, [routeKey, route]);
  useEffect(() => () => window.clearTimeout(focusTimer.current), []);
  useEffect(() => {
    try { localStorage.setItem('agora.office.labels', labelMode); } catch { /* a device may refuse storage */ }
  }, [labelMode]);
  // t-5498: the panel beside the stage folds away. The choice is kept on this device; with none, it starts folded where the Office is
  // narrow (office.css, the office container), and open elsewhere.
  const [panel, setPanel] = useState<'open' | 'folded' | 'auto'>(() => {
    try { const saved = localStorage.getItem('agora.office.panel'); return saved === 'open' || saved === 'folded' ? saved : 'auto'; } catch { return 'auto'; }
  });
  const choosePanel = (next: 'open' | 'folded') => {
    setPanel(next);
    try { localStorage.setItem('agora.office.panel', next); } catch { /* a device may refuse storage */ }
  };
  const chooseMapLabels = (mode: MapLabelMode) => {
    setMapLabels(mode);
    try { localStorage.setItem('agora.office.mapLabels', mode); } catch { /* a device may refuse storage */ }
  };
  const chooseTimeMode = (mode: TimeOfDayMode) => {
    setTimeMode(mode);
    try { localStorage.setItem(TIME_OF_DAY_STORAGE_KEY, mode); } catch { /* a device may refuse storage */ }
  };

  useEffect(() => {
    if (timeMode !== 'auto') return;
    const timer = setInterval(() => setTimeTick((n) => n + 1), 60_000);
    return () => clearInterval(timer);
  }, [timeMode]);

  useEffect(() => {
    if (!tour) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        stopTour();
      }
    };
    window.addEventListener('keydown', onKey);
    const timer = window.setTimeout(() => {
      const next = tour.index + 1;
      if (next >= tour.stops.length) {
        stopTour();
        setPicked(undefined);
        setPane('campus');
        return;
      }
      setTour({ ...tour, index: next });
      visit(tour.stops[next]!.location);
    }, 3500);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.clearTimeout(timer);
    };
  }, [tour, stopTour, visit]);

  // A floor's desk labels say how long each agent has been in its state, and an offline building when it was last seen: read the clock
  // again twice a minute while one is shown.
  const ticking = !!picked?.floor || buildings.some((entry) => !entry.online && !!entry.lastSeenMs) || changes.length > 0 || messages.length > 0;
  useEffect(() => {
    if (!ticking) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, [ticking]);

  useEffect(() => {
    const changed = () => setFullscreen(document.fullscreenElement === shell.current);
    document.addEventListener('fullscreenchange', changed);
    return () => document.removeEventListener('fullscreenchange', changed);
  }, []);

  useEffect(() => {
    if (directoryOnly) {
      window.clearTimeout(focusTimer.current);
      setTour(undefined);
      setWalkKey(undefined);
      setRouteKey(undefined);
      setRecallCues([]);
      timeInitialized.current = false;
      booted.current = false;
      // Back in 3D it starts like an Office opened again: after the last picture is done, with the window free (t-19515).
      setScene(undefined);
      return;
    }
    if (!Scene || !host.current || !labels.current) return;
    let scene: OfficeScene;
    try {
      scene = new Scene(host.current, labels.current, () => setUnavailable(true), visit, setWalkTarget, leaveWalk, openSceneBoard, setRecallCues, showRepository, openSceneAgentMenu, stopTour);
    } catch {
      setUnavailable(true);
      return;
    }
    engine.current = scene;
    return () => {
      scene.dispose();
      engine.current = null;
    };
  }, [Scene, hasBuildings, directoryOnly, visit, leaveWalk, openSceneBoard, showRepository, openSceneAgentMenu]);

  // The controls can wrap on wide stages too. Compact stages also reserve space for the title; the
  // scene frames the campus between them. Measured when any of the three changes size, never per frame.
  useEffect(() => {
    const stage = host.current;
    if (!stage || directoryOnly || typeof ResizeObserver === 'undefined') return;
    const measure = () => {
      const box = stage.getBoundingClientRect();
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      const narrow = box.width <= 28 * rem || box.height <= 22 * rem;
      const top = topBar.current ? Math.max(0, topBar.current.getBoundingClientRect().bottom - box.top) : 0;
      const bottom = hud.current ? Math.max(0, box.bottom - hud.current.getBoundingClientRect().top) : 0;
      engine.current?.setInsets(narrow ? top : 0, bottom, top);
      setNarrowStage(narrow);
    };
    const observer = new ResizeObserver(measure);
    for (const element of [stage, topBar.current, hud.current]) if (element) observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, [Scene, hasBuildings, directoryOnly, visit, leaveWalk, openSceneBoard, showRepository]);

  useEffect(() => {
    if (!hasBuildings || directoryOnly) return;
    const scene = engine.current;
    if (!scene) return;
    const preset = resolveTimeOfDay(timeMode, new Date());
    scene.setTimeOfDay(preset, !timeInitialized.current);
    timeInitialized.current = true;
  }, [Scene, hasBuildings, directoryOnly, timeMode, timeTick]);

  useEffect(() => {
    const scene = engine.current;
    if (!scene) return;
    scene.setPlan(plan);
    scene.setPaused(paused || link !== 'live');
    scene.update(sceneBuildings, sceneSelection, route, colours);
    scene.setRepositoryNode(activeRepositoryNode(pane, repository, project?.id), investigationPoint);
    scene.setWalk(walking);
    const keys = new Set(activity.map((event) => event.key));
    if (booted.current && !paused && link === 'live') {
      scene.animate(activity.filter((event) => !previous.current.has(event.key)));
    }
    previous.current = keys;
    booted.current = link === 'live';
  });

  useEffect(() => {
    const rail = inspector.current;
    if (!rail || collapsed) return;
    rail.scrollTop = 0;
    if (phone && rail.parentElement) {
      const parent = rail.parentElement;
      const top = rail.getBoundingClientRect().top - parent.getBoundingClientRect().top + parent.scrollTop;
      parent.scrollTo?.({ top: phoneScene ? top : 0 });
    }
  }, [phone, collapsed, phoneScene, pane, picked]);

  if (!hasBuildings) return <div className="fleet-map fleet-map--empty"><p className="muted">{t('machines-empty')}</p></div>;

  const total = sceneBuildings.reduce((sum, item) => sum + item.floors.reduce((n, level) => n + level.agents.length, 0), 0);
  // t-6313 O2: past a limit the hint says how much the map leaves out and offers Places, where all of it is; an agent's close-up has none.
  // t-6313 O3: a narrow stage tags only the campus's buildings that matter most (NARROW_CAMPUS_TAGS); the rest are a tap or Places away.
  const campusShown = shownBuildings(sceneBuildings);
  const campusTags = narrowStage && !building && campusShown.length > NARROW_CAMPUS_ROOM ? campusTagged(campusShown, NARROW_CAMPUS_TAGS) : undefined;
  const leftOut = !building ? sceneBuildings.length - (campusTags?.size ?? CAMPUS_LIMIT) : !floor ? building.floors.length - FLOOR_LIMIT
    : !agent ? floor.agents.length - DESK_LIMIT : 0;
  const hint = leftOut <= 0 ? undefined : !building ? (campusTags ? 'office-more-tags' : 'office-more-buildings')
    : !floor ? 'office-more-floors' : 'office-more-agents';
  const showPlaces = () => {
    resetDirectory();
    setPane('places');
    if (panel !== 'open') setPanel('open');
  };

  const selectMachine = (id: string) => visit(id ? { machine: id } : undefined);
  // Audit Round 2 Gap 10: a machine of one floor opens on that floor (its building stays in the breadcrumb); the building step would
  // only say again what its campus tag said. A project's campus opens each machine on its project's floor.
  const enterMachine = (entry: OfficeBuilding, onProjectFloor = false) =>
    visit({ machine: entry.id, floor: onProjectFloor || entry.floors.length === 1 ? entry.floors[0]?.id : undefined });
  const selectFloor = (id: string) => building && visit({ machine: building.id, floor: id || undefined });
  const selectAgent = (id: string) => building && floor && visit({ machine: building.id, floor: floor.id, agent: id });

  const messagesToggle = <button type="button" className="kit-btn kit-btn--sm office-messages" role="switch"
    aria-checked={pane === 'traffic'} onClick={() => {
      resetDirectory();
      setPane(pane === 'traffic' ? (building ? 'places' : 'campus') : 'traffic');
      setRepository(undefined);
      setInvestigation(undefined);
      setRouteKey(undefined);
      if (!directoryOnly) setPanel('open');
    }}><Icon name="chat" />{t('office-activity')}{trafficNew > 0 && <span className="office-numeric">{trafficNew}</span>}</button>;
  const projectFilter = <label className="office-project-filter">
    <select aria-label={t('office-campus-project')} title={project ? visible(project.name) : t('office-campus-project')}
      value={project?.id ?? ''} onChange={(event) => {
        setProjectId(event.target.value);
        setRouteKey(undefined);
      }}>
      <option value="">{t('office-campus-all-projects')}</option>
      {projects.map(({ id, name }) => <option key={id} value={id}>{visible(name)}</option>)}
    </select>
    <Icon name="chevronDown" />
  </label>;
  const waiting = campus.needsYou[0];
  const waitingId = waiting?.location.agent;
  return (
    <div className="office-shell" ref={shell}>
      <div className="office" data-panel={panel} data-plan={directoryOnly || undefined} data-phone-scene={phoneScene || undefined}>
        {!directoryOnly && !Scene && <div className="office-stage"><Renderer ready={setScene} /></div>}
        {!directoryOnly && Scene && <div className="office-stage">
          <div className="office-viewport" ref={host} data-scene-label={t(walking ? 'office-walk-scene' : 'office-scene')}>
            <div className="office-labels" ref={labels} data-map-labels={mapLabels}>
              {!unavailable && investigationPoint && repositoryBoard && <button className="office-tag office-route-tag" data-point={investigationPoint}
                type="button" hidden onClick={(event) => void openBoard(projectBoardKey(repositoryBoard), event.currentTarget)}>
                <Icon name="board" /><span>{t('office-board')}{investigationMachine && <small>{visible(investigationMachine.name)}</small>}</span>
              </button>}
              {!unavailable && route && endpoints.map((place) => (
                <button key={place.location.agent} type="button" className="office-tag office-route-tag" hidden
                  data-point={officeKey(place.location.machine, place.location.floor!, place.location.agent!)}
                  onClick={() => visit(place.location)}>
                  <Icon name="chat" /><span>{visible(place.name)}<small>{t(place.location.agent === route.from ? 'office-route-sender' : 'office-route-recipient')}</small></span>
                </button>
              ))}
              {!unavailable && !walking && !route && !building && <>
                {/* t-6313 O3: a crowded narrow campus keeps its room for the machines; GitHub stays in the rail below. */}
                {mapLabels !== 'none' && !campusTags && <>
                  <span className="office-tag office-hub" data-point="hub" hidden>{t('map-hub')}</span>
                  <button className="office-tag office-repository-tag" data-point="repository" type="button" hidden onClick={showRepository}>
                    <Icon name="branch" />GitHub
                  </button>
                </>}
                {campusShown.map((entry) => {
                  if (entry.id === investigationTarget?.machine) return null;
                  const colour = entry.online ? colours.get(entry.id) : undefined;
                  const counts = buildingCounts(entry);
                  const chips = projectChips(buildingProjects(entry));
                  const seen = lastSeen(entry);
                  const changed = lastChanges.get(entry.id);
                  const words = mapLabels === 'full' && sceneBuildings.length <= TALLY_WORDS_LIMIT;
                  const unread = buildingUnread(entry, (id) => tiles.get(id));
                  const tag = mapLabels !== 'none' && (!campusTags || campusTags.has(entry.id));
                  if (!tag && !(entry.online && counts.needsYou)) return null;
                  return <div key={entry.id} className="office-building-group" data-point={officeKey(entry.id)} hidden
                    data-sig={JSON.stringify([entry.name, tag, entry.online, counts, chips, seen, changed ?? 0, words, unread, mapLabels])}>
                    {tag && <button type="button" className="office-tag office-building-tag" title={visible(entry.name)} data-point={officeKey(entry.id)}
                      data-office-colour={colour}
                      data-online={entry.online} data-changed={changed !== undefined && now - changed < 60_000 ? 'true' : undefined}
                      onClick={() => enterMachine(entry, scopedCampus)}>
                      <span className="office-dot" data-online={entry.online} aria-hidden="true" style={colour ? { background: machineColourVar(colour) } : undefined} />
                      <span className="office-building-body">
                        <span className="office-tag-name"><MiddleEllipsis name={entry.name} /></span>
                        {chips.shown.length > 0 && <span className="office-project-chips">
                          {chips.shown.map((project) => <span key={project.id} className="office-project-chip" title={visible(project.name)}>
                            <span dir="auto">{visible(project.name)}</span><span className="office-project-agents">{project.agents}</span>
                          </span>)}
                          {chips.more > 0 && <span className="office-project-chip office-project-more">{`+${chips.more}`}</span>}
                        </span>}
                        {changed !== undefined && now - changed < CHANGE_WINDOW_MS && <small className="office-tag-note office-change-note"
                          title={t('office-last-change')}>{t('office-last-change')} · {changeAgo(changed, now)}</small>}
                        {/* t-2951: offline is the tag's own line under the name; the project chips already count its agents. */}
                        {!entry.online && <small className="office-tag-note office-offline-note">
                          {chips.shown.length ? t('machine-offline') : t('office-offline-agents', { count: counts.total })}{seen && <> · {seen}</>}</small>}
                      </span>
                      <UnreadAgents count={unread} />
                      {entry.online && <Tally counts={counts} chip={counts.needsYou > 0} words={words} />}
                    </button>}
                    {entry.online && <NeedsYouChip point={officeKey(entry.id)} count={counts.needsYou}
                      machine={visible(entry.name)} short={!tag && mapLabels !== 'none'} onFocus={() => focusNeedsYou(entry)} />}
                  </div>;
                })}
              </>}
              {!unavailable && !walking && !route && building && !floor && shownFloors(building).map((entry) => {
                const counts = stateCounts(entry.agents);
                const seen = lastSeen(building);
                return <Fragment key={entry.id}>
                  {mapLabels !== 'none' && <button type="button" className="office-tag office-floor-tag" data-point={officeKey(building.id, entry.id)} hidden onClick={() => selectFloor(entry.id)}
                    data-sig={JSON.stringify([counts, seen, mapLabels])}>
                    <Icon name="folder" /><span className="office-tag-name">{visible(entry.name || t('office-workspace'))}</span>
                    {building.online ? <Tally counts={counts} chip={counts.needsYou > 0} /> : <small className="office-tag-note">{t('machine-offline')}{seen && <> · {seen}</>}</small>}
                  </button>}
                  {building.online && <NeedsYouChip point={officeKey(building.id, entry.id)} count={counts.needsYou}
                    onFocus={() => focusNeedsYou(building, entry.id)} />}
                </Fragment>;
              })}
              {!unavailable && !walking && !route && recalling.map((cue) => (
                <button key={cue.id} type="button" className="office-tag office-recall-tag" data-point={cue.point} hidden
                  onClick={() => visit(cue.place.location)}>
                  <Icon name={cue.phase === 'board' ? 'board' : 'move'} />
                  <span>{visible(cue.place.name)}<small>{t(`office-recall-${cue.phase}`)}</small></span>
                </button>
              ))}
              {!unavailable && !walking && !route && building && floor && (agent ? [agent] : labelPlan?.shown ?? [])
                .filter((entry) => !recalling.some((cue) => cue.id === entry.id)).map((entry) => {
                  const state = building.online ? entry.state : 'unknown';
                  const what = building.online ? doing(entry) : undefined;
                  const stuck = stalled(entry, building.online);
                  const unread = officeUnread(tiles.get(entry.id), building.online);
                  const tile = tiles.get(entry.id);
                  return <button key={entry.id} type="button" className="office-tag office-agent-tag" data-state={state} data-stalled={stuck || undefined}
                    {...(tile ? agentMenu(tile) : {})}
                    data-point={officeKey(building.id, floor.id, entry.id)} data-sig={JSON.stringify([state, what, entry.state, stuck, unread])} hidden
                    onClick={() => agent ? onOpen(entry.id) : selectAgent(entry.id)}>
                    <AgentAvatar agentId={entry.id} kind={entry.kind ?? '?'} accent={tile?.accent ?? 'var(--agent-slate)'} size="s" />
                    <span className="office-agent-caption">
                      <Mark state={state} />
                      <span className="office-agent-words"><span className="office-agent-name"><span>{visible(entry.name)}</span><UnreadMark count={unread} /></span><small>{building.online ? entry.background && state === 'idle' ? t('state-idle-background-short') : t(stuck ? 'office-stalled' : `state-${state}`) : lastKnown(entry)}{what && <> · <span dir="auto">{visible(what)}</span></>}</small></span>
                    </span>
                  </button>;
                })}
              {!unavailable && !walking && !route && building && floor && !agent && labelPlan && labelPlan.more > 0 &&
                <button type="button" className="office-tag office-label-more" data-more="" data-point={officeKey(building.id, floor.id)}
                  data-sig={`labels:${labelPlan.more}`} hidden aria-label={t('office-labels-more', { count: labelPlan.more })}
                  title={t('office-labels-more', { count: labelPlan.more })} onClick={showPlaces}>{`+${labelPlan.more}`}</button>}
              {!unavailable && !walking && !route && building && floor && !agent && floor.hasBoard && floor.tasks.length > 0
                && <BoardTag point={boardKey(building.id, floor.id)} tasks={floor.tasks}
                  onOpen={taskBoard ? (trigger) => void openBoard(projectBoardKey(taskBoard), trigger) : undefined} />}
              {!unavailable && !walking && !route && building && floor && agent && spoken && !recalling.some((cue) => cue.id === agent.id) && <span className="office-speech-anchor" data-point={officeKey(building.id, floor.id, agent.id)} hidden aria-hidden="true">
                <span className="office-speech">{visible(spoken).slice(0, 72)}</span>
              </span>}
            </div>

          </div>

          {/* t-3145: the title card and the breadcrumb share the stage's top (office.css), measured together for the scene's inset. */}
          <div className="office-top" ref={topBar}>
          <div className="office-title">
            <h2>{t('office-title')}</h2>
            {scopedCampus && <strong dir="auto" className="office-campus-scope">{visible(project.name)}</strong>}
            <p>{t('office-count', { count: sceneBuildings.length, agents: total })}</p>
            {!unavailable && <Legend />}
          </div>
          {!unavailable && (building || route) && <nav className="office-breadcrumb" aria-label={t('office-breadcrumb')}>
            {route ? <>
              <span><Icon name="branch" />{t('office-route-caption')}</span>
              <button type="button" className="kit-btn kit-btn--sm" onClick={() => setRouteKey(undefined)}>{t('office-close-route')}</button>
            </> : building && <>
              <button type="button" className="kit-btn kit-btn--sm" onClick={showCampus}>{t('office-campus')}</button>
              <button type="button" className="kit-btn kit-btn--sm" aria-current={!floor ? 'location' : undefined} onClick={() => selectMachine(building.id)}>
                {visible(building.name)}
              </button>
              {floor && <button type="button" className="kit-btn kit-btn--sm" aria-current={!agent ? 'location' : undefined} onClick={() => selectFloor(floor.id)}>
                {visible(floor.name || t('office-workspace'))}
              </button>}
              {agent && <span aria-current="location">{visible(agent.name)}</span>}
            </>}
          </nav>}
          <button type="button" className="kit-btn kit-btn--sm office-panel-show" aria-label={t('office-panel-show')} title={t('office-panel-show')}
            onClick={() => choosePanel('open')}><Icon name="panelRight" /></button>
          </div>
          {walking && <WalkHud label={prompt} press={(input, active) => engine.current?.walkPad(input, active)}
            nudge={(input) => engine.current?.walkNudge(input)} inspect={() => engine.current?.inspect()} />}
          {tour && (() => {
            const stop = tour.stops[tour.index];
            if (!stop) return null;
            const title = stop.agentName
              ? `${visible(stop.machineName)} · ${visible(stop.agentName)} — ${t(`state-${stop.reason}`)}`
              : visible(stop.machineName);
            const more = tour.moreInPlaces > 0 ? ` · ${t('office-tour-more', { count: tour.moreInPlaces })}` : '';
            return (
              <div className="office-tour-caption" role="status" aria-live="polite">
                <span>{t('office-tour-stop-label', { step: tour.index + 1, total: tour.stops.length, title })}{more}</span>
                <button type="button" className="kit-btn kit-btn--sm" onClick={stopTour}>{t('office-tour-stop')}</button>
              </div>
            );
          })()}
          {!unavailable && <div className="office-hud" ref={hud}>
            {!walking && hint ? <p className="office-more">{t(hint, { count: leftOut })}
              <button type="button" className="kit-btn kit-btn--sm" onClick={showPlaces}>{t('office-more-show')}</button></p>
              : <p>{t(walking ? 'office-walk-help' : touch ? 'office-controls-touch' : 'office-controls')}</p>}
            <div className="office-actions">
              <div className="office-fields" id={fieldsId} data-open={fieldsOpen || undefined}>
              {!walking && !route && <label className="office-label-mode">
                <span>{t('office-time-label')}</span>
                <select aria-label={t('office-time-label')} value={timeMode} onChange={(event) => chooseTimeMode(event.target.value as TimeOfDayMode)}>
                  <option value="auto">{t('office-time-auto')}</option>
                  <option value="day">{t('office-time-day')}</option>
                  <option value="evening">{t('office-time-evening')}</option>
                  <option value="night">{t('office-time-night')}</option>
                </select>
              </label>}
              {!floor && !walking && !route && <label className="office-label-mode">
                <span>{t('office-labels')}</span>
                <select aria-label={t('office-labels')} value={mapLabels} onChange={(event) => chooseMapLabels(event.target.value as MapLabelMode)}>
                  <option value="compact">{t('office-labels-compact')}</option>
                  <option value="full">{t('office-labels-full')}</option>
                  <option value="none">{t('office-labels-needs-only')}</option>
                </select>
              </label>}
              {floor && !walking && !route && <label className="office-label-mode">
                <span>{t('office-labels')}</span>
                <select aria-label={t('office-labels')} value={labelMode} onChange={(event) => setLabelMode(event.target.value as LabelMode)}>
                  <option value="busiest">{t('office-labels-busiest', { count: labelLimit })}</option>
                  <option value="every">{t('office-labels-all')}</option>
                  <option value="needs-you">{t('state-needs-you')}</option>
                  <option value="none">{t('office-labels-none')}</option>
                </select>
              </label>}
              </div>
              {!walking && !route && <button type="button" className="kit-btn kit-btn--sm office-button office-narrow-only" aria-expanded={fieldsOpen}
                aria-controls={fieldsId} onClick={() => setFieldsOpen((open) => !open)}>{t('office-fields')}</button>}
              {!walking && messagesToggle}
              <div className="office-camera-buttons office-wide-only">
                {viewActions.map((action) => <button key={action.key} type="button" className={`kit-btn kit-btn--sm office-button${action.key === 'motion' ? ' office-motion' : ''}`}
                  aria-pressed={action.pressed} onClick={action.run}>{action.label}</button>)}
              </div>
              {/* t-3145: a narrow stage folds the camera's buttons into one menu, so they leave the campus room. */}
              <Menu label={t('office-view-menu')} className="kit-btn kit-btn--sm office-button office-narrow-only" align="end"
                items={() => viewActions.map((action): MenuItem => ({ label: action.label, run: action.run }))}>{t('office-view-menu')}</Menu>
            </div>
          </div>}
        </div>}
        {phoneScene && <div className="office-summary">
          <button className="office-summary-toggle" type="button" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
            <Icon name="machine" />
            <span>{t('office-machine-count', { count: sceneBuildings.length })}
              {waiting && <> · {t('office-waiting', { count: campus.needsYou.length })}<MiddleEllipsis name={waiting.name} /></>}
            </span>
            <Icon name="chevronDown" />
          </button>
          {collapsed && waiting && waitingId && asking.get(waitingId)?.length ? <button type="button"
            className="kit-btn kit-btn--sm office-summary-answer" aria-label={t('office-answer-for', { name: visible(waiting.name) })}
            onClick={() => onHandOff(waitingId)}>{t('office-answer')}</button> : null}
        </div>}
        <aside ref={inspector} hidden={collapsed} className="office-inspector" aria-label={t(pane === 'places' ? 'office-places' : 'office-directory')}>
          {!planOnly && unavailable && <p className="office-section office-muted" role="status">{t('office-unavailable')}</p>}
          {(!directoryOnly || pane !== 'campus') && <div className="office-tools" role="group" aria-label={t('office-navigation')}>
            {!directoryOnly && <button type="button" className="kit-btn kit-btn--sm office-panel-hide" aria-label={t('office-panel-hide')} title={t('office-panel-hide')}
              onClick={() => choosePanel('folded')}><Icon name="panelRight" /></button>}
            {pane !== 'campus' && <button type="button" className="kit-btn kit-btn--sm" onClick={showCampus}>
              <Icon name="grid" />{t('office-campus')}
            </button>}
            {directoryOnly && messagesToggle}
          </div>}
          {pane === 'github' && githubRow}
          {!unavailable && pane !== 'traffic' && pane !== 'github' && !route && <div aria-live="polite">
            {recalling.length > 0 && <section className="office-section office-recalls">
              <h3>{t('office-recalls')}</h3>
              <ul className="office-list">
                {recalling.map((cue) => (
                  <li key={cue.id}>
                    <button className="office-row" type="button" onClick={() => visit(cue.place.location)}>
                      <Icon name={cue.phase === 'board' ? 'board' : 'move'} />
                      <span>
                        {visible(cue.place.name)}
                        <small>{t(`office-recall-${cue.phase}`)}</small>
                        {cue.task && <small className="office-recall-task" title={visible(cue.task)}>{visible(cue.task)}</small>}
                      </span>
                      <Icon name="chevron" />
                    </button>
                  </li>
                ))}
              </ul>
            </section>}
          </div>}
          {pane === 'github' ? <RepositoryOffice projects={projects} project={project} fleet={fleet}
            live={link === 'live'} loadHistory={loadHistory} board={repositoryBoard} onReport={reportRepository}
            onInvestigated={followInvestigation} onBoard={openProjectBoard}
            onProject={(id) => { setRepository(undefined); setInvestigation(undefined); setProjectId(id); }} />
          : pane === 'campus' ? <PlaceSearch key={searchKey} places={campusPlaces} onVisit={visitFromSearch} onFiltering={onFiltering} projectFilter={projectFilter}>
            <CampusOverview overview={campus} projects={projects}
            messagesToggle={directoryOnly ? messagesToggle : undefined}
            directory={<MachineDirectory buildings={project?.buildings ?? buildings} colours={colours} plan={directoryOnly}
              onEnter={(item) => enterMachine(item, !!project)} onVisit={visit} />} removedProjects={removedProjects} fleet={fleet} project={project}
            route={route} changes={campusFeed} names={names} locations={changeLocations} now={now} sinceOf={(id) => tiles.get(id)?.since}
            endedOf={(id) => { const who = tiles.get(id); return who?.endedMs || who?.since; }}
            ask={(agentId) => { const list = asking.get(agentId); return list ? <>{list.map(askCard)}</> : undefined; }}
            asks={(agentId) => {
              // What it asks, when it has a request the window holds, and how long it has waited, as its close-up says (an agent that waits
              // in its terminal with no request has the wait alone).
              const first = asking.get(agentId)?.[0];
              return { words: first && t(`office-asks-${askKind(first)}`), waited: needsWaited(askedSince(agentId), now) };
            }}
            doing={feedDoing}
            answering={answering} onAnswering={setAnswering} onHandOff={onHandOff} notice={askNotice} canAnswer={!!onResolve} footer={githubRow} {...(inSidebar ? { inSidebar } : {})} onProject={(id) => {
              setProjectId(id);
              setRouteKey(undefined);
            }} onVisit={visit} onRoute={unavailable ? undefined : showRoute} onBoard={openProjectBoard} /></PlaceSearch>
          : pane === 'traffic' ? <Traffic messages={messages} agents={agents} routes={unavailable ? new Map() : routes}
            selection={selection} route={route} changes={changes} names={names} now={now} doing={feedDoing} onVisit={visit} onRoute={showRoute} /> :
          <PlaceSearch key={searchKey} places={places} onVisit={visitFromSearch} onFiltering={onFiltering}>
            <div className="office-nav">
              <label>
                <span>{t('office-machine')}</span>
                <select aria-label={t('office-machine')} value={building?.id ?? ''} onChange={(event) => selectMachine(event.target.value)}>
                  <option value="">{t('office-campus')}</option>
                  {buildings.map((item) => <option key={item.id} value={item.id}>{visible(item.name)}</option>)}
                </select>
              </label>
              {building && building.floors.length > 0 && <label>
                <span>{t('office-floor')}</span>
                <select aria-label={t('office-floor')} value={floor?.id ?? ''} onChange={(event) => selectFloor(event.target.value)}>
                  <option value="">{t('office-all-floors')}</option>
                  {building.floors.map((item) => <option key={item.id} value={item.id}>{visible(item.name || t('office-workspace'))}</option>)}
                </select>
              </label>}
            </div>

            <section className="office-section">
              <h3 ref={placeHeading} tabIndex={-1}>{agent ? visible(agent.name) : floor ? visible(floor.name || t('office-workspace')) : building ? visible(building.name) : t('office-directory')}</h3>
              {!building ? (
                <ul className="office-list">
                  {buildings.map((item) => <li key={item.id}>
                    <button className="office-row" type="button" onClick={() => enterMachine(item)}>
                      <Icon name="machine" />
                      <span>{visible(item.name)}<small>{t('office-floors', { count: item.floors.length })}</small></span>
                      <span className="office-dot" data-online={item.online} title={t(item.online ? 'machine-online' : 'machine-offline')} />
                    </button>
                  </li>)}
                </ul>
              ) : !floor ? <>
                {!building.online && <p className="office-muted">{t('machine-offline')}{lastSeen(building) && <> · {lastSeen(building)}</>}</p>}
                <a className="kit-btn kit-btn--sm office-button office-open-machine" href={`#/machines/${encodeURIComponent(building.id)}`}>{t('office-open-machine')}</a>
                {building.floors.length === 0 && <p className="office-muted">{t('office-empty-building')}</p>}
                {/* Audit Round 2 Gap 10: each floor says what its campus tag says and more, so the rail answers "which floor needs
                    me" without opening one: its tally (needs you first), its board's tasks in progress and its last change. */}
                <ul className="office-list">
                  {floorRows(building.floors, floorChanges).map(({ floor: item, counts, claimed, changedMs }) => {
                    const fresh = changedMs !== undefined && now - changedMs < CHANGE_WINDOW_MS;
                    // Office round 5: what the floor's work changed, its workspaces' changed files (the close-up opens them).
                    const files = building.online ? floorChangedFiles(item.agents, tiles) : 0;
                    const notes = [claimed > 0 && `${t('office-task-claimed')} ${claimed}`, files > 0 && t('office-files-short', { count: files }),
                      fresh && `${t('office-last-change')} · ${changeAgo(changedMs, now)}`].filter((note): note is string => !!note);
                    return <li key={item.id}>
                      <button className="office-row office-floor-row" type="button" onClick={() => selectFloor(item.id)}
                        data-needs-you={building.online && counts.needsYou > 0 ? 'true' : undefined}>
                        <Icon name="folder" />
                        <span>
                          <span dir="auto">{visible(item.name || t('office-workspace'))}</span>
                          {notes.length > 0 && <small>{notes.join(' · ')}</small>}
                        </span>
                        {building.online && counts.total > 0 ? <Tally counts={counts} />
                          : <span className="office-numeric" aria-label={t('office-agents', { count: item.agents.length })}>{item.agents.length}</span>}
                      </button>
                    </li>;
                  })}
                </ul>
              </> : <>
                {agent && <>
                  <div className="office-agent-meta"><StateBadge state={building.online ? agent.state : 'unknown'} />
                    <button type="button" className="kit-btn kit-btn--sm office-button" onClick={() => onOpen(agent.id)}>{t('office-open-agent')}</button></div>
                  {/* On a phone the close-up's Answer, and how long it has waited, are the bar at the bottom (below). */}
                  {!onHandOff && <>{agentAsks?.map(askCard)}{agentAsks && askNotice}</>}
                  {/* Audit round 3 Gap 12: what the decision needs, under the card (nothing a person clicks moves): how long it has waited,
                      the task the agent holds and what it last said; its place and branch after. */}
                  {waited && !onHandOff && <p className="office-agent-waiting">{waited}</p>}
                  {building.online ? agentNow && <p className="office-agent-doing" dir="auto">{visible(agentNow)}</p>
                    : <p className="office-muted">{t('machine-offline')}{lastSeen(building) && <> · {lastSeen(building)}</>} · {lastKnown(agent)}</p>}
                  {/* Audit round 4 Gap 17: idle with a task in progress is work that stopped, and for how long. */}
                  {stalled(agent, building.online) && <p className="office-agent-stalled">
                    {stalledFor ? t('office-stalled-for', { time: stalledFor }) : t('office-stalled-note')}</p>}
                  {/* Audit round 4 Gap 16: what the work changed. The count is the workspace's (two agents in one show the same), and
                      it opens the window's Changes for this agent, as its pane header's chip does. */}
                  {building.online && (tile?.filesChanged ?? 0) > 0 && <p className="office-agent-changes">
                    <span>{t('office-agent-changes', { count: tile?.filesChanged ?? 0 })}</span>
                    {onOpenChanges && <button type="button" className="kit-btn kit-btn--sm office-button" onClick={() => onOpenChanges(agent.id)}>{t('office-open-changes')}</button>}
                  </p>}
                  {agentUnread > 0 && <p className="office-agent-unread">
                    <span>{t('agent-unread-explain', { count: agentUnread })}</span>
                    {onMessages && <button type="button" className="kit-btn kit-btn--sm office-button" onClick={() => onMessages(agent.id)}>{t('agent-unread-open')}</button>}
                  </p>}
                  {/* t-3339: the files this agent holds, so no other agent edits them meanwhile. */}
                  {held.length > 0 && <div className="office-assigned office-held">
                    <h4>{t('projects-locked-files')}</h4>
                    <ul>{held.map((lease) => <li key={lease.path} dir="ltr"><code>{visible(lease.path)}</code></li>)}</ul>
                  </div>}
                  {assigned.length > 0 && <div className="office-assigned">
                    <h4>{t('office-agent-tasks')}</h4>
                    <ul>{assigned.map((task) => {
                      // Office round 5: where the holder says it got to, its checkpoint's own words (ADR-0156), with when it wrote them.
                      const note = checkpointNote(task);
                      return <li key={task.id} dir="auto">{visibleText(task.title || t('board-task-untitled'))}
                        {note && <small className="office-checkpoint"><span>{note.atMs ? t('office-agent-checkpoint-at', { time: changeAgo(note.atMs, now) })
                          : t('office-agent-checkpoint')}</span> <span dir="auto">{visible(note.text)}</span></small>}</li>;
                    })}</ul>
                  </div>}
                  {lastMessages.length > 0 && <div className="office-agent-messages">
                    <h4>{t('office-recent')}</h4>
                    <ul className="office-list">{lastMessages.map((message, index) => <li key={`${officeMessageKey(message)}:${index}`}>
                      {/* The agent's messages in full are in Traffic, which lists the selected agent's own. */}
                      <button type="button" className="office-row" onClick={() => setPane('traffic')}>
                        <Icon name="chat" />
                        <span>
                          <span dir="auto">{t('office-message-route', { from: visible(message.from), to: visible(message.to) })}</span>
                          <small dir="auto">{clipText(visible(message.body.split('\n').find((line) => line.trim()) ?? ''), 120)}</small>
                        </span>
                      </button>
                    </li>)}</ul>
                  </div>}
                  <button type="button" className="kit-btn kit-btn--sm office-button office-back" onClick={() => selectFloor(floor.id)}>{t('office-back-floor', { name: visible(floor.name || t('office-workspace')) })}</button>
                  {tile && <dl className="office-agent-details">
                    {tile.workspace && <div><dt>{t('office-agent-workspace')}</dt><dd dir="auto">{visible(tile.workspace)}</dd></div>}
                    {tile.branch && <div><dt>{t('office-agent-branch')}</dt><dd dir="auto">{visible(tile.branch)}</dd></div>}
                    {tile.model && <div><dt>{t('office-agent-model')}</dt><dd dir="auto">{visible(tile.model)}</dd></div>}
                    {tile.parentName && <div><dt>{t('office-agent-parent')}</dt><dd dir="auto">{visible(tile.parentName)}</dd></div>}
                  </dl>}
                </>}
                {floor.agents.length === 0 && <p className="office-muted">{t('office-empty-floor')}</p>}
                {/* Office round 5: what the floor's shared workspaces changed, said once here instead of on each of their agents. */}
                {building.online && sharing.size > 0 && (() => {
                  const files = floorChangedFiles(floor.agents.filter((entry) => sharing.has(entry.id)), tiles);
                  return files > 0 && <p className="office-floor-files">{t('office-floor-files', { count: files })}</p>;
                })()}
                <ul className="office-list">
                  {floor.agents.map((entry) => {
                    // t-3115: the same line as the agent's desk tag (what it asks, does or last said, or its break), cut to one line.
                    const line = building.online ? doing(entry, false) : undefined;
                    // Audit round 4 Gap 17: a stalled agent's row says so first (its badge still says Idle, the state it reports).
                    const what = line && stalled(entry, building.online) ? `${t('office-stalled')} · ${line}` : line;
                    return <li key={entry.id}>
                      <button className="office-row" type="button" aria-pressed={entry.id === agent?.id} onClick={() => selectAgent(entry.id)}>
                        <span className="office-dot" data-state={building.online ? entry.state : 'unknown'} />
                        <span>{visible(entry.name)}<UnreadMark count={officeUnread(tiles.get(entry.id), building.online)} />{!building.online ? <small>{lastKnown(entry)}</small>
                          : what && <small className="truncate" dir="auto" title={visible(what)}>{visible(what)}</small>}</span>
                        <StateBadge state={building.online ? entry.state : 'unknown'} word={building.online && entry.background ? t('state-idle-background-short') : undefined} />
                      </button>
                    </li>;
                  })}
                </ul>
              </>}
            </section>

            {floor && <section className="office-section">
              <div className="office-section-heading">
                <h3>{t('office-board')}</h3>
                {taskBoard && <button type="button" className="kit-btn kit-btn--sm" onClick={(event) => void openBoard(projectBoardKey(taskBoard), event.currentTarget)}>
                  {t('office-open-board')}
                </button>}
              </div>
              {!floor.tasks.length && <p className="office-muted">{t('office-tasks-empty')}</p>}
              {floor.tasks.length > 0 && <div className="office-board">
                {taskColumns.map((status) => {
                  const tasks = floor.tasks.filter((task) => task.status === status);
                  return <div key={status} className="office-column" data-status={status}>
                    <h4>{t(`office-task-${status}`)} <span className="office-numeric">{tasks.length}</span></h4>
                    {tasks.slice(0, 4).map((task) => <p key={task.id} title={visibleText(task.title)}>{visibleText(task.title)}</p>)}
                  </div>;
                })}
              </div>}
            </section>}
            {/* t-3339: the project's locked files and who holds each (a mesh lease: no other agent edits them meanwhile). */}
            {floor && !agent && (floor.leases?.length ?? 0) > 0 && <section className="office-section office-leases">
              <h3>{t('projects-locked-files')} <span className="office-numeric">{floor.leases?.length}</span></h3>
              <ul className="office-list">{floor.leases?.slice(0, LEASE_ROWS).map((lease) => <li key={`${lease.holderId ?? lease.holder}\u0000${lease.path}`}>
                <p className="office-lease"><code dir="ltr">{visible(lease.path)}</code><small dir="auto">{visible(lease.holder)}</small></p>
              </li>)}</ul>
              {(floor.leases?.length ?? 0) > LEASE_ROWS && <p className="office-muted">{t('office-leases-more', { count: (floor.leases?.length ?? 0) - LEASE_ROWS })}</p>}
            </section>}
          </PlaceSearch>}
          {board && <BoardView key={projectBoardKey(board)} board={board} onClose={() => setOpenedBoard(undefined)} returnFocus={openedBoard?.trigger} onNavigate={onBoardNavigate} />}
          {/* t-3326 (gap 19): on a phone, a close-up's Answer stays at the bottom of the screen while the agent asks, as the agent
              screen's own Allow and Deny bar is; it opens that screen. Sticky in whatever scrolls the rail (office.css). */}
          {onHandOff && !filtering && agent && agentAsks && pane === 'places' && <div className="office-answer-bar">
            {waited && <span className="office-agent-waiting">{waited}</span>}
            <button type="button" className="kit-btn kit-btn--primary office-button" data-office-answer=""
              aria-label={t('office-answer-for', { name: visible(agent.name) })} onClick={() => onHandOff(agent.id)}>{t('office-answer')}</button>
          </div>}
        </aside>
      </div>
    </div>
  );
}

export function activeRepositoryNode(
  pane: string,
  repository: { projectId: string; node?: string } | undefined,
  projectId: string | undefined,
): string | undefined {
  return pane === 'github' && repository && projectId && sameProject(repository.projectId, projectId) ? repository.node : undefined;
}
