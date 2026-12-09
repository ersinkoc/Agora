import { AttentionSettings } from '../components/AttentionSettings';
import type { InstallActions } from '../components/AgentInstall';
import type { InstallFinished } from '../net/agentInstall';
import { SoundSettings } from '../components/SoundSettings';
import { AppNotifySettings } from '../components/AppNotifySettings';
import { useAppNotify } from '../components/useAppNotify';
import { KeyboardSettings } from '../keys/KeyboardSettings';
import { LanguagePicker } from '../components/LanguagePicker';
import { type Mode, themeStore } from '../themes/store';
import { themeName } from '../themes/messages';
import { ThemeSyncSetting } from '../themes/SyncPanels';
import type { PasskeyResult } from '../net/passkey';
import { type KindChoice } from '../components/StartAgent';
import { Icon, type IconName } from '../components/Icon';
import { ago, when } from '../net/time';
import { Mark } from '../components/StateBadge';
import { Button, ConfirmDialog, Pill, SegmentedControl, SettingRow, Tag } from '../components/kit';
import { SettingsBlock, SettingsCard, SystemTile } from '../components/SettingsCard';
import { isolated, peerText, systemName } from '../components/pairChoice';
import type { MachineModel } from '../net/view';
import type { Device } from '../net/approval';
import { browserName, deviceLabel } from '../net/devices';
import { AgentsSettings } from '../components/AgentsSettings';
import { ReadyAgentSettings } from '../components/ReadyAgentSettings';
import { SharedSettings, type SharedProject } from '../components/SharedSettings';
import type { SharedSource } from '../net/share';
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { visible } from '../net/hidden';
import { t } from '../i18n';
import { PageFrame } from './PageFrame';
import type { SettingsSection } from '../shell/places/settings/sections';

// ADR-0061: one of the person's devices as "This device" lists it.
export interface MyDevice { id: string; name: string; fingerprint: string; lastUsedMs: number; trustedOn: string[]; waiting: boolean; removed: boolean }

// How an owner makes a machine trust this browser (ADR-0061): which machines trust it, asking another device of theirs to approve it,
// or the command to run on the machine. Fingerprints are what people compare, so every device is shown with its own. The screen
// password and the idle lock live here too (ADR-0067). `passkeyNeedsPassword`: this browser is on another machine and a screen
// password is set, so adding a passkey needs it (ADR-0067).
// Every section is a settings card (an icon, a title, one line and its state, then setting rows); a side index on a wide screen, a row
// of links above the content on a narrow one. Removing another device asks first, in a dialog whose safe answer comes first.
export function DevicePage({ device, onBack, onTheme, section, only, onAddPasskey, passkeyNeedsPassword = false, security, sessions, fingerprint, machines, trustedOn, others, asked, onAsk, removed = false, onStartAgain, onRemove, loadKinds, installs, installsFinished, shared, now: fixedNow, base = '#/device' }: {
  device: Device | undefined;
  onBack: () => void;
  // Opens the theme editor in the window (ADR-0068).
  onTheme?: () => void;
  // The section of the page to bring into view (#/device/<section>).
  section?: string;
  /** The shell's Settings place draws one section at a time (t-3703): only its cards, without the page's frame, menu or group titles.
   *  Terminal, Plugins and Advanced are drawn by the place itself; Machines is a place of its own. */
  only?: SettingsSection;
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
  onRemove?: (id: string) => Promise<boolean>;
  // What a machine can start (Settings → Agents); without it (no live hub) the section is not offered.
  loadKinds?: (node: string) => Promise<KindChoice[]>;
  /** ADR-0142: installing agents on the machines that offer it (the owner's window). */
  installs?: InstallActions;
  installsFinished?: readonly InstallFinished[];
  // Settings → Shared (ADR-0122), for the owner of a live hub; without it the section is not offered.
  shared?: { source: SharedSource; projects: readonly SharedProject[]; canSign: boolean };
  // The moment dates are written against (the demo page fixes it, so its screenshots do not move); now by default.
  now?: number;
  // Where the section links point: #/device, or the demo page's own address.
  base?: string;
}) {
  const theme = useSyncExternalStore(themeStore.subscribe, themeStore.state, themeStore.state); // the theme's name below follows a change
  const [passkeyNotice, setPasskeyNotice] = useState<string | undefined>();
  const [password, setPassword] = useState('');
  const [ask, setAsk] = useState<'asked' | 'failed' | undefined>();
  const [again, setAgain] = useState<'busy' | 'failed' | undefined>();
  const [askBusy, setAskBusy] = useState(false);
  const askBusyRef = useRef(false);
  const askGen = useRef(0);
  useEffect(() => { askGen.current++; askBusyRef.current = false; setAskBusy(false); }, [onAsk]);
  useEffect(() => () => { askGen.current++; askBusyRef.current = false; }, []);
  const [removingIds, setRemovingIds] = useState<ReadonlySet<string>>(() => new Set());
  const [removeFailedIds, setRemoveFailedIds] = useState<ReadonlySet<string>>(() => new Set());
  const removeGen = useRef(0);
  useEffect(() => { removeGen.current++; setRemovingIds(new Set()); setRemoveFailedIds(new Set()); }, [onRemove]);
  useEffect(() => () => { removeGen.current++; }, []);
  const [confirming, setConfirming] = useState<MyDevice | undefined>();
  const name = (id: string) => visible(machines?.find((m) => m.id === id)?.name ?? id);
  const missing = (machines ?? []).filter((m) => !trustedOn?.includes(m.id));
  const canVouch = (trustedOn?.length ?? 0) > 0;
  const inApp = useAppNotify(); // the desktop app's own notifications have a card there only
  const on = (s: SettingsSection) => !only || only === s;
  const sections: { group: string; items: { id: string; label: string; icon: IconName; show: boolean; count?: number }[] }[] = [
    { group: 'settings-group-device', items: [
      { id: 'device', label: 'settings-device', icon: 'monitor', show: !!device },
      { id: 'appearance', label: 'device-appearance', icon: 'palette', show: true },
      { id: 'keyboard', label: 'keys-title', icon: 'keyboard', show: true },
      { id: 'notifications', label: 'attention-settings-title', icon: 'bell', show: true },
      { id: 'sounds', label: 'sounds-title', icon: 'volume', show: true },
      { id: 'app-notifications', label: 'app-notify-title', icon: 'bell', show: inApp },
      { id: 'passkeys', label: 'settings-passkeys', icon: 'key', show: !!onAddPasskey },
      { id: 'lock', label: 'password-title', icon: 'lock', show: !!security },
      { id: 'sessions', label: 'sessions-title', icon: 'globe', show: !!sessions },
      { id: 'devices', label: 'device-others', icon: 'globe', show: !!others && others.length > 0, count: others?.filter((d) => !d.removed).length },
    ] },
    { group: 'settings-group-machines', items: [
      { id: 'machines', label: 'settings-machines', icon: 'stack', show: true },
      { id: 'agents', label: 'settings-agents', icon: 'terminal', show: !!loadKinds },
      { id: 'helper', label: 'ready-settings-title', icon: 'plus', show: true },
      { id: 'shared', label: 'settings-shared', icon: 'puzzle', show: !!shared },
    ] },
  ];
  // A deep link (#/device/passkeys) brings its section to the top; the page's own links change the hash, which lands here.
  useEffect(() => { if (section && !only) document.getElementById(`settings-${section}`)?.scrollIntoView?.({ block: 'start' }); }, [section]);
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
      setPasskeyNotice(result.ok ? 'device-passkey-added' : 'device-passkey-failed');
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
  const online = machines?.filter((m) => m.online).length ?? 0;
  const remove = () => {
    const d = confirming;
    setConfirming(undefined);
    if (!d || !onRemove) return;
    const gen = removeGen.current;
    setRemovingIds((s) => { const n = new Set(s); n.add(d.id); return n; });
    setRemoveFailedIds((s) => { if (!s.has(d.id)) return s; const n = new Set(s); n.delete(d.id); return n; });
    void onRemove(d.id).then(
      (ok) => {
        if (removeGen.current !== gen) return;
        setRemovingIds((s) => { if (!s.has(d.id)) return s; const n = new Set(s); n.delete(d.id); return n; });
        if (!ok) setRemoveFailedIds((s) => { const n = new Set(s); n.add(d.id); return n; });
      },
      () => {
        if (removeGen.current !== gen) return;
        setRemovingIds((s) => { if (!s.has(d.id)) return s; const n = new Set(s); n.delete(d.id); return n; });
        setRemoveFailedIds((s) => { const n = new Set(s); n.add(d.id); return n; });
      },
    );
  };
  const frame = (children: ReactNode) => only
    ? <div className="set-only" data-settings="" data-settings-only={only}>{children}</div>
    : <PageFrame wide title={t('settings-title')} onBack={onBack} plainTitle>{children}</PageFrame>;
  return frame(
    <>
      <div className={only ? 'set-only__body' : 'set-page'} data-settings={only ? undefined : ''}>
        {!only && <nav aria-label={t('settings-sections')} className="set-nav">
          {sections.map((g) => (
            <div key={g.group} className="set-nav__group">
              <span className="set-nav__overline">{t(g.group)}</span>
              {g.items.filter((i) => i.show).map((i) => (
                <a key={i.id} href={`${base}/${i.id}`} aria-current={section === i.id ? 'true' : undefined} className="kit-row set-nav__row">
                  <Icon name={i.icon} className="set-nav__icon size-4" />
                  <span className="kit-row__label">{t(i.label)}</span>
                  {i.count ? <span className="set-nav__count">{i.count}</span> : null}
                </a>
              ))}
            </div>
          ))}
        </nav>}
        <div className="set-content">
          {!only && <div className="set-head">
            <h1 className="set-head__title">{t('settings-title')}</h1>
            <p className="set-head__line">{t('settings-subtitle')}</p>
          </div>}
          <div className="set-group">
            {!only && <h2 className="set-group__title">{t('settings-group-device')}</h2>}
            {device && on('devices') && (
              <SettingsCard id="device" icon="monitor" title={t('settings-device')} description={t('device-desc')} end={trustPill}>
                {/* t-5434: named as the machines' lists name it (the name it registers under and the end of its id), the whole id in the
                    tooltip, to compare with a machine that asks. */}
                <SettingRow label={t('device-name')}>{() => <span className="set-value" title={device.id} data-device-name="">{deviceLabel(browserName(), device.id)}</span>}</SettingRow>
                {fingerprint && <SettingRow label={t('device-fingerprint')} hint={t('device-fingerprint-hint')}>{() => <span className="set-print mono">{fingerprint}</span>}</SettingRow>}
                {removed && onStartAgain && (
                  <SettingRow label={t('device-removed-title')} hint={t('device-removed-hint')}>
                    {() => <Button variant="primary" disabled={again === 'busy'} onClick={() => {
                      if (again === 'busy') return;
                      setAgain('busy');
                      void onStartAgain().then((ok) => setAgain(ok ? undefined : 'failed'), () => setAgain('failed'));
                    }}>{t('device-start-again')}</Button>}
                  </SettingRow>
                )}
                {removed && onStartAgain && again === 'failed' && <SettingsBlock><p role="alert" className="m-0 text-danger">{t('device-start-again-failed')}</p></SettingsBlock>}
                {!removed && onAsk && missing.length > 0 && (
                  <SettingRow label={t('device-add-title')} hint={t('device-add-intro', { fingerprint: fingerprint ?? '' })}>
                    {() => <Button variant="primary" disabled={askBusy} onClick={() => {
                      if (askBusyRef.current) return;
                      askBusyRef.current = true;
                      const gen = ++askGen.current;
                      setAskBusy(true);
                      void onAsk().then(
                        (ok) => { if (askGen.current === gen) setAsk(ok ? 'asked' : 'failed'); },
                        () => { if (askGen.current === gen) setAsk('failed'); },
                      ).finally(() => {
                        if (askGen.current === gen) { askBusyRef.current = false; setAskBusy(false); }
                      });
                    }}>{t('device-ask')}</Button>}
                  </SettingRow>
                )}
                {!removed && onAsk && missing.length > 0 && (ask === 'asked' || (asked && ask === undefined)) && <SettingsBlock><p role="status" className="m-0">{t('device-asked', { fingerprint: fingerprint ?? '' })}</p></SettingsBlock>}
                {!removed && onAsk && missing.length > 0 && ask === 'failed' && <SettingsBlock><p role="alert" className="m-0 text-danger">{t('device-ask-failed')}</p></SettingsBlock>}
                {!removed && (missing.length > 0 || !machines?.length) && (
                  <SettingsBlock>
                    <p className="muted m-0">{t('device-command-intro')}</p>
                    <p className="mono codebox m-0">agora node trust {device.id} {device.publicKeyHex}</p>
                  </SettingsBlock>
                )}
              </SettingsCard>
            )}
            {on('appearance') && <SettingsCard id="appearance" icon="palette" title={t('device-appearance')} description={t('device-appearance-intro', { name: themeName(themeStore.active()) })}>
              <SettingRow label={t('theme-label')}>
                {(labelId) => <>
                  <SegmentedControl labelledBy={labelId} value={theme.mode} onChange={(m) => themeStore.setMode(m)}
                    items={THEME_MODES.map((c) => ({ value: c.id, label: t(c.label), title: t(c.title), icon: <Icon name={c.icon} className="size-3.5" /> }))} />
                  {onTheme && <Button variant="ghost" size="sm" onClick={onTheme}>{t('theme-edit')}</Button>}
                  {onTheme && <a className="kit-btn kit-btn--ghost kit-btn--sm" href="#/catalog" data-gallery-link="">{t('catalog-gallery-open')}</a>}
                </>}
              </SettingRow>
              <SettingRow label={t('language-label')}>{() => <LanguagePicker compact />}</SettingRow>
              <ThemeSyncSetting />
            </SettingsCard>}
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
                <ul className="set-list">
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
                            <Button variant="danger-ghost" size="sm" aria-label={t('device-remove-named', { name: label })} disabled={removingIds.has(d.id)} onClick={() => setConfirming(d)}>
                              <Icon name="trash" className="size-3.5" />{t('device-remove')}
                            </Button>
                          )}
                        </span>
                        {removeFailedIds.has(d.id) && <p role="alert" className="set-item__alert">{t('device-remove-failed')}</p>}
                      </li>
                    );
                  })}
                </ul>
              </SettingsCard>
            )}
          </div>
          <div className="set-group">
            {!only && <><div className="set-group__head">
              <h2 className="set-group__title">{t('settings-group-machines')}</h2>
              <a className="kit-btn kit-btn--ghost kit-btn--sm" href="#/machines">{t('settings-machines-manage')}<Icon name="move" className="size-3.5 rtl:-scale-x-100" /></a>
            </div>
            <SettingsCard id="machines" icon="stack" title={t('settings-machines')} description={t('settings-machines-desc')}
              end={machines?.length ? <Pill>{t('settings-machines-online', { online, total: machines.length })}</Pill> : undefined}>
              {machines && machines.length > 0 ? (
                <ul className="set-list">
                  {machines.map((m) => (
                    <li key={m.id}>
                      <a className="set-item set-item--link" href={`#/machines/${encodeURIComponent(m.id)}`}>
                        <SystemTile system={m.os} />
                        <span className="set-item__main">
                          <span className="set-item__name"><bdi>{visible(m.name)}</bdi></span>
                          <span className="set-item__meta">
                            {systemName(m.os) && <span>{peerText(systemName(m.os))}</span>}
                            <span>{m.online ? t('network-heard', { when: ago(m.lastSeenMs, now) }) : t('network-last-seen', { when: ago(m.lastSeenMs, now) })}</span>
                            {trustedOn && <span className={trustedOn.includes(m.id) ? undefined : 'set-item__flag'}>{t(trustedOn.includes(m.id) ? 'device-trusted-here' : 'device-not-trusted-here')}</span>}
                          </span>
                        </span>
                        <span className="set-item__end">
                          {m.build && <span title={t('network-build')}><Tag mono>{visible(m.build)}</Tag></span>}
                          <Pill tone={m.online ? 'finished' : 'idle'} icon={<span aria-hidden className="set-dot" />}>{t(m.online ? 'machine-online' : 'machine-offline')}</Pill>
                        </span>
                      </a>
                    </li>
                  ))}
                </ul>
              ) : <SettingsBlock><p className="muted m-0">{t('machines-empty')}</p></SettingsBlock>}
            </SettingsCard></>}
            {loadKinds && on('agents') && <div {...anchor('agents')}><AgentsSettings machines={machines ?? []} loadKinds={loadKinds} installs={installs} installsFinished={installsFinished} /></div>}
            {on('helpers') && <ReadyAgentSettings machines={machines ?? []} loadKinds={loadKinds} />}
            {shared && on('shared') && <SharedSettings source={shared.source} projects={shared.projects} canSign={shared.canSign} machineName={(id) => name(id)} />}
          </div>
        </div>
      </div>
      <ConfirmDialog open={!!confirming} title={t('device-remove-title', { name: isolated(confirming ? deviceLabel(confirming.name, confirming.id) : '') })} body={t('device-remove-body')}
        cancel={t('device-remove-keep')} confirm={t('device-remove-confirm')} onCancel={() => setConfirming(undefined)} onConfirm={remove} />
    </>,
  );
}

// The title bar's three scheme buttons, as a labelled choice in Settings (short words; the whole name is the tooltip).
const THEME_MODES: { id: Mode; icon: IconName; label: string; title: string }[] = [
  { id: 'system', icon: 'monitor', label: 'theme-system-short', title: 'theme-system' },
  { id: 'dark', icon: 'moon', label: 'theme-dark', title: 'theme-dark' },
  { id: 'light', icon: 'sun', label: 'theme-light', title: 'theme-light' },
];
