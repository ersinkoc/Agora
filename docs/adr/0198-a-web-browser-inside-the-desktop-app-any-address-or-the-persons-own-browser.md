# 0198. A web browser inside the desktop app: any address, or the person's own browser
Status: Accepted 2026-12-20 (the maintainer, about 02:00, relayed by agent-224: "önerilerine evet"), as recommended: **B**. Links open in the person's own browser and an agent's ports in Preview; no browser surface in the app, and no "Open in a panel" (it was only if the maintainer insisted)
Date: 2026-12-20
Task: t-11655 (Preview's suggested apps and their withdrawal), t-11626 (Select an element); nothing else is built for this ADR

Proposed by ersins-macbook-air/agent-14 for the project leader (agent-224), after the maintainer asked on 2026-12-19 (relayed by agent-224):
"the preview is still broken; why can't we have a web browser inside the desktop app?" Nothing here is built, and nothing here may be built
on until the maintainer has decided. Per [AGENTS.md](../../AGENTS.md), an ADR that changes what the desktop shell may load stops here.

It builds on [ADR-0048](0048-desktop-app-is-a-thin-tauri-shell.md) (the app is a thin shell around a loopback tunnel; `nav.rs` refuses
every navigation that is not the tunnel's page or the shell's own screen), [ADR-0194](0194-previews-inside-the-desktop-app-a-loopback-mirror-for-each-open-forward.md)
(a preview of an agent's open forward in the app, on a loopback mirror) and [ADR-0196](0196-a-link-from-a-remote-terminal-opens-where-the-person-is.md)
(an address a program of an agent asks to open goes to the person's own browser, or to Preview when it is a loopback address of the
agent's machine). It touches the threat model (T22, T27, T48, T55, T71, T78, T160, T161, T163).

## Context

- What the app can show today is the hub's page (from the tunnel) and, since ADR-0194, a mirror of one forward an agent opened, in a
  frame of that page. Nothing else: an address on the open web, an agent's documentation page, a pull request, a sign-in page of a
  service, a dashboard on another host. For those the person's own browser opens, and ADR-0196 builds the way there from a remote
  agent.
- The person's question is fair: the app is a window, and a window that shows pages could show any page. What the question leaves
  open is what is gained and what is given up. The app's webview holds something a page must never reach: the device key and the
  `invoke` surface of the shell (ADR-0048), and the tunnel's trust, which is limited to the CA the person confirmed. A general browser
  is a second thing in that window, and everything it loads is code written by someone the person never chose.
- What is wanted, said plainly, is probably one of two things: **(1)** "do not leave the app to see what an agent made" (the agent's
  own pages: dev servers, reports, a pull request), which Preview already answers where it works; or **(2)** "I want to browse"
  (documentation, search, a service's settings), which is what a browser is for.

## Options

### A. A browser surface in the app: any address

A pane (or a window) with an address bar, tabs, back and forward, that loads any `https:` address.

What it needs, none of it small:

- A **separate webview for each tab**, never the app's own window, with no `invoke` key, no tunnel page origin and no access to the
  device key, however the page behaves (`window.open`, `postMessage`, a redirect to the tunnel's loopback port, a page that names
  `127.0.0.1:<T>`). `nav.rs` changes from "refuse everything else" to "allow the web in those webviews and nothing in the app's own".
- The **navigation rule** is no longer an allow-list. It becomes a deny-list (loopback, link-local and private ranges, so a web page
  cannot reach the tunnel or the person's network; `file:`, `data:`, `blob:` and custom schemes) with its own DNS-rebinding defence,
  because a public name can resolve to `127.0.0.1` after the check.
- The **trust store**: public sites are verified against the operating system's store, while the tunnel trusts only the hub's CA. The
  two must never be mixed in one webview.
- A **person-visible profile**: cookies, storage, history and downloads that a person can see and clear, in their own profile, apart
  from the app's. Sign-ins to services the person uses would then live in an app they cannot easily wipe.
- **Permission prompts** (camera, microphone, location, clipboard, notifications, downloads, popups, external-protocol handlers) with
  words in `locales/`, and a default of "refused" where a prompt has no good answer.
- The **same on three engines** (WKWebView, WebKitGTK, WebView2), whose behaviour differs on every point above. ADR-0194 measured
  one small piece of this (a loopback mirror) on all three; a browser is the whole surface.
- **Updates**: a browser engine that the app does not ship is updated with the operating system; a security flaw in it is the person's
  system's, but our shell's exposure depends on it.

Cost: large, and it creates an attack surface in the one process that holds the device key. It also competes with the person's own
browser, with extensions, password manager and sign-ins, which the app will not have.

### B. The person's own browser, plus Preview for what agents opened (recommended)

Keep ADR-0196: an address a program of an agent asks to open goes to **the person's own browser, where they are**, and a loopback
address of the agent's machine goes to **Preview** (in the app since ADR-0194). Add small things that answer "do not leave the app"
without a general browser:

1. **Preview in the app works where it is wanted.** The maintainer's report is that it is still broken; that is a bug to find and
   fix first, with the measured state of each system in ADR-0194's per-system lines. It is not an argument for a browser.
2. **Optional: "Open in a panel" for known-safe origins only.** A page the *hub* knows is safe to show in a frame, such as an agent's
   own mirrored forward (already Preview), a pull request or documentation on a host the owner listed in a policy. The list is
   owner-set; the frame is sandboxed like a preview, with no `invoke` key, and an address that is not on the list goes to the
   person's browser. This is a small allow-list, in the same shape as ADR-0194, never a deny-list.
3. **"Open in my browser" stays one click**, from the line that says an agent wants to open an address.

Cost: small. Nothing new in the shell's trust. A person who wants to browse uses the browser they already have, with their sign-ins
and extensions.

### C. Not building either

Say in the UI where Preview does not work and why. Rejected: the maintainer's question shows that "open in your browser" is not what
they expect when the app is open.

## Recommendation

**B**, with 1 first. The decision to give up the app's single trust boundary should come from a need A is the only answer to, and no
case in front of us is one: an agent's own pages are Preview's, and general browsing is better in the person's own browser.
If the maintainer wants A anyway, it is a project, not a card: its own ADR for the navigation rule and the profile, its own threat
model rows, and the three systems measured first (as ADR-0194 did), and it would start as a **separate window of the app with no IPC
at all** (a plain webview that is not the app's), not a pane in the app's window.

## Decision requested from the maintainer

1. A or B? (B recommended.)
2. If B: is the optional "Open in a panel" for owner-listed hosts wanted, or is Preview enough?
3. If A: a pane or a separate window; one profile for all, or one per project; and which of downloads, popups and permission prompts
   may be refused outright in a first version?

## Decision

The maintainer accepted the recommendation (B, with 1 first) on 2026-12-20, relayed by agent-224 as "önerilerine evet". So question 1 is B,
question 2 is Preview alone (no "Open in a panel"), and question 3 does not arise. Nothing is built beyond ADR-0194, ADR-0196 and the
Preview fixes of t-11626 and t-11655.

Follow-up, not decided: (c) an owner-set injection of the selection tool (the preview inspector) by the preview proxy into a page that
does not carry it, so Select an element works on any app without the person adding the snippet. It would be an owner policy, off by
default, and needs its own ADR (it changes what the proxy does to a page) before any build.

## What this changes if B is accepted

Nothing in the shell, the schema or the hub: a bug fix to Preview in the app, and optionally a policy field and a pane
line in a later ADR slice. Docs: `docs/ux/` words for the address line; threat-model rows only for the optional list.

## Consequences

- With B the app keeps one origin and one trust store, and a person gets their sign-ins and extensions where they already have them.
- With A the app becomes a browser: its security is whatever the weakest of three engines and our deny-list are, in the process that
  holds the device key.
