# Message everyone

The owner can open **Everyone** at the top of **Team chat** or choose **Message every agent…** in the command palette.
The room requires a live connection with support for messages across projects (ADR-0192). A direct link on a phone
without that access opens an explanation and leaves the composer hidden.

All three filters start at **All**. Pick one or more projects, machines and agent kinds. Agents must match one choice
in each group. **All** projects includes agents without a project. A selection stays visible when its last agent stops,
so a disappearing agent cannot change a filtered draft into a message to everyone.

The count estimates how many running agents on connected machines support messages now. A machine that can only receive
ordinary Team chat messages can still receive the text. **Tell idle agents now** starts off. Turning it on asks compatible
machines to notify idle agents under the permissions and quiet times already set there.

The room counts the bytes of the trimmed text and accepts up to 4096. The owner can request that a message be kept for offline machines
for five minutes to a day, with one hour selected initially. The count of matching offline machines is separate. Older servers can accept the message without keeping a copy for those machines. After sending,
the owner sees how many agents received a copy at send time and how many machines have a queued copy.
The previous messages in the room show the original counts. Those counts do not measure whether an agent read the message.

A retry of an unchanged draft uses its original request key and deadline as long as the room remains open.
The room keeps the draft in memory and clears the text and the notification option after a successful send.
