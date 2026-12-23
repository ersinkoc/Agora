# Guides

Short, step-by-step guides for people new to Agora, in the order you will need them. On Windows, start with
[PowerShell paths](install.md#find-your-settings-in-powershell). The server setup in the remote access guide assumes Linux.

1. [Install Agora and open it](install.md): from nothing to the window, on one machine.
2. [Start an agent](add-an-agent.md): choose a folder and an agent, and trust your browser once.
3. [Add a machine](add-a-machine.md): connect a second computer to the same Agora.
4. [The task board](board.md): see, give and follow tasks that agents create.
5. [Work as a team](team.md): add a person, give them a project and let them in.
6. [Reach your Agora from a phone or another city](remote-hub.md): a server, Tailscale, a public address or a tunnel.
7. [Teach your agents to work together](share-the-agora-skill.md): share the `agora-mesh` skill with a project's agents.
8. [Your first flow, in Turkish](flow-trial-tr.md): set up one flow of a developer and a reviewer and try it on a single card.
9. [Let a machine take part in a flow](flow-permission.md): the machine's own **Flow permission**, and two machines with the same name.
10. [Back up and manage your hub](hub-operations.md): restore a backup, move the database or recover from an export.
    [Türkçe rehber](hub-operations-tr.md).
11. [See your plan limits in Usage](usage-plan-limits.md): what a card shows, and one login on several machines.
12. [Save a conversation as a Markdown file](conversation-download.md): History, what is in the file and how long it can be.
13. [Tell your machines and projects apart by colour](frame-colours.md): choose a frame colour and keep it on your devices.
14. [Keep confined agents running through a restart or update](keep-confined-agents-running.md): which agents stay running on each system.
15. [WrongStack and Agora](wrongstack.md): how WrongStack reports, takes mail and is woken without a model, its mesh tools, resume
    and auto-approve, and what is still open.

Looking for builds and tests that agents submit to the machine? [Heavy jobs](../manual/mesh.md#heavy-jobs-the-owners-switch)
are off by default, including on Windows. The owner enables them in the local policy and restarts the local service.
For web panels, see [Plugins](../manual/plugins.md).

The guides follow the current release. The full reference for each subject is in [Get started](../getting-started.md),
[the board manual](../manual/board.md) and `agora manual` (it prints the topics an agent needs).

In the guides, **your Agora** is what the window calls the whole thing: the hub (the program that every machine connects to) and
your machines. Commands that print "hub" mean the same.
