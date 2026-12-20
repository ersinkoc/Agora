// "Plans it may use" (agent-197's frame `usageProject`): one chip per plan, saved the moment it is pressed (ADR-0156 slice 1,
// ProjectQuotaSettingsSet). Only the owner's devices may sign: without the access the chips are read-only. A press resends the project's
// sharing as kept, re-reads first so another window's newer change is never overwritten, and puts the chip back on a refusal.
import { useEffect, useRef, useState } from 'react';
import { t } from '../../../i18n';
import { Icon } from '../../../components/Icon';
import { visible } from '../../../net/hidden';
import { projectQuotaRefused, projectQuotaRefusedWords, useProjectQuotaAccess, type ProjectQuota, type ProjectQuotaRefused } from '../../../net/projectQuota';
import { toolName } from '../../../net/quota';
import { isRoute, MAX_ROUTES } from '../../../net/quotaShare';
import type { AllowedRoute } from '../../../net/quotaView';
import type { Plan } from './plans';

/** A plan's route as the hub names it: the owner's group, else `<machine>/<tool>` (a machine's own entry). */
export const routeOf = (p: Plan): string => p.group ?? `${p.machines[0]?.id ?? ''}/${p.tool}`;

/** The chips: every plan this window knows whose route the hub accepts, then any kept route it does not know (a group with no reading
 *  yet), by name. */
export function chipRoutes(plans: readonly Plan[], kept: readonly string[]): { route: string; label: string }[] {
  const out = new Map<string, string>();
  for (const p of plans) if (isRoute(routeOf(p))) out.set(routeOf(p), p.group ? `${p.group} · ${toolName(p.tool)}` : `${p.machines[0]?.name ?? ''} · ${toolName(p.tool)}`);
  for (const r of kept) if (!out.has(r)) out.set(r, r);
  return [...out].map(([route, label]) => ({ route, label })).sort((a, b) => a.label.localeCompare(b.label));
}

/** The routes after a press: sorted, each once. */
export const toggled = (routes: readonly string[], route: string): string[] =>
  [...new Set(routes.includes(route) ? routes.filter((r) => r !== route) : [...routes, route])].sort();

export function PlanChips({ projectId, plans, allowed }: { projectId: string | undefined; plans: readonly Plan[]; allowed: readonly AllowedRoute[] }) {
  const access = useProjectQuotaAccess();
  const [kept, setKept] = useState<ProjectQuota | undefined>();
  const [busy, setBusy] = useState(false);
  // The refusal's key, and what the hub answered (t-11979: a code with no words of its own here is said in the shared error words).
  const [refused, setRefused] = useState<ProjectQuotaRefused>();
  const tooMany = refused?.key === 'shell-usage-too-many';
  const said = (r: ProjectQuotaRefused) => tooMany ? t(r.key, { max: MAX_ROUTES }) : projectQuotaRefusedWords(r);
  const gen = useRef(0);
  // Set at once by a press, before the re-render disables the chips: two clicks in one tick start one press.
  const inFlight = useRef(false);
  // Another project (or access) starts clean: nothing of the last one's chips, refusal or press in flight carries over to it.
  useEffect(() => {
    setKept(undefined);
    setBusy(false);
    inFlight.current = false;
    setRefused(undefined);
    if (!access || !projectId) return undefined;
    const g = ++gen.current;
    access.get(projectId).then((k) => { if (gen.current === g) setKept(k); }, (e: unknown) => { if (gen.current === g) setRefused(projectQuotaRefused(e)); });
    return () => { gen.current++; };
  }, [access, projectId]);

  // Read-only: what the hub's view says the project may use (and why the settings could not be read, when they could not).
  if (!access || !projectId || !kept) {
    return <>
      {allowed.length === 0 ? <p className="shell-meta">{t('shell-usage-may-use-none')}</p>
        : <ul className="shell-usage__chips">{allowed.map((r) => <li key={`${r.route}\u0000${r.kind}`} aria-checked="true"><Icon name="check" className="size-3.5" />{visible(r.route)} · {toolName(r.kind)}</li>)}</ul>}
      {refused && <p role="alert" className="shell-usage__refused">{said(refused)}</p>}
    </>;
  }
  const press = async (route: string) => {
    if (busy || inFlight.current) return;
    const g = gen.current;
    const before = kept;
    if (!before.routes.includes(route) && new Set(before.routes).size >= MAX_ROUTES) { setRefused({ key: 'shell-usage-too-many' }); return; }
    inFlight.current = true;
    setBusy(true);
    setRefused(undefined);
    setKept({ ...before, routes: toggled(before.routes, route) });
    try {
      const fresh = await access.get(projectId);
      if (gen.current !== g) return;
      if (fresh.signedAt !== before.signedAt) { setKept(fresh); setRefused({ key: 'project-quota-failed-changed' }); return; }
      const now = await access.set(projectId, fresh.share, toggled(fresh.routes, route));
      if (gen.current === g) setKept(now);
    } catch (e) {
      if (gen.current === g) { setKept(before); setRefused(projectQuotaRefused(e)); }
    } finally {
      if (gen.current === g) { setBusy(false); inFlight.current = false; }
    }
  };
  return <>
    <div className="shell-usage__chips" role="group" aria-label={t('shell-usage-may-use')}>
      {chipRoutes(plans, kept.routes).map((c) => {
        const on = kept.routes.includes(c.route);
        return <button key={c.route} type="button" role="checkbox" aria-checked={on} disabled={busy} className="shell-usage__chip" onClick={() => void press(c.route)}>
          {on && <Icon name="check" className="size-3.5" />}{visible(c.label)}
        </button>;
      })}
    </div>
    {refused && <p role="alert" className="shell-usage__refused">{said(refused)}</p>}
  </>;
}
