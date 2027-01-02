// The sign-in screen as the window's own entry draws it, before the window itself loads (t-6575; measured in
// docs/reviews/2026-12-12-sign-in-entry-and-first-render.md: the sign-in page at 4× CPU went from 982 to 478 ms). A browser with no
// session gets this screen from the small entry chunk; the window is a chunk of its own, loaded in idle time once the form is drawn
// and shown once the sign-in stored its session. The window draws the same screen after a lock or a refused session (`useSignInFlow`).
import { askAnew } from './net/reloadPage';
import { useEffect, useSyncExternalStore } from 'react';
import { afterPaint } from './net/afterPaint';
import { getLanguage, subscribeLanguage, t } from './i18n';
import { passkeysSupported } from './net/passkey';
import { useSignInFlow } from './net/useSignInFlow';
import { SignInPage } from './pages/SignIn';
import { Button } from './components/kit/Button';
import { Callout } from './components/kit/Callout';
import type { WindowState } from './windowStart';

/** Whether the entry draws the sign-in screen itself: no session stored, and not a page the window draws without one (the demo and
 *  the gallery, which the window decides on) nor the development server (which shows the demo window). Everything else is the
 *  window's to decide, as before. */
export function signInFirst(hash: string, session: boolean, dev: boolean): boolean {
  return !session && !dev && hash !== '#/demo' && !hash.startsWith('#/gallery');
}

/** `onSignedIn`: the session is stored; show the window. `prefetch`: start loading the window's chunk. */
export function SignInRoot({ onSignedIn, prefetch }: { onSignedIn: () => void; prefetch: () => void }) {
  // Drawn again in the language chosen on the form.
  useSyncExternalStore(subscribeLanguage, getLanguage);
  const { info, notice, linkCode, trySignIn, trySignInPasskey, approval, askOwner } = useSignInFlow(undefined, onSignedIn);
  useEffect(() => afterPaint(prefetch), [prefetch]);
  return <SignInPage onSubmit={trySignIn} onPasskey={passkeysSupported() ? trySignInPasskey : undefined} notice={notice ? t(notice) : undefined}
    passwordRequired={info.passwordRequired} key={linkCode ?? ''} initialCode={linkCode} approval={approval} onAsk={() => { void askOwner(); }} onAskAgain={() => { void askOwner(); }} />;
}

/** The window could not be loaded, and why (`openWindow`): the hub was updated while the screen was open, so the file's name changed; the hub
 *  does not answer; or it answers and the window still did not come. Nothing reloads by itself, so a window that stays missing cannot loop;
 *  the session is stored, so the reload opens the window. */
export function WindowMissing({ state, again, reload = () => askAnew(() => window.location.reload()) }: { state: WindowState; again: () => void; reload?: () => void }) {
  useSyncExternalStore(subscribeLanguage, getLanguage);
  const away = state === 'away';
  return <main className="signin" data-window-missing={state}><section className="signin__card">
    <Callout icon={state === 'updated' ? 'download' : away ? 'info' : 'warn'} title={t(state === 'updated' ? 'app-updated' : away ? 'link-offline' : 'window-lost')} alert
      actions={<Button variant="primary" onClick={away ? again : reload}>{t(away ? 'link-retry' : 'app-updated-reload')}</Button>}>
      {state === 'lost' && <p className="m-0">{t('window-lost-hint')}</p>}
    </Callout>
  </section></main>;
}
