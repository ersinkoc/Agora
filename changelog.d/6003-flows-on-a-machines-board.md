- The owner can set up a flow on a machine's own board from the window (the board's Flow tab), and stop it there. The machine takes the
  next task, gives it to the agent bound to each step, runs the flow's checks in that agent's folder, and shows each card's place in the
  flow, with the last note and the check's output folded on the card. A machine joins in only as its `flow` policy line allows (`give`
  or `give_and_check`; `off` by default). Flows on a project the hub shares come later (ADR-0169, t-6003).
