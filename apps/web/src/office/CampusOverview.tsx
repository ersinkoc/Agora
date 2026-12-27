import { StateAvatar } from '../components/StateAvatar';
import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { needsPanel } from '../net/needsPanel';
import { ago, agoShort } from '../net/time';
import type { UiState } from '../model';
import type { OfficeActivity, OfficeSelection } from './model';
import { ChangeList } from './ChangeList';
import type { OfficeChange } from './changes';
import { projectListEntry, putBackProject, runningInProject, useProjectList } from '../net/projectList';
import { ProjectMenu, useProjectRemoval } from '../components/SidebarProjects';
import type { AgentTileModel } from '../model';
import type { campusOverview, campusProjects } from './overview';

type Overview = ReturnType<typeof campusOverview>;
type Projects = ReturnType<typeof campusProjects>;

/** t-5495/t-5498 polish: the line that opens the sidebar names who waits, not a count pointing elsewhere. One agent: its name and what its
 *  first request asks, as its row does; more: how many and their names (the first three, then how many more). */
function SidebarNeeds({ needsYou, asks }: { needsYou: Overview['needsYou']; asks?: (agentId: string) => { words?: string } | undefined }) {
  const [first] = needsYou;
  if (needsYou.length === 1 && first) {
    const words = first.location.agent ? asks?.(first.location.agent)?.words : undefined;
    return <span>{visible(first.name)}{words && <small className="office-needs-ask">{words}</small>}</span>;
  }
  // Each name holds together (no break at its " · " or a kind's "-"): the line breaks only between names. The words are formatted around
  // a mark where the names go, and the names drawn there, each its own unbroken span.
  const more = needsYou.length - SIDEBAR_NAMES;
  const words = more > 0 ? t('office-needs-wait-more', { count: needsYou.length, names: NAMES_MARK, left: more })
    : t('office-needs-wait', { count: needsYou.length, names: NAMES_MARK });
  const [before, after = ''] = words.split(NAMES_MARK);
  return <span>{before}{needsYou.slice(0, SIDEBAR_NAMES).map(({ name, location }, i) =>
    <Fragment key={location.agent ?? i}>{i > 0 && ', '}<span className="office-needs-name">{visible(name)}</span></Fragment>)}{after}</span>;
}

/** Where the names go in the formatted words (a private-use character no name or translation holds). */
const NAMES_MARK = '\ue000';

const SIDEBAR_NAMES = 3;

export function CampusOverview({ directory, messagesToggle, overview, removedProjects = [], fleet = [], project, route, changes, names, locations, now, sinceOf, endedOf, ask, asks, doing, requestIds, answering, onAnswering, onHandOff, notice, canAnswer = true, footer, inSidebar, onProject, onVisit, onRoute, onBoard }: {
  directory?: ReactNode;
  messagesToggle?: ReactNode;
  overview: Overview;
  projects: Projects;
  removedProjects?: Projects;
  fleet?: readonly AgentTileModel[];
  project?: Projects[number];
  route?: OfficeActivity;
  changes: readonly OfficeChange[];
  names: ReadonlyMap<string, string>;
  locations: ReadonlyMap<string, OfficeSelection>;
  now: number;
  /** Audit round 4 Gap 17: since when an agent has been in its state (for how long a stalled one has been idle); none when unknown. */
  sinceOf?: (agentId: string) => number | undefined;
  /** Office round 5: when an agent that ended did (a "Stalled" row for a task it still holds); none when unknown. */
  endedOf?: (agentId: string) => number | undefined;
  /** t-2950: the window's own card for an agent's pending request, if it has one; a "Needs you" row opens it in place. */
  ask?: (agentId: string) => ReactNode | undefined;
  /** Office round 5: what an agent's first pending request asks, in a few words (`wants to run a command`), when it has one the window
   *  holds, and how long it has waited
   *  (`3 min`, from a minute on), for its "Needs you" row. The words change only with the requests, which the answer guard's key already
   *  holds; the wait ends the place's line, which is one line whose place shortens first, so the minutes never move the cards under it
   *  (T44). */
  asks?: (agentId: string) => { words?: string; waited?: string } | undefined;
  /** Office round 5: what an agent does in the state a "Just now" row names, while that state is still its own (`stateDoing`). */
  doing?: (agentId: string, state: UiState) => string | undefined;
  /** t-3145: the ids of the requests `ask` draws for an agent, so the window knows which of its "Needs you" this list shows. */
  requestIds?: (agentId: string) => readonly string[];
  /** The agent whose request is open under its row (the Office keeps it: its answer guard follows it). */
  answering?: string;
  onAnswering?: (agentId: string | undefined) => void;
  /** On a phone (option (b)): Answer opens the agent's own screen, which answers; no card opens here. */
  onHandOff?: (agentId: string) => void;
  /** Why the last answer was refused, under the open card. */
  notice?: ReactNode;
  /** False in a window that cannot answer (a viewer): the row's button says Review, the card is read-only. */
  canAnswer?: boolean;
  /** Drawn after everything else (the way into the GitHub pane). */
  footer?: ReactNode;
  /** t-4478: while the window's right sidebar shows the requests, the way to it: "Needs you" is then one line that opens it, not a list. */
  inSidebar?: () => void;
  onProject: (id: string) => void;
  onVisit: (location: OfficeSelection) => void;
  onRoute?: (route?: OfficeActivity) => void;
  onBoard: (id: string, trigger: HTMLElement) => void;
}) {
  const { online, machines, working, idle, needsYou, stalled = [], tasks, work, connections } = overview;
  const taskTotal = tasks.open + tasks.claimed + tasks.review;
  // The request open under its row. Once its card goes (answered here or anywhere else, or its agent left the list), nothing stays open
  // (a later request of that agent never opens by itself), and if the focus was in that card or row it goes to the first row's Answer, or
  // to the overview when none is left (the list goes with its last row); a focus elsewhere (a terminal, the search) is left alone.
  const needsList = useRef<HTMLElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const [removedOpen, setRemovedOpen] = useState(false);
  const removal = useProjectRemoval(runningInProject(fleet), 'm-0 mb-1.5');
  const projectList = useProjectList();
  // t-4478: while the sidebar holds the requests no card opens here, so one open closes.
  const openCard = !inSidebar && !!answering && needsYou.some((entry) => entry.location.agent === answering) && !!ask?.(answering);
  // t-3145: while this list is on screen, the window's "N things need you" banner is a copy of it for what it draws (each row's agent and
  // the requests drawn for it; the rows past "Show more" are not drawn), and is hidden when that is all it counts (needsPanel). Off screen
  // (a narrow Office scrolled away, or stacked under a tall stage) it does not count.
  const [needsExpanded, setNeedsExpanded] = useState(false);
  const [needsInView, setNeedsInView] = useState(false);
  const hasNeeds = needsYou.length > 0;
  useEffect(() => {
    const section = needsList.current;
    if (!section || typeof IntersectionObserver === 'undefined') { setNeedsInView(false); return; }
    const seen = new IntersectionObserver((entries) => { for (const entry of entries) setNeedsInView(entry.isIntersecting); });
    seen.observe(section);
    return () => seen.disconnect();
    // The list comes and goes with the sidebar too (t-4478); its one line is no copy of the banner.
  }, [hasNeeds, !!inSidebar]);
  const drawnKeys = (needsExpanded ? needsYou : needsYou.slice(0, NEEDS_ROWS)).flatMap(({ location }) =>
    location.agent ? [location.agent, ...(requestIds?.(location.agent) ?? [])] : []).join('\n');
  useEffect(() => (needsInView && drawnKeys ? needsPanel.show(drawnKeys.split('\n')) : undefined), [needsInView, drawnKeys]);
  useEffect(() => {
    if (!answering || openCard) return;
    onAnswering?.(undefined);
    const focused = document.activeElement;
    if (focused && focused !== document.body && !needsList.current?.contains(focused)) return;
    (needsList.current?.querySelector<HTMLElement>('[data-office-answer]') ?? top.current)?.focus();
  }, [answering, openCard, onAnswering]);
  const count = online < machines ? t('office-campus-buildings-some', { online, count: machines }) : t('office-campus-buildings', { count: machines });
  const jump = directory && machines > 0 && <button type="button" className="office-link office-jump" onClick={() => {
    const first = top.current?.querySelector<HTMLButtonElement>('.office-machine');
    first?.focus({ preventScroll: true });
    // Scroll the rail (or its stacked stage), never the outer window with its view switch.
    const list = first?.closest<HTMLElement>('.office-machines');
    const rail = list?.closest<HTMLElement>('.office-inspector');
    if (!list || !rail) return;
    const scroller = getComputedStyle(rail).overflowY === 'visible' ? rail.parentElement : rail;
    if (scroller) scroller.scrollTop += list.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
  }}>{hasNeeds ? t('office-machine-list') : count} <Icon name="chevronDown" /></button>;
  const queueTitle = <div className="office-queue-title"><h3>{t('office-waiting', { count: needsYou.length })}</h3>{jump}</div>;
  return <div className="office-overview" ref={top} tabIndex={-1}>
    <section className="office-section office-status-line">
      {/* Audit round 3 Gap 11: the counts in one line (the scene draws the buildings, the list below counts who needs you). */}
      <p className="office-campus-summary">
        <span><Icon name="machine" />{!hasNeeds && jump ? jump : count}</span>
        <span><Icon name="play" />{t('office-campus-working', { count: working })}</span>
        <span><Icon name="sun" />{t('office-campus-idle', { count: idle })}</span>
      </p>
    </section>

    {needsYou.length > 0 && inSidebar && <section className="office-section" data-office-needs-sidebar="">
      {queueTitle}
      <button type="button" className="office-row" onClick={inSidebar} title={t('office-needs-open-sidebar')}>
        <span className="office-dot" aria-hidden="true" data-state="needs-you" />
        <SidebarNeeds needsYou={needsYou} asks={asks} /><Icon name="chevron" />
      </button>
    </section>}
    {needsYou.length > 0 && !inSidebar && <section className="office-section" ref={needsList}>
      {queueTitle}
      <OverviewRows rows={needsYou} expanded={needsExpanded} onExpand={() => setNeedsExpanded(true)} item={({ name, machine, floor, location }) => {
        const id = location.agent ?? '';
        const card = id ? ask?.(id) : undefined;
        const open = !!card && answering === id;
        const what = id ? asks?.(id) : undefined;
        const tile = fleet.find((item) => item.id === id);
        return <li key={location.agent} className="office-needs-row">
          <div className="office-needs-head">
            <button type="button" className="office-row" onClick={() => onVisit(location)}>
              {tile ? <span data-state="needs-you" className="office-avatar"><StateAvatar agent={tile} needsYou /></span> : <span className="office-dot" aria-hidden="true" data-state="needs-you" />}
              <span>{visible(name)}{what?.words && <small className="office-needs-ask">{what.words}</small>}<small className="office-needs-place"><span
                title={`${visible(machine)} · ${visible(floor)}`}>{visible(machine)} · {visible(floor)}</span>{what?.waited
                && <span className="office-needs-waited">· {what.waited}</span>}</small></span><Icon name="chevron" />
            </button>
            {card && (onHandOff ? <button type="button" className="kit-btn kit-btn--sm office-button" data-office-answer=""
              aria-label={t('office-answer-for', { name: visible(name) })} onClick={() => onHandOff(id)}>{t('office-answer')}</button>
              : <button type="button" className="kit-btn kit-btn--sm office-button" data-office-answer="" aria-expanded={open}
                aria-label={t(canAnswer ? 'office-answer-for' : 'approval-review-for', { name: visible(name) })}
                onClick={() => onAnswering?.(open ? undefined : id)}>{t(canAnswer ? 'office-answer' : 'approval-review')}</button>)}
          </div>
          {open && !onHandOff && card}
          {open && !onHandOff && notice}
        </li>;
      }} />
    </section>}

    {/* Audit round 4 Gap 17: work that stopped, after who needs you and below every request card (it moves none of them, T44): an
        agent idle while it holds a task in progress, with the task and for how long. Office round 5: and a task in progress whose agent
        ended, with when it ended; the row opens the task's floor. */}
    {stalled.length > 0 && <section className="office-section office-stalled">
      <h3>{t('office-stalled')}</h3>
      <OverviewRows rows={stalled} item={({ name, machine, floor, task, location, ended, key }) => {
        const since = location.agent ? sinceOf?.(location.agent) : undefined;
        const time = since && now - since >= 60_000 ? agoShort(since, now) : undefined;
        const endedAt = ended ? endedOf?.(ended) : undefined;
        const when = ended ? (endedAt ? t('office-stalled-ended', { when: ago(endedAt, now) }) : t('office-stalled-ended-unknown'))
          : time && t('office-stalled-time', { time });
        return <li key={key ?? location.agent}>
          <button type="button" className="office-row" onClick={() => onVisit(location)}
            title={[visible(name), task && visible(task), visible(machine), visible(floor), when].filter(Boolean).join(' · ')}>
            <span className="office-dot" aria-hidden="true" data-state={ended ? 'unknown' : 'idle'} />
            <span>{visible(name)}<small dir="auto">{task && <>{visible(task)} · </>}{visible(machine)} · {visible(floor)}{when && <> · {when}</>}</small></span>
            <Icon name="chevron" />
          </button>
        </li>;
      }} />
    </section>}

    {directory}
    <ChangeList changes={changes} names={names} locations={locations} now={now} onVisit={onVisit} doing={doing} limit={4} />

    <section className="office-section">
      <div className="office-section-heading">
        <h3>{t('office-campus-work')}</h3>
        {project?.board && <button type="button" className="kit-btn kit-btn--sm"
          onClick={(event) => onBoard(project.id, event.currentTarget)}>{t('office-open-board')}</button>}
      </div>
      {taskTotal > 0 ? <>
        <div className="office-work-bar" aria-hidden="true">
          {(['open', 'claimed', 'review'] as const).map((status) => tasks[status] > 0 &&
            <span key={status} data-status={status} style={{ flexGrow: tasks[status] }} />)}
        </div>
        <dl className="office-work-counts">
          {(['open', 'claimed', 'review'] as const).map((status) => (
            <div key={status} data-status={status}>
              <dt>{t(`office-task-${status}`)}</dt><dd>{tasks[status]}</dd>
            </div>
          ))}
        </dl>
        {!project && <OverviewRows rows={work} item={({ id, name, count, review, floors }) => (
          <li key={id}>
            <div className="flex items-center gap-1">
              <button type="button" className="office-row office-work-project min-w-0 flex-1" onClick={() => onProject(id)} title={visible(name)}>
                <Icon name="folder" /><span><span className="office-work-name">{visible(name)}</span><small>{t('office-campus-task-count', { count })}
                  {review > 0 && <> · {t('office-task-review')} {review}</>}</small></span><Icon name="chevron" />
              </button>
              {/* Remove from list is in the row's ⋯, as a project row's everywhere: a standing button took the row's width (t-6019). */}
              <ProjectMenu row={{ key: id, name, pinned: !!projectListEntry(projectList, id)?.pinned }} onRemove={() => removal.ask({ key: id, name })}
                className="ide-iconbtn size-6 flex-none" />
            </div>
            {floors.length > 0 && <div className="office-project-floors">
              {floors.slice(0, 2).map((floor) => (
                <button key={`${floor.machine}:${floor.floor}`} type="button" className="office-project-floor"
                  title={`${visible(floor.machineName)} · ${visible(floor.floorName)}`}
                  onClick={() => onVisit({ machine: floor.machine, floor: floor.floor })}>
                  <Icon name="machine" /><span>{visible(floor.machineName)}</span>
                  <span className="office-numeric">{floor.agents}</span>
                </button>
              ))}
              {floors.length > 2 && <span className="office-project-floor office-project-more" title={t('office-show-more')}>
                {`+${floors.length - 2}`}
              </span>}
            </div>}
          </li>
        )} />}
      </> : <p className="office-muted">{t('office-campus-no-work')}</p>}
      {removal.line}
      {removedProjects.length > 0 && (
        <div className="mt-2">
          <button type="button" className="ide-chip" aria-expanded={removedOpen} data-office-removed-toggle="" onClick={() => setRemovedOpen((v) => !v)}>
            {t('shell-board-removed')} ({removedProjects.length})
          </button>
          {removedOpen && <ul className="mt-1 grid list-none gap-1 p-0" data-office-removed="">
            {removedProjects.map((p) => (
              <li key={p.id} className="flex items-center justify-between gap-2 text-xs">
                <span className="truncate text-muted">{visible(p.name)}</span>
                <button type="button" className="ide-chip text-ink" onClick={() => putBackProject(p.id, p.name)}
                  aria-label={t('project-put-back-named', { name: visible(p.name) })}>{t('project-put-back')}</button>
              </li>
            ))}
          </ul>}
        </div>
      )}
      {removal.dialog}
    </section>

    {project && <section className="office-section">
      <h3>{t('office-campus-locations')}</h3>
      {project.buildings.length ? <OverviewRows rows={project.buildings} item={(building) => (
        <li key={building.id}>
          <button type="button" className="office-row" onClick={() => onVisit({ machine: building.id, floor: building.floors[0]?.id })}>
            <Icon name="machine" />
            <span>{visible(building.name)}<small>{t('office-agents', { count: building.floors[0]?.agents.length ?? 0 })}</small></span>
            <span className="office-dot" data-online={building.online} title={t(building.online ? 'machine-online' : 'machine-offline')} />
          </button>
        </li>
      )} /> : <p className="office-muted">{t('office-campus-no-locations')}</p>}
    </section>}

    <section className="office-section">
      <div className="office-section-heading"><h3>{t('office-campus-routes')}</h3>{messagesToggle}</div>
      {connections.length ? <OverviewRows rows={connections} item={({ key, from, to, count, latest }) => {
        const selected = route?.fromMachine === latest.fromMachine && route?.toMachine === latest.toMachine;
        const caption = <><Icon name="branch" /><span>{t('office-message-route', { from: visible(from), to: visible(to) })}
          <small>{t('office-campus-route-count', { count })}</small></span></>;
        return <li key={key}>
          {onRoute ? <button className="office-row office-campus-route" type="button" aria-pressed={selected}
            onClick={() => onRoute(selected ? undefined : latest)}>{caption}<Icon name="chevron" /></button> :
            <div className="office-row office-campus-route">{caption}</div>}
        </li>;
      }} /> : <p className="office-muted">{t('office-campus-no-routes')}</p>}
    </section>
    {footer}
  </div>;
}

// A list's first rows; the rest one "Show more" away. `expanded` and `onExpand` let the owner know what is drawn (Needs you, t-3145).
const NEEDS_ROWS = 4;
function OverviewRows<T>({ rows, item, expanded: shown, onExpand }: { rows: readonly T[]; item: (row: T) => ReactNode; expanded?: boolean; onExpand?: () => void }) {
  const [own, setOwn] = useState(false);
  const expanded = shown ?? own;
  return <>
    <ul className="office-list">{(expanded ? rows : rows.slice(0, NEEDS_ROWS)).map(item)}</ul>
    {!expanded && rows.length > NEEDS_ROWS && <button type="button" className="office-link office-campus-more" onClick={() => (onExpand ?? (() => setOwn(true)))()}>
      {onExpand ? t('office-show-remaining', { count: rows.length - NEEDS_ROWS }) : t('office-show-more')}
    </button>}
  </>;
}
