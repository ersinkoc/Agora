import { MiddleEllipsis } from '../components/MiddleEllipsis';
import { Menu } from '../layout/Menu';
import { useState, type ReactNode } from 'react';
import { Icon } from '../components/Icon';
import { StateBadge } from '../components/StateBadge';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { findPlaces, type OfficeFilter, type OfficePlace } from './directory';
import type { OfficeSelection } from './model';

const PAGE = 16;

export function PlaceSearch({ places, onVisit, onFiltering, projectFilter, children }: {
  places: readonly OfficePlace[];
  onVisit: (location: OfficeSelection, keyboard: boolean) => void;
  onFiltering: (active: boolean) => void;
  projectFilter?: ReactNode;
  children: ReactNode;
}) {
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<OfficeFilter>();
  const [limit, setLimit] = useState(PAGE);
  const count = places.filter((place) => place.state === 'needs-you').length;
  const breaks = places.filter((place) => place.break).length;
  const filtering = !!filter || !!query.trim();
  const matches = filtering ? findPlaces(places, query, filter) : [];
  const toggle = (choice: OfficeFilter) => {
    onFiltering(filter !== choice || !!query.trim());
    setFilter(filter === choice ? undefined : choice);
    setLimit(PAGE);
  };
  const visit = (location: OfficeSelection, keyboard: boolean) => {
    setQuery('');
    setFilter(undefined);
    setLimit(PAGE);
    onVisit(location, keyboard);
  };

  return <>
    <div className="office-find">
      <form className="office-search" onSubmit={(event) => {
        event.preventDefault();
        const first = matches[0];
        if (first) visit(first.location, true);
      }}>
        <Icon name="search" />
        <input type="search" maxLength={128} aria-label={t('office-search')} placeholder={t('office-search-short')} value={query} onChange={(event) => {
          onFiltering(!!filter || !!event.target.value.trim());
          setQuery(event.target.value);
          setLimit(PAGE);
        }} />
      </form>
      {projectFilter}
      <Menu label={t('office-filter-state')} align="end" className="kit-btn kit-btn--sm office-filter" items={() => [
        { id: 'waiting', label: t('office-waiting', { count }), checked: filter === 'waiting', run: () => toggle('waiting') },
        { label: t('office-breaks'), hint: String(breaks), checked: filter === 'garden', run: () => toggle('garden') },
      ]}>{t('office-filter-state')}<Icon name="chevronDown" /></Menu>
    </div>
    {filter && <button type="button" className="kit-btn kit-btn--sm office-clear" onClick={() => toggle(filter)}>
      {filter === 'waiting' ? t('office-waiting', { count }) : t('office-breaks')}<Icon name="close" />
      <span className="sr-only">{t('office-clear-filter')}</span>
    </button>}
    {!filtering ? children : <section className="office-section">
      {!matches.length && <p className="office-muted" role="status">{t('office-search-empty')}</p>}
      <ul className="office-list">
        {matches.slice(0, limit).map((place) => {
          const label = place.kind === 'machine' ? t('office-machine')
            : place.kind === 'floor' ? t('office-floor') : t('office-agent');
          const context = [label, place.kind !== 'machine' && place.machine, place.kind === 'agent' && place.floor]
            .filter(Boolean).join(' · ');
          return <li key={JSON.stringify(place.location)}>
            <button type="button" className="office-row office-result" title={[visible(place.name || t('office-workspace')), visible(context)].filter(Boolean).join(' · ')}
              onClick={(event) => visit(place.location, event.detail === 0)}>
              {place.state ? <span className="office-dot" data-state={place.state} /> : <Icon name={place.kind === 'machine' ? 'machine' : 'folder'} />}
              <MiddleEllipsis name={place.name || t('office-workspace')} />
              {place.state && <StateBadge state={place.state} />}
              <small>{label}
                {place.kind === 'agent' && place.floor && <MiddleEllipsis name={place.floor} />}
                {place.kind !== 'machine' && <MiddleEllipsis name={place.machine} />}
              </small>
            </button>
          </li>;
        })}
      </ul>
      {matches.length > limit && <div className="office-search-more">
        <p className="office-muted">{t('office-result-count', { count: limit, total: matches.length })}</p>
        <button type="button" className="kit-btn kit-btn--sm" onClick={() => setLimit(limit + PAGE)}>{t('office-show-more')}</button>
      </div>}
    </section>}
  </>;
}
