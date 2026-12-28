# See your plan limits in Usage

The **Usage** place shows how much of each plan (Claude Code, Codex, Antigravity) is used, so you know which agent can still
work today. This page says what a card shows, and what happens when the same login is signed in on several machines.

## Where to look

- **Window:** open **Usage** in the navigation bar or the **Usage** tab in the right panel. On a phone, choose **More → Usage**.
- **Terminal client:** the Usage panel of `agora tui` shows the same readings.

At the top of **All plans**, **Closest to the limit** shows the online plan with the highest current percentage,
which window it applies to and when it resets. Plans without a fresh reading stay out of this summary.
**Most tokens used** compares agents by the tokens each has reported since it started, across all projects.

On a plan card, the inner ring covers five hours and the outer ring covers seven days. The bars include any other
windows the tool reports. Check the percentage and reset time beside each bar. Amber starts at 80% and red means
the limit is used up. A missing or out-of-date reading is marked separately.

## One login on several machines

A plan belongs to your login at the provider, not to a machine. If the same Claude, Codex or Antigravity login is signed in on
three of your machines, you used to see three identical cards. Now they fold into **one card** while their readings agree:

- the card says **Same account on** and names the machines;
- one line says why (**These machines report the same plan limits, so they are shown as one account.**);
- **Usage by machine** opens each machine's own reading underneath.

**What "agree" means.** Agora does not look at who you are signed in as. It does not use an email address, a token or a login file
for this fold. It compares the readings the machines already report, and only readings that can tell accounts apart count: a
reading that is fresh (taken in the last six hours) and shows something used. A plan with nothing used yet reports a window that
rolls forward with every reading, so it proves nothing and is never folded. For a window both machines report, the reset times must
be the same (within five seconds), and when the two samples were taken within two minutes of each other the percentages must be
within five points. One window that disagrees keeps the machines apart, and at least one window must agree. Every machine of a
folded card must agree with every other one on it. Nothing is remembered: when the readings stop agreeing, the card splits again.

## When the guess is wrong

- **These are one account** keeps a card folded whatever the readings say. When the readings differ right now, the card says
  **Their plan limits differ right now.** It stays folded.
- **Not the same account** keeps two machines apart, even when their readings agree. The card says **You keep this apart from**
  and names them. **Allow merging again** undoes it.
- If a folded machine stops matching, the card says **Its plan limits no longer match** and names it, and the machine shows on its
  own again.

Both choices are yours, not the machine's: they are kept for your person and follow you to your other devices.

## What folding does not change

- It only changes how Usage is drawn. No limit, route or task is changed by it.
- A machine that you put in a named group of your own is never folded a second time.
- Agent chips and the "start an agent" hint still work per machine, because an agent runs on one machine.
- A project's plan chips and routes still count machines one by one. The warning count, the status bar and the phone's plan
  fact count the folded cards.
- The terminal client folds machines whose readings agree the same way and says **Same account: these machines report the same
  limits.** under the card. It has no **These are one account** or **Not the same account** button, so only the readings decide there.
