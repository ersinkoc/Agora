- On Windows, a machine whose hub runs on the same machine is back within about 3 s of a hub restart, not 20-25 s: the machine's
  own addresses, which the hub's name leads to, are tried at once and each given up after half a second (t-3387).
