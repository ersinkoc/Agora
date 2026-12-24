import { Icon } from '../components/Icon';
import { Mark } from '../components/StateBadge';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { agoShort } from '../net/time';
import { clipText, type OfficeChange } from './changes';
import type { UiState } from '../model';
import type { OfficeSelection } from './model';

/** How long ago a change was: "just now" under a minute (t-2949: never "0 sec"). */
export function changeAgo(atMs: number, now: number): string {
  return now - atMs < 60_000 ? t('office-changed-now') : agoShort(atMs, now);
}

// "Just now" (t-2535): the last few things that changed, from rows the window already holds. A task's title, an agent's name and a
// message are untrusted text; the words for a state or a column come from Fluent. Office round 5: a state's row says what the agent does
// in it (`doing`, the line its desk tag says: its task; untrusted too) while that state is still its own: "Fix the login · 3 min" beside
// Working's mark (t-5498: one line, the state's word read out).
export function ChangeList({ changes, names, locations, now, onVisit, doing, limit = 4 }: {
  changes: readonly OfficeChange[];
  names: ReadonlyMap<string, string>;
  locations: ReadonlyMap<string, OfficeSelection>;
  now: number;
  onVisit: (location: OfficeSelection) => void;
  doing?: (agentId: string, state: UiState) => string | undefined;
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
          : change.earlier ? <Icon name="history" />
          // t-4478: a state's mark in that state's colour (Working blue, ADR-0102), as on every other surface.
          : <span className={`state state--${change.kind === 'approval' ? 'needs-you' : state}`} data-change-mark=""><Mark state={change.kind === 'approval' ? 'needs-you' : state} /></span>;
        const main = change.kind === 'task'
          ? <span dir="auto">{visible(change.title || t('board-task-untitled'))}</span>
          : change.kind === 'message'
            ? <MessageRoute from={visible(change.from ?? '')} to={visible(change.to ?? '')} />
            : <span dir="auto">{visible(name || t('state-unknown'))}</span>;
        const what = change.kind === 'task' ? [name, t(`office-task-${change.status ?? 'open'}`)]
          : change.kind === 'approval' ? [t(change.earlier ? 'office-asked-earlier' : 'state-needs-you')]
            : change.kind === 'state' ? [change.agentId && doing ? visible(doing(change.agentId, state) ?? '') : undefined] : [];
        // t-5498: one line. A state's word is its mark's (said to a screen reader, and shown when the agent's line says nothing); a
        // message's words are in the row's title and read out, not drawn. The time stays whole at the line's end.
        const said = change.kind === 'state' ? t(`state-${state}`) : undefined;
        const text = change.kind === 'message' ? clipText(visible(change.text ?? ''), 80) : undefined;
        const note = what.filter(Boolean).join(' · ') || said || '';
        const hidden = [note !== said && said, text].filter(Boolean).join(' · ');
        const whole = [change.kind === 'task' ? visible(change.title || t('board-task-untitled'))
          : change.kind === 'message' ? t('office-message-route', { from: visible(change.from ?? ''), to: visible(change.to ?? '') })
            : visible(name || t('state-unknown')), said, text, ...what, when].filter(Boolean).join(' · ');
        const body = <>{icon}<span>{main}{hidden && <span className="sr-only">{` · ${hidden}`}</span>}<small>{note}{when && <>{note && ' '}<span
          className="office-change-when">{note ? `· ${when}` : when}</span></>}</small></span>
          {location && <Icon name="chevron" />}</>;
        return <li key={change.key}>
          {location ? <button type="button" className="office-row" title={whole} onClick={() => onVisit(location)}>{body}</button>
            : <div className="office-row" title={whole}>{body}</div>}
        </li>;
      })}
    </ul>
  </section>;
}

/** A message row's route on one line (audit round 3). Round 5: when it is too long, each name gives up its kind before the part that
 *  tells two agents of one kind apart (`acp-chat · mint` keeps `· mint`), so `acp-chat · mint → acp-chat · amber` reads
 *  `acp-ch… · mint → acp-ch… · amber`, not `… → acp-chat · am…`. t-4362: that part is never cut; where the two names do not fit beside
 *  each other with it, `→ receiver` takes a second line. A reader hears the whole route. */
export function MessageRoute({ from, to }: { from: string; to: string }) {
  return <span dir="auto" className="office-change-route" title={t('office-message-route', { from, to })}>
    <span className="sr-only">{t('office-message-route', { from, to })}</span>
    <span className="office-route-names" aria-hidden="true">
      <RouteName name={from} /><span className="office-route-to"><span className="office-route-arrow">{t('office-route-arrow')}</span><RouteName name={to} /></span>
    </span>
  </span>;
}

/** A name split at its last ` · ` (the window's `kind · colour`, or a name a person gave with one): the head may shorten, the tail
 *  (`· colour`, its space drawn by the style) stays whole. A name without one shortens at its end. */
export function routeNameParts(name: string): [head: string, tail: string] {
  const at = name.lastIndexOf(' · ');
  return at > 0 ? [name.slice(0, at), name.slice(at + 1)] : [name, ''];
}

function RouteName({ name }: { name: string }) {
  const [head, tail] = routeNameParts(name);
  // t-4362: the name never gets narrower than its colour word, whole, and the head's ellipsis (as an agent number keeps "#N", t-4239).
  const floor = tail ? { minWidth: `calc(${[...tail].length + 1}ch + 1.45em)` } : undefined;
  return <span className="office-route-name" style={floor}><span className="office-route-head">{head}</span>{tail && <span className="office-route-tail">{tail}</span>}</span>;
}
