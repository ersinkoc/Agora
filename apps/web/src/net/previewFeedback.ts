import type { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import type { Live } from './live';

export const BOUND_PREVIEW_FEEDBACK = 'agent.prompt.bound.v1';
export const MAX_FEEDBACK_BYTES = 64 * 1024;
const encoder = new TextEncoder();
const LIFETIME_MS = 120_000;

export interface FeedbackDestination {
  node: string;
  agentId: string;
  runId: Uint8Array;
}

export interface FeedbackInput extends FeedbackDestination {
  inputId: Uint8Array;
}

export interface FeedbackSource {
  nodeId: string;
  forwardId: string;
}

export type FeedbackOutcome =
  | { state: 'queued' | 'delivered' | 'cancelled' | 'unconfirmed'; code?: string }
  | { state: 'refused'; code: string };

export interface PreviewFeedback {
  isAvailable: (destination: FeedbackDestination) => boolean;
  send: (input: FeedbackInput, source: FeedbackSource, text: string, stillReviewed: () => boolean) => Promise<FeedbackOutcome>;
  status: (input: FeedbackInput) => Promise<FeedbackOutcome>;
}

export function acceptsFeedbackText(text: string): boolean {
  return text.length > 0 && text.length <= MAX_FEEDBACK_BYTES && !/[\x00-\x08\x0B-\x1F\x7F-\x9F\p{Cs}]/u.test(text)
    && encoder.encode(text).length <= MAX_FEEDBACK_BYTES;
}

function encode(domain: string, fields: readonly (string | Uint8Array)[]): Uint8Array<ArrayBuffer> {
  const parts: Uint8Array[] = [encoder.encode(domain + '\0')];
  for (const field of fields) {
    const bytes = typeof field === 'string' ? encoder.encode(field) : field;
    parts.push(encoder.encode(`${bytes.length}:`), bytes);
  }
  const bytes = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.length;
  }
  return bytes;
}

export function feedbackSubmitBytes(input: FeedbackInput, digest: Uint8Array, source: FeedbackSource | undefined, expiresAtMs: number) {
  return encode('agent-prompt-bound-v1', [input.node, input.agentId, input.runId, input.inputId, digest,
    source ? '1' : '0', source?.nodeId ?? '', source?.forwardId ?? '', toHex(input.inputId), String(expiresAtMs)]);
}

export function feedbackStatusBytes(input: FeedbackInput, nonce: string, expiresAtMs: number) {
  return encode('agent-prompt-bound-status-v1', [input.node, input.agentId, input.runId, input.inputId, nonce, String(expiresAtMs)]);
}

export function sameRun(a: Uint8Array | null | undefined, b: Uint8Array): boolean {
  return a?.length === 16 && b.length === 16 && a.every((byte, i) => byte === b[i]);
}

function outcome(receipt: agora.v1.AgentPromptBoundReceipt.$Properties | null | undefined, input: FeedbackInput): FeedbackOutcome {
  if (!receipt || receipt.agentId !== input.agentId || !sameRun(receipt.runId, input.runId) || !sameRun(receipt.inputId, input.inputId)) {
    return { state: 'unconfirmed' };
  }
  const code = receipt.error?.code || undefined;
  switch (receipt.state) {
    case 1: return { state: 'queued' };
    case 2: return { state: 'delivered' };
    case 3: return { state: 'cancelled', code };
    case 4: return { state: 'unconfirmed', code };
    default: return { state: 'unconfirmed' };
  }
}

function failure(error: unknown): FeedbackOutcome {
  const code = (error as { code?: string } | undefined)?.code;
  // A dropped request may already have reached the node. Only a command refusal can settle that it did not.
  if (!code || code === 'error' || code === 'internal' || code === 'node.offline' || code === 'node.timeout'
    || code === 'agent.input_unknown' || code === 'unavailable') return { state: 'unconfirmed', code };
  return { state: 'refused', code };
}

export function previewFeedbackApi(
  command: Live['command'],
  device: Device,
  isAvailable: PreviewFeedback['isAvailable'],
  canRead: (node: string) => boolean,
): PreviewFeedback {
  async function authorization(message: Uint8Array<ArrayBuffer>, nonce: string, expiresAtMs: number) {
    const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message));
    return { deviceId: device.id, nonce, expiresAtMs, signature };
  }

  return {
    isAvailable,
    async send(input, source, text, stillReviewed) {
      if (!acceptsFeedbackText(text)) return { state: 'refused', code: 'preview.feedback_text' };
      if (!isAvailable(input) || !stillReviewed()) return { state: 'refused', code: 'agent.run_changed' };
      const expiresAtMs = Date.now() + LIFETIME_MS;
      const fields = { agentId: input.agentId, expectedRunId: input.runId, inputId: input.inputId };
      let auth;
      try {
        const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', encoder.encode(text)));
        auth = await authorization(feedbackSubmitBytes(input, digest, source, expiresAtMs), toHex(input.inputId), expiresAtMs);
      } catch {
        return { state: 'refused', code: 'approval.signature_invalid' };
      }
      if (!isAvailable(input) || !stillReviewed()) return { state: 'refused', code: 'agent.run_changed' };
      try {
        const ok = await command(input.node, { agentPromptBound: { ...fields, text, source, authorization: auth } });
        return outcome(ok.agentPromptBound, input);
      } catch (error) {
        return failure(error);
      }
    },
    async status(input) {
      if (!canRead(input.node)) return { state: 'refused', code: 'protocol.capability_missing' };
      const expiresAtMs = Date.now() + LIFETIME_MS;
      const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
      let auth;
      try {
        auth = await authorization(feedbackStatusBytes(input, nonce, expiresAtMs), nonce, expiresAtMs);
      } catch {
        return { state: 'refused', code: 'approval.signature_invalid' };
      }
      if (!canRead(input.node)) return { state: 'refused', code: 'protocol.capability_missing' };
      try {
        const ok = await command(input.node, { agentPromptBoundStatus: {
          agentId: input.agentId, expectedRunId: input.runId, inputId: input.inputId, authorization: auth,
        } });
        return outcome(ok.agentPromptBound, input);
      } catch (error) {
        return failure(error);
      }
    },
  };
}
