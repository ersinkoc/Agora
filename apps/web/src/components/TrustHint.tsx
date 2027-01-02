import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { copyOrSay } from '../net/copyRefused';
import { Icon } from './Icon';
import { Button, Callout } from './kit';
import { isBareName, shortBinary, trustCommand } from './startChoice';

export interface TrustHintProps {
  machine: string;
  os?: string;
  binary?: string;
  fingerprint?: string;
  askApproval?: () => Promise<boolean>;
  // `first`: before any answer was tried, where the answers would stand (the phone).
  variant?: 'start' | 'approval' | 'first';
  /** The window hears when the machine trusts this browser, and goes on then. */
  goesOn?: boolean;
}

/** A member's start window needs to send their browser fingerprint to the machine owner. */
export const MemberStartTrust = createContext(false);

// The command a machine's owner runs once so the machine trusts this device (ADR-0020), with a Copy button: no hunting for it on another page.
export function TrustCommand({ command }: { command: string }) {
  const [copied, setCopied] = useState(false);
  const cmdGen = useRef(0);
  useEffect(() => { cmdGen.current++; setCopied(false); }, [command]);
  useEffect(() => () => { cmdGen.current++; }, []);
  return <div className="flex flex-wrap items-center gap-2 rounded-s border border-edge bg-surface-0 px-3 py-2">
    <code className="min-w-0 flex-[1_1_12rem] wrap-anywhere font-mono text-caption">{command}</code>
    <Button size="sm" onClick={() => { const gen = cmdGen.current; void copyOrSay(command).then((ok) => { if (ok && cmdGen.current === gen) setCopied(true); }); }}><Icon name="copy" className="size-3.5" />{copied ? t('trust-copied') : t('trust-copy')}</Button>
  </div>;
}

// ADR-0061: another device of this person that the machine trusts can approve this one; asking puts a card on that device.
// `answers`: asked where a request waits. What comes back is Allow and Deny, never the answer itself, and the words say so.
export function AskApproval({ ask, goesOn, answers }: { ask: () => Promise<boolean>; goesOn?: boolean; answers?: boolean }) {
  const [state, setState] = useState<'idle' | 'busy' | 'asked' | 'failed' | 'uncertain'>('idle');
  const askGen = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => { askGen.current++; busyRef.current = false; setState('idle'); }, [ask]);
  useEffect(() => () => { askGen.current++; busyRef.current = false; }, []);
  return <div className="flex flex-wrap items-center gap-2">
    <Button variant="primary" className="h-auto min-h-8 max-w-full py-1 whitespace-normal wrap-anywhere" disabled={state === 'busy' || state === 'asked'}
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
    {state === 'asked' && <span role="status" className="text-body text-muted">{t(answers ? 'trust-asked-answers' : goesOn ? 'trust-asked-goes-on' : 'trust-asked')}</span>}
    {(state === 'failed' || state === 'uncertain') && <span role="alert" className="text-body text-danger">{t(state === 'failed' ? 'device-ask-failed' : 'device-ask-uncertain')}</span>}
  </div>;
}

function BinaryPath({ binary }: { binary: string }) {
  return <details key={binary} className="min-w-0 text-caption text-muted">
    <summary className="cursor-pointer">{t('trust-show-path')}</summary>
    <code className="break-all font-mono">{binary}</code>
  </details>;
}

export function TrustTerminal({ machine, binary, os }: Pick<TrustHintProps, 'machine' | 'binary' | 'os'>) {
  return <div className="grid w-full min-w-0 grid-cols-1 gap-1.5" data-trust-terminal="">
    <p className="m-0">{binary
      ? isBareName(binary)
        ? t('trust-way-command-line-file', { machine, file: binary })
        : t('trust-way-command-line-binary', { machine, where: shortBinary(binary, os) })
      : t('trust-way-command-line', { machine })}</p>
    {binary && !isBareName(binary) && <BinaryPath binary={binary} />}
    <TrustCommand command={trustCommand(binary, os)} />
  </div>;
}

/** Untrusted-device guidance shared by StartAgent and approval cards (t-6194). */
export function TrustHint({ machine, os, binary, fingerprint, askApproval, variant = 'start', goesOn }: TrustHintProps) {
  const member = useContext(MemberStartTrust);
  // t-19122: the first start in a new browser meets this once for each machine: a step to take, not an error. Only its title interrupts.
  const print = <p className="m-0 text-caption text-muted">{t('trust-print')} {fingerprint
    ? <code className="font-mono text-ink" data-trust-fingerprint="">{fingerprint}</code> : t('trust-print-settings')}</p>;
  const after = t(goesOn ? 'trust-goes-on' : 'trust-choose-again', { machine });
  const way = 'grid min-w-0 grid-cols-1 justify-items-start gap-1.5 border-t border-edge pt-2.5';
  const device = askApproval && <div className={way} data-trust-way="device">
    <strong className="text-ink">{t('trust-way-device')}</strong>
    <p className="m-0">{t('trust-way-device-line', { machine })}</p>
    <AskApproval ask={askApproval} goesOn={goesOn} />
  </div>;
  if (member && variant === 'start') {
    return <Callout icon="lock" title={<span role="alert">{t('trust-member-title', { machine })}</span>}>
      <div className="grid grid-cols-1 gap-2.5" data-trust-step="member">
        <p className="m-0">{t('trust-member-line', { machine })} {after}</p>
        {print}
        {device}
      </div>
    </Callout>;
  }
  const prefix = variant !== 'start' ? 'approval-trust-hint' : 'trust-way-command-line';
  const detailHint = binary
    ? isBareName(binary)
      ? t(`${prefix}-file`, { machine, file: binary })
      : t(`${prefix}-binary`, { machine, where: shortBinary(binary, os) })
    : t(prefix, { machine });
  const wholePathToggle = binary && shortBinary(binary, os) !== binary && <BinaryPath binary={binary} />;
  if (variant === 'first') {
    const command = <TrustCommand command={trustCommand(binary, os)} />;
    return <>
      {askApproval ? <AskApproval ask={askApproval} answers /> : command}
      {/* In sight both ways: the other device and the command each show one to compare with it. */}
      {fingerprint && <p className="m-0 text-caption text-muted">{t('device-fingerprint')}: <code className="font-mono text-ink wrap-anywhere" data-trust-fingerprint="">{fingerprint}</code></p>}
      <details className="text-caption text-muted">
        <summary className="min-h-6 cursor-pointer">{t('trust-how')}</summary>
        <div className="mt-1 grid gap-1.5">
          <p className="m-0">{detailHint}</p>
          {askApproval && command}
          {wholePathToggle}
        </div>
      </details>
    </>;
  }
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
  return <Callout icon="lock" title={<span role="alert">{t('trust-title', { machine })}</span>}>
    <div className="grid grid-cols-1 gap-2.5" data-trust-step="start">
      <p className="m-0">{t('trust-why')} {after}</p>
      {print}
      <div className={way} data-trust-way="command">
        {askApproval && <strong className="text-ink">{t('trust-way-command', { machine })}</strong>}
        <TrustTerminal machine={machine} binary={binary} os={os} />
      </div>
      {device}
    </div>
  </Callout>;
}

/** What a machine that is known not to trust this device needs, by its id; `undefined` for any other (trusted, or not known). */
export const MachineTrust = createContext<((node: string) => TrustHintProps | undefined) | undefined>(undefined);

const ApprovalTrustContext = createContext<ReadonlyMap<string, TrustHintProps> | undefined>(undefined);
export const ApprovalTrustProvider = ApprovalTrustContext.Provider;

/** Shows the untrusted-device trust prompt directly on an approval card when Allow/Deny was refused with `approval.signature_invalid`. */
export function ApprovalTrustNotice({ approvalId }: { approvalId: string }) {
  const map = useContext(ApprovalTrustContext);
  const props = map?.get(approvalId);
  if (!props) return null;
  return <div className="mt-2 grid gap-2 text-xs" data-approval-trust={approvalId}><TrustHint {...props} variant="approval" /></div>;
}
