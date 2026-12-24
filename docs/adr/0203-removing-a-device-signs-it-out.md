# 0203. Removing a device signs it out
Status: Accepted 2026-12-24 (the maintainer, in agent-305's window)
Date: 2026-12-22
Task: t-13484

## Context

A person who loses a phone opens Settings > Devices and trust and removes it. From then on every machine refuses the phone's answers
(ADR-0061). The phone stays signed in, though: in the [two windows round](../reviews/2026-12-22-two-windows.md) its message still
reached the agent after it was removed, in both browser engines. Whoever holds it can read conversations and write to agents until the
person also finds "Where you're signed in" and picks the right line there. F518661 made the question say so. It did not close the gap.

The hub cannot close it today. A sign-in is a row in `sessions` (the token's hash, the person, times, a line about the browser), a device
is a row in `user_devices`, and nothing joins the two. The hub does hear both together: a window sends `DeviceRegister`, signed with its
device key, on every connection, and the connection belongs to a session.

## Decision

1. **The hub remembers which devices a sign-in has registered.** When a `DeviceRegister` is accepted, the hub stores the pair (session,
   device) in a table of its own. It keeps every device a session ever registered, not only the last: otherwise someone holding a phone
   could register a second key on it and keep the session when the first is removed. The pairs go when the session goes.
   *Build note (2026-12-24):* the table is made when it is missing and does not raise the store file's version (it stays 29). A hub that
   does not come up after an update is replaced by the program of before, which refuses a file with a higher version and leaves an
   unknown table alone. The version a hub and its standby compare is a number of its own (30): a standby from before is told that the
   versions differ and is sent no table it does not know. A device removed while the older program was back keeps its sign-in until that
   is ended by hand.
2. **Removing a device ends its sign-ins.** The hub records the revocation and deletes that person's sessions paired with the device in one
   transaction, then lets live connections and previews end as they do for "Sign out" (1.4 s in the round). Only that person's own
   sessions, which they may already end without a signature. The session that asks is never ended by its own request.
   *Build note (2026-12-24):* a standby's copy arrives table by table, so a takeover in the middle of a round could hold the revocation
   and still the phone's session. A takeover therefore first ends every session paired with a removed device. That includes a window that
   had removed its own device and stayed: it signs in once more.
3. **Sessions that name no device are left alone.** One from before this change gets its pair the next time its window connects. One
   that never connects again, or a client that never registers, stays unpaired. The hub does not guess from the browser's name.
4. **The question says what will happen**, from what the hub knows:
   - paired: "Your machines will no longer accept answers from it, and it is signed out. This cannot be undone here."
   - not paired: the words of F518661, that it may still be signed in and where to sign it out.
   After the removal the window says how many sign-ins ended.
5. **The machines' rules do not change.** They still act on the signed revocation alone. Signing out is the hub's own act, and it only
   takes access away.

## What the window needs from the hub

The question needs to know, per device, whether a sign-in is paired with it, and the window must not promise a sign-out to a hub that
does not do it. That is one appended field on `DeviceInfo` (the number of live sign-ins) and one on the answer to `DeviceRevoke`, so it is
a schema change and needs the maintainer's OK. Without it the hub can still do decisions 1 to 3, and the question keeps F518661's words.

*Accepted with it (2026-12-24, the maintainer):* a third field, `DeviceInfo.same_sign_in`, the ids of the person's other devices on those
sign-ins, so the question can name them.

## Consequences

- A lost phone is out with one action. A phone removed by mistake has to sign in again and be approved with a new key.
- "Start again with a new key" leaves the old key and the new one on one sign-in. Whoever later tidies away the old entry signs that
  browser out, though its new key is good. The question names it: "It is the same browser as" the other device, "which is signed out
  too". Without the schema fields it cannot, and the person signs in again; the new key stays approved.
- A stolen phone that is still signed in and trusted can remove the person's computer, and would now sign it out too. That gives it
  nothing new: any signed-in window can already end every other sign-in of the person with "Sign out", with no trusted key at all.
- The hub learns which sign-in belongs to which device. It already sees both on one connection, so this stores a fact it had.
- A new table in the store. `sessions` is in the copy a standby keeps (hashes only), so the pairs go with it: a removal after a
  takeover must end the same sign-ins.
- The device commands get the session's short id for the audit trail today, not its key; they will need the key.
- It does not undo what a stolen, signed-in phone did before: a second browser it got signed in is a session and a device of its own,
  and stays in both lists.

## Alternatives

- **Only say it (F518661).** Honest, but the person has to do two things in two places, in a hurry.
- **A "Sign it out too" box in the question.** It asks a question that has one sensible answer.
- **End all the person's other sign-ins on every removal.** Needs no pairing, but signs out devices nobody lost.

## Tests before it ships

Pairing on register; a second key on one session, the first removed; two sessions with one device; another person's session with the same
device id untouched; the asking session kept; an old session paired on reconnect; the pairs in a standby's copy; the removed phone at its sign-in page in
`scripts/e2e-two-windows.mjs`, both engines. An independent review, since it is sign-in.
