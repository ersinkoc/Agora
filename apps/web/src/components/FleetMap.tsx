import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import { sortFleet, type AgentTileModel } from '../model';
import { along, fleetMap, fromHub, mapLabels, mapProjects, route, taskSignals, type FleetMap as MapLayout, type MapGrouping, type MapLabel, type MapLabelMode, type MapPoint } from '../net/fleetMap';
import { SegmentedControl } from './kit/SegmentedControl';
import { RoleBadge, roleWords } from './kit/RoleBadge';
import { useAgentRoles } from './useAgentRole';
import type { AgentRoleV } from '../net/team';
import { BoardView } from '../shell/DeferredBoard';
import { shownState, StateBadge } from './StateBadge';
import { Icon } from './Icon';
import { TeamMap } from './TeamMap';
import type { BoardModel, MachineModel, MessageModel, ProjectLocation } from '../net/view';
import { boardKey, projectBoard, visible } from '../net/view';
import { contextMenu } from '../layout/ContextMenu';
import { useProjectColourOf } from '../net/projectColour';
import { isProjectRemoved, isQuietProject, pinProject, projectListEntry, putBackProject, runningInProject, useProjectList } from '../net/projectList';
import { projectColourItems } from './ProjectMark';
import { keepable, useProjectRemoval } from './SidebarProjects';
import { sameProject } from '../terminal/typingGrant';

/** How long a moving item takes, and how many move at once (the oldest arrives at once beyond that). */
const FLIGHT_MS = 1100;
const MAX_FLIGHTS = 20;

export function openedProjectBoard(
  visibleBoards: readonly BoardModel[],
  projectId: string | undefined,
): BoardModel | undefined {
  return projectId
    ? projectBoard(visibleBoards, projectId) ?? visibleBoards.find((board) => sameProject(board.projectId, projectId))
    : undefined;
}

interface Flight { key: string; path: MapPoint[]; start: number; words: string; card?: boolean }

const reduced = () => typeof window !== 'undefined' && !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
const messageKey = (m: MessageModel) => `${m.atMs}\u0000${m.fromId ?? m.from}\u0000${m.toId ?? m.to}\u0000${m.body.slice(0, 40)}`;

const GROUPING_KEY = 'agora.map.grouping';
const LABELS_KEY = 'agora.map.labels';
/** t-5807: what the map shows, the Fleet (the map below) or a project's Team. */
const TAB_KEY = 'agora.map.tab';
type MapTab = 'fleet' | 'team';
const NO_BOARDS: readonly BoardModel[] = [];
const NO_LOCATIONS: readonly ProjectLocation[] = [];

function preference<T extends string>(key: string, choices: readonly T[]): T | undefined {
  try { return choices.find((value) => localStorage.getItem(key) === value); } catch { return undefined; }
}

function remember(key: string, value: string) {
  try { localStorage.setItem(key, value); } catch { /* holds for this visit */ }
}

function fitMap(map: MapLayout, w: number, h: number) {
  const points = [map.hub, ...map.groups, ...map.agents];
  const xs = points.map((point) => point.x);
  const ys = points.map((point) => point.y);
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const narrow = w < 520;
  const scaleX = Math.min(Math.max(80, w - Math.min(196, w * (narrow ? 0.30 : 0.39))) / (right - left || 1), 1.15);
  const scaleY = Math.min(Math.max(70, h - 110) / (bottom - top || 1), narrow ? scaleX * 1.8 : 1.15);
  const x = Math.min(scaleX, scaleY);
  const y = narrow ? scaleY : x;
  return (point: MapPoint): MapPoint => ({
    x: w / 2 + (point.x - (right + left) / 2) * x,
    y: h / 2 + (point.y - (bottom + top) / 2) * y,
  });
}

function labelWidth(text: string, max: number) {
  return Math.min(max, 16 + Array.from(text).length * 8);
}

export function FleetMap({ machines, fleet, messages, boards = NO_BOARDS, locations = NO_LOCATIONS, onOpen, onNavigate }: {
  machines: readonly MachineModel[]; fleet: readonly AgentTileModel[]; messages: readonly MessageModel[];
  boards?: readonly BoardModel[]; locations?: readonly ProjectLocation[]; onOpen: (agentId: string) => void; onNavigate?: () => void;
}) {
  const roles = useAgentRoles();
  const list = useProjectList();
  const colourOf = useProjectColourOf(fleet);
  const removal = useProjectRemoval(runningInProject(fleet), 'm-0 mb-1.5');
  const [quietOpen, setQuietOpen] = useState(false);
  const [removedOpen, setRemovedOpen] = useState(false);
  const onlineNodes = useMemo(() => new Set(machines.filter((m) => m.online).map((m) => m.id)), [machines]);
  const allProjects = useMemo(() => mapProjects([
    ...boards.map((board) => ({ id: board.projectId, name: board.project })),
    ...locations.map((location) => ({ id: location.projectId, name: location.name })),
  ], fleet), [boards, fleet, locations]);
  const projects = useMemo(() => allProjects.filter((p) => !isProjectRemoved(list, p.id)), [allProjects, list]);
  const quietProjects = useMemo(() => projects.filter((p) => isQuietProject(p.id, fleet, boards, onlineNodes)), [projects, fleet, boards, onlineNodes]);
  const removedProjects = useMemo(() => allProjects.filter((p) => isProjectRemoved(list, p.id)), [allProjects, list]);
  const visibleBoards = useMemo(() => boards.filter((b) => !isProjectRemoved(list, b.projectId)), [boards, list]);
  const [chosen, setChosen] = useState(() => preference<MapGrouping>(GROUPING_KEY, ['machines', 'projects']));
  const [tab, setTab] = useState<MapTab>(() => preference<MapTab>(TAB_KEY, ['fleet', 'team']) ?? 'fleet');
  const grouping = chosen ?? (projects.length > 1 ? 'projects' : 'machines');
  const [labelMode, setLabelMode] = useState(() => preference<MapLabelMode>(LABELS_KEY, ['all', 'busiest', 'none']) ?? 'all');
  const [opened, setOpened] = useState<{ project: string; trigger: SVGElement }>();
  // t-5807: the Fleet (the map below) or a project's Team; offered where there is a board to have a team.
  const shown: MapTab = visibleBoards.length > 0 ? tab : 'fleet';
  const tabs = visibleBoards.length > 0 && <SegmentedControl<MapTab> label={t('map-tabs')} value={shown}
    items={[{ value: 'fleet', label: t('map-tab-fleet') }, { value: 'team', label: t('map-tab-team') }]}
    onChange={(next) => { setTab(next); remember(TAB_KEY, next); }} />;
  const [teamBoardOpen, setTeamBoard] = useState<{ board: BoardModel; trigger: HTMLElement }>();
  const board = openedProjectBoard(visibleBoards, opened?.project);
  const visibleFleet = useMemo(() => grouping === 'projects'
    ? fleet.map((a) => (a.projectId && isProjectRemoved(list, a.projectId) ? { ...a, projectId: undefined, project: undefined } : a))
    : fleet, [fleet, grouping, list]);
  const map = useMemo(() => fleetMap(machines, visibleFleet, grouping, projects), [machines, visibleFleet, grouping, projects]);
  const [flights, setFlights] = useState<Flight[]>([]);
  const [now, setNow] = useState(() => performance.now());
  const [flash, setFlash] = useState<string | undefined>();
  const seen = useRef<Set<string> | undefined>(undefined);
  const seenTasks = useRef<Set<string> | undefined>(undefined);
  // The pane's size in pixels: the picture is fitted to it, and text and marks keep the same size on screen whatever it is.
  // The map's box is unmounted while the Team tab shows and a new one mounts on the way back, so the size is watched on whichever
  // box is in the page (a callback ref), and a box that left the page (its size read as 0) never shrinks the picture.
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  // The text can resize independently of the pane, including during a font size transition.
  const rem = useRef<HTMLSpanElement>(null);
  const [labelScale, setLabelScale] = useState(1);
  const [size, setSize] = useState({ w: 600, h: 600 });
  useEffect(() => {
    if (!box || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(entries => {
      if (!box.isConnected) return;
      for (const { target, contentRect: { width, height } } of entries) {
        if (target === rem.current) setLabelScale(Math.max(1, width / 16));
        else if (target === box && width && height) setSize({ w: Math.max(120, width), h: Math.max(120, height) });
      }
    });
    ro.observe(box);
    if (rem.current) ro.observe(rem.current);
    return () => ro.disconnect();
  }, [box]);

  // New messages since the map opened become flights (the ones already there when it opened do not move).
  useEffect(() => {
    const keys = messages.map(messageKey);
    if (!seen.current) { seen.current = new Set(keys); return; }
    const fresh = messages.filter((m) => !seen.current?.has(messageKey(m)));
    for (const k of keys) seen.current.add(k);
    if (fresh.length === 0) return;
    if (reduced()) { setFlash(fresh[0]?.toId); return; }
    const at = performance.now();
    const add: Flight[] = [];
    for (const m of fresh) {
      const path = m.fromId && m.toId ? route(map, m.fromId, m.toId) : undefined;
      if (path) add.push({ key: messageKey(m), path, start: at, words: t('map-message', { from: visible(m.from), to: visible(m.to), text: visible(m.body).slice(0, 120) }) });
    }
    if (add.length) setFlights((f) => [...f, ...add].slice(-MAX_FLIGHTS));
  }, [messages, map]);

  // A task given to an agent and a handoff delivered to one, since the map opened, move as a card from the hub.
  const signals = useMemo(() => taskSignals(boards), [boards]);
  useEffect(() => {
    if (!seenTasks.current) { seenTasks.current = new Set(signals.map((s) => s.key)); return; }
    const fresh = signals.filter((s) => !seenTasks.current?.has(s.key));
    for (const s of fresh) seenTasks.current.add(s.key);
    if (fresh.length === 0) return;
    if (reduced()) { setFlash(map.agents.find((a) => a.id === fresh[0]?.to || a.id.endsWith(`/${fresh[0]?.to}`))?.id); return; }
    const at = performance.now();
    const add: Flight[] = [];
    for (const s of fresh) {
      const path = fromHub(map, s.to);
      if (path) add.push({ key: s.key, path, start: at, words: t('map-task', { text: visible(s.words).slice(0, 120) }), card: true });
    }
    if (add.length) setFlights((f) => [...f, ...add].slice(-MAX_FLIGHTS));
  }, [signals, map]);

  // The frame loop: only while something moves.
  useEffect(() => {
    if (flights.length === 0) return;
    let raf = 0;
    const tick = () => {
      const at = performance.now();
      setNow(at);
      setFlights((f) => {
        const left = f.filter((x) => at - x.start < FLIGHT_MS);
        return left.length === f.length ? f : left;
      });
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [flights.length]);

  useEffect(() => {
    if (!flash) return;
    const timer = window.setTimeout(() => setFlash(undefined), 900);
    return () => window.clearTimeout(timer);
  }, [flash]);

  const point = useMemo(() => fitMap(map, size.w, size.h), [map, size]);
  const hubName = t('map-hub');
  const otherName = t('map-other');
  const namesCount = t('map-label', { machines: machines.length, agents: map.agents.length });
  const { labels, hidden, names, unplaced } = useMemo(() => {
    const names = new Map(map.groups.map((group) => [group.id, visible(group.name) || otherName]));
    // SVG uses CSS pixels. Reserve space for the label's rem text before collision detection.
    const lineHeight = 24 * labelScale;
    const groupLabels = map.groups.map((group): MapLabel => ({
      ...point(group), w: (labelWidth(names.get(group.id) ?? '', 130) + 32) * labelScale, h: lineHeight,
      key: `group:${group.id}`, kind: 'group', direction: group.angle + Math.PI / 2,
    }));
    const agentLabels = map.agents.map((agent): MapLabel => ({
      ...point(agent), w: (labelWidth(grouping === 'projects'
        ? (agent.name.length >= agent.machineName.length ? visible(agent.name) : visible(agent.machineName))
        : visible(agent.name), 136) + (roles.has(agent.id) ? 22 : 0)) * labelScale,
      h: grouping === 'projects' ? 39 * labelScale : lineHeight, key: `agent:${agent.id}`, kind: 'agent',
      state: agent.state, direction: Math.atan2(agent.y, agent.x),
    }));
    const labels = mapLabels([
      { ...point(map.hub), w: labelWidth(hubName, 152) * labelScale, h: lineHeight, key: 'hub', kind: 'hub', direction: 0 },
      ...groupLabels, ...agentLabels,
    ], [
      { ...point(map.hub), w: 30, h: 30 },
      ...map.groups.map((group) => ({ ...point(group), w: 26, h: 26 })),
      ...map.agents.map((agent) => ({ ...point(agent), w: 22, h: 22 })),
    ], size.w, size.h, labelMode);
    const byKey = new Map(labels.map((label) => [label.key, label]));
    const hidden = new Map(map.groups.map((group) => [group.id, group.hidden]));
    if (labelMode !== 'none') for (const agent of map.agents) {
      if (!byKey.has(`agent:${agent.id}`)) hidden.set(agent.group, (hidden.get(agent.group) ?? 0) + 1);
    }
    const unplaced = new Map(map.groups.filter((group) => !byKey.has(`group:${group.id}`))
      .map((group, index) => [group.id, index + 1]));
    return { labels: byKey, hidden, names, unplaced };
  }, [grouping, hubName, labelMode, labelScale, map, otherName, point, roles, size]);
  // The graph changes with its data and dimensions. Animation updates only the flight markers.
  const scene = useMemo(() => <>
    <g aria-hidden="true">
      {map.edges.map((edge, index) => {
        const from = point(edge.from);
        const to = point(edge.to);
        return <line key={index} x1={from.x} y1={from.y} x2={to.x} y2={to.y}
          className={`fleet-map__edge fleet-map__edge--${edge.kind}${edge.dim ? ' fleet-map__edge--dim' : ''}`} />;
      })}
    </g>
    <g className="fleet-map__hub">
      <title>{hubName}</title>
      <circle cx={point(map.hub).x} cy={point(map.hub).y} r={15} />
      <Tag label={labels.get('hub')} name={hubName} />
    </g>
    {map.groups.map((group) => {
      const { x, y } = point(group);
      const name = names.get(group.id) ?? '';
      const count = hidden.get(group.id) ?? 0;
      const hosts = grouping === 'projects' ? [...new Set([
        ...locations.filter((location) => sameProject(location.projectId, group.id))
          .map((location) => visible(machines.find((machine) => machine.id === location.node)?.name ?? '')),
        ...map.agents.filter((agent) => agent.group === group.id).map((agent) => visible(agent.machineName)),
      ].filter(Boolean))] : [];
      const title = [
        group.online ? name : t('map-machine-offline', { name }),
        ...hosts, count > 0 ? t('map-labels-more-title', { count }) : '',
      ].filter(Boolean).join(' · ');
      const contents = <>
        <title>{title}</title>
        <rect x={x - 13} y={y - 13} width={26} height={26} rx={grouping === 'machines' ? 6 : 13} />
        <Tag label={labels.get(`group:${group.id}`)} name={name} count={count} />
        {unplaced.has(group.id) && <text x={x} y={y + 4} textAnchor="middle" aria-hidden="true">{unplaced.get(group.id)}</text>}
      </>;
      if (grouping === 'machines') return <a key={group.id} href={`#/machines/${encodeURIComponent(group.id)}`}
        className={`fleet-map__machine${group.online ? '' : ' fleet-map__machine--off'}`} aria-label={title} onClick={onNavigate}>{contents}</a>;
      const projectMenu = group.id && keepable(group.id) ? contextMenu(t('project-actions', { name }), () => {
        const pinned = !!projectListEntry(list, group.id)?.pinned;
        const colour = colourOf(group.id);
        return [
          { label: t(pinned ? 'project-unpin' : 'project-pin'), run: () => pinProject(group.id, !pinned, name) },
          ...(colour ? [{ label: t('project-colour-menu'), items: projectColourItems(group.id, name, colour) }] : []),
          { label: t('project-remove'), divider: true, run: () => removal.ask({ key: group.id, name }) },
        ];
      }) : {};
      return <g key={group.id} className="fleet-map__project" role="button" tabIndex={0} aria-label={title}
        data-map-project={group.id} {...projectMenu}
        onClick={(event) => setOpened({ project: group.id, trigger: event.currentTarget })}
        onKeyDown={(event) => {
          if (event.key !== 'Enter' && event.key !== ' ') return;
          event.preventDefault();
          setOpened({ project: group.id, trigger: event.currentTarget });
        }}>{contents}</g>;
    })}
    {map.agents.map((agent) => {
      const { x, y } = point(agent);
      const name = visible(agent.name);
      const state = shownState(agent).word ?? t(`state-${agent.state}`);
      const machine = grouping === 'projects' ? visible(agent.machineName) : undefined;
      // t-5806: its team role, as a letter on its label and in words for its name and tooltip.
      const role = roles.get(agent.id);
      const roleSaid = roleWords(role?.role, role?.away);
      return <g key={agent.id} className={`fleet-map__agent fleet-map__agent--${agent.state}${flash === agent.id ? ' fleet-map__agent--flash' : ''}`}
        role="button" tabIndex={0} aria-label={[t('map-agent', { name, state }), roleSaid, machine].filter(Boolean).join(' · ')}
        onClick={() => onOpen(agent.id)} onKeyDown={(event) => {
          if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onOpen(agent.id); }
        }}>
        <title>{[name, roleSaid, state, machine].filter(Boolean).join(' · ')}</title>
        <circle cx={x} cy={y} r={7} style={{ fill: agent.accent }} />
        <circle cx={x} cy={y} r={10.5} className="fleet-map__ring" />
        <Tag label={labels.get(`agent:${agent.id}`)} name={name} detail={machine} role={role} />
      </g>;
    })}
  </>, [roles, flash, grouping, hidden, hubName, labels, locations, machines, map, names, onNavigate, onOpen, point, unplaced]);
  const empty = machines.length === 0;
  return (
    <div className="fleet-map-frame">
      {shown === 'fleet' && (!empty || boards.length > 0) && <div className="fleet-map__tools">
        {tabs}
        {!empty && <>
        <SegmentedControl<MapGrouping> label={t('fleet-group-by')} value={grouping}
          items={[{ value: 'machines', label: t('shell-group-machines') }, { value: 'projects', label: t('shell-group-projects') }]}
          onChange={(next) => {
            if (next !== grouping) { setFlights([]); setFlash(undefined); }
            setChosen(next);
            remember(GROUPING_KEY, next);
          }} />
        <label className="fleet-map__labels">{t('office-labels')}
          <select value={labelMode} onChange={(event) => {
            const next = event.currentTarget.value as MapLabelMode;
            setLabelMode(next);
            remember(LABELS_KEY, next);
          }}>
            <option value="all">{t('office-labels-all')}</option>
            <option value="busiest">{t('map-labels-busiest')}</option>
            <option value="none">{t('office-labels-none')}</option>
          </select>
        </label>
        </>}
      </div>}
      {shown === 'team' ? <TeamMap fleet={fleet} machines={machines} boards={visibleBoards} onOpen={onOpen} lead={tabs}
        onBoard={(b, trigger) => setTeamBoard({ board: b, trigger })} /> : <>
      <div className={`fleet-map${empty ? ' fleet-map--empty' : ''}`} ref={setBox}>
        <span ref={rem} aria-hidden="true" className="pointer-events-none absolute invisible w-4" />
        {empty ? <p className="muted m-0">{t('machines-empty')}</p> :
          <svg aria-label={grouping === 'machines' ? namesCount : t('map-panel')} viewBox={`0 0 ${size.w} ${size.h}`} role="group">
            {scene}
            <g className="fleet-map__flights" aria-hidden="true">
              {flights.map((flight) => {
                const p = point(along(flight.path, (now - flight.start) / FLIGHT_MS));
                return flight.card
                  ? <rect key={flight.key} x={p.x - 6} y={p.y - 4.5} width={12} height={9} rx={1.5} className="fleet-map__card"><title>{flight.words}</title></rect>
                  : <circle key={flight.key} cx={p.x} cy={p.y} r={4.5} className="fleet-map__dot"><title>{flight.words}</title></circle>;
              })}
            </g>
          </svg>}
      </div>
      {!empty && (unplaced.size > 0 || !labels.has('hub')) && <div className="fleet-map__group-key">
        {!labels.has('hub') && <span>{hubName}</span>}
        {[...unplaced].map(([id, index]) => {
          const count = hidden.get(id) ?? 0;
          return <span key={id}>{index}. {names.get(id)} {count > 0 && t('map-labels-more', { count })}</span>;
        })}
      </div>}
      {!empty && <MapLegend />}
      {(quietProjects.length > 0 || removedProjects.length > 0 || removal.line) && (
        <div className="flex flex-wrap items-center gap-2 border-t border-edge bg-surface-1 px-3 py-1.5 text-xs" data-map-projects-bar="">
          {removal.line}
          {quietProjects.length > 0 && <>
            <button type="button" className="ide-chip" aria-expanded={quietOpen} data-map-quiet-toggle="" onClick={() => setQuietOpen((v) => !v)}>
              {t('shell-board-quiet')} ({quietProjects.length})
            </button>
            {quietOpen && quietProjects.map((p) => (
              <span key={p.id} className="inline-flex items-center gap-1 rounded-s border border-edge bg-surface-0 px-2 py-0.5" data-map-quiet={p.id}>
                <span className="truncate">{visible(p.name)}</span>
                <button type="button" className="ide-chip text-ink" onClick={() => removal.ask({ key: p.id, name: p.name })}>{t('project-remove')}</button>
              </span>
            ))}
          </>}
          {removedProjects.length > 0 && <>
            <button type="button" className="ide-chip" aria-expanded={removedOpen} data-map-removed-toggle="" onClick={() => setRemovedOpen((v) => !v)}>
              {t('shell-board-removed')} ({removedProjects.length})
            </button>
            {removedOpen && removedProjects.map((p) => (
              <span key={p.id} className="inline-flex items-center gap-1 rounded-s border border-edge bg-surface-0 px-2 py-0.5" data-map-removed={p.id}>
                <span className="truncate text-muted">{visible(p.name)}</span>
                <button type="button" className="ide-chip text-ink" onClick={() => putBackProject(p.id, p.name)}
                  aria-label={t('project-put-back-named', { name: visible(p.name) })}>{t('project-put-back')}</button>
              </span>
            ))}
          </>}
        </div>
      )}
      {removal.dialog}
      </>}
      {teamBoardOpen && <BoardView key={boardKey(teamBoardOpen.board)} board={teamBoardOpen.board} onClose={() => setTeamBoard(undefined)}
        returnFocus={teamBoardOpen.trigger} onNavigate={onNavigate} />}
      {opened && (board
        ? <BoardView key={boardKey(board)} board={board} onClose={() => setOpened(undefined)} returnFocus={opened.trigger} onNavigate={onNavigate} />
        : <ProjectAgents name={names.get(opened.project) ?? otherName} trigger={opened.trigger}
          agents={fleet.filter((agent) => !agent.closed && (opened.project === '' ? !agent.projectId : agent.projectId !== undefined && sameProject(agent.projectId, opened.project)))}
          onClose={() => setOpened(undefined)} onOpen={(id) => { setOpened(undefined); onOpen(id); }} />)}
    </div>
  );
}

function ProjectAgents({ name, agents, trigger, onClose, onOpen }: {
  name: string; agents: AgentTileModel[]; trigger: SVGElement; onClose: () => void; onOpen: (id: string) => void;
}) {
  const openingAgent = useRef(false);
  const roles = useAgentRoles();
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog" aria-describedby={undefined} onCloseAutoFocus={(event) => {
        event.preventDefault();
        if (!openingAgent.current && trigger.isConnected) trigger.focus();
      }}>
        <div className="col-span-2 flex min-w-0 items-center justify-between gap-3">
          <Dialog.Title className="kit-dialog__title truncate">{name}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn" aria-label={t('diff-close')}><Icon name="close" /></Dialog.Close>
        </div>
        <div className="col-span-2 grid gap-2">
          {agents.length === 0 && <p className="m-0 text-muted">{t('fleet-no-agents-here')}</p>}
          {sortFleet(agents).map((agent) => <button key={agent.id} type="button" className="kit-btn min-h-11 justify-between"
            onClick={() => { openingAgent.current = true; onOpen(agent.id); }}>
            <span className="flex min-w-0 items-center gap-1.5"><span className="min-w-0 truncate">{visible(agent.name)} · {visible(agent.machine)}</span>
              <RoleBadge {...roles.get(agent.id)} /></span>
            <StateBadge state={agent.state} />
          </button>)}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

function Tag({ label, name, detail, count = 0, role }: { label?: MapLabel; name: string; detail?: string; count?: number; role?: AgentRoleV }) {
  if (!label) return null;
  return <foreignObject x={label.x - label.w / 2} y={label.y - label.h / 2} width={label.w} height={label.h} aria-hidden="true">
    <div className="fleet-map__tag">
      <div>
        {label.kind === 'agent' && <i className="fleet-map__legend-ring" />}
        <span>{name}</span>
        <RoleBadge {...role} compact />
        {count > 0 && <small title={t('map-labels-more-title', { count })}>{t('map-labels-more', { count })}</small>}
      </div>
      {detail && <small className="fleet-map__tag-machine">{detail}</small>}
    </div>
  </foreignObject>;
}

function MapLegend() {
  return <div className="fleet-map__legend" aria-label={t('map-legend')} role="group">
    <span><i className="fleet-map__legend-line" aria-hidden="true" />{t('map-legend-line')}</span>
    <span><i className="fleet-map__legend-dot" aria-hidden="true" />{t('map-legend-message')}</span>
    {(['working', 'needs-you', 'idle', 'finished', 'unknown'] as const).map((state) => (
      <span key={state} className={`fleet-map__agent--${state}`}><i className="fleet-map__legend-ring" aria-hidden="true" />{t(`state-${state}`)}</span>
    ))}
  </div>;
}
