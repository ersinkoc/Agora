# Web language review, 17 December 2026 (t-10151)

## Coverage

On Linux, a disposable local 0.3.82 stack served a web build from main. Chromium opened 120 states in each language.
The desktop set covered 32 primary views and settings pages, 18 additional states including offline, four layout dialogs
and four keyboard import cases. The phone set covered 62 states at 360 CSS pixels, including Board, Team, chat,
files, settings and shared server forms. The initial desktop pass used the dark theme and the phone pass used light.

For each state the scan collected visible text nodes, titles, accessible labels and descriptions, value text, placeholders,
image alternatives and tooltip attributes. It skipped scripts, styles, preformatted code and terminal output. There were
1,717 distinct Turkish-window strings and 1,711 English-window strings. Of these, 364 strings containing letters appeared
in both sets. Product names, agent output, test data, identifiers, shortcuts such as Space, manifest license names,
literal commands and configuration examples can legitimately match. No raw error code was confirmed in the sampled UI.
The keyboard editor deliberately displays command identifiers.

Both original web catalogs had 4,970 message IDs with no missing counterparts. Comparing the messages by key found
57 identical values containing letters after removing variables. The vocabulary scan checked internal terms in both
languages. Eleven Turkish and fourteen English entries matched the initial word list. Three English suggestions used
“holder” and three Turkish suggestions used “Tutanın”. The remaining matches included file paths, executable names,
configuration keys and the Hub machine role allowed by ADR-0024.

## Findings and checks

- The Turkish chat tooltip showed the browser's English date even though the relative time was Turkish. Nine date and time
  calls in seven views and a separate clipboard clock used the browser locale. Chat now tests its title in both languages.
  The same live message showed `17.12.2026 09:21:16` and `12/17/2026, 9:21:16 AM` in Chromium, in both themes.
- Machine memory showed `6.0 MB` in Turkish. Three size and duration helpers now follow the selected decimal separator.
  Compact token counts also follow that choice. The Usage gallery showed `78,3 B` in Turkish for 78.3 thousand tokens.
  The duration symbols h, min and s remain shared as specified in the duration helper.
- A terminal's input retained the English accessible name after switching to Turkish. The language-choice browser test
  now checks the name on mount and after switching in both directions. Chromium and WebKit kept the original terminal,
  connection and unfinished form. Across 20 switches the local 95th percentiles were 33.1 and 42.0 ms respectively.
- The shared server form showed `NAME=value` in Turkish. Its address variant also had a literal header example in source.
  Both variants now use the same examples as their translated validation messages. Chromium checked both themes in
  English and Turkish at 390 CSS pixels.
- Formatting English messages with counts of one exposed “1 characters”, “1 steps” and “1 checks”. The tests cover zero,
  one and two, as well as mixed counts such as two agents using one token. A separate count for plural selection keeps
  compact token labels independent of agent counts. A synthetic value of one is unreachable for some other labels,
  including multi-agent reminders, the automatic takeover minimum of two machines and clipboard previews over two lines.
- The Turkish register check flagged 36 lines in the original web and CLI messages. A manual pass also covered
  imperatives, possessives, confirmations, errors and hints, including the TUI. Keep short action labels as described
  in [Turkish voice](../ux/visual-language.md#turkish-voice). The test checks common informal forms in sentences
  across Turkish Fluent files. Bare imperatives such as “yaz” require manual review because the same form can label a control.
- Task suggestions now identify the agent doing the work and explain the workspace and plan limit in both languages.
  The Usage, project limits and suggestion fixtures were checked in light and dark themes. The fixtures use fixed data.

The initial scan sampled available fixtures. Native clients, physical phones, screen reader speech, external accounts,
provider responses and every possible runtime error or plural combination were outside this pass.
