import { useMemo, useState } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import type { UiState } from '../model';
import type { MessageModel } from '../net/view';
import type { OfficePlace } from './directory';
import { officeMessageKey, type OfficeActivity, type OfficeSelection } from './model';
import { ChangeList } from './ChangeList';
import type { OfficeChange } from './changes';
import { messageWhere } from './trafficModel';

export function Traffic({ messages, agents, routes, selection, route, changes = [], names = new Map(), now = Date.now(), onVisit, onRoute, doing }: {
  messages: readonly MessageModel[];
  agents: ReadonlyMap<string, OfficePlace>;
  routes: ReadonlyMap<string, OfficeActivity>;
  selection?: OfficeSelection;
  route?: OfficeActivity;
  changes?: readonly OfficeChange[];
  names?: ReadonlyMap<string, string>;
  now?: number;
  doing?: (agentId: string, state: UiState) => string | undefined;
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
    <ChangeList changes={changes} names={names} locations={locations} now={now} onVisit={onVisit} doing={doing} limit={4} />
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
        // Where it went, in machines' names (t-3115): the sender's machine is the one it was relayed from, if it was.
        const where = messageWhere(message, message.via ? message.via : message.fromId ? agents.get(message.fromId)?.machine : undefined, to?.machine);
        const selected = !!event && route?.key === event.key;
        const stamp = new Date(message.atMs);
        return <li key={`${key}:${index}`} className="office-message" data-route-selected={selected}>
          <div className="office-message-meta">
            {where && <span dir="auto"><Icon name={event?.kind === 'capsule' ? 'branch' : 'chat'} />{where.key === 'office-route-in' ? t(where.key, { machine: visible(where.machine) })
              : where.key === 'office-route-between' ? t(where.key, { from: visible(where.from), to: visible(where.to) }) : t(where.key)}</span>}
            {Number.isFinite(stamp.getTime()) && <time dateTime={stamp.toISOString()}>{time.format(stamp)}</time>}
          </div>
          <strong dir="auto">{t('office-message-route', { from: visible(message.from), to: visible(message.to) })}</strong>
          {message.via && <small className="office-muted block">{t('message-via', { machine: visible(message.via) })}</small>}
          <p dir="auto" title={visible(message.body).slice(0, 320)}>{visible(message.body).slice(0, 320)}</p>
          {(event || from || to) && <div className="office-message-actions">
            {event && <button type="button" className="kit-btn kit-btn--sm" aria-pressed={selected}
              onClick={() => onRoute(selected ? undefined : event)}>{t(selected ? 'office-close-route' : 'office-show-route')}</button>}
            {/* Office round 5: short words, so a message's actions are one row in the rail; the name is in the label and the title. */}
            {from && <button type="button" className="kit-btn kit-btn--sm" onClick={() => onVisit(from.location)}
              aria-label={t('office-visit-sender-for', { name: visible(message.from) })} title={t('office-visit-sender-for', { name: visible(message.from) })}>{t('office-visit-sender')}</button>}
            {to && <button type="button" className="kit-btn kit-btn--sm" onClick={() => onVisit(to.location)}
              aria-label={t('office-visit-recipient-for', { name: visible(message.to) })} title={t('office-visit-recipient-for', { name: visible(message.to) })}>{t('office-visit-recipient')}</button>}
          </div>}
        </li>;
      })}
    </ul>
  </section>
  </>;
}
