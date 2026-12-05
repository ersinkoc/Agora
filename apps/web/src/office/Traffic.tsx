import { useMemo, useState } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { MessageModel } from '../net/view';
import type { OfficePlace } from './directory';
import { officeMessageKey, type OfficeActivity, type OfficeSelection } from './model';
import { ChangeList } from './ChangeList';
import type { OfficeChange } from './changes';

export function Traffic({ messages, agents, routes, selection, route, changes = [], names = new Map(), now = Date.now(), onVisit, onRoute }: {
  messages: readonly MessageModel[];
  agents: ReadonlyMap<string, OfficePlace>;
  routes: ReadonlyMap<string, OfficeActivity>;
  selection?: OfficeSelection;
  route?: OfficeActivity;
  changes?: readonly OfficeChange[];
  names?: ReadonlyMap<string, string>;
  now?: number;
  onVisit: (location: OfficeSelection) => void;
  onRoute: (route?: OfficeActivity) => void;
}) {
  const [all, setAll] = useState(false);
  const local = (id?: string) => {
    const location = id ? agents.get(id)?.location : undefined;
    return !!location && selection?.machine === location.machine
      && (!selection.floor || selection.floor === location.floor)
      && (!selection.agent || selection.agent === location.agent);
  };
  const shown = !selection || all ? messages : messages.filter((message) => local(message.fromId) || local(message.toId));
  const language = document.documentElement.lang || undefined;
  const time = useMemo(() => new Intl.DateTimeFormat(language, { hour: 'numeric', minute: '2-digit' }), [language]);

  const locations = new Map([...agents].map(([id, place]) => [id, place.location] as const));
  return <>
    <ChangeList changes={changes} names={names} locations={locations} now={now} onVisit={onVisit} limit={4} />
    <section className="office-section">
    <div className="office-section-heading">
      <h3>{t('office-recent')}</h3>
      {selection && <button type="button" className="kit-btn kit-btn--sm" aria-pressed={all} onClick={() => setAll(!all)}>
        {t(all ? 'office-messages-here' : 'office-messages-all')}
      </button>}
    </div>
    {!shown.length && <p className="office-muted">{t('office-message-empty')}</p>}
    <ul className="office-list">
      {shown.map((message, index) => {
        const key = officeMessageKey(message);
        const event = routes.get(key);
        const from = !message.via && message.fromId ? agents.get(message.fromId) : undefined;
        const to = message.toId ? agents.get(message.toId) : undefined;
        const routeKey = event?.kind === 'capsule' ? 'office-route-capsule' : event ? 'office-route-paper' : 'office-route-channel';
        const selected = !!event && route?.key === event.key;
        const stamp = new Date(message.atMs);
        return <li key={`${key}:${index}`} className="office-message" data-route-selected={selected}>
          <div className="office-message-meta">
            {(event || message.to.startsWith('#')) && <span><Icon name={event?.kind === 'capsule' ? 'branch' : 'chat'} />{t(routeKey)}</span>}
            {Number.isFinite(stamp.getTime()) && <time dateTime={stamp.toISOString()}>{time.format(stamp)}</time>}
          </div>
          <strong dir="auto">{t('office-message-route', { from: visible(message.from), to: visible(message.to) })}</strong>
          {message.via && <small className="office-muted block">{t('message-via', { machine: visible(message.via) })}</small>}
          <p dir="auto">{visible(message.body).slice(0, 320)}</p>
          {(event || from || to) && <div className="office-message-actions">
            {event && <button type="button" className="kit-btn kit-btn--sm" aria-pressed={selected}
              onClick={() => onRoute(selected ? undefined : event)}>{t(selected ? 'office-close-route' : 'office-show-route')}</button>}
            {from && <button type="button" className="office-link" onClick={() => onVisit(from.location)}>{t('office-visit-sender')}</button>}
            {to && <button type="button" className="office-link" onClick={() => onVisit(to.location)}>{t('office-visit-recipient')}</button>}
          </div>}
        </li>;
      })}
    </ul>
  </section>
  </>;
}
