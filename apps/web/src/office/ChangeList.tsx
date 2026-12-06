import { Icon } from '../components/Icon';
import { Mark } from '../components/StateBadge';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { agoShort } from '../net/time';
import { clipText, type OfficeChange } from './changes';
import type { OfficeSelection } from './model';

/** How long ago a change was: "just now" under a minute (t-2949: never "0 sec"). */
export function changeAgo(atMs: number, now: number): string {
  return now - atMs < 60_000 ? t('office-changed-now') : agoShort(atMs, now);
}

// "Just now" (t-2535): the last few things that changed, from rows the window already holds. A task's title, an agent's name and a
// message are untrusted text; the words for a state or a column come from Fluent.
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
        const when = change.undated ? undefined : changeAgo(change.atMs, now);
        const state = change.state ?? 'unknown';
        const icon = change.kind === 'task' ? <Icon name="board" /> : change.kind === 'message' ? <Icon name="chat" />
          : change.kind === 'approval' ? <Mark state="needs-you" /> : <Mark state={state} />;
        const main = change.kind === 'task'
          ? <span dir="auto">{visible(change.title || t('board-task-untitled'))}</span>
          : change.kind === 'message'
            ? <span dir="auto" className="office-change-route">{t('office-message-route', { from: visible(change.from ?? ''), to: visible(change.to ?? '') })}</span>
            : <span dir="auto">{visible(name || t('state-unknown'))}</span>;
        const what = change.kind === 'task' ? [name, t(`office-task-${change.status ?? 'open'}`)]
          : change.kind === 'message' ? [clipText(visible(change.text ?? ''), 80)]
            : [t(change.kind === 'approval' ? 'state-needs-you' : `state-${state}`)];
        const note = [...what, when].filter(Boolean).join(' · ');
        const body = <>{icon}<span>{main}<small>{note}</small></span>{location && <Icon name="chevron" />}</>;
        return <li key={change.key}>
          {location ? <button type="button" className="office-row" onClick={() => onVisit(location)}>{body}</button>
            : <div className="office-row">{body}</div>}
        </li>;
      })}
    </ul>
  </section>;
}
