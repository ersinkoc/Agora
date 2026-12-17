# Desktop layout checks, 17 December 2026

First batch of t-9756. The Linux browser harness ran a local hub and node with a
shell and a fake chat agent. The project, machine, file and agent had long names.
The English and Turkish windows used Chromium and WebKit, light and dark,
at 800 × 720, 1024 × 800 and 1280 × 800. Each of the 24 combinations had
32 captures, including the ten main places and twelve Settings sections.

## Results

- The long Board title previously scrolled horizontally and hid the task count.
  It now wraps while the count stays visible. Team, Flow and Workspaces use
  the same header.
- In Start and Add a project, a long path used to push Forget past the list's
  edge. Rows now stay within the list. The label and path can still shorten.
- [The long-name regression](../../scripts/e2e-desktop-long-names.mjs)
  failed all nine checks on the previous build and passed them in both engines.
  It opens Add a project from the visible project menu, including at 800 px.
- No document or visible action extended beyond the window after the fixes.
  The narrow agent tab strip still scrolls internally. Search, Start, Add a
  project and the three Team dialogs were opened by keyboard. Tab and Shift+Tab
  stayed in the dialogs and Escape closed them. The agent rename control
  appeared on hover and accepted the new name with Enter.
- In the t-9774 follow-up, Search cut off long project names at all three
  widths. Keyboard shortened commands at 800 and 1024 px. Both now wrap
  beside their shortcuts. The long-name regression checks both languages.

This pass covers the browser window, including empty Needs you and Flow,
machine management and a changed file. Native desktop chrome, every nested
dialog, live approval requests and provider-specific loading and failure states
need separate coverage.
