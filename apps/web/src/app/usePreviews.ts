import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPreviewReviewSession } from '../components/previewReviewSession';
import { askEntry, forwardOf, ofRunningAgents, signPreviewOpen, withBrowserPorts, type Forward, type PreviewSuggestion } from '../net/preview';
import { takenLink, type OpenUrlOffer } from '../net/openUrl';
import type { OpenBrowser } from '../net/browsers';
import { LINK_FEATURES } from '../terminal/links';
import { BOUND_PREVIEW_FEEDBACK, previewFeedbackApi, sameRun } from '../net/previewFeedback';
import { ownsMachines, type PersonRole } from '../net/role';
import type { Live } from '../net/live';
import type { View } from '../net/view';
import type { Device } from '../net/approval';
import type { HubConnection } from '../net/session';

// ADR-0088: the Preview pane. The forwards each machine had open when this window connected (asked once per machine), joined with
// what the machines announce since (the hub sends a forward's changes to the person who opened it); open, close and enter.
// `onlineNodes` as for `useKnownKinds`. Undefined while previews are not allowed here (not an owner, not connected, no hub).
// The machines are asked only once the Preview pane is shown in this window (`want`): every `PreviewList` is a row in Activity, and a
// window that never shows the pane has no use for the answer (real-machine run 2026-12-03: the rows crowded out real actions).
const suggestionKey = (s: PreviewSuggestion) => `${s.node}\u0000${s.port}\u0000${s.atMs}`;
// ADR-0196 (B): an offer dismissed here stays dismissed through its renewals (the same machine, agent and offer).
const offerKey = (o: OpenUrlOffer) => `${o.agentId}\u0000${o.offerId}`;

export function usePreviews(hub: HubConnection | undefined, api: Live | undefined, live: View | undefined, role: PersonRole, device: Device | undefined, onlineNodes: string, hubBoundFeedback = false, reviewContext = '') {
  const reviewSession = useMemo(createPreviewReviewSession, [hub?.url, hub?.token, role, device?.id, reviewContext]);
  const viewed = live !== undefined;
  const [listedForwards, setListedForwards] = useState<Forward[]>([]);
  const askedForwards = useRef<Set<string> | undefined>(undefined);
  const [wanted, setWanted] = useState(false);
  const want = useCallback(() => setWanted(true), []);
  // Suggestions the person dismissed in this window, by machine, port and time: a newer one for the port shows again.
  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(() => new Set());
  const dismiss = useCallback((s: PreviewSuggestion) => setDismissed((d) => new Set(d).add(suggestionKey(s))), []);
  const [offersDismissed, setOffersDismissed] = useState<ReadonlySet<string>>(() => new Set());
  const dismissOffer = useCallback((o: OpenUrlOffer) => setOffersDismissed((d) => new Set(d).add(offerKey(o))), []);
  // The newest suggestion the pane has shown, per machine and by the suggestion's own time: that is the machine's clock, so no clock is
  // compared with this window's or with another machine's (t-10963).
  const [seenMs, setSeenMs] = useState<ReadonlyMap<string, number>>(() => new Map());
  const markSeen = useCallback((node: string, upTo: number) => setSeenMs((m) => (upTo > (m.get(node) ?? 0) ? new Map(m).set(node, upTo) : m)), []);
  const mayPreview = !!(hub && api && viewed && ownsMachines(role));
  const canSend = mayPreview && role === 'owner' && hubBoundFeedback;
  const feedbackAuthority = useRef({ api, canSend, device, live });
  useLayoutEffect(() => { feedbackAuthority.current = { api, canSend, device, live }; });
  const feedback = useMemo(() => {
    if (!canSend || !api || !device) return undefined;
    const canRead = (node: string) => {
      const current = feedbackAuthority.current;
      const machine = current.live?.nodes.get(node);
      return current.canSend && current.api === api && current.device === device
        && !!machine?.online && !!machine.capabilities?.includes(BOUND_PREVIEW_FEEDBACK);
    };
    return previewFeedbackApi(api.command, device, (destination) => {
      const agent = feedbackAuthority.current.live?.agents.get(`${destination.node}/${destination.agentId}`);
      return canRead(destination.node) && !!agent?.running && !!agent.kind && agent.kind !== 'shell'
        && agent.nodeId === destination.node && sameRun(agent.runId, destination.runId);
    }, canRead);
  }, [api, canSend, device]);
  // Lookups belong to this client and its preview access. A different set of online machines can start more lookups
  // while earlier ones are still pending.
  useEffect(() => {
    askedForwards.current = mayPreview ? new Set() : undefined;
    setListedForwards([]);
    return () => { askedForwards.current = undefined; };
  }, [hub, api, mayPreview]);
  useEffect(() => {
    const asked = askedForwards.current;
    if (!asked || !api || !wanted) return;
    for (const node of onlineNodes.split('\n').filter(Boolean)) {
      if (asked.has(node)) continue;
      asked.add(node);
      api.command(node, { previewList: {} }).then((ok) => {
        if (askedForwards.current !== asked) return;
        const got = (ok.previewList?.forwards ?? []).map((f) => forwardOf(node, f)).filter((f): f is Forward => !!f);
        setListedForwards((prev) => [...prev.filter((f) => f.node !== node), ...got]);
      }, () => { asked.delete(node); });
    }
  }, [hub, api, mayPreview, onlineNodes, wanted]);
  // A forward that passes its end without a word from its machine leaves the pane then: one timer to the earliest end.
  const [previewTick, setPreviewTick] = useState(0);
  const previews = useMemo(() => {
    if (!mayPreview || !api || !hub || !live) return undefined;
    const now = Date.now();
    const announced = (live.forwards ?? []).filter((f) => f.endsMs <= 0 || f.endsMs > now);
    const ended = live.forwardsEnded ?? new Set<string>();
    const key = (f: Forward) => `${f.node}/${f.id}`;
    const seen = new Set(announced.map(key));
    const forwards = [...announced, ...listedForwards.filter((f) => !seen.has(key(f)) && !ended.has(key(f)) && (f.endsMs <= 0 || f.endsMs > now))];
    const failure = (e: unknown) => {
      const err = e as { code?: unknown; params?: Record<string, unknown> };
      return { ok: false as const, code: typeof err?.code === 'string' ? err.code : 'unavailable', reason: typeof err?.params?.reason === 'string' ? err.params.reason : '' };
    };
    // ADR-0196 (B): a live offer ends on its machine's clock; a window's clock that runs behind keeps it a little longer, and the take
    // then says it ended.
    const offers = (live.openUrlOffers ?? []).filter((o) => o.expiresAtMs > now && !offersDismissed.has(offerKey(o)));
    // A loopback offer is a port of the agent's machine: the Preview pane shows its card (A1), and its line in the pane says Preview.
    const fromOpen = offers.filter((o) => o.loopback).map((o): PreviewSuggestion => ({ node: o.node, agentId: o.agentId, port: o.port, note: '', atMs: o.atMs, fromOpen: true }));
    // A machine that is away can close none, and its ports answer nothing: its browsers show again with it.
    const browsers = (live.browsers ?? []).filter((b) => live.nodes?.get(b.node)?.online);
    const suggestions = ofRunningAgents(withBrowserPorts([...(live.previewSuggestions ?? []), ...fromOpen.filter((s) => !(live.previewSuggestions ?? []).some((x) => x.node === s.node && x.port === s.port))], browsers),
      (agentId) => live.agents?.get(agentId)?.running)
      .filter((s) => !dismissed.has(suggestionKey(s)));
    return {
      state: { forwards, announced: seen, suggestions, offers, browsers, unseen: suggestions.some((s) => s.atMs > (seenMs.get(s.node) ?? 0)), seenMs, device: device?.id, hostname: window.location.hostname },
      actions: {
        take: async (o: OpenUrlOffer) => {
          try {
            const ok = await api.command(o.node, { openUrlTake: { agentId: o.agentId.slice(o.node.length + 1), offerId: o.offerId } });
            const href = takenLink(o, String(ok.openUrlTaken?.url ?? ''));
            if (!href) return { ok: false as const, code: 'unavailable', reason: '' };
            // Never with this window as its opener: the address is the program's, not the person's.
            window.open(href, '_blank', LINK_FEATURES);
            // Opened: the line goes on to the agent's next offer.
            dismissOffer(o);
            return { ok: true as const };
          } catch (e) { return failure(e); }
        },
        dismissOffer,
        // ADR-0196 (D2): ends the browser on its machine, which checks it is still that browser in that agent's tree; the agent keeps running.
        closeBrowser: async (b: OpenBrowser) => {
          try {
            await api.command(b.node, { browserClose: { agentId: b.agentId.slice(b.node.length + 1), browserId: b.browserId } });
            return { ok: true as const };
          } catch (e) { return failure(e); }
        },
        open: async (node: string, port: number, expiresSeconds: number) => {
          if (!device) return { ok: false as const, code: 'approval.signature_invalid', reason: '' };
          try {
            const authorization = await signPreviewOpen(device, node, port, expiresSeconds);
            const ok = await api.command(node, { previewOpen: { port, expiresSeconds, authorization } });
            const forward = forwardOf(node, ok.previewOpen?.forward);
            if (!forward) return { ok: false as const, code: 'unavailable', reason: '' };
            setListedForwards((prev) => [...prev.filter((f) => key(f) !== key(forward)), forward]);
            return { ok: true as const, forward };
          } catch (e) { return failure(e); }
        },
        close: async (f: Forward) => {
          try { await api.command(f.node, { previewClose: { forwardId: f.id } }); setListedForwards((prev) => prev.filter((x) => key(x) !== key(f))); return undefined; }
          catch (e) { return failure(e).code; }
        },
        enter: (f: Forward, mirrored?: boolean) => askEntry(hub.token, f.node, f.id, undefined, mirrored),
        want,
        feedback,
        reviewSession,
        dismiss,
        seen: markSeen,
      },
    };
  }, [mayPreview, api, hub, live, listedForwards, device, previewTick, want, feedback, reviewSession, dismiss, dismissed, dismissOffer, offersDismissed, markSeen, seenMs]); // eslint-disable-line react-hooks/exhaustive-deps
  const nextPreviewEnd = Math.min(
    previews?.state.forwards.reduce((m, f) => (f.endsMs > 0 && f.endsMs < m ? f.endsMs : m), Number.POSITIVE_INFINITY) ?? Number.POSITIVE_INFINITY,
    previews?.state.offers?.reduce((m, o) => Math.min(m, o.expiresAtMs), Number.POSITIVE_INFINITY) ?? Number.POSITIVE_INFINITY,
  );
  useEffect(() => {
    if (!Number.isFinite(nextPreviewEnd)) return;
    const timer = window.setTimeout(() => setPreviewTick((n) => n + 1), Math.max(0, nextPreviewEnd - Date.now()) + 50);
    return () => window.clearTimeout(timer);
  }, [nextPreviewEnd]);
  return previews;
}
