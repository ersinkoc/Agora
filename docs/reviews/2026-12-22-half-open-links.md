# Half-open links and sleep, 22 December 2026

What happens when a link dies without a word, or a machine sleeps with its connections open. It builds on
[the audit of sleep and clocks](2026-12-22-evidence-audit-sleep-and-clock.md) of the same day and does not repeat its findings. Linux only.
A link was cut, or made silent, by a TCP relay between the real programs; no machine was put to sleep.

## Who gives up a silent link, and when

| Link | Clock | A dead link is believed for |
| --- | --- | --- |
| Machine to hub: a ping every 10 s | both clocks; a jump of more than 10 s redials at once | 25 s |
| Hub to machine | stands still in sleep | 25 s |
| Window to hub: a ping every 15 s, an answer within 10 s | the browser's timers; it also redials on focus and when it is shown | 25 s |
| Hub to window | none before, now a WebSocket ping (F518220) | no limit before, now 90 s; 10 min for a terminal client |

## Found and fixed

| ID | What a person met | Fix |
| --- | --- | --- |
| F518220 | A laptop closed with a window open kept a shared terminal at its small size for everybody else, with no end. Measured for 100 s. | `1c0728bfc`. A stopped browser was given up after 94 s |
| F518221 | After the clock had read ahead once and was set right, a machine stopped renewing its agents' reserved files for as long as it had been ahead: one real hour counted as 0 ms. | `aaf4c63b6` |
| F518222, window | A key that ended without the machine's answer was dropped without a word. | `dac81fbcc`. The terminal says so and sends nothing again |
| F518222, terminal client | What was typed without a connection was typed into the agent once it was back. The agent received `y`, Enter and a paste meant for a screen that was gone. | `c2ccd1305`. Everything typed blind is thrown away, and the footer says so |

## Measured, with no fault found

- **The hub, then the machine, stopped for 40 s each** (SIGSTOP, longer than the 25 s after which the other end gives up), with agents
  started and stopped while the hub stood still and right after the machine went on. The hub had all of the machine's events 0.2 s and
  0.6 s after the stopped side went on: 60 of 60, each once, in order, and byte for byte those in the machine's own log. One run.
- **The machine's link, then the window's, gone silent** with the sockets open and new connections passing. The machine dialled again after
  21.5 s, the window after 13.6 s. The terminal showed the present right after, the page was not loaded again, and the hub's numbers for
  that machine's 42 events had no gap and no double. That run did not compare them with the machine's own log. One run.

## Read, with no fault found

- An approval's or a pairing's answer is sent once. An error is shown, and nothing keeps the answer to send it again.
- Sign-ins, grants, signed actions and pairing codes end by the wall clock, so a sleep does not lengthen them.
- A job's time limit does not count the machine's sleep. The limits on waking agents get longer by it, so they allow fewer wakes, never more.

This was read by constants and their uses, not each of the 622 time constants.

## Left open

- The terminal client reads nothing from its hub while a question is on its screen, and it connects again after each change. Both are in
  `docs/backlog/follow-ups.md`.
- A changed address (a laptop that moves to another Wi-Fi with a window and an agent open) was not run: this machine allows no test network
  of its own. By reading it is a silent link, given up within 25 s. A person can check it; it is in the follow-ups.
- Nothing here was run on macOS or Windows, nor with a real sleep.
