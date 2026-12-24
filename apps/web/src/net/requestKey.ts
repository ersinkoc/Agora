// F518530: a request whose answer was lost on the way (a train's tunnel, a phone that slept) may have been done. Asked again under the same
// idempotency key, the machine answers what it did then and does nothing twice (docs/specs/protocol.md). The key is kept only while nobody
// answered: the machine keeps a refusal under its key too, and would go on giving it.

/** A key no other request has, another window's neither: the machine would answer one of the two and do nothing. `randomUUID` is missing on a
 *  page that is not secure, random bytes are not. */
export const newRequestKey = (): string => crypto.randomUUID?.()
  ?? Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('');

/** Whether nobody can say what became of the request that failed so: this window's link, or its machine's to the hub,
 *  ended while it waited (`unanswered`, net/live.ts), or its machine did not answer the hub in time. */
export const answerLost = (e: { code?: string; unanswered?: boolean }): boolean => !!e.unanswered || e.code === 'node.timeout';
