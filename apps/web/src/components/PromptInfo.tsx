import { useContext, useEffect, useState } from 'react';
import * as Dialog from './kit/Dialog';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { PromptDetails } from '../net/directory';
import { visible } from '../net/hidden';
import { localAgentId } from '../net/restartAgent';
import { RestartAgentContext } from './CloseAgent';

export function PromptVersions({ value, running }: { value: PromptDetails; running?: boolean }) {
  if (!value.revision) return <p>{t('prompt-none')}</p>;
  return <div className="grid min-w-0 gap-2 break-normal wrap-anywhere text-sm">
    <strong className="break-all">{visible(value.name)} · <bdi>{visible(value.revision.slice(0, 10))}</bdi></strong>
    <pre className="max-h-44 overflow-auto whitespace-pre-wrap break-words">{visible(value.text)}</pre>
    {value.replacementRevision && <>
      <strong>{t('prompt-new-revision')} · <bdi>{visible(value.replacementRevision.slice(0, 10))}</bdi></strong>
      <pre className="max-h-44 overflow-auto whitespace-pre-wrap break-words">{visible(value.replacementText)}</pre>
      <p className="text-muted">{t(running ? 'prompt-update-after-close' : 'prompt-update-fresh')}</p>
    </>}
  </div>;
}

export function PromptInfo({ agent, requested, onDismiss }: { agent: AgentTileModel; requested?: boolean; onDismiss?: () => void }) {
  const prompts = useContext(RestartAgentContext)?.prompts;
  const node = agent.machineId;
  const [local, setOpen] = useState(false);
  const open = requested ?? local;
  const [result, setResult] = useState<PromptDetails | null>();
  const id = localAgentId(agent.id);
  const available = !!node && !!prompts?.available(node);
  useEffect(() => {
    if (!node || !open || !available || !prompts) return;
    let active = true;
    setResult(undefined);
    prompts.read(node, id).then(value => { if (active) setResult(value); }, () => { if (active) setResult(null); });
    return () => { active = false; };
  }, [node, id, open, available, prompts]);
  if (!available || agent.terminal === false) return null;
  return <Dialog.Root open={open} onOpenChange={show => { setOpen(show); if (!show) onDismiss?.(); setResult(undefined); }}>
    {requested === undefined && <Dialog.Trigger className="tap-target text-xs underline">{t('shared-prompt')}</Dialog.Trigger>}
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70" />
      <Dialog.Content className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-auto rounded-l border border-line bg-surface-raised p-5 text-ink shadow-pop">
        <Dialog.Title className="text-title font-semibold">{t('shared-prompt')}</Dialog.Title>
        <Dialog.Description className="break-all text-muted">{visible(agent.name)} · {visible(agent.machine)}</Dialog.Description>
        {result ? <PromptVersions value={result} running /> : <p role="status">{t(result === null ? 'prompt-read-failed' : 'loading-label')}</p>}
        <Dialog.Close className="button justify-self-end">{t('prompt-dismiss')}</Dialog.Close>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
