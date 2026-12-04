import { describe, expect, it, vi } from 'vitest';
import { toHex, type Device } from './approval';
import type { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot, machines, tiles } from './view';
import type { Live } from './live';
import { acceptsFeedbackText, BOUND_PREVIEW_FEEDBACK, feedbackStatusBytes, feedbackSubmitBytes, previewFeedbackApi } from './previewFeedback';
import vectors from '../../../../schema/fixtures/signing/agent-prompt-bound-v1.json';

const bytes = (hex: string) => Uint8Array.from(hex.match(/../gu) ?? [], (byte) => Number.parseInt(byte, 16));
const input = { node: 'machine', agentId: 'agent-1', runId: bytes('01'.repeat(16)), inputId: bytes('02'.repeat(16)) };
const source = { nodeId: 'window', forwardId: 'preview-1' };
const receipt = { agentId: input.agentId, runId: input.runId, inputId: input.inputId, state: 1 };

const device = async (): Promise<Device> => ({
  id: 'test-device',
  publicKeyHex: '',
  keys: await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']),
});

describe('reviewed feedback on the wire', () => {
  it.each(vectors.cases)('matches the $name signature bytes fixture', (v) => {
    const target = { node: v.node, agentId: v.agent, runId: bytes(v.run_hex), inputId: bytes(v.input_hex) };
    const signed = v.digest_hex === undefined
      ? feedbackStatusBytes(target, v.nonce, v.expires_at_ms)
      : feedbackSubmitBytes(target, bytes(v.digest_hex), v.source ? { nodeId: v.source.node_id, forwardId: v.source.forward_id } : undefined, v.expires_at_ms);
    expect(toHex(signed)).toBe(v.signed_hex);
  });

  it('only sends the new command with exact text, target and signed source', async () => {
    const signer = await device();
    const command = vi.fn<Live['command']>(async () => ({ agentPromptBound: receipt }));
    const api = previewFeedbackApi(command, signer, () => true, () => true);
    const text = 'Güncelle\n\tKartın başlığı.';
    expect(await api.send(input, source, text, () => true)).toEqual({ state: 'queued' });
    expect(command).toHaveBeenCalledOnce();
    const [node, body] = command.mock.calls[0]!;
    expect(node).toBe(input.node);
    expect(Object.keys(body)).toEqual(['agentPromptBound']);
    const request = body.agentPromptBound!;
    expect(request).toMatchObject({ agentId: input.agentId, expectedRunId: input.runId, inputId: input.inputId, text, source });
    const authorization = request.authorization!;
    expect(authorization.nonce).toBe(toHex(input.inputId));
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
    const signed = feedbackSubmitBytes(input, digest, source, Number(authorization.expiresAtMs));
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, signer.keys.publicKey, authorization.signature as BufferSource, signed)).toBe(true);
  });

  it('never sends if review or run changes during signing', async () => {
    const signer = await device();
    const command = vi.fn<Live['command']>();
    const allowed = vi.fn().mockReturnValueOnce(true).mockReturnValue(false);
    const api = previewFeedbackApi(command, signer, allowed, () => true);
    expect(await api.send(input, source, 'Change this', () => true)).toMatchObject({ state: 'refused' });
    const review = vi.fn().mockReturnValueOnce(true).mockReturnValue(false);
    const otherApi = previewFeedbackApi(command, signer, () => true, () => true);
    expect(await otherApi.send(input, source, 'Change this', review)).toMatchObject({ state: 'refused' });
    expect(command).not.toHaveBeenCalled();
  });

  it('reads the original receipt even after the run ends, with a separate fresh nonce', async () => {
    const signer = await device();
    const command = vi.fn<Live['command']>(async () => ({ agentPromptBound: { ...receipt, state: 4 } }));
    const api = previewFeedbackApi(command, signer, () => false, () => true);
    expect(command).not.toHaveBeenCalled();
    expect(await api.status(input)).toMatchObject({ state: 'unconfirmed' });
    expect(await api.status(input)).toMatchObject({ state: 'unconfirmed' });
    const first = command.mock.calls[0]![1].agentPromptBoundStatus!;
    const second = command.mock.calls[1]![1].agentPromptBoundStatus!;
    expect(first).toMatchObject({ agentId: input.agentId, expectedRunId: input.runId, inputId: input.inputId });
    expect(first.authorization?.nonce).not.toBe(second.authorization?.nonce);
    expect(first.authorization?.nonce).not.toBe(toHex(input.inputId));
  });

  it('never interprets a missing, mismatched or unknown receipt as delivered', async () => {
    const signer = await device();
    const command = vi.fn<Live['command']>().mockResolvedValueOnce({})
      .mockResolvedValueOnce({ agentPromptBound: { ...receipt, runId: bytes('FF'.repeat(16)), state: 2 } })
      .mockResolvedValueOnce({ agentPromptBound: { ...receipt, state: 99 as 1 } })
      .mockRejectedValueOnce({ code: 'node.offline' });
    const api = previewFeedbackApi(command, signer, () => true, () => true);
    for (let i = 0; i < 4; i++) expect(await api.send(input, source, 'Change this', () => true)).toMatchObject({ state: 'unconfirmed' });
    expect(command).toHaveBeenCalledTimes(4);
  });

  it('refuses unsafe text and enforces byte length without normalizing', () => {
    for (const text of ['hello\rthere', 'hello\x1bthere', 'hello\x7fthere', '\u0080', '\ud800', 'é'.repeat(32769)]) {
      expect(acceptsFeedbackText(text)).toBe(false);
    }
    expect(acceptsFeedbackText('é'.repeat(32768))).toBe(true);
    expect(acceptsFeedbackText('a\nb\tc')).toBe(true);
  });
});

it('projects only a current run, preserving identity across a same-process reannouncement', () => {
  const first = new Uint8Array(16).fill(1);
  const second = new Uint8Array(16).fill(2);
  const view = fromSnapshot({
    agents: [{ agentId: 'm/a', nodeId: 'm', kind: 'fake-adapter', running: true, runId: first }],
    nodes: [{ nodeId: 'm', online: true, capabilities: { names: [...Array.from({ length: 20 }, (_, i) => `feature-${i}`), BOUND_PREVIEW_FEEDBACK] } }],
  });
  const run = () => tiles(view)[0]?.runId;
  expect(machines(view)[0]?.capabilities).toContain(BOUND_PREVIEW_FEEDBACK);
  expect(run()).toEqual(first);
  const start = (pos: number, extra: Partial<agora.v1.AgentStarted.$Properties>) =>
    applyEvent(view, pos, { producerId: 'm', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'm', kind: 'fake-adapter', ...extra } });
  start(1, { sameProcess: true });
  expect(run()).toEqual(first);
  start(2, {});
  expect(run()).toBeUndefined();
  start(3, { runId: second });
  expect(run()).toEqual(second);
  applyEvent(view, 4, { producerId: 'm', body: 'agentExited', agentExited: { agentId: 'a' } });
  expect(run()).toBeUndefined();
});
