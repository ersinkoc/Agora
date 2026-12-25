# 0212. A machine that joins another Agora starts a clean record
Status: Accepted 2026-12-25 (the maintainer, in agent-305's window, with the four recommended answers); built (t-15484)
Date: 2026-12-25

Written by agent-36 for card t-13914. The maintainer chose the outcome on 2026-12-24 ("a clean record starts: the new Agora sees only
what comes after, the old records stay on the machine"). This record holds the details and changes no message of the protocol.

## Özet (bakımcı için)

- Makineni başka bir Agora'ya bağladığında yeni taraf eski etkinlik geçmişini görmez; geçmiş makinede kalır.
- Çalışan ajanlar durmaz. Yeni Agora yalnızca şu anda açık olanı görür: projeler, çalışan ve sürdürülebilir ajanlar, bekleyen izinler,
  bu makinedeki panonun açık kartları (adlarıyla birlikte).
- "Başka Agora", kimlik sertifikası (CA) farklı olandır. Senin imzaladığın bir devir (takeover) geçmişi sürdürür.
- Kendi hub'ını yeni bir kimlikle kurarsan o da başka sayılır. Yedekteki geçmiş durur; kaybın, yedekten sonraki kayıtlardır.
- Eski kayıt kendiliğinden silinmez. Yerini bağlanırken ve `agora doctor` içinde söyleriz; istersen elle silersin.
- Eski Agora'ya dönersen, ona ulaşmamış eski kayıtlar sonradan gönderilmez.

## Context

The node keeps its events in one log (`<data>/events/events.log`, at most 64 MiB, no age limit). The hub says where the replay starts
(`ResumeOk.from_seq`), so a hub that never saw this machine asks from 1 and gets everything still held. Measured: a fresh, unrelated hub
took all 13 old events (`docs/reviews/2026-12-23-backup-guide.md`). They can hold folder names, task and message text, and what an
approval asked for.

Most of the way out exists. The `producer` file beside the log names its owner, and a node started under **another id** renames the old
log and starts a new one (`EventSink::open_with_cap`). So a machine that worked alone before its first hub is already clean. The gap is a
machine that keeps its **id** and changes its hub. A new CA at the same address takes effect at the next dial, without a node restart
(drill9 of that review), so a check at the start alone would miss it.

## Decision

1. **The log also names its hub.** A file beside the log holds the fingerprint of the CA the log belongs to. The node compares it with
   the CA it pins at its start and before every dial, before a connection is made.
2. **Another CA is another Agora.** Then the log and its ack are renamed (`events.hub-<fingerprint>.<unix seconds>.log`), never deleted,
   and a new log begins. The one exception is a hub record the owner signed that moves the pin (ADR-0086): the history goes on. The hub's
   word is never the reason: neither its name, its address, nor the number it asks for. If the old log cannot be set aside, the node does
   not dial, and says so.
3. **The new log begins with what is true now**, as after a restart (ADR-0055): `NodeOnline`, projects, running agents, approvals that
   wait, agents that can be resumed, and the cards of a board kept on this machine that are still open. Ended agents, decided approvals
   and finished cards are not said (today a start states every card of such a board, finished ones too: that has to change here). No agent is stopped or restarted for this.
4. **A crash changes nothing.** The order is: set the log aside, start the new one, write the fingerprint, dial. Stopped in between, the
   next start finds the old fingerprint or an empty log, and finishes.
5. **The first start with this version** finds no fingerprint. It writes the CA pinned at that moment and sets nothing aside: nobody can
   tell afterwards which hub the older events were for.

**As built.** Three things the points above leave open, each decided toward a clean record, never toward joining two logs:

- A takeover is told by the hub record this node keeps: it must still pass the usual checks, name the CA about to be dialled, and be the
  takeover of the hub the log belongs to (said by the record kept before it or, after `agora node follow`, by the CA the link folder
  pinned before). A machine that follows two takeovers without once reaching a hub in between therefore starts a clean record, although
  the owner signed both.
- The ids of the cards that were finished at the change stay beside the fingerprint, because every start states the whole board again. A
  card is said once somebody opens it. The flows no longer in force stay behind the same way, each by its statement's hash. If the file cannot be read just now (its rights, the disk), nothing is dialled until it can be, and
  a log that this start already wrote is then set aside too when the file lists cards. A file that is damaged for good names no hub: it
  is kept under another name and a clean record begins, so one bad file never keeps a machine off its hub.
- A stop after the new log began and before the fingerprint was written costs one more small file: the next start's own events are set
  aside as well.

## What a person loses, and what they are told

- The new Agora has no activity from before. Totals, usage and "what happened" begin at the change.
- Events the old Agora had not received (made while it was unreachable) stay in the old file only. Coming back to it later does not send
  them, and its record does not show that anything is missing: the node only numbers on from where that hub stands.
- Work on the old Agora's shared boards, its chats, members and settings live there and do not come along, as today.
- `agora join` and `agora node enroll` say it when they finish, `agora doctor` lists each kept file with its size, and the guide
  "Back up and manage your hub" gets a paragraph, all in both languages: "This Agora sees what happens from now on. The earlier activity
  record stays on this machine: PATH."

## Not covered

- What a member of the new Agora may open on this machine (project files, a running agent's screen and conversation) follows the rights
  given there. A clean record does not hide them.
- Devices trusted on this machine for the old Agora stay trusted until a person removes them. Whether joining should ask is its own row.

## Open questions, answered

The maintainer answered all four as recommended on 2026-12-25.

1. **Your own hub, rebuilt with a new CA: is it "another Agora"?** Recommended: yes. The node cannot check whose hub it is, and an
   imported database already holds the history up to its export. A hub moved together with its own keys keeps its CA, and its history.
2. **Do open cards and resumable agents go along, although they began before?** Recommended: yes. They are work a person still has to
   reach from the new window, and only their present state is sent; this does include their titles and folder names.
3. **How long does the old file stay?** Recommended: until a person deletes it. It is their only copy, and it is at most about 64 MiB for
   each change of hub.
4. **Back at the first Agora: is its old file taken up again?** Recommended: no. Joining two logs could send one Agora's activity to the
   other, which is exactly what this record prevents.

## Tests this needs

Two unrelated hubs and one node that keeps its id, with a word written before the change that must never reach the second hub: over a
restart, and with a new CA at the same address while the node runs; the same with a hub that asks from a number in the middle. A signed
takeover keeps the log. A stop between each two steps of decision 4. A full disk at the rename: no dial. A running agent keeps its process.
