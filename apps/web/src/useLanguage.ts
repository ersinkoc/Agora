import { useSyncExternalStore } from 'react';
import { getLanguage, subscribeLanguage } from './i18n';

/** The window's language, and a redraw when it changes. A memo component's props do not change with the language, so one that shows
 *  words calls this: otherwise it keeps the old language's words after a choice in Settings until something else redraws it. */
export const useLanguage = (): string => useSyncExternalStore(subscribeLanguage, getLanguage, getLanguage);
