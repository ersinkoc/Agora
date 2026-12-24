# Project counts in ten container runs

On 24 December 2026 the last ten completed visual runs on blackview met the stopping condition for t-13301 and t-12960.
Each compared 28 distinct screens with its checkout’s baselines. All 280 comparisons reported zero pixels different.
The checks, waits and baselines are unchanged by this review.

## What was checked

On 22 December the dark desktop card theme differed by 28,552 pixels in the project list. Its saved HTML lacked the folded
count on the login project. The light desktop plugin view once timed out waiting for that count. The dark plugin view also
timed out in CI run 51255152750 on 23 December. Since 604cf63e6 (t-13658) the header measures again when its counts grow
even if its own width stays the same. The original cause remains unconfirmed.

Each export’s [visual check](../../scripts/visual-regression.mjs) waited for the folded count on `demo-login` in both views.
For each log the check below used only the container output, from the Chrome version to successful completion.
It required 28 distinct successful comparisons including `cards-theme-desktop-dark`, `plugin-desktop-light` and
`plugin-desktop-dark`, and no errors or timeouts. All used Chrome for Testing 156.0.8078.4 with the same
[container definition](../../scripts/visual/Dockerfile) (SHA-256 prefix `602c911d5768`).

| Run log time (EET) | Change under test | Local log SHA-256 prefix |
| --- | --- | --- |
| 21:05 | Round 6 | bad9b3856409 |
| 21:10 | Corners, ring and icon | 543d84c8d93e |
| 21:28 | Touch target for Try again | 16a8de133321 |
| 21:37 | Flow setup after font loading | a48d7dfc78e6 |
| 21:51 | Round 7 | caa6d39784ef |
| 22:08 | Interrupted agent explanations | 13a4d0890b0e |
| 22:28 | Ended terminal output | d9229f2fdccd |
| 22:53 | Round 8 | 8b97c849aa8a |
| 23:01 | Device removal | ea8748ea3acd |
| 23:09 | Phone group labels | 284f7e2f644f |

The 21:10 log also contains a later, separate icon inspection that matched multiple circles. The container comparison
had already passed. If a folded count fails again, capture the row, the font state and the counts’ width before changing a wait.
