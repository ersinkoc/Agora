// Signing in, as the sign-in screen does it wherever it is drawn: the window's own entry before the window loads (t-6575), and the
// window after a lock or a refused session. One flow, so both say the same and act the same.
// - A code or a passkey signs in; a refusal, too many tries or a busy hub is a notice (`signin-*`, `password-busy`).
// - A code in the address (`#code=...`) is removed from the address at once. It signs in at once unless the hub wants the screen
//   password from here: then it waits in the form (`linkCode`) for the password.
// - `info` says whether the hub asks this browser for the screen password (ADR-0067), read again whenever the session changes.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { SignInApprovalModel } from '../components/pairChoice';
import { signInWithPasskey } from './passkey';
import { clearReloadDrafts } from './clearReloadDrafts';
import { askToSignIn, browserName, cancelApproval, NO_PASSWORD, pollApproval, readCode, rememberToken, signIn, signInFromLink, type Approval, type HubConnection, type SignInInfo } from './session';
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
  /** This browser asked the owner to approve it (A5.1): the number to compare, and where the request stands. */
  approval: SignInApprovalModel | undefined;
  askOwner: () => Promise<void>;
}

/** `hub`: the session there is now (the info is read again when it changes). `onSignedIn`: called once a sign-in stored its session. */
export function useSignInFlow(hub: HubConnection | undefined, onSignedIn: () => void): SignInFlow {
  const [notice, setNotice] = useState<string | undefined>();
  const [linkCode, setLinkCode] = useState<string | undefined>();
  const [info, refreshInfo] = useSignInInfo(hub);
  const [approval, setApproval] = useState<SignInApprovalModel | undefined>();
  const asked = useRef<Approval | undefined>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const askGen = useRef(0);
  const stop = useCallback(() => { askGen.current += 1; clearTimeout(timer.current); const a = asked.current; asked.current = undefined; if (a) cancelApproval(a); }, []);
  const askOwner = useCallback(async () => {
    stop();
    const gen = askGen.current;
    // A5.2: this browser's own key goes with the request, so the owner can trust it in the same press. A browser that cannot make one
    // (no key store, no WebCrypto) still asks, for the sign-in alone.
    let proof: import('../gen/agora.js').agora.v1.IDeviceRegister | undefined;
    let print: string | undefined;
    try {
      if (typeof indexedDB === 'undefined') throw new Error('no key store');
      // Loaded only now: the sign-in entry stays small (its own size budget), and the key code is needed only when someone asks.
      const [{ indexedDbStore, thisDevice }, { fingerprint, signRegistration }] = await Promise.all([import('./approval'), import('./devices')]);
      const store = indexedDbStore();
      if (store) {
        const device = await thisDevice(store);
        proof = await signRegistration(device, browserName(), Date.now());
        print = await fingerprint(proof.publicKey ?? new Uint8Array());
      }
    } catch { proof = undefined; print = undefined; }
    if (askGen.current !== gen) return;
    const r = await askToSignIn(browserName(), fetch, proof);
    if (askGen.current !== gen) { if (r.ok) cancelApproval(r.approval); return; }
    if (!r.ok) { setApproval(undefined); setNotice(r.reason === 'too-many' ? 'signin-ask-too-many' : 'signin-failed'); return; }
    const a = r.approval;
    asked.current = a; setNotice(undefined); setApproval({ number: a.number, fingerprint: print, state: 'waiting' });
    const poll = async () => {
      const ans = await pollApproval(a);
      if (asked.current !== a) return;
      if (ans.state === 'approved') { asked.current = undefined; rememberToken(ans.token); clearReloadDrafts(); onSignedIn(); return; }
      if (ans.state === 'denied' || ans.state === 'expired' || ans.state === 'gone') { asked.current = undefined; setApproval({ number: a.number, fingerprint: print, state: ans.state === 'denied' ? 'denied' : 'expired' }); return; }
      timer.current = setTimeout(() => { void poll(); }, (ans.state === 'retry' ? ans.seconds : 2.5) * 1000);
    };
    timer.current = setTimeout(() => { void poll(); }, 2500);
  }, [onSignedIn, stop]);
  useEffect(() => stop, [stop]);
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
  return { info, refreshInfo, notice, linkCode, trySignIn, trySignInPasskey, approval, askOwner };
}
