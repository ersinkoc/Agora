import { Icon } from '../components/Icon';
import { Mark } from '../components/StateBadge';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { agoShort } from '../net/time';
import type { OfficeChange } from './changes';
import type { OfficeSelection } from './model';

// "Just now" (t-2535): the last few things that changed, from rows the window already holds. A task's title and an agent's name are
// untrusted text; the words for a state or a column come from Fluent.
export function ChangeList({ changes, names, locations, now, onVisit, limit = 4 }: {
  changes: readonly OfficeChange[];
  names: ReadonlyMap<string, string>;
  locations: ReadonlyMap<string, OfficeSelection>;
  now: number;
  onVisit: (location: OfficeSelection) => void;
  limit?: number;
}) {
  const shown = changes.slice(0, Math.max(0, limit));
  if (!shown.length) return null;
  return <section className="office-section office-changes">
    <h3>{t('office-just-now')}</h3>
    <ul className="office-list">
      {shown.map((change) => {
        const name = change.agentId ? names.get(change.agentId) : undefined;
        const location = change.agentId ? locations.get(change.agentId) : undefined;
        const when = agoShort(change.atMs, now);
        const state = change.state ?? 'unknown';
        const icon = change.kind === 'task' ? <Icon name="board" />
          : change.kind === 'approval' ? <Mark state="needs-you" /> : <Mark state={state} />;
        const main = change.kind === 'task'
          ? <span dir="auto">{visible(change.title || t('board-task-untitled'))}</span>
          : <span dir="auto">{visible(name || t('state-unknown'))}</span>;
        const note = change.kind === 'task'
          ? `${name ? `${name} · ` : ''}${t(`office-task-${change.status ?? 'open'}`)} · ${when}`
          : change.kind === 'approval' ? `${t('state-needs-you')} · ${when}` : `${t(`state-${state}`)} · ${when}`;
        const body = <>{icon}<span>{main}<small>{note}</small></span>{location && <Icon name="chevron" />}</>;
        return <li key={change.key}>
          {location ? <button type="button" className="office-row" onClick={() => onVisit(location)}>{body}</button>
            : <div className="office-row">{body}</div>}
        </li>;
      })}
    </ul>
  </section>;
}
