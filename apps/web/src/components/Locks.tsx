// The screen password in the window (ADR-0067): the This device section that sets the password and the idle lock. Locking (Lock, or
// the idle lock) ends the window's session at the hub; agents keep running on their machines.
import { useEffect, useId, useRef, useState } from 'react';
import { t } from '../i18n';
import { IDLE_CHOICES, type IdleMinutes } from '../net/idle';
import { MIN_PASSWORD, type PasswordResult } from '../net/session';
import { Icon } from './Icon';
import { Button, Pill } from './kit';
import { PreferenceRow, ResetSection } from '../settings/PreferenceRow';
import { bindSetting, SETTINGS } from '../settings/register';
import { SettingsBlock, SettingsCard } from './SettingsCard';

const notice = (r: PasswordResult) => (r.ok ? undefined : `password-${r.reason}`);

// Set or change the screen password, and choose the idle lock. `passwordSet`: one is set (changing it needs it).
export function ScreenPasswordSettings({ passwordSet, onSet, idle, onIdle }: {
  passwordSet: boolean;
  onSet: (password: string, current?: string) => Promise<PasswordResult>;
  idle: IdleMinutes;
  onIdle: (minutes: IdleMinutes) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [again, setAgain] = useState('');
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<string | undefined>();
  // An answer after the form is gone, or for an earlier submit, changes nothing. Not reset when `passwordSet` turns true: that is
  // this form's own save arriving (a reset there dropped "Password saved", CI run on 0352b115).
  const setGen = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => () => { setGen.current++; busyRef.current = false; }, []);
  const id = useId();
  const opener = useRef<HTMLButtonElement>(null);
  const started = useRef(false);
  useEffect(() => {
    if (!editing && started.current) opener.current?.focus();
    started.current = editing;
  }, [editing]);
  const clearFields = () => { setCurrent(''); setNext(''); setAgain(''); };
  const submit = () => {
    if (busyRef.current) return;
    if (next.length < MIN_PASSWORD) { setResult('password-too-short'); return; }
    if (next !== again) { setResult('password-mismatch'); return; }
    busyRef.current = true;
    const gen = ++setGen.current;
    setBusy(true);
    void onSet(next, passwordSet ? current : undefined).then(
      (r) => {
        if (setGen.current !== gen) return;
        busyRef.current = false;
        setBusy(false);
        setResult(r.ok ? 'password-saved' : notice(r));
        if (r.ok) { clearFields(); setEditing(false); }
      },
      () => { if (setGen.current === gen) { busyRef.current = false; setBusy(false); setResult('password-failed'); } },
    );
  };
  const field = (name: 'current' | 'new' | 'again', label: string, value: string, set: (v: string) => void, auto: string) => (
    <div className="set-form__row">
      <label htmlFor={`${id}-${name}`} className="set-form__label">{label}</label>
      <input id={`${id}-${name}`} type="password" name={name} value={value} onChange={(e) => set(e.target.value)} autoComplete={auto}
        autoFocus={name === (passwordSet ? 'current' : 'new')} minLength={name === 'new' ? MIN_PASSWORD : undefined} />
    </div>
  );
  const idleLock = bindSetting(SETTINGS.idleLock, { value: idle, write: onIdle });
  return (
    <SettingsCard icon="lock" title={t('password-title')} description={t(passwordSet ? 'password-desc-set' : 'password-desc')}
      end={<>
        <Pill tone={passwordSet ? 'finished' : 'plain'} icon={passwordSet ? <Icon name="check" className="size-3" /> : undefined}>{t(passwordSet ? 'password-state-set' : 'password-state-unset')}</Pill>
        <ResetSection settings={[idleLock]} />
      </>}>
      {!editing && <SettingsBlock>
        <div className="flex flex-wrap items-center gap-2">
          <button type="button" className="kit-btn" data-variant="secondary" ref={opener} onClick={() => { setResult(undefined); setEditing(true); }}>
            {t(passwordSet ? 'password-open-change' : 'password-open-set')}
          </button>
          {result === 'password-saved' && <p role="status" className="m-0 text-finished">{t(result)}</p>}
        </div>
      </SettingsBlock>}
      {editing && <form className="set-form" onSubmit={(e) => { e.preventDefault(); if (!busy) submit(); }}>
        {passwordSet && field('current', t('password-current'), current, setCurrent, 'current-password')}
        {field('new', t('password-new'), next, setNext, 'new-password')}
        {field('again', t('password-again'), again, setAgain, 'new-password')}
        <div className="set-form__row">
          <span aria-hidden className="set-form__label" />
          <div className="set-form__actions">
            <Button type="submit" variant="primary" disabled={busy}>{t(passwordSet ? 'password-change' : 'password-set')}</Button>
            <Button disabled={busy} onClick={() => { clearFields(); setResult(undefined); setEditing(false); }}>{t('password-cancel')}</Button>
            {result && <p role="alert" className="m-0 text-danger">{t(result, { min: MIN_PASSWORD })}</p>}
          </div>
        </div>
      </form>}
      <PreferenceRow setting={idleLock} hint={t(passwordSet ? 'idle-lock-hint' : 'idle-lock-hint-no-password')}>
        {(labelId, hintId) => (
          <select aria-labelledby={labelId} aria-describedby={hintId} value={idleLock.value} onChange={(e) => idleLock.write(Number(e.target.value) as IdleMinutes)}>
            {IDLE_CHOICES.map((m) => <option key={m} value={m}>{m === 0 ? t('idle-lock-off') : t('idle-lock-minutes', { minutes: m })}</option>)}
          </select>
        )}
      </PreferenceRow>
    </SettingsCard>
  );
}
