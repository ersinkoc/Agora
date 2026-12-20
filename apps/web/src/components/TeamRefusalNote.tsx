import { t } from '../i18n';
import { teamShared, teamWords, type TeamError } from '../net/teamActions';
import { Callout } from './kit';

/** A refused team change in a dialog or a row: the window's own words as a line (`className`), or the shared error words (t-11993) in a
 *  danger callout under "The team was not changed", so a long sentence reads as body text. `box` places the callout in a row. */
export function TeamRefusalNote({ error, className, box }: { error: TeamError; className: string; box?: string }) {
  const shared = teamShared(error);
  if (shared) {
    const note = <Callout tone="danger" icon="warn" title={t('team-refused-title')} alert>{shared}</Callout>;
    return box ? <div className={box}>{note}</div> : note;
  }
  return <p role="alert" className={className}>{teamWords(error)}</p>;
}
