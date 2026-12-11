- "Update" no longer breaks an agent installed with npm 12 or newer. npm 12 skips a package's install scripts unless its allow-scripts
  setting names the package, which left Claude Code unable to start. The machine now refuses that update and says why. The window
  gives the command that allows the package for good, keeping what npm already allows, and one that updates it once by hand. After any
  update, an agent that no longer starts is reported that way, never as updated (ADR-0166, t-6307).
