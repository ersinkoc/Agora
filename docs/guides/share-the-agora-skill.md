# Teach your agents to work together

Agora ships a skill, `agora-mesh`, that teaches a coding agent how to work with the others in a project: see who is there, hold files
before editing, take and report tasks on the board, hand work over, send messages, and stop for you when a decision is yours. Its text
is [`docs/skills/agora-mesh/SKILL.md`](../skills/agora-mesh/SKILL.md), checked against the release it names.

You share it once, from the window, and every agent of a kind that loads skills gets it when it starts. You need to be your Agora's
owner, in a browser that is one of your devices ([Start an agent](add-an-agent.md), step 2).

## 1. Share it

In the window, open **Settings** (at the bottom of the bar on the left), then **Shared with agents**. While the guide is not shared, the card
offers **Share the Agora guide**: one click signs and shares the text this release ships, for every project. A project's **Team** tab
offers the same button, and says whether that project's agents get the guide.

The skill appears in the list as `agora-mesh`. An agent gets it at its **next start**: agents already running do not. Under the skill,
the list says on which machine it was refused and why; "No machine refused it" means every machine took it.

After you update Agora, the card says the guide shared here is not this release's text and offers **Update the Agora guide**, which
shares the new text for the same projects. To stop sharing it, remove it; agents already running keep it until they stop.

## 2. Or share it by hand

To share the text of another release, or for one project only, choose **Add** in **Shared with agents**, and copy the skill from
[`docs/skills/agora-mesh/SKILL.md`](../skills/agora-mesh/SKILL.md) for the release you run:

1. **Name**: `agora-mesh`.
2. **What it is**: **A skill**.
3. **When to use it**: the description from the header (between the two `---` lines), without its quotes.
4. **Instructions**: everything below the header.
5. **For**: the project whose agents should get it, or **Every project**.
6. Choose **Sign and share**.

## 3. Which agents get it

| Agent | Gets the skill at its start |
| --- | --- |
| Claude Code | Yes (the node gives it as a plugin folder) |
| OpenCode (chat) | Yes (the node gives it in the agent's configuration folder) |
| Codex, WrongStack, Antigravity (terminal and chat) | Not yet |

For an agent of a kind that does not load shared skills, put the same instructions in the project's own instruction file yourself,
the file that agent reads in the project folder (for Codex, `AGENTS.md`). Agora does not write that file for you. Keep the text the
same as the release you run, and update it when you update Agora.

## 4. Check that an agent has it

Start an agent of a kind that loads skills in the project, and ask it in its terminal or chat:

```
Which Agora skill do you have, and what do you call first when you start?
```

It should name `agora-mesh` and say `workspace_status`. You can also ask it to list its Agora tools.

## When something goes wrong

| What you see | What to do |
| --- | --- |
| **Shared with agents** has no **Add** or **Share the Agora guide** | This browser has no device key: open Settings in your own browser |
| "Only the owner shares servers with agents." | Sharing is for your Agora's owner: ask the owner to share it |
| "A name uses lowercase letters, digits and dashes, up to 64." | Type the name `agora-mesh` exactly |
| "Say in one line, up to 512 bytes, when an agent should use it." | Paste the description on one line, without the quotes |
| "It holds a character that does not show on screen or turns the text around." | Type that part again instead of pasting it |
| A machine refused it: "this machine does not trust the device that published it" | On that machine, trust your browser (`agora node trust --from-hub`), then start the agent again |
| The agent does not know the skill | It started before you shared it, or its kind does not load skills (step 3): start it again, or use the project's instruction file |

The full reference for the tools the skill names is `agora manual mesh` and `agora manual board`.
