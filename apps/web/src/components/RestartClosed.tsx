import { useContext, useEffect, useRef, useState } from 'react';
import * as Dialog from '@radix-ui/react-dialog';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { PromptVersions } from './PromptInfo';
import type { ClosedPlan, PromptDetails } from '../net/directory';
import { visible } from '../net/hidden';
import { localAgentId } from '../net/restartAgent';
import { RestartAgentContext } from './CloseAgent';
import { Icon } from './Icon';

export function RestartClosed({ agent, compact }: {agent: AgentTileModel; compact?: boolean}) {
  const restart = useContext(RestartAgentContext);
  const closed = restart?.closed;
  const prompts = restart?.prompts;
  const [versions, setVersions] = useState<PromptDetails>();
  const [open, setOpen] = useState(false);
  const [plan, setPlan] = useState<ClosedPlan>();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<'restart-unavailable' | 'restart-record-unavailable'>();
  const inspectGen = useRef(0);
  const busyRef = useRef(false);
  const node = agent.machineId;
  const canRestart = !!(node && agent.closed && !agent.interrupted && closed?.available(node));
  useEffect(() => {
    inspectGen.current++;
    busyRef.current = false;
    setOpen(false);
    setPlan(undefined);
    setVersions(undefined);
    setBusy(false);
    setFailed(undefined);
    return () => { inspectGen.current++; busyRef.current = false; };
  }, [agent.id, canRestart]);
  useEffect(() => {
    if (!open || !plan?.promptRevision || !node || !prompts?.available(node)) return;
    let active = true;
    prompts.read(node, plan.agentId).then(value => {
      if (active && value.revision === plan.promptRevision) setVersions(value);
    }, () => { /* The original restart plan can still be used. */ });
    return () => { active = false; };
  }, [node, open, plan, prompts]);
  if (!node || !agent.closed || agent.interrupted || !closed?.available(node)) return null;
  const confirm = async (fresh: boolean, upgrade = false) => {
    if (!plan || busyRef.current) return;
    if (upgrade && (!prompts || !versions?.replacementRevision || versions.revision !== plan.promptRevision)) return;
    busyRef.current = true;
    const gen = inspectGen.current;
    setBusy(true);
    try {
      if (upgrade) await prompts!.upgrade(node, plan, versions!.replacementRevision!);
      else await closed.start(node, plan, fresh);
      if (inspectGen.current === gen) setOpen(false);
    }
    catch { if (inspectGen.current === gen) setFailed('restart-unavailable'); }
    finally {
      if (inspectGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  };
  return <Dialog.Root open={open} onOpenChange={value => {
    if (busy) return;
    setOpen(value);
    const mine = ++inspectGen.current;
    if (!value) return;
    setFailed(undefined);
    setPlan(undefined);
    setVersions(undefined);
    void closed.inspect(node, localAgentId(agent.id)).then(
      (p) => { if (inspectGen.current === mine) setPlan(p); },
      (error: unknown) => {
        if (inspectGen.current !== mine) return;
        // The same refusal covers a missing record and other cases the machine
        // cannot restart. It does not tell us which one happened.
        const refusal = error as { code?: string; params?: { field?: string } } | undefined;
        setFailed(refusal?.code === 'protocol.invalid_message' && refusal.params?.field === 'agent.restart'
          ? 'restart-record-unavailable' : 'restart-unavailable');
      },
    );
  }}>
    <Dialog.Trigger className={compact ? 'ide-iconbtn size-6' : 'button button--primary justify-self-start'} title={t('action-start-again')} aria-label={t('action-start-again')}>
      <Icon name="play" className="size-4" />{!compact && t('action-start-again')}
    </Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
      <Dialog.Content className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
        <Dialog.Title className="m-0 break-words text-title font-semibold">{t('restart-title', { name: visible(agent.name) })}</Dialog.Title>
        <Dialog.Description className="m-0 break-all text-muted">{visible(agent.machine)} · {visible(node)} · {visible(localAgentId(agent.id))}</Dialog.Description>
        {plan && <div className="grid gap-2 break-all">
          <strong>{visible(plan.kind)} · {plan.accountId === 'none' ? t('restart-ordinary') : visible(plan.accountId)}</strong>
          <code>{visible(plan.path)}</code>
          {plan.settings.map(s => <span key={s.id}>{visible(s.id)} · {visible(s.value)}</span>)}
          {!!plan.launchOptions.length && <span>{plan.launchOptions.map(visible).join(' · ')}</span>}
          {versions && <PromptVersions value={versions} />}
          {!versions && plan.promptRevision && <span>{t('shared-prompt')} · {visible(plan.promptRevision.slice(0,10))}</span>}
          {plan.skipsPermissions && <strong className="text-danger">{t('restart-skip')}</strong>}
        </div>}
        {failed ? <span role="alert" className="text-danger">{t(failed)}</span> : !plan && <span role="status">{t('loading-label')}</span>}
        <div className="flex flex-wrap justify-end gap-2">
          <Dialog.Close disabled={busy} className="button">{t('start-cancel')}</Dialog.Close>
          {plan && !failed && <>
            <button type="button" disabled={busy} className="button" onClick={() => void confirm(true)}>{t('start-session-new')}</button>
            {versions?.replacementRevision && <button type="button" disabled={busy} className="button" onClick={() => void confirm(true, true)}>{t('prompt-upgrade')}</button>}
            {plan.sessionId && <button type="button" disabled={busy} className="button button--primary" onClick={() => void confirm(false)}>{t('restart-last')}</button>}
          </>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
