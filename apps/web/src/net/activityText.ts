// ADR-0161: an agent's activity line in this window's words ("Editing src/auth.rs"). Its path, tool or step are the agent's own words,
// already passed through `visible` (net/activity.ts): shown as plain text, never as markup.
import { t } from '../i18n';
import { activityWords, type ActivityV } from './activity';

/** The line in at most about `max` characters (the path or step is cut to fit; the verb is this window's). */
export function activityText(a: ActivityV, max = 44): string {
  const { id, args } = activityWords(a, Math.max(12, max - 10));
  return t(id, args);
}
