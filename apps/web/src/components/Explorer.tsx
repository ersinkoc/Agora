import { searchFold } from '../searchFold';
import { QuietNote, StateAvatar } from './StateAvatar';
import { RestartClosed } from './RestartClosed';
import { foldProjectId } from '../terminal/typingGrant';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { useAgentMenu, useAgentPanel } from './agentMenu';
import { AgentBack, giveMenu } from './AgentBack';
import { AgentSheet } from './AgentSheet';
import { GiveContext } from './GiveTask';
import { giveAsk, useGiveSupport } from '../net/give';
import type { MenuItem } from '../layout/Menu';
import { mergeHandlers } from '../layout/ContextMenu';
import { getLanguage, t } from '../i18n';
import { forgetWords } from '../net/forget';
import type { Refusal } from '../net/errorText';
import { resumeReasonKey } from '../net/directory';
import { interruptedNow, agentKind, endedWithError, machineKey, sharesName, type AgentTileModel, type ResumeAction } from '../model';
import { familyOrder, type HelperRow } from '../net/helperFamilies';
import { AgentFamilies } from './AgentFamilies';
import { useAgentListFocus } from './useAgentListFocus';
import { kindWords, visible, type MachineModel } from '../net/view';
import { ago, agoShort } from '../net/time';
import { Icon } from './Icon';
import { CloseAgentMenu, CloseConfirm } from './CloseAgent';
import { FinishedMark } from './FinishedMark';
import { showsUnread } from './UnreadChip';
import { AgentAvatar, Button, FilterField, RoleBadge, StatusMark } from './kit';
import { useAgentRoles } from './useAgentRole';
import { leaderFirst } from '../net/team';
import { GroupByControl, groupTitle } from './GroupByControl';
import { ExplorerRows } from './ExplorerRows';
import { HoldSight } from './sightKeeper';
import { MiddleEllipsis } from './MiddleEllipsis';
import { ProjectChip, ProjectColourMenu, ProjectFolder } from './ProjectMark';
import { assignProjectColours, useProjectColourOf } from '../net/projectColour';
import { toggleFolded, useFoldedGroups } from '../net/foldedGroups';
import { toggleHelperFold, useHelperFolds } from '../net/helperFolds';
import { modelWords } from './ModelChip';
import { cleanAgentName, MAX_AGENT_NAME, setAgentName } from '../net/agentNames';
import { agentKindOf, groupFleet, workingCounts, projectKeyOf, sharedAcross, sortByUrgency, type GroupBy, type ProjectSpread } from '../net/fleet';
import { foldProjectId as foldStoredProjectId } from '../net/projectIds';
import { isProjectRemoved, useProjectList } from '../net/projectList';
import { sidebarProjects, type SidebarProject } from '../net/sidebarProjects';
import { AddProjectDialog, ProjectMenu, projectRowActions, useProjectAdding, useProjectRemoval } from './SidebarProjects';
import { useCommands } from '../keys/registry';
import { ProjectPlus, ProjectStartNotes, startMenuItems, useProjectStarterOfWindow } from './ProjectStart';
import { agentNumberLabels, matchesAgentNumber, numberAlone } from '../net/agentNumber';
import { AgentNumber } from './AgentNumber';
import { saveFixedOrder, useFixedOrder } from '../net/fleetPrefs';
import { titleProps, TitleMark } from './GroupTitle';
import { kindColours, titleLook, useGroupTitles } from '../net/groupTitles';
import { assignMachineColours, knownMachineIds, useMachineColours } from '../net/machineColour';
import { showsNoAsk } from './NoAskBadge';
import { CardFace, CardNoAsk, cardEdge, useCardWork } from './CardFace';
import { cardLineCount, cardViews, layoutOf, presets, showsEnd, useCardLook, useCards, type Layout } from './cardLayouts';
import { useCardSessions } from './CardSession';
import { GroupTabs, ProjectPicker } from './AgentListHead';
import { shownState } from './StateBadge';
import { onFontsLoaded } from '../design/fontsLoaded';
import { figureShortWords, figureTitle, staleResources } from '../net/agentResources';
import './agentTree.css';
import { AgentFace } from './agentFaces';
import { ViewMenu } from './ViewMenu';
import { drawsOwnDesign, rowView, tileColumns, useListView, useWorkingDetail } from '../net/listView';
import { TableHead, TableRows } from './AgentTable';

const LARGE_FLEET = 120;
/** How many tiles stand side by side in `viewport` as wide as it is now; 1 while the list shows no tiles. */
function useTileColumns(viewport: HTMLElement | null, on: boolean): number {
  const [columns, setColumns] = useState(2);
  useLayoutEffect(() => {
    if (!on || !viewport) return;
    const measure = () => setColumns(tileColumns(viewport.clientWidth, matchMedia?.('(hover: none)').matches ?? false));
    measure();
    if (typeof ResizeObserver !== 'function') return;
    const seen = new ResizeObserver(measure);
    seen.observe(viewport);
    return () => seen.disconnect();
  }, [viewport, on]);
  return on ? columns : 1;
}
/** Detailed draws the board task in hand: the board is read only then. */
const TASK_LINE: Layout = { ...presets.board!, lines: [['task']] };

// A group's head counts what needs you and what works, so a folded group still says it (with the project's spread, `×N`, when it is open
// on several machines). t-4238: where all the counts and the name's floor (data-group-name's min-width) do not both fit in the head, the
// counts fold into one: what needs you, with its shape, else how many agents. Their words are the tooltip and a screen reader's. The head
// is measured when its size or its counts' changes (one observer per group head, not per agent); unmeasured (no layout yet) it shows all
// the counts.
// Open (t-15767), the agents below say who works, so the head has what needs you, which may be scrolled away, and how many there are, unless
// that is one or all of them need you.
function GroupCounts({ list, spread: sp, open, total = true }: { list: readonly AgentTileModel[]; spread?: ProjectSpread; open?: boolean; /** Whether the number of agents stands with them. */ total?: boolean }) {
  const live = list.filter((a) => !a.closed);
  const needs = live.filter((a) => a.state === 'needs-you').length;
  const { working, away } = workingCounts(live);
  const shared = sharedAcross(sp) ? sp : undefined;
  // Agents on more than one machine have changes in it: a neutral mark, its words in the head's tooltip (round 3 close audit, gap 9).
  const changing = sp && sp.changing >= 2 ? t('fleet-project-changing', { count: sp.changing }) : '';
  const words = [t('ide-status-agents', { count: live.length }), needs > 0 ? t('ide-status-needs', { count: needs }) : '',
    working > 0 ? t('shell-status-working', { count: working }) : '',
    away > 0 ? t('count-away', { count: away }) : '',
    shared ? `${t('fleet-same-project', { count: shared.machines.length })}. ${t('fleet-same-project-on', { machines: shared.machines.map(visible).join(', ') })}` : '',
    changing]
    .filter(Boolean).join(' · ');
  const ref = useRef<HTMLSpanElement>(null);
  const [fold, setFold] = useState(false);
  useLayoutEffect(() => {
    const counts = ref.current;
    const head = counts?.parentElement;
    if (!counts || !head) return;
    const measure = () => {
      const wide = counts.querySelector<HTMLElement>('[data-group-counts-wide]');
      const name = head.querySelector<HTMLElement>('[data-group-name]');
      if (!wide || !name || head.clientWidth === 0) return; // not laid out
      const style = getComputedStyle(head);
      const gap = parseFloat(style.columnGap) || 0;
      let room = head.clientWidth - (parseFloat(style.paddingInlineStart) || 0) - (parseFloat(style.paddingInlineEnd) || 0) - gap;
      for (const child of head.children) {
        if (child === counts || child === name || getComputedStyle(child).position === 'absolute') continue; // a screen reader's words take no room
        // The offline time gives way last, after the counts: it counts with the width its words need, not with what is left for it.
        room -= ((child as HTMLElement).dataset.lastSeen === undefined ? child : child.lastElementChild ?? child).getBoundingClientRect().width + gap;
      }
      // Its floor reads `56px`, or `min(56px, max(…))` with what very large text leaves it: the first number is the floor either way.
      const floor = parseFloat(getComputedStyle(name).minWidth.replace(/^\D+/, '')) || 0;
      setFold(wide.scrollWidth + floor > room + 0.5);
    };
    measure();
    // A font that arrives late (the window's own Inter after a wider fallback) changes what the counts and the name need, not the head's
    // box, so the head's resize never fires: measure again when fonts finish loading, or the head stays folded with room to spare.
    const stopFonts = onFontsLoaded(measure);
    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(measure) : undefined;
    observer?.observe(head);
    // The counts can grow while the head keeps its box: then only their own size says so (t-13658). The icons beside them have one size.
    observer?.observe(counts);
    // And the name's: its floor (in `ch`) can settle a frame after the font's "loaded", when a transition holds the old one for that frame;
    // neither the head nor the counts change their box then, and the counts stayed wide for good.
    const named = head.querySelector('[data-group-name]');
    if (named) observer?.observe(named);
    return () => { stopFonts(); observer?.disconnect(); };
  }, [words, open]);
  return <span ref={ref} className="flex flex-none items-center text-xs font-normal text-ink" title={words} data-group-counts data-folded={fold ? 'true' : undefined}>
    <span className="sr-only">{words}</span>
    {/* Folded, all the counts stay drawn out of sight (no room, no pointer) so the head can tell when they fit again. */}
    <span aria-hidden className={`items-center gap-1.5 ${fold ? 'pointer-events-none invisible absolute end-0 top-0 flex w-0 overflow-hidden' : 'flex'}`} data-group-counts-wide>
      {shared && <ProjectChip spread={shared} compact />}
      {changing && <span className="inline-flex flex-none" data-project-changing><Icon name="warn" className="size-3.5" /></span>}
      {needs > 0 && <span className="inline-flex flex-none items-center gap-0.5"><StatusMark state="needs-you" />{needs}</span>}
      {!open && working > 0 && <span className="inline-flex flex-none items-center gap-0.5"><StatusMark state="working" />{working}</span>}
      {total && (!open || (live.length !== 1 && live.length !== needs)) && <span className="flex-none">{live.length}</span>}
    </span>
    {fold && <span aria-hidden className="inline-flex items-center gap-0.5" data-group-counts-one>
      {needs > 0 ? <><StatusMark state="needs-you" />{needs}</> : total && live.length}
    </span>}
  </span>;
}
const agentId = (agent: AgentTileModel) => agent.id;
/** Where an agent's card is in the list: the Needs you section, or its group. */
type CardPlace = 'waiting' | 'list';

// The left panel: machine → folder → agent, like a file explorer. Opening an agent puts it in a tab.
export function Explorer({ sheet, doingOf, by, onBy, spread, fleet, machines, open, current, projects, project, onProject, onToggle, onStart, onCollapse, onDismiss, everyone, forgetError, onResume, resuming, resumeError, watching, guest, embedded, stale, addOpen: addOpenProp, onAddOpen }: {
  /** Controlled open state for the single AddProjectDialog when the shell's side head also opens it (t-17932). */
  addOpen?: boolean;
  onAddOpen?: (open: boolean) => void;
  /** t-5483: the window's link is not live, so an agent's state is as last known: its row says the state alone, with no age. */
  stale?: boolean;
  // How the list is grouped (one choice with the fleet console) and where each project is open (net/fleet.ts `projectSpread`).
  by: GroupBy;
  onBy: (by: GroupBy) => void;
  spread: ReadonlyMap<string, ProjectSpread>;
  fleet: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  open: readonly string[];
  current?: string;
  projects: readonly (readonly [string, { name: string; machines: ReadonlySet<string>; agents?: number }])[];
  project: string;
  onProject: (id: string) => void;
  onToggle: (id: string) => void;
  onStart?: (machine?: string) => void;
  onCollapse: () => void;
  onDismiss: (ids: string[]) => void;
  // Removing a closed agent here asks the hub to forget it for every client (ADR-0053), not only this browser.
  everyone?: boolean;
  forgetError?: string | Refusal;
  // ADR-0060: agents that were running when their machine stopped are listed under it with Resume (or Start again).
  onResume?: (agent: AgentTileModel, action: ResumeAction) => void;
  resuming?: string;
  resumeError?: { id: string; code: string };
  // ADR-0106: a viewer's window watches: no Start button, and the empty list does not ask them to start one.
  watching?: boolean;
  // t-19136 F1: not the owner's window (as Home's `guest`): an empty list says that no project is given to them, not that no machine is connected.
  guest?: boolean;
  // t-3703: drawn in the window shell's second area, which has its own title, Start button and grouping tabs.
  embedded?: boolean;
  /** The phone's list: an agent's More opens its actions as a bottom sheet over the list, not by turning the card (docs/ux/agent-cards.md). */
  sheet?: boolean;
  // What an agent is doing, for line two of its card: what it asks you, the board task it holds, or what it is doing now (ADR-0161).
  doingOf?: (agent: AgentTileModel) => string | undefined;
}) {
  const fixedOrder = useFixedOrder();
  const [filter, setFilter] = useState('');
  // t-2346: each agent's number after its name, with its machine where two shown agents share one.
  const numbers = useMemo(() => agentNumberLabels(fleet), [fleet]);
  const roles = useAgentRoles();
  const listFocus = useAgentListFocus(fleet);
  const [designFor, setDesignFor] = useState<string>();
  const cards = useCards();
  const look = useCardLook();
  const listView = useListView(cards);
  const workingDetail = useWorkingDetail();
  const { viewOf, ownOf, layouts } = useMemo(() => cardViews(cards, look), [cards, look]);
  const work = useCardWork(...layouts, listView === 'detail' || listView === 'table' || (workingDetail && (listView === 'line' || listView === 'card')) ? TASK_LINE : undefined);
  const sessionFor = useCardSessions();
  const machineOf = useMemo(() => new Map(machines.map(m => [m.id, m])), [machines]);
  const [viewport, setViewport] = useState<HTMLElement | null>(null);
  const windowed = fleet.length >= LARGE_FLEET && typeof IntersectionObserver === 'function' && typeof ResizeObserver === 'function';
  const columns = useTileColumns(viewport, listView === 'tiles');
  const foldedKeys = useFoldedGroups();
  const helperFolds = useHelperFolds();
  // A search opens every group, so a fold kept from another day hides no result; what is folded during it is its own and goes with it.
  const searching = filter.trim() !== '';
  const [searchFolds, setSearchFolds] = useState<readonly string[]>([]);
  useEffect(() => { if (!searching) setSearchFolds([]); }, [searching]);
  const folded = useMemo(() => new Set(searching ? searchFolds : [...foldedKeys, ...helperFolds]), [searching, searchFolds, foldedKeys, helperFolds]);
  // Family order is made before the table holds its rows under a pointer or a keyboard reading.
  const tableOrder = useMemo(() => (rows: AgentTileModel[], sort: { by: string }) => sort.by === 'agent'
    ? familyOrder(rows).map(row => row.agent) : rows, []);
  const fold = (key: string) => (searching ? setSearchFolds((cur) => (cur.includes(key) ? cur.filter((k) => k !== key) : [...cur, key])) : key.startsWith('~helper:') ? toggleHelperFold(key) : toggleFolded(key));
  // t-571: a project's colour, the same function for the folder rows, the Project headings and an agent's header.
  const projectColour = useProjectColourOf(fleet);
  // How this grouping's heads look, and the colour a head takes as a card (net/groupTitles.ts). One project alone has a colour here too.
  const titles = useGroupTitles();
  const headLook = titleLook(titles, by);
  const carded = headLook !== 'classic';
  const machineColours = useMachineColours();
  const headColours = useMemo(() => by === 'machine' ? assignMachineColours(knownMachineIds(machines, fleet), machineColours)
    : by === 'kind' ? kindColours(fleet.map(agentKindOf), titles) : undefined, [by, machines, fleet, machineColours, titles]);
  const headOf = (key: string) => {
    if (by === 'state') return titleProps(headLook, titles.stateColours[key] ?? (key === 'failed' ? 'var(--danger)' : `var(--state-${key})`));
    const colour = by === 'project' ? key && (projectColour(key) ?? assignProjectColours([key]).get(key)) : headColours?.get(key);
    return titleProps(headLook, colour || undefined);
  };
  // Naming an agent (net/agentNames.ts): the card being named, kept here by id so a fleet update or a windowed row does not lose it,
  // and by its place, since in the old frame an agent that needs you is listed twice (in Needs you and in its group) and only the card
  // whose pencil was pressed becomes the field.
  const [naming, setNaming] = useState<{ id: string; place: CardPlace } | undefined>();
  const namingDraft = useRef<{ id: string; place: CardPlace; value: string; start: number | null; end: number | null; first: boolean; focused: boolean } | undefined>(undefined);
  const namingDone = useRef(false);
  useEffect(() => {
    if (naming !== undefined && !fleet.some((a) => !a.closed && a.id === naming.id)) { namingDraft.current = undefined; setNaming(undefined); }
  }, [fleet, naming]);
  const startNaming = (id: string, place: CardPlace) => {
    namingDone.current = false;
    namingDraft.current = { id, place, value: fleet.find(a => a.id === id)?.name ?? '', start: null, end: null, first: true, focused: false };
    setNaming({ id, place });
  };
  const namingRef = useMemo(() => {
    let previous: HTMLInputElement | null = null;
    return (node: HTMLInputElement | null) => {
      const draft = namingDraft.current;
      if (!draft || !naming || draft.id !== naming.id || draft.place !== naming.place) { previous = node; return; }
      if (!node && previous) {
        draft.value = previous.value; draft.start = previous.selectionStart; draft.end = previous.selectionEnd; draft.focused = document.activeElement === previous;
      }
      previous = node;
      if (!node) return;
      node.value = draft.value;
      if (draft.first) { draft.first = false; node.focus(); node.select(); }
      else if (draft.focused) { node.focus(); if (draft.start !== null) node.setSelectionRange(draft.start, draft.end); }
    };
  }, [naming?.id, naming?.place]);
  const agentMenu = useAgentMenu('row');
  const agentPanel = useAgentPanel('row');
  // The card turned to its back (More): one at a time, by id and place as naming is, and closed when its agent goes.
  const [more, setMore] = useState<{ id: string; place: CardPlace } | undefined>();
  useEffect(() => {
    if (more !== undefined && !fleet.some((a) => !a.closed && a.id === more.id)) setMore(undefined);
  }, [fleet, more]);
  useLayoutEffect(() => {
    if (more && viewport && ![...viewport.querySelectorAll<HTMLElement>('[data-agent-entry]')].some(entry => entry.dataset.agentEntry === more.id && entry.dataset.agentPlace === more.place)) setMore(undefined);
  });
  // The back holds the menu's items and what the hover ⋯ holds besides: this agent's card design and a session's title, before Close agent.
  const backItems = (a: AgentTileModel, place: CardPlace, sessionAction: MenuItem | undefined): MenuItem[] => {
    const own = agentPanel(a, () => startNaming(a.id, place));
    const more: MenuItem[] = [
      ...(sessionAction?.run ? [sessionAction] : []),
      ...(a.closed ? [] : [{ label: t('cards-row-design'), icon: 'idCard' as const, run: () => setDesignFor(a.id) }]),
    ];
    return [...own.filter(item => !item.danger), ...more, ...own.filter(item => item.danger)];
  };
  // Give a task, from the card's back: this agent's own project's open tasks, each opening the ordinary Give dialog at its confirmation.
  const giveApi = useContext(GiveContext);
  useGiveSupport();
  const giveItems = (a: AgentTileModel, place: CardPlace): MenuItem[] | undefined => {
    if (a.closed || !giveApi?.tasksFor) return undefined;
    const tasks = giveApi.tasksFor(a);
    return tasks.length ? giveMenu(tasks, task => { lessOf(a, place, false); giveAsk.ask(task); }) : undefined;
  };
  const isMore = (id: string, place: CardPlace) => more?.id === id && more.place === place;
  const lessOf = (a: AgentTileModel, place: CardPlace, focus: boolean) => {
    setMore(undefined);
    if (focus) requestAnimationFrame(() => [...(viewport?.querySelectorAll<HTMLElement>('[data-agent-more]') ?? [])]
      .find((el) => el.dataset.agentMore === a.id && !!el.closest('[data-needs-you]') === (place === 'waiting'))?.focus());
  };
  const isNaming = (id: string, place: CardPlace) => naming?.id === id && naming.place === place;
  const endNaming = (a: AgentTileModel, place: CardPlace, value: string | undefined) => {
    if (namingDone.current) return; // Enter or Escape already ended it; the blur that follows does nothing
    namingDone.current = true;
    namingDraft.current = undefined;
    // A name left as it was is not the person's own: the automatic name stays automatic.
    if (value !== undefined && cleanAgentName(value) !== a.name) setAgentName(a.id, value);
    setNaming(undefined);
    requestAnimationFrame(() => [...(viewport?.querySelectorAll<HTMLElement>('[data-agent-row]') ?? [])]
      .find((el) => el.dataset.agentRow === a.id && !!el.closest('[data-needs-you]') === (place === 'waiting'))?.focus());
  };
  const cardLines = listView === 'design' ? cardLineCount(layoutOf(cards, undefined, look)) : undefined;
  const rowWindow = { viewport, current, windowed, look: `${listView}/${cardLines ?? ''}/${columns}`, retained: listFocus.retained, kept: [more?.id, naming?.id].filter((id): id is string => !!id) };
  const tileWindow = { ...rowWindow, columns };
  const tree = useMemo(() => {
    const q = searchFold(filter.trim());
    const groups = new Map<string, Map<string, AgentTileModel[]>>();
    for (const m of machines) if (!q) groups.set(m.id, new Map());
    for (const a of fleet) {
      if (a.closed && a.interrupted && !groups.has(machineKey(a))) groups.set(machineKey(a), new Map());
      if (a.closed) continue;
      if (q && ![a.name, a.id, a.machine, machineKey(a), a.project ?? '', a.workspace, a.branch ?? ''].some(x => searchFold(x).includes(q)) && !matchesAgentNumber(a.id, q)) continue;
      const folders = groups.get(machineKey(a)) ?? new Map<string, AgentTileModel[]>();
      const key = a.projectId ?? a.project ?? a.workspace;
      folders.set(key, [...(folders.get(key) ?? []), a]);
      groups.set(machineKey(a), folders);
    }
    return groups;
  }, [fleet, machines, filter]);
  // Closed agents wait in their own section until the owner clears them.
  const closed = useMemo(() => {
    const q = searchFold(filter.trim());
    return fleet.filter((a) => a.closed && !interruptedNow(a) && (!q || [a.name, a.machine, a.project ?? '', a.workspace].some((x) => searchFold(x).includes(q)) || matchesAgentNumber(a.id, q)))
      .sort((a, b) => (b.endedMs ?? 0) - (a.endedMs ?? 0));
  }, [fleet, filter]);
  // ADR-0060: per machine, the agents its restart interrupted (shown under it, not with the closed ones).
  const interrupted = useMemo(() => {
    const q = searchFold(filter.trim());
    const by = new Map<string, AgentTileModel[]>();
    for (const a of fleet) {
      if (!interruptedNow(a)) continue;
      if (q && ![a.name, a.machine, a.project ?? '', a.workspace].some((x) => searchFold(x).includes(q)) && !matchesAgentNumber(a.id, q)) continue;
      by.set(machineKey(a), [...(by.get(machineKey(a)) ?? []), a]);
    }
    return by;
  }, [fleet, filter]);
  // Grouped by project, agent or state: flat groups of live agents, most urgent first; the machine moves into each row.
  const flat = useMemo(() => {
    if (by === 'machine' || by === 'project') return [];
    const q = searchFold(filter.trim());
    const live = fleet.filter((a) => (!a.closed || interruptedNow(a)) && (!q || [a.name, a.id, a.machine, machineKey(a), a.project ?? '', a.workspace, a.branch ?? ''].some((x) => searchFold(x).includes(q)) || matchesAgentNumber(a.id, q)));
    return groupFleet(sortByUrgency(live), [], by).filter(g => g.agents.length > 0);
  }, [fleet, filter, by]);
  // docs/ux/sidebar-projects.md (ADR-0157): grouped by project, the list is the person's projects (added, pinned) and every project an
  // agent runs in; a project they removed shows no row and its agents are listed under Other agents.
  const kept = useProjectList();
  // t-5494: the project picker offers no project the person removed from their list, unless it is the one chosen now.
  const pickable = useMemo(() => projects.filter(([id]) => id === project || !isProjectRemoved(kept, id)), [projects, project, kept]);
  const rows = useMemo(() => {
    if (by !== 'project') return undefined;
    return sidebarProjects(fleet.filter((a) => !a.closed || !!a.interrupted), kept, filter, fixedOrder);
  }, [fleet, kept, filter, by, fixedOrder]);
  const adding = useProjectAdding();
  // docs/ux/sidebar-projects.md: + and the menu's start entries on a project row, where this window may start agents.
  const starter = useProjectStarterOfWindow();
  const machinesNow = starter?.starting?.machines ?? machines;
  // `a` on a focused project row starts as its + does (`project.start-here`); the row in focus is read when the key comes.
  const focusedRow = () => {
    const key = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('[data-project-row]')?.dataset.projectRow;
    return key === undefined ? undefined : [...(rows?.pinned ?? []), ...(rows?.recent ?? [])].find((r) => r.key === key);
  };
  useCommands({
    'project.start-here': starter && !watching ? {
      run: () => { const row = focusedRow(); if (row) starter.plus(row); },
      get available() { const row = focusedRow(); return !!row && starter.planOf(row).act !== 'off'; },
    } : false,
  });
  const [localAddOpen, setLocalAddOpen] = useState(false);
  const addOpen = addOpenProp ?? localAddOpen;
  const setAddOpen = onAddOpen ?? setLocalAddOpen;
  const runningIn = (id: string) => {
    const key = foldStoredProjectId(id);
    return fleet.filter((a) => !a.closed && foldStoredProjectId(projectKeyOf(a)) === key).length;
  };
  const removal = useProjectRemoval(runningIn);
  const askRemove = removal.ask;
  // The Table has no groups: every agent the filter leaves, in one order, with the ones a restart stopped under them.
  const table = listView === 'table';
  const tableRows = useMemo(() => table ? [...tree.values()].flatMap((folders) => [...folders.values()].flat()) : [], [table, tree]);
  const tableStopped = useMemo(() => table ? [...interrupted.values()].flat() : [], [table, interrupted]);
  const now = Date.now();
  // ADR-0060: an agent its machine's restart interrupted, with Resume or Start again; shown in every grouping.
  const stoppedRow = (a: AgentTileModel) => <li key={a.id}>
                <div className="flex items-center">
                  <button type="button" className="ide-row min-w-0 flex-1" aria-current={current === a.id ? 'true' : undefined} aria-pressed={open.includes(a.id)} onClick={() => onToggle(a.id)} title={`${visible(a.machine)} · ${visible(a.workspace)}`}>
                    <span className="opacity-60"><AgentAvatar agentId={a.id} accent={a.accent} kind={agentKind(a)} size="s" /></span>
                    <span className="min-w-0 flex-1 truncate text-muted">{visible(a.name)}</span>
                    <AgentNumber label={numbers.get(a.id)} fit className="shrink-[999]" />
                    {/* It did not finish: it stopped with its machine (real-machine run 2026-12-03, RM-20). Neutral, as a stop is. */}
                    <StatusMark {...(a.interrupted?.stillRunning ? { state: 'unknown', label: t('interrupted-running') } : { state: 'idle', label: t('interrupted-state') })} />
                  </button>
                  {onResume && <button type="button" className="ide-chip resume-chip me-1 min-w-0 max-w-[50%] flex-none wrap-anywhere hover:text-ink" disabled={resuming === a.id} onClick={() => onResume(a, a.interrupted?.stillRunning ? 'stop' : a.interrupted?.resumable ? 'resume' : 'again')}>
                    {t(a.interrupted?.stillRunning ? 'action-stop-old' : a.interrupted?.resumable ? 'action-resume' : 'action-start-again')}
                  </button>}
                </div>
                {a.interrupted?.reasonKey && <p className="m-0 px-2 pb-1 text-xs text-muted wrap-anywhere" data-interruption-reason="">{t(a.interrupted.reasonKey)}</p>}
                {resumeError?.id === a.id && <p role="alert" className="m-0 px-2 pb-1 text-xs text-danger">{t(resumeReasonKey(resumeError.code))}</p>}
              </li>;
  // #945: a row keeps the agent's name readable, and the bolt of an agent that acts without asking whole.
  // The maintainer, 2026-12-03 (replacing "always one line" of 2026-11-27): an agent is a framed card of two lines, so it can say more.
  // Line one is who it is: the avatar (its colour and kind), the name (it keeps 40 %), "started by …"; the bolt, a finished mark and the
  // state's shape trail it. Line two is one plain fact (t-4238, UI round 3): what it asks you or is doing, else its state in words and for
  // how long; a plan-limit warning may follow it. Its branch, machine, model, shared folder and changed files are in the card's title, which
  // has every fact in words. Each line stays one line and is cut at its end. The card in front is an accent tint and ring, never a bar on its edge.
  // Naming: the pencil beside the card (on hover or focus, always on a touch screen) or F2 on the card turns its name into a field. Enter
  // or leaving the field keeps the name, Escape keeps the old one, an empty field gives back the automatic name.
  const agentRow = (a: AgentTileModel, depth: number, place: CardPlace = 'list', underMachine = false, helpers = 0, branch?: HelperRow) => {
    // t-15613: under its machine's head the row does not name the machine again.
    const number = underMachine ? numberAlone(numbers.get(a.id)) : numbers.get(a.id);
    const doing = doingOf?.(a);
    const machine = machineOf.get(machineKey(a));
    // A view draws its own face, and an agent given a design of its own keeps it in Card and Detailed; the designs for all agents and by
    // state are drawn when the person's own list is on.
    const own = listView === 'design' ? viewOf(a) : drawsOwnDesign(listView) ? ownOf(a) : undefined;
    const { layout, titles } = own ?? { layout: undefined, titles: false };
    const view = own ? 'design' : rowView(listView, workingDetail, a.state);
    const session = titles && !watching ? sessionFor(a, machine) : undefined;
    const gives = !sheet && isMore(a.id, place) ? giveItems(a, place) : undefined;
    const use = !a.closed ? a.resources : undefined;
    // The back: turned in place on the desktop list; on the phone (`sheet`) it is a bottom sheet over the list, whose row stays.
    const menu = <CloseAgentMenu agent={a} where="row" session={session?.action} onDesign={setDesignFor} />;
    const back = !sheet && isMore(a.id, place) ? <AgentBack restoreFocus={listFocus.restore} menu={menu} agent={a} id={`agent-back-${place}-${a.id}`} items={backItems(a, place, session?.action)}
      {...(a.state === 'needs-you' ? { request: visible(doing || t('state-needs-you')) } : {})}
      {...(gives ? { give: gives } : {})} {...(sheet ? { sheet: true } : {})}
      onLess={() => lessOf(a, place, true)} onGone={() => { if (!sheet) lessOf(a, place, false); }} onDone={() => lessOf(a, place, false)} /> : undefined;
    const familyKey = `~helper:${a.id}`;
    const helperWords = helpers > 0 ? t(folded.has(familyKey) ? 'helper-family-show' : 'helper-family-hide', { name: visible(a.name), count: helpers }) : undefined;
    const totalHelpers = branch?.total ?? helpers;
    const waitingHelpers = branch?.waiting ?? 0;
    const waitingWords = helpers > 0 && waitingHelpers > 0 && folded.has(familyKey) ? t('helper-family-waiting', { count: waitingHelpers }) : undefined;
    const familySummary = branch?.familyRoot && totalHelpers > 0 && <>
      <span>{t('helper-family-count', { count: totalHelpers })}</span>
      {helpers > 0 && <Icon name="chevron" className={`size-3 ${folded.has(familyKey) ? 'rtl:rotate-180' : 'rotate-90'}`} />}
      {waitingWords && <span className="helper-waiting ms-2">{waitingWords}</span>}
    </>;
    const ownParent = layout?.lines.some(line => line.includes('parent'));
    const speaksParent = a.parentName && !ownParent && ((depth > 0 && depth <= 3) || view === 'table');
    const orphanWords = (depth === 0 || depth > 3) && a.parentName && (view === 'tiles' || view === 'table' || (layout && !ownParent))
      ? t('helper-started-by', { name: visible(a.parentName) }) : undefined;
    return <li key={a.id} data-agent-entry={a.id} data-agent-place={place} data-wide={(back && !sheet) || isNaming(a.id, place) || undefined}
      data-helper={Math.min(3, depth) || undefined} data-helper-deep={depth > 3 || undefined} data-helper-capped={depth >= 3 || undefined} data-helper-family-row={depth > 0 || helpers > 0 || branch?.children || undefined} data-helper-next={branch?.more || undefined} aria-level={a.parentId || helpers ? depth + 1 : undefined}
      className="helper-row relative min-w-0" style={{ '--helper-depth': Math.min(3, depth) } as CSSProperties}>
    {branch?.continuations?.map((line, i) => <span key={i} aria-hidden="true" className="helper-continuation" style={{ '--helper-line': line } as CSSProperties} />)}
    {branch?.children && <span aria-hidden="true" className="helper-stem" />}
    <div className="group relative flex items-center">
    {back && !sheet ? back
    : isNaming(a.id, place) ? <div className="ide-row ide-card flex-1" data-agent-naming={a.id}>
      <StateAvatar agent={a} needsYou={a.state === 'needs-you'} say />
      <input ref={namingRef} type="text" defaultValue={namingDraft.current?.id === a.id ? namingDraft.current.value : a.name} maxLength={MAX_AGENT_NAME * 2} placeholder={visible(a.autoName ?? a.name)}
        aria-label={t('agent-rename-field', { name: visible(a.autoName ?? a.name) })} title={t('agent-rename-hint')}
        className="min-w-0 flex-1 rounded-xs px-1 py-0 text-[0.8125rem]"
        onFocus={(e) => e.currentTarget.select()}
        onChange={(event) => { if (namingDraft.current?.id === a.id) namingDraft.current.value = event.currentTarget.value; }}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.nativeEvent.isComposing && e.keyCode !== 229) { e.preventDefault(); endNaming(a, place, e.currentTarget.value); }
          else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); endNaming(a, place, undefined); }
        }}
        onBlur={(e) => endNaming(a, place, e.currentTarget.value)} />
    </div>
    : <button type="button" data-agent-row={a.id} data-frame={layout?.frame} data-fill={layout?.fill} data-logo={layout?.logo} data-state={a.state} data-view={view === 'design' ? undefined : view} style={cardEdge(a.accent)} className="ide-row ide-card @container min-w-0 flex-1 flex-nowrap overflow-hidden whitespace-nowrap" aria-current={current === a.id ? 'true' : undefined} aria-pressed={open.includes(a.id)} onClick={() => onToggle(a.id)} {...mergeHandlers(agentMenu(a, () => startNaming(a.id, place)), { onKeyDown: (e: ReactKeyboardEvent<HTMLElement>) => { if (e.key === 'F2') { e.preventDefault(); startNaming(a.id, place); } } })} title={`${visible(a.name)}${a.autoName ? ` (${visible(a.autoName)})` : ''} · ${t(`state-${a.state}`)}${a.since ? ` · ${agoShort(a.since, now)}` : ''}${doing ? ` · ${visible(doing)}` : ''} · ${visible(a.machine)} · ${visible(a.workspace)}${a.branch ? ` · ${visible(a.branch)}` : ''}${a.parentName ? ` · ${t('helper-started-by', { name: visible(a.parentName) })}` : ''}${a.shared ? ` · ${t('ide-shared')}` : ''}${showsNoAsk(a) ? ` · ${t('agent-does-not-ask')}` : ''}${modelWords(a) ? ` · ${modelWords(a)?.full}` : ''}${(a.filesChanged ?? 0) > 0 ? ` · ${t('changes-files', { count: a.filesChanged ?? 0 })}` : ''}`}>
      {layout ? <CardFace layout={layout} facts={{ agent: a, work: work?.get(a.id), machine, number, role: roles.get(a.id), doing, now, stale, title: session?.title }} /> :
        <AgentFace view={view} {...(view === 'detail' || view === 'table' ? { task: work?.get(a.id), machine: view === 'detail' && (underMachine || by === 'machine') ? undefined : a.machine } : {})} unread={showsUnread(a) ? a.unreadMessages : undefined} mail={sheet && showsUnread(a) ? t('agent-unread', { count: a.unreadMessages ?? 0 }) : undefined} agent={a} number={number} role={roles.get(a.id)} doing={doing} language={getLanguage()}
          age={a.since && !stale && !a.away ? agoShort(a.since, now) : undefined}
          figure={use && figureShortWords(use)} old={use && staleResources(use, now)}
          title={use && figureTitle(use, machine?.machine?.cpuCount ?? 0, now)} />}
      {speaksParent && <span className="sr-only" data-helper-started-by>{t('helper-started-by', { name: visible(a.parentName!) })}</span>}
    </button>}
    {/* Rename and Close agent: the target is this card's agent. Shown on hover, while the card or they have keyboard focus (t-4157: Tab goes
        card, Rename, ⋯) and while the ⋯ menu is open; always on a touch screen. Where they show only
        on hover or focus they take no room of the card (they lie over its end as a chip); on a touch screen they have room of their own.
        t-12193: lying over the card's end they would hide its acts-without-asking sign, which lasts for the agent's life when started so
        (T15), or until it switches back (t-12780). The chip draws that same sign first: a picture with the same tooltip on hover, not a control (aria-hidden, no Tab stop, a
        click does nothing; the card's own sign keeps the name). Where the chip has room of its own (a touch screen, the phone) the card's
        sign is not covered and the copy is not drawn. */}
    {!isNaming(a.id, place) && !(back && !sheet) && <span data-agent-actions className={`absolute inset-y-0 end-0 my-auto me-1 flex h-fit ${layout ? '' : '[@media(hover:hover)]:min-h-8'} flex-none items-center rounded-xs bg-surface-2 opacity-0 focus-within:opacity-100 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100 has-[[aria-expanded=true]]:opacity-100 [@media(hover:none)]:static [@media(hover:none)]:bg-transparent [@media(hover:none)]:opacity-100`}>
      <span aria-hidden data-no-ask-copy className="flex size-6 flex-none items-center justify-center empty:hidden [@media(hover:none)]:hidden"><CardNoAsk agent={a} /></span>
      <button type="button" className="ide-iconbtn size-6" data-agent-rename={a.id} onClick={() => startNaming(a.id, place)} aria-label={t('agent-rename', { name: visible(a.name) })} title={t('agent-rename-short')}><Icon name="pencil" className="size-3.5" /></button>
      {menu}
      <button type="button" className="ide-iconbtn size-6" data-agent-more={a.id} aria-expanded="false" aria-controls={`agent-back-${place}-${a.id}`} onClick={() => setMore({ id: a.id, place })}
        aria-label={t('agent-more-for', { name: visible(a.name) })} title={t('agent-more')}><Icon name="chevronDown" className="size-3.5" /></button>
    </span>}
    </div>
    {familySummary && (helpers > 0 ? <button type="button" className="helper-toggle" data-helper-toggle={a.id}
      aria-expanded={!folded.has(familyKey)} aria-label={[helperWords, waitingWords].filter(Boolean).join(' · ')} title={[helperWords, waitingWords].filter(Boolean).join(' · ')}
      onClick={event => { event.currentTarget.focus(); fold(familyKey); }}>{familySummary}</button>
      : <div className="helper-toggle" data-helper-summary={a.id}>{familySummary}</div>)}
    {orphanWords && <span data-helper-parent aria-hidden={!!speaksParent || (!layout && view === 'tiles') || undefined} className="helper-parent block truncate text-xs text-muted" title={orphanWords}>{orphanWords}</span>}
    {session?.notice && <p role="status" className="m-0 px-2 text-xs text-muted">{session.notice}</p>}
    <CloseConfirm agent={a} where="row" />
  </li>; };

  const showFamilies = (agents: readonly AgentTileModel[], underMachine = false, place: CardPlace = 'list', scope: GroupBy | 'all' = by, heldOrder = false, preserveOrder = false) => {
    return <AgentFamilies agents={agents} roles={roles} folded={folded} by={scope === 'all' ? undefined : scope}
      urgency={scope !== 'all' && (scope !== 'project' || !fixedOrder)} ordered={heldOrder} preserveOrder={preserveOrder} tiles={listView === 'tiles'} window={tileWindow}
      wide={id => (!sheet && isMore(id, place)) || isNaming(id, place)} renderRow={(row, helpers) => agentRow(row.agent, row.depth, place, underMachine, helpers, row)} />;
  };

  // The old frame's agents that need you, first and in every grouping but by state (which already puts them first): the decision the person owes.
  // In the window shell it is not repeated (t-4238): the rail's Needs you place and the status bar say it, and each such agent is first in
  // its group with its ask on its card; a folded group's head still counts it.
  const waiting = useMemo(() => by === 'state' || embedded || table ? [] : sortByUrgency(fleet.filter((a) => !a.closed && a.state === 'needs-you'
    && (!filter.trim() || [a.name, a.machine, a.project ?? '', a.workspace].some((x) => searchFold(x).includes(searchFold(filter.trim()))) || matchesAgentNumber(a.id, searchFold(filter.trim()))))), [by, embedded, table, fleet, filter]);
  const groupCounts = (list: readonly AgentTileModel[], open: boolean, sp?: ProjectSpread) => <GroupCounts list={list} open={open} spread={sp} />;
  // The group's line (agentTree.css) joins its agents: a group with one draws none.
  const treeOf = (count: number) => count > 1 ? { 'data-tree': '' } : {};
  // A group's name keeps 12 characters (its own length when shorter) before its counts fold (t-4238), and with very large text only what
  // the folded counts leave.
  const groupName = (title: string) => <span className="flex min-w-0 flex-1 items-baseline truncate" style={{ minWidth: `min(${Math.min(12, [...title].length)}ch, max(30%, 100% - 6.5rem))` }} data-group-name><MiddleEllipsis name={title} /></span>;
  // A group head's + and ⋯ take no room while hidden: they lie over the head's end on hover or focus, as an agent card's do; on a touch
  // screen, where they always show, they have room of their own.
  const groupActions = projectRowActions;

  const projectSection = (row: SidebarProject) => {
    const key = `~project:${row.key}`;
    const sp = spread.get(row.key);
    const colour = projectColour(row.key);
    const title = visible(row.name) || t('fleet-no-project');
    // The most urgent first: in the window shell no Needs you group above repeats them (t-4238).
    const active = row.agents.filter((a) => !a.closed);
    const stopped = row.agents.filter((a) => a.closed);
    return <section key={key} data-group={row.key} data-project-kept={row.kept ? 'true' : undefined} className="ide-group" {...treeOf(row.agents.length)} {...headOf(row.key)}>
      <div className="ide-group__head group relative flex items-center">
        <button type="button" className="ide-row min-w-0 flex-1 font-medium" aria-expanded={!folded.has(key)} onClick={() => fold(key)} data-project-row={row.key}
          // The context-menu key or Shift+F10 opens the row's ⋯ (docs/ux/sidebar-projects.md).
          onKeyDown={(e) => {
            if (e.key !== 'ContextMenu' && !(e.shiftKey && e.key === 'F10')) return;
            const more = e.currentTarget.parentElement?.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
            if (!more) return;
            e.preventDefault();
            more.click();
          }}>
          <Icon name="chevron" className={`size-3.5 text-muted transition-transform duration-150 ${folded.has(key) ? 'rtl:rotate-180' : 'rotate-90'}`} />
          {carded ? <TitleMark by="project" groupKey={row.key} /> : <ProjectFolder colour={colour} />}
          {groupName(title)}
          {groupCounts(row.agents, !folded.has(key), sp)}
        </button>
        <span className={groupActions} data-group-actions>
          {starter && !watching && <ProjectPlus row={row} starter={starter} machines={machinesNow} className="ide-iconbtn size-6 disabled:opacity-40" />}
          <ProjectMenu row={row} colour={colour} onRemove={() => askRemove(row)}
            start={starter && !watching ? () => startMenuItems(row, starter, machinesNow) : undefined}
            className="ide-iconbtn size-6" />
        </span>
      </div>
      {!folded.has(key) && <div className="ide-group__body">
        {starter && !watching && <ProjectStartNotes row={row} starter={starter} machines={machinesNow} />}
        {active.length === 0 && stopped.length === 0 && !starter?.pending.has(row.key) && <p className="m-0 px-2 py-1 text-xs text-muted" data-project-empty>{t('sidebar-no-agents')}</p>}
        {showFamilies(row.agents)}
        {stopped.length > 0 && <div role="group" aria-label={t('interrupted-section')}>
          <div className="px-2 pt-1.5 pb-0.5 text-xs text-muted" title={`${t('interrupted-section')}\n${t('interrupted-hint')}`}>{t('interrupted-section-short')}</div>
          <ExplorerRows {...rowWindow} items={stopped} idOf={agentId} renderRow={stoppedRow} />
        </div>}
      </div>}
    </section>;
  };
  const heading = (words: string, id: string) => <div className="px-2 pb-0.5 pt-2 text-xs text-muted" data-sidebar-heading={id}>{words}</div>;
  const canAdd = !!adding && !watching && by === 'project';
  // The phone's portal belongs to the list, not a row that a regroup can unmount.
  const phoneAgent = sheet && more ? fleet.find(a => !a.closed && a.id === more.id) : undefined;
  const phoneOwn = phoneAgent && (listView === 'design' ? viewOf(phoneAgent) : drawsOwnDesign(listView) ? ownOf(phoneAgent) : undefined);
  const phoneSession = phoneAgent && phoneOwn?.titles && !watching ? sessionFor(phoneAgent, machineOf.get(machineKey(phoneAgent))) : undefined;
  const phoneGive = phoneAgent && more ? giveItems(phoneAgent, more.place) : undefined;

  // Under 1024 px the list stacks above the panes (Console.tsx): there it keeps a height of its own (up to about a third of the window,
  // never less than its tools and a few rows) and its agents scroll inside it, so the panes' tab bar never slides over its rows (#1069).
  return <aside data-region="sidebar" onFocusCapture={listFocus.onFocusCapture} onBlurCapture={listFocus.onBlurCapture} className={embedded ? 'flex min-h-0 flex-1 flex-col text-ink' : 'flex min-h-0 flex-col border-sidebar-line bg-sidebar text-sidebar-ink max-lg:max-h-[max(35dvh,16rem)] max-lg:flex-none max-lg:border-b lg:border-e'} aria-label={t('console-agents')}>
    {!embedded && <div className="flex h-9 flex-none items-center gap-1 border-b border-line ps-3 pe-1">
      <h2 className="m-0 flex-1">{t(by === 'project' ? 'sidebar-projects-title' : 'console-agents')}</h2>
      {canAdd && <button type="button" className="ide-iconbtn" onClick={() => setAddOpen(true)} aria-label={t('project-add')} title={t('project-add')} data-project-add-open="header"><Icon name="folder" /></button>}
      {!watching && <button type="button" className="ide-iconbtn" disabled={!onStart} onClick={() => onStart?.()} aria-label={t('action-start-agent')} title={t('action-start-agent')}><Icon name="plus" /></button>}
      <button type="button" className="ide-iconbtn" onClick={onCollapse} aria-label={t('ide-hide-panel')} title={t('ide-hide-panel')}><Icon name="panelLeft" /></button>
    </div>}
    {/* The window shell (t-3977): the filter and the project on one row, then the tabs; the old frame keeps a row each and its select. */}
    <div className={embedded ? 'agent-list-head flex flex-none items-center gap-2' : 'flex flex-none items-center gap-2 p-2'}>
      <ViewMenu view={listView} cards={cards} by={by} fleet={fleet} current={current} designFor={designFor} closeDesign={() => setDesignFor(undefined)} factsOf={a => {
        const machine = machineOf.get(machineKey(a));
        return { agent: a, machine, number: numbers.get(a.id), role: roles.get(a.id), doing: doingOf?.(a), now, stale,
          title: !watching ? sessionFor(a, machine)?.title : undefined };
      }} />
      <FilterField value={filter} onChange={setFilter} label={t('filter-placeholder')} placeholder={t('filter-short')} className="flex-1" />
      {by === 'project' && <button type="button" className="ide-iconbtn flex-none aria-pressed:text-accent"
        title={t('sidebar-fixed-order')} aria-label={t('sidebar-fixed-order')} aria-pressed={fixedOrder}
        onClick={() => saveFixedOrder(!fixedOrder)}><Icon name="lock" /></button>}
      {embedded && pickable.length > 0 && <ProjectPicker projects={pickable} project={project} onProject={onProject} onAdd={adding && !watching ? () => setAddOpen(true) : undefined} />}
    </div>
    {embedded && !table && <GroupTabs by={by} onChange={onBy} />}
    {table && <div className="agent-table__sum" data-table-sum><span className="min-w-0 flex-1 truncate">{t('ide-status-agents', { count: tableRows.length })}</span><GroupCounts list={tableRows} total={false} /></div>}
    {table && <TableHead />}
    {!embedded && pickable.length > 0 && <label className="flex-none px-2 pb-2 text-xs text-muted"><span className="sr-only">{t('filter-project')}</span>
      <select value={project} onChange={e => onProject(e.target.value)} className="w-full rounded-xs py-1 text-[0.8125rem]"><option value="">{t('filter-all-projects')}</option>{pickable.map(([id, p]) => <option key={id} value={id}>{t('filter-project-machines', { name: visible(p.name), count: p.machines.size })}</option>)}</select>
    </label>}
    {!embedded && !table && <div className="@container flex-none px-2 pb-2"><GroupByControl by={by} onChange={onBy} /></div>}
    {/* The list scrolls only up and down (the maintainer, 2026-12-07: a sideways scrollbar under it in the window shell). Its rows cut
        their text (min-width 0 on every row, the offline time and Resume at most part of a row), and nothing wider can still scroll
        sideways. A classic scrollbar takes its room only while the list scrolls: a room kept always cut every row by its width
        (a helper's name below its floor, t-4097). */}
    <nav ref={setViewport} data-agent-count={fleet.length} data-list-view={listView} data-card-lines={cardLines} className="min-h-0 flex-1 overflow-y-auto overflow-x-hidden px-1 pt-1.5 pb-3 [--explorer-row-size:3.25rem] [@media(pointer:coarse)]:[--explorer-row-size:var(--tap)]">
      <HoldSight viewport={viewport} folded={folded} />
      {machines.length === 0 && fleet.length === 0 && <p className="muted px-3 py-2">{t(guest ? 'start-guest-none' : 'machines-empty')}</p>}
      {removal.line}
      {waiting.length > 0 && <section data-needs-you className="ide-group" aria-label={t('state-needs-you')}>
        <div className="ide-group__head flex items-center gap-2 px-2 py-1 font-medium"><StatusMark state="needs-you" /><span className="flex-1">{t('state-needs-you')}</span><span className="text-xs font-normal text-muted">{waiting.length}</span></div>
        <div className="ide-group__body">{showFamilies(waiting, false, 'waiting', 'state', true)}</div>
      </section>}
      {table && <TableRows agents={tableRows} work={work} order={tableOrder}>{(rows, sort, held) => sort.by === 'agent'
        ? showFamilies(rows, false, 'list', 'all', true, held)
        : <ExplorerRows {...rowWindow} items={rows} idOf={agentId} renderRow={a => agentRow(a, 0)} />}</TableRows>}
      {table && tableStopped.length > 0 && <div role="group" aria-label={t('interrupted-section')}>
        <div className="px-2 pt-1.5 pb-0.5 text-xs text-muted" title={`${t('interrupted-section')}\n${t('interrupted-hint')}`}>{t('interrupted-section-short')}</div>
        <ExplorerRows {...rowWindow} items={tableStopped} idOf={agentId} renderRow={stoppedRow} />
      </div>}
      {!table && <>
      {rows && rows.pinned.length > 0 && heading(t('sidebar-pinned'), 'pinned')}
      {rows?.pinned.map(projectSection)}
      {rows && rows.pinned.length > 0 && rows.recent.length > 0 && heading(t(fixedOrder ? 'sidebar-projects-title' : 'sidebar-recent'), 'recent')}
      {rows?.recent.map(projectSection)}
      {rows && rows.other.length > 0 && <section data-sidebar-other className="ide-group" aria-label={t('sidebar-other-agents')}>
        <div className="ide-group__head px-2 py-1 font-medium" data-sidebar-heading="other">{t('sidebar-other-agents')}</div>
        <div className="ide-group__body">
          {showFamilies(rows.other, false, 'list', 'all', true)}
          <ExplorerRows {...rowWindow} items={rows.other.filter((a) => a.closed)} idOf={agentId} renderRow={stoppedRow} />
        </div>
      </section>}
      {by !== 'machine' && flat.map((g) => {
        const key = `~${by}:${g.key}`;
        const sp = by === 'project' ? spread.get(g.key) : undefined;
        const title = groupTitle(g, by);
        const colour = by === 'project' ? projectColour(g.key) : undefined;
        return <section key={key} data-group={g.key} className="ide-group" {...treeOf(g.agents.length)} {...headOf(g.key)}>
          <div className="ide-group__head group relative flex items-center">
            <button type="button" className="ide-row min-w-0 flex-1 font-medium" aria-expanded={!folded.has(key)} onClick={() => fold(key)}>
              <Icon name="chevron" className={`size-3.5 text-muted transition-transform duration-150 ${folded.has(key) ? 'rtl:rotate-180' : 'rotate-90'}`} />
              {by === 'project' && !carded ? <ProjectFolder colour={colour} /> : <TitleMark by={by} groupKey={g.key} />}
              {groupName(title)}
              {groupCounts(g.agents, !folded.has(key), sp)}
            </button>
            {colour && <span className={groupActions} data-group-actions><ProjectColourMenu projectId={g.key} name={title} colour={colour} className="ide-iconbtn size-6" /></span>}
          </div>
          {!folded.has(key) && <div className="ide-group__body">
            {showFamilies(g.agents)}
            {g.agents.some((a) => a.closed) && <div role="group" aria-label={t('interrupted-section')}>
              <div className="px-2 pt-1.5 pb-0.5 text-xs text-muted" title={`${t('interrupted-section')}\n${t('interrupted-hint')}`}>{t('interrupted-section-short')}</div>
              <ExplorerRows {...rowWindow} items={g.agents.filter((a) => a.closed)} idOf={agentId} renderRow={stoppedRow} />
            </div>}
          </div>}
        </section>;
      })}
      {by === 'machine' && [...tree.entries()].map(([machine, folders]) => {
        const m = machines.find(x => x.id === machine) ?? machines.find(x => x.name === machine);
        const count = [...folders.values()].reduce((n, l) => n + l.length, 0);
        const stopped = interrupted.get(machine) ?? [];
        const closed = folded.has(machine);
        const name = m?.name ?? machine;
        // ADR-0070: an offline machine says when it was last heard from: "offline · 2 hr" on the row, the full words in its tooltip.
        const dot = <span aria-hidden className={`size-2 flex-none rounded-full ${m?.online ? 'bg-finished' : 'bg-unknown'}`} />;
        const seen = m && !m.online ? t('machine-last-seen', { when: ago(m.lastSeenMs, now) }) : undefined;
        const qualified = !!m && sharesName(m, machines);
        const nameTip = [visible(name), qualified && m ? visible(m.id) : '', seen ? `${t('machine-offline')} · ${seen}` : ''].filter(Boolean).join(' · ');
        return <section key={machine} data-machine-id={machine} data-online={m?.online ? 'true' : 'false'} className="ide-group" {...treeOf(count + stopped.length)} {...headOf(m?.id ?? machine)}>
          <div className="ide-group__head group relative flex items-center">
            <button type="button" className="ide-row min-w-0 flex-1 font-medium" aria-expanded={!closed} aria-label={t('ide-toggle-machine', { name: visible(name) })} title={seen ? `${t('machine-offline')} · ${seen}` : undefined} onClick={() => fold(machine)}>
              <Icon name="chevron" className={`size-3.5 text-muted transition-transform duration-150 ${closed ? 'rtl:rotate-180' : 'rotate-90'}`} />
              <TitleMark by="machine" groupKey={machine}>{carded && dot}</TitleMark>
              <span className="sr-only">{t(m?.online ? 'machine-online' : 'machine-offline')}</span>
              <span className="flex min-w-0 flex-1 items-baseline truncate" style={{ minWidth: `${Math.min(12, [...visible(name)].length)}ch` }} data-group-name><MiddleEllipsis name={visible(name)} title={nameTip} />{m && qualified && <code className="ms-1.5 text-xs font-normal text-muted">{visible(m.id)}</code>}</span>
              {/* Whole or not at all: where the name's floor and the folded counts leave no room for it, its words wrap out of the
                  one line shown. The dot and the row's tooltip still say it. */}
              {m && !m.online && <span className="flex h-4 min-w-0 flex-initial flex-wrap justify-end overflow-hidden text-xs font-normal text-muted" data-last-seen>
                <span className="h-4 w-px" /><span className="flex-none whitespace-nowrap">{t('explorer-offline-for', { when: agoShort(m.lastSeenMs, now) })}</span></span>}
              {!carded && dot}
              {(m?.online !== false || count > 0) && groupCounts([...folders.values()].flat(), !closed)}
            </button>
            {onStart && m?.online && <span className={groupActions} data-group-actions><button type="button" className="ide-iconbtn size-6" onClick={() => onStart(machine)} aria-label={t('ide-add-here', { machine: visible(name) })} title={t('ide-add-here', { machine: visible(name) })}><Icon name="plus" className="size-3.5" /></button></span>}
          </div>
          {!closed && (folders.size > 0 || stopped.length > 0) && <div className="ide-group__body">
          {[...folders.entries()].map(([folder, list]) => {
            const key = `~folder:${machine}:${folder}`;
            const shut = folded.has(key);
            const sp = list[0]?.projectId ? spread.get(foldProjectId(list[0].projectId)) : undefined;
            const title = visible(list[0]?.project || folder);
            return <div key={folder}>
              <button type="button" className="ide-row ide-tree-folder" data-tree-folder={folder} aria-expanded={!shut} onClick={() => fold(key)}>
                <span className="ide-tree-folder__mark"><ProjectFolder colour={projectColour(list[0]?.projectId)} />
                  <Icon name="chevron" className={`size-3.5 ${shut ? 'rtl:rotate-180' : 'rotate-90'}`} /></span>
                {groupName(title)}
                {shut ? groupCounts(list, false, sp) : sharedAcross(sp) && <ProjectChip spread={sp} compact />}
              </button>
              {!shut && showFamilies(list, true)}
            </div>;
          })}
          {stopped.length > 0 && <div role="group" aria-label={t('interrupted-section')}>
            <div className="px-2 pt-1.5 pb-0.5 text-xs text-muted" title={`${t('interrupted-section')}\n${t('interrupted-hint')}`}>{t('interrupted-section-short')}</div>
            <ExplorerRows {...rowWindow} items={stopped} idOf={agentId} renderRow={stoppedRow} />
          </div>}
          </div>}
        </section>;
      })}
      </>}
      {closed.length > 0 && <section className="ide-group" aria-label={t('closed-section')}>
        <div className="ide-group__head flex items-center">
          <button type="button" className="ide-row min-w-0 flex-1 font-medium" aria-expanded={!folded.has('~closed')} onClick={() => fold('~closed')}>
            <Icon name="chevron" className={`size-3.5 text-muted transition-transform duration-150 ${folded.has('~closed') ? 'rtl:rotate-180' : 'rotate-90'}`} />
            <span className="min-w-0 flex-1 truncate">{t('closed-section')}</span><span className="text-xs font-normal text-muted">{closed.length}</span>
          </button>
          <Button variant="ghost" size="sm" className="me-1" onClick={() => onDismiss(closed.map((a) => a.id))} aria-label={t('closed-clear')} title={everyone ? t('closed-clear-everyone') : undefined}>{t('closed-clear-short')}</Button>
        </div>
        {(forgetError || !folded.has('~closed')) && <div className="ide-group__body">
        {forgetError && <p role="alert" className="m-0 px-2 py-1 text-xs text-danger">{forgetWords(forgetError)}</p>}
        {!folded.has('~closed') && <ExplorerRows {...rowWindow} items={closed} idOf={agentId} renderRow={a => {
          const design = (listView === 'design' ? viewOf(a) : drawsOwnDesign(listView) ? ownOf(a) : undefined)?.layout;
          const layout = showsEnd(design) ? design : undefined;
          return <li key={a.id} className="group flex items-center">
            <button type="button" data-frame={layout?.frame} data-fill={layout?.fill} data-logo={layout?.logo} data-state={endedWithError(a) ? 'failed' : a.state} style={cardEdge(a.accent)}
              className={layout ? 'ide-row ide-card @container min-w-0 flex-1 flex-nowrap overflow-hidden whitespace-nowrap' : 'ide-row min-w-0 flex-1'} aria-current={current === a.id ? 'true' : undefined} aria-pressed={open.includes(a.id)} onClick={() => onToggle(a.id)} title={`${visible(a.machine)} · ${visible(a.workspace)}`}>
              {layout ? <CardFace layout={layout} facts={{ agent: a, machine: machineOf.get(machineKey(a)), number: numbers.get(a.id), role: roles.get(a.id), now, stale }} /> : <>
              <span className="opacity-60"><StateAvatar agent={a} say /></span>
              <span className="min-w-0 flex-1 truncate text-muted">{visible(a.name)}</span>
              <AgentNumber label={numbers.get(a.id)} fit className="shrink-[999]" />
              <span className="flex-none text-xs font-normal text-muted">{a.endedMs ? agoShort(a.endedMs, now) : ''}</span>
              </>}
            </button>
            <RestartClosed agent={a} compact />
            <button type="button" className="ide-iconbtn size-6 opacity-0 focus-visible:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100" onClick={() => onDismiss([a.id])} aria-label={t(everyone ? 'closed-forget' : 'closed-dismiss')} title={t(everyone ? 'closed-forget' : 'closed-dismiss')}><Icon name="close" className="size-3.5" /></button>
          </li>;
        }} />}
        </div>}
      </section>}
      {fleet.length > 0 && (table ? tableRows.length + tableStopped.length === 0 : by === 'machine' ? tree.size === 0 : rows ? rows.pinned.length + rows.recent.length + rows.other.length === 0 : flat.length === 0) && closed.length === 0 && <p className="muted px-3 py-2">{t('filter-none')}</p>}
      {fleet.length === 0 && machines.length > 0 && !(rows && rows.pinned.length + rows.recent.length > 0) && <p className="muted px-3 py-2">{t(watching ? 'fleet-watch-empty' : 'fleet-empty')}</p>}
    </nav>
    {phoneAgent && more && <AgentSheet key={`${more.place}:${phoneAgent.id}`} agent={phoneAgent} onClose={() => lessOf(phoneAgent, more.place, true)}>
      <AgentBack agent={phoneAgent} id={`agent-back-${more.place}-${phoneAgent.id}`} items={backItems(phoneAgent, more.place, phoneSession?.action)} sheet restoreFocus={listFocus.restore}
        {...(phoneAgent.state === 'needs-you' ? { request: visible(doingOf?.(phoneAgent) || t('state-needs-you')) } : {})}
        {...(phoneGive ? { give: phoneGive } : {})} onLess={() => lessOf(phoneAgent, more.place, true)}
        onGone={() => {}} onDone={() => lessOf(phoneAgent, more.place, false)} />
    </AgentSheet>}
    {canAdd && <div className="flex-none border-t border-line p-1 max-lg:hidden">
      <button type="button" className="ide-row text-muted hover:text-ink" onClick={() => setAddOpen(true)} data-project-add-open="foot"><Icon name="plus" className="size-3.5" />{t('project-add')}</button>
    </div>}
    {addOpen && adding && <AddProjectDialog adding={adding} guest={guest} onClose={() => setAddOpen(false)} />}
    {removal.dialog}
  </aside>;
}
