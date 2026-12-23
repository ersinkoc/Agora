- An agent that waits for messages gets one at once instead of after up to a tenth of a second, and waiting costs far less processor
  time: 0.1% of one core instead of 0.9% for 40 waiting agents in our Linux tests (t-13368).
