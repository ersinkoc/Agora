// ADR-0156 slice 1 (t-2286): "Plan limits…" in a project's ⋯ menu, for the owner of the whole hub. One switch, **Share plan limits with
// this project's agents** (off by default), what turning it on shows and to whom (said before it is saved), and the routes its work may
// use. Saving signs the whole setting with this device's key; the hub checks it and answers what it now keeps. The routes in force are
// read first and sent again unless the owner changes them, so switching it off and on never drops them. The hub keeps the last owner word
// (a newer signing time wins), so Save reads again first: if another window or the CLI changed the settings since this dialog read
// them, it shows theirs and says so instead of signing over them (all but a sub-second race).
import { useDiscardChanges } from './kit/useDiscardChanges';
import * as Dialog from './kit/Dialog';
import { useEffect, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import { visible } from '../net/hidden';
import { projectQuotaRefused, typedRoutes, type ProjectQuota, type ProjectQuotaAccess, type ProjectQuotaRefused } from '../net/projectQuota';
import type { QuotaViewAccess } from '../net/quotaView';
import { ProjectQuotaViewSection } from './ProjectQuotaView';
import { isRoute, MAX_ROUTES } from '../net/quotaShare';
import { Icon } from './Icon';
import { Button, Callout, Toggle } from './kit';
import { sharedRefusal } from '../net/errorText';

type Phase = { kind: 'loading' } | { kind: 'ready'; kept: ProjectQuota } | { kind: 'failed'; refused: ProjectQuotaRefused };

// ADR-0156 slice 2 (t-2155): with the hub's view (`view`), what the project sees now is shown under the settings in force while sharing is on.
export function ProjectQuotaDialog({ access, view, projectId, name, onClose }: { access: ProjectQuotaAccess; view?: QuotaViewAccess; projectId: string; name: string; onClose: () => void }) {
  const [phase, setPhase] = useState<Phase>({ kind: 'loading' });
  const [share, setShare] = useState(false);
  const [routes, setRoutes] = useState('');
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<ProjectQuotaRefused>();
  const [saved, setSaved] = useState(false);
  const gen = useRef(0);
  const savingRef = useRef(false);
  const switchId = useId(), noteId = useId(), routesId = useId(), routesNoteId = useId();

  useEffect(() => {
    const mine = ++gen.current;
    savingRef.current = false;
    setPhase({ kind: 'loading' });
    setBusy(false);
    setRefused(undefined);
    setSaved(false);
    access.get(projectId).then((kept) => {
      if (gen.current !== mine) return;
      setPhase({ kind: 'ready', kept });
      setShare(kept.share);
      setRoutes(kept.routes.join(' '));
    }, (e: unknown) => { if (gen.current === mine) setPhase({ kind: 'failed', refused: projectQuotaRefused(e) }); });
    return () => { gen.current++; savingRef.current = false; };
  }, [access, projectId]);

  const typed = typedRoutes(routes);
  const wrong = typed.filter((r) => !isRoute(r));
  const tooMany = new Set(typed).size > MAX_ROUTES;
  const kept = phase.kind === 'ready' ? phase.kept : undefined;
  const changed = !!kept && (share !== kept.share || [...new Set(typed)].sort().join(' ') !== [...kept.routes].sort().join(' '));
  const cancel = useRef<HTMLButtonElement>(null);
  const { requestClose, question } = useDiscardChanges(changed, onClose, () => cancel.current);
  const save = async () => {
    if (!kept || savingRef.current) return;
    savingRef.current = true;
    const mine = ++gen.current;
    setBusy(true);
    setRefused(undefined);
    try {
      const fresh = await access.get(projectId);
      if (gen.current !== mine) return;
      if (fresh.signedAt !== kept.signedAt) {
        setPhase({ kind: 'ready', kept: fresh });
        setShare(fresh.share);
        setRoutes(fresh.routes.join(' '));
        setSaved(false);
        setRefused({ key: 'project-quota-failed-changed' });
        return;
      }
      const now = await access.set(projectId, share, typed);
      if (gen.current !== mine) return;
      setPhase({ kind: 'ready', kept: now });
      setShare(now.share);
      setRoutes(now.routes.join(' '));
      setSaved(true);
    } catch (e) {
      if (gen.current === mine) setRefused(projectQuotaRefused(e));
    } finally {
      if (gen.current === mine) { savingRef.current = false; setBusy(false); }
    }
  };

  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) requestClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content aria-describedby={undefined} data-project-quota=""
        className="fixed left-1/2 top-[8dvh] z-50 flex max-h-[84dvh] w-[min(32rem,calc(100vw-1.5rem))] -translate-x-1/2 flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop">
        <div className="flex items-center gap-2.5 px-5 pb-1 pt-4">
          <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="gauge" /></span>
          <Dialog.Title className="m-0 min-w-0 flex-1 break-words text-title font-semibold tracking-normal text-ink normal-case">{t('project-quota-title', { name: visible(name) })}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn" aria-label={t('start-cancel')} disabled={busy}><Icon name="close" /></Dialog.Close>
        </div>
        <div className="grid min-h-0 gap-4 overflow-y-auto px-5 py-4">
          {phase.kind === 'loading' && <p className="muted m-0" role="status">{t('project-quota-loading')}</p>}
          {phase.kind === 'failed' && <QuotaRefused refused={phase.refused} />}
          {kept && <>
            <div className="flex items-start gap-3">
              <div className="grid min-w-0 flex-1 gap-0.5">
                <span id={switchId} className="font-medium">{t('project-quota-share')}</span>
                <span id={noteId} className="text-caption text-muted">{t('project-quota-share-note')}</span>
              </div>
              <Toggle checked={share} onChange={(v) => { setShare(v); setSaved(false); }} labelledBy={switchId} describedBy={noteId} disabled={busy} />
            </div>
            {share && !kept.share && <Callout tone="info" icon="shared" title={t('project-quota-disclosure-title')}>{t('project-quota-disclosure')}</Callout>}
            <div className="grid gap-1">
              <label htmlFor={routesId} className="font-medium">{t('project-quota-routes')}</label>
              <input id={routesId} value={routes} disabled={busy} className="min-w-0 font-mono text-body" aria-describedby={routesNoteId}
                aria-invalid={wrong.length > 0 || tooMany} placeholder={t('project-quota-routes-placeholder')}
                onChange={(e) => { setRoutes(e.target.value); setSaved(false); }} />
              {wrong.length > 0
                ? <p id={routesNoteId} role="alert" className="m-0 text-caption text-danger">{t('project-quota-routes-wrong', { list: wrong.join(', '), count: wrong.length })}</p>
                : tooMany
                  ? <p id={routesNoteId} role="alert" className="m-0 text-caption text-danger">{t('project-quota-routes-too-many', { max: MAX_ROUTES })}</p>
                  : <p id={routesNoteId} className="m-0 text-caption text-muted">{t('project-quota-routes-note')}</p>}
            </div>
            {refused && <QuotaRefused refused={refused} />}
            {saved && !refused && <p role="status" className="m-0 text-caption text-muted">{t('project-quota-saved')}</p>}
            {view && kept.share && <div className="grid gap-2 border-t border-line pt-4">
              <span className="font-medium">{t('quota-view-title')}</span>
              <ProjectQuotaViewSection key={kept.signedAt} access={view} projectId={projectId} />
            </div>}
          </>}
        </div>
        <div className="flex flex-wrap justify-end gap-2 border-t border-line px-5 py-3">
          <Button ref={cancel} onClick={requestClose} disabled={busy}>{t(saved ? 'project-quota-done' : 'start-cancel')}</Button>
          {kept && <Button variant="primary" disabled={busy || !changed || wrong.length > 0 || tooMany} onClick={() => void save()} data-project-quota-save="">{t('project-quota-save')}</Button>}
        </div>
        {question}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

/** A refused load or save: the window's own sentence as the callout's title, or for a code it has no words for, a short title over the
 *  shared error words (t-11979). */
function QuotaRefused({ refused }: { refused: ProjectQuotaRefused }) {
  const shared = sharedRefusal(refused.key, 'project-quota-failed', refused.refusal);
  if (shared) return <Callout tone="danger" icon="warn" title={t('project-quota-failed-title')} alert>{shared}</Callout>;
  return <Callout tone="danger" icon="warn" title={t(refused.key)} alert />;
}
