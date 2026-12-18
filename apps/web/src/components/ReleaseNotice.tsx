// ADR-0019 Amendment C, C2 and C3 step 1 (t-5509 slice 3): what the owner's window says about a newer Agora, from `net/hubRelease.ts`.
// Settings › About and updates has the rows and "Check now"; Machines says it in its notice area; the toast says it once per version on
// this device. A release kept on it waits for `agora update` on the machine that runs it, since no machine is offered a release newer
// than your Agora (decision 9), unless your Agora can restart into it (C3c): then Machines offers "Update everything" instead.
import { useState, type Ref } from 'react';
import { t } from '../i18n';
import { checkNow, keepRelease, laterVersion, remindLater, useHubRelease, type HubReleaseView } from '../net/hubRelease';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { isolated } from './pairChoice';

const UPDATE_COMMAND = 'agora update';

/** The next step for a release kept on your Agora: update the machine that runs it first. */
function readyNext(view: HubReleaseView, machines: readonly MachineModel[], version: string): string {
  const home = machines.find((m) => m.hubLocal);
  return home
    ? t('release-ready-next', { machine: isolated(home.name), command: UPDATE_COMMAND, version })
    : t('release-ready-next-unknown', { command: UPDATE_COMMAND, version });
}

function GetIt({ view, version }: { view: HubReleaseView; version: string }) {
  const keeping = view.phase === 'keeping';
  return <Button variant="primary" size="sm" disabled={keeping} aria-busy={keeping || undefined} data-release-get={version}
    onClick={() => { void keepRelease(version); }}>
    {!keeping && <Icon name="download" />}{t(keeping ? 'release-getting' : 'release-get')}
  </Button>;
}

/** Settings › About and updates: the row for a ready or available release, the refusal, and what "Check now" found. */
export function ReleaseRows({ machines }: { machines: readonly MachineModel[] }) {
  const view = useHubRelease();
  if (!view) return null;
  const version = view.ready ?? view.available;
  return <>
    {version && <li className="set-item" data-about="release" data-release={view.ready ? 'ready' : 'available'}>
      <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" className="size-4" /></span>
      <span className="set-item__main">
        <span className="set-item__name">{t(view.ready ? 'release-ready' : 'release-available', { version })}</span>
        {view.ready && <span className="set-item__meta"><span>{readyNext(view, machines, version)}</span></span>}
        {view.failure && <span role="alert" className="set-item__alert">{t(view.failure)}</span>}
      </span>
      {!view.ready && <span className="set-item__end"><GetIt view={view} version={version} /></span>}
    </li>}
    {!version && view.failure && <li className="set-item"><span role="alert" className="set-item__alert">{t(view.failure)}</span></li>}
    {!version && view.none && <li className="set-item" data-release="none"><span role="status" className="set-item__meta">{t('release-none')}</span></li>}
  </>;
}

/** The "Check now" button for the card's end; `undefined` while there is nothing to check with. */
export function CheckNow() {
  const view = useHubRelease();
  if (!view) return null;
  const checking = view.phase === 'checking';
  return <Button size="sm" disabled={view.phase !== 'idle'} aria-busy={checking || undefined} data-release-check="" onClick={checkNow}>
    {t(checking ? 'release-checking' : 'release-check')}
  </Button>;
}

/** Machines, in its notice area: the same notice, with "Get it" for an available release. With `onEverything` (ADR-0019 Amendment C,
 *  C3c: your Agora can restart into an update, its machine takes updates) one button updates everything instead, getting it first. */
export function MachinesReleaseLine({ machines, onEverything, everythingButton }: {
  machines: readonly MachineModel[];
  onEverything?: (version: string, kept: boolean, hubVersion: string) => void;
  everythingButton?: Ref<HTMLButtonElement>;
}) {
  const view = useHubRelease();
  const version = view?.ready ?? view?.available;
  if (!view || !version) return null;
  return <div className="machines-release m-0 flex flex-wrap items-center gap-x-3 gap-y-1" data-release={view.ready ? 'ready' : 'available'}>
    <span className="min-w-0">
      <strong className="font-semibold">{t(view.ready ? 'release-ready' : 'release-available', { version })}</strong>
      {view.ready && !onEverything && <span className="muted"> {readyNext(view, machines, version)}</span>}
    </span>
    {onEverything
      ? <Button ref={everythingButton} variant="primary" size="sm" disabled={view.phase === 'keeping'} data-release-everything={version}
        onClick={() => onEverything(version, !!view.ready, view.hubVersion)}><Icon name="download" />{t('everything-open')}</Button>
      : !view.ready && <GetIt view={view} version={version} />}
    {view.failure && <span role="alert" className="text-xs text-danger">{t(view.failure)}</span>}
  </div>;
}

/** The toast: once per available version on this device, never over Machines or Settings › About and updates, which show the line
 *  themselves (the app leaves it out there). "Open" goes to Settings › About and updates; "Later" keeps it closed for that version on
 *  this device. */
export function ReleaseToast({ inline }: { inline?: boolean }) {
  const view = useHubRelease();
  const [closed, setClosed] = useState<string>();
  const version = view?.available;
  if (!version || closed === version || (!inline && laterVersion() === version)) return null;
  const later = () => { remindLater(version); setClosed(version); };
  return (
    <div role="status" aria-live="polite" data-release-toast={version} className={`updated-notice${inline ? ' updated-notice--inline' : ''}`}>
      <Icon name="download" className="updated-notice__icon" />
      <span className="updated-notice__text">{t('release-available', { version })}</span>
      <a className="kit-btn kit-btn--primary kit-btn--sm" href="#/device/about" onClick={later}>{t('release-toast-open')}</a>
      <Button variant="ghost" size="sm" onClick={later}>{t('release-toast-later')}</Button>
    </div>
  );
}
