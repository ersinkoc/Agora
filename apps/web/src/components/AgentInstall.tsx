import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { installable, installErrorKey, planHolds, sourceHost, type InstallFinished, type InstallPlan, type Package } from '../net/agentInstall';
import { plainText } from '../net/agentKinds';
import { Icon } from './Icon';
import { Button, KeyValue, Pill, Tag } from './kit';
import { isolated } from './pairChoice';
import { agora } from '../gen/agora.js';

const CHANGE = agora.v1.AgentInstallChange;

/** What installing asks of a machine: its list, its plan for one entry, and the install of that plan (signed by this device in the caller;
 * the answer is the machine's id for the attempt). */
export interface InstallActions {
  list: (node: string) => Promise<Package[]>;
  /** `version`: empty for the list's own; the list's version named outright to go back to it (ADR-0142 item 6). */
  plan: (node: string, name: string, version: string) => Promise<InstallPlan>;
  install: (node: string, plan: InstallPlan, version: string) => Promise<string>;
}

const STATE_TONE: Record<string, 'finished' | 'accent' | 'danger' | 'idle' | 'plain'> = {
  installed: 'finished', outdated: 'accent', broken: 'danger', newer: 'idle', 'not-offered': 'idle', missing: 'plain', unknown: 'plain',
};

// ADR-0142: "Add an agent" on a machine that installs from its own signed list (it offers `agents.install`). The list says what the machine
// offers and how each stands there; Install or Update opens the machine's own plan for a person to read and sign. Nothing runs or
// downloads until then, and the machine checks the signed plan again before it does.
export function InstallList({ machine, actions, finished, onList, reload = 0 }: {
  machine: { id: string; name: string };
  actions: InstallActions;
  finished: readonly InstallFinished[];
  /** M2.9: the list as loaded, for the machine's agent cards (a card whose kind is on it offers Install too). */
  onList?: (list: Package[]) => void;
  /** Asks the list again when it changes (an install from a card ended). */
  reload?: number;
}) {
  const [list, setList] = useState<Package[]>();
  const [failure, setFailure] = useState<string>();
  // The entry, and the version to go back to when that is what was asked (the list's own one, or one the machine keeps).
  const [open, setOpen] = useState<{ pkg: Package; goBack?: string }>();
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    let live = true;
    actions.list(machine.id).then((l) => { if (live) { setList(l); setFailure(undefined); onList?.(l); } }, (e: { code?: string }) => { if (live) setFailure(installErrorKey(e?.code)); });
    return () => { live = false; };
  }, [actions, machine.id, asked, reload, onList]);
  return (
    <section className="set-kinds-add" aria-labelledby={`install-${machine.id}`}>
      <div className="set-kinds-add__head">
        <h4 id={`install-${machine.id}`} className="set-kinds-add__title">{t('install-list-title')}</h4>
        <p className="muted m-0">{t('install-list-desc')}</p>
      </div>
      {failure && <p role="alert" className="m-0 text-sm text-danger">{t(failure)}</p>}
      {!list ? !failure && <p className="muted m-0 text-sm" role="status">{t('install-list-loading')}</p>
        : list.length === 0 ? <p className="muted m-0 text-sm">{t('install-list-empty')}</p>
        : <ul className="install-list m-0 grid list-none gap-2 p-0">
          {list.map((p) => (
            <li key={p.name} className="install-row">
              <span className="grid min-w-0 flex-1">
                <span className="truncate font-medium">{plainText(p.display || p.name, 40)}</span>
                <span className="text-xs text-muted">{t('install-row-detail', { publisher: plainText(p.publisher, 32), version: plainText(p.version, 24) })}
                  {p.yours && <> · {t('install-row-yours')}</>}</span>
              </span>
              <Pill tone={STATE_TONE[p.state] ?? 'plain'}>{t(`install-state-${p.state}`, { version: plainText(p.installedVersion, 24) })}</Pill>
              {installable(p) && <Button size="sm" variant="primary" onClick={() => setOpen({ pkg: p })}>{t(p.state === 'outdated' ? 'install-update' : 'install-install')}</Button>}
              {p.state === 'newer' ? <Button size="sm" onClick={() => setOpen({ pkg: p, goBack: p.version })}>{t('install-go-back', { version: plainText(p.version, 24) })}</Button>
                : p.state !== 'broken' && p.kept[0] && <Button size="sm" onClick={() => setOpen({ pkg: p, goBack: p.kept[0] })}>{t('install-go-back', { version: plainText(p.kept[0], 24) })}</Button>}
            </li>
          ))}
        </ul>}
      {open && <InstallDialog machine={machine} pkg={open.pkg} goBack={open.goBack} actions={actions} finished={finished} onClose={() => { setOpen(undefined); setAsked((n) => n + 1); }} />}
    </section>
  );
}

/** The machine's plan for one entry, every field the signature covers, then Install. */
export function InstallDialog({ machine, pkg, goBack, actions, finished, onClose, initial }: {
  machine: { id: string; name: string };
  pkg: Package;
  /** Going back to this version, named in the plan and the signature (ADR-0142 item 6 and Amendment A). */
  goBack?: string;
  actions: InstallActions;
  finished: readonly InstallFinished[];
  onClose: () => void;
  /** The gallery: a plan to show at once, without asking a machine. */
  initial?: InstallPlan;
}) {
  // ADR-0142 item 6: going back (to the list's own lower version, or to one the machine keeps) names that version in the plan and the
  // signature.
  const goingBack = !!goBack;
  const [plan, setPlan] = useState<InstallPlan | undefined>(initial);
  const [failure, setFailure] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [installId, setInstallId] = useState<string>();
  const busyRef = useRef(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    if (initial) return;
    actions.plan(machine.id, pkg.name, goBack ?? '').then(async (p) => {
      if (!mounted.current) return;
      // A window signs only a hash it computed itself from the fields it shows, for the agent and version it asked about.
      if (p.action.name !== pkg.name || (goBack !== undefined && p.action.version !== goBack) || !(await planHolds(machine.id, p))) {
        setFailure('install-err-plan');
        return;
      }
      if (mounted.current) setPlan(p);
    }, (e: { code?: string }) => { if (mounted.current) setFailure(installErrorKey(e?.code)); });
  }, [actions, machine.id, pkg.name, goBack, initial]);
  // The plan arrives after the dialog opened: the safe answer then takes the focus (as the clean-up's does at once).
  useEffect(() => {
    if (plan && !installId) document.querySelector<HTMLElement>('.install-dialog [data-keep]')?.focus();
  }, [plan, installId]);
  const done = installId ? finished.find((f) => f.node === machine.id && f.installId === installId) : undefined;
  const install = async () => {
    if (!plan || busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setFailure(undefined);
    try {
      const id = await actions.install(machine.id, plan, goingBack ? plan.action.version : '');
      if (mounted.current) setInstallId(id);
    } catch (e) {
      if (mounted.current) setFailure(installErrorKey((e as { code?: string })?.code));
    } finally {
      busyRef.current = false;
      if (mounted.current) setBusy(false);
    }
  };
  const a = plan?.action;
  // A version the machine keeps (ADR-0142 Amendment A): switched back to without a download.
  const kept = a?.installer === 'kept';
  const facts = a ? [
    { label: t('install-fact-agent'), value: plainText(a.display || a.name, 40) },
    { label: t('install-fact-publisher'), value: plainText(a.publisher, 40) },
    { label: t('install-fact-version'), value: a.installedVersion ? t('install-fact-version-change', { from: plainText(a.installedVersion, 24), to: plainText(a.version, 24) }) : plainText(a.version, 24), mono: true },
    kept ? { label: t('install-fact-from'), value: t('install-fact-from-kept') }
      : { label: t('install-fact-from'), value: <span title={a.url}>{plainText(sourceHost(a.url), 60)}</span>, mono: true },
    { label: t('install-fact-to'), value: <bdi title={a.targetDir}>{plainText(a.targetDir, 80)}</bdi>, mono: true },
    { label: t('install-fact-checks'), value: kept ? t('install-fact-checks-kept') : a.signatureKey ? t('install-fact-checks-signed', { key: plainText(a.signatureKey, 32) }) : t('install-fact-checks-hash') },
  ] : [];
  const waiting = !!installId && !done;
  // Worded from the plan once it is here (what is signed), else from the list: the list may have changed since it was read.
  const updating = plan ? plan.action.change === CHANGE.AGENT_INSTALL_CHANGE_UPGRADE : pkg.state === 'outdated';
  const back = plan ? plan.action.change === CHANGE.AGENT_INSTALL_CHANGE_GO_BACK : goingBack;
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="install-explain"
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onInteractOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog install-dialog">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                {t(back ? 'install-title-go-back' : updating ? 'install-title-update' : 'install-title', { agent: plainText(pkg.display || pkg.name, 40), name: isolated(machine.name), version: plainText(goBack ?? pkg.version, 24) })}
              </Dialog.Title>
              <p id="install-explain" className="muted m-0">{t(kept ? 'install-explain-kept' : 'install-explain')}</p>
            </div>
          </div>
          {failure && <p role="alert" className="m-0 text-sm text-danger">{t(failure)}</p>}
          {done ? (
            <div className="grid gap-2" data-done role="status">
              <p className={`m-0 text-sm ${done.code ? 'text-danger' : ''}`}>
                {done.code ? t(installErrorKey(done.code)) : t('install-done', { agent: plainText(pkg.display || pkg.name, 40), version: plainText(done.version, 24) })}
              </p>
              {done.code && done.detail && <p className="m-0"><Tag mono>{done.detail}</Tag></p>}
              <div className="flex justify-end"><Button data-keep onClick={onClose}>{t('install-close')}</Button></div>
            </div>
          ) : waiting ? (
            <div className="grid gap-2" role="status">
              <p className="m-0 text-sm">{t('install-running', { name: isolated(machine.name) })}</p>
              <div className="flex justify-end"><Button data-keep onClick={onClose}>{t('install-close')}</Button></div>
            </div>
          ) : !plan ? (
            !failure && <p className="muted m-0 text-sm" role="status">{t('install-planning', { name: isolated(machine.name) })}</p>
          ) : (
            <>
              <KeyValue items={facts} />
              <p className="m-0 text-xs text-muted">{t('install-running-agents')}</p>
              <div className="flex flex-wrap justify-end gap-2">
                <Button data-keep disabled={busy} onClick={onClose}>{t('install-not-now')}</Button>
                <Button variant="primary" disabled={busy} onClick={() => void install()}>
                  <Icon name="download" className="size-3.5" />{t(back ? 'install-go-back' : updating ? 'install-update' : 'install-install', { version: plainText(plan?.action.version ?? pkg.version, 24) })}
                </Button>
              </div>
            </>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
