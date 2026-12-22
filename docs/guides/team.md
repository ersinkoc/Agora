# Work as a team

Let another person into your Agora. They sign in with their own browser, see only the projects you give them, and can start agents
there. You stay the owner: you add people, give projects and see everything, including an audit of who did what. The commands below
run in a terminal on **the hub's machine** (the computer you set up first); the person needs only a browser that can reach your Agora
(the same network, Tailscale, or [a way in from outside](remote-hub.md)).

Three roles: **owner** (everything, you), **member** (works in the projects given to them: starts and stops agents, types to them,
gives tasks to visible agents and approves what their own browser signs) and **viewer** (reads the projects and their boards).
The owner can add cards directly to a shared board, change its settings and accept reports.

This guide is about people. For agent roles such as leader, developer and reviewer, open **Projects**,
choose the project and select **Team**, or run `agora manual team`.

## 1. Add the person

Use the person's name in place of `Ayla`. For read-only access, use `--role viewer` and skip step 4.

```
agora hub user add Ayla --role member
```
You see:
```
Added ayla as member. Their sign-in code: EFY2-J57V (valid for 10 minutes). …
```
Copy the ID after `Added` and use it wherever the examples say `ayla`. `agora hub user list` shows team members and their projects.

## 2. Give them a project

`agora hub user projects` lists the projects your machines report, as `MACHINE/PROJECT` and its folder:
```
blackview/demo-app    /home/you/code/demo-app
```
Replace `blackview/demo-app` below with the first column of the line for the folder you want to share.
If the list is empty, [start an agent](add-an-agent.md) in that folder as the owner and run the list command again.
```
agora hub user grant ayla blackview/demo-app
```
Check for `works in blackview/demo-app` in `agora hub user list`. The command may also report whether the change reached a standby
copy. `revoke` instead of `grant` takes access back. Grant access on each machine whose copy of the project the person will work with,
using the machine and project names from `agora hub user projects`.

## 3. Let them sign in

Send the person your Agora's address and the sign-in code, by a channel you trust. The address is the hub's machine's address on
your network and its port, such as `https://192.168.2.111:7443/` (not `localhost`, which on their computer is their own). The hub
must listen on the network for that: [Add a machine](add-a-machine.md), step 1. For a person outside your network, see
[remote access](remote-hub.md).

1. Have the person open the address in their own browser. If a certificate warning appears, compare the
   certificate authority's SHA-256 fingerprint with `agora hub fingerprint` on the hub machine before continuing.
2. Enter the person's invitation in **Code**. If an approval request is already open, choose **Use a code instead**.
   **Ask the owner to approve this browser** signs the browser into the owner's account, so keep that option for
   the owner's own devices.
3. Enter the **Screen password** if asked and choose **Sign in**.

The code works once, for 10 minutes. `agora hub user login ayla` makes a new one.

Their window shows only the projects you gave them and the associated machines. To read the shared board, open **Projects**,
choose the project and select **Tasks**. A member or viewer with a grant on at
least one of the project's machines can read the shared board. A member can give tasks to agents on the machines covered by their
grants. A viewer can read cards and reports.

## 4. Trust their browser on the machine

Before a machine starts an agent for them, it must trust their browser, as it trusts yours ([Start an agent](add-an-agent.md),
step 2). When the person chooses a folder, the window asks them to share their browser's fingerprint with the machine owner.
On that machine, list the devices:
```
agora node trust --from-hub
```
Find the separate **Devices of other people** list. Check the user ID beside the browser.
```
Chrome · Linux (web-b0f8493fef61aaee) · of ayla · registered 2026-12-03 16:58 UTC
fingerprint 777f-5056-43aa-0a31-83fe-785b
```
If asked whether to trust your own devices, answer `n`. Ask the person to read you the fingerprint their window shows in
**Settings** > **Devices and trust**. If it matches, replace the example fingerprint below with theirs.
Repeat this step on each machine where they will start agents.
```
agora node trust --from-hub --include-others --yes --fingerprint 777f-5056-43aa-0a31-83fe-785b
```
You see `Trusted Chrome · Linux (web-b0f8493fef61aaee, 777f-5056-43aa-0a31-83fe-785b) on this machine.` The person chooses the folder
again and can start agents in the project you gave them.

## See who did what

`agora hub audit verify` checks that no audit row was changed, removed or slipped in since it was written, and prints the last link
(`SEQ:HEX`); keep that line, and a later `agora hub audit verify SEQ:HEX` says whether anything before it was written again. It ends
with 0 when the chain holds, 1 when it does not (it names where), 2 for a malformed `SEQ:HEX` or wrong arguments, and 3 when the hub's
database cannot be read. Rows an older Agora wrote during an update make it end with 1 too, with their ids; `--allow-unlinked` accepts
them until the hub's next start links them.
`agora hub audit export` writes every command, approval, sign-in and role change as JSON lines (one object per line, with `who`,
`action`, `node` and the outcome). `--who ayla` keeps one person's lines, `--since MS` the ones after a time.

## Change or end someone's access

- `agora hub user role ayla viewer`: change their role.
- `agora hub user revoke ayla blackview/demo-app`: take a project back.
- `agora hub user remove ayla`: remove them. On each machine that trusted their browser, `agora node untrust DEVICE_ID` (the
  `web-...` id from the list above) removes that trust too.

## If something goes wrong

| You see | Do |
| --- | --- |
| `More than one project fits demo-app. Choose one by its machine and folder ...` | Several projects have that name: give the machine and the folder as the line suggests, `agora hub user grant ayla blackview /home/you/code/demo-app` |
| `… has no project called … on blackview.` | Copy the machine and project from `agora hub user projects` (step 2) |
| The person sees "Your role does not let you choose this folder. Ask the owner." | The folder is not in a project you gave them: grant it (step 2), or they chose another folder |
| The person's code does not work | It was used or is older than 10 minutes: `agora hub user login ayla` |
| `Nothing was trusted` and a request for `--include-others` | Compare the fingerprints and use the command in step 4 |
