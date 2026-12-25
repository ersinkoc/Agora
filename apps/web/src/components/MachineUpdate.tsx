import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { compareVersions, localNetworkHint, UPDATE_START_WAIT_MS, versionShape, updatable, updateErrorKey, UPDATE_OUTCOME, type UpdateActions, type UpdateOffer } from '../net/nodeUpdate';
import { errorText, refusalOf, refusalSentence, UNCERTAIN, type Refusal } from '../net/errorText';
import type { AgentTileModel } from '../model';
import { keeperOlder, updateAgentsLines } from '../net/nodeRestart';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { isolated } from './pairChoice';

/** Why an update of `offer` did not go through, in words: a refusal (`update.*` and the others), a put-back (`put_back`), a release the
 *  hub no longer keeps, or a hub older than the release. Shared with the whole-fleet dialog. */
export function updateFailureText(code: string, offer: UpdateOffer, hubVersion: string, params?: Readonly<Record<string, string>>): string {
  if (code === 'put_back') return t('machine-update-put-back', { version: offer.version });
  // The hub's own update that was put back says so whole: it was tried, and the previous version runs (agent-305).
  if (code === 'update.hub_put_back') return errorText(code, { version: params?.version ?? offer.version }) ?? t('machine-update-err-other');
  if (code !== 'update.not_available') {
    // t-13602: a refusal that can come after the update was sent (no answer in time, the link ended) never invites a second update; any
    // other code without words of its own says what happened and that nothing was changed.
    const key = updateErrorKey(code);
    return UNCERTAIN.has(code) || key === 'machine-update-err-other' ? refusalSentence({ code, params }, UPDATE_OUTCOME) : t(key);
  }
  return compareVersions(offer.version, hubVersion) > 0
    ? t('machine-update-err-hub-older', { from: hubVersion, version: offer.version })
    : t('machine-update-err-not-available', { version: offer.version });
}

export function LinuxUpdateCheck() {
  return <span data-linux-update-check="">{t('machine-update-linux-check')}</span>;
}

// A restart is reported before the installer takes over. The window cannot tell why an older
// version is still running. Count continuous online time here, independent of the machine's clock.
function RestartWait() {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setSlow(true), UPDATE_START_WAIT_MS + 30_000);
    return () => clearTimeout(timer);
  }, []);
  return slow ? <LinuxUpdateCheck /> : t('machine-update-stage-restarting');
}

export function restartStatus(machine: MachineModel | undefined, version: string, since: number | undefined) {
  const progress = machine?.update;
  return machine?.online && machine.os.toLowerCase() === 'linux' && machine.build && versionShape(machine.build)
    && compareVersions(machine.build, version) < 0 && progress?.stage === 'restarting'
    && progress.version === version && progress.atMs > (since ?? 0)
    ? <RestartWait key={progress.atMs} />
    : t('machine-update-stage-restarting');
}

// ADR-0019 Amendment A (t-645): updating one machine from the window. Before anything is sent the dialog says what will happen: the
// machine, its version now and the new one, the channel, that its agents keep running and that it restarts its node. Cancel is the
// focused answer. Once sent, it follows the machine's own word (`NodeUpdateProgress`, only what the machine said after this send) until
// the machine runs the new version, or says why it refused; the machine checks everything again itself. The window does not know which
// machine runs the hub unless the hub marked it, so without that mark the dialog says what an update does there (ADR-0019 Amendment A,
// decision 9); with it, only that machine's dialog says it.
export function MachineUpdate({ machine, agents = [], offer, hubVersion, hubMachine, actions, onClose, returnFocus, fallbackFocus }: {
  machine: MachineModel;
  /** The window's agents, for those of this machine that stop (F2662: confined ones). */
  agents?: readonly AgentTileModel[];
  offer: UpdateOffer;
  hubVersion: string;
  /** The machine that runs the hub, when the window knows it (ADR-0019 Amendment A decision 9). */
  hubMachine?: string;
  actions: UpdateActions;
  onClose: () => void;
} & DialogReturnFocus) {
  // The machine reports its new build before the result dialog closes.
  const [fromBuild, setFromBuild] = useState<string>();
  const [sent, setSent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Refusal>();
  const busyRef = useRef(false);
  // The machine's last word on an update before this send: progress from an earlier attempt is not this one's.
  const since = useRef<number | undefined>(undefined);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const progress = since.current !== undefined && machine.update && machine.update.version === offer.version && machine.update.atMs > since.current
    ? machine.update
    : undefined;
  const refused = progress?.stage === 'refused' || progress?.stage === 'put_back';
  // Back on the new version, online, with no refusal or put-back said for this send: done (a done word is not needed, an older
  // program never says it). A put-back said later still wins: the machine runs the previous version again.
  const updated = machine.online && machine.build === offer.version && !refused;
  // Before it is sent the offer must still fit the live machine: online, taking updates, and older than the offer.
  const stale = !sent && (!updatable(machine) || compareVersions(machine.build ?? '', offer.version) >= 0);
  const send = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setFromBuild(machine.build);
    setBusy(true);
    setFailure(undefined);
    since.current = machine.update?.atMs ?? 0;
    try {
      await actions.update(machine.id, offer);
      if (mounted.current) setSent(true);
    } catch (e) {
      if (mounted.current) {
        setFromBuild(undefined);
        setFailure(refusalOf(e) ?? { code: 'error' });
      }
    } finally {
      busyRef.current = false;
      if (mounted.current) setBusy(false);
    }
  };
  const failureText = (code: string) => updateFailureText(code, offer, hubVersion);
  const stageText = progress?.stage === 'put_back'
    ? t('machine-update-put-back', { version: offer.version })
    : progress?.stage === 'refused'
      ? failureText(progress.code)
      : updated
        ? t('machine-update-done', { version: offer.version })
        : progress?.stage === 'restarting' ? restartStatus(machine, offer.version, since.current)
        : t(`machine-update-stage-${(progress?.stage ?? 'sent').replace('_', '-')}`);
  // Away while it restarts is expected; before that, the machine went out of reach with the update asked.
  const away = sent && !machine.online && !updated && !refused && progress?.stage !== 'restarting';
  // t-601: a Mac that stays away after `restarting` may lack the Local Network permission. The clock ticks only while that can still come.
  const restartingAway = sent && !machine.online && progress?.stage === 'restarting';
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!restartingAway) return;
    const id = setInterval(() => setNow(Date.now()), 5000);
    return () => clearInterval(id);
  }, [restartingAway]);
  const localNetwork = restartingAway && localNetworkHint({ ...machine, update: progress }, now);
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="machine-update-explain"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (busy) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (busy) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog machine-update">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">
                {t('machine-update-title', { name: isolated(machine.name), version: offer.version })}
              </Dialog.Title>
              <p id="machine-update-explain" className="muted m-0">{t('machine-update-explain')}</p>
            </div>
          </div>
          <dl className="machine-update__facts m-0 grid gap-1">
            <div><dt>{t('machine-update-machine')}</dt><dd><bdi>{machine.name}</bdi>{machine.name !== machine.id && <> <bdi className="font-mono muted">{machine.id}</bdi></>}</dd></div>
            <div><dt>{t('machine-update-version')}</dt><dd><bdi className="font-mono">{fromBuild ?? machine.build}</bdi> → <bdi className="font-mono">{offer.version}</bdi></dd></div>
            <div><dt>{t('machine-update-channel')}</dt><dd>{t(`machine-update-channel-${offer.channel}`)}</dd></div>
            <div><dt>{t('machine-update-agents')}</dt><dd>{updateAgentsLines(machine, agents).map(([key, count]) => t(key, { count })).join(' ')}</dd></div>
          </dl>
          <p className="m-0">{t('machine-update-restarts')}</p>
          {keeperOlder(machine) && <div className="grid gap-1" data-keeper-older>
            <p className="m-0 font-medium">{t('machine-keeper-older-title')}</p>
            <p className="muted m-0">{t('machine-keeper-older')}</p>
          </div>}
          {hubMachine === machine.id
            ? <p className="m-0">{t('machine-update-hub-here', { version: offer.version })}</p>
            : hubMachine === undefined && <p className="muted m-0">{t('machine-update-hub-note', { version: offer.version })}</p>}
          {sent && <p role={refused ? 'alert' : 'status'} className={refused ? 'm-0 text-danger' : 'm-0'}>{stageText}</p>}
          {away && <p className="muted m-0">{t('machine-update-away')}</p>}
          {localNetwork && <div className="grid gap-1">
            <p className="m-0 font-medium">{t('machine-local-network-title', { name: isolated(machine.name) })}</p>
            <p className="muted m-0">{t('machine-local-network-explain')}</p>
          </div>}
          {failure && <p role="alert" className="m-0 text-danger">{updateFailureText(failure.code, offer, hubVersion, failure.params)}</p>}
          {stale && <p className="muted m-0">{t('machine-update-stale')}</p>}
          <div className="dialog-actions flex flex-wrap justify-end gap-2">
            <Button data-keep variant="secondary" disabled={busy} onClick={onClose}>{t(sent ? 'machine-update-close' : 'machine-update-cancel')}</Button>
            {!sent && <Button variant="primary" disabled={busy || stale} onClick={() => { void send(); }}>{t('machine-update-confirm', { version: offer.version })}</Button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
