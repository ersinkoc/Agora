import { useState, type ReactNode } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { OfficeActivity, OfficeSelection } from './model';
import { ChangeList } from './ChangeList';
import type { OfficeChange } from './changes';
import type { campusOverview, campusProjects } from './overview';

type Overview = ReturnType<typeof campusOverview>;
type Projects = ReturnType<typeof campusProjects>;

export function CampusOverview({ overview, projects, project, route, changes, names, locations, now, onProject, onVisit, onRoute, onBoard }: {
  overview: Overview;
  projects: Projects;
  project?: Projects[number];
  route?: OfficeActivity;
  changes: readonly OfficeChange[];
  names: ReadonlyMap<string, string>;
  locations: ReadonlyMap<string, OfficeSelection>;
  now: number;
  onProject: (id: string) => void;
  onVisit: (location: OfficeSelection) => void;
  onRoute?: (route?: OfficeActivity) => void;
  onBoard: (id: string, trigger: HTMLElement) => void;
}) {
  const { online, machines, working, idle, needsYou, tasks, work, connections } = overview;
  const taskTotal = tasks.open + tasks.claimed + tasks.review;
  return <div className="office-overview">
    <section className="office-section">
      <div className="office-nav office-project-filter">
        <label>
          <span>{t('office-campus-project')}</span>
          <select value={project?.id ?? ''} onChange={(event) => onProject(event.target.value)}>
            <option value="">{t('office-campus-all-projects')}</option>
            {projects.map(({ id, name }) => <option key={id} value={id}>{visible(name)}</option>)}
          </select>
        </label>
      </div>
      <dl className="office-campus-metrics">
        <div><dt><Icon name="machine" />{t('office-campus-online')}</dt><dd>{online}{online < machines && <small className="office-campus-of">{t('office-campus-of', { count: machines })}</small>}</dd></div>
        <div><dt><Icon name="play" />{t('state-working')}</dt><dd>{working}</dd></div>
        <div><dt><Icon name="sun" />{t('state-idle')}</dt><dd>{idle}</dd></div>
        <div><dt><Icon name="bell" />{t('state-needs-you')}</dt><dd>{needsYou.length}</dd></div>
      </dl>
    </section>

    {needsYou.length > 0 && <section className="office-section">
      <h3>{t('state-needs-you')}</h3>
      <OverviewRows rows={needsYou} item={({ name, machine, floor, location }) => (
        <li key={location.agent}>
          <button type="button" className="office-row" onClick={() => onVisit(location)}>
            <span className="office-dot" aria-hidden="true" data-state="needs-you" />
            <span>{visible(name)}<small>{visible(machine)} · {visible(floor)}</small></span><Icon name="chevron" />
          </button>
        </li>
      )} />
    </section>}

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
            <button type="button" className="office-row" onClick={() => onProject(id)}>
              <Icon name="folder" /><span>{visible(name)}<small>{t('office-campus-task-count', { count })}
                {review > 0 && <> · {t('office-task-review')} {review}</>}</small></span><Icon name="chevron" />
            </button>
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

    <ChangeList changes={changes} names={names} locations={locations} now={now} onVisit={onVisit} limit={4} />

    <section className="office-section">
      <h3>{t('office-campus-routes')}</h3>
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
  </div>;
}

function OverviewRows<T>({ rows, item }: { rows: readonly T[]; item: (row: T) => ReactNode }) {
  const [expanded, setExpanded] = useState(false);
  return <>
    <ul className="office-list">{(expanded ? rows : rows.slice(0, 4)).map(item)}</ul>
    {!expanded && rows.length > 4 && <button type="button" className="office-link office-campus-more" onClick={() => setExpanded(true)}>
      {t('office-show-more')}
    </button>}
  </>;
}
