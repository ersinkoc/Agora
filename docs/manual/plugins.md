# Plugins: write a panel for the web window

A **plugin** adds one to four panels to the web window (and the desktop app). Each panel is shown in a pane like a built-in one,
inside a sandboxed frame. A plugin reads what the person allowed and draws in its pane. If the person allows it, it can also open a
panel, focus an agent or prepare a message that is not sent, and only after the person clicks or presses a key in its pane, runs one of its
commands or clicks terminal text it handles. It cannot answer a request, send a prompt, start, stop or type into anything, change a setting or a theme, or sign anything. It connects to nothing: no fetch,
WebSocket, WebRTC, or file from another origin. Everything it runs is in its package.

## Where it goes

The person opens **Plugins** in the command palette (Ctrl K), chooses **Load from a file…**, picks the package, allows what it may
see, and chooses **Add plugin**. It is kept in that browser only and marked **development**; at most 4 are loaded. In a pane,
open **⋯ → Show…** and select the plugin panel. In Chrome and Edge the file is watched for the visit: when it changes and still passes the checks,
the panel starts again with it (a capability added since needs the person's yes first); when it fails, the last version keeps running
and the pane says why. `?safe` in the address, or Ctrl+Alt+Shift+S (⌘⌥⇧S on a Mac), opens the window without plugins.

In **Plugins**, **What it can see and do** changes what a plugin may see, and **Remove** forgets it in this browser at once, without
asking again. Loading a package whose plugin is already there replaces it and asks again what it may see. A plugin the owner of your
Agora installed shows **Look at it**, then **Stop showing**, and has no **Remove**. The owner installs one for everyone with
`agora hub plugin add FILE` on the machine that runs your Agora (`agora hub plugin list` and `agora hub plugin remove ID` show and
remove them); it takes a package file, not a folder, and `agora plugin check FILE` says first whether it passes.

## The package

One JSON file of at most 2 MiB: the manifest and every file, each as base64.

```json
{ "agora-plugin-bundle": 1, "files": { "agora-plugin.json": "BASE64", "panel.js": "BASE64" } }
```

- File names are plain names: no folder, no `..`, no leading dot, at most 100 characters. At most 64 files besides the manifest.
- Allowed kinds, by extension: `js`, `css`, `json`, `txt`, `png`, `jpg`, `jpeg`, `gif`, `webp`, `svg`, `woff`, `woff2`.
- Every file but the manifest is listed in the manifest's `files` with its SHA-256 (lower-case hex). A file not listed, a listed
  file missing, or a wrong hash refuses the whole package.

## The manifest, `agora-plugin.json`

| Field | Rule |
| --- | --- |
| `id` | lower-case letters, digits and `-`, at most 40 characters |
| `name` | one line of text, at most 60 characters |
| `version`, `min_agora` | `x.y.z`; a window older than `min_agora` refuses the plugin |
| `author` | one line of text, at most 100 characters |
| `licence` | required, at most 60 characters |
| `panels` | one to four `{ "id", "kind", "name" }`: `id` lower-case, at most 20 characters; `kind` is `global` (the default) or `tool` (bound to an agent's folder); `name` optional |
| `capabilities` | what it asks to read or do, from the lists below; an unknown name refuses the package |
| `commands` | with `commands.add` only (one without the other refuses the package): one to sixteen `{ "id", "name", "panel" }`: `id` lower-case letters, digits and `-`, starting with a letter, at most 32 characters, never `request`, `approval`, `approve`, `deny` or `allow`; `name` one line of text, at most 60 characters; `panel` one of its panels (the first by default) |
| `links` | with `links.handle`, a list of terminal text patterns. Each has an `id`, a `pattern`, the target `panel` id and a `label` for the person reviewing the pattern |
| `entry` | the one script that runs: a `.js` file listed in `files` |
| `files` | every other file with its SHA-256 |

No other field is allowed, anywhere in the manifest.

## Capabilities

The person allows each one; none is allowed by default. These only read:

| Capability | Answer |
| --- | --- |
| `agents.read` | each agent's id, name, kind, state, machine, project, and whether it is closed |
| `usage.read` | each agent's tokens, context percent and time since it started; the total tokens |
| `tasks.read` | each project's shared tasks: id, title, status, owner |
| `changes.read` | the bound agent's changed files with their diff lines |
| `chat.read` | the bound agent's newest 200 entries, with secrets hidden |
| `theme.read` | the scheme and the colour tokens of the window's theme |
| `pane.context` | the pane's id and kind, what it follows, and the bound agent's id and name |

These act on the window. The first three work only right after the person clicks or presses a key in the plugin's pane, or runs one of its
commands; a command allows one action within two seconds:

| Capability | What it does |
| --- | --- |
| `pane.open` | opens one of the plugin's own panels in a new pane beside its own, or brings a pane that shows it to the front |
| `agent.focus` | brings an agent to the front: the pane that follows the selection, the pane that shows it, or a new pane beside |
| `prompt.prepare` | writes a message into a chat agent's box for the person to read and send; it never sends one |
| `commands.add` | lists its `commands` in the command palette, where you can run them. To assign a shortcut, open **Settings → Keyboard** and choose **Change** next to the command |
| `links.handle` | opens a panel when the person clicks matching terminal text |

## Open a plugin panel from terminal text

Terminal links work with development plugins loaded in this browser and with
plugins installed on the hub once you review their link patterns.

1. In **Plugins**, choose **Load from a file…** for a development plugin, or choose **Look at it**
   for a plugin installed on the hub. Review the labels and patterns.
   For example, the Terminal ticket sample (`apps/web/plugins/terminal-link`) labels
   `ENG-[0-9]{1,6}` as **Ticket number**. It matches `ENG-` followed by one to six digits.
2. Select **Turn matching terminal text into links to the plugin’s panel** and save.
3. In a desktop terminal, hover over `ENG-123`. Look for a dotted underline, the plugin name and **Ticket number**.
   Click to open the ticket panel or bring it to the front. The panel's `agora.onLink((text, patternId) => …)`
   receives only the clicked text (`ENG-123`) and pattern ID (`ticket`).

HTTP and HTTPS links take priority. If two plugins match, the first one with permission in **Plugins** wins.
To turn links off, open **What it can see and do**, clear the permission and choose **Save**.
Safe mode also disables links. If **Plugins** asks you to review the terminal link patterns,
choose **Look again**. Links stay off until you review the patterns and allow them.

## The script

In the frame, the entry script gets `agora`:

- `agora.read(cap)`: a Promise of one answer; it is rejected with an `Error` whose message is `not-granted`,
  `unknown-capability`, `unavailable` or `too-many`.
- `agora.watch(cap, onData, onError)`: an answer now and again on each change (at most 16 at once). It returns a function that
  stops it.
- `agora.file(name)`: a `blob:` address of one of the package's images or fonts.
- `agora.onCommand(fn)`: `fn(commandId)` runs when the person runs one of the plugin's commands from the palette or a key they gave it,
  only while that command's panel is drawn. For 2 seconds after, the plugin may take one action (below) without a click in its pane.
- `agora.open(panel, agentId)`, `agora.focus(agentId)` and `agora.prepare(agentId, text)`: Promises that resolve with `null` once the
  window did it, and are rejected with `not-granted`, `no-gesture`, `busy`, `unavailable`, `no-room`, `too-fast`, `bad-text` or
  `too-long`. Call them from the person's click or
  key in your pane: one action per gesture, at most one a second. A `tool` panel needs an agent id, a `global` one takes none. An agent
  id must be one `agents.read` or `pane.context` gave you. `prepare` takes a chat agent with an empty box, and text of at most 4,096
  characters with no hidden characters and no leading `/`, `!` or `#`. The person reads it and sends it; the window never sends a prompt, types, or
  answers a request for a plugin.
- `agora.granted`, `agora.plugin`, `agora.panel`, `agora.scheme`.

Draw with `textContent`, never `innerHTML`: agent names are other people's text. Only the entry script runs, so bundle all code
into it. Messages over 20 a second are dropped, and many of them stop the frame; a malformed message stops it at once.

## Starting, checking and packing

`agora plugin new ID` creates a folder named after the plugin ID. It contains a manifest, `panel.js`, `panel.css`,
a README and `agora-plugin.d.ts`, the types of `agora` and of each capability's answer
(`// @ts-check` in `panel.js` lets an editor check every call). `agora plugin pack FOLDER` packs the folder.
Add `--write-hashes` to update the hashes in the manifest and `--watch` to pack again on each save.
`agora plugin check PATH` runs the window's checks on a folder or a package. A refusal names a
code (`hash`, `unlisted`, `manifest`, `not-a-file`, …) and the file or field. `README.md` and `agora-plugin.d.ts` are never packed, and
the package is never written into the folder itself. For example: `agora plugin new agents-list`, then
`agora plugin pack agents-list --out agents-list.json --write-hashes --watch`, then load `agents-list.json` in the window;
`agora plugin check agents-list.json` says what the window would refuse.

By hand, without the command: put the files in one flat folder and run this there. It writes each file's hash into the manifest,
then the package, `agents-plugin.json`. List every file but the manifest in `names`.

```sh
python3 - <<'EOF'
import base64, hashlib, json, pathlib
names = ["panel.js"]
read = lambda n: pathlib.Path(n).read_bytes()
manifest = json.loads(read("agora-plugin.json"))
manifest["files"] = {n: hashlib.sha256(read(n)).hexdigest() for n in names}
pathlib.Path("agora-plugin.json").write_text(json.dumps(manifest, indent=2) + "\n")
files = {n: base64.b64encode(read(n)).decode() for n in ["agora-plugin.json", *names]}
pathlib.Path("agents-plugin.json").write_text(json.dumps({"agora-plugin-bundle": 1, "files": files}))
EOF
```

In a checkout of Agora's source, `node scripts/pack-plugin.mjs FOLDER --out FILE --write-hashes` does the same and checks the
folder as the window would.

## Example

A panel that lists the agents and their states. `panel.js`:

```js panel.js
var list = document.createElement('ul');
document.body.append(list);
agora.watch('agents.read', function (data) {
  list.replaceChildren();
  data.agents.forEach(function (a) {
    var li = document.createElement('li');
    li.textContent = a.name + ': ' + a.state;
    list.append(li);
  });
}, function (e) {
  list.textContent = 'Not allowed: ' + e.message;
});
```

`agora-plugin.json` (the hash is that of `panel.js` above):

```json agora-plugin
{
  "id": "agents-list",
  "name": "Agents",
  "version": "0.1.0",
  "author": "Me",
  "licence": "MIT",
  "min_agora": "0.3.0",
  "panels": [{ "id": "list", "kind": "global" }],
  "capabilities": ["agents.read"],
  "entry": "panel.js",
  "files": { "panel.js": "408cd8c21c7954f58d19770d608c7848234aebe2769bd9e652f34599e8eef89c" }
}
```
