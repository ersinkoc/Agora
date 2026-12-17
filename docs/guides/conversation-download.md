# Save a conversation as a Markdown file

You can save an agent's conversation as a single Markdown file, to keep it, search it or share it with someone who is not in your
Agora.

## How

1. Open the agent's conversation and choose **History** (the clock button in the conversation's top bar).
2. Choose **Download as Markdown**. The button says **Preparing download…** while the pages are read.
3. Your browser saves `conversation.md`.

For a terminal agent's earlier conversation, open **Earlier saved session** and use **Download as Markdown** there. Closing the
dialog while it is preparing cancels the download. If a page cannot be read, or the saved conversation changes while it is read,
no file is made and the window says **Could not download this conversation. Reopen the history and try again.**

## What is in the file

- One section for each entry, oldest first: **You**, **Agent**, tool calls, plans (with ticked or unticked steps), **Thinking**,
  **Permission request**, **Changes** and **Notice**.
- Every entry's text is kept as written, in a fenced block, so a tool result that contains a heading or a link stays text.

## What is not in it

- The file is built from the same saved pages the window already shows you, which the machine has already cleaned of secrets as
  it does for the live conversation. Nothing is added from the editor, from drafts you have not sent or from what an agent is
  still typing.
- You can only save a conversation of an agent you are allowed to see. A member sees the same as History shows them.
- Nothing is uploaded: your browser builds the file.

## How long a file can be

A file holds at most the latest **4,000 entries** or **4 MiB** of text, whichever comes first. A longer conversation is cut at
the start, and the top of the file says **The earliest part of this conversation is not in this file.**
