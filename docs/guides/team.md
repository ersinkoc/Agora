# Work as a team

Let another person into your Agora. They sign in with their own browser, see only the projects you give them, and can start agents
there. You stay the owner: you add people, give projects and see everything, including an audit of who did what. The commands below
run in a terminal on **the hub's machine** (the computer you set up first); the person needs only a browser that can reach your Agora
(the same network, Tailscale, or [a way in from outside](remote-hub.md)).

Three roles: **owner** (everything, you), **member** (works in the projects given to them: starts and stops agents, types to them,
approves what their own browser signs) and **viewer** (sees the projects given to them, changes nothing).

This guide is about people. The roles of a project's agents (its leader, developers and reviewers) are another thing: see the
window's **Team** view or `agora manual team`.

## 1. Add the person

```
agora hub user add Ayla --role member
```
You see:
```
Added ayla as member. Their sign-in code: EFY2-J57V (valid for 10 minutes). Have them open the hub's address and enter it; `agora hub user login ayla` makes another.
```
`ayla` is the person's id in the commands below. `agora hub user list` shows everyone and what they may work in.

## 2. Give them a project

`agora hub user projects` lists the projects your machines report, as `MACHINE/PROJECT` and its folder:
```
blackview/demo-app    /home/you/code/demo-app
```
Give one:
```
agora hub user grant ayla blackview/demo-app
```
It prints nothing when it worked; `agora hub user list` now shows `works in blackview/demo-app`. `revoke` instead of `grant` takes it
back. A project on two machines is given per machine (`grant` once for each).

## 3. Let them sign in

Send the person your Agora's address and the sign-in code, by a channel you trust. The address is the hub's machine's address on
your network and its port, such as `https://192.168.2.111:7443/` (not `localhost`, which on their computer is their own). The hub
must listen on the network for that: [Add a machine](add-a-machine.md), step 1. For a person outside your network, see
[remote access](remote-hub.md). They open the address, accept the certificate warning after checking the fingerprint with you
(`agora hub fingerprint`), and enter the code. If a screen password is set ([remote access](remote-hub.md)), they need it too.

The code works once, for 10 minutes. `agora hub user login ayla` makes a new one.

Their window shows only the machines and projects you gave them.

## 4. Trust their browser on the machine

Before a machine starts an agent for them, it must trust their browser, as it trusts yours ([Start an agent](add-an-agent.md),
step 2). The person sees "... has to trust this browser once ..." when they choose a folder. They cannot do this step: you do, on that
machine. First see their browser's fingerprint:
```
agora node trust --from-hub
```
Their browser is listed apart, with its person:
```
Devices of other people on this hub (1), trusted only with --include-others and their fingerprints:
Chrome · Linux (web-b0f8493fef61aaee) · of ayla · registered 2026-12-03 16:58 UTC
fingerprint 777f-5056-43aa-0a31-83fe-785b
```
Answer `n` to the question (it covers only your own devices). Ask the person to read you the fingerprint their window shows in
**Settings** > **Devices and trust**. If it is the same, trust it by that fingerprint:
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
| `This hub knows no project called ... on blackview.` | Use a name `agora hub user projects` lists. A folder becomes a project once its machine reports it (start an agent there, or start Agora in it) |
| The person sees "Your role does not let you choose this folder. Ask the owner." | The folder is not in a project you gave them: grant it (step 2), or they chose another folder |
| The person's code does not work | It was used or is older than 10 minutes: `agora hub user login ayla` |
| `Nothing was trusted: these devices are not the hub owner's. ...` | Trust another person's browser only with `--include-others --yes --fingerprint FP` (step 4) |
