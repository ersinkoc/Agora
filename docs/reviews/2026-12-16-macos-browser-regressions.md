# Browser failures from the macOS 0.3.78 checklist

Task t-8743 follows the [macOS release checklist](2026-12-16-real-machine-macos.md). The Mac rerun used the 0.3.78 release
CLI and Chrome with disposable node and hub data on loopback. The two-machine test passed with the picker fix in the web bundle.

| Script | Verdict | What the rerun verified |
| --- | --- | --- |
| `e2e-node-restart` | Stale test expectation. The node withdraws its restart offer after the policy changes. | The action disappears on the online machine, its process stays up, and the same agent still answers. |
| `e2e-hub-restart` | A route fetch could still be active during browser shutdown. | Six checks pass and removing the routes before shutdown lets the script exit cleanly. |
| `e2e-start-clone` | The script compared a temporary path through `/var` with the canonical path the node returns under `/private/var`. | The canonical destination appears in the Start dialog and contains the clone. |
| `e2e-terminal-chat` | The test still expected the eligibility rule from ADR-0168. ADR-0186 adds terminal history as a source. | A kind without transcripts can open its terminal history in both the focused view and the pane. |
| `e2e-panes` | The file filter no longer has the test's hard-coded ID. | Selecting the search field by its accessible name exercises filtering, followed by the remaining pane checks. |
| `e2e-multiple-machines` | Product defect. On blur, the working-folder input can scroll its text and close the adjacent machine picker. The cwd assertion also compared a temporary path with its canonical spelling. | The original picker fails under a neighboring input's scroll event. The corrected picker stays open and both machines can be selected with a pointer. The two session addresses remain distinct. |

The picker still dismisses when its own ancestor scrolls or the viewport resizes. Its focused regression and all six updated scripts
passed on the Mac.
