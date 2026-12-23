import { useContext, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react';
import { t } from '../i18n';
import { machineKey, type AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { teamBoard, teamKey } from '../net/team';
import { teamGraph, type TeamColumn, type TeamNode } from '../net/teamGraph';
import { teamEdges, type Box, type Edge } from '../net/teamEdges';
import type { BoardModel, MachineModel } from '../net/view';
import { projectBoard } from '../net/view';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import { Icon } from './Icon';
import { AgentAvatar, StatusPill, Pill, Toggle } from './kit';
import { TeamContext } from './ProjectTeam';
import { shownState } from './StateBadge';

// t-5807: the Map's Team tab. A project's hierarchy, top-down: the owner (a person), the leader, then one column per role with its
// members, and the project's agents with no role in their own column. The cards are real text (HTML); the lines between them are one SVG
// drawn under them from the cards' measured boxes. What is drawn comes from `teamGraph`, pure, so the same team gives the same picture.

const PROJECT_KEY = 'agora.map.team.project';
const RUNNING_KEY = 'agora.map.team.running';

export function teamMapProjects(boards: readonly BoardModel[]): { id: string; name: string }[] {
  const seen = new Map<string, { id: string; name: string }>();
  for (const b of boards) {
    const key = foldProjectId(b.projectId);
    if (!seen.has(key)) seen.set(key, { id: b.projectId, name: b.project });
  }
  return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name) || (a.id < b.id ? -1 : 1));
}

export function pickTeamMapProject(
  projects: readonly { id: string; name: string }[],
  chosen: string | undefined,
): string | undefined {
  return (chosen ? projects.find((p) => sameProject(p.id, chosen))?.id : undefined) ?? projects[0]?.id;
}

function stored(key: string): string | undefined {
  try { return localStorage.getItem(key) ?? undefined; } catch { return undefined; }
}
function store(key: string, value: string | undefined) {
  try { if (value === undefined) localStorage.removeItem(key); else localStorage.setItem(key, value); } catch { /* holds for this visit */ }
}

export interface TeamMapProps {
  fleet: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  boards: readonly BoardModel[];
  onOpen: (agentId: string) => void;
  /** The held task's chip opens the project's board; focus comes back to the chip. */
  onBoard?: (board: BoardModel, trigger: HTMLElement) => void;
  /** Slots for parts other changes bring: the leader's role badge (t-5806) and the context bar (t-5849). */
  badge?: (role: 'leader') => ReactNode;
  context?: (agent: AgentTileModel) => ReactNode;
  /** What goes first in the tools row: the Map's Machines / Team pair, so one row holds every control. */
  lead?: ReactNode;
}

export function TeamMap({ fleet, machines, boards, onOpen, onBoard, badge, context, lead }: TeamMapProps) {
  const source = useContext(TeamContext);
  // Only the owner's window may change a team (`send`), so it is the owner's: the top card says "You".
  const owner = !!source?.send && !source.away;
  const projects = useMemo(() => teamMapProjects(boards), [boards]);
  const [chosen, setChosen] = useState(() => stored(PROJECT_KEY));
  const projectId = pickTeamMapProject(projects, chosen);
  const [machine, setMachine] = useState<string>();
  const [runningOnly, setRunningOnly] = useState(() => stored(RUNNING_KEY) === '1');
  const runningId = useId();
  const board = projectId ? projectBoard(boards, projectId) ?? boards.find((b) => sameProject(b.projectId, projectId)) : undefined;
  const where = board ? teamBoard(board) : undefined;
  const team = where ? source?.teams?.get(teamKey(where.projectId, where.writer?.id)) : undefined;
  const graph = useMemo(() => projectId ? teamGraph({
    projectId, ...(team ? { team } : {}), agents: fleet, ...(board ? { board } : {}), online: source?.online ?? new Set(),
    ...(machine ? { machine } : {}), runningOnly,
  }) : undefined, [projectId, team, fleet, board, source?.online, machine, runningOnly]);
  const machineName = (id: string) => visible(machines.find((m) => m.id === id)?.name ?? id);

  return <div className="team-map-frame">
    <div className="team-map__tools">
      {lead}
      {projects.length > 1 && <label className="team-map__field">{t('team-map-project')}
        <select value={projectId} onChange={(e) => { setChosen(e.currentTarget.value); store(PROJECT_KEY, e.currentTarget.value); }}>
          {projects.map((p) => <option key={p.id} value={p.id}>{visible(p.name)}</option>)}
        </select>
      </label>}
      {machines.length > 1 && <label className="team-map__field">{t('team-map-machine')}
        <select value={machine ?? ''} onChange={(e) => setMachine(e.currentTarget.value || undefined)}>
          <option value="">{t('team-map-all-machines')}</option>
          {machines.map((m) => <option key={m.id} value={m.id}>{visible(m.name)}</option>)}
        </select>
      </label>}
      <span className="team-map__field">
        <span id={runningId}>{t('team-map-running-only')}</span>
        <Toggle checked={runningOnly} labelledBy={runningId} onChange={(on) => { setRunningOnly(on); store(RUNNING_KEY, on ? '1' : undefined); }} />
      </span>
    </div>
    {!graph || graph.empty
      ? <p className="team-map__empty muted">{t(projects.length ? 'team-map-empty' : 'team-map-no-project')}</p>
      : <Graph graph={graph} owner={owner} machineName={machineName} onOpen={onOpen}
        {...(board && onBoard ? { onTask: (trigger: HTMLElement) => onBoard(board, trigger) } : {})} badge={badge} context={context} />}
  </div>;
}

function Graph({ graph, owner, machineName, onOpen, onTask, badge, context }: {
  graph: NonNullable<ReturnType<typeof teamGraph>>; owner?: boolean; machineName: (id: string) => string; onOpen: (id: string) => void;
  onTask?: (trigger: HTMLElement) => void; badge?: TeamMapProps['badge']; context?: TeamMapProps['context'];
}) {
  const box = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState<Edge[]>([]);
  const [size, setSize] = useState({ w: 0, h: 0 });
  // The lines follow the cards: measured after layout, and again whenever the area or a card changes size.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => {
      const at = el.getBoundingClientRect();
      const rel = (n: Element | null): Box | undefined => {
        if (!n) return undefined;
        const r = n.getBoundingClientRect();
        return { x: r.left - at.left + el.scrollLeft, y: r.top - at.top + el.scrollTop, w: r.width, h: r.height };
      };
      const columns = [...el.querySelectorAll('[data-team-column]')].map((c) => ({
        head: rel(c.querySelector('[data-team-column-head]'))!,
        cards: [...c.querySelectorAll('[data-team-node]')].map((n) => rel(n)!),
      }));
      setEdges(teamEdges({ owner: rel(el.querySelector('[data-team-owner]')), leader: rel(el.querySelector('[data-team-leader]')), columns }));
      setSize({ w: el.scrollWidth, h: el.scrollHeight });
    };
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    for (const n of el.querySelectorAll('[data-team-node], [data-team-column-head]')) watch.observe(n);
    return () => watch.disconnect();
  }, [graph]);

  const move = (e: ReactKeyboardEvent<HTMLElement>) => {
    const dir = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] } as Record<string, [number, number]>)[e.key];
    const el = box.current;
    if (!dir || !el) return;
    e.preventDefault();
    const next = nearest(e.currentTarget, [...el.querySelectorAll<HTMLElement>('[data-team-focus]')], dir);
    if (!next) return;
    for (const n of el.querySelectorAll<HTMLElement>('[data-team-focus]')) n.tabIndex = n === next ? 0 : -1;
    next.focus();
  };
  const card = (n: TeamNode, role: TeamColumn['role'] | 'leader', first: boolean) =>
    <TeamCard key={n.id} node={n} role={role} first={first} machineName={machineName} onOpen={onOpen} onTask={onTask} onKey={move} badge={badge} context={context} />;
  const firstFocus = graph.leader?.id ?? graph.columns[0]?.nodes[0]?.id;

  return <div className="team-map" ref={box} role="group" aria-label={t('team-map-label')}>
    <svg className="team-map__edges" width={size.w} height={size.h} aria-hidden="true">
      {edges.map((edge) => <path key={edge.key} d={edge.d} />)}
    </svg>
    <div className="team-map__top">
      <div className="team-map__owner" data-team-owner>
        <Icon name="key" className="size-4 text-muted" /><span>{t(owner ? 'team-map-owner-you' : 'team-map-owner')}</span>
      </div>
      {/* Without a leader its place still holds the lines together, saying why it is empty. */}
      <div data-team-leader>{graph.leader ? card(graph.leader, 'leader', graph.leader.id === firstFocus)
        : <p className="team-map__vacant">{t(graph.stale ? 'team-map-stale' : 'team-map-no-leader')}</p>}</div>
    </div>
    <div className="team-map__columns">
      {graph.columns.map((column) => <section key={column.role} className="team-map__column" data-team-column={column.role}>
        <h3 className="team-map__head" data-team-column-head>{t(column.role === 'none' ? 'team-map-no-role' : `team-role-${column.role}`)}
          <span className="team-map__count">{column.nodes.length}</span></h3>
        <div className="team-map__cards">{column.nodes.map((n) => card(n, column.role, n.id === firstFocus))}</div>
      </section>)}
    </div>
  </div>;
}

function TeamCard({ node, role, first, machineName, onOpen, onTask, onKey, badge, context }: {
  node: TeamNode; role: TeamColumn['role'] | 'leader'; first: boolean; machineName: (id: string) => string; onOpen: (id: string) => void;
  onTask?: (trigger: HTMLElement) => void; onKey: (e: ReactKeyboardEvent<HTMLElement>) => void; badge?: TeamMapProps['badge']; context?: TeamMapProps['context'];
}) {
  const { agent, member } = node;
  const name = agent ? visible(agent.name) : t('team-member-unseen', { agent: visible(member?.identity.agent ?? node.id), machine: machineName(member?.identity.node ?? '') });
  const where = [agent?.kind ? visible(agent.kind) : undefined, machineName(agent ? machineKey(agent) : member?.identity.node ?? '')].filter(Boolean).join(' · ');
  const model = [agent?.model, agent?.effort].filter(Boolean).map((s) => visible(s!)).join(' · ');
  return <article className={`team-card${node.running ? '' : ' team-card--stopped'}`} data-team-node={node.id} data-team-role={role}>
    <button type="button" className="team-card__open" data-team-focus tabIndex={first ? 0 : -1} disabled={!agent} onKeyDown={onKey}
      onClick={() => agent && onOpen(agent.id)} aria-label={t('team-map-open', { name })}>
      {agent && <AgentAvatar accent={agent.accent} kind={agent.kind ?? ''} size="s" />}
      <span className="team-card__name" dir="auto">{name}</span>
    </button>
    <div className="team-card__line">
      {/* A column's heading names its role; only the leader's card, above the columns, says its own. */}
      {role === 'leader' && (badge?.(role) ?? <Pill>{t('team-role-leader')}</Pill>)}
      {/* The agent's own state while it runs (amber and blue stay with their states, ADR-0102); otherwise a neutral fact. */}
      {agent && node.running ? <StatusPill state={shownState(agent).state} label={shownState(agent).short} />
        : <Pill>{t(!agent ? `team-state-${node.state === 'offline' ? 'offline' : 'unseen'}` : 'team-map-stopped')}</Pill>}
      {node.bound && <span className="team-card__bound" title={t('team-map-bound-hint')}><Icon name="check" className="size-3.5" />{t('team-map-bound')}</span>}
    </div>
    {where && <div className="team-card__where" dir="auto">{where}</div>}
    {(model || (agent && context)) && <div className="team-card__model" data-team-detail>
      {model && <span dir="auto">{model}</span>}{agent && context?.(agent)}
    </div>}
    {(node.task || node.leases.length > 0) && <div className="team-card__work" data-team-detail>
      {node.task && <button type="button" className="team-card__task" disabled={!onTask} onClick={(e) => onTask?.(e.currentTarget)}
        title={visible(node.task.title)}><Icon name="board" className="size-3.5 flex-none" />
        {node.task.taskId && <span className="team-card__task-id">{node.task.taskId}</span>}<span className="truncate" dir="auto">{visible(node.task.title)}</span></button>}
      {node.leases.length > 0 && <span className="team-card__leases" title={node.leases.map(visible).join('\n')}>
        <Icon name="lock" className="size-3.5" />{t('board-card-holds', { count: node.leases.length })}</span>}
    </div>}
  </article>;
}

/** The focusable card nearest in a direction: within a band of the arrow's axis first, by distance. */
function nearest(from: HTMLElement, all: readonly HTMLElement[], [dx, dy]: [number, number]): HTMLElement | undefined {
  const a = from.getBoundingClientRect();
  const ax = a.left + a.width / 2, ay = a.top + a.height / 2;
  let best: HTMLElement | undefined;
  let bestScore = Infinity;
  for (const el of all) {
    if (el === from) continue;
    const b = el.getBoundingClientRect();
    const bx = b.left + b.width / 2, by = b.top + b.height / 2;
    const along = (bx - ax) * dx + (by - ay) * dy;
    if (along <= 1) continue;
    const across = Math.abs((bx - ax) * dy) + Math.abs((by - ay) * dx);
    const score = along + across * 2;
    if (score < bestScore) { bestScore = score; best = el; }
  }
  return best;
}
