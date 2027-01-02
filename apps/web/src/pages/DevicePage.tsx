import './deviceWords';
import { AttentionSettings } from '../components/AttentionSettings';
import type { InstallActions } from '../components/AgentInstall';
import type { SelfUpdates } from '../components/AgentSelfUpdate';
import type { InstallFinished } from '../net/agentInstall';
import { SoundSettings } from '../components/SoundSettings';
import { AppNotifySettings } from '../components/AppNotifySettings';
import { useAppNotify } from '../components/useAppNotify';
import { KeyboardSettings } from '../keys/KeyboardSettings';
import { AppearanceSettings } from '../settings/AppearanceSettings';
import type { PasskeyResult } from '../net/passkey';
import { type KindChoice } from '../components/StartAgent';
import { Icon } from '../components/Icon';
import { when } from '../net/time';
import { Mark } from '../components/StateBadge';
import { Button, ConfirmDialog, CopyChip, Pill, SettingRow } from '../components/kit';
import '../shell/places/settings/settings.css';
import { SettingsBlock, SettingsCard, SystemTile } from '../components/SettingsCard';
import { AboutSettings } from '../settings/AboutSettings';
import { isolated } from '../components/pairChoice';
import type { MachineModel } from '../net/view';
import type { Device } from '../net/approval';
import { removalQuestion, type Removal } from './deviceRemoval';
import { browserName, deviceLabel } from '../net/devices';
import { AgentsSettings } from '../components/AgentsSettings';
import { ReadyAgentSettings } from '../components/ReadyAgentSettings';
import { SharedSettings, type SharedProject } from '../components/SharedSettings';
import type { SharedSource } from '../net/share';
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from 'react';
import { TrustTerminal } from '../components/TrustHint';
import { visible } from '../net/hidden';
import { openAddress } from '../net/hubReach';
import { t } from '../i18n';
import type { SettingsSection } from '../shell/places/settings/sections';

const QrAddress = lazy(() => import('../components/QrAddress'));

// ADR-0061: one of the person's devices as "This device" lists it.
export interface MyDevice { id: string; name: string; fingerprint: string; lastUsedMs: number; trustedOn: string[]; waiting: boolean; removed: boolean; signIns?: number; sameSignIn?: readonly string[] }

// How an owner makes a machine trust this browser (ADR-0061): which machines trust it, asking another device of theirs to approve it,
// or the command to run on the machine. Fingerprints are what people compare, so every device is shown with its own. The screen
// password and the idle lock live here too (ADR-0067). `passkeyNeedsPassword`: this browser is on another machine and a screen
// password is set, so adding a passkey needs it (ADR-0067).
// Every section is a settings card (an icon, a title, one line and its state, then setting rows). Removing another device asks first, in
// a dialog whose safe answer comes first.
export function DevicePage({ device, onTheme, only, onAddPasskey, passkeyNeedsPassword = false, security, sessions, fingerprint, machines, trustedOn, others, asked, onAsk, removed = false, onStartAgain, onRemove, loadKinds, installs, installsFinished, selfUpdates, shared, now: fixedNow, version, hubOwner, linkLive, watching }: {
  /** Undefined while loading, null when the browser could not keep a key. */
  device: Device | null | undefined;
  // Opens the theme editor in the window (ADR-0068).
  onTheme?: () => void;
  /** The section whose cards to draw (t-3703; t-5516 step 6 retired the whole page): Settings draws one section at a time, in the shell's
   *  place, on the phone's section screen and in the gallery's sheet. Terminal, Plugins and Advanced are drawn by Settings itself;
   *  Machines is a place of its own. */
  only: SettingsSection;
  onAddPasskey?: (password?: string) => Promise<PasskeyResult>;
  passkeyNeedsPassword?: boolean;
  security?: ReactNode;
  // Where you're signed in (ADR-0067 rung 5), for a window signed in to a hub.
  sessions?: ReactNode;
  fingerprint?: string;
  // Every machine, and the ids of the ones that trust this browser.
  machines?: readonly MachineModel[];
  trustedOn?: readonly string[];
  // The person's other devices.
  others?: readonly MyDevice[];
  asked?: boolean;
  onAsk?: () => Promise<boolean>;
  /** This browser's device was removed by the owner: asking fails for good; it may start again with a new key (audit F493). */
  removed?: boolean;
  onStartAgain?: () => Promise<boolean>;
  /** `'lost'`: the answer was lost after it was sent, so it may have been done (the device list says). */
  onRemove?: (id: string) => Promise<Removal>;
  // What a machine can start (Settings → Agents); without it (no live hub) the section is not offered.
  loadKinds?: (node: string) => Promise<KindChoice[]>;
  /** ADR-0142: installing agents on the machines that offer it (the owner's window). */
  installs?: InstallActions;
  installsFinished?: readonly InstallFinished[];
  /** ADR-0166: running agents' own updaters on a machine (the owner's window). */
  selfUpdates?: SelfUpdates;
  // Settings → Shared (ADR-0122), for the owner of a live hub; without it the section is not offered.
  shared?: { source: SharedSource; projects: readonly SharedProject[]; canSign: boolean; linkLive?: boolean; onLateFailure?: (failure: { name: string; key: string }) => void };
  /** t-13635: this window's connection to your Agora is live (Agents reads its machines again when it comes back). */
  linkLive?: boolean;
  // The moment dates are written against (the demo page fixes it, so its screenshots do not move); now by default.
  now?: number;
  /** Agora's version in this window, for About and updates; the build's own when left out (the gallery fixes one). */
  version?: string;
  hubOwner?: boolean;
  /** t-19506: a viewer's window; Helpers are only read. */
  watching?: boolean;
}) {
  const [passkeyNotice, setPasskeyNotice] = useState<string | undefined>();
  const [password, setPassword] = useState('');
  const [ask, setAsk] = useState<'asked' | 'failed' | 'uncertain' | undefined>();
  const [again, setAgain] = useState<'busy' | 'failed' | undefined>();
  const againRunning = useRef(false);
  const againGen = useRef(0);
  useEffect(() => {
    if (!removed) {
      againGen.current++;
      againRunning.current = false;
      setAgain(undefined);
    }
  }, [removed]);
  useEffect(() => () => { againGen.current++; againRunning.current = false; }, []);
  const [askBusy, setAskBusy] = useState(false);
  const askBusyRef = useRef(false);
  const askGen = useRef(0);
  useEffect(() => { askGen.current++; askBusyRef.current = false; setAskBusy(false); }, [onAsk]);
  useEffect(() => () => { askGen.current++; askBusyRef.current = false; }, []);
  const [removingIds, setRemovingIds] = useState<ReadonlySet<string>>(() => new Set());
  // What the last removal of each device came to when it was not done: refused or never sent, or its answer lost (it may have been).
  const [removeFailedIds, setRemoveFailedIds] = useState<ReadonlyMap<string, 'failed' | 'lost'>>(() => new Map());
  const [endedSignIns, setEndedSignIns] = useState<ReadonlyMap<string, number>>(() => new Map());
  const removeGen = useRef(0);
  const removingRef = useRef(new Set<string>());
  useEffect(() => { removeGen.current++; removingRef.current.clear(); setRemovingIds(new Set()); setRemoveFailedIds(new Map()); setEndedSignIns(new Map()); }, [onRemove]);
  useEffect(() => () => { removeGen.current++; removingRef.current.clear(); }, []);
  const [confirmingId, setConfirming] = useState<string>();
  const confirming = others?.find(d => d.id === confirmingId && !d.removed);
  const removeOpener = useRef<HTMLButtonElement>(null);
  const otherDevices = useRef<HTMLUListElement>(null);
  const name = (id: string) => visible(machines?.find((m) => m.id === id)?.name ?? id);
  const missing = (machines ?? []).filter((m) => !trustedOn?.includes(m.id));
  const canVouch = (trustedOn?.length ?? 0) > 0;
  const inApp = useAppNotify(); // the desktop app's own notifications have a card there only
  const on = (s: SettingsSection) => only === s;
  const addDeviceAddress = hubOwner && on('devices') ? openAddress() : undefined;
  const now = fixedNow ?? Date.now();
  const anchor = (id: string) => ({ id: `settings-${id}`, className: 'set-anchor' });
  const [passkeyBusy, setPasskeyBusy] = useState(false);
  const passkeyRunning = useRef(false);
  const passkeyGen = useRef(0);
  // Not reset when `onAddPasskey` changes: App passes a new function on every render (live updates), and a reset there dropped the
  // ceremony in flight and let the button be pressed again. Only the unmount ends what is pending.
  useEffect(() => () => { passkeyGen.current++; passkeyRunning.current = false; }, []);
  const addPasskey = () => {
    if (!onAddPasskey || passkeyRunning.current) return;
    passkeyRunning.current = true;
    const gen = ++passkeyGen.current;
    setPasskeyBusy(true);
    void onAddPasskey(passkeyNeedsPassword ? password : undefined).then((result) => {
      if (passkeyGen.current !== gen) return;
      passkeyRunning.current = false;
      setPasskeyBusy(false);
      if (!result.ok && result.reason === 'busy') { setPasskeyNotice('password-busy'); return; }
      setPasskeyNotice(result.ok ? 'device-passkey-added' : result.reason === 'unanswered' ? 'device-passkey-unanswered' : 'device-passkey-failed');
      setPassword('');
    }, () => {
      if (passkeyGen.current !== gen) return;
      passkeyRunning.current = false;
      setPasskeyBusy(false);
      setPasskeyNotice('device-passkey-failed');
    });
  };
  const addButton = <Button disabled={passkeyBusy || (passkeyNeedsPassword && !password)} onClick={addPasskey}><Icon name="plus" className="size-3.5" />{t('device-passkey-add')}</Button>;
  const trusted = trustedOn?.length ?? 0;
  const trustPill = !machines?.length ? undefined : trusted > 0
    ? <Pill tone="finished" icon={<Icon name="check" className="size-3" />}>{t('device-trust-on', { count: trusted })}</Pill>
    : <Pill tone="plain">{t('device-trust-none')}</Pill>;
  const remove = () => {
    const d = confirming;
    setConfirming(undefined);
    if (!d || !onRemove || removingRef.current.has(d.id)) return;
    removingRef.current.add(d.id);
    const gen = removeGen.current;
    setEndedSignIns(s => { const n = new Map(s); n.delete(d.id); return n; });
    setRemovingIds((s) => { const n = new Set(s); n.add(d.id); return n; });
    setRemoveFailedIds((s) => { if (!s.has(d.id)) return s; const n = new Map(s); n.delete(d.id); return n; });
    void onRemove(d.id).then(
      (ok) => {
        if (removeGen.current !== gen) return;
        removingRef.current.delete(d.id);
        setRemovingIds((s) => { if (!s.has(d.id)) return s; const n = new Set(s); n.delete(d.id); return n; });
        if (typeof ok === 'object') setEndedSignIns(s => new Map(s).set(d.id, ok.endedSignIns));
        else if (ok !== true) setRemoveFailedIds((s) => new Map(s).set(d.id, ok === 'lost' ? 'lost' : 'failed'));
      },
      () => {
        if (removeGen.current !== gen) return;
        removingRef.current.delete(d.id);
        setRemovingIds((s) => { if (!s.has(d.id)) return s; const n = new Set(s); n.delete(d.id); return n; });
        setRemoveFailedIds((s) => new Map(s).set(d.id, 'failed'));
      },
    );
  };
  return (
    <div className="set-only" data-settings="" data-settings-only={only}>
      <div className="set-only__body">
        <div className="set-content">
          <div className="set-group">
            {device === null && on('devices') && (
              <SettingsCard id="device" icon="monitor" title={t('settings-device')} description={t('device-key-unavailable')} />
            )}
            {device && on('devices') && (
              <SettingsCard id="device" icon="monitor" title={t('settings-device')} description={t('device-desc')} end={trustPill}>
                {/* t-5434: named as the machines' lists name it (the name it registers under and the end of its id), the whole id in the
                    tooltip, to compare with a machine that asks. */}
                <SettingRow label={t('device-name')}>{() => <span className="set-value" title={device.id} data-device-name="">{deviceLabel(browserName(), device.id)}</span>}</SettingRow>
                {fingerprint && <SettingRow label={t('device-fingerprint')} hint={t('device-fingerprint-hint')}>{() => <span className="set-print mono">{fingerprint}</span>}</SettingRow>}
                {removed && onStartAgain && (
                  <SettingRow label={t('device-removed-title')} hint={t('device-removed-hint')}>
                    {() => <Button variant="primary" disabled={again === 'busy'} onClick={() => {
                      if (againRunning.current) return;
                      againRunning.current = true;
                      const gen = ++againGen.current;
                      setAgain('busy');
                      void onStartAgain().then(
                        (ok) => {
                          if (againGen.current !== gen) return;
                          againRunning.current = false;
                          setAgain(ok ? undefined : 'failed');
                        },
                        () => {
                          if (againGen.current !== gen) return;
                          againRunning.current = false;
                          setAgain('failed');
                        },
                      );
                    }}>{t('device-start-again')}</Button>}
                  </SettingRow>
                )}
                {removed && onStartAgain && again === 'failed' && <SettingsBlock><p role="alert" className="m-0 text-danger">{t('device-start-again-failed')}</p></SettingsBlock>}
                {!removed && onAsk && missing.length > 0 && (
                  <SettingRow label={t('device-add-title')} hint={t('device-add-intro', { fingerprint: fingerprint ?? '' })}>
                    {() => <Button variant="primary" className="h-auto min-h-8 max-w-full py-1 whitespace-normal wrap-anywhere" disabled={askBusy} onClick={() => {
                      if (askBusyRef.current) return;
                      askBusyRef.current = true;
                      const gen = ++askGen.current;
                      setAskBusy(true);
                      void onAsk().then(
                        (ok) => { if (askGen.current === gen) setAsk(ok ? 'asked' : 'failed'); },
                        () => { if (askGen.current === gen) setAsk('uncertain'); },
                      ).finally(() => {
                        if (askGen.current === gen) { askBusyRef.current = false; setAskBusy(false); }
                      });
                    }}>{t('device-ask')}</Button>}
                  </SettingRow>
                )}
                {!removed && onAsk && missing.length > 0 && (ask === 'asked' || (asked && ask === undefined)) && <SettingsBlock><p role="status" className="m-0">{t('device-asked', { fingerprint: fingerprint ?? '' })}</p></SettingsBlock>}
                {!removed && onAsk && missing.length > 0 && (ask === 'failed' || ask === 'uncertain') && <SettingsBlock><p role="alert" className="m-0 text-danger">{t(ask === 'failed' ? 'device-ask-failed' : 'device-ask-uncertain')}</p></SettingsBlock>}
                {!removed && (missing.length > 0 || !machines?.length) && (
                  <SettingsBlock>
                    {hubOwner && <TrustTerminal machine={missing.length === 1 ? name(missing[0]!.id) : t('trust-terminal-machine')}
                      binary={missing.length === 1 ? missing[0]?.binary : undefined} os={missing.length === 1 ? missing[0]?.os : undefined} />}
                    <p className="muted m-0">{t('device-command-intro')}</p>
                    <p className="mono codebox m-0">agora node trust {device.id} {device.publicKeyHex}</p>
                  </SettingsBlock>
                )}
              </SettingsCard>
            )}
            {addDeviceAddress && (
              <SettingsCard id="add-device" icon="globe" title={t('device-add-other-title')} description={t('device-add-other-desc')}>
                <div className="set-item">
                  <Suspense fallback={null}><QrAddress address={addDeviceAddress} label={t('reach-qr-label', { address: visible(addDeviceAddress) })} /></Suspense>
                  <div className="set-item__main"><CopyChip text={addDeviceAddress} label={visible(addDeviceAddress)} /></div>
                </div>
              </SettingsCard>
            )}
            {on('appearance') && <AppearanceSettings onTheme={onTheme} />}
            {on('keyboard') && <KeyboardSettings />}
            {on('notifications') && <>
              <div {...anchor('notifications')}><AttentionSettings /></div>
              <SoundSettings />
              {inApp && <AppNotifySettings />}
            </>}
            {onAddPasskey && on('sign-in') && (
              <SettingsCard id="passkeys" icon="key" title={t('settings-passkeys')} description={t('device-passkey-intro')} end={passkeyNeedsPassword ? undefined : addButton}>
                {passkeyNeedsPassword && (
                  <form className="set-form" onSubmit={(e) => { e.preventDefault(); if (password) addPasskey(); }}>
                    <div className="set-form__row">
                      <label htmlFor="passkey-password" className="set-form__label">{t('signin-password')}</label>
                      <input id="passkey-password" type="password" name="passkey-password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
                    </div>
                    <div className="set-form__row"><span aria-hidden className="set-form__label" /><div className="set-form__actions">{addButton}</div></div>
                  </form>
                )}
                {passkeyNotice && <SettingsBlock><p role="status" className="m-0">{t(passkeyNotice)}</p></SettingsBlock>}
              </SettingsCard>
            )}
            {security && on('sign-in') && <div {...anchor('lock')}>{security}</div>}
            {on('sign-in') && sessions}
            {others && others.length > 0 && on('devices') && (
              <SettingsCard id="devices" icon="globe" title={t('device-others')} description={t('device-others-desc')}>
                <ul ref={otherDevices} tabIndex={-1} aria-label={t('device-others')} className="set-list">
                  {others.map((d) => {
                    const label = deviceLabel(d.name, d.id);
                    return (
                      <li key={d.id} className="set-item">
                        <SystemTile system={d.name} />
                        <span className="set-item__main">
                          <span className="set-item__name"><bdi>{label}</bdi></span>
                          <span className="set-item__meta"><span className="set-fp">{d.fingerprint}</span>{d.lastUsedMs > 0 && <span>{t('device-last-used', { when: when(d.lastUsedMs, now) })}</span>}</span>
                        </span>
                        <span className="set-item__end">
                          {d.removed ? <Pill>{t('device-removed')}</Pill>
                            : d.waiting ? <Pill tone="needs" icon={<Mark state="needs-you" />}>{t('device-waiting')}</Pill>
                            : d.trustedOn.length ? <Pill tone="finished" icon={<Icon name="check" className="size-3" />}>{t('device-trusted-on', { machines: d.trustedOn.map(name).join(', ') })}</Pill>
                            : <Pill>{t('device-trusted-nowhere')}</Pill>}
                          {onRemove && canVouch && !d.removed && (
                            <Button variant="danger-ghost" size="sm" aria-label={t('device-remove-named', { name: label })} disabled={removingIds.has(d.id)} onClick={(event) => { removeOpener.current = event.currentTarget; setConfirming(d.id); }}>
                              <Icon name="trash" className="size-3.5" />{t('device-remove')}
                            </Button>
                          )}
                        </span>
                        {endedSignIns.has(d.id) && <p role="status" data-ended-sign-ins="" className="set-item__alert set-item__alert--lost">{t('device-remove-ended', { count: endedSignIns.get(d.id) ?? 0 })}</p>}
                        {/* t-13635: the device list decides; under a device it shows as removed, no line says otherwise. */}
                        {!d.removed && removeFailedIds.get(d.id) === 'failed' && <p role="alert" className="set-item__alert">{t('device-remove-failed')}</p>}
                        {!d.removed && removeFailedIds.get(d.id) === 'lost' && <p role="status" className="set-item__alert set-item__alert--lost">{t('device-remove-lost')}</p>}
                      </li>
                    );
                  })}
                </ul>
              </SettingsCard>
            )}
          </div>
          <div className="set-group">
            {loadKinds && on('agents') && <div {...anchor('agents')}><AgentsSettings machines={machines ?? []} loadKinds={loadKinds} installs={installs} installsFinished={installsFinished} selfUpdates={selfUpdates} linkLive={linkLive} /></div>}
            {on('helpers') && <ReadyAgentSettings machines={machines ?? []} loadKinds={loadKinds} watching={watching} />}
            {on('about') && <AboutSettings machines={machines ?? []} version={version} owner={hubOwner} />}
            {shared && on('shared') && <SharedSettings source={shared.source} projects={shared.projects} canSign={shared.canSign} linkLive={shared.linkLive} onLateFailure={shared.onLateFailure} machineName={(id) => name(id)} />}
          </div>
        </div>
      </div>
      <ConfirmDialog open={!!confirming} title={t('device-remove-title', { name: isolated(confirming ? deviceLabel(confirming.name, confirming.id) : '') })} body={confirming && <span data-device-removal="" className="[overflow-wrap:anywhere]">{removalQuestion(confirming, others ?? [], device?.id)}</span>}
        returnFocus={() => removeOpener.current} fallbackFocus={() => otherDevices.current}
        cancel={t('device-remove-keep')} confirm={t('device-remove-confirm')} onCancel={() => setConfirming(undefined)} onConfirm={remove} />
    </div>
  );
}
