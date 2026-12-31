# Check a release binary before rollout

Run from the checkout matching the candidate. On Linux, use the same local Chromium and
Playwright installation as the [browser harness](../../scripts/browser-harness.mjs).
The executable being tested supplies the web assets. The script never starts an installed
service or needs an existing account.

```sh
cargo build -p agora-fake-agent
export PW_DIR=/path/to/folder/containing/node_modules
export CHROME=/path/to/chrome
scripts/rc-smoke.sh /path/to/unpacked/agora
```

The runner needs Bash, Git, Node.js, Chromium and `playwright-core` in
`$PW_DIR/node_modules`. Set `AGORA_FAKE_AGENT` to an existing fake executable to
skip the build or use a different target directory. There is no web build step.
It runs in Chromium only: `E2E_ENGINE=webkit` is refused.

On Windows, run the script itself with Node.js, naming both executables, with Git for
Windows installed and its `usr\bin` first on `PATH` (the fake agents run the Usage check's
status line through its `sh`; the script stops at once without it) and Chrome or Edge as `CHROME`:

```powershell
$env:PATH = 'C:\Program Files\Git\usr\bin;' + $env:PATH
$env:PW_DIR = 'C:\path\to\folder\containing\node_modules'
$env:CHROME = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
node scripts\rc-smoke.mjs C:\path\to\unpacked\agora.exe target\debug\agora-fake-agent.exe
```

There the executables are copied into the scratch folder instead of linked.

The runner prints the screenshot directory and a PASS or FAIL for each check.
A nonzero exit means the candidate or the test setup needs attention.
The directory stays under the temporary directory for inspection. The Bash wrapper honors `TMPDIR`.
The test uses disposable local homes, a fresh browser context and a loopback hub on
a free port. Only the test browser resolves `rc.test` to loopback. This lets the Devices
screen show the QR code it normally hides on localhost. No phone connects to the address.

The first six checks cover Home, starting a fake agent, allowing and denying sample
requests, claiming and completing a board task through the fake agent and accepting
its report in the window, Team and the 390-pixel phone home screen.
The next six cover Usage, the Devices QR code, downloading a Markdown conversation,
switching to Turkish and back to English, changing dark and light themes, and opening
the command palette. Usage gets two matching synthetic readings from fake agents on
separate scratch nodes. No real plan or account is read.

The CLI checks run `status`, `doctor`, `agent list` and `agent --help` in the same
scratch environment. They also run `hub broadcast` with two fake agents of the same
kind on one machine. Only the agent in the selected project should receive the broadcast,
exactly once. The recipient sends the other agent a direct message to check that inbox works.
This checks the unpacked executable and its embedded web client.
It does not install an update, exercise a native desktop shell or validate a signature.
