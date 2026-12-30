// "Tell me when" (Settings, Notifications): one choice for the sounds, the app's notifications and the window's own line, read from and
// written to the two stores the sounds and the app's notifications keep.
import { desktopNotifyPrefs, type DesktopNotifyPrefs } from './desktopNotify';
import { soundPrefs } from './sounds';

/** In the app on when either tells, in a browser the sounds' choice alone (`app` undefined). */
export const tellsWhen = (sound: { finished: boolean; needsYou: boolean }, app: DesktopNotifyPrefs | undefined, key: 'finished' | 'needsYou'): boolean =>
  sound[key] || (app?.[key] ?? false);
export const setTellsWhen = (key: 'finished' | 'needsYou', on: boolean): void => { soundPrefs.set({ [key]: on }); desktopNotifyPrefs.set({ [key]: on }); };
