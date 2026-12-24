import { useEffect } from 'react';
import type { AgentTileModel } from '../model';

// A machine looks less often at the Git changes of a folder where nothing moves, and is not told when a window closes the view it
// asked a diff for: it goes on looking every few seconds for half an hour after the last question (`GitStatusChanged` in
// docs/specs/protocol.md). A view left open longer therefore asks again now and then, with the published `git.status`, while the page
// is shown. Nothing is made of the answer: a change arrives as the event the view already follows, and a refusal costs only speed.
// The questions are few because the hub keeps an audit row of each, under the person's name.

type Ref = NonNullable<AgentTileModel['workspaceRef']>;
type Send = (node: string, body: object) => Promise<unknown>;

/** How long after a question the next one is due: within the machine's half hour, with room for a second try. */
export const ASK_EVERY_MS = 25 * 60_000;
/** How long after a question that failed it is tried once more. */
export const RETRY_MS = 60_000;
const TICK_MS = 30_000;

let send: Send | undefined;
/** Where the questions go; none without a hub. */
export function attachOpenChanges(to: Send | undefined): void { send = to; }

// The folders on view, each once however many views show it.
const open = new Map<string, { ref: Ref; views: number; due: number; retry: boolean }>();
let timer: ReturnType<typeof setInterval> | undefined;

function askDue(): void {
  if (!send || document.visibilityState === 'hidden') return;
  const now = Date.now();
  for (const f of open.values()) {
    if (now < f.due) continue;
    const again = f.retry;
    f.due = now + ASK_EVERY_MS;
    f.retry = false;
    const { node, id, directory } = f.ref;
    send(node, directory ? { workspaceQuery: { workspaceId: id, operation: 'status' } } : { gitStatus: { worktreeId: id } }).catch(() => {
      if (again) return;
      f.due = now + RETRY_MS;
      f.retry = true;
    });
  }
}

/** A view of `ref`'s changes is open until the function this returns is called. The view reads the diff itself as it opens. */
export function openChanges(ref: Ref): () => void {
  const key = `${ref.node}/${ref.directory ? 'd' : 'w'}/${ref.id}`;
  const f = open.get(key) ?? { ref, views: 0, due: 0, retry: false };
  f.views++;
  f.due = Date.now() + ASK_EVERY_MS;
  f.retry = false;
  open.set(key, f);
  if (timer === undefined) {
    timer = setInterval(askDue, TICK_MS);
    document.addEventListener('visibilitychange', askDue);
  }
  let closed = false;
  return () => {
    if (closed) return;
    closed = true;
    if (--f.views > 0) return;
    open.delete(key);
    if (open.size > 0) return;
    clearInterval(timer);
    timer = undefined;
    document.removeEventListener('visibilitychange', askDue);
  };
}

/** Keeps `ref`'s folder fresh while the calling view is on the page; `undefined`: the view shows no changes. */
export function useOpenChanges(ref: Ref | undefined): void {
  const { node, id, directory } = ref ?? {};
  useEffect(() => (node !== undefined && id !== undefined ? openChanges({ node, id, directory }) : undefined), [node, id, directory]);
}
