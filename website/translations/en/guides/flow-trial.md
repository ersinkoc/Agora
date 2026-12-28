# Your first flow, step by step

Use a single card to try the **Build, test, review** template safely. A **flow** takes a card from **To do**, gives it to a developer agent, runs the tests, hands it to a reviewer and waits for your approval. The “First trial” section in `docs/reviews/2026-12-13-flow-dogfood.md` explains what was tried and why.

Select your project under **Projects**. On the **Team** tab, assign two different running agents to **Developer** and **Reviewer**. This template waits for your decision after the review. If review is off on the shared board, select **Turn on review** in **Project settings** and confirm the change.

The check runs on the machine of the agent holding the card at that moment. This template checks the work before handing it to the reviewer. The developer’s machine therefore needs **Receive tasks and run checks** (`give_and_check`). If the reviewer is on a different machine, **Receive tasks** (`give`) is enough there.

Select the machine under **Machines**. Check **Permissions → Flow permission**. In the desktop app on that machine, select **Change permission…** and then **Save permission** in the local window. In a browser or another machine’s panel, run the terminal command shown on the machine you want to configure. If the command is missing in an older version, edit the local policy file shown in that panel. See the [flow permission guide](flow-permission.md).

## Ten steps

1. **Prepare a single trial card.** On the **Tasks** tab, use **Add task** to create a small documentation-only task. Open it, type `flow` on a line of its own under **Labels** and choose **Save changes**. Give no other card the `flow` label. Leave the card out of **To do** for now.
2. **Open the flow page.** Go to **Flow** in the same project. An empty page says “No flows yet”.
3. Use a wide window for setup. On a phone you can watch and stop the flow. Choose **Set up a flow…**. The setup window preselects **Build, test, review**. Only the project owner using a window with a device key sees it.
4. Click the first row in **Steps**. **Which cards** should contain `flow`. The note underneath should say that only cards with this label in To do will be taken. An empty field shows a red warning that every card will be taken. **Do not start** in that case. Type `flow` and press Enter. Check the command in the fourth row too. The template runs `cargo test`. If your project uses a different command, open that row, change the command and press Enter.
5. Under **Limits**, **Tasks** defaults to 3. For a safer trial set it to 1. **Duration** defaults to 4 hours. Choose 1 or 2 hours for this trial.
6. Under **Who does what**, make sure both the developer and the reviewer are running. If either is marked “not running”, choose **Start** or **Choose another**. **Start flow** stays disabled until both are running. The agent doing the work cannot review its own work.
7. **Agents that run without asking.** If the red warning says that giving work to this agent will be refused because it runs without asking, choose a different agent or explicitly check **Allow giving tasks to agents that run without asking** at the bottom of the window. Only enable this for an agent you trust. When unchecked, the flow skips these agents and the assignment is refused.
8. Select **Start flow**. The **Sign and start flow “lead-dev-review”?** window has not started anything yet. Check **Task intake** for “Step 1: To do, labelled ‘flow’”. If you see “all labels” or a red warning, choose **Cancel**. Check the task count, agents and permission checkbox. If everything matches, choose **Sign and start**.
9. **Now move the card to To do** and watch the Flow page. **Tasks in the flow** shows the step and the agent holding the card. The card moves to **Review** when the developer submits a report. Tests and review may still be running. When tests pass, the flow gives the reviewer a separate task. Wait for **Waiting for your review**. Read the test result and the reviewer’s report. Accept the card if the work looks right.
10. **To stop**, select **Stop flow** on the Flow page or **Stop** in the flow bar above the board, then confirm. The active check stops. Tasks that have yet to reach an agent are taken back. Agents keep work they already received. For a problem with one card, use **Stop for this task**. Stop whenever you are unsure. You can set up the flow again. If you stopped just one card, move it back to To do for the flow to take again.

## Troubleshooting

- **An unexpected card was taken.** Stop the flow immediately. Cards it took may have moved to Blocked. Correct their labels and columns manually.
- **An action was refused**, such as giving a task. Check the permission box in step 7 and the machine’s flow permission. Changes should be announced within a few seconds. Report the machine if that does not happen.
- **Nothing happens.** Confirm the card is in **To do** with the `flow` label, both agents are running, and the flow is **Running**.
- **A running agent does not take the card.** The flow skips agents known to have reached a plan limit. Look for another agent that can do the same work.
- **The flow paused.** Read **Reason for pausing** first. If the check result was lost, restarting the same flow runs it again. Inspect the files first.
- **The flow blocked the card.** Fix the issue and select **Return to flow** on the card. It returns to **To do**. Changing the label alone is insufficient.
- **To change the duration**, restart the same flow with a new end time. The new time applies to waiting tasks and the running check. A stopped check cannot continue from where it stopped.
