# 2026-12-01: macOS desktop app, ten-minute hands-on checklist (t-395)

For the maintainer, at the Mac, with the screen unlocked. Each row is one action and what should happen. Write **ok**, **no** (with a
few words), or **skip** in the last column. The macOS agent turns every **no** into a fix or a follow-up, with screenshots in both
themes. Roadmap M2.5 (ADR-0048, P7-06).

**Before you start (1 min).**
- The app: `~/agora-desktop-check/target/release/bundle/macos/Agora.app`, built from main and signed ad hoc. `BUILT_FROM` beside it
  names the commit. Double-click it. A first start may ask for the login keychain password ("Agora WebCrypto Master Key"): allow it.
- Connect it to your own hub (its address and `ca.pem`), compare the fingerprint, and sign in. The Mac's node should be online, with
  one Shell agent and, if you can, one Claude Code agent.

## Terminal (3 min)

| # | Do | Expected | Result |
|---|---|---|---|
| 1 | In a Shell agent's terminal, type `echo şğüıİöç ÇĞÜ` and press Enter. | Every letter shows as typed, and is echoed back the same. | |
| 2 | Type `e` after <kbd>⌥</kbd><kbd>e</kbd> (the dead key for é), then <kbd>⌃</kbd><kbd>⌘</kbd><kbd>Space</kbd> and pick an emoji. | `é` appears once. The emoji appears once, not doubled, and the cursor stays after it. | |
| 3 | Switch the input source to an IME (Japanese Romaji or Pinyin), type a word, choose a candidate, and press Enter to confirm it. | The candidate window sits next to the cursor. The first Enter only confirms the word; it does not run the line. | |
| 4 | Run `seq 1 400`. Scroll up with two fingers on the trackpad, then type a key. | Smooth scrolling with momentum through the scrollback; the key brings the view back to the bottom. | |
| 5 | Select some output with the trackpad and press <kbd>⌘</kbd><kbd>C</kbd>. Paste into another app, then <kbd>⌘</kbd><kbd>V</kbd> some text back into the terminal. | Copy and paste both work. A multi-line paste does not run each line by itself. | |
| 6 | <kbd>⌥</kbd><kbd>←</kbd> / <kbd>⌥</kbd><kbd>→</kbd> on a typed line, then <kbd>⌃</kbd><kbd>C</kbd> during `sleep 30`. | The cursor moves by word (or at least does not print stray characters); <kbd>⌃</kbd><kbd>C</kbd> stops the sleep. | |

## Chat and page (2 min)

| # | Do | Expected | Result |
|---|---|---|---|
| 7 | In a chat agent's composer (or any text field), type with the IME from row 3 and press Enter to confirm. | Confirming a word does not send. A second Enter sends. | |
| 8 | <kbd>⌘</kbd><kbd>K</kbd> | The page's command search opens. | |
| 9 | <kbd>⌘</kbd><kbd>+</kbd> / <kbd>⌘</kbd><kbd>-</kbd> / <kbd>⌘</kbd><kbd>0</kbd> | The page zooms or says why not; nothing breaks. Note what happens. | |
| 10 | Click a link in an agent's reply or in the manual. | It opens in your default browser, not inside the app. | |

## Menu, keys and window (2 min)

| # | Do | Expected | Result |
|---|---|---|---|
| 11 | Open the menu bar's Edit, View, Window and Help menus. | The usual Mac menus. Help has **Open in Safe Mode**. | |
| 12 | <kbd>⌘</kbd><kbd>M</kbd>, then click the Dock icon. <kbd>⌘</kbd><kbd>H</kbd>, then <kbd>⌘</kbd><kbd>Tab</kbd> back. | Minimize and hide work and the window comes back as it was. | |
| 13 | <kbd>⌃</kbd><kbd>⌘</kbd><kbd>F</kbd> (or the green button), then the same again. | Full screen and back; the terminal redraws at the new size. | |
| 14 | Resize the window, then <kbd>⌘</kbd><kbd>Q</kbd> and reopen the app. | It quits at once and reopens on the same hub without asking. The size is not kept (no window-state plugin yet): note it if that bothers you. | |
| 15 | Help → **Open in Safe Mode**. | The app starts again on the hub's start page, with no plugins and the built-in theme. | |

## Notifications (2 min)

| # | Do | Expected | Result |
|---|---|---|---|
| 16 | In the page's Settings, turn on **App notifications**. Start a short turn (a Claude Code prompt, or `sleep 8; exit` in a Shell), then <kbd>⌘</kbd><kbd>H</kbd> before it ends. | One notification from Agora names the agent (finished or needs you). The first time, macOS asks to allow notifications. | |
| 17 | Click that notification. | The app comes forward with that agent open. | |
| 18 | With the app in the background, make an agent ask for an approval. | One notification gives the number of approvals waiting. | |

**Afterwards.** Send the filled-in table (or a photo of it) to the macOS agent. `~/agora-desktop-check` can then be deleted. Not on
this list: signed and notarized builds (M4.2), and the window's own visual checks (done with screenshots elsewhere).
