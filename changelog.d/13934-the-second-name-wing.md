- The program has a second name, `wing`: `wing run` is `agora wing run`, and `agora node …` keeps working. The installers and
  `agora update` put it beside `agora` where no other program has that name. The update to this version is done by the earlier program,
  which does not know `wing` yet: run the installer again to get it at once, or the next `agora update` you type in a terminal makes it.
  The installers make it only beside this version or a newer one. (ADR-0188)
