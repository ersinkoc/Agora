- **A flow takes only cards in To do.** That is what the page says before you set a flow up, but a flow also took cards from the
  Backlog, and it went by priority even where you had put the cards in your own order. Now it leaves the Backlog alone and follows
  the order the board shows. If you run a flow on cards that agents add, move those cards to To do: an agent's new card starts in the
  Backlog. A flow that runs when you update stands still until there are cards in To do.
- **A flow on a shared board no longer stops at the first machine that says no.** If the machine of one agent refuses a task, or
  cannot take it yet, the flow asks the next agent with the same role. It waits for you only when all of them have refused.
- **A flow no longer waits forever.** The result of a check is not lost when the hub's disk is full for a moment. After a restart of
  the hub, a card whose check was cut off says so. You cannot turn Review off while a flow needs it. A flow that has used up its tasks
  can be stopped. A flow whose device you removed stops, instead of standing there as enabled and doing nothing.
- **A step that moves a card to Doing no longer takes the card away from its agent.** Such a flow is refused when you set it up, as it
  already was for a project on one machine.
- When a standby machine takes over as the hub, a flow no longer gives a task twice that was given in the last seconds before.
