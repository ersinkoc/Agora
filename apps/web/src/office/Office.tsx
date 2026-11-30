import { useEffect, useMemo, useRef, useState } from 'react';
import { Icon } from '../components/Icon';
import { StateBadge } from '../components/StateBadge';
import { t } from '../i18n';
import type { PanelState } from '../layout/panels';
import { visible } from '../net/hidden';
import { officeActivity, officePlan, taskColumns, type OfficeSelection } from './model';
import { CAMPUS_LIMIT, DESK_LIMIT, FLOOR_LIMIT, OfficeScene, officeKey } from './scene';
import './office.css';

type OfficeState = Pick<PanelState, 'fleet' | 'machines' | 'approvals' | 'boards' | 'messages' | 'link' | 'locations'>;

export default function Office({ state, onOpen }: { state: OfficeState; onOpen: (agentId: string) => void }) {
  const { fleet, machines, approvals, boards, messages, link, locations } = state;
  const buildings = useMemo(() => officePlan(machines, fleet, boards, approvals, locations), [machines, fleet, boards, approvals, locations]);
  const activity = useMemo(() => officeActivity(buildings, messages, boards), [buildings, messages, boards]);
  const [picked, setPicked] = useState<OfficeSelection>();
  const [paused, setPaused] = useState(false);
  const [unavailable, setUnavailable] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const shell = useRef<HTMLDivElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const labels = useRef<HTMLDivElement>(null);
  const engine = useRef<OfficeScene | null>(null);
  const previous = useRef(new Set<string>());
  const booted = useRef(false);

  const building = buildings.find((entry) => entry.id === picked?.machine);
  const floor = building?.floors.find((entry) => entry.id === picked?.floor);
  const agent = floor?.agents.find((entry) => entry.id === picked?.agent);
  const selection = building ? { machine: building.id, floor: floor?.id, agent: agent?.id } : undefined;
  const hasBuildings = buildings.length > 0;
  const recent = (agent ? messages.filter((message) => message.fromId === agent.id || message.toId === agent.id) : messages).slice(0, 3);
  const spoken = agent && recent.find((message) => message.fromId === agent.id && !message.via)?.body.split('\n')[0];

  useEffect(() => {
    const changed = () => setFullscreen(document.fullscreenElement === shell.current);
    document.addEventListener('fullscreenchange', changed);
    return () => document.removeEventListener('fullscreenchange', changed);
  }, []);

  useEffect(() => {
    if (!host.current || !labels.current || unavailable) return;
    let scene: OfficeScene;
    try {
      scene = new OfficeScene(host.current, labels.current, () => setUnavailable(true));
    } catch {
      setUnavailable(true);
      return;
    }
    engine.current = scene;
    return () => {
      scene.dispose();
      engine.current = null;
    };
  }, [hasBuildings, unavailable]);

  useEffect(() => {
    const scene = engine.current;
    if (!scene) return;
    scene.setPaused(paused || link !== 'live');
    scene.update(buildings, selection);
    const keys = new Set(activity.map((event) => event.key));
    if (booted.current && !paused && link === 'live') {
      scene.animate(activity.filter((event) => !previous.current.has(event.key)));
    }
    previous.current = keys;
    booted.current = link === 'live';
  });

  if (!hasBuildings) return <div className="fleet-map fleet-map--empty"><p className="muted">{t('machines-empty')}</p></div>;

  const total = buildings.reduce((sum, item) => sum + item.floors.reduce((n, level) => n + level.agents.length, 0), 0);
  const hint = !building && buildings.length > CAMPUS_LIMIT ? 'office-more-buildings'
    : building && !floor && building.floors.length > FLOOR_LIMIT ? 'office-more-floors'
      : floor && floor.agents.length > DESK_LIMIT ? 'office-more-agents' : undefined;

  const selectMachine = (id: string) => setPicked(id ? { machine: id } : undefined);
  const selectFloor = (id: string) => building && setPicked({ machine: building.id, floor: id || undefined });
  const selectAgent = (id: string) => building && floor && setPicked({ machine: building.id, floor: floor.id, agent: id });

  return (
    <div className="office-shell" ref={shell}>
      <div className="office">
        <div className="office-stage">
          <div className="office-viewport" ref={host} data-scene-label={t('office-scene')}>
            <div className="office-labels" ref={labels}>
              {!unavailable && !building && <>
                <span className="office-tag office-hub" data-point="hub" hidden>{t('map-hub')}</span>
                {buildings.slice(0, CAMPUS_LIMIT).map((entry) => (
                  <button key={entry.id} type="button" className="office-tag" data-point={officeKey(entry.id)} hidden onClick={() => selectMachine(entry.id)}>
                    <span className="office-dot" data-online={entry.online} aria-hidden="true" />
                    {visible(entry.name)}
                  </button>
                ))}
              </>}
              {!unavailable && building && !floor && building.floors.slice(0, FLOOR_LIMIT).map((entry) => (
                <button key={entry.id} type="button" className="office-tag" data-point={officeKey(building.id, entry.id)} hidden onClick={() => selectFloor(entry.id)}>
                  <Icon name="folder" />{visible(entry.name || t('office-workspace'))}
                </button>
              ))}
              {!unavailable && building && floor && (agent ? [agent] : floor.agents.slice(0, DESK_LIMIT)).map((entry) => (
                <button key={entry.id} type="button" className="office-tag office-agent-tag" data-state={building.online ? entry.state : 'unknown'}
                  data-point={officeKey(building.id, floor.id, entry.id)} hidden
                  onClick={() => agent ? onOpen(entry.id) : selectAgent(entry.id)}>
                  <span className="office-dot" aria-hidden="true" />
                  <span>{visible(entry.name)}{agent && <small>{t(`state-${building.online ? entry.state : 'unknown'}`)}</small>}</span>
                </button>
              ))}
              {!unavailable && building && floor && agent && spoken && <span className="office-speech-anchor" data-point={officeKey(building.id, floor.id, agent.id)} hidden aria-hidden="true">
                <span className="office-speech">{visible(spoken).slice(0, 72)}</span>
              </span>}
            </div>
            {unavailable && <p className="office-fallback" role="status">{t('office-unavailable')}</p>}
          </div>

          <div className="office-title">
            <h2>{t('office-title')}</h2>
            <p>{t('office-count', { count: buildings.length, agents: total })}</p>
          </div>
          {!unavailable && <div className="office-hud">
            <p>{t(hint ?? 'office-controls')}</p>
            <div className="office-actions">
              <button type="button" className="kit-btn kit-btn--sm office-button" onClick={() => engine.current?.reset()}>{t('office-reset')}</button>
              {document.fullscreenEnabled && <button type="button" className="kit-btn kit-btn--sm office-button" aria-pressed={fullscreen} onClick={() => {
                const change = fullscreen ? document.exitFullscreen() : shell.current?.requestFullscreen();
                void change?.catch(() => undefined);
              }}>{t(fullscreen ? 'office-exit-fullscreen' : 'office-fullscreen')}</button>}
              <button type="button" className="kit-btn kit-btn--sm office-button office-motion" aria-pressed={paused} onClick={() => setPaused(!paused)}>{t(paused ? 'office-play' : 'office-pause')}</button>
            </div>
          </div>}
        </div>

        <aside className="office-inspector" aria-label={t('office-directory')}>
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
            <h3>{agent ? visible(agent.name) : floor ? visible(floor.name || t('office-workspace')) : building ? visible(building.name) : t('office-directory')}</h3>
            {!building ? (
              <ul className="office-list">
                {buildings.map((item) => <li key={item.id}>
                  <button className="office-row" type="button" onClick={() => selectMachine(item.id)}>
                    <Icon name="machine" />
                    <span>{visible(item.name)}<small>{t('office-floors', { count: item.floors.length })}</small></span>
                    <span className="office-dot" data-online={item.online} title={t(item.online ? 'machine-online' : 'machine-offline')} />
                  </button>
                </li>)}
              </ul>
            ) : !floor ? <>
              <a className="office-link" href={`#/machines/${encodeURIComponent(building.id)}`}>{t('office-open-machine')}</a>
              {building.floors.length === 0 && <p className="office-muted">{t('office-empty-building')}</p>}
              <ul className="office-list">
                {building.floors.map((item) => <li key={item.id}>
                  <button className="office-row" type="button" onClick={() => selectFloor(item.id)}>
                    <Icon name="folder" /><span>{visible(item.name || t('office-workspace'))}</span><span className="office-numeric" aria-label={t('office-agents', { count: item.agents.length })}>{item.agents.length}</span>
                  </button>
                </li>)}
              </ul>
            </> : <>
              {agent && <>
                <div className="office-agent-meta"><StateBadge state={building.online ? agent.state : 'unknown'} />
                  <button type="button" className="kit-btn kit-btn--sm office-button" onClick={() => onOpen(agent.id)}>{t('office-open-agent')}</button></div>
                <button type="button" className="office-link" onClick={() => selectFloor(floor.id)}>{t('office-back-floor', { name: visible(floor.name || t('office-workspace')) })}</button>
              </>}
              {floor.agents.length === 0 && <p className="office-muted">{t('office-empty-floor')}</p>}
              <ul className="office-list">
                {floor.agents.map((entry) => <li key={entry.id}>
                  <button className="office-row" type="button" aria-pressed={entry.id === agent?.id} onClick={() => selectAgent(entry.id)}>
                    <span className="office-dot" data-state={building.online ? entry.state : 'unknown'} />
                    <span>{visible(entry.name)}</span>
                    <StateBadge state={building.online ? entry.state : 'unknown'} />
                  </button>
                </li>)}
              </ul>
            </>}
          </section>

          {floor && <section className="office-section">
            <h3>{t('office-board')}</h3>
            <div className="office-board">
              {taskColumns.map((status) => {
                const tasks = floor.tasks.filter((task) => task.status === status);
                return <div key={status} className="office-column" data-status={status}>
                  <h4>{t(`office-task-${status}`)} <span className="office-numeric">{tasks.length}</span></h4>
                  {tasks.slice(0, 4).map((task) => <p key={task.id} title={visible(task.title)}>{visible(task.title)}</p>)}
                </div>;
              })}
            </div>
          </section>}
          {recent.length > 0 && <section className="office-section">
            <h3>{t('office-recent')}</h3>
            <ul className="office-list">
              {recent.map((message, index) => <li className="office-message" key={`${message.atMs}:${index}`}>
                <strong>{t('office-message-route', { from: visible(message.from), to: visible(message.to) })}</strong>
                {message.via && <small className="office-muted block">{t('message-via', { machine: visible(message.via) })}</small>}
                <p>{visible(message.body).slice(0, 160)}</p>
              </li>)}
            </ul>
          </section>}
        </aside>
      </div>
    </div>
  );
}
