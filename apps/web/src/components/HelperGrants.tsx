import { useCallback, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { plainText } from '../net/agentKinds';

// A live "more helpers like this" permission of one agent (ADR-0057), as its machine lists it.
export interface HelperGrant {
  id: string; kind: string; folder: string; remaining: number;
  /** ADR-0119: a standing grant another machine gave (and keeps): that machine, its name, and how many may run at once there. */
  machine?: string; machineName?: string; max?: number;
  /** ADR-0119: listed on the machine that keeps it: who it lets ask (`<agent> on <machine>`). */
  from?: string;
  /** t-6495: the kind's name, as the machine it starts on lists its kinds (Start an agent reads the same list). The line shows `kind`
   *  until it comes, and keeps it when it never does. */
  kindName?: Promise<string | undefined> | undefined;
}

// ADR-0057: what an agent may still start without asking, with a way to take it back. Shown for an agent that has helpers.
// t-5476: while the hub link is down the window cannot ask the machine, which is no failure of the helpers: nothing is read, the last
// list stays as it was with Revoke disabled, and no "Could not read or change" line shows, even for a read or revoke that was on its
// way when the link went. Back live, the list is read again; a failure while live says so as before.
export function HelperGrants({ view, list, revoke, refresh, live = true }: {
  /** Whose permissions these are (the agent's id): the view a revoke belongs to. The functions may be new on every render. */
  view: string;
  list: () => Promise<HelperGrant[]>;
  revoke: (grant: HelperGrant) => Promise<void>;
  refresh: number; // changes when the agent's helpers change, so the remaining count is read again
  /** Whether the window's link to the hub is up (default: it is). */
  live?: boolean;
}) {
  const [grants, setGrants] = useState<HelperGrant[]>([]);
  const [failed, setFailed] = useState(false);
  const gen = useRef(0);
  // The newest functions, read when used: a parent that passes new wrappers on every render neither reloads the list nor ends the view.
  const listNow = useRef(list);
  listNow.current = list;
  // Read when a failure comes in: one that lands while the link is down says nothing.
  const liveNow = useRef(live);
  liveNow.current = live;
  const load = useCallback(() => {
    if (!liveNow.current) return;
    const current = ++gen.current;
    listNow.current()
      .then((g) => { if (gen.current === current) { setGrants(g); setFailed(false); } })
      .catch(() => { if (gen.current === current && liveNow.current) setFailed(true); });
  }, []);
  const prevView = useRef(view);
  useEffect(() => {
    if (prevView.current !== view) {
      prevView.current = view;
      setGrants([]);
      setFailed(false);
    }
    load();
    return () => { gen.current += 1; };
  }, [load, view, refresh, live]);
  // A revoke belongs to the view it was made in (this agent), not to the list read that was current when it was clicked: every
  // revoke that succeeds while the view lasts reads the list again, even when another revoke's read came in between.
  const scope = useRef(0);
  const [revoking, setRevoking] = useState<ReadonlySet<string>>(() => new Set());
  const revokingRef = useRef(new Set<string>());
  useEffect(() => () => { scope.current += 1; revokingRef.current.clear(); setRevoking(new Set()); }, [view]);
  // t-6495: each kind's name once its machine says it, keyed as the rows are; a name read for an earlier list or view is dropped.
  const [names, setNames] = useState<ReadonlyMap<string, string>>(() => new Map());
  useEffect(() => {
    let current = true;
    setNames(new Map());
    for (const g of grants) {
      const k = `${g.machine ?? ''}/${g.id}`;
      g.kindName?.then((name) => { if (current && name) setNames((m) => new Map(m).set(k, name)); }, () => {});
    }
    return () => { current = false; };
  }, [grants]);
  const shownFailed = failed && live;
  if (grants.length === 0 && !shownFailed) return null;
  return <div className="flex flex-col gap-1 border-b border-line bg-surface-1 px-3 py-2 text-xs" aria-label={t('helper-grants')}>
    {grants.map((g) => {
      const k = `${g.machine ?? ''}/${g.id}`;
      // Machine-given text, shown as plain text and capped like the kind's name elsewhere (Agent updates).
      const kind = g.kind ? plainText(names.get(k) ?? g.kind, 40) : t('helper-grant-any-kind');
      return <div key={k} className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1" {...(g.machine ? { 'data-remote-grant': '' } : {})}>{g.from
          ? t('helper-grant-held-line', { from: g.from, count: g.max ?? 0, kind, n: g.remaining })
          : g.machine
            ? t('helper-grant-remote-line', { count: g.max ?? 0, kind, machine: g.machineName || g.machine, n: g.remaining })
            : t('helper-grant-line', { count: g.remaining, kind })} <code dir="ltr" className="wrap-anywhere text-muted">{g.folder}</code></span>
        <button type="button" className="button px-2 py-1 text-xs" disabled={!live || revoking.has(k)} title={live ? undefined : t('link-offline')} onClick={() => {
          if (!liveNow.current || revokingRef.current.has(k)) return;
          revokingRef.current.add(k);
          setRevoking((s) => { const n = new Set(s); n.add(k); return n; });
          const cur = scope.current;
          void revoke(g).then(
            () => { if (scope.current === cur) load(); },
            () => { if (scope.current === cur && liveNow.current) setFailed(true); },
          ).finally(() => {
            if (scope.current === cur) {
              revokingRef.current.delete(k);
              setRevoking((s) => { if (!s.has(k)) return s; const n = new Set(s); n.delete(k); return n; });
            }
          });
        }}>{t('helper-grant-revoke')}</button>
      </div>;
    })}
    {shownFailed && <p role="status" className="m-0 text-muted">{t('helper-grants-failed')}</p>}
  </div>;
}
