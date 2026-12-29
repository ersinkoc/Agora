import { lazy, useContext, useEffect, useRef, useSyncExternalStore, type ComponentType } from 'react';
import { t } from '../i18n';
import { WindowCutOff } from '../net/agentLife';
import { appUpdated, pageLeaving, pageRemains } from '../net/preloadError';
import { verifyPartFiles } from '../net/partFiles';
import { PartMissing } from './UpdatedNotice';
import { Button, Callout } from './kit';

// Recovery belongs only to Jobs; its stylesheet is already loaded statically by DeferredMachineJobs.
// `any` is React.lazy's own component bound.
export function jobPart<T extends ComponentType<any>>(load: () => Promise<{ default: T }>) {
  let ready: T | undefined, pending: Promise<void> | undefined, reason: unknown;
  let version = 0, attempt = 0, failure = 0, changed = false, unreachable = false, provenRetryUsed = false;
  const listeners = new Set<() => void>();
  const notify = () => { version++; for (const listener of [...listeners]) listener(); };
  const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; };
  const read = () => version;
  const fetchPart = async () => {
    const module = await load() as { default: T } | undefined;
    if (pageLeaving()) throw new Error('the part load ended while the document was leaving');
    if (!module?.default) throw new Error('the part loaded as an empty module');
    return module;
  };
  const retry = () => {
    if (pending || ready || changed || pageLeaving()) return;
    attempt++;
    pending = fetchPart().then(module => { ready = module.default; }, error => { reason = error; failure++; })
      .finally(() => { pending = undefined; notify(); });
    notify();
  };
  const tryAgain = () => { provenRetryUsed = false; retry(); };
  function Recover(props: any) {
    useSyncExternalStore(subscribe, read);
    const cutOff = useContext(WindowCutOff), wasCutOff = useRef(cutOff), Ready = ready;
    useEffect(() => {
      if (Ready || changed || pageLeaving()) return;
      const generation = attempt; let current = true;
      void verifyPartFiles().then(result => {
        if (!current || generation !== attempt || ready || pageLeaving()) return;
        if (result === 'updated') { changed = true; appUpdated.mark(); notify(); }
        else {
          if (unreachable !== (result === 'unreachable')) { unreachable = result === 'unreachable'; notify(); }
          // Online may precede the transport. A successful response permits one further try, never an idle loop.
          if (result === 'same' && !cutOff && navigator.onLine && !provenRetryUsed) { provenRetryUsed = true; retry(); }
        }
      });
      return () => { current = false; };
    }, [failure, Ready]);
    useEffect(() => {
      if (Ready || changed) return;
      const online = tryAgain;
      const shown = (event: PageTransitionEvent) => { if (event.persisted) tryAgain(); };
      window.addEventListener('online', online); window.addEventListener('pageshow', shown);
      return () => { window.removeEventListener('online', online); window.removeEventListener('pageshow', shown); };
    }, [Ready]);
    useEffect(() => { if (wasCutOff.current && !cutOff) tryAgain(); wasCutOff.current = cutOff; }, [cutOff]);
    if (changed) throw new PartMissing(reason);
    if (Ready) return <Ready {...props} />;
    return <div className="part-updated" data-part-unavailable="" role="status">
      <Callout icon="info" title={t(cutOff || !navigator.onLine || unreachable ? 'link-offline' : 'part-unavailable')}
        actions={<Button variant="primary" size="sm" disabled={!!pending} onClick={() => { pageRemains(); tryAgain(); }}>{t('link-retry')}</Button>} />
    </div>;
  }
  return lazy(async () => {
    try { return await fetchPart(); }
    catch (error) { reason = error; failure++; return { default: Recover as unknown as T }; }
  });
}
