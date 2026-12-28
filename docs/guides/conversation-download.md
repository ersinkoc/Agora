# Save a conversation as a Markdown file

You can save an agent's conversation as a single Markdown file, to keep it, search it or share it with someone who is not in your
Agora.

## How

1. Open the agent's conversation and choose **History** (the clock button in the conversation's top bar).
2. Choose **Download as Markdown**. The button appears once the history has been read and is not empty. It says **Preparing download…** while the pages are read.
3. Your browser saves `conversation.md`.

For a terminal agent's earlier conversation, open **Earlier saved session** and use **Download as Markdown** there. Closing the
dialog while it is preparing cancels the download. If a page cannot be read, or an earlier saved session changes while it is read,
no file is made and the window says **Could not download this conversation. Reopen the history and try again.**

## What is in the file

- One section for each saved entry, oldest first: **You**, **Agent**, tool calls, plans (with ticked or unticked steps),
  **Thinking**, **Permission request**, **Changes** and **Notice**. Notices are in your window's language and plans are formatted.
- Each entry is shown in a fenced block, so a tool result that contains a heading or a link stays text.

## Save a picture separately

Open a picture you sent in the conversation. Use the arrows to find the picture you want in that message.
Choose **Save image** to download it. If only the preview remains, the button is not shown.

## What is not in it

- **Only saved entries are included.** Unsent drafts and live-only text are not. The file is built from the saved pages the
  machine sends, which can reach back further than what History has loaded on screen, and can include the saved part of a turn that
  is still going on.
- **Review the file before you share it.** The machine hides known secret values as it does in the live conversation. Other
  sensitive text can remain.
- You can only save a conversation of an agent you are allowed to see. A member sees only what their access shows them.
- Nothing is uploaded: your browser builds the file.

## How long a file can be

A file holds at most the latest **4,000 entries** or **4 MiB** of text, whichever comes first. A longer conversation is cut at
the start, and the top of the file says **The earliest part of this conversation is not in this file.**
