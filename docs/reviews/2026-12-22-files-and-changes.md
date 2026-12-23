# Files and Changes against git and the disk (t-13509)

Date: 2026-12-22, agent-36, macOS 27.2 (Apple M4), git 2.56. A real hub and node, a browser window (Chromium and WebKit) and a phone's
width. For each folder the check asked git and the disk what had changed, then read every line that Changes drew and compared it: old
side, new side, line numbers, signs and counts. Files was compared with the bytes on the disk.

**Folders tried:** 38 kinds of names and files (spaces, quotes, Turkish, emoji, CR LF, no last line end, renames, modes, links, binary, a file
that became a link, new and empty files), large ones (50,000 lines, one line of 1 MB, a new file of 600 KB), 580 changed files, a conflict,
a detached HEAD, no commit yet, `diff.mnemonicPrefix`, `diff.noprefix`, renames switched off, copies, a submodule, a file nobody may read.

## Found and fixed

| | What a person saw | Now |
| --- | --- | --- |
| F518750 | With `diff.mnemonicPrefix` or `diff.noprefix` set, names and renames came out wrong. | The person's git settings do not change what is read. |
| F518751 | The count on the button was not the number of files in the list. | Both count the same files. |
| F518752 | "Read only this file" gave nothing for a new file over 64 KiB. | It is read alone up to the limit. |
| F518753 | A file that became a link was listed twice, and one half could not be opened. | One entry with both sides. |
| F518754 | "Read only this file" did nothing when the file alone was too large. | It says so. |
| F518755 | A new empty file: "Only the name or the permissions changed". | "This new file is empty." |
| F518756 | An agent wrote to the file open in Files: the old text stayed, with the new change marks beside the wrong lines. Choosing it again did not help. | Text, marks and open folders follow. |
| F518757 | One changed file that the machine cannot open hid **all** changes, every mark in Files and the count. | The others are shown; that one is listed with the reason. |
| F518758 | A link out of the folder, a dead link and a deleted file all said "it may be too large". | Each says its own reason. |
| F518759 | Changes showed old changes with no sign of it. | A line says so and offers to read again; the page does not change under the reader. |
| F518760 | The name filter stopped at 500 files without a word. | It says how many there are. |
| F518761 | "Could not read the changes" stayed after the machine was back. | The page reads again by itself. |

## Right as it was

Every line of the other folders, in both engines; secret files named and never shown; search in a file (Turkish letters, signs that mean
something in a pattern, the match scrolled into view); copying a whole file, byte for byte, CR LF kept; a folder of 6,100 files (listed in
0.8 s); the text staying in place while the machine is away; the phone's Files and Changes, with nothing wider than the screen.

## Left

- A Latin-1 text file: Files says "not text".
- Files sorts `File10` before `File2`; the File manager does the opposite.
- Going from Files to Changes and back in one pane closes the open files.
- A changed file that already counted as changed is read again when the agent's state moves, not while it is still at work.
- Not tried by hand: Windows and Linux machines (the tests of the changes ran there too), a person with view rights only, a file changed during the read itself, links from a chat or a
  terminal into a file.
