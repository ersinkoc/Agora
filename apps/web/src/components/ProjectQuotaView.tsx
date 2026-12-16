// ADR-0156 slice 2 (t-2155): what a project sees of its plan limits, decision 7's three lists side by side (stacked on a phone): each
// route's state with the reading it came from, the routes the project may use and where a kind could start on them, and its running
// agents with their route. The hub's own clock judges every age. No percent and no account is shown (the hub sends none).
import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { advicePlaceKey, adviceReasonKey, routeStateKey, routeTone, type ProjectQuotaView, type QuotaViewAccess, type RouteCandidate, type RouteState, type TaskRouteAdvice } from '../net/quotaView';
import { ago } from '../net/time';
import { resetsText, untilText, windowLabel } from '../net/quota';
import { Icon } from './Icon';
import { Button, Callout, Pill, Tag } from './kit';

function RouteRow({ r, now }: { r: RouteState; now: number }) {
  const seen = r.observedAt > 0 && r.state !== 'reset';
  return <li className="grid gap-0.5" data-quota-route={r.route}>
    <div className="flex flex-wrap items-center gap-1.5">
      <span className="font-medium">{r.route}</span>
      {r.kind && <Tag>{r.kind}</Tag>}
      <Pill tone={routeTone(r)}>{t(routeStateKey(r))}</Pill>
    </div>
    {seen && <span className="text-caption text-muted">{t('quota-view-seen', { window: windowLabel(r.window), ago: ago(r.observedAt, now), machine: r.machine })}</span>}
    {(r.state === 'fresh' || r.state === 'exhausted') && r.resetsAt > now && <span className="text-caption text-muted">{resetsText(r.resetsAt, now)}</span>}
    {!r.grouped && <span className="text-caption text-muted">{t('quota-view-uncoupled')}</span>}
  </li>;
}

/** The three lists; side by side when `wide` (a wide dialog), stacked otherwise. */
export function ProjectQuotaPanel({ view, wide }: { view: ProjectQuotaView; wide?: boolean }) {
  const routesId = useId(), allowedId = useId(), agentsId = useId();
  const head = 'm-0 text-caption font-semibold uppercase tracking-wide text-muted';
  return <div className={`grid gap-4${wide ? ' md:grid-cols-3' : ''}`} data-project-quota-view="">
    <section aria-labelledby={routesId} className="grid content-start gap-2">
      <h3 id={routesId} className={head}>{t('quota-view-routes')}</h3>
      {view.routes.length === 0
        ? <p className="m-0 text-caption text-muted">{t('quota-view-routes-none')}</p>
        : <ul className="m-0 grid list-none gap-2.5 p-0">{view.routes.map((r) => <RouteRow key={`${r.route}\u0000${r.kind}`} r={r} now={view.now} />)}</ul>}
      {view.notShared.length > 0 && <p className="m-0 text-caption text-muted">{t('quota-view-not-shared', { machines: view.notShared.join(', '), count: view.notShared.length })}</p>}
    </section>
    <section aria-labelledby={allowedId} className="grid content-start gap-2">
      <h3 id={allowedId} className={head}>{t('quota-view-allowed')}</h3>
      {view.allowed.length === 0
        ? <p className="m-0 text-caption text-muted">{t('quota-view-allowed-none')}</p>
        : <ul className="m-0 grid list-none gap-2.5 p-0">{view.allowed.map((a) => <li key={`${a.route}\u0000${a.kind}`} className="grid gap-0.5">
          <div className="flex flex-wrap items-center gap-1.5"><span className="font-medium">{a.route}</span>{a.kind && <Tag>{a.kind}</Tag>}</div>
          <span className="text-caption text-muted">{a.startOn.length > 0 ? t('quota-view-start-on', { machines: a.startOn.join(', ') }) : t('quota-view-start-nowhere')}</span>
        </li>)}</ul>}
    </section>
    <section aria-labelledby={agentsId} className="grid content-start gap-2">
      <h3 id={agentsId} className={head}>{t('quota-view-agents')}</h3>
      {view.agents.length === 0
        ? <p className="m-0 text-caption text-muted">{t('quota-view-agents-none')}</p>
        : <ul className="m-0 grid list-none gap-2.5 p-0">{view.agents.map((a) => <li key={a.agentId} className="grid gap-0.5">
          <div className="flex flex-wrap items-center gap-1.5"><span className="font-medium">{visible(a.agentId)}</span>{a.kind && <Tag>{a.kind}</Tag>}</div>
          <span className="text-caption text-muted">{a.route ? t('quota-view-agent-route', { route: a.route }) : t('quota-view-agent-no-route')}</span>
          {a.give === 'ok' && <span className="text-caption text-muted">{t('quota-view-agent-give')}</span>}
        </li>)}</ul>}
    </section>
  </div>;
}

type Phase = { kind: 'loading' } | { kind: 'ready'; view: ProjectQuotaView } | { kind: 'failed' };

/** The view of `projectId`, read once when it opens; the words for a project that does not share, or a refusal. */
export function ProjectQuotaViewSection({ access, projectId, wide }: { access: QuotaViewAccess; projectId: string; wide?: boolean }) {
  const [phase, setPhase] = useState<Phase>({ kind: 'loading' });
  useEffect(() => {
    let live = true;
    setPhase({ kind: 'loading' });
    access.view(projectId).then((view) => { if (live) setPhase({ kind: 'ready', view }); }, () => { if (live) setPhase({ kind: 'failed' }); });
    return () => { live = false; };
  }, [access, projectId]);
  if (phase.kind === 'loading') return <p className="muted m-0" role="status">{t('quota-view-loading')}</p>;
  if (phase.kind === 'failed') return <Callout tone="danger" icon="warn" title={t('quota-view-failed')} alert />;
  if (!phase.view.share) return <p className="m-0 text-caption text-muted">{t('quota-view-off')}</p>;
  return <ProjectQuotaPanel view={phase.view} wide={wide} />;
}

/** "Plan limits…" for a person who is not the owner of the whole hub: the project's view, read only. */
export function ProjectQuotaViewDialog({ access, projectId, name, onClose }: { access: QuotaViewAccess; projectId: string; name: string; onClose: () => void }) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-project-quota-view-dialog=""
        className="fixed left-1/2 top-[8dvh] z-50 flex max-h-[84dvh] w-[min(56rem,calc(100vw-1.5rem))] -translate-x-1/2 flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop">
        <div className="flex items-center gap-2.5 px-5 pb-1 pt-4">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="gauge" /></span>
          <Dialog.Title className="m-0 min-w-0 flex-1 break-words text-title font-semibold tracking-normal text-ink normal-case">{t('project-quota-title', { name: visible(name) })}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn" aria-label={t('quota-view-close')}><Icon name="close" /></Dialog.Close>
        </div>
        <div className="grid min-h-0 gap-4 overflow-y-auto px-5 py-4">
          <ProjectQuotaViewSection access={access} projectId={projectId} wide />
        </div>
        <div className="flex justify-end border-t border-line px-5 py-3">
          <Button onClick={onClose}>{t('quota-view-close')}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

function CandidateRow({ c }: { c: RouteCandidate }) {
  const place = advicePlaceKey(c.place);
  return <li className="grid gap-0.5" data-route-candidate="">
    <div className="flex flex-wrap items-center gap-1.5">
      <span className="font-medium">{c.agentId ? visible(c.agentId) : t('route-advice-start', { kind: c.kind, machine: c.machine })}</span>
      {c.route && <Tag>{c.route}</Tag>}
      {c.plan && <Pill tone={routeTone(c.plan)}>{t(routeStateKey(c.plan))}</Pill>}
    </div>
    {place && <span className="text-caption text-muted">{t(place)}</span>}
    {c.reason && <span className="text-caption text-muted">{t(adviceReasonKey(c.reason))}</span>}
  </li>;
}

type AdvicePhase = { kind: 'closed' } | { kind: 'loading' } | { kind: 'ready'; advice: TaskRouteAdvice } | { kind: 'failed'; missing: boolean };

/** ADR-0156 slice 2 (t-2155): a task card's **Where it could go**, read from the hub when asked (no hub call per opened card): ready places
 *  best first, the ones that are not ready now, the ones left out, each with its reason; the holder, its plan and the paths it still
 *  holds. It moves, starts and gives nothing. */
export function RouteAdviceSection({ access, projectId, boardNode, taskId }: { access: QuotaViewAccess; projectId: string; boardNode: string; taskId: string }) {
  const [phase, setPhase] = useState<AdvicePhase>({ kind: 'closed' });
  const gen = useRef(0);
  useEffect(() => {
    gen.current++;
    setPhase({ kind: 'closed' });
    return () => { gen.current++; };
  }, [projectId, boardNode, taskId]);
  const titleId = useId();
  const ask = () => {
    if (!access.advice) return;
    const mine = ++gen.current;
    setPhase({ kind: 'loading' });
    access.advice(projectId, boardNode, taskId).then(
      (advice) => { if (gen.current === mine) setPhase({ kind: 'ready', advice }); },
      (e: unknown) => { if (gen.current === mine) setPhase({ kind: 'failed', missing: (e as { code?: string } | undefined)?.code === 'task.not_found' }); },
    );
  };
  const list = (key: string, items: readonly RouteCandidate[]) => items.length > 0 && <div className="grid gap-1.5">
    <span className="text-caption font-semibold text-muted">{t(key)}</span>
    <ul className="m-0 grid list-none gap-2 p-0">{items.map((c, i) => <CandidateRow key={`${c.agentId}\u0000${c.machine}\u0000${c.route}\u0000${i}`} c={c} />)}</ul>
  </div>;
  return <section aria-labelledby={titleId} className="grid gap-2" data-route-advice="">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 id={titleId} className="m-0 text-sm font-semibold normal-case tracking-normal">{t('route-advice-title')}</h3>
      {(phase.kind === 'closed' || phase.kind === 'ready' || phase.kind === 'failed') &&
        <Button size="sm" onClick={ask}>{t(phase.kind === 'closed' ? 'route-advice-show' : 'route-advice-again')}</Button>}
    </div>
    {phase.kind === 'loading' && <p role="status" className="m-0 text-caption text-muted">{t('route-advice-loading')}</p>}
    {phase.kind === 'failed' && <p role="alert" className="m-0 text-caption text-danger">{t(phase.missing ? 'route-advice-missing' : 'route-advice-failed')}</p>}
    {phase.kind === 'ready' && !phase.advice.share && <p className="m-0 text-caption text-muted">{t('quota-view-off')}</p>}
    {phase.kind === 'ready' && phase.advice.share && <>
      {phase.advice.holder && <div className="grid gap-0.5">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-caption">{t('route-advice-holder', { agent: visible(phase.advice.holder) })}</span>
          {phase.advice.holderPlan && <Pill tone={routeTone(phase.advice.holderPlan)}>{t(routeStateKey(phase.advice.holderPlan))}</Pill>}
        </div>
        {phase.advice.holderLeases.map((l) => <span key={l.path} className="text-caption text-muted">{t('route-advice-lease', {
          path: visible(l.path), time: untilText(Math.max(0, l.expiresAt - phase.advice.now)) })}</span>)}
      </div>}
      {phase.advice.ranked.length === 0 && <p className="m-0 text-caption text-muted">{t('route-advice-none-ready')}</p>}
      {list('route-advice-ranked', phase.advice.ranked)}
      {list('route-advice-listed', phase.advice.listed)}
      {list('route-advice-excluded', phase.advice.excluded)}
      <p className="m-0 text-caption text-muted">{t('route-advice-read-only')}</p>
    </>}
  </section>;
}
