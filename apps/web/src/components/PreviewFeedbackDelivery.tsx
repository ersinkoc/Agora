import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { localAgentId } from '../net/always';
import { toHex } from '../net/approval';
import { visible } from '../net/hidden';
import { acceptsFeedbackText, BOUND_PREVIEW_FEEDBACK, type FeedbackDestination, type FeedbackInput,
  type FeedbackOutcome, type FeedbackSource, type PreviewFeedback } from '../net/previewFeedback';
import type { MachineModel } from '../net/view';
import { Button } from './kit';

interface Choice extends FeedbackDestination {
  key: string;
  label: string;
}

interface Delivery {
  draft: symbol;
  input: FeedbackInput;
  label: string;
  outcome: FeedbackOutcome;
}

const failureKey = (code: string | undefined) => {
  switch (code) {
    case 'agent.run_changed': return 'preview-send-run-changed';
    case 'agent.prompt_unsupported':
    case 'protocol.capability_missing': return 'preview-send-unsupported';
    case 'approval.grant_required': return 'preview-send-grant';
    case 'agent.input_conflict': return 'preview-send-conflict';
    case 'agent.input_unknown': return 'preview-send-unconfirmed';
    default: return 'preview-send-refused';
  }
};

export function PreviewFeedbackDelivery({ agents, machines, feedback, source, text, instruction, stillReviewed, onActivity }: {
  agents: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  feedback?: PreviewFeedback;
  source?: FeedbackSource;
  text?: string;
  instruction: string;
  stillReviewed: () => boolean;
  onActivity?: (active: boolean) => void;
}) {
  const id = useId();
  const draft = useMemo(() => Symbol(), [source, text]);
  const [picked, setPicked] = useState<Choice>();
  const [delivery, setDelivery] = useState<Delivery>();
  const [statusError, setStatusError] = useState(false);
  const [busy, setBusy] = useState<'send' | 'status'>();
  const inFlight = useRef(false);
  useEffect(() => { setPicked(undefined); }, [source]);
  useEffect(() => { onActivity?.(!!busy || !!delivery); }, [busy, delivery, onActivity]);
  const choices: Choice[] = [];
  if (feedback && source) {
    const nodes = new Set(machines.filter((node) => node.online && node.capabilities?.includes(BOUND_PREVIEW_FEEDBACK)).map((node) => node.id));
    for (const agent of agents) {
      const node = agent.machineId;
      if (!node || !nodes.has(node) || agent.closed || !agent.kind || agent.hostKind === 'shell' || agent.kind === 'shell' || agent.runId?.length !== 16) continue;
      const agentId = localAgentId({ node, agentId: agent.id });
      if (!agentId) continue;
      choices.push({ node, agentId, runId: agent.runId, key: `${agent.id}:${toHex(agent.runId)}`, label: `${visible(agent.name)} · ${visible(agent.machine)}` });
    }
  }
  const pickedCurrent = !!picked && choices.some((choice) => choice.key === picked.key);
  const validText = !!text && acceptsFeedbackText(text);
  const send = async () => {
    if (inFlight.current || !feedback || !source || !text || !validText || !picked || !pickedCurrent || !instruction.trim() || delivery
      || !stillReviewed()) return;
    inFlight.current = true;
    setBusy('send');
    const input = {
      node: picked.node, agentId: picked.agentId, runId: picked.runId,
      inputId: crypto.getRandomValues(new Uint8Array(16)),
    };
    try {
      const outcome = await feedback.send(input, source, text, stillReviewed);
      setDelivery({ draft, input, outcome, label: picked.label });
    } catch {
      setDelivery({ draft, input, outcome: { state: 'unconfirmed' }, label: picked.label });
    } finally {
      inFlight.current = false;
      setBusy(undefined);
    }
  };
  const status = async () => {
    if (inFlight.current || !feedback || !delivery) return;
    inFlight.current = true;
    setBusy('status');
    setStatusError(false);
    try {
      const outcome = await feedback.status(delivery.input);
      if (outcome.state === 'refused') setStatusError(true);
      else setDelivery({ ...delivery, outcome });
    } catch {
      setStatusError(true);
    } finally {
      inFlight.current = false;
      setBusy(undefined);
    }
  };

  if (delivery) {
    const outcome = delivery.outcome;
    return <div className="preview-delivery">
      <p className="muted">{delivery.label}</p>
      {delivery.draft !== draft && <p className="muted">{t('preview-send-earlier-note')}</p>}
      <p role="status">{t(outcome.state === 'refused' ? failureKey(outcome.code) : `preview-send-${outcome.state}`)}</p>
      {statusError && <p role="status">{t('preview-send-status-unavailable')}</p>}
      <div className="preview-review-actions">
        {(outcome.state === 'queued' || outcome.state === 'unconfirmed') &&
          <Button size="sm" disabled={!feedback || !!busy} onClick={() => void status()}>{t('preview-send-status')}</Button>}
        <Button size="sm" disabled={!!busy} onClick={() => { setDelivery(undefined); setStatusError(false); setPicked(undefined); }}>
          {t(source ? 'preview-send-another' : 'skip-approval-dismiss')}
        </Button>
      </div>
    </div>;
  }
  if (!source) return busy === 'send' ? <p role="status">{t('preview-send-sending')}</p> : null;
  if (!choices.length && !busy && !picked) return <p className="muted">{t('preview-review-copy-only')}</p>;
  return <div className="preview-delivery">
    <label htmlFor={id}>{t('preview-send-destination')}</label>
    <select id={id} value={pickedCurrent ? picked?.key : ''} disabled={!!busy}
      onChange={(event) => {
        const choice = choices.find((candidate) => candidate.key === event.target.value);
        setPicked(choice && { ...choice, runId: choice.runId.slice() });
      }}>
      <option value="">{t('preview-send-choose')}</option>
      {choices.map((choice) => <option value={choice.key} key={choice.key}>{choice.label}</option>)}
    </select>
    {picked && !pickedCurrent && !busy && <p role="status">{t('preview-send-run-changed')}</p>}
    {!validText && text && <p role="status">{t('preview-send-text-limit')}</p>}
    <p className="muted">{t('preview-send-retention')}</p>
    <div className="preview-review-actions">
      <Button size="sm" variant="primary" disabled={!pickedCurrent || !validText || !instruction.trim() || !!busy} onClick={() => void send()}>
        {t(busy === 'send' ? 'preview-send-sending' : 'preview-send-button')}
      </Button>
    </div>
  </div>;
}
