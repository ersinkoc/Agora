import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { copyOrSay } from '../net/copyRefused';
import { Icon } from './Icon';
import { Button } from './kit';
import { isBareName, shortBinary, trustCommand } from './startChoice';

export interface TrustHintProps {
  machine: string;
  os?: string;
  binary?: string;
  fingerprint?: string;
  askApproval?: () => Promise<boolean>;
  variant?: 'start' | 'approval';
}

/** A member's start window needs to send their browser fingerprint to the machine owner. */
export const MemberStartTrust = createContext(false);

// The command a machine's owner runs once so the machine trusts this device (ADR-0020), with a Copy button: no hunting for it on another page.
export function TrustCommand({ command }: { command: string }) {
  const [copied, setCopied] = useState(false);
  const cmdGen = useRef(0);
  useEffect(() => { cmdGen.current++; setCopied(false); }, [command]);
  useEffect(() => () => { cmdGen.current++; }, []);
  return <div className="flex items-center gap-2 rounded-s border border-edge bg-surface-0 px-3 py-2">
    <code className="min-w-0 flex-1 break-all font-mono text-caption">{command}</code>
    <Button size="sm" onClick={() => { const gen = cmdGen.current; void copyOrSay(command).then((ok) => { if (ok && cmdGen.current === gen) setCopied(true); }); }}><Icon name="copy" className="size-3.5" />{copied ? t('trust-copied') : t('trust-copy')}</Button>
  </div>;
}

// ADR-0061: another device of this person that the machine trusts can approve this one; asking puts a card on that device.
export function AskApproval({ ask }: { ask: () => Promise<boolean> }) {
  const [state, setState] = useState<'idle' | 'busy' | 'asked' | 'failed' | 'uncertain'>('idle');
  const askGen = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => { askGen.current++; busyRef.current = false; setState('idle'); }, [ask]);
  useEffect(() => () => { askGen.current++; busyRef.current = false; }, []);
  return <div className="flex flex-wrap items-center gap-2">
    <Button variant="primary" disabled={state === 'busy' || state === 'asked'}
      onClick={() => {
        if (busyRef.current) return;
        busyRef.current = true;
        const gen = askGen.current;
        setState('busy');
        void ask().then(
          (ok) => { if (askGen.current === gen) setState(ok ? 'asked' : 'failed'); },
          () => { if (askGen.current === gen) setState('uncertain'); },
        ).finally(() => { if (askGen.current === gen) busyRef.current = false; });
      }}>{t('trust-ask')}</Button>
    {state === 'asked' && <span role="status" className="text-body text-muted">{t('trust-asked')}</span>}
    {(state === 'failed' || state === 'uncertain') && <span role="alert" className="text-body text-danger">{t(state === 'failed' ? 'device-ask-failed' : 'device-ask-uncertain')}</span>}
  </div>;
}

/** Untrusted-device guidance shared by StartAgent and approval cards (t-6194). */
export function TrustHint({ machine, os, binary, fingerprint, askApproval, variant = 'start' }: TrustHintProps) {
  const member = useContext(MemberStartTrust);
  const [wholePath, setWholePath] = useState(false);
  useEffect(() => { setWholePath(false); }, [binary]);
  if (member && variant === 'start') {
    return <>
      <p role="alert" className="m-0 text-danger">{t('trust-hint-member', { machine })}</p>
      {askApproval && <AskApproval ask={askApproval} />}
    </>;
  }
  const prefix = variant === 'approval' ? 'approval-trust-hint' : 'trust-hint';
  const detailHint = binary
    ? isBareName(binary)
      ? t(`${prefix}-file`, { machine, file: binary })
      : t(`${prefix}-binary`, { machine, where: shortBinary(binary, os) })
    : t(prefix, { machine });
  const wholePathToggle = binary && shortBinary(binary, os) !== binary && (wholePath
    ? <code className="break-all font-mono text-caption text-muted">{binary}</code>
    : <button type="button" className="self-start text-caption text-muted underline" onClick={() => setWholePath(true)}>{t('trust-show-path')}</button>);
  if (variant === 'approval') {
    return <>
      <p role="alert" className="m-0 text-needs-you">{t('approval-trust-short', { machine })}</p>
      <TrustCommand command={trustCommand(binary, os)} />
      {fingerprint && <p className="m-0 text-caption text-muted">{t('device-fingerprint')}: <code className="font-mono text-ink" data-trust-fingerprint="">{fingerprint}</code></p>}
      {askApproval && <AskApproval ask={askApproval} />}
      <details className="text-caption text-muted">
        <summary className="cursor-pointer">{t('trust-how')}</summary>
        <div className="mt-1 grid gap-1.5">
          <p className="m-0">{detailHint}</p>
          {wholePathToggle}
        </div>
      </details>
    </>;
  }
  return <>
    <p role="alert" className="m-0 text-danger">{detailHint}</p>
    {wholePathToggle}
    {askApproval && <AskApproval ask={askApproval} />}
    <TrustCommand command={trustCommand(binary, os)} />
  </>;
}

const ApprovalTrustContext = createContext<ReadonlyMap<string, TrustHintProps> | undefined>(undefined);
export const ApprovalTrustProvider = ApprovalTrustContext.Provider;

/** Shows the untrusted-device trust prompt directly on an approval card when Allow/Deny was refused with `approval.signature_invalid`. */
export function ApprovalTrustNotice({ approvalId }: { approvalId: string }) {
  const map = useContext(ApprovalTrustContext);
  const props = map?.get(approvalId);
  if (!props) return null;
  return <div className="mt-2 grid gap-2 text-xs" data-approval-trust={approvalId}><TrustHint {...props} variant="approval" /></div>;
}
