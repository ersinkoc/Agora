// The owner's answer to a machine that wants a grant before it runs a command (ADR-0041): the question shown, Allow (sign, send the grant,
// then send the refused command again) and Not now. While Allow is signing and sending, the question cannot be dismissed, and the command is
// sent again only if this is still the question being answered, so the window never says "nothing was sent" for a command that then goes.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { agora } from '../gen/agora.js';
import { declineGive, isGive, resendGive } from './give';
import { grantFor, type GrantAsk } from './grant';
import { grantsChanged } from '../terminal/typingGrant';
import type { CommandBody } from './live';
import { authorizeLocalReview } from './localReview';
import type { Device } from './approval';

/** `reason`: why Allow failed, as a locale key, when the machine said why (an untrusted device: `approval-not-trusted`). */
export interface GrantQuestion { id: number; node: string; body?: CommandBody; ask: GrantAsk; busy: boolean; failed: boolean; reason?: string }

/** The locale key for a refused grant, from the machine's code: a device the machine does not trust yet is told how to fix it (trying
 *  again would never help); anything else is the plain failure. */
export function grantFailureKey(e: unknown): string {
  const code = typeof e === 'object' && e !== null ? (e as { code?: string }).code : undefined;
  return code === 'approval.signature_invalid' ? 'approval-not-trusted' : 'grant-failed';
}

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;
/** `sign` makes the grant (`signGrant` with this device's key); undefined when the window cannot sign (no hub link, no device key). */
export interface GrantDeps { command?: Command; sign?: (node: string, ask: GrantAsk) => Promise<agora.v1.GrantCreate.$Properties>; device?: Device;
  /** ADR-0199 step 2b: whether `<node>/<agentId>` is a chat agent (an image for it asks the prompt OK, not typing). */
  chatAgent?: (node: string, agentId: string) => boolean }

export function useGrantFlow(deps: GrantDeps) {
  const [question, setQuestion] = useState<GrantQuestion | undefined>();
  const seq = useRef(0);
  // The question being answered now (its id), kept outside React's state so a continuation that resumes later can read it.
  const live = useRef<number | undefined>(undefined);
  const open = useRef(false);
  const busy = useRef(false);
  const latest = useRef(deps);
  latest.current = deps;
  useEffect(() => { live.current = question?.id; }, [question?.id]);
  useEffect(() => {
    if (!deps.command) {
      live.current = undefined;
      open.current = false;
      busy.current = false;
      setQuestion(undefined);
    }
  }, [deps.command]);
  useEffect(() => () => {
    live.current = undefined;
    open.current = false;
    busy.current = false;
  }, []);

  /** A machine refused a command until the owner allows it: ask, unless another question is open. */
  const request = useCallback((node: string, body: CommandBody) => {
    const chat = latest.current.chatAgent;
    const ask = grantFor(body as Record<string, unknown>, chat ? (agentId) => chat(node, agentId) : undefined);
    if (!ask) return;
    if (open.current) { if (isGive(body)) declineGive(node, body); return; }
    open.current = true;
    // Reviewed feedback belongs to the Preview review and receipt UI. A grant lets the person explicitly send a new review.
    // An image's chunk is not sent again from here (ADR-0199): its pane sends the whole image again once the grant is in. Nor is a message
    // that names images (step 2b, agent-249's M1): its composer still holds it and says to send it again, so sending it from here too
    // would deliver it twice.
    const held = body.agentPromptBound || body.agentAttach || (body.agentPrompt?.attachmentIds?.length ?? 0) > 0;
    setQuestion({ id: ++seq.current, node, body: held ? undefined : body, ask, busy: false, failed: false });
  }, []);

  /** The owner asks for a grant themself, with no refused command to send again (ADR-0155 Amendment B: Allow typing on a refused carried
   *  give sends the grant only; the leader gives again). Nothing happens while another question is open. */
  const ask = useCallback((node: string, grant: GrantAsk) => {
    if (open.current) return;
    open.current = true;
    setQuestion({ id: ++seq.current, node, ask: grant, busy: false, failed: false });
  }, []);

  const allow = useCallback(async () => {
    const g = question;
    const { command, sign, device } = latest.current;
    if (!g || busy.current) return;
    if (!command || !sign) { setQuestion((c) => c && { ...c, failed: true }); return; }
    const body = g.body;
    busy.current = true;
    setQuestion({ ...g, busy: true, failed: false });
    try {
      const grant = await sign(g.node, g.ask);
      await command(g.node, { grantCreate: grant });
      // The machine's listed grants changed: what reads them (the typing chip, a refused give's notice) reads them again.
      grantsChanged(g.node);
      if (body?.localTaskReviewDecide) {
        if (!device) throw new Error('client.sign');
        const renewed = await authorizeLocalReview(device, g.node, body.localTaskReviewDecide);
        if (live.current !== g.id) return;
        await command(g.node, { localTaskReviewDecide: renewed });
      }
      // Belt and braces: dismissal is refused while busy, but only the question still being answered sends its command again.
      if (live.current !== g.id) return;
      busy.current = false;
      live.current = undefined;
      open.current = false;
      setQuestion(undefined);
      if (!body || body.localTaskReviewDecide) return;
      // A task given to an agent: the answer goes to its dialog (sent, queued or the refusal).
      if (isGive(body)) await resendGive(command, g.node, body);
      // A resize is sent again with the next one, and a refused subscription is tried again on its own stream by the window: neither is
      // resent here (a subscription on the commands stream is refused).
      else if (!('terminalResize' in body) && !('terminalSubscribe' in body) && !('chatSubscribe' in body)) await command(g.node, body).catch(() => {});
    } catch (e) {
      if (live.current === g.id) {
        busy.current = false;
        setQuestion({ ...g, busy: false, failed: true, reason: grantFailureKey(e) });
      }
    }
  }, [question]);

  /** Not now (or Escape, or a click outside). Ignored while Allow is under way: that answer is already being sent. */
  const dismiss = useCallback(() => {
    const g = question;
    if (!g || busy.current || g.busy) return;
    live.current = undefined;
    open.current = false;
    if (g.body && isGive(g.body)) declineGive(g.node, g.body);
    setQuestion(undefined);
  }, [question]);

  return { question, request, ask, allow, dismiss };
}
