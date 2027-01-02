import { SignInWaiting } from '../components/SignInWaiting';
import type { SignInApprovalModel } from '../components/pairChoice';
import { LanguagePicker } from '../components/LanguagePicker';
import { Icon } from '../components/Icon';
// The kit's parts by file, not through its index: the index's other parts (the agent icons among them) would come into the sign-in
// entry with it (t-6575).
import { Button } from '../components/kit/Button';
import { Callout } from '../components/kit/Callout';
import { CopyChip } from '../components/kit/CopyChip';
import { BrandMark } from '../components/kit/BrandMark';
import { useId, useState } from 'react';
import { t } from '../i18n';

// `passwordRequired`: the hub asks this browser for the screen password too (ADR-0067; never on the hub's own machine).
// `approval`: this browser asked the owner to approve it (ADR-0065 decision 6); the page shows the number to compare instead of the
// code form, which stays one click away.
// `locked`: this window was locked (Lock, or the idle lock): the page says so above the form, and that agents keep running (t-5395).
type SignInProps = { onSubmit: (code: string, password?: string) => void; onPasskey?: () => void; notice?: string; passwordRequired?: boolean; initialCode?: string; approval?: SignInApprovalModel; onAskAgain?: () => void; onAsk?: () => void; locked?: boolean };

export function SignInPage(props: SignInProps) {
  return <main className="signin"><SignInCard {...props} /></main>;
}

// The sign-in card (the gallery shows it in each state): the mark and the title, then the code form or the approval wait, an error as a
// danger callout, the passkey under a divider in every state, and the language in the footer (it works before signing in).
export function SignInCard({ onSubmit, onPasskey, notice, passwordRequired = false, initialCode = '', approval, onAskAgain, onAsk, locked = false }: SignInProps) {
  const [code, setCode] = useState(initialCode);
  const [password, setPassword] = useState('');
  const [byCode, setByCode] = useState(false);
  const id = useId();
  return (
    <section className="signin__card" aria-labelledby={`${id}-title`}>
      <header className="signin__head">
        <BrandMark size="xl" />
        <h1 id={`${id}-title`} className="signin__title">{t('signin-title')}</h1>
      </header>
      {locked && <Callout tone="info" icon="lock" title={t('signin-locked')} />}
      {approval && !byCode ? <SignInWaiting approval={approval} onAskAgain={() => onAskAgain?.()} onUseCode={() => setByCode(true)} /> : (
        <form className="signin__form" onSubmit={(e) => { e.preventDefault(); if (code.trim() && (!passwordRequired || password)) onSubmit(code, passwordRequired ? password : undefined); }}>
          <p className="signin__step">{t('signin-intro')}</p>
          <CopyChip text="agora hub login" />
          {/* t-19136 F5: the page cannot know who is there (it never says whether an account exists), so it tells an invited person too. */}
          <p className="signin__step">{t('signin-invited')}</p>
          <label className="signin__field">
            <span className="signin__label">{t('signin-code')}</span>
            <input className="signin__code" value={code} onChange={(e) => setCode(e.target.value)} autoComplete="off" autoCapitalize="characters" spellCheck={false} />
          </label>
          {passwordRequired && <>
            <label className="signin__field">
              <span className="signin__label">{t('signin-password')}</span>
              <input type="password" name="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" />
            </label>
            <p className="signin__hint">{t('signin-password-hint')}</p>
          </>}
          <Button type="submit" variant="primary" className="signin__wide">{t('signin-action')}</Button>
        </form>
      )}
      {notice && <Callout tone="danger" icon="warn" title={notice} alert />}
      {(onPasskey || (onAsk && !approval)) && <div className="signin__or" aria-hidden>{t('signin-or')}</div>}
      {onAsk && !approval && <Button className="signin__wide" onClick={onAsk}><Icon name="person" />{t('signin-ask')}</Button>}
      {onPasskey && <Button className="signin__wide" onClick={onPasskey}><Icon name="lock" />{t('signin-passkey')}</Button>}
      <footer className="signin__foot"><Icon name="globe" className="size-3.5 text-muted" /><LanguagePicker compact /></footer>
    </section>
  );
}
