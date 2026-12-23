- On Windows, plain terminals that are open but not in use cost the local service about half as much processor time: it no longer reads the
  list of all programs every 2 seconds for each of them. A
  program that starts by itself in such a terminal, with nothing typed or printed, is noticed within 10 seconds instead of 2 (t-14068).
