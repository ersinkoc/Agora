# Usage, the activity log, history and search say what really happened (t-13705)

2026-12-23, agent-313 (blackview). The question: do Usage, the activity log, an agent's history and the window's searches say the same as
what was fed in, and say it when something is cut, not kept or unknown? Each fault below was shown twice on unchanged main with a proof
(a control first, then the fault), fixed with the smallest change and a test that failed before the fix. Only scratch homes, a fake hub
in the web tests and `agora-fake-agent` were used; no real account, no real record. **Run** means a test or a run in this round showed it;
**read** means the code was read and not run.

## What was checked

| Place | What was fed in | What it said | How |
|---|---|---|---|
| Usage, an agent's tokens | a kept terminal agent's usage file, the node restarted between two writes | counted the whole file again after the restart: 11 and 15 tokens for 8 and 11 (F519060); now 8 and 11, also over two restarts in a row, a file shorter than before and a session known only later | run |
| Usage, a known day (`usageKnownDay.test.ts`) | two machines on one plan account and one on another; a plan at 84 %; a five-hour window that resets at midnight; a usage report resent at a position the window holds; a turn reported in two parts; an agent that reported nothing | before midnight: one card for the account's two machines, one for the other, one plan near its limit. After: no old percentage for the reset window, the cards separate, the machine with no fresh window says unknown (not 0), no warning. Tokens 2000 / 600 / 0, total 2600, the resent report counted once. All as fed in | run |
| Usage, an offline machine's plan | the same plans with no machine online | no warning: an offline plan's reading may be old (`planOffline`) | run |
| Usage, a resent run of events at the hub | a node sends a run again after a lost acknowledgement | stored and counted once (`event_run_tests.rs`, existing) | run |
| Usage, a project's head | a chosen project whose agents reported no tokens | "0 tokens" (F519061); now the row's own words for none | run |
| Activity, the Person filter | a person whose id has letters beyond ASCII (`ayşe-k`, as Users makes it for "Ayşe K.") | everyone's rows (F519062); now only that person's | run |
| Activity, the newest rows | 600 entries | the newest 500, nothing said about the other 100 (F519063); now it says older entries are left out | run |
| Activity, a decision a machine reported | a device id with a right-to-left override (`web-\u202eowner\u202c`) | drawn as it came, so it could rearrange the row (F519066); now with its hidden characters made visible, as the agent and machine of a row | run |
| Activity, an export | — | Activity has no export; nothing to compare | read |
| Activity, a very long name | a long person, agent or machine name | every part of a row wraps (`wrap-anywhere`); the narrow parts are bounded (`max-w-24`) | read |
| Activity, a person with no rows | a filter for a person with no entries while the trail has some | "Nothing has happened yet." (F519064); now "No entries under “id”" | run |
| An agent's History (conversation) | no message loaded | "No matching messages" with nothing searched (F519065); now "Nothing said yet." | run |
| An agent's History (conversation) | a search that finds nothing | "No matching messages" | run |
| A closed agent's kept terminal lines | a replay up to the node's cap | the node keeps a replay under 512 KiB (`history.rs`, tested), under the window's own cap; the view says earlier output may be missing; a machine that is away is said by name and asked again once it is back | read |
| Searches in the window | text with Turkish i's and accents | one fold for every search (`searchFold.ts`, fixed before as F518950) | read |

## Faults

| | What happened | Now |
|---|---|---|
| F519060 (High) | A kept terminal agent's usage was counted again from the start of its file after its node restarted (an update, `agora down`, a crash), on the next line the tool wrote. | The node keeps how far it read each file (`data/usage-read.json`) and goes on from there. On main (d8628f5f3). |
| F519061 (Low) | A chosen project with no reported tokens said "0 tokens". | It says none were reported. On main (b551d4f2c). |
| F519062 (Medium) | The Activity log's Person filter showed everyone for a person whose id has letters beyond ASCII; the hub refused such a filter. | The window and the hub take every id Users can make. On main (0901a685a). |
| F519063 (Low) | Only the newest 500 entries are shown, and nothing said that older ones were left out. | It says so. On main (86523b68d). |
| F519064 (Low) | A person with no entries got "Nothing has happened yet." while the log had entries. | It says there are no entries under that person. On main (704d0708a). |
| F519065 (Low) | An agent's History with no messages said "No matching messages" before anything was searched. | It says "Nothing said yet." only when the conversation is loaded from its beginning, else that no messages are loaded there yet. With 0.3.98. |
| F519066 (Low) | Activity drew a device, agent or machine name a machine supplied with its hidden and bidi characters, while every other shown text cleans them. | They are made visible. With 0.3.98. |

## Seen, not a fault

- **One account on two machines falls apart into two cards right after a reset.** The known day shows it: when the shared window
  resets, neither machine has a fresh reading that says they are one account, so the card separates until both report again, and it
  comes back then. That is the rule (nothing proves one account), but a person sees a card appear and vanish at each reset. A safer
  ground than none: a fold made by readings stays for one window's length after the reset while no reading contradicts it. The fold
  needed strong evidence to form (the same reset instant within 5 s, close percentages, samples two minutes apart), so a coincidence
  is unlikely, and a reading that disagrees still splits it at once. In follow-ups.


- **Usage in a browser:** the known day ran through the window's own code, not on a screen; the "resets in" words and the cards'
  look were not compared with pictures.
- **Activity log:** each kind of entry once in order, and the Turkish words in a real browser.
- **History and search:** a closed agent's terminal on a machine that goes away while the view is open (read only), and the searches of
  the palette, the board, Settings and chat in a real browser with a machine away.
- **Two windows and the hub away:** two windows at once, the hub away and back, a late answer after the filter changed, light and dark,
  narrow, Turkish and English. Earlier rounds cover parts of this (`2026-12-22-two-windows.md`); this round did not run it.
