// ADR-0199 decision 5 (t-11708): how each agent kind on a machine takes a pasted image, from that machine's `agent.kinds` answer (`[paste]`:
// `paste_image`, `paste_image_prefix`). Read once per machine that offers `agent.attach.v1` and kept in memory; forgotten when the
// machine goes away (it may come back updated), and read again after a failed read only once a minute has passed. A pane asks it by
// machine and the agent's own kind; until the answer is in, nothing is known and a pane takes no image.
import type { agora } from '../gen/agora';
import type { CommandBody } from './live';

/** What a kind says of a pasted image: `path` (typed into its terminal), `acp` (its chat takes image blocks), `none`. */
export interface PasteKind { image: string; prefix: string }

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

const byNode = new Map<string, ReadonlyMap<string, PasteKind>>();
const reading = new Set<string>();
const failedAt = new Map<string, number>();
/** How long a machine whose kinds could not be read waits before they are asked again. */
export const PASTE_KINDS_RETRY_MS = 60_000;
const listeners = new Set<() => void>();
let version = 0;
const emit = () => { version += 1; for (const l of listeners) l(); };

export const pasteKinds = {
  /** Reads a machine's kinds once (again after a failed read, at most once a minute). */
  load(node: string, command: Command, now = Date.now()): void {
    if (byNode.has(node) || reading.has(node)) return;
    const failed = failedAt.get(node);
    if (failed !== undefined && now - failed < PASTE_KINDS_RETRY_MS) return;
    reading.add(node);
    void command(node, { agentKinds: {} }).then((ok) => {
      if (!reading.has(node)) return; // forgotten meanwhile: the machine went away
      failedAt.delete(node);
      byNode.set(node, new Map((ok.agentKinds?.kinds ?? []).filter((k) => k.kind).map((k) =>
        [k.kind as string, { image: k.pasteImage ?? '', prefix: k.pasteImagePrefix ?? '' }])));
      emit();
    }, () => { if (reading.has(node)) failedAt.set(node, now); }).finally(() => { reading.delete(node); });
  },
  /** The machine went away: its kinds are read again when it is back. */
  forget(node: string): void {
    reading.delete(node);
    failedAt.delete(node);
    if (byNode.delete(node)) emit();
  },
  /** The kind's answer; undefined while the machine's kinds are not read yet. A kind the machine does not list says nothing: `none`. */
  of(node: string, kind: string): PasteKind | undefined {
    const kinds = byNode.get(node);
    if (!kinds) return undefined;
    return kinds.get(kind) ?? { image: '', prefix: '' };
  },
  version: (): number => version,
  subscribe(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; },
  /** Tests only. */
  reset(): void { byNode.clear(); reading.clear(); failedAt.clear(); emit(); },
};
