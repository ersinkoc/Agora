// Settings › Notifications (t-3703, regroup §2): background notifications, sounds, and one "Tell me when" for both. It replaces three
// cards (Needs you, Sounds, App notifications) and reads and writes their stores, so the old cards and this section always agree.
// Card / Banner / Nothing extra is not drawn: under the shell the attention layer is quiet (no card, no banner), so the row would do
// nothing. Volume and "Also while this window is in front" keep what a person set before; their defaults serve nearly everyone.
// Notification permission is asked only here, when the person picks a choice that needs it, never when the window loads. Inside the
// desktop app the app's own notifications are the way (net/desktopNotify.ts): the browser's give the page no permission there.
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../../../i18n';
import { attentionPrefs, REMIND_CHOICES, type NotifyMode, type RemindEvery } from '../../../net/attention';
import { DESKTOP_NOTIFY_DEFAULTS, desktopNotifyPrefs, type DesktopNotifyPrefs } from '../../../net/desktopNotify';
import { soundPrefs, type SoundKind } from '../../../net/sounds';
import { SAFE } from '../../../plugins/safe';
import { canPlaySounds, playSound, unlockSounds } from '../../../components/chime';
import { Icon } from '../../../components/Icon';
import { Button, SegmentedControl, Toggle } from '../../../components/kit';
import { SettingsCard } from '../../../components/SettingsCard';
import { useSoundPrefs } from '../../../components/SoundSettings';
import { useAppNotify } from '../../../components/useAppNotify';
import { PreferenceRow, ResetSection } from '../../../settings/PreferenceRow';
import { bindSetting, SETTINGS } from '../../../settings/register';

type Perm = NotificationPermission | 'unsupported';
const NOTIFY_CHOICES: readonly NotifyMode[] = ['off', 'generic', 'named'];
const readPerm = (): Perm => (typeof Notification === 'undefined' ? 'unsupported' : Notification.permission);
const useAppPrefs = (): DesktopNotifyPrefs => useSyncExternalStore(desktopNotifyPrefs.subscribe, () => desktopNotifyPrefs.get(), () => DESKTOP_NOTIFY_DEFAULTS);

/** The hint under the browser's choice: why it cannot, what the chosen one shows, or what turning it on does. */
export function browserNotifyHint(perm: Perm, shown: NotifyMode): string {
  if (perm === 'unsupported') return 'attention-notify-unsupported';
  if (perm === 'denied') return 'attention-notify-blocked';
  return shown === 'named' ? 'attention-notify-names-warn' : shown === 'generic' ? 'attention-notify-on' : 'attention-notify-hint';
}

/** One "Tell me when" for sounds and the app's notifications alike: in the app on when either tells, in a browser the sounds' alone (the
 *  browser's notifications are for an agent that needs you only); a change writes both stores. */
export const tellsWhen = (sound: { finished: boolean; needsYou: boolean }, app: DesktopNotifyPrefs | undefined, key: 'finished' | 'needsYou'): boolean =>
  sound[key] || (app?.[key] ?? false);
export const setTellsWhen = (key: 'finished' | 'needsYou', on: boolean): void => { soundPrefs.set({ [key]: on }); desktopNotifyPrefs.set({ [key]: on }); };

function useBrowserNotify() {
  const notify = useSyncExternalStore(attentionPrefs.subscribe, () => attentionPrefs.notify(), () => 'off' as NotifyMode);
  const [perm, setPerm] = useState<Perm>(readPerm);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const shown: NotifyMode = perm === 'granted' ? notify : 'off';
  const choose = (want: NotifyMode) => {
    if (want === 'off' || perm === 'granted') { attentionPrefs.setNotify(want); return; }
    try {
      void Notification.requestPermission()
        .then((p) => { if (!mounted.current) return; setPerm(p); attentionPrefs.setNotify(p === 'granted' ? want : 'off'); })
        .catch(() => { if (mounted.current) setPerm('denied'); });
    } catch { setPerm('unsupported'); }
  };
  const cannot = perm === 'unsupported' || perm === 'denied';
  return {
    disabled: cannot,
    hint: browserNotifyHint(perm, shown),
    setting: bindSetting(SETTINGS.backgroundNotifications, {
      value: shown,
      write: (want) => { if (want !== 'on') choose(want); },
    }, !cannot),
  };
}

export function NotificationsSection({ inApp, safe = SAFE, selectedRow }: { inApp?: boolean; safe?: boolean; selectedRow?: string }) {
  const hasApp = useAppNotify();
  const app = inApp ?? hasApp;
  const sound = useSoundPrefs();
  const appPrefs = useAppPrefs();
  const can = !safe && canPlaySounds();
  const browser = useBrowserNotify();
  const soundsOn = sound.on && can;
  const appOn = app && appPrefs.on && !safe;
  const appSetting = bindSetting(SETTINGS.backgroundNotifications, {
    value: appPrefs.on ? 'on' : 'off',
    write: (value) => desktopNotifyPrefs.set({ on: value === 'on' }),
  }, !safe);
  const background = app ? appSetting : browser.setting;
  const showTriggers = soundsOn || appOn || (selectedRow === SETTINGS.tellWhen.id && (can || (app && !safe)));
  const sounds = bindSetting(SETTINGS.sounds, {
    value: sound.on,
    write: (next) => { if (next) unlockSounds(); soundPrefs.set({ on: next }); },
  }, can);
  const triggers = bindSetting(SETTINGS.tellWhen, {
    value: {
      needsYou: tellsWhen(sound, app ? appPrefs : undefined, 'needsYou'),
      finished: tellsWhen(sound, app ? appPrefs : undefined, 'finished'),
    },
    write: (value) => { soundPrefs.set(value); desktopNotifyPrefs.set(value); },
  });
  const remindEvery = useSyncExternalStore(attentionPrefs.subscribe, () => attentionPrefs.remind(), () => attentionPrefs.remind());
  const remind = bindSetting(SETTINGS.remindWaiting, { value: remindEvery, write: (m) => attentionPrefs.setRemind(m) });
  const tryIt = (kind: SoundKind) => { unlockSounds(); playSound(kind, sound.volume); };
  const item = (kind: SoundKind, key: 'finished' | 'needsYou') => {
    const label = t(`shell-settings-tell-${kind}`);
    return (
      <span className="shell-settings__check" key={key}>
        <label><input type="checkbox" checked={triggers.value[key]} onChange={(e) => setTellsWhen(key, e.target.checked)} />{label}</label>
        {soundsOn && <Button variant="ghost" size="sm" aria-label={t('sounds-try-named', { name: label })} onClick={() => tryIt(kind)}><Icon name="play" className="size-3.5" />{t('sounds-try')}</Button>}
      </span>
    );
  };
  return (
    <SettingsCard id="notifications" icon="bell" title={t('shell-settings-notifications')} description={t(app ? 'shell-settings-notifications-line-app' : 'shell-settings-notifications-line')}
      end={<ResetSection settings={showTriggers ? [background, sounds, triggers, remind] : [background, sounds, remind]} />}>
      {app
        ? <PreferenceRow setting={background} hint={t(safe ? 'app-notify-safe-mode' : appOn ? 'app-notify-on-hint' : 'app-notify-hint')}>
            {(labelId, hintId) => <Toggle checked={appOn} disabled={safe} labelledBy={labelId}
              describedBy={hintId} onChange={(next) => background.write(next ? 'on' : 'off')} />}
          </PreferenceRow>
        : <PreferenceRow setting={background} hint={t(browser.hint)}>
            {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={background.value}
              disabled={browser.disabled} onChange={background.write}
              items={NOTIFY_CHOICES.map((m) => ({ value: m, label: t(`shell-settings-notify-${m}`) }))} />}
          </PreferenceRow>}
      <PreferenceRow setting={sounds} hint={t(safe ? 'sounds-safe-mode' : !can ? 'sounds-unsupported' : soundsOn ? 'sounds-on-hint' : 'sounds-hint')}>
        {(labelId, hintId) => <Toggle checked={soundsOn} disabled={!can} labelledBy={labelId} describedBy={hintId} onChange={sounds.write} />}
      </PreferenceRow>
      {showTriggers && (
        <PreferenceRow setting={triggers} hint={t(app ? 'shell-settings-tell-when-hint' : 'shell-settings-tell-when-hint-browser')}>
          {() => <span className="shell-settings__checks">{item('needs-you', 'needsYou')}{item('finished', 'finished')}</span>}
        </PreferenceRow>
      )}
      {/* t-5810: a request that stays unanswered is told about again: the sound, a notification in the background, the card. */}
      <PreferenceRow setting={remind}>
        {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={String(remind.value)}
          onChange={(v) => remind.write(Number(v) as RemindEvery)}
          items={REMIND_CHOICES.map((m) => ({ value: String(m), label: m === 0 ? t('attention-remind-off') : t('attention-remind-minutes', { minutes: m }) }))} />}
      </PreferenceRow>
    </SettingsCard>
  );
}
