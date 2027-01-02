// The owner's side of pairing in the window (ADR-0065): holds the cards in React state (memory only: nothing here touches localStorage,
// sessionStorage, the console or the page title), asks the hub whether this session is the owner's, and sends the owner's answers.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PairAnswer } from '../components/PairRequest';
import type { Device } from './approval';
import { signEndorsement } from './devices';
import { mayBeDone } from './errorText';
import type { PairingUi } from '../components/Pairing';
import type { Live, LinkState } from './live';
import type { View } from './view';
import { finishJoined, applyPairNote, emptyPairState, shownCards, shownRecent, type PairCard, type PairNote, type PairOwner, type PairWindow } from './pairing';
import { ownerOfRole, type PersonRole } from './role';

const code = (e: unknown): string => (e as { code?: string }).code ?? '';
const windowOf = (s: { open?: boolean | null; closesAtMs?: unknown; pending?: number | null } | null | undefined): PairWindow | undefined =>
  s ? { open: !!s.open, closesAtMs: Number(String(s.closesAtMs ?? 0)), pending: s.pending ?? 0 } : undefined;

/** How often the switch's state is read again while the owner has the window open (the hub closes it by itself after 10 minutes). */
export const WINDOW_POLL_MS = 20_000;

/** t-18853: what a refused answer says about a request that was already answered. Allowed before and denied now: whoever asked may be in, so
 *  the card says where that is undone. A request the hub no longer holds does not tell how it ended. */
function before(e: { code?: string; params?: Record<string, string> }, kind: PairCard['kind'], approve: boolean): PairAnswer | undefined {
  // Only a request nobody was let in by runs out, so this one is certain.
  if (e.code === 'pair.expired') return 'before-expired';
  if (e.code === 'pair.unknown' || e.code === 'pair.closed') return 'before-over';
  if (e.code !== 'pair.state') return undefined;
  switch (e.params?.state) {
    case 'approved': return approve ? 'before-allowed' : kind === 'machine' ? 'before-allowed-machine' : 'before-allowed-browser';
    case 'denied': return 'before-denied';
    case 'expired': return 'before-expired';
    case 'closed': return 'before-over';
    default: return undefined;
  }
}

export function usePairing(api: Live | undefined, link: LinkState, role: PersonRole = 'unspecified', loopbackOnly?: boolean, signer?: Device, fleet?: Pick<View, 'nodes' | 'pos'>): { ui: PairingUi | undefined; owner: PairOwner; dispatch: (n: PairNote) => void } {
  const [state, setState] = useState(emptyPairState);
  const dispatch = useCallback((n: PairNote) => setState((s) => applyPairNote(s, n)), []);
  // A new hub connection starts from nothing: what the last session knew is not carried over.
  const apiRef = useRef(api);
  apiRef.current = api;
  useEffect(() => { setState(emptyPairState()); }, [api]);

  // Is this session the owner's? The hub answers `PairStatus` to the owner only; everyone else gets `auth.forbidden`. That answer is
  // final for the connection (a change of role or grants ends it, and a new connection asks again), so a window that is not the owner's
  // stops asking: each refusal is a row in the owner's Activity (#904). ADR-0106: a hub that names the role in its `Welcome` is not
  // asked for a member or a viewer at all; the owner's window still asks, to learn whether pairing is on.
  const live = link === 'live';
  const known = ownerOfRole(role);
  useEffect(() => {
    if (!api || !live) return;
    if (known) { dispatch({ type: 'owner', owner: known }); return; }
    let stop = false;
    let timer: ReturnType<typeof setInterval> | undefined;
    const read = () => api.command('', { pairStatus: {} }).then((ok) => {
      if (stop) return;
      dispatch({ type: 'owner', owner: 'yes' });
      dispatch({ type: 'window', window: windowOf(ok.pairStatus) });
    }).catch((e: unknown) => {
      if (stop) return;
      if (code(e) === 'auth.forbidden') { dispatch({ type: 'owner', owner: 'no' }); clearInterval(timer); }
      else if (code(e) === 'protocol.capability_missing') { dispatch({ type: 'owner', owner: 'unavailable' }); clearInterval(timer); }
    });
    void read();
    timer = setInterval(() => { void read(); }, WINDOW_POLL_MS);
    return () => { stop = true; clearInterval(timer); };
  }, [api, live, known, dispatch]);

  const signerRef = useRef(signer);
  signerRef.current = signer;
  const onAnswer = useCallback(async (card: PairCard, approve: boolean, replace: boolean, alsoTrust = false): Promise<PairAnswer> => {
    if (!api) return 'failed';
    const current = api;
    // A5.2: "also trust it" signs, with this window's own trusted device, an endorsement of exactly the device on the card, for every
    // machine of the person. It goes with the approval; the hub refuses the approval when it cannot carry the trust, and the card stays.
    const trusting = approve && alsoTrust && !!card.device && !!signerRef.current;
    try {
      const endorsement = trusting && card.device && signerRef.current
        ? await signEndorsement(signerRef.current, { deviceId: card.device.deviceId, publicKey: card.device.publicKey, name: card.device.name }, [], Date.now())
        : undefined;
      await current.command('', approve ? { pairApprove: { pairId: card.pairId, replace: replace && !!card.nameTaken, ...(endorsement ? { endorsement } : {}) } } : { pairDeny: { pairId: card.pairId } });
      return 'ok';
    } catch (e) {
      // Nobody knows whether it arrived, also when the connection went with it: asked before anything else.
      if (mayBeDone(e)) return 'unanswered';
      if (apiRef.current !== current) return 'failed';
      // The hub keeps the request open and says the name already belongs to a machine: the card then asks about Replace.
      const c = e as { code?: string; params?: Record<string, string> };
      if (c.code === 'pair.state' && c.params?.state === 'name_in_use') { dispatch({ type: 'name-taken', id: card.id }); return 'taken'; }
      return before(c, card.kind, approve) ?? (trusting ? 'trust-failed' : 'failed');
    }
  }, [api, dispatch]);
  const onOpen = useCallback(async (): Promise<boolean> => {
    if (!api) return false;
    const current = api;
    try {
      const ok = await current.command('', { pairOpen: {} });
      if (apiRef.current !== current) return false;
      dispatch({ type: 'window', window: windowOf(ok.pairStatus) });
      return true;
    } catch (e) { if (mayBeDone(e)) throw e; return false; }
  }, [api, dispatch]);
  const onClose = useCallback(async (): Promise<boolean> => {
    if (!api) return false;
    const current = api;
    try {
      await current.command('', { pairClose: {} });
      if (apiRef.current !== current) return false;
      dispatch({ type: 'window', window: { open: false, closesAtMs: 0, pending: 0 } });
      return true;
    } catch (e) { if (mayBeDone(e)) throw e; return false; }
  }, [api, dispatch]);

  const nodes = state.recent.length ? fleet?.nodes : undefined;
  const position = nodes && fleet?.pos;
  useEffect(() => {
    if (nodes) setState(previous => finishJoined(previous, nodes));
  }, [nodes, position, state.recent]);

  const ui = useMemo<PairingUi | undefined>(() => (state.owner === 'yes' ? {
    cards: shownCards(state), recent: shownRecent(state, Date.now(), nodes), window: state.window, offline: !live, loopbackOnly, canTrust: !!signer, onAnswer, onOpen, onClose,
  } : undefined), [state, nodes, position, live, loopbackOnly, signer, onAnswer, onOpen, onClose]);
  return { ui, owner: state.owner, dispatch };
}
