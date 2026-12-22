# Proposal: what each agent uses, shown in the window (ADR-0197 section 1, window step, t-11669)

Status: **Design GO** by agent-272 (2026-12-20) with six points folded in; the three recommendations of section 10 are taken.
Was: **Proposed**, design first. The request (the maintainer, 2026-12-19, relayed by agent-224): "show each agent's CPU and RAM,
visualised". Nothing here is built. Readers: the leader (agent-224), the design reader (agent-272), then the maintainer. It only adds;
nothing that is on screen today moves or goes (AGENTS.md, the 2026-12-19 rule), and the before → now table is therefore empty.

## 1. What the window already has

- **The data.** The hub keeps `AgentSnapshot.resources` (e398b4658) and sends `AgentResources` events (ADR-0197 step 3): `cpu_permille`
  (0..1000 of all the machine's CPUs), `memory_bytes`, `memory_peak_bytes`, `processes`, `outliving` (processes left running after the
  agent's own process), up to 3 `children` (`name` untrusted text, `age_s` and `cpu_permille`; `age_s` counts from when the node
  first saw the process, so 0 on its first reading and again after a node restart; a reused pid counts as a new process by its start
  time, a guard that cannot work where a system reports no start time; t-11929) and `at_ms`. It exists only while the agent runs, only from the agent's own machine, and only where the node offers
  `agent.resources.v1`. Older nodes send nothing.
- **A machine's figures** are drawn by `MachineGauges` (CPU and memory as a word row and a bar each, ADR-0136) in the machine's tab.
- **Cards.** `CardFace` draws every agent card from a design (`cardLayouts.ts`, about 70 fields, `memory` today is the *machine's*
  memory). `docs/ux/agent-cards.md` already reserves "CPU (ADR-0197, when offered)" among the facts of the `rich` density.

## 2. The rule for every place

- **Quiet.** A figure is plain text in the muted tone, tabular numerals, never a coloured bar on a list row. Colour appears only when
  something is worth a look (section 7), and never as the only sign.
- **Absent is absent.** No reading (an older node, an ended agent, a node that cannot read it) draws nothing, not a dash and not a
  zero. A reading older than 60 s (`at_ms`) draws muted with its age in the tooltip.
- **One wording everywhere.** `12% CPU`, `1.2 GB`; the CPU share is of **the whole machine** (`cpu_permille / 10`, as the machine's own
  gauge), and the tooltip says so ("12% of this machine's processor time"). a share above 0 and below 1% shows `<1%`; only an agent that used nothing shows `0%`.
- **Design tokens and the kit only**, both themes, en and tr (new keys under `agent-use-*` in `locales/*/web.ftl`), no new dependency.

## 3. The Agents list: a figure on the agent's line

The card design gets two new **fields**, `cpu` and `ram` (the agent's, named so they never clash with `memory`, the machine's), and the
`rich` density of agent-cards.md section 2 draws them. Every existing design keeps drawing as today.

```
 Agents                                   (comfortable card, today)         (with the figure)
 ┌──────────────────────────────┐        ┌──────────────────────────┐      ┌────────────────────────────────┐
 │ ● agent-7  fixer        2m   │        │ ● agent-7  fixer     2m  │      │ ● agent-7  fixer           2m  │
 │   editing parser.rs          │   →    │   editing parser.rs      │  →   │   editing parser.rs            │
 │                              │        │                          │      │   12% CPU · 1.2 GB      ▁▂▅▃▂ │
 └──────────────────────────────┘        └──────────────────────────┘      └────────────────────────────────┘
```

- **Default.** Changed when built (step 4, the maintainer asked to see it, relayed by agent-224 on 2026-12-20): the **default card** (no
  design chosen) says what the agent uses on its second line, after the model and the context bar, in short words, `12% · 1.2 GB`; its
  title has the whole words ("12% of this machine's processor time · 1.2 GB of memory · about 1.2 CPUs", and when it was read once the
  reading is old). It is the first thing on that line to give way: where the card's content is under 15rem it is left out (the pane head and the machine's
  table still say it); an agent's request (Needs you) keeps the whole line. The card's height does not change, so nothing moves. The
  built-in designs are unchanged. A new design, **Agent resources** (`footprint`: a plain card, the figure on its own last line), ships in
  the picker, and a person can add the `cpu` (`12% CPU`) and `ram` (`1.2 GB`) fields to any design in the card editor like any other
  field; their editor names, Agent CPU and Agent memory, keep them apart from the machine's service memory (`memory`).
- **The sparkline** (the last 60 s of CPU, one point per reading) is the `rich` density's, fed from the per-card store of agent-cards.md
  (at most one update a second, never re-rendering the list); a test keeps 100 rich cards within the list budget.
- **Phone (390):** the figure drops to the card's last line and the sparkline goes; a card with the figure is one line taller.

## 4. The pane head and the breakdown behind the figure

The pane head of an agent already shows its state, time and model. A quiet `12% CPU · 1.2 GB` follows them (hidden in a pane under 352 px,
where 640 px hid it in every split, and in the full-size agent's bar under 640 px; then only in the Machines table). It is a button (`aria-expanded`, Enter and Space, a tooltip with the whole sentence) that opens a
small popover, the same one from the Agents list figure:

```
 ┌ What agent-7 uses ───────────────────────────┐
 │ Processor   12% of this machine     ▁▂▅▃▂▃▅  │   sparkline: steps, from the per-agent store kept since its first reading; nothing below two points
 │ Memory      1.2 GB   (most so far 1.9 GB)    │
 │ Processes   14                               │
 │ Left running   2                             │   "outliving": only when above 0; its title: "Still running after the agent"; no amber
 │ Helpers        2 running, not counted above  │   the agents it started that run now, on any machine; only when above 0 (t-12691)
 │                                              │
 │ Running longest                              │   up to 3 children: program name as text, age, CPU share
 │   cargo        3 min   9%                    │
 │   rustc        1 min   2%                    │
 │ Read 4 s ago                                 │   muted tone only, never warn
 └──────────────────────────────────────────────┘
```

Names are untrusted text: rendered as text, `bdi`, cut at 32 characters with the whole name in the title. No arguments are ever sent,
so none are shown. The popover is the kit's `Popover` (focus returns to the figure, Esc closes), reachable by keyboard. The kit gallery (`#/gallery`) shows it: the panel drawn in place with a long title and the children list, and the figure whose press opens the real one (reachable row `gallery.kit-popover`).

## 5. Machines: a per-agent table with the machine's totals

In a machine's tab, below `MachineGauges`:

```
 Agents on this machine                                     Processor 41% of 16 CPUs · Memory 14 of 27 GB
 ┌───────────────┬─────────┬─────────┬───────────┬────────────┐
 │ Agent         │ CPU  ▼  │ Memory  │ Processes │ Left running│
 ├───────────────┼─────────┼─────────┼───────────┼────────────┤
 │ agent-7       │ 12%     │ 1.2 GB  │ 14        │ 2          │
 │ agent-12      │  4%     │ 640 MB  │ 6         │            │
 │ agent-3       │ <1%     │ 210 MB  │ 3         │            │
 ├───────────────┼─────────┼─────────┼───────────┼────────────┤
 │ These agents  │ 17%     │ 2.0 GB  │ 23        │ 2          │
 └───────────────┴─────────┴─────────┴───────────┴────────────┘
   The rest of the machine: 24% CPU, 12 GB      (the machine's own figure minus the agents' sum, never below 0)
```

- A real `table` (headers `scope="col"`, sortable by CPU (default, descending), memory and name; the sort is `aria-sort`), the agent's name cell is the link (not the whole row). Agents of that machine only, running only, ordered stably (name breaks ties) so rows do not jump between readings:
  the order is recomputed at most every 5 s.
- The "rest of the machine" line is the answer to "is it my agents or something else": the machine's figure (ADR-0136) minus the sum.
- A machine without the capability shows today's page unchanged. At 390 the table becomes a list: name and CPU on one line, the rest
  beneath, with its own `reachable.json` row.

## 6. Data path and cost

- `net/view.ts`: `AgentV.resources?: AgentResourcesV` read from the snapshot and the `AgentResources` event (clearing at the agent's end,
  as the hub does); `visible()` on every name. One more field per agent; nothing recomputed per frame.
- A figure re-renders only its own cell: a reading is merged into a per-agent store that the figure subscribes to (the same shape as the
  card sparkline store); the list itself does not re-render on a reading. A reading arrives at most once every 10 s per agent, only when
  it moved (the node's steps), so the quiet agent costs nothing.
- Window budget: the window is at 756,038 of 776,000 gzip after t-11624 (20 KB spare). This is estimated at +2.5 KB; the card editor's
  new fields reuse the existing field table.

## 7. What counts as worth a look (and what does not)

- No alarms in this step. The figure is information. The only emphasis: a CPU share above 80% of the machine for an agent that is idle
  (state idle, not working) draws its figure in the tone of **warn** (the kit's, not amber) with the words "busy while idle" in its tooltip;
  "Left running: N" is a plain line, because a dev server left on is often wanted.
- A person who wants limits (stop a runaway agent) uses the existing Stop and Restart; nothing new acts on a figure.

## 8. Tests and gates

- Unit: the readings → words (`<1%`, GB/MB, stale muted, absent nothing); the sort and the stable order; the "rest of the machine" sum
  never below 0; names cut safely.
- e2e with `agora-fake-agent`'s readings (a node that offers `agent.resources.v1`): the Agents list figure, the pane head figure and its
  popover by keyboard, the Machines table sorted by CPU, a machine without readings unchanged.
- Docker visual: the Resources card, the popover and the table, both themes, 1440 and 390; `reachable.json` rows for the figure, the
  popover and the machines table (the AGENTS.md rule); `design/amberOnlyNeedsYou.test.ts` keeps amber off these figures.
- axe in both themes on the popover and the table.

## 9. Order of work (each step pushed on its own)

1. `net/view.ts` data + the words module + unit tests (no UI). Pushed (919989f3f).
2. The Machines per-agent table (it needs no card change). Built in a machine's page (Overview, "Resources and agents") and in the Machines place's machine row: `components/MachineAgentUse.tsx`; the name is the link (an address on a machine's page), the order is worked out again at most every 5 s, on a narrow width a row is a list item; reachable rows `machines.agents-use` and `phone.machines.agents-use`, e2e `scripts/e2e-agent-use.mjs`.
3. The pane head figure and the popover. Built: `components/AgentUse.tsx` in a pane's info row, before the usage button, and in the full-size
   agent's bar (`pages/Focus.tsx`, before its tokens), and a kit
   `Popover` (`components/kit/Popover.tsx`, agent-272's spec: non-modal, placed by `layout/placement.ts` as menus are, focus inside, Escape
   or a second press closes it back to the figure, Tab goes on past the figure). The strip came with step 4. A
   reading is stale after `STALE_MS` (two minutes, step 1), not the 60 s said in section 2. reachable rows `agent.use-figure` and
   `agent.use-breakdown`; e2e `scripts/e2e-agent-use.mjs` part 4.
4. The card fields `cpu` / `ram`, the **Agent resources** design and the default card's figure. Built: `CardFace.tsx` (`cpu`, `ram`,
   drawn in italics with when they were read once the reading is old), `cardLayouts.ts` (`footprint`), `Explorer.tsx` (the default card's
   second line, `data-agent-use-line`); words and title in `net/agentResources.ts` (`figureShortWords`, `figureTitle`, shared with the pane
   head). reachable rows `agent.list-use` and `phone.agents.list-use`; e2e `scripts/e2e-agent-use.mjs` part 5; vitest
   `components/agentUseCards.test.tsx`. The CPU strip is built (`components/CpuStrip.tsx`): the window keeps the last 30 readings of an agent's CPU with the agent (`withHistory`, dropped when it ends), the `rich` card draws them beside its activity strip on one line, and the breakdown draws them under its figures; nothing below two readings, nothing for a stale reading or an ended agent.

## 10. Questions for the readers

1. Is a **default-off** figure on the agent cards right (a person turns it on with a design), or should the pane head figure be the only
   always-on one? (Recommended: yes, default-off on cards, always-on in the pane head and Machines.) **Answered otherwise by the
   maintainer** (2026-12-20): the default card shows it too (section 3).
2. The CPU share is of the whole machine (as the machine's own gauge). A "per-CPU" reading (100% = one CPU) is what `top` shows; the
   tooltip can give both. Recommended: whole machine, with "= 1.9 CPUs" in the tooltip.
3. Should the "busy while idle" tone (section 7) be in this step, or left out until the figures are seen in use? (Recommended: left out of
   the first push.)
