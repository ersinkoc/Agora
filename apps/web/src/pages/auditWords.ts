// The Activity log's own words, in both languages: they come with its page, never with the sign-in or the window
// (docs/design/performance.md, "A rarely opened card brings its own words"). Importing this file adds them once.
import en from '../../../../locales/en/audit.ftl?raw';
import tr from '../../../../locales/tr/audit.ftl?raw';
import { addWords } from '../i18n';

addWords('en', en);
addWords('tr', tr);

/** The locale key for an action's name: `AgentStop` → `audit-action-agentstop`, `user.add` → `audit-action-user-add`. */
export const actionKey = (action: string): string => `audit-action-${action.replace(/[._]/g, '-').toLowerCase()}`;
