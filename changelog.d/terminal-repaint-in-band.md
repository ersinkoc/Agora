- The terminal console no longer loses a row of a terminal's history when a resize asks the machine for a fresh screen: the screen
  now comes on the open stream, behind everything the machine sent before it (ADR-0100 Amendment A, t-4606). A hub and machine of
  this version are needed; with an older one the console watches the terminal again as before.
