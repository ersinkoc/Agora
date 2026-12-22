# The way to 0.3.93, played through (t-13069, 2026-12-22)

What a person types to bring three machines to 0.3.93 was played through before the release, and each promise of the release text was
held against what happened. No lie that traps anyone and no dead end was found; two texts are to be made clearer.

**Setup.** One bubblewrap sandbox on blackview (Linux) with its own processes, network and home: `desk` (hub and node, 0.3.92), `white`
(node, 0.3.92) and `mac` (node, 0.3.91). The programs are the released 0.3.91 and 0.3.92 and a debug build of d75a9fa13 stamped 0.3.93,
served by a stand-in release host under a test key. Each machine ran a fake host agent (`agora-fake-agent --from-agora`, through the real
`agora mesh stdio` bridge) and an agent that reports its state with `agora agent report`. A wake is counted only when the unread number
rose. A wake takes about two minutes, because Agora leaves a terminal quiet for that long first.

| Step | What was typed | What happened |
| --- | --- | --- |
| Hub first | on `desk`: `agora update`, `agora down`, `agora` | 0.3.93 runs, agents are the same processes. The 0.3.92 and the 0.3.91 node stay connected, their agents are woken and report, and the window offers "Update to 0.3.93" for both |
| Agents in the old keeper | `agora doctor` | Names the keeper, what no longer works, and `agora down --agents`, then `agora`; names the agent that cannot be woken. True: it was not woken in 200 s, and the other agent's report was not taken |
| The other nodes | the same three commands on `white` and `mac` | The same, also from 0.3.91 straight to 0.3.93 |
| Once per machine | `agora down --agents`, `agora` | Every agent ends and is offered as "start again"; doctor no longer names a keeper |
| One more restart | new agents, then `agora down`, `agora` | On all three machines: the same processes, woken by a message (106 to 107 s), state reported |
| Back | on `desk`: `agora update --version 0.3.92`, `agora down`, `agora` | 0.3.92 runs on the same store with no backup, the hub keeps its machines, agents are the same processes. The other machines' agents are woken. Those on `desk` are not, and their reports are not taken: 0.3.92 cannot do it, and its doctor does not say so |
| Forward again | `agora update`, `agora down`, `agora` | The same processes; reports are taken again. The host agent that ran through 0.3.92 is not woken; doctor names it and says to start it again |

**Found.**

- F517920: after a restart on the old keeper, doctor still says its agents stop reporting "after Agora's next restart here", though those
  that ran through this one already have. The remedy it names is right.
- F517921: `agora update` says to restart the local service and not what to type; `agora status` does.

**Not shown here.** The Windows and macOS programs, a node run by its login service, updates started from the window, a real agent.
