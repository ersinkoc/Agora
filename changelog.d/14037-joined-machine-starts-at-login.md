- A machine you add to your Agora came back after a restart only once someone ran `agora` there. Its first `agora` now asks
  `Start Agora when you log in? [Y/n]`, as the first machine's does. Machines added earlier are not asked: `agora status` and
  `agora doctor` say when no login service is set up, and `agora service install` sets one up (F519301, ADR-0062).
