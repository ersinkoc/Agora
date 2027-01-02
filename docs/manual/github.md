# GitHub in Projects

Open **Projects**, choose a project and select **GitHub**. The tab lists open pull requests and
issues, links to them on GitHub, and shows drafts, check results and the last successful check.
A count with `+` means more results exist in that list. When GitHub or the tracking machine is
unreachable, the last successful result remains visible with its status. A project owner or member
with access to the tracking machine can select **Check now**. The machine coalesces requests and
honors GitHub's rate limit. The regular check runs every five minutes with the window closed.
If the tab cannot read the project while your Agora is connected, choose **Try again** to load it again.

When the project has a shared task board, its owner can choose **Add to task board** on a pull
request or issue. This opens the **Tasks** tab and creates a Backlog task linked to the item.
Choose **Give to an agent** on its card to assign the investigation. A second request for the same
item reuses its active task. An agent can include a typed action proposal in its investigation
report. Select **Refresh drafts** in the **GitHub** tab to see new proposals while the window
is open. The draft identifies the investigation task that supplied it.

Choose **Draft action** on an open pull request or issue to save an action in the project. Open the
project's **GitHub** tab to see or discard its drafts. Only the hub owner can see these drafts.
Saving a draft stores its text on the hub and sends no operation to GitHub.
Adding investigations, saving drafts and discarding them share a limit of 10 requests per minute
per person.

Select **Review action** on a draft to check the item on GitHub through the connected machine.
The preview shows the machine, GitHub App, exact comment and current PR commit or issue state and
update time. The machine keeps the preparation for five minutes. Reviewing a draft also uses the
shared request limit. When the hub and the machine both support it, a comment or review ends with
one more line, shown under the text as **Agora adds this line, hidden on GitHub, so it can find
what it sent**: an HTML comment naming only this action. It is signed and sent with the text.

To enable **Approve and send to GitHub**, set `allow_actions = true` on the binding and allow the
GitHub App to write the corresponding **Issues** or **Pull requests** permission. The browser
signs the action with its trusted device key. The machine checks the exact decision, current
binding and current item revision before sending it. The **Recent actions** list reads receipts
from the machine, including unconfirmed attempts. An unconfirmed attempt blocks another action
for that item. For an unconfirmed attempt, choose **Check on GitHub**: a close or reopen is
resolved when the machine observes the requested issue state, and a comment or review when exactly
one entry on the item is the App's with the signed text (and, with the hidden line, only its own
action's), so two attempts with the same words are told apart. Choose **Draft reopening a closed issue** and enter its
number to prepare a reopen request. The machine verifies the issue is closed during preparation.
The node prunes expired
prepared text periodically.
The machine keeps up to 1,024 delivery attempts, in at most 512 KiB. A delivered attempt goes after 30 days, and
the oldest delivered ones go sooner when the journal is full. An attempt whose outcome is unknown is never dropped by itself: it is
what prevents a repeated send. Further sends are refused only when the journal is full of those.

## Read with the machine's own GitHub login

A machine that has the GitHub CLI (`gh`) logged in can read a project's open pull requests and issues
with that login, read only, with no GitHub App. In the project's folder on that machine run:

```
agora wing github connect
```

The machine reads the folder's `origin` (a github.com remote), asks GitHub for that repository with
its `gh` login, and binds the project to GitHub's numeric repository id, which it follows across
renames. Everyone who can read the project sees the titles, also those of a private repository.
`agora wing github disconnect` removes the binding; a GitHub App binding is never touched. A project
with an App binding on that machine reads through the App already. The machine reads its `gh` token
only for a check and signs in to GitHub with it to read. It does not save the token or send it to the hub, and it asks
GitHub for nothing but reads. Set
`github.gh_read = "off"` in the machine's policy file to turn this off; `agora doctor` shows the value.

## Connect a repository

1. Choose one machine that has a folder for the project. In **Projects → Workspaces** copy the
   project identity. The machine will use its own GitHub credential.
2. Install a GitHub App on the target repository. Give it repository **Issues**, **Pull requests**,
   **Checks** and **Commit statuses** read permission. Note the app ID, installation ID and the
   repository's numeric ID. Use a GitHub App that is allowed to see the selected repository only.
3. In the tracking machine's node data directory, put the app's private key in `github-APP_ID.pem`
   with access limited to the node's user (`0600` on Unix or an owner-only ACL on Windows). On Unix, `agora doctor`
   flags configured keys readable by the file’s group or other users. Add a binding to `github.toml` in that directory. The
   example below shows the fields.

4. Restart the node. Its first check appears in the project's GitHub tab. Other users who can
   read this project on that machine can also read the bound repository's PR and issue titles,
   including those of a private repository. Review those grants before adding the binding.

The configured machine holds the app key and short-lived read tokens locally. The hub stores
bounded summaries in its event history, including titles for private repositories. Removing the
binding and restarting the node removes the current project feed. Earlier reports remain in the
hub database and its backups. Before
moving tracking to a different machine, remove the old binding and let that node reconnect so the
hub sees the change.

GitHub App installation authentication is documented at
https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/authenticating-as-a-github-app-installation.

## When a sent action's outcome is unknown

The machine writes down each signed action before it asks GitHub, and keeps the record. When GitHub's answer is lost (the connection
dropped mid-request), the outcome is unknown, and the machine refuses further actions on that issue or pull request
(`unknown_previous_attempt`) so nothing is sent twice. For an issue closed or reopened, the window's check looks at GitHub and settles
it. For a comment or a review, look on GitHub yourself; then, on the bound machine with its node stopped (`agora down`), run
`agora wing github forget ACTION` with the action's id the window shows. Only an attempt whose outcome is unknown can be forgotten.
Delivered records are kept 30 days, so the same draft is not sent twice meanwhile.

## Example

Replace the project identity and numeric IDs with the values for your binding.

```toml
[[bindings]]
project_id = "id:your-project-id"
repository_id = 12345678
app_id = 234567
installation_id = 345678
```

## Receive GitHub App webhooks

On the machine that tracks the repository, put `webhook_port = 9737` and
`webhook_host = "hooks.example.com"` at the top of `github.toml`. Set `webhook = true` in each
binding that should accept deliveries. Store a random secret of at least 32 printable ASCII
characters in the node's data directory as `github-webhook-APP_ID.secret`. Give the file
owner-only access. The secret is separate from the GitHub App private key.

Point the App's webhook URL at `https://hooks.example.com/github/webhook/APP_ID` and use the same
secret in GitHub App settings. Subscribe to pull request, issue and push events. Terminate HTTPS
on the tracking machine's reverse proxy, forward this path to `127.0.0.1:9737`, and pass the
configured Host, GitHub headers and original request bytes with a Content-Length. The node accepts
a body up to 1 MiB. Buffer request bodies at the proxy before forwarding them, for example with
nginx `proxy_request_buffering on;`. Slow bodies can keep all four node workers busy and delay
deliveries waiting in the kernel backlog. Keep the loopback port private. Restart the node after
changing opt-in settings or rotating the secret. The setting is described in nginx's proxy module
documentation (`proxy_request_buffering`).

The node acknowledges a verified delivery once its receipt is saved. Its private inbox retains
up to 2,048 receipts and keeps forwarded receipts for 30 days to recognize retries. If delivery
fails, GitHub's delivery log can be used to send it again. The periodic GitHub check maintains the
current lists even when a delivery is missed. After upgrading to the slot journal, the node
archives the old snapshot as `github-webhook-inbox.json.migrated`. Downgrading the receiver
is unsupported. If an older binary recreates the old journal, the upgraded receiver refuses
to start so both copies are preserved. A damaged slot sequence also disables webhook intake
and leaves the journal files in place.

The project's **Recent GitHub deliveries** section shows verified item activity and confirmed
pushes. Each confirmed push names the full ref and exact object GitHub reported. Office's
local Git history stays separate and shows the commits found in the selected workspace.

## Announce local commits sooner

Set `local_post_commit = true` at the top of the node's `github.toml` and restart the node. In
a workspace where you want early checks, add the following to its executable `post-commit` hook.
Keep any hook commands already in use.

```sh
agora wing github post-commit
```

Use the same `--data` folder as the node if it runs with a custom one. The node coalesces
rapid signals and checks its watched workspaces through the existing Git watcher. It reads the current HEAD itself. The command carries no ref or object ID and sends
nothing to GitHub. Confirmed pushes still come from GitHub delivery evidence.
