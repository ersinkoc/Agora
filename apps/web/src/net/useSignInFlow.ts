// Signing in, as the sign-in screen does it wherever it is drawn: the window's own entry before the window loads (t-6575), and the
// window after a lock or a refused session. One flow, so both say the same and act the same.
// - A code or a passkey signs in; a refusal, too many tries or a busy hub is a notice (`signin-*`, `password-busy`).
// - A code in the address (`#code=...`) is removed from the address at once. It signs in at once unless the hub wants the screen
//   password from here: then it waits in the form (`linkCode`) for the password.
// - `info` says whether the hub asks this browser for the screen password (ADR-0067), read again whenever the session changes.
import { useCallback, useEffect, useState } from 'react';
import { signInWithPasskey } from './passkey';
import { clearReloadDrafts } from './reloadDrafts';
import { NO_PASSWORD, readCode, signIn, signInFromLink, type HubConnection, type SignInInfo } from './session';
import { useSignInInfo } from './useSignInInfo';

export interface SignInFlow {
  info: SignInInfo;
  refreshInfo: () => Promise<SignInInfo | undefined>;
  /** The locale id of what went wrong, if anything. */
  notice: string | undefined;
  /** A code from a `#code=` link that still needs the screen password: kept in the form, not submitted. */
  linkCode: string | undefined;
  trySignIn: (code: string, password?: string) => Promise<void>;
  trySignInPasskey: () => Promise<void>;
}

/** `hub`: the session there is now (the info is read again when it changes). `onSignedIn`: called once a sign-in stored its session. */
export function useSignInFlow(hub: HubConnection | undefined, onSignedIn: () => void): SignInFlow {
  const [notice, setNotice] = useState<string | undefined>();
  const [linkCode, setLinkCode] = useState<string | undefined>();
  const [info, refreshInfo] = useSignInInfo(hub);
  const trySignIn = useCallback(async (code: string, password?: string) => {
    const r = await signIn(code, password);
    if (r.ok) { clearReloadDrafts(); setNotice(undefined); onSignedIn(); return; }
    if (r.reason === 'busy') { setNotice('password-busy'); return; }
    setNotice(r.reason === 'refused' ? (password ? 'signin-refused-password' : 'signin-refused') : r.reason === 'too-many' ? 'signin-too-many' : 'signin-failed');
  }, [onSignedIn]);
  const trySignInPasskey = useCallback(async () => {
    const r = await signInWithPasskey();
    if (r.ok) { clearReloadDrafts(); setNotice(undefined); onSignedIn(); return; }
    if (r.reason === 'busy') { setNotice('password-busy'); return; }
    if (r.reason !== 'cancelled') setNotice(r.reason === 'too-many' ? 'signin-too-many' : 'signin-passkey-failed');
  }, [onSignedIn]);
  useEffect(() => {
    const { code, rest } = readCode(window.location.hash);
    if (code === undefined) return;
    window.history.replaceState(null, '', window.location.pathname + window.location.search + rest);
    // No stop flag (agora-86's review of F492): the code is read once and removed from the address, so under StrictMode's second mount
    // nothing would sign in; a sign-in or a code set after an unmount is harmless.
    void signInFromLink(code, async () => (await refreshInfo()) ?? NO_PASSWORD, (c) => { void trySignIn(c); }, setLinkCode);
  }, [trySignIn, refreshInfo]);
  return { info, refreshInfo, notice, linkCode, trySignIn, trySignInPasskey };
}
