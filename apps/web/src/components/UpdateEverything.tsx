import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { alreadyThere, follow, type FleetStep } from '../net/fleetUpdate';
import { keepFailureKey } from '../net/hubRelease';
import { offerFor, updatable, type UpdateActions, type UpdateOffer } from '../net/nodeUpdate';
import { HUB_TIMING, hubVerdict, othersOffered, type HubTiming } from '../net/updateEverything';
import { NODE_BACK_WITHIN_MS } from '../net/nodeRestart';
import type { AgentTileModel } from '../model';
import { confinedStopping, updateAgentsLines } from '../net/nodeRestart';
import type { MachineModel } from '../net/view';
import { Icon } from './Icon';
import { Button } from './kit';
import { restoreDialogFocus, type DialogReturnFocus } from './kit/dialogFocus';
import { updateFailureText } from './MachineUpdate';
import { isolated } from './pairChoice';
import { stringParams } from '../net/errorText';

type PartState = 'waiting' | 'updating' | 'done' | 'skipped' | 'failed';
interface Part { state: PartState; text?: string }

// ADR-0019 Amendment C, C3c (t-5509): "Update everything". Before anything is sent the dialog says what happens, in order: your Agora
// gets the version (unless it keeps it), the machine it runs on takes it, your Agora restarts into it (this window reconnects by
// itself), then the other machines follow one at a time. Cancel is focused. Each part waits for the one before: the machine is followed
// by its own word (`follow`, as for one machine), and your Agora by the version it answers after the restart (`hubVerdict`). The first
// part that fails stops the rest and says why; your Agora that did not start on the new version went back, with its machine. Once your
// Agora runs the new version the other machines are handed to the whole-fleet run (`onMachines`), which starts at once.
export function UpdateEverything({ version, kept, hubVersion, home, machines, agents = [], live, actions, onMachines, onClose, timing = HUB_TIMING, returnFocus, fallbackFocus }: {
  /** The version to update to, newer than your Agora. */
  version: string;
  /** Whether your Agora keeps it already. */
  kept: boolean;
  hubVersion: string;
  /** The machine your Agora runs on, as it was when the dialog opened. */
  home: MachineModel;
  /** The live machines. */
  machines: readonly MachineModel[];
  /** The window's agents, for those of your machine that stop (F2662: confined ones). */
  agents?: readonly AgentTileModel[];
  /** Whether this window's link to your Agora is up now (its drop after the restart's answer is the restart). */
  live: boolean;
  actions: UpdateActions & Required<Pick<UpdateActions, 'keep' | 'restartHub'>>;
  /** Your Agora runs `version`: the other machines and their offers, for the whole-fleet run. */
  onMachines: (entries: { machine: MachineModel; offer: UpdateOffer }[], hubVersion: string) => void;
  onClose: () => void;
  timing?: HubTiming;
} & DialogReturnFocus) {
  const [phase, setPhase] = useState<'choose' | 'running' | 'ended'>('choose');
  const [keep, setKeep] = useState<Part>({ state: kept ? 'skipped' : 'waiting' });
  const [homePart, setHomePart] = useState<Part>({ state: 'waiting' });
  const [hub, setHub] = useState<Part>({ state: 'waiting' });
  const [connectionHelp, setConnectionHelp] = useState(false);
  const [summary, setSummary] = useState<{ failed: boolean; text: string }>();
  const homeStep = useRef<FleetStep | undefined>(undefined);
  const liveRef = useRef(machines);
  liveRef.current = machines;
  const sawDrop = useRef(false);
  const startingRef = useRef(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; startingRef.current = false; }; }, []);
  const others = machines.filter((m) => m.id !== home.id && updatable(m));
  const homeNow = () => liveRef.current.find((m) => m.id === home.id);
  // t-6589: on any machine of the run, an agent confined to its folder stops (F2662); the dialog's own line says so.
  const confinedStops = [home, ...others].some((m) => confinedStopping(m, agents) > 0);

  const fail = (set: (p: Part) => void, text: string) => {
    if (!mounted.current) return;
    set({ state: 'failed', text });
    setSummary({ failed: true, text: t('everything-ended-failed') });
    setPhase('ended');
  };

  // Your Agora restarts into `version` and is followed until it answers on it, went back, or says nothing for too long.
  const restart = async () => {
    setHub({ state: 'updating', text: t('everything-hub-restarting') });
    sawDrop.current = false;
    try {
      await actions.restartHub();
    } catch (e) {
      // The answer can be lost as your Agora exits: that is the restart, not a refusal.
      const code = (e as { code?: string })?.code ?? 'error';
      if (code !== 'node.offline') { fail(setHub, updateFailureText(code, { version } as UpdateOffer, version)); return; }
      sawDrop.current = true;
    }
    const answeredAt = Date.now();
    for (;;) {
      await new Promise((r) => setTimeout(r, timing.pollMs));
      if (!mounted.current) return;
      let listed: Awaited<ReturnType<UpdateActions['releases']>> | undefined;
      try { listed = await actions.releases(); } catch { sawDrop.current = true; }
      if (!mounted.current) return;
      setConnectionHelp(!listed?.hubVersion && Date.now() - answeredAt >= Math.min(15_000, timing.verdictMs));
      const verdict = hubVerdict(version, listed?.hubVersion, sawDrop.current, Date.now() - answeredAt, timing);
      if (verdict === 'wait') continue;
      if (verdict === 'put_back') {
        // Its machine went back with it (its supervisor's put-back), whatever its row said before.
        const old = listed?.hubVersion ?? hubVersion;
        setHomePart({ state: 'failed', text: t('everything-home-went-back', { old }) });
        fail(setHub, t('everything-hub-put-back', { version, old }));
        return;
      }
      if (verdict === 'gone') { fail(setHub, t('everything-hub-gone')); return; }
      // t-10673: your Agora answers before its machine's Agora has connected to it again; the row is done only once the machine is
      // listed again, and after a while says, calmly, that it has not connected yet (its agents keep running).
      const hubAt = Date.now();
      let machineLate = false;
      while (homeNow()?.online === false) {
        if (Date.now() - hubAt > (timing.machineMs ?? NODE_BACK_WITHIN_MS)) { machineLate = true; break; }
        setHub({ state: 'updating', text: t('everything-hub-waiting-machine', { version, name: home.name }) });
        await new Promise((r) => setTimeout(r, timing.pollMs));
        if (!mounted.current) return;
      }
      setHub({ state: 'done', text: t(machineLate ? 'everything-hub-done-machine-late' : 'everything-hub-done', { version, name: home.name }) });
      const entries = listed ? await othersOffered(liveRef.current, listed.releases, listed.hubVersion, home.id) : [];
      if (!mounted.current) return;
      if (entries.length > 0) { onMachines(entries, listed?.hubVersion ?? version); return; }
      setSummary({ failed: false, text: t('everything-ended-done', { version }) });
      setPhase('ended');
      return;
    }
  };

  const start = async () => {
    if (startingRef.current || phase !== 'choose') return;
    startingRef.current = true;
    setPhase('running');
    if (!kept) {
      setKeep({ state: 'updating', text: t('release-getting') });
      try { await actions.keep(version); } catch (e) { fail(setKeep, t(keepFailureKey(e))); return; }
      if (!mounted.current) return;
      setKeep({ state: 'done', text: t('release-ready', { version }) });
    }
    const now = homeNow();
    const there: UpdateOffer = { version } as UpdateOffer;
    if (alreadyThere(now, there)) { setHomePart({ state: 'skipped', text: t('fleet-update-row-skipped', { version }) }); void restart(); return; }
    let offer: UpdateOffer | undefined;
    try {
      const { releases } = await actions.releases();
      offer = now && updatable(now) ? await offerFor(releases, now.build ?? '', now.releaseTarget ?? '', now.updateChannel ?? '', version) : undefined;
    } catch { offer = undefined; }
    if (!mounted.current) return;
    if (!offer || offer.version !== version) { fail(setHomePart, t('everything-home-no-offer', { version })); return; }
    const since = now?.update?.atMs ?? 0;
    setHomePart({ state: 'updating', text: t('machine-update-stage-sent') });
    try {
      await actions.update(home.id, offer);
    } catch (e) {
      fail(setHomePart, updateFailureText((e as { code?: string })?.code ?? 'error', offer, version, stringParams(e)));
      return;
    }
    if (!mounted.current) return;
    homeStep.current = { machine: home, offer, state: 'updating', since };
    followHome();
  };

  // The machine your Agora runs on, as its own word says (`follow`): done once it runs `version`, then your Agora restarts.
  const followHome = () => {
    if (!mounted.current) return;
    const step = homeStep.current;
    if (!step || step.state !== 'updating') return;
    const next = follow(step, homeNow());
    if (next === step) return;
    homeStep.current = next;
    if (next.state === 'failed') { fail(setHomePart, updateFailureText(next.code ?? 'error', next.offer, version)); return; }
    if (next.state === 'done') { setHomePart({ state: 'done', text: t('machine-update-done', { version }) }); void restart(); return; }
    setHomePart({ state: 'updating', text: t(`machine-update-stage-${(next.stage ?? 'sent').replace('_', '-')}`) });
  };
  useEffect(followHome, [machines]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (!live && hub.state === 'updating') sawDrop.current = true; }, [live, hub.state]);

  const row = (key: string, name: ReactNode, detail: string, part: Part) => (
    <li key={key} className="fleet-update__row" data-everything={key} data-state={part.state}>
      <span aria-hidden className={`fleet-update__mark fleet-update__mark--${part.state}`} />
      <div className="grid min-w-0 gap-0.5">
        <span className="truncate">{name}</span>
        <span className="text-xs text-muted">{detail}</span>
        <span role={part.state === 'failed' ? 'alert' : undefined} className={part.state === 'failed' ? 'text-xs text-danger' : 'text-xs'}>
          {part.text ?? t(phase === 'choose' ? 'fleet-update-row-ready' : 'fleet-update-row-waiting')}
        </span>
      </div>
    </li>
  );
  const running = phase === 'running';

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open && !running) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content role="alertdialog" aria-describedby="everything-explain"
          onCloseAutoFocus={(event) => restoreDialogFocus(event, returnFocus, fallbackFocus)}
          onEscapeKeyDown={(e) => { if (running) e.preventDefault(); }}
          onPointerDownOutside={(e) => { if (running) e.preventDefault(); }}
          onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).querySelector<HTMLElement>('[data-keep]')?.focus(); }}
          className="kit-dialog machine-update fleet-update" data-everything-dialog="">
          <div className="flex items-start gap-3">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="download" /></span>
            <div className="grid min-w-0 gap-1">
              <Dialog.Title className="m-0 text-base font-semibold tracking-normal text-ink normal-case">{t('everything-title', { version })}</Dialog.Title>
              <p id="everything-explain" className="muted m-0">{t(confinedStops ? 'everything-explain-confined' : 'everything-explain')}</p>
            </div>
          </div>
          <ol className="fleet-update__list m-0 list-none p-0">
            {!kept && row('keep', t('everything-row-keep', { version }), t('everything-row-keep-detail'), keep)}
            {row('home', <><bdi className="font-medium">{home.name}</bdi>{' '}<bdi className="font-mono text-xs">{home.build}</bdi> → <bdi className="font-mono text-xs">{version}</bdi></>,
              `${t('everything-row-home-detail')} ${updateAgentsLines(homeNow() ?? home, agents).map(([key, count]) => t(key, { count })).join(' ')}`, homePart)}
            {row('hub', <>{t('everything-row-hub')}{' '}<bdi className="font-mono text-xs">{hubVersion}</bdi> → <bdi className="font-mono text-xs">{version}</bdi></>,
              t('everything-row-hub-detail'), hub)}
          </ol>
          {connectionHelp && <p role="status" className="m-0 text-sm">
            {t('everything-connection-help')}{' '}
            {/^https?:$/.test(location.protocol) && <a className="underline" href={location.origin} target="_blank" rel="noopener noreferrer">{t('everything-open-tab')}</a>}
          </p>}
          <p className="m-0">{others.length > 0
            ? t('everything-others', { count: others.length, names: others.map((m) => isolated(m.name)).join(', ') })
            : t('everything-others-none')}</p>
          {summary && <p role="status" className={summary.failed ? 'm-0 text-danger' : 'm-0'}>{summary.text}</p>}
          <div className="flex flex-wrap justify-end gap-2">
            {phase === 'choose' && <>
              <Button data-keep variant="secondary" onClick={onClose}>{t('machine-update-cancel')}</Button>
              <Button variant="primary" onClick={() => { void start(); }}>{t('everything-confirm')}</Button>
            </>}
            {running && <Button data-keep variant="secondary" disabled aria-busy>{t('everything-running')}</Button>}
            {phase === 'ended' && <Button data-keep variant="secondary" onClick={onClose}>{t('machine-update-close')}</Button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
