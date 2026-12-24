# Turkish on Windows in folders with spaces and long names (t-14146)

WHITE, Windows build 26300, 2026-12-24. The baseline was a debug build of `b9c9c967b`.
All profiles, projects, manifests and services belonged to the test. The services listened only on loopback.
No system setting was changed. The test used the text `Iğdır İstanbul Şişli ığüşİç`.

## Console, redirection and pipelines

Two fresh runs of each row used Windows pseudoconsoles with a 412-character profile and a
411-character `AGORA_HOME`. The driver selected the code page **before** starting the shell.
Changing it afterwards can leave the shell's cached console encoding unchanged.
The screen check compared text in the terminal stream, not the glyphs of a particular font.
The file checks compared decoded text with the original UTF-8 bytes from `agora status`, ignoring line endings.
The PowerShell pipeline ended in `Set-Content -Encoding utf8`. The cmd pipeline used `findstr /r "."`.

| Shell | Code page | Screen | `> out.txt` | Pipe |
| --- | --- | --- | --- | --- |
| Windows PowerShell 5.1 | 857, 1254 | correct | wrong letters | wrong letters |
| PowerShell 7.7.1 | 857, 1254 | correct | correct | wrong letters |
| Both PowerShell versions | 65001 | correct | correct | correct |
| cmd.exe | 857, 1254, 65001 | correct | correct | correct |

In both PowerShell versions, `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)`
before the command made both file checks pass on all three code pages. The program still writes UTF-8.
The scripting manual now gives that step in English and Turkish.

## The working folder and the program folder

- In a short Turkish path, the fake agent launched from a manifest under a path with spaces. Its state hook
  ran a copy of the program from `Rapor Şişli`. The agent list showed `blocked` and the test stopped it.
  The fake ACP agent received the Turkish prompt. Both the prompt and the reply in the transcript contained
  the exact original characters. The CLI's wait result alone only showed `idle`.
- A Rust driver linked to the node used `Files::list` and `Files::read` on a 94- and a 406-character
  project path. Both listed `Işık örneği.txt` and read its exact UTF-8 contents.
- In a 96-character folder, the published 0.3.97 updated to the published 0.3.98 and reported the new version.
  With the executable in a 408-character folder, Windows twice refused to start even `--version` (206).
  No program message can be printed before Windows starts the process.

## Where startup failed

With a short home and a 357-character project path, `agora project init --cwd` succeeded.
Starting the fake ACP agent there failed twice. The node recorded Windows error 267 and the command
reported `internal` with incident `unassigned`. With a 409-character home the program could read the
settings and print the path, but startup failed twice with Windows error 3. Empty runtime folders were
created. No lock file or running helper remained.

The switch `LongPathsEnabled` was 1. The debug executable contained no manifest resource.
A private copy with `longPathAware` added by the Windows SDK could start with a 225-character home,
but still failed with a 260- or 409-character home (267) and the long project still failed.
No such manifest was added to the product.

Homes of 200, 215, 216, 218 and 220 characters worked in this sample. At 222 both outcomes occurred.
At 223 and 224 the node failed twice each. A service can need a longer path for its own files,
including temporary names of variable length. A timeout alone does not establish a path error.
These observations do not define a maximum home length.

The diagnostic is only considered after failure. The Windows test checks errors 3, 206 and 267,
an existing long folder in both ordinary and canonical spelling, a missing folder, a short folder
and an unrelated access error. The two failing commands now identify the long service folder or
project and suggest a shorter path. No directory is moved and no start is refused in advance.