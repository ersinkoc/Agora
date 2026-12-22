- **WrongStack keeps its own way of working with Agora after it updates itself.** The first WrongStack started after an update, or
  after one slow answer, ran as an ordinary terminal program for its whole life: `agora_work` refused, and mail was typed into it. A
  start now asks the new program first and waits up to 5 seconds for its answer, and a failed answer is asked for again (t-12549).
