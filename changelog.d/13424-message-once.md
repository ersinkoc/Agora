- **A message to an agent is no longer done twice when the connection breaks at the wrong moment.** The message had arrived, but the window
  said "It did not go through. Try again.", and trying again gave it to the agent a second time. Now it says that the message may have
  arrived, and sending the same words again reaches the agent once. The first message of a ready-made agent is kept from going twice in
  the same way. It works with machines on older versions too: nothing has to be updated on them (t-13424).
