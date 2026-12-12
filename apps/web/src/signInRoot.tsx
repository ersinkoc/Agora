// The sign-in screen as the window's own entry draws it, before the window itself loads (t-6575; measured in
// docs/reviews/2026-12-12-sign-in-entry-and-first-render.md: the sign-in page at 4× CPU went from 982 to 478 ms). A browser with no
// session gets this screen from the small entry chunk; the window is a chunk of its own, loaded in idle time once the form is drawn
// and shown once the sign-in stored its session. The window draws the same screen after a lock or a refused session (`useSignInFlow`).
import { useEffect, useSyncExternalStore } from 'react';
import { getLanguage, subscribeLanguage, t } from './i18n';
import { passkeysSupported } from './net/passkey';
import { useSignInFlow } from './net/useSignInFlow';
import { SignInPage } from './pages/SignIn';
import { Button } from './components/kit/Button';
import { Callout } from './components/kit/Callout';

/** Whether the entry draws the sign-in screen itself: no session stored, and not a page the window draws without one (the demo and
 *  the gallery, which the window decides on) nor the development server (which shows the demo window). Everything else is the
 *  window's to decide, as before. */
export function signInFirst(hash: string, session: boolean, dev: boolean): boolean {
  return !session && !dev && hash !== '#/demo' && !hash.startsWith('#/gallery');
}

type Timers = Pick<Window, 'setTimeout' | 'clearTimeout' | 'requestAnimationFrame' | 'cancelAnimationFrame'> & Partial<Pick<Window, 'requestIdleCallback' | 'cancelIdleCallback'>>;

/** Runs `run` once the frame being drawn is on the screen and the browser is idle: two frames first (the first frame callback comes
 *  before the frame that draws the page, and an idle period can come before that frame is shown), then `requestIdleCallback` where
 *  there is one (WebKit has none: a short timer). Returns its cancel. */
export function afterPaint(run: () => void, w: Timers = window): () => void {
  let cancel = () => {};
  const idle = () => {
    if (w.requestIdleCallback && w.cancelIdleCallback) {
      const id = w.requestIdleCallback(run, { timeout: 2000 });
      cancel = () => w.cancelIdleCallback?.(id);
    } else {
      const id = w.setTimeout(run, 200);
      cancel = () => w.clearTimeout(id);
    }
  };
  const first = w.requestAnimationFrame(() => {
    const second = w.requestAnimationFrame(idle);
    cancel = () => w.cancelAnimationFrame(second);
  });
  cancel = () => w.cancelAnimationFrame(first);
  return () => cancel();
}

/** `onSignedIn`: the session is stored; show the window. `prefetch`: start loading the window's chunk. */
export function SignInRoot({ onSignedIn, prefetch }: { onSignedIn: () => void; prefetch: () => void }) {
  // Drawn again in the language chosen on the form.
  useSyncExternalStore(subscribeLanguage, getLanguage);
  const { info, notice, linkCode, trySignIn, trySignInPasskey } = useSignInFlow(undefined, onSignedIn);
  useEffect(() => afterPaint(prefetch), [prefetch]);
  return <SignInPage onSubmit={trySignIn} onPasskey={passkeysSupported() ? trySignInPasskey : undefined} notice={notice ? t(notice) : undefined}
    passwordRequired={info.passwordRequired} key={linkCode ?? ''} initialCode={linkCode} />;
}

/** The window's chunk could not be loaded after the sign-in (the hub was updated while the screen was open, so its file name changed,
 *  or the network went): the window's own words for a missing part (t-5444), with Reload. Nothing reloads by itself, so a chunk that
 *  stays missing cannot loop; the session is stored, so the reload opens the window. */
export function WindowMissing({ reload = () => window.location.reload() }: { reload?: () => void }) {
  useSyncExternalStore(subscribeLanguage, getLanguage);
  return <main className="signin"><section className="signin__card">
    <Callout icon="download" title={t('app-updated')} alert actions={<Button variant="primary" onClick={reload}>{t('app-updated-reload')}</Button>} />
  </section></main>;
}
