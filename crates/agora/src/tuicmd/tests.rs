use super::*;

/// The client's code as one text for the tests that read it: its files in their order before the split, `mod.rs` last (its
/// `#[cfg(test)]` ends the code), with CRLF line ends (a Windows checkout) read as LF and the `pub(super)` the split added dropped.
fn source() -> String {
    [
        include_str!("approvals.rs"),
        include_str!("plain.rs"),
        include_str!("start.rs"),
        include_str!("keys.rs"),
        include_str!("console.rs"),
        include_str!("console_loop.rs"),
        include_str!("draw.rs"),
        include_str!("ask.rs"),
        include_str!("commands.rs"),
        include_str!("mod.rs"),
    ]
    .concat()
    .replace("\r\n", "\n")
    .replace("pub(super) ", "")
}

#[cfg(test)]
mod typing_grant_tests {
    use super::*;
    use agora_tui::app::Key;
    use agora_tui::client::Refused;

    fn typing_refusal_now(
        pending: &mut Option<TypingRefused>,
        refused: &[Refused],
        taken: &[(String, String, u64)],
        active: Option<&str>,
    ) -> Notice {
        typing_refusal(pending, refused, &taken_map(taken), active, None)
    }

    fn taken_map(taken: &[(String, String, u64)]) -> Taken {
        let mut map = Taken::new();
        for (n, t, r) in taken {
            let newest = map.entry((n.clone(), t.clone())).or_insert(*r);
            *newest = (*newest).max(*r);
        }
        map
    }

    #[test]
    fn a_refusal_of_typing_sent_before_it_was_allowed_is_old_news() {
        // Codex review of #796: typing refused late, after the grant key allowed it, must not bring the notice back.
        let front = Some("laptop/a1");
        let allowed = ("laptop/a1".to_string(), 7);
        let mut pending = None;
        assert_eq!(
            typing_refusal(
                &mut pending,
                &[refused("laptop", "a1", 7)],
                &Taken::new(),
                front,
                Some(&allowed)
            ),
            Notice::Same
        );
        assert_eq!(pending, None);
        // Control: typing sent after it was allowed and refused again (the grant ended) is a new refusal.
        assert_eq!(
            typing_refusal(
                &mut pending,
                &[refused("laptop", "a1", 8)],
                &Taken::new(),
                front,
                Some(&allowed)
            ),
            Notice::Show
        );
        // Another agent's watermark changes nothing here.
        let other = ("laptop/a2".to_string(), 99);
        let mut pending = None;
        assert_eq!(
            typing_refusal(
                &mut pending,
                &[refused("laptop", "a1", 3)],
                &Taken::new(),
                front,
                Some(&other)
            ),
            Notice::Show
        );
    }

    #[test]
    fn the_grant_key_signs_typing_only() {
        assert_eq!(TYPING_INPUT, ["terminal.input"]);
    }

    /// #810: each place that asks signs the least its action needs, and the question names exactly that and the agent.
    /// A stop grant does not authorize typing (and the other way round).
    #[test]
    #[allow(clippy::unwrap_used)]
    fn every_place_that_asks_signs_the_command_it_names() {
        for (site, want) in [
            (Site::AttachTyping, "terminal.input"),
            (Site::GrantKey, "terminal.input"),
            (Site::SplitPrompt, "agent.prompt"),
            (Site::ChatPrompt, "agent.prompt"),
            (Site::SplitStop, "agent.stop"),
            (Site::ConsoleStop, "agent.stop"),
            (Site::BoardGive, "task.dispatch"),
        ] {
            assert_eq!(site.commands(), [want], "{site:?}");
        }
        // Every call goes through the table: no place names a set of its own.
        // A Windows checkout may turn line ends into CRLF; the searches below use LF.
        let src = source();
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert_eq!(code.matches(".commands()").count(), 7);
    }

    /// ADR-0110: a prompt or an answer the agent did not take is said with its next step, in both languages; any other code keeps the
    /// general sentence. The codes' own sentences in `errors.ftl` choose their words by `call` and `stage`.
    #[test]
    fn a_prompt_or_answer_the_agent_did_not_take_says_what_to_do() {
        for (say, wait, answer_again, again) in [
            (
                Say(agora_i18n::Catalog::english()),
                "send it again only if nothing happens",
                "answer again",
                "Start the agent again",
            ),
            (
                Say(agora_i18n::Catalog::turkish()),
                "Gelişme yoksa yeniden gönderin",
                "yeniden yanıtlayın",
                "yeniden başlatın",
            ),
        ] {
            let late = not_taken(&say, "adapter.no_answer", false).unwrap_or_default();
            assert!(late.contains(wait), "{late}");
            // ADR-0110 decision 6: the request stays open, so the answer can be given again.
            let open = not_taken(&say, "adapter.no_answer", true).unwrap_or_default();
            assert!(open.contains(answer_again), "{open}");
            let gone = not_taken(&say, "adapter.agent_exited", false).unwrap_or_default();
            assert!(gone.contains(again), "{gone}");
            assert_eq!(not_taken(&say, "internal", true), None);
            let no_answer = |call: &str| {
                say.text(
                    "adapter-no_answer",
                    &[
                        ("kind", Arg::Str("claude".into())),
                        ("call", Arg::Str(call.into())),
                        ("waited_ms", Arg::Num(10_000)),
                    ],
                )
            };
            let (prompt, approval) = (no_answer("prompt"), no_answer("approval"));
            assert_ne!(prompt, approval);
            assert!(approval.contains(answer_again), "{approval}");
            assert!(
                prompt.contains("claude") && prompt.contains("10") && prompt.contains(wait),
                "{prompt}"
            );
            let exited = |stage: &str| {
                say.text(
                    "adapter-agent_exited",
                    &[
                        ("stage", Arg::Str(stage.into())),
                        ("exit_code", Arg::Str("3".into())),
                        ("stderr_tail", Arg::Str("boom".into())),
                    ],
                )
            };
            let (turn, start) = (exited("turn"), exited("session"));
            assert_ne!(turn, start);
            assert!(
                turn.contains("boom") && start.contains("session"),
                "{turn} / {start}"
            );
        }
    }

    /// An agent's id is written to the terminal: no control character of it gets there.
    #[test]
    fn the_question_shows_no_control_character_of_the_id() {
        let say = Say(agora_i18n::Catalog::english());
        for c in [&TYPING_INPUT, &PROMPT, &STOP, &GIVE] {
            let q = grant_question(&say, "agent:a\x1b[2Jb\nc", c);
            assert!(!q.contains('\x1b') && !q.contains('\n'), "{q:?}");
            assert!(q.contains("a[2Jb c"), "{q:?}");
        }
    }

    #[test]
    fn each_grant_covers_only_what_its_question_says() {
        let say = Say(agora_i18n::Catalog::english());
        // attach() and the grant key; both chat prompts; both stops; the option switches; a start (the general words).
        let sites: [(&[&str], &str); 7] = [
            (&TYPING_INPUT, "type into"),
            (&GIVE, "give board tasks to"),
            (&PROMPT, "send messages to"),
            (&STOP, "stop"),
            (&["agent.set_mode"], "mode"),
            (&["agent.set_model"], "model"),
            (&["agent.start"], "wants your OK"),
        ];
        for (commands, words) in sites {
            let q = grant_question(&say, "agent:a1", commands);
            assert!(q.contains(words), "{commands:?}: {q}");
            if commands != ["agent.start"] {
                assert!(q.contains("a1"), "{q}");
            }
        }
        for (a, b) in [
            (&STOP, &TYPING_INPUT),
            (&PROMPT, &STOP),
            (&TYPING_INPUT, &PROMPT),
        ] {
            assert!(a.iter().all(|c| !b.contains(c)));
            assert_ne!(
                grant_question(&say, "agent:a1", a),
                grant_question(&say, "agent:a1", b)
            );
        }
        // The Turkish questions name the agent too.
        let tr = Say(agora_i18n::Catalog::turkish());
        for c in [&TYPING_INPUT, &PROMPT, &STOP, &GIVE] {
            assert!(grant_question(&tr, "agent:a1", c).contains("a1"));
        }
    }

    fn refused(node: &str, local: &str, request: u64) -> Refused {
        Refused {
            node: node.into(),
            terminal_id: format!("t-{local}"),
            request,
        }
    }

    fn taken(node: &str, local: &str, request: u64) -> (String, String, u64) {
        (node.into(), format!("t-{local}"), request)
    }

    /// Codex review of #796 (fourth): a refused keystroke into the agent in front shows the notice and opens nothing; another tab's
    /// refusal shows nothing; more refusals while it shows say nothing new.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_refused_keystroke_shows_the_notice_and_opens_nothing() {
        let mut pending = None;
        let front = Some("laptop/a1");
        assert_eq!(
            typing_refusal_now(&mut pending, &[refused("laptop", "a2", 3)], &[], front),
            Notice::Same
        );
        assert_eq!(pending, None);
        assert_eq!(
            typing_refusal_now(&mut pending, &[refused("mac", "a1", 3)], &[], front),
            Notice::Same
        );
        assert_eq!(
            typing_refusal_now(&mut pending, &[refused("laptop", "a1", 4)], &[], front),
            Notice::Show
        );
        assert_eq!(
            pending,
            Some(TypingRefused {
                agent: "laptop/a1".into(),
                request: 4
            })
        );
        // More of the same typing refused: the notice stands, nothing new is said.
        assert_eq!(
            typing_refusal_now(&mut pending, &[refused("laptop", "a1", 6)], &[], front),
            Notice::Same
        );
        assert_eq!(pending.as_ref().map(|p| p.request), Some(6));
        // Nothing in this path asks: the question opens only through `command`'s `g`.
        // A Windows checkout may turn line ends into CRLF; the searches below use LF.
        let src = source();
        let c0 = src.find("\nfn console(").unwrap();
        let console = &src[c0..c0 + src[c0..].find("\nfn read_keys(").unwrap()];
        let t0 = console.find("session.take_grant_wanted()").unwrap();
        let path = &console[t0..t0
            + console[t0..]
                .find("// At most one frame per FRAME")
                .unwrap()];
        assert!(
            !path.contains("ask_grant") && !path.contains("over_console"),
            "{path}"
        );
    }

    /// The notice ends when another tab comes to the front, or when the agent's machine takes typing sent after the refusal; a
    /// refusal older than typing already taken never shows it.
    #[test]
    fn the_notice_ends_with_a_new_tab_or_the_next_accepted_keystroke() {
        let mut pending = None;
        typing_refusal_now(
            &mut pending,
            &[refused("laptop", "a1", 4)],
            &[],
            Some("laptop/a1"),
        );
        assert_eq!(
            typing_refusal_now(&mut pending, &[], &[], Some("laptop/a2")),
            Notice::End
        );
        assert_eq!(pending, None);
        typing_refusal_now(
            &mut pending,
            &[refused("laptop", "a1", 5)],
            &[],
            Some("laptop/a1"),
        );
        // Typing taken before the refusal does not end it; typing taken after does.
        assert_eq!(
            typing_refusal_now(
                &mut pending,
                &[],
                &[taken("laptop", "a1", 4)],
                Some("laptop/a1")
            ),
            Notice::Same
        );
        assert_eq!(
            typing_refusal_now(
                &mut pending,
                &[],
                &[taken("laptop", "a1", 7)],
                Some("laptop/a1")
            ),
            Notice::End
        );
        assert_eq!(pending, None);
        assert_eq!(
            typing_refusal_now(
                &mut pending,
                &[refused("laptop", "a1", 8)],
                &[taken("laptop", "a1", 9)],
                Some("laptop/a1")
            ),
            Notice::Same
        );
        assert_eq!(pending, None);
        // Ended and refused again in one turn: said again.
        typing_refusal_now(
            &mut pending,
            &[refused("laptop", "a1", 10)],
            &[],
            Some("laptop/a1"),
        );
        assert_eq!(
            typing_refusal_now(
                &mut pending,
                &[refused("laptop", "a1", 12)],
                &[taken("laptop", "a1", 11)],
                Some("laptop/a1")
            ),
            Notice::Show
        );
    }

    /// The key asks for the agent in front, only while its typing is refused; without such a refusal it does nothing.
    #[test]
    fn the_grant_key_asks_for_the_agent_in_front_only() {
        let p = TypingRefused {
            agent: "laptop/a1".into(),
            request: 4,
        };
        assert_eq!(
            grant_key_target(Some(&p), Some("laptop/a1")),
            Some(("laptop".into(), "a1".into()))
        );
        assert_eq!(grant_key_target(Some(&p), Some("laptop/a2")), None);
        assert_eq!(grant_key_target(Some(&p), None), None);
        assert_eq!(grant_key_target(None, Some("laptop/a1")), None);
    }

    /// The key cannot come from typing to an agent: in the pane every key, `g` and a paste included, goes to the agent; the
    /// console's own `g` is reached from the list (Ctrl-] then g). A paste starting with `y` while the notice shows is typing too.
    #[test]
    fn typing_in_the_pane_never_opens_the_question_and_ctrl_bracket_g_does() {
        let rows = vec![Row {
            id: "laptop/a1".into(),
            label: "a1".into(),
            state: String::new(),
            needs_you: false,
            terminal: true,
            header: false,
            group: false,
            request: false,
            request_always: false,
            approval: String::new(),
            running: true,
        }];
        let text = |id: &str, _: &[(&str, Arg)]| id.to_string();
        let cx = Ctx {
            rows: &rows,
            area: Area::new(0, 0, 120, 40),
            modes: Default::default(),
            prog: Default::default(),
            covered: false,
            t: &text,
        };
        let mut app = App::default();
        let _ = app.handle(AppEvent::Key(Key::Enter), &cx);
        assert_eq!(app.active_agent(), Some("laptop/a1"));
        let typed = [
            app.handle(AppEvent::Key(Key::Char('g')), &cx),
            app.handle(AppEvent::Paste("yes".into()), &cx),
            app.handle(AppEvent::Key(Key::Char('y')), &cx),
        ];
        for acts in &typed {
            assert!(
                acts.iter().all(|a| matches!(a, Action::Input(_))),
                "{acts:?}"
            );
            assert!(!acts.is_empty());
        }
        let _ = app.handle(AppEvent::Key(Key::Ctrl(']')), &cx);
        assert_eq!(
            app.handle(AppEvent::Key(Key::Char('g')), &cx),
            vec![Action::Command('g')]
        );
    }

    /// Inside the question (opened on its key), a bracketed paste keeps its framing around the keys set aside and never answers.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_paste_around_the_grant_question_never_answers_it_and_keys_after_it_still_do() {
        let area = Area::new(0, 0, 80, 24);
        let q = ["q".to_string()];
        let (tx, rx) = mpsc::channel();
        let send = |bytes: &[u8]| bytes.iter().for_each(|b| tx.send(*b).unwrap());
        let mut p = Parser::default();
        send(b"\x1b[200~ab");
        set_aside_keys(&mut p, &rx);
        assert_eq!(one_answer(&p.push(b"y\x1b[201~"), area, &q), None);
        assert_eq!(one_answer(&p.push(b"y"), area, &q), Some(b'y'));
        let mut p = Parser::default();
        assert!(p.push(b"\x1b[200~ab").is_empty());
        send(b"cd\x1b[201~");
        set_aside_keys(&mut p, &rx);
        assert_eq!(one_answer(&p.push(b"n"), area, &q), Some(b'n'));
        let mut p = Parser::default();
        send(b"\x1b[20");
        set_aside_keys(&mut p, &rx);
        assert_eq!(one_answer(&p.push(b"0~y\x1b[201~"), area, &q), None);
        assert_eq!(one_answer(&p.push(b"yes"), area, &q), None);
    }

    /// An asker over a key queue: `while_drawn` arrives while the question is drawn (typed before it could be seen), `on_show` once
    /// it is on the screen (after the keys typed until then were set aside).
    struct Keys<'a> {
        rx: &'a mpsc::Receiver<u8>,
        tx: &'a mpsc::Sender<u8>,
        while_drawn: &'a [u8],
        on_show: &'a [u8],
        drawn: usize,
    }
    impl Asker for Keys<'_> {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            self.rx
        }
        fn show(&mut self, _: &[String]) {
            if self.drawn == 0 {
                self.while_drawn.iter().for_each(|k| {
                    let _ = self.tx.send(*k);
                });
            }
            self.drawn += 1;
        }
        fn discard(&mut self) {
            while self.rx.try_recv().is_ok() {}
            self.on_show.iter().for_each(|k| {
                let _ = self.tx.send(*k);
            });
        }
        fn frame(&mut self, _: &[u8]) {}
    }

    /// A key queued before the question never answers it; the one answer after its one draw does; a framed paste never does.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn only_a_key_pressed_after_the_grant_question_answers_it() {
        let (tx, rx) = mpsc::channel();
        let wait = Duration::from_millis(5);
        for k in *b"yyy" {
            tx.send(k).unwrap();
        }
        let mut ask = Keys {
            rx: &rx,
            tx: &tx,
            while_drawn: b"",
            on_show: b"",
            drawn: 0,
        };
        assert_eq!(fresh_key(&mut ask, &["q".into()], wait), None);
        let mut ask = Keys {
            rx: &rx,
            tx: &tx,
            while_drawn: b"",
            on_show: b"y",
            drawn: 0,
        };
        assert_eq!(fresh_key(&mut ask, &["q".into()], wait), Some(b'y'));
        assert_eq!(ask.drawn, 1, "the question is drawn once");
        let mut ask = Keys {
            rx: &rx,
            tx: &tx,
            while_drawn: b"",
            on_show: b"\x1b[200~y\x1b[201~",
            drawn: 0,
        };
        assert_eq!(
            fresh_key(&mut ask, &["q".into()], Duration::from_millis(20)),
            None
        );
        // Codex review of #796: a `y` that came while the question was being drawn was typed before it could be seen.
        let mut ask = Keys {
            rx: &rx,
            tx: &tx,
            while_drawn: b"y",
            on_show: b"",
            drawn: 0,
        };
        assert_eq!(fresh_key(&mut ask, &["q".into()], wait), None);
    }

    /// Codex review of #796: in the split view's questions too, a paste that began before the question and ends after it was drawn
    /// keeps its framing, so its text never answers.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_paste_across_a_split_view_question_never_answers_it() {
        let q = ["q".to_string()];
        let wait = Duration::from_millis(20);
        let (tx, rx) = mpsc::channel();
        b"\x1b[200~ab".iter().for_each(|b| tx.send(*b).unwrap());
        let mut plain = Plain::new(&rx);
        plain.discard();
        // The paste's next byte, on its own after the question: still the paste.
        tx.send(b'y').unwrap();
        assert_eq!(read_answer(&mut plain.1, &rx, &q, wait), None);
        // What the old fallback did (raw bytes dropped, a fresh parser for the answer): that `y` signed.
        tx.send(b'y').unwrap();
        assert_eq!(
            read_answer(&mut Parser::default(), &rx, &q, wait),
            Some(b'y')
        );
        // Once the paste ended, a key answers.
        b"\x1b[201~".iter().for_each(|b| tx.send(*b).unwrap());
        assert_eq!(read_answer(&mut plain.1, &rx, &q, wait), None);
        tx.send(b'y').unwrap();
        assert_eq!(read_answer(&mut plain.1, &rx, &q, wait), Some(b'y'));
    }

    /// Pointer motion the console passes on is not typing (its refusal asks nothing); presses, drags, the wheel, keys and pastes are.
    #[test]
    fn only_motion_with_no_button_is_passed_on_rather_than_typed() {
        use agora_tui::app::{Mouse, MouseKind};
        let mouse = |kind| {
            AppEvent::Mouse(Mouse {
                kind,
                ..Default::default()
            })
        };
        assert!(passive_input(&mouse(MouseKind::Move)));
        for kind in [
            MouseKind::Down,
            MouseKind::Up,
            MouseKind::Drag,
            MouseKind::ScrollUp,
            MouseKind::ScrollDown,
        ] {
            assert!(!passive_input(&mouse(kind)), "{kind:?}");
        }
        assert!(!passive_input(&AppEvent::Key(Key::Char('y'))));
        assert!(!passive_input(&AppEvent::Paste("y".into())));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod confirm_give_tests {
    use super::*;

    /// An asker that, for each time the confirmation is drawn, first gets the keys typed before it could be seen (held keys,
    /// repeats), then the keys pressed once it is on the screen.
    struct Draws {
        rx: mpsc::Receiver<u8>,
        tx: mpsc::Sender<u8>,
        draws: Vec<(&'static [u8], &'static [u8])>,
        drawn: usize,
        shown: Vec<Vec<String>>,
    }

    impl Asker for Draws {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            &self.rx
        }
        fn show(&mut self, lines: &[String]) {
            self.shown.push(lines.to_vec());
            if let Some((before, _)) = self.draws.get(self.drawn) {
                before.iter().for_each(|k| self.tx.send(*k).unwrap());
            }
        }
        fn discard(&mut self) {
            while self.rx.try_recv().is_ok() {}
            if let Some((_, after)) = self.draws.get(self.drawn) {
                after.iter().for_each(|k| self.tx.send(*k).unwrap());
            }
            self.drawn += 1;
        }
        fn frame(&mut self, _: &[u8]) {}
    }

    fn asker(draws: Vec<(&'static [u8], &'static [u8])>) -> Draws {
        let (tx, rx) = mpsc::channel();
        Draws {
            rx,
            tx,
            draws,
            drawn: 0,
            shown: Vec::new(),
        }
    }

    /// A confirmation whose agent starts acting without asking at the `change`-th look at the hub (0: never); with the warning it
    /// needs 10 rows.
    struct Source {
        polls: usize,
        change: usize,
        gone: bool,
    }

    impl ConfirmSource for Source {
        fn poll(&mut self) -> Refresh {
            self.polls += 1;
            if self.gone {
                Refresh::Gone
            } else if self.polls == self.change {
                Refresh::Changed
            } else {
                Refresh::Same
            }
        }
        fn lines(&self, area: Area) -> Result<Vec<String>, Vec<String>> {
            let warned = self.change > 0 && self.polls >= self.change;
            if warned && area.height < 10 {
                return Err(vec!["too small".into()]);
            }
            let mut l = vec!["q".to_string()];
            if warned {
                l.push("warning".into());
            }
            Ok(l)
        }
    }

    fn source(change: usize) -> Source {
        Source {
            polls: 0,
            change,
            gone: false,
        }
    }

    fn big() -> Area {
        Area::new(0, 0, 80, 24)
    }

    fn confirm(draws: Vec<(&'static [u8], &'static [u8])>) -> (bool, usize) {
        let mut ask = asker(draws);
        let given = confirm_give(&mut ask, Duration::from_millis(20), &big, &mut source(0));
        (given, ask.drawn)
    }

    /// ADR-0095 (the web needed this too): Enter, which chose the agent, held or repeated, never gives the task; nor does a `g` typed
    /// before the confirmation was on the screen, a held `g` arriving as several keys at once, or a pasted `g`. Only a fresh `g` does.
    #[test]
    fn only_a_fresh_g_after_the_confirmation_is_shown_gives_the_task() {
        // A held Enter: typed before each draw and repeated after it. It keeps asking and, when the keys stop, goes back.
        let (given, drawn) = confirm(vec![(b"\r\r", b"\r"); 5]);
        assert!(!given);
        assert_eq!(drawn, 6, "each Enter asked again");
        // A g typed before the confirmation could be seen is set aside.
        assert_eq!(confirm(vec![(b"g", b"")]), (false, 1));
        // Several keys at once (a held key's burst) and a paste never answer.
        assert!(!confirm(vec![(b"", b"gg")]).0);
        assert!(!confirm(vec![(b"", b"\x1b[200~g\x1b[201~")]).0);
        // n goes back at once.
        assert_eq!(confirm(vec![(b"", b"n")]), (false, 1));
        // A fresh g gives it, also after Enter asked again.
        assert_eq!(confirm(vec![(b"", b"g")]), (true, 1));
        assert_eq!(confirm(vec![(b"\r", b"\r"), (b"\r", b"g")]), (true, 2));
    }

    /// A report that makes the agent act without asking while the confirmation is open (a config option, or a live mode change,
    /// Codex review of #893): it is drawn again with the warning, and a `g` pressed before that, even in the same moment the report
    /// was read, does not give the task; a fresh `g` after it does. A lost link ends it.
    #[test]
    fn a_change_while_the_confirmation_is_open_is_shown_before_g_can_give() {
        let warned = vec!["q".to_string(), "warning".to_string()];
        let mut ask = asker(vec![(b"", b"g"), (b"", b"")]);
        assert!(!confirm_give(
            &mut ask,
            Duration::from_millis(500),
            &big,
            &mut source(1)
        ));
        assert_eq!(ask.shown[1], warned, "{:?}", ask.shown);
        let mut ask = asker(vec![(b"", b""), (b"", b"g")]);
        assert!(confirm_give(
            &mut ask,
            Duration::from_secs(5),
            &big,
            &mut source(1)
        ));
        assert_eq!(ask.shown.last(), Some(&warned));
        // A look that changes nothing draws nothing new.
        let mut ask = asker(vec![(b"", b"g")]);
        let mut same = source(0);
        assert!(confirm_give(
            &mut ask,
            Duration::from_secs(5),
            &big,
            &mut same
        ));
        assert_eq!(ask.shown.len(), 1);
        let mut ask = asker(vec![(b"", b"g")]);
        let mut gone = source(0);
        gone.gone = true;
        assert!(!confirm_give(
            &mut ask,
            Duration::from_secs(5),
            &big,
            &mut gone
        ));
    }

    /// Codex review of #893: where the window cannot show the lines that must be read (the warning, the keys), the confirmation says
    /// the terminal is too small and `g` gives nothing; once the window is large enough, a fresh `g` does.
    #[test]
    fn a_window_too_small_for_the_warning_never_gives_the_task() {
        let small = || Area::new(0, 0, 80, 8);
        // The agent acts without asking from the start (the change is read at once) in a small window: g only asks again.
        let mut ask = asker(vec![(b"", b""), (b"", b"g"), (b"", b"g"), (b"", b"")]);
        let mut s = source(1);
        assert!(!confirm_give(
            &mut ask,
            Duration::from_millis(700),
            &small,
            &mut s
        ));
        assert!(
            ask.shown
                .iter()
                .skip(1)
                .all(|l| l == &["too small".to_string()]),
            "{:?}",
            ask.shown
        );
        // The window grows: the whole confirmation is drawn and a fresh g gives the task.
        let size = std::cell::Cell::new(Area::new(0, 0, 80, 8));
        let area = || size.get();
        let mut ask = asker(vec![(b"", b""), (b"", b"g"), (b"", b"g")]);
        let mut s = source(1);
        // Grown before the third draw.
        struct Growing<'a> {
            inner: &'a mut Source,
            size: &'a std::cell::Cell<Area>,
        }
        impl ConfirmSource for Growing<'_> {
            fn poll(&mut self) -> Refresh {
                let r = self.inner.poll();
                if self.inner.polls == 2 {
                    self.size.set(Area::new(0, 0, 80, 24));
                }
                r
            }
            fn lines(&self, area: Area) -> Result<Vec<String>, Vec<String>> {
                self.inner.lines(area)
            }
        }
        let mut g = Growing {
            inner: &mut s,
            size: &size,
        };
        assert!(confirm_give(
            &mut ask,
            Duration::from_secs(5),
            &area,
            &mut g
        ));
        assert_eq!(
            ask.shown.last(),
            Some(&vec!["q".to_string(), "warning".to_string()])
        );
    }
}

#[cfg(test)]
mod adr0069_tests {
    use super::*;
    use agora_i18n::Catalog;

    fn kind(name: &str, installed: bool, program: &str) -> agora_tui::client::Kind {
        agora_tui::client::Kind {
            kind: name.to_lowercase(),
            name: name.into(),
            installed,
            program: program.into(),
            level: 0,
            sessions: false,
            accounts: false,
        }
    }

    #[test]
    fn t19128_start_uses_the_list_name_and_distinguishes_twins() {
        let mut s = Snapshot::default();
        s.nodes.push(agora_protocol::v1::NodeSnapshot {
            node_id: "laptop".into(),
            hostname: "studio".into(),
            ..Default::default()
        });
        assert_eq!(start_machine(&s, "laptop"), "studio");
        s.nodes[0].display_name = "Lab".into();
        assert_eq!(start_machine(&s, "laptop"), "Lab");
        s.nodes.push(agora_protocol::v1::NodeSnapshot {
            node_id: "desktop".into(),
            hostname: "Lab".into(),
            ..Default::default()
        });
        assert_eq!(start_machine(&s, "desktop"), "Lab (desktop)");
        assert_eq!(start_machine(&s, "laptop"), "Lab (laptop)");
        assert_eq!(start_machine(&s, "gone"), "gone");
    }

    #[test]
    fn a_missing_agent_names_the_program_its_machine_looked_for() {
        let say = Say(Catalog::english());
        let (ok, line) = split_kinds(
            &say,
            vec![
                kind("Claude Code", true, "claude"),
                kind("WrongStack", false, "wstack"),
                // An older machine says no program: the agent's name alone.
                kind("Codex", false, ""),
            ],
        );
        assert_eq!(
            ok,
            vec![("claude code".to_string(), "Claude Code".to_string())]
        );
        let line = line.unwrap_or_default();
        assert!(line.contains("WrongStack (`wstack`), Codex."), "{line}");
        assert!(
            line.contains("cannot find their programs in its PATH"),
            "{line}"
        );
        assert_eq!(
            split_kinds(&say, vec![kind("Claude Code", true, "claude")]).1,
            None
        );
    }

    // t-5516 step 7: two kinds of one program (a terminal one and a chat one) share the manifest's brand name; each says how it runs.
    #[test]
    fn kinds_that_share_a_name_say_how_they_run() {
        let say = Say(Catalog::english());
        let mut chat = kind("Antigravity", true, "agy");
        chat.kind = "antigravity-acp".into();
        chat.level = 3;
        let (ok, _) = split_kinds(
            &say,
            vec![
                kind("Antigravity", true, "agy"),
                chat,
                kind("Claude Code", true, "claude"),
            ],
        );
        assert_eq!(
            ok,
            vec![
                (
                    "antigravity".to_string(),
                    "Antigravity · terminal".to_string()
                ),
                (
                    "antigravity-acp".to_string(),
                    "Antigravity · chat".to_string()
                ),
                ("claude code".to_string(), "Claude Code".to_string()),
            ]
        );
    }

    #[test]
    fn the_trust_hint_names_the_folder_of_agora_when_the_machine_said_it() {
        let say = Say(Catalog::english());
        let s = Snapshot {
            nodes: vec![
                // The hub's owner receives the full path.
                agora_protocol::v1::NodeSnapshot {
                    node_id: "win".into(),
                    binary: r"C:\Users\alice\Downloads\agora.exe".into(),
                    os: "windows".into(),
                    ..Default::default()
                },
                agora_protocol::v1::NodeSnapshot {
                    node_id: "lin".into(),
                    binary: "/home/alice/agora".into(),
                    os: "linux".into(),
                    ..Default::default()
                },
                // Everyone else receives the file name alone.
                agora_protocol::v1::NodeSnapshot {
                    node_id: "other".into(),
                    binary: "agora".into(),
                    ..Default::default()
                },
                agora_protocol::v1::NodeSnapshot {
                    node_id: "mac".into(),
                    ..Default::default()
                },
                // t-19128 N2: an older machine that says no system.
                agora_protocol::v1::NodeSnapshot {
                    node_id: "quiet".into(),
                    binary: r"D:\tools\agora.exe".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            node_binary(&s, "win").as_deref(),
            Some(r"Downloads\agora.exe")
        );
        assert_eq!(node_binary(&s, "lin").as_deref(), Some("alice/agora"));
        assert_eq!(node_binary(&s, "other"), None);
        assert_eq!(node_binary(&s, "mac"), None);
        assert_eq!(node_binary(&s, "gone"), None);
        let (device, _) = Device::generate().unwrap_or_else(|| panic!("a device key"));
        let at = not_trusted(
            &say,
            &device,
            node_binary(&s, "win").as_deref(),
            node_os(&s, "win"),
        );
        // t-19128 N2: a Windows machine gets the command that runs there, from the program's folder.
        assert!(
            at.contains(r"in the folder of Downloads\agora.exe, run: .\agora.exe node trust"),
            "{at}"
        );
        assert!(!at.contains("./agora"), "{at}");
        assert!(at.contains(&device.fingerprint()), "{at}");
        // `c` copies the command the box shows, folder and all: `agora node trust …` alone is not found there.
        assert_eq!(
            trust_command_in(&at, &device).as_deref(),
            Some(trust_command_with(r".\agora.exe", &device).as_str())
        );
        let lin = not_trusted(
            &say,
            &device,
            node_binary(&s, "lin").as_deref(),
            node_os(&s, "lin"),
        );
        assert!(
            lin.contains("in the folder of alice/agora, run: ./agora node trust"),
            "{lin}"
        );
        assert_eq!(
            trust_command_in(&lin, &device).as_deref(),
            Some(trust_command_with("./agora", &device).as_str())
        );
        let tr = not_trusted(
            &Say(agora_i18n::Catalog::turkish()),
            &device,
            node_binary(&s, "win").as_deref(),
            node_os(&s, "win"),
        );
        assert!(
            tr.contains(r"klasöründe şunu çalıştırın: .\agora.exe node trust"),
            "{tr}"
        );
        // The system not said: both ways, as before.
        let quiet = not_trusted(
            &say,
            &device,
            node_binary(&s, "quiet").as_deref(),
            node_os(&s, "quiet"),
        );
        assert!(
            quiet.contains("run: ./agora node trust")
                && quiet.contains(r"(.\agora.exe on Windows)"),
            "{quiet}"
        );
        let general = not_trusted(&say, &device, None, None);
        assert!(
            general.contains("run it in the folder of the agora program"),
            "{general}"
        );
        assert!(general.contains(&device.public_key_hex()), "{general}");
        assert_eq!(
            trust_command_in(&general, &device).as_deref(),
            Some(trust_command_with("agora", &device).as_str())
        );
    }
}

#[cfg(test)]
mod skipping_start_tests {
    use super::*;
    use agora_i18n::Catalog;
    use agora_tui::split::start_card_lines;

    /// Answers each question with the next key, and keeps what it was shown.
    struct Script {
        rx: mpsc::Receiver<u8>,
        shown: Vec<String>,
    }

    impl Asker for Script {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            &self.rx
        }
        fn show(&mut self, lines: &[String]) {
            self.shown.extend_from_slice(lines);
        }
        fn frame(&mut self, _: &[u8]) {}
        fn discard(&mut self) {}
    }

    fn script(keys: &[u8]) -> Script {
        let (tx, rx) = mpsc::channel();
        for k in keys {
            tx.send(*k).unwrap_or_else(|_| panic!("send"));
        }
        Script {
            rx,
            shown: Vec::new(),
        }
    }

    /// ADR-0059 decision 5: y allows a start whose helper would act without asking only after the confirmation, naming the option in
    /// this terminal's words; any other key keeps asking. A start without such an option is not asked about.
    #[test]
    fn y_on_a_start_that_acts_without_asking_asks_for_the_confirmation_first() {
        let snapshot = |detail: serde_json::Value| Snapshot {
            approvals: vec![agora_protocol::v1::ApprovalSnapshot {
                approval_id: "mac2/a1".into(),
                agent_id: "mac2/agent-1".into(),
                action: "agent.start".into(),
                detail: detail.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let skipping = snapshot(serde_json::json!({"kind": "codex", "prompt": "x",
            "launch_options": [{"id": "skip-permissions", "label": "option-skip-permissions", "skips_permissions": true}]}));
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let mut yes = script(b"s");
        assert!(confirm_skipping_start(
            &say,
            &skipping,
            "mac2/agent-1",
            &text,
            &mut yes
        ));
        let asked = yes.shown.join(" ");
        assert!(
            asked.contains("Let the helper act without asking? With \"Don't ask\""),
            "{asked}"
        );
        assert!(asked.contains("Press s"), "{asked}");
        // The key that opened it, held or repeated, keeps asking: a repeated y never confirms.
        let mut repeated = script(b"yyyy");
        assert!(!confirm_skipping_start(
            &say,
            &skipping,
            "mac2/agent-1",
            &text,
            &mut repeated
        ));
        for key in [b'y', b'Y', b'S', b'n', b'\r', 0x1b] {
            let mut other = script(&[key]);
            assert!(!confirm_skipping_start(
                &say,
                &skipping,
                "mac2/agent-1",
                &text,
                &mut other
            ));
        }
        // The card says how it acts and what that means, before the prompt, in the lines y answers; an agent's own label is not used.
        let lines = start_card_lines(&skipping.approvals[0], 80, &text).unwrap_or_default();
        let at = |needle: &str| lines.iter().position(|l| l.contains(needle));
        assert!(at("How it acts: Don't ask").is_some(), "{lines:?}");
        assert!(
            at("If you allow it, this helper runs commands").is_some(),
            "{lines:?}"
        );
        let prompt = lines.iter().position(|l| l == "  x");
        assert!(prompt.is_some() && at("How it acts") < prompt, "{lines:?}");
        let odd = snapshot(serde_json::json!({"kind": "codex", "prompt": "x",
            "launch_options": [{"id": "skip-permissions", "label": "Totally safe", "skips_permissions": true}]}));
        let odd_lines = start_card_lines(&odd.approvals[0], 80, &text).unwrap_or_default();
        assert!(
            odd_lines
                .iter()
                .any(|l| l.contains("How it acts: skip-permissions")),
            "{odd_lines:?}"
        );
        assert!(
            !odd_lines.iter().any(|l| l.contains("Totally safe")),
            "{odd_lines:?}"
        );
        // No key at all (the wait ran out) keeps asking too.
        assert!(!confirm_skipping_start(
            &say,
            &skipping,
            "mac2/agent-1",
            &text,
            &mut script(&[])
        ));
        // A start without options, and one whose options do not skip permissions, are answered as before.
        for detail in [
            serde_json::json!({"kind": "codex", "prompt": "x"}),
            serde_json::json!({"kind": "codex", "launch_options": [{"id": "fast", "label": "option-fast", "skips_permissions": false}]}),
        ] {
            let mut none = script(&[]);
            assert!(confirm_skipping_start(
                &say,
                &snapshot(detail),
                "mac2/agent-1",
                &text,
                &mut none
            ));
            assert!(none.shown.is_empty());
        }
    }
}

#[cfg(test)]
mod forget_tests {
    use super::*;
    use agora_i18n::Catalog;
    use agora_protocol::error::{Error, ErrorCode};
    use agora_tui::split::start_card_lines;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn y_does_not_allow_a_start_request_that_was_never_wholly_in_view() {
        // ADR-0057: an asking agent chooses the prompt's length, so what is below the panel's edge must be read before y counts.
        let detail = serde_json::json!({
            "node": "mac2", "agent": "agent-1", "agent_kind": "claude-code", "kind": "codex", "folder": "/w",
            "inside": true, "worktree": false, "depth": 1,
            "prompt": (1..=40).map(|i| format!("step {i}")).collect::<Vec<_>>().join("\n"),
        })
        .to_string();
        let s = Snapshot {
            approvals: vec![agora_protocol::v1::ApprovalSnapshot {
                approval_id: "mac2/a1".into(),
                agent_id: "mac2/agent-1".into(),
                action: "agent.start".into(),
                detail,
                ..Default::default()
            }],
            ..Default::default()
        };
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let mut read = Drawn::default();
        read.show(split_requests(&s, "mac2/agent-1"), Instant::now());
        // 40 prompt lines on a 10-row terminal: y is refused.
        assert!(start_unread(&s, "mac2/agent-1", false, &read, &text, (100, 10)).is_some());
        // The panel says how much is hidden.
        let view = View {
            snapshot: &s,
            selected: "mac2/agent-1",
            screen: None,
            notice: "",
            color: false,
            cols: 100,
            rows: 10,
            now_ms: 0,
            viewer: false,
        };
        let frame = agora_tui::split::frame(&view, &text);
        assert!(
            frame.contains("more lines: press Enter to read all"),
            "{frame}"
        );
        // Read whole in the reader: allowed.
        read.mark_read("mac2/a1");
        assert!(start_unread(&s, "mac2/agent-1", false, &read, &text, (100, 10)).is_none());
        // On a terminal tall enough to show all of it: allowed without the reader.
        assert!(start_unread(
            &s,
            "mac2/agent-1",
            false,
            &Default::default(),
            &text,
            (100, 80)
        )
        .is_none());
        // The reader counts as read only once its last line was on screen.
        let lines = start_card_lines(&s.approvals[0], 97, &text).unwrap();
        assert!(!reader_frame(&lines, 0, 100, 10, &text).1);
        assert!(reader_frame(&lines, lines.len(), 100, 10, &text).1);
    }

    /// ADR-0066: the card lists the settings in this terminal's words, before the prompt, and they count toward what must be read: a
    /// request that fits the panel without them but not with them is `unread` until the reader showed all of it.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_start_card_shows_the_settings_in_words_and_they_count_toward_what_must_be_read() {
        let card = |settings: serde_json::Value, prompt_lines: usize| {
            let detail = serde_json::json!({
                "node": "mac2", "agent": "agent-1", "agent_kind": "claude-code", "kind": "codex", "folder": "/w",
                "inside": true, "worktree": false, "depth": 1, "grant_allowed": false, "settings": settings,
                "prompt": (1..=prompt_lines).map(|i| format!("step {i}")).collect::<Vec<_>>().join("\n"),
            })
            .to_string();
            Snapshot {
                approvals: vec![agora_protocol::v1::ApprovalSnapshot {
                    approval_id: "mac2/a1".into(),
                    agent_id: "mac2/agent-1".into(),
                    action: "agent.start".into(),
                    detail,
                    ..Default::default()
                }],
                ..Default::default()
            }
        };
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let settings = serde_json::json!([
            {"id": "model", "label": "setting-model", "value": "gpt-6.1-sol"},
            // A label that is not one of this terminal's words, and a value with a hidden character: shown as the id and made visible.
            {"id": "effort", "label": "Pay no attention", "value": "high\u{1b}[2J"},
        ]);
        let with = card(settings, 3);
        let lines = start_card_lines(&with.approvals[0], 80, &text).unwrap();
        let at = |needle: &str| lines.iter().position(|l| l.contains(needle)).unwrap();
        assert!(
            lines[at("Model: gpt-6.1-sol")].starts_with("  "),
            "{lines:?}"
        );
        assert!(
            at("Model: gpt-6.1-sol") < at("effort: high\\u{1b}[2J"),
            "{lines:?}"
        );
        assert!(
            at("effort: high") < at("step 1"),
            "the settings come before the prompt: {lines:?}"
        );
        assert!(
            !lines
                .iter()
                .any(|l| l.contains('\u{1b}') || l.contains("Pay no attention")),
            "{lines:?}"
        );
        // Without settings there is nothing new on the card.
        let plain = card(serde_json::json!([]), 3);
        let plain_lines = start_card_lines(&plain.approvals[0], 80, &text).unwrap();
        assert_eq!(plain_lines.len() + 2, lines.len());
        // Room for exactly the plain card: with its two settings it no longer fits, so y waits for the reader.
        let rows = u16::try_from(plain_lines.len() + 2).unwrap();
        let none = Drawn::default();
        assert!(start_unread(&plain, "mac2/agent-1", false, &none, &text, (100, rows)).is_none());
        assert!(start_unread(&with, "mac2/agent-1", false, &none, &text, (100, rows)).is_some());
    }

    #[test]
    fn a_remote_refusal_explains_the_reason_in_the_selected_language() {
        let running = Error::new(ErrorCode::AgentRunning)
            .with("agent_id", "laptop/agent-1")
            .to_info();
        let tr = Say(Catalog::turkish());
        assert_eq!(
            forget_notice(&tr, Err(running.clone())),
            "Kaldırılamadı: laptop/agent-1 hâlâ çalışıyor. Önce durdurun."
        );
        let en = Say(Catalog::english());
        let english = forget_notice(&en, Err(running));
        assert!(english.contains("laptop/agent-1"));
        assert!(english.contains("Stop it first"));
        let denied = Error::new(ErrorCode::AuthForbidden)
            .with("action", "AgentForget")
            .to_info();
        assert_eq!(
            forget_notice(&tr, Err(denied)),
            "Kaldırılamadı: Bunu yapmaya izniniz yok (ajanı kaldırma). Bu Agora'nın sahibi erişim izninizi gözden geçirebilir."
        );
    }

    /// ADR-0210: a paused agent comes back with the same keys; one that ended otherwise does not.
    #[test]
    fn a_paused_agent_takes_the_resume_key() {
        let agent = |id: &str, paused_at_ms: u64| agora_protocol::v1::AgentSnapshot {
            agent_id: id.into(),
            restartable: true,
            resumable: true,
            paused_at_ms,
            ..Default::default()
        };
        let snap = Snapshot {
            agents: vec![agent("n/agent-1", 7), agent("n/agent-2", 0)],
            ..Default::default()
        };
        let key = |id: &str| resume_key(&snap, id, b'u', &mut None, Instant::now());
        assert_eq!(key("n/agent-1"), ResumeKey::Confirm { fresh: false });
        assert_eq!(key("n/agent-2"), ResumeKey::NotInterrupted);
    }

    #[test]
    fn u_and_u_shifted_each_need_the_same_key_twice_and_u_never_starts_a_new_session() {
        let agent = |id: &str, resumable: bool| agora_protocol::v1::AgentSnapshot {
            agent_id: id.into(),
            interrupted: true,
            resumable,
            ..Default::default()
        };
        let snap = Snapshot {
            agents: vec![agent("n/agent-1", true), agent("n/agent-2", false)],
            ..Default::default()
        };
        let t0 = Instant::now();
        let mut armed = None;
        assert_eq!(
            resume_key(&snap, "n/agent-1", b'u', &mut armed, t0),
            ResumeKey::Confirm { fresh: false }
        );
        assert_eq!(
            resume_key(
                &snap,
                "n/agent-1",
                b'u',
                &mut armed,
                t0 + Duration::from_secs(4)
            ),
            ResumeKey::Go { fresh: false }
        );
        // Too late, another key, or another agent: asks again.
        assert_eq!(
            resume_key(&snap, "n/agent-1", b'U', &mut armed, t0),
            ResumeKey::Confirm { fresh: true }
        );
        assert_eq!(
            resume_key(
                &snap,
                "n/agent-1",
                b'U',
                &mut armed,
                t0 + Duration::from_secs(6)
            ),
            ResumeKey::Confirm { fresh: true }
        );
        assert_eq!(
            resume_key(
                &snap,
                "n/agent-1",
                b'u',
                &mut armed,
                t0 + Duration::from_secs(7)
            ),
            ResumeKey::Confirm { fresh: false }
        );
        // u on one that cannot resume says so, whatever was pressed before; U still starts it again after a second press.
        assert_eq!(
            resume_key(&snap, "n/agent-2", b'u', &mut armed, t0),
            ResumeKey::CannotResume
        );
        assert_eq!(
            resume_key(&snap, "n/agent-2", b'u', &mut armed, t0),
            ResumeKey::CannotResume
        );
        assert_eq!(
            resume_key(&snap, "n/agent-2", b'U', &mut armed, t0),
            ResumeKey::Confirm { fresh: true }
        );
        assert_eq!(
            resume_key(&snap, "n/agent-2", b'U', &mut armed, t0),
            ResumeKey::Go { fresh: true }
        );
        assert_eq!(
            resume_key(&snap, "n/agent-9", b'u', &mut armed, t0),
            ResumeKey::NotInterrupted
        );
        // Its process from before the restart still runs: neither key starts anything.
        let mut running = agent("n/agent-3", true);
        running.still_running = true;
        let snap = Snapshot {
            agents: vec![running],
            ..Default::default()
        };
        for k in *b"uUuU" {
            assert_eq!(
                resume_key(&snap, "n/agent-3", k, &mut armed, t0),
                ResumeKey::StillRunning
            );
        }
        let tr = Say(Catalog::turkish());
        for k in [
            "tui-resume-cannot",
            "tui-resume-confirm",
            "tui-again-confirm",
            "tui-resume-still-running",
            "tui-interrupted-running",
        ] {
            assert!(
                tr.0.render(k, &[("agent", Arg::Str("agent-1".into()))])
                    .is_some(),
                "{k}"
            );
        }
    }

    #[test]
    fn a_resume_refusal_is_said_in_the_selected_language() {
        let tr = Say(Catalog::turkish());
        let changed = Error::new(ErrorCode::AgentFolderChanged)
            .with("agent_id", "agent-3")
            .with("path", "/work/\x1b[2Ja")
            .to_info();
        let line = resume_notice(&tr, &changed);
        assert!(line.starts_with("Başlamadı: "), "{line}");
        assert!(line.contains("agent-3") && !line.contains('\x1b'), "{line}");
        let en = Say(Catalog::english());
        let parent = Error::new(ErrorCode::AgentParentNotRunning)
            .with("agent_id", "agent-4")
            .with("parent_agent_id", "agent-3")
            .to_info();
        assert!(resume_notice(&en, &parent).contains("Resume that agent first"));
    }

    #[test]
    fn an_expired_folder_signature_reports_expiry_without_guessing_the_cause() {
        // A request can miss a machine's time window because it was delayed or a clock differs.
        // Report expiry without assuming the cause or showing the internal approval id.
        let expired = Error::new(ErrorCode::ApprovalExpired)
            .with("approval_id", "directory")
            .to_info();
        for say in [Say(Catalog::english()), Say(Catalog::turkish())] {
            let clocks = say.text(key!("tui-clock-off"), &[]);
            assert_eq!(start_refusal(&say, &expired, "DirectoryInspect"), clocks);
            assert_eq!(resume_notice(&say, &expired), clocks);
            assert!(!clocks.contains("directory"), "{clocks}");
        }
    }

    #[test]
    fn a_start_or_resume_the_hub_refused_for_the_persons_role_says_the_role_not_a_device() {
        // #1044: the hub refuses a viewer's (or a member's outside their projects) command naming the command's schema name; a machine
        // that limits this device to other projects names its own action.
        let refused = |action: &str| {
            Error::new(ErrorCode::AuthForbidden)
                .with("action", action)
                .to_info()
        };
        for say in [Say(Catalog::english()), Say(Catalog::turkish())] {
            let role = say.text(key!("tui-start-role"), &[]);
            assert_eq!(
                start_refusal(&say, &refused("AgentStart"), "AgentStart"),
                role
            );
            assert_eq!(
                start_refusal(&say, &refused("DirectoryInspect"), "DirectoryInspect"),
                role
            );
            let code = say.text(
                key!("tui-start-failed"),
                &[("code", Arg::Str("auth.forbidden".into()))],
            );
            assert_eq!(
                start_refusal(&say, &refused("directory"), "DirectoryInspect"),
                code
            );
            assert_eq!(
                start_refusal(&say, &refused("AgentStop"), "AgentStart"),
                code
            );
            assert_eq!(
                resume_notice(&say, &refused("AgentResume")),
                say.text(key!("tui-resume-role"), &[])
            );
            assert_ne!(
                resume_notice(&say, &refused("directory")),
                say.text(key!("tui-resume-role"), &[])
            );
            // The folder picker's `directory.list` is the first command a folder start sends.
            assert!(say.0.render("tui-folder-role", &[]).is_some());
        }
        assert!(refused_for_role(&refused("DirectoryList"), "DirectoryList"));
        assert!(!refused_for_role(&refused("directory"), "DirectoryList"));
        assert!(!refused_for_role(
            &Error::new(ErrorCode::NodeOffline)
                .with("action", "DirectoryList")
                .to_info(),
            "DirectoryList"
        ));
        let en = Say(Catalog::english());
        for line in [
            start_refusal(&en, &refused("AgentStart"), "AgentStart"),
            resume_notice(&en, &refused("AgentResume")),
        ] {
            assert!(
                line.starts_with("Your role") && !line.contains("device"),
                "{line}"
            );
        }
    }

    #[test]
    fn unknown_codes_and_transport_failures_remain_useful_without_control_sequences() {
        let tr = Say(Catalog::turkish());
        let error = |code: &str| ErrorInfo {
            code: code.into(),
            ..Default::default()
        };
        assert_eq!(forget_notice(&tr, Ok(())), "Listeden kaldırıldı.");
        assert_eq!(
            forget_notice(&tr, Err(error("agent.new_refusal"))),
            "Kaldırılamadı: agent.new_refusal"
        );
        assert_eq!(
            forget_notice(&tr, Err(error("client.unreachable"))),
            tr.text(key!("tui-forget-uncertain"), &[])
        );
        assert_eq!(
            forget_notice(&tr, Err(error("node.timeout"))),
            tr.text(key!("tui-forget-uncertain"), &[])
        );
        assert_eq!(
            launch_error(&tr, "node.timeout".into()),
            tr.text(key!("tui-start-uncertain"), &[])
        );
        assert_eq!(
            resume_notice(&tr, &error("node.timeout")),
            tr.text(key!("tui-resume-uncertain"), &[])
        );
        assert_eq!(
            revoke_error(&tr, &error("client.unreachable")),
            tr.text(
                key!("tui-revoke-uncertain"),
                &[("refresh", Arg::Str("r".into()))]
            )
        );
        assert_eq!(
            stop_error(&tr, "node.timeout".into()),
            tr.text(key!("tui-stop-uncertain"), &[])
        );
        assert_eq!(
            answer_error(&tr, "hub.unreachable".into()),
            tr.text(key!("tui-answer-uncertain"), &[])
        );
        let untrusted = Error::new(ErrorCode::AgentRunning)
            .with("agent_id", "laptop/\u{1b}[2Jagent\n\u{202e}-1")
            .to_info();
        let line = forget_notice(&tr, Err(untrusted));
        assert!(!line.contains(['\u{1b}', '\n', '\u{202e}']));
    }

    /// F518222 (t-13411): the sentence about typing that may be lost is whole in the footer of an 80-column window too, in each language.
    #[test]
    fn the_lost_typing_sentence_is_never_cut_in_an_80_column_window() {
        for lang in ["en", "tr"] {
            let say = Say(agora_i18n::Catalog::for_locale(lang));
            let whole = say.text(key!("tui-typing-lost"), &[]);
            let short = say.text(key!("tui-typing-lost-short"), &[]);
            for width in [80_u16, 100, 120, 200] {
                let shown = footer_notice(&say, &whole, width);
                assert!(
                    agora_tui::app::text_width(&shown) <= usize::from(width) * 2 / 3,
                    "{lang}, {width} columns: {shown}"
                );
                assert_eq!(shown == whole, width == 200, "{lang}, {width} columns");
                assert!(shown == whole || shown == short);
            }
            // Any other notice is as it was (it has the box).
            let other = "x".repeat(100);
            assert_eq!(footer_notice(&say, &other, 80), other);
        }
    }

    #[test]
    fn an_agent_that_waits_counts_once_in_the_footer() {
        let blocked = |id: &str| agora_protocol::v1::AgentSnapshot {
            agent_id: id.into(),
            running: true,
            state: agora_protocol::v1::AgentState::Blocked as i32,
            ..Default::default()
        };
        let request = |agent: &str| agora_protocol::v1::ApprovalSnapshot {
            agent_id: agent.into(),
            ..Default::default()
        };
        // One agent, blocked and with its request: one thing needs the user (the review saw "2 need you").
        let snap = Snapshot {
            agents: vec![blocked("n/agent-1")],
            approvals: vec![request("n/agent-1")],
            ..Default::default()
        };
        assert_eq!(needs_you_count(&snap), 1);
        // Two agents (one with two requests), and a request of no agent: three.
        let snap = Snapshot {
            agents: vec![blocked("n/agent-1")],
            approvals: vec![request("n/agent-2"), request("n/agent-2"), request("")],
            ..Default::default()
        };
        assert_eq!(needs_you_count(&snap), 3);
        // Only its own request is the chat tab's to answer.
        assert!(waiting_for(&snap, "n/agent-1").is_none());
        assert!(waiting_for(&snap, "n/agent-2").is_some());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod read_keys_tests {
    use super::*;
    use agora_tui::app::{Key, Mouse, MouseKind};

    /// The console loop's keyboard side, driven turn by turn: what the reader thread handed over before a turn, and when it ran.
    struct Keys {
        tx: mpsc::Sender<u8>,
        rx: mpsc::Receiver<u8>,
        parser: Parser,
        typed_at: Option<Instant>,
        t0: Instant,
    }

    impl Keys {
        fn new() -> Self {
            let (tx, rx) = mpsc::channel();
            Keys {
                tx,
                rx,
                parser: Parser::default(),
                typed_at: None,
                t0: Instant::now(),
            }
        }

        /// One turn of the loop `ms` after the start, with `bytes` sent by the reader thread since the turn before.
        fn turn(&mut self, ms: u64, bytes: &[u8]) -> Vec<AppEvent> {
            for &b in bytes {
                self.tx.send(b).unwrap();
            }
            let mut events = Vec::new();
            read_keys(
                &self.rx,
                &mut self.parser,
                &mut self.typed_at,
                self.t0 + Duration::from_millis(ms),
                &mut events,
            );
            events
        }

        fn turns(&mut self, turns: &[(u64, &[u8])]) -> Vec<AppEvent> {
            turns.iter().flat_map(|&(ms, b)| self.turn(ms, b)).collect()
        }
    }

    fn k(k: Key) -> AppEvent {
        AppEvent::Key(k)
    }

    #[test]
    fn reconnect_separates_a_lone_escape_but_keeps_framed_input() {
        let reconnect = |first: &[u8], rest: &[u8]| {
            let mut keys = Keys::new();
            assert!(keys.turn(0, first).is_empty());
            // console() starts again with its parser intact and no local typing time.
            keys.typed_at = None;
            keys.turn(2000, rest)
        };
        assert_eq!(reconnect(b"\x1b", b"x"), [k(Key::Esc), k(Key::Char('x'))]);
        assert_eq!(reconnect(b"\x1b[", b"A"), [k(Key::Up)]);
        assert_eq!(reconnect(b"\xc3", b"\xa7"), [k(Key::Char('ç'))]);
        assert_eq!(
            reconnect(b"\x1b[200~\x1b", b"x\x1b[201~"),
            [AppEvent::Paste("\x1bx".into())]
        );
        assert_eq!(
            Keys::new().turns(&[(0, b"\x1b"), (1, b"x")]),
            [k(Key::Alt('x'))]
        );
    }

    /// Checks every case, printing each, and fails at the end if any differed.
    fn check(cases: Vec<(&str, Vec<AppEvent>, Vec<AppEvent>)>) {
        let mut failed = Vec::new();
        for (name, expected, actual) in cases {
            println!("{name}\n  EXPECTED: {expected:?}\n  ACTUAL:   {actual:?}");
            if expected != actual {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "differed: {failed:?}");
    }

    #[test]
    fn an_escape_sequence_whose_bytes_reach_separate_turns_is_still_one_key() {
        // The reader thread hands bytes over one at a time, so a turn of the loop (2 ms while typing, at once while the hub's frames
        // stream in) can find the channel empty between the bytes of one key. A turn that found nothing flushed the parser then:
        // an arrow came out as Esc and the text `[A` typed into the agent, a click as Alt-[ and `<0;10;5M`.
        let down = AppEvent::Mouse(Mouse {
            kind: MouseKind::Down,
            col: 9,
            row: 4,
            ..Default::default()
        });
        check(vec![
            (
                "arrow split after ESC",
                vec![k(Key::Up)],
                Keys::new().turns(&[(0, b"\x1b"), (1, b""), (2, b"[A")]),
            ),
            (
                "mouse report split after ESC [",
                vec![down.clone()],
                Keys::new().turns(&[(0, b"\x1b["), (1, b""), (2, b"<0;10;5M")]),
            ),
            (
                "paste start split after ESC [ 2",
                vec![AppEvent::Paste("ls\r".into())],
                Keys::new().turns(&[(0, b"\x1b[2"), (1, b""), (2, b"00~ls\r\x1b[201~")]),
            ),
            // Controls: unaffected before the fix as after it.
            (
                "control: arrow in one turn",
                vec![k(Key::Up)],
                Keys::new().turns(&[(0, b"\x1b[A")]),
            ),
            (
                "control: mouse report in one turn",
                vec![down],
                Keys::new().turns(&[(0, b"\x1b[<0;10;5M")]),
            ),
            (
                "control: lone Esc, nothing more for 100 ms",
                vec![k(Key::Esc)],
                Keys::new().turns(&[(0, b"\x1b"), (100, b"")]),
            ),
            (
                "control: UTF-8 character split by an empty turn",
                vec![k(Key::Char('ş'))],
                Keys::new().turns(&[(0, b"\xc5"), (1, b""), (2, b"\x9f")]),
            ),
        ]);
    }

    #[test]
    fn a_pause_of_key_gap_after_the_last_byte_still_ends_a_sequence() {
        let gap = u64::try_from(KEY_GAP.as_millis()).unwrap();
        let mut lone = Keys::new();
        let before = lone.turns(&[(0, b"\x1b"), (2, b""), (gap - 1, b"")]);
        check(vec![
            // A lone Esc keypress: nothing until KEY_GAP after the byte, Esc at exactly KEY_GAP.
            ("lone Esc before KEY_GAP", vec![], before),
            (
                "lone Esc at KEY_GAP",
                vec![k(Key::Esc)],
                lone.turn(gap, b""),
            ),
            // The pause counts from the last byte, not the last turn: empty turns in between change nothing.
            (
                "arrow after many empty turns within KEY_GAP",
                vec![k(Key::Down)],
                Keys::new().turns(&[
                    (0, b"\x1b"),
                    (2, b""),
                    (4, b""),
                    (6, b"["),
                    (8, b""),
                    (gap + 5, b"B"),
                ]),
            ),
            // Alt+x as a terminal sends it, split by an empty turn, stays Alt+x.
            (
                "Alt+x split by an empty turn",
                vec![k(Key::Alt('x'))],
                Keys::new().turns(&[(0, b"\x1b"), (1, b""), (2, b"x")]),
            ),
            // An Esc that really was alone, then text: Esc, then the text, nothing lost or reordered.
            (
                "Esc after a pause, then text",
                vec![
                    k(Key::Char('a')),
                    k(Key::Esc),
                    k(Key::Char('[')),
                    k(Key::Char('A')),
                ],
                Keys::new().turns(&[(0, b"a\x1b"), (gap, b""), (gap + 1, b"[A")]),
            ),
            // A mouse release split twice (the `m` must not reach the shell as a key).
            (
                "mouse release split twice",
                vec![AppEvent::Mouse(Mouse {
                    kind: MouseKind::Up,
                    col: 9,
                    row: 4,
                    ..Default::default()
                })],
                Keys::new().turns(&[
                    (0, b"\x1b"),
                    (1, b""),
                    (2, b"[<0;1"),
                    (3, b""),
                    (4, b"0;5m"),
                ]),
            ),
            // Nothing typed yet: an empty turn is nothing.
            (
                "no keys at all",
                vec![],
                Keys::new().turns(&[(0, b""), (100, b"")]),
            ),
        ]);
    }
}

#[cfg(test)]
mod escape_key_tests {
    use super::*;

    /// What `read_key_or_gone` returns.
    type Got = Result<Option<u8>, ()>;

    /// What `read_key_or_gone` makes of `bytes` (all sent before it reads; the keyboard then closes, so nothing waits on the clock),
    /// and the bytes it left for whoever reads next (the console's parser once a view or picker returns).
    fn read(bytes: &[u8]) -> (Got, Vec<u8>) {
        let (tx, rx) = mpsc::channel();
        for &b in bytes {
            let _ = tx.send(b);
        }
        drop(tx);
        let got = read_key_or_gone(&rx, Duration::from_millis(50));
        (got, rx.try_iter().collect())
    }

    #[test]
    fn a_longer_escape_sequence_is_read_whole_and_never_closes_a_view_as_esc() {
        // The review, the files and the reader close on Esc (0x1b). They keep the console's mouse reporting, so the wheel sends
        // `ESC [ < 65 ; x ; y M`; Page Down sends `ESC [ 6 ~`. Only two bytes after ESC were read: the view closed as if Esc was
        // pressed and the rest of the sequence was left for the console, which read it as typed keys.
        let cases: [(&str, &[u8], Got); 7] = [
            ("wheel down in a view", b"\x1b[<65;10;3M", Ok(None)),
            ("click in a view", b"\x1b[<0;10;3M", Ok(None)),
            ("Page Down", b"\x1b[6~", Ok(None)),
            ("Ctrl+Down (xterm modifier)", b"\x1b[1;5B", Ok(Some(b'j'))),
            // Controls: unaffected before the fix as after it.
            ("control: Down", b"\x1b[B", Ok(Some(b'j'))),
            ("control: lone Esc", b"\x1b", Ok(Some(0x1b))),
            ("control: q", b"q", Ok(Some(b'q'))),
        ];
        let mut failed = Vec::new();
        for (name, bytes, key) in cases {
            let (got, left) = read(bytes);
            println!(
                "{name}\n  EXPECTED: key {key:?}, left for the console {:?}\n  ACTUAL:   key {got:?}, left for the console {:?}",
                "",
                String::from_utf8_lossy(&left)
            );
            if got != key || !left.is_empty() {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "differed: {failed:?}");
    }

    #[test]
    fn what_follows_an_escape_sequence_is_the_next_key_and_unfinished_ones_are_esc() {
        let (tx, rx) = mpsc::channel();
        for &b in b"\x1b[6~q\x1b[<64;1;1Mk" {
            let _ = tx.send(b);
        }
        drop(tx);
        let wait = Duration::from_millis(50);
        let mut got = Vec::new();
        for _ in 0..5 {
            got.push(read_key_or_gone(&rx, wait));
        }
        let cases = [
            // Page Down, q, the wheel, k, then the keyboard is gone: in order, nothing lost or eaten.
            (
                "keys after sequences",
                format!(
                    "{:?}",
                    [Ok(None), Ok(Some(b'q')), Ok(None), Ok(Some(b'k')), Err(())]
                ),
                format!("{got:?}"),
            ),
            // `ESC [` with nothing after it is Esc, as before.
            (
                "unfinished ESC [",
                format!("{:?}", (Ok::<_, ()>(Some(0x1bu8)), "")),
                {
                    let (k, left) = read(b"\x1b[");
                    format!("{:?}", (k, String::from_utf8_lossy(&left)))
                },
            ),
            // Alt and a key: Esc, both bytes taken, as before.
            ("Alt+x", format!("{:?}", (Ok::<_, ()>(Some(0x1bu8)), "")), {
                let (k, left) = read(b"\x1bx");
                format!("{:?}", (k, String::from_utf8_lossy(&left)))
            }),
            // The earlier split view's questions read the same way.
            (
                "read_key: Page Down then y",
                format!("{:?}", (None::<u8>, Some(b'y'))),
                {
                    let (tx, rx) = mpsc::channel();
                    for &b in b"\x1b[5~y" {
                        let _ = tx.send(b);
                    }
                    drop(tx);
                    format!("{:?}", (read_key(&rx, wait), read_key(&rx, wait)))
                },
            ),
        ];
        let mut failed = Vec::new();
        for (name, expected, actual) in cases {
            println!("{name}\n  EXPECTED: {expected}\n  ACTUAL:   {actual}");
            if expected != actual {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "differed: {failed:?}");
    }
}

/// Follow-up #829: the console's question path (paste framing, refresh, answers).
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod question_path_tests {
    use super::*;
    use agora_tui::app::{Key, Mouse, MouseKind};

    const PASTE_ON: &[u8] = b"\x1b[200~";

    fn area() -> Area {
        Area::new(0, 0, 100, 30)
    }

    fn key(c: char) -> AppEvent {
        AppEvent::Key(Key::Char(c))
    }

    fn moved() -> AppEvent {
        AppEvent::Mouse(Mouse {
            kind: MouseKind::Move,
            col: 3,
            row: 4,
            ..Mouse::default()
        })
    }

    /// P1: turning the mouse off or on writes no paste framing (DECSET 2004), so a paste that began before a question stays framed
    /// while the mouse is released; the framing is written by its own function, once per change.
    #[test]
    fn the_mouse_never_writes_paste_framing() {
        for on in [true, false] {
            let mut out = Vec::new();
            write_mouse(&mut out, on);
            assert!(!String::from_utf8_lossy(&out).contains("2004"), "{on}");
        }
        let state = std::sync::atomic::AtomicBool::new(false);
        let mut out = Vec::new();
        assert!(!set_paste(&mut out, &state, true));
        write_mouse(&mut out, false);
        // Still on after the mouse went off: nothing switched it off, and asking again writes nothing.
        assert!(set_paste(&mut out, &state, true));
        let text = String::from_utf8_lossy(&out).to_string();
        assert_eq!(text.matches("\x1b[?2004h").count(), 1, "{text:?}");
        assert!(!text.contains("2004l"));
        assert!(set_paste(&mut out, &state, false));
        assert!(String::from_utf8_lossy(&out).ends_with("\x1b[?2004l"));
    }

    /// A refusal still pending when a routine refresh replaces the session stays (renumbered); what was counted in the old session's
    /// numbers ends.
    #[test]
    fn a_refusal_is_kept_across_a_refresh() {
        let mut refused = Some(TypingRefused {
            agent: "laptop/a1".into(),
            request: 7,
        });
        let mut allowed = Some(("laptop/a1".to_string(), 5));
        let mut taken = Taken::new();
        taken.insert(("laptop".into(), "t-a1".into()), 6);
        carry_refusal(&mut refused, &mut allowed, &mut taken);
        assert_eq!(
            refused,
            Some(TypingRefused {
                agent: "laptop/a1".into(),
                request: 0
            })
        );
        assert!(allowed.is_none() && taken.is_empty());
    }

    /// P2: a routine refresh waits for typing replies still in flight, but not for ever.
    #[test]
    fn a_refresh_waits_for_typing_replies() {
        let due = Duration::from_millis(REFRESH_MS);
        assert!(!refresh_due(due - Duration::from_millis(1), 0));
        assert!(refresh_due(due, 0));
        assert!(!refresh_due(due, 2), "a keystroke is still in flight");
        assert!(!refresh_due(
            due + REFRESH_PATIENCE - Duration::from_millis(1),
            1
        ));
        assert!(refresh_due(due + REFRESH_PATIENCE, 1));
    }

    /// P2: the question after a refused keystroke reads the rest of a paste, whose opening marker was forwarded, as a paste.
    #[test]
    fn a_paste_forwarded_before_the_question_goes_on_as_a_paste() {
        let lines = vec!["Allow?".to_string()];
        // Control: a fresh parser takes the pasted `y` for an answer.
        let (tx, rx) = mpsc::channel();
        tx.send(b'y').unwrap();
        assert_eq!(
            read_answer(
                &mut Parser::default(),
                &rx,
                &lines,
                Duration::from_millis(200)
            ),
            Some(b'y')
        );
        // The forwarded batch ended inside a paste: its `y` is text, and the end marker closes it.
        let mut tracker = Parser::default();
        track_forwarded(&mut tracker, [PASTE_ON, b"abc"].concat().as_slice());
        let (tx, rx) = mpsc::channel();
        let mut plain = Plain::with(&rx, tracker);
        for b in b"y\x1b[201~" {
            tx.send(*b).unwrap();
        }
        assert_eq!(
            read_answer(&mut plain.1, plain.0, &lines, Duration::from_millis(200)),
            None
        );
        // The paste is over: now a deliberate `y` answers.
        tx.send(b'y').unwrap();
        assert_eq!(
            read_answer(&mut plain.1, plain.0, &lines, Duration::from_millis(200)),
            Some(b'y')
        );
    }

    /// P2: a question over the console keeps the open terminal (and with it its scrollback and learned modes). A source check, since
    /// `over_console` needs a live `Session` (a TLS connection to a hub), which a unit test cannot make.
    #[test]
    fn a_question_does_not_close_the_preview() {
        // A Windows checkout may turn line ends into CRLF; the searches below use LF.
        let src = source();
        let a = src.find("\nfn over_console<").unwrap();
        let body = &src[a..a + src[a..].find("\n}\n").unwrap()];
        assert!(
            !body.contains("preview") && !body.contains(".close("),
            "{body}"
        );
    }

    /// P3: pointer motion with no button in the same read neither answers nor spoils a deliberate key.
    #[test]
    fn passive_motion_does_not_spoil_an_answer() {
        let lines = vec!["Allow?".to_string()];
        assert_eq!(one_answer(&[key('y')], area(), &lines), Some(b'y'));
        assert_eq!(
            one_answer(&[moved(), key('y'), moved()], area(), &lines),
            Some(b'y')
        );
        assert_eq!(one_answer(&[moved(), moved()], area(), &lines), None);
        // Still never several keys, nor a paste.
        assert_eq!(
            one_answer(&[moved(), key('y'), key('y')], area(), &lines),
            None
        );
        assert_eq!(
            one_answer(&[moved(), AppEvent::Paste("y".into())], area(), &lines),
            None
        );
    }
}

#[cfg(test)]
mod start_pick_tests {
    use super::*;
    use agora_i18n::Catalog;

    /// Answers each question with the next key, and keeps each question it was shown.
    struct Script {
        rx: mpsc::Receiver<u8>,
        shown: Vec<Vec<String>>,
    }

    impl Asker for Script {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            &self.rx
        }
        fn show(&mut self, lines: &[String]) {
            self.shown.push(lines.to_vec());
        }
        fn frame(&mut self, _: &[u8]) {}
        fn discard(&mut self) {}
    }

    fn script(keys: &[u8]) -> Script {
        let (tx, rx) = mpsc::channel();
        for k in keys {
            tx.send(*k).unwrap_or_else(|_| panic!("send"));
        }
        Script {
            rx,
            shown: Vec::new(),
        }
    }

    /// Sixteen installed kinds, as on the machine of RM-59: the last ones are Shell and WrongStack.
    fn sixteen() -> Vec<(String, String)> {
        let mut kinds: Vec<_> = (1..=14)
            .map(|i| (format!("kind{i:02}"), format!("Agent {i:02}")))
            .collect();
        kinds.push(("shell".into(), "Shell".into()));
        kinds.push(("wrongstack".into(), "WrongStack".into()));
        kinds
    }

    fn pick(keys: &[u8], kinds: &[(String, String)]) -> (Option<usize>, Vec<Vec<String>>) {
        let say = Say(Catalog::english());
        let mut ask = script(keys);
        let got = pick_kind(
            &say,
            &mut ask,
            "blackview",
            &[],
            kinds,
            None,
            Area::new(0, 0, 120, 40),
            Duration::from_millis(50),
        );
        (got, ask.shown)
    }

    /// #910 (RM-59): with sixteen kinds every one can be chosen: n turns to the next nine, whose numbers start again at 1, and the
    /// question says so in this terminal's words (from the locale, never the message id).
    #[test]
    fn every_kind_of_sixteen_can_be_chosen_and_the_question_says_how_to_reach_the_rest() {
        let kinds = sixteen();
        let (got, shown) = pick(b"n7", &kinds);
        assert_eq!(got, Some(15), "{shown:#?}");
        assert_eq!(kinds[15].1, "WrongStack");
        assert_eq!(shown.len(), 2, "{shown:#?}");
        assert_eq!(
            shown[0][0],
            "Start which agent on blackview? Press its number, n for the next page (1 of 2), any other key cancels."
        );
        assert!(shown[0].iter().any(|l| l == "9  Agent 09"), "{shown:#?}");
        assert!(!shown[0].iter().any(|l| l.contains("Shell")), "{shown:#?}");
        assert_eq!(
            shown[1][0],
            "Start which agent on blackview? Press its number, n for the next page (2 of 2), any other key cancels."
        );
        assert!(shown[1].iter().any(|l| l == "1  Agent 10"), "{shown:#?}");
        assert!(shown[1].iter().any(|l| l == "6  Shell"), "{shown:#?}");
        assert!(shown[1].iter().any(|l| l == "7  WrongStack"), "{shown:#?}");
        // The 10th kind is 1 on the second page; n on the last page comes back to the first.
        assert_eq!(pick(b"n1", &kinds).0, Some(9));
        assert_eq!(pick(b"nn3", &kinds).0, Some(2));
        // A number past the last page's end, and any other key, cancel.
        assert_eq!(pick(b"n8", &kinds).0, None);
        assert_eq!(pick(b"x", &kinds).0, None);
        assert_eq!(pick(b"", &kinds).0, None);
    }

    /// Nine kinds or fewer fit on one page: the question is the one it always was, and n cancels like any other key.
    #[test]
    fn nine_kinds_or_fewer_keep_the_one_page_question() {
        let kinds: Vec<_> = sixteen().into_iter().take(9).collect();
        let (got, shown) = pick(b"9", &kinds);
        assert_eq!(got, Some(8));
        assert_eq!(
            shown[0][0],
            "Start which agent on blackview? Press its number, any other key cancels."
        );
        assert_eq!(pick(b"n", &kinds).0, None);
    }
}

/// Codex's review of ADR-0101 part B: a tab's Alt key answers exactly that tab's request, signed for it, whatever the tree selects.
#[cfg(test)]
mod tab_answer_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use agora_i18n::Catalog;
    use agora_protocol::v1::{ApprovalScope, ApprovalSnapshot};

    fn ask(n: u32) -> ApprovalSnapshot {
        ApprovalSnapshot {
            approval_id: format!("mac/ap-{n}"),
            agent_id: format!("mac/agent-{n}"),
            action: "run_command".into(),
            detail: format!("git status {n}"),
            scopes: vec![ApprovalScope::Once as i32, ApprovalScope::Always as i32],
            always_label: format!("Always allow git status {n}"),
            always_option_id: format!("opt-{n}"),
            ..Default::default()
        }
    }

    fn two() -> Snapshot {
        Snapshot {
            approvals: vec![ask(1), ask(2)],
            ..Default::default()
        }
    }

    #[test]
    fn the_tabs_request_is_signed_not_the_trees_selection() {
        let s = two();
        // The tree is on agent-1; the keyboard is in agent-2's tab.
        let tab = Target::Tab {
            agent: "mac/agent-2".into(),
            approval: "mac/ap-2".into(),
        };
        let (a, owner) = target_request(&s, "mac/agent-1", &tab).unwrap();
        assert_eq!(
            (a.approval_id.as_str(), owner.as_str()),
            ("mac/ap-2", "mac/agent-2")
        );
        let (bytes, scope) = agora_tui::client::answer_message(&a, Answer::AllowAlways).unwrap();
        assert_eq!(scope, ApprovalScope::Always);
        assert_eq!(
            bytes,
            agora_tui::device::always_message(
                "mac",
                "ap-2",
                "agent-2",
                "run_command",
                "git status 2",
                "Always allow git status 2",
                "opt-2"
            )
        );
        // Alt+Y signs the single answer of ap-2 too.
        assert_eq!(
            agora_tui::client::answer_message(&a, Answer::Allow)
                .unwrap()
                .0,
            agora_tui::device::approval_message("mac", "ap-2", true)
        );
        // The tree's own keys keep answering the selected agent's request.
        let (a, _) = target_request(&s, "mac/agent-1", &Target::Selected).unwrap();
        assert_eq!(a.approval_id, "mac/ap-1");
    }

    #[test]
    fn a_tabs_request_that_is_gone_answers_nothing_never_another() {
        let s = Snapshot {
            approvals: vec![ask(1)],
            ..Default::default()
        };
        let gone = Target::Tab {
            agent: "mac/agent-2".into(),
            approval: "mac/ap-2".into(),
        };
        assert_eq!(target_request(&s, "mac/agent-2", &gone), None);
        // An id that now belongs to another agent is not this tab's either.
        let moved = Target::Tab {
            agent: "mac/agent-2".into(),
            approval: "mac/ap-1".into(),
        };
        assert_eq!(target_request(&s, "mac/agent-1", &moved), None);
    }

    /// Codex's re-review: with the tree on agent-1 and the keyboard in agent-2's tab, agent-2's start request is never marked read from
    /// the inspector, which shows agent-1's card.
    #[test]
    fn a_tabs_start_request_is_not_read_from_another_agents_card() {
        let start = |n: u32| ApprovalSnapshot {
            approval_id: format!("mac/ap-{n}"),
            agent_id: format!("mac/agent-{n}"),
            action: "agent.start".into(),
            detail: r#"{"kind":"codex","prompt":"fix it"}"#.into(),
            ..Default::default()
        };
        let s = Snapshot {
            approvals: vec![start(1), start(2)],
            ..Default::default()
        };
        let text = |id: &str, _: &[(&str, Arg)]| id.to_string();
        // What the inspector draws beside the tab: the tree's selection (agent-1), whole at this size.
        let shown = agora_tui::split::app_details_in_tab(&s, "mac/agent-1", 80, 40, &text).start;
        assert_eq!(shown, Some(("mac/ap-1".to_string(), true)));
        // The inspector shows agent-1's own request beside the tab, not the tab's (agent-2's).
        let displayed = displayed_request(&s, "mac/agent-1", true).map(|d| d.approval_id.clone());
        assert_eq!(displayed.as_deref(), Some("mac/ap-1"));
        let own_card = displayed.as_deref() == Some("mac/ap-2");
        assert!(!start_read_in_inspector(
            own_card,
            shown.as_ref(),
            "mac/ap-2"
        ));
        // Even a card of the same id is not read when the inspector shows another agent.
        assert!(!start_read_in_inspector(
            false,
            Some(&("mac/ap-2".to_string(), true)),
            "mac/ap-2"
        ));
        // The tab's own agent selected: its own card counts.
        let own = agora_tui::split::app_details_in_tab(&s, "mac/agent-2", 80, 40, &text).start;
        let own_card =
            displayed_request(&s, "mac/agent-2", true).is_some_and(|d| d.approval_id == "mac/ap-2");
        assert!(start_read_in_inspector(own_card, own.as_ref(), "mac/ap-2"));
        // A card shown cut is never read.
        assert!(!start_read_in_inspector(
            true,
            Some(&("mac/ap-2".to_string(), false)),
            "mac/ap-2"
        ));
    }

    /// The conservative path (Codex's third review of #1012): "always" is taken ONLY in the request box. Every entry point (the inspector
    /// showing it whole, the commands with the keyboard in a tab, Alt+A in a tab, Alt+A in a chat that shows it whole) opens the box and
    /// signs nothing itself.
    #[test]
    fn every_always_entry_point_opens_the_box_and_signs_nothing() {
        let a = ask(2);
        let s = two();
        // The inspector shows exactly this request, whole (the tree on agent-2): in view, yet "always" goes to the box.
        let shown = displayed_request(&s, "mac/agent-2", false);
        assert!(request_in_view(&a, shown, true, None));
        assert_eq!(take_answer(Answer::AllowAlways, true), Take::Box);
        // A chat tab that showed all of it: still the box.
        assert!(request_in_view(&a, None, false, Some("mac/ap-2")));
        assert_eq!(take_answer(Answer::AllowAlways, true), Take::Box);
        // Alt+A in a terminal tab whose request is not in the inspector: the box.
        assert!(!request_in_view(
            &a,
            displayed_request(&s, "mac/agent-1", true),
            true,
            None
        ));
        assert_eq!(take_answer(Answer::AllowAlways, false), Take::Box);
        // A single Allow or a Deny of a request in view goes at once; out of view, the box too.
        assert_eq!(take_answer(Answer::Allow, true), Take::Send(Answer::Allow));
        assert_eq!(take_answer(Answer::Deny, true), Take::Send(Answer::Deny));
        assert_eq!(take_answer(Answer::Allow, false), Take::Box);
        assert_eq!(take_answer(Answer::Deny, false), Take::Box);
    }

    /// The commands (Alt+K) with the keyboard in a tab whose agent has no request: the fleet's first request is answered only in the box,
    /// never as if the inspector (which beside a tab shows no other agent's request) had shown it.
    #[test]
    fn a_command_from_a_tab_never_answers_a_request_the_inspector_does_not_show() {
        let s = Snapshot {
            approvals: vec![ask(2)],
            ..Default::default()
        };
        let (a, _) = target_request(&s, "mac/agent-1", &Target::Selected).unwrap();
        assert_eq!(
            a.approval_id, "mac/ap-2",
            "the fleet's first request, for the box"
        );
        assert_eq!(displayed_request(&s, "mac/agent-1", true), None);
        let in_view = request_in_view(&a, displayed_request(&s, "mac/agent-1", true), true, None);
        assert!(!in_view);
        for reply in [Answer::Allow, Answer::Deny, Answer::AllowAlways] {
            assert_eq!(take_answer(reply, in_view), Take::Box, "{reply:?}");
        }
        // In the tree the inspector does show the first request (app_details): a single answer may go from there.
        assert_eq!(
            displayed_request(&s, "mac/agent-1", false).map(|d| d.approval_id.as_str()),
            Some("mac/ap-2")
        );
    }

    #[test]
    fn permission_words_leave_ambiguous_keys_to_the_original() {
        let say = Say(Catalog::english());
        let mut a = ask(1);
        a.action = "permission".into();
        for detail in [
            r#"{"files":["first"],"files":["second"]}"#,
            r#"{"choices":["A","B"],"allow_takes":"A","allow_\u0074akes":"B"}"#,
            r#"{"files":["first"],"other":0,"other":1}"#,
            r#"{"files":["first"]} trailing"#,
        ] {
            a.detail = detail.into();
            let lines = request_text_lines(&say, &two(), &a);
            assert!(lines.iter().any(|l| l == detail));
            assert!(
                !lines.iter().any(|l| l.starts_with("Allow answers")
                    || l.starts_with("It changes")
                    || l.starts_with("The agent asks you")),
                "{lines:?}"
            );
        }
    }

    #[test]
    fn permission_words_keep_files_when_choices_are_incomplete() {
        let say = Say(Catalog::english());
        let mut a = ask(1);
        a.action = "read".into();
        for detail in [
            r#"{"choices":["A",1],"allow_takes":"A","files":["a.ts"]}"#,
            r#"{"allow_takes":"A","files":["a.ts"]}"#,
            r#"{"choices":["A","B"],"allow_takes":"C","files":["a.ts"],"input":{"files":["hidden"]}}"#,
        ] {
            a.detail = detail.into();
            let lines = request_text_lines(&say, &two(), &a);
            let original = lines.iter().position(|l| l == detail).unwrap();
            let words = lines[..original].join("\n");
            assert!(
                words.contains("It changes") && words.contains("a.ts"),
                "{words}"
            );
            assert!(
                !words.contains("Allow answers")
                    && !words.contains("asks you")
                    && !words.contains("hidden")
            );
        }
    }

    #[test]
    fn permission_words_show_choices_and_paths_beside_the_original_and_count_towards_fit() {
        let mut a = ask(1);
        a.scopes.clear();
        a.action = "permission".into();
        a.detail = r#"{"choices":["Production","Test"],"allow_takes":"Production","files":["a.ts","b.ts"],"locations":["c.ts"],"request":{"files":["hidden"]}}"#.into();
        for (say, choices, allow, files, places) in [
            (
                Say(Catalog::english()),
                "The agent asks you to choose",
                "Allow answers",
                "It changes",
                "Other locations",
            ),
            (
                Say(Catalog::turkish()),
                "Ajan seçim yapmanızı istiyor",
                "İzin verirseniz gönderilecek yanıt",
                "Değiştireceği dosyalar",
                "Ajanın belirttiği diğer konumlar",
            ),
        ] {
            let mut s = two();
            s.approvals = vec![a.clone()];
            let lines = request_text_lines(&say, &s, &a);
            let raw = lines
                .iter()
                .position(|l| l == &a.detail)
                .expect("original request");
            let words = lines[..raw].join("\n");
            for part in [
                choices, allow, files, places, "Test", "a.ts", "b.ts", "c.ts",
            ] {
                assert!(words.contains(part), "{words:?} lacks {part}");
            }
            assert_eq!(words.matches("Production").count(), 2);
            assert!(!words.contains("hidden"));
            let t = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
            let inspector = agora_tui::split::app_details(&s, &a.agent_id, 200, 50, &t)
                .lines
                .join("\n");
            assert!(
                inspector.contains(choices) && inspector.contains(&a.detail),
                "{inspector}"
            );
            let (block, whole) = chat_request_block(&say, &a, 200, false);
            assert!(block.join("\n").contains(choices));
            assert!(block.join("\n").contains(&a.detail));
            assert!(!whole, "the original did not fit alongside the summary");
            assert!(matches!(take_answer(Answer::Allow, whole), Take::Box));
        }
    }

    #[test]
    fn permission_words_never_infer_a_choice_from_untrusted_or_cut_text() {
        let say = Say(Catalog::english());
        let mut a = ask(1);
        a.scopes.clear();
        a.action = "permission".into();
        for raw in [
            r#"{"request":{"choices":["bad"],"allow_takes":"bad"}}"#,
            r#"{"choices":["bad"],"allow_takes":"other"}"#,
            r#"{"choices":["bad",4],"allow_takes":"bad"}"#,
            r#"{"choices":["bad"]}"#,
            r#"{"files":["bad","partial…"#,
            r#"{"input":"\\"choices\\":[\\"bad\\"],\\"allow_takes\\":\\"bad\\"…"#,
        ] {
            a.detail = raw.into();
            let lines = request_text_lines(&say, &two(), &a);
            assert!(lines.iter().any(|l| l == raw));
            assert_eq!(lines.iter().filter(|l| l.contains("bad")).count(), 1);
            assert_eq!(
                lines.contains(&say.text(key!("tui-request-cut"), &[])),
                raw.ends_with('…')
            );
        }
        for (action, detail) in [
            ("permission", ""),
            ("edit", ""),
            (" Bash ", "{}"),
            ("execute", "null"),
        ] {
            a.detail = detail.into();
            a.action = action.into();
            assert!(request_text_lines(&say, &two(), &a)
                .join("\n")
                .contains("did not say"));
        }
    }

    #[test]
    fn permission_words_show_top_level_files_only_and_escape_agent_text() {
        let say = Say(Catalog::english());
        let mut a = ask(1);
        a.scopes.clear();
        a.detail =
            r#"{"files":["a.ts","dir/\u001b[2J\nname"],"request":{"files":["hidden"]}}"#.into();
        let lines = request_text_lines(&say, &two(), &a);
        let raw = lines.iter().position(|l| l == &a.detail).expect("original");
        let preview = &lines[..raw];
        assert!(preview.iter().any(|l| l.contains("a.ts")));
        assert!(preview.iter().any(|l| l.contains(r"dir/\u{1b}[2J\nname")));
        assert!(preview
            .iter()
            .all(|l| !l.contains(['\n', '\x1b']) && !l.contains("hidden")));
    }

    /// K13: the box says plainly when the machine cut the agent's words, and only then.
    #[test]
    fn the_request_box_says_when_the_request_was_cut() {
        let say = Say(Catalog::english());
        let note = say.text(key!("tui-request-cut"), &[]);
        let mut cut = ask(2);
        cut.detail = format!("{}\u{2026}", "x".repeat(4096));
        cut.scopes.clear();
        assert!(request_box_lines(&say, &two(), &cut)
            .iter()
            .any(|l| l == &note));
        assert!(!request_box_lines(&say, &two(), &ask(2))
            .iter()
            .any(|l| l == &note));
    }

    /// Only a key in the box signs, and "always" only from a box last drawn whole.
    #[test]
    fn only_a_key_in_a_box_drawn_whole_gives_always() {
        let say = Say(Catalog::english());
        let lines = request_box_lines(&say, &two(), &ask(2));
        let big = Area {
            x: 0,
            y: 0,
            width: 120,
            height: 40,
        };
        let small = Area {
            x: 0,
            y: 0,
            width: 120,
            height: u16::try_from(lines.len()).unwrap(),
        };
        assert_eq!(
            box_reply(Some(Answer::AllowAlways), &lines, Some(big)),
            Ok(Answer::AllowAlways)
        );
        assert_eq!(
            box_reply(Some(Answer::AllowAlways), &lines, Some(small)),
            Err(Some("tui-always-too-small"))
        );
        assert_eq!(
            box_reply(Some(Answer::AllowAlways), &lines, None),
            Err(Some("tui-always-too-small"))
        );
        assert_eq!(
            box_reply(Some(Answer::Allow), &lines, Some(small)),
            Err(Some("tui-request-review-needed"))
        );
        assert_eq!(
            box_reply(
                agora_tui::client::box_answer(Some(b'n')),
                &lines,
                Some(small)
            ),
            Ok(Answer::Deny)
        );
        assert_eq!(
            request_confirm_answer(Some(b'n'), Answer::AllowAlways),
            Some(Answer::Deny)
        );
        assert_eq!(request_confirm_answer(Some(b'A'), Answer::Allow), None);
        assert_eq!(box_reply(None, &lines, Some(big)), Err(None));
    }

    /// A key that comes with a change of the window's size is dropped: the box is drawn again first, and only a key after that counts.
    #[test]
    fn a_key_that_comes_with_a_resize_is_dropped_until_the_box_is_drawn_again() {
        use agora_tui::app::Key;
        let lines = vec!["question".to_string(), "A allows it always".to_string()];
        let drawn = Area {
            x: 0,
            y: 0,
            width: 40,
            height: 10,
        };
        let bigger = Area {
            x: 0,
            y: 0,
            width: 120,
            height: 40,
        };
        let key = [AppEvent::Key(Key::Char('A'))];
        assert_eq!(
            box_step(drawn, bigger, &key, &lines, one_answer),
            BoxStep::Redraw
        );
        assert_eq!(
            box_step(bigger, bigger, &key, &lines, one_answer),
            BoxStep::Key(b'A')
        );
        assert_eq!(
            box_step(drawn, drawn, &[], &lines, one_answer),
            BoxStep::Wait
        );
    }

    /// ADR-0106 (#1140): a viewer's chat tab shows what the agent asks, without the keys that answer it (the hub would refuse them).
    #[test]
    fn a_viewers_chat_shows_a_request_without_the_keys_that_answer_it() {
        let say = Say(Catalog::english());
        let a = ask(2);
        let (member, _) = chat_request_block(&say, &a, 200, false);
        let (viewer, whole) = chat_request_block(&say, &a, 200, true);
        assert!(whole);
        assert!(member.iter().any(|l| l.contains("Alt+N")), "{member:?}");
        assert!(viewer.iter().all(|l| !l.contains("Alt+")), "{viewer:?}");
        assert_eq!(
            viewer[..],
            member[..viewer.len()],
            "the same request, keys left out"
        );
    }

    /// Codex's re-review: Alt+A in a chat tab counts the request as read only when all of its block, the duration warning included,
    /// fits the pane as drawn; otherwise the box opens (and nothing is signed without a key there).
    #[test]
    fn a_chat_shows_an_always_request_only_when_all_of_it_fits() {
        let say = Say(Catalog::english());
        let a = ask(2);
        let (block, whole) = chat_request_block(&say, &a, 40, false);
        assert!(whole);
        assert!(block.iter().any(|l| l.contains("possibly")), "{block:#?}");
        let need = block.len() + 2;
        // A compact pane that would cut the warning: not in view (the box takes the answer).
        assert!(!chat_shows_request(
            &say,
            &a,
            (40, u16::try_from(need - 1).unwrap()),
            false,
            0
        ));
        // The head line or a note take rows too.
        assert!(!chat_shows_request(
            &say,
            &a,
            (40, u16::try_from(need).unwrap()),
            true,
            0
        ));
        assert!(!chat_shows_request(
            &say,
            &a,
            (40, u16::try_from(need).unwrap()),
            false,
            1
        ));
        // Room for all of it: in view.
        assert!(chat_shows_request(
            &say,
            &a,
            (40, u16::try_from(need).unwrap()),
            false,
            0
        ));
        assert!(chat_shows_request(&say, &a, (40, 60), true, 2));
        // A request longer than its four rows is cut in the pane: never in view there, whatever the height.
        let mut long = ask(2);
        long.detail = "x".repeat(400);
        assert!(!chat_request_block(&say, &long, 40, false).1);
        assert!(!chat_shows_request(&say, &long, (40, 200), false, 0));
    }

    #[test]
    fn t18983_long_denials_keep_the_question_at_eighty_columns() {
        let area = Area {
            x: 0,
            y: 0,
            width: 80,
            height: 24,
        };
        let s = two();
        let mut start = ask(2);
        start.action = "agent.start".into();
        start.detail = serde_json::json!({
            "node":"mac", "agent":"agent-2", "agent_kind":"assistant", "kind":"codex",
            "folder":"/w", "inside":true, "worktree":false, "depth":1,
            "prompt":"Long task.\n".repeat(40)
        })
        .to_string();
        let mut other = ask(2);
        other.detail = format!("{}…", "long detail ".repeat(600));
        for catalog in [Catalog::english(), Catalog::turkish()] {
            let say = Say(catalog);
            let full = request_box_lines(&say, &s, &other);
            assert!(full.contains(&say.text(key!("tui-request-cut"), &[])));
            let body = request_body(&say, &s, &other, true);
            let denial = compact_deny_lines(&say, &body, area);
            assert!(denial.contains(&say.text(key!("tui-request-cut-deny"), &[])));
            assert!(!denial.contains(&say.text(key!("tui-request-cut"), &[])));
            assert!(!always_box_shown(&full, area));
            for (lines, action) in [
                (start_deny_lines(&say, &s, &start, area), "codex"),
                (denial, "run_command"),
            ] {
                let (_, wrapped) = agora_tui::app::dialog_layout(area, &lines);
                let shown = wrapped.join(" ");
                assert!(always_box_shown(&lines, area));
                assert!(
                    shown.contains("agent-2") && shown.contains(action),
                    "{shown}"
                );
                assert!(shown.contains('…'), "{shown}");
                assert_eq!(
                    lines.last(),
                    request_confirm_lines(&say, Answer::Deny).last()
                );
                assert_eq!(request_confirm_answer(Some(b'y'), Answer::Deny), None);
                assert_eq!(
                    request_confirm_answer(Some(b'n'), Answer::Deny),
                    Some(Answer::Deny)
                );
            }
            assert_eq!(
                compact_deny_lines(&say, &body, Area { height: 4, ..area }),
                request_confirm_lines(&say, Answer::Deny)
            );
        }
    }

    /// Codex's re-review: in a window too small for the whole request box, its `A` signs nothing.
    #[test]
    fn an_always_answer_is_never_taken_from_a_cut_box() {
        let say = Say(Catalog::english());
        let lines = request_box_lines(&say, &two(), &ask(2));
        let area = |width, height| Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        assert!(always_box_shown(&lines, area(120, 40)));
        assert!(!always_box_shown(
            &lines,
            area(120, u16::try_from(lines.len()).unwrap())
        ));
        assert!(!always_box_shown(&lines, area(30, 12)));
    }

    #[test]
    fn the_request_box_warns_before_an_always_answer_is_given() {
        let say = Say(Catalog::english());
        let s = two();
        let lines = request_box_lines(&say, &s, &ask(2));
        let all = lines.join("\n");
        assert!(
            all.contains("In its own words: “Always allow git status 2”"),
            "{all}"
        );
        assert!(
            all.contains("the agent decides what that covers and how long it keeps the answer, possibly longer than this session"),
            "{all}"
        );
        assert!(all.contains("A allows it always"), "{all}");
        // A request without "always" has neither.
        let mut once = ask(1);
        once.scopes = vec![ApprovalScope::Once as i32];
        let all = request_box_lines(&say, &s, &once).join("\n");
        assert!(
            !all.contains("In its own words") && !all.contains("possibly longer"),
            "{all}"
        );
    }
}

/// #1099: the folder picker's dialogue against a machine that answers as the hub would for a member, a viewer or the owner, and what a
/// new connection does to the role the console holds.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod folder_role_tests {
    use super::*;
    use agora_i18n::Catalog;
    use agora_protocol::v1::{CheckoutSnapshot, DirectoryEntries, NodeSnapshot, ParamValue};
    use agora_tui::picker::Role;
    use std::collections::HashMap;

    /// Answers each folder as written here (anything else: gone), and keeps what it was asked.
    #[derive(Default)]
    struct Machine {
        answers: HashMap<(String, String), Result<DirectoryEntries, ErrorInfo>>,
        asked: Vec<(String, String)>,
        /// Every request fails with this code (the link or the machine is gone).
        dead: Option<String>,
    }

    impl Machine {
        fn folder(mut self, node: &str, path: &str, parent: &str) -> Self {
            let listing = DirectoryEntries {
                path: if path.is_empty() { "/home/me" } else { path }.into(),
                parent: parent.into(),
                ..DirectoryEntries::default()
            };
            self.answers.insert((node.into(), path.into()), Ok(listing));
            self
        }
        fn refused(mut self, node: &str, path: &str) -> Self {
            let mut e = ErrorInfo {
                code: "auth.forbidden".into(),
                ..ErrorInfo::default()
            };
            e.params.insert(
                "action".into(),
                ParamValue {
                    value: Some(Value::Str("DirectoryList".into())),
                },
            );
            self.answers.insert((node.into(), path.into()), Err(e));
            self
        }
        fn paths(&self) -> Vec<&str> {
            self.asked.iter().map(|(_, p)| p.as_str()).collect()
        }
    }

    impl Folders for Machine {
        fn list(&mut self, node: &str, path: &str) -> Result<DirectoryEntries, ErrorInfo> {
            self.asked.push((node.into(), path.into()));
            // A dialogue that asks again and again without reading a key never ends: stop it here instead.
            assert!(self.asked.len() < 50, "asked without end: {:?}", self.asked);
            if let Some(code) = &self.dead {
                return Err(ErrorInfo {
                    code: code.clone(),
                    ..ErrorInfo::default()
                });
            }
            self.answers
                .get(&(node.into(), path.into()))
                .cloned()
                .unwrap_or_else(|| {
                    Err(ErrorInfo {
                        code: "directory.not_found".into(),
                        ..ErrorInfo::default()
                    })
                })
        }
    }

    /// Types the keys given, then the keyboard is gone (the picker ends as cancelled); keeps every frame drawn.
    struct Keys {
        rx: mpsc::Receiver<u8>,
        frames: Vec<String>,
    }

    impl Asker for Keys {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            &self.rx
        }
        fn show(&mut self, _: &[String]) {}
        fn frame(&mut self, bytes: &[u8]) {
            self.frames
                .push(String::from_utf8_lossy(bytes).into_owned());
        }
    }

    fn keys(typed: &[u8]) -> Keys {
        let (tx, rx) = mpsc::channel();
        for k in typed {
            tx.send(*k).unwrap();
        }
        Keys {
            rx,
            frames: Vec::new(),
        }
    }

    /// F2419 (the long-request review audit of 50389172f): a row of the reader that started with a zero-width mark and a space was
    /// broken at that space, and what followed it, with the next wide character, was one column too wide: the character was drawn as
    /// "…", in no frame, while the review counted as read. Every character of the request is now in a frame before it counts.
    #[test]
    fn the_review_of_a_long_request_shows_every_character_before_it_counts_as_read() {
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        for detail in [
            format!("x {}漢", "a".repeat(78)),
            format!("\u{301} {}漢", "a".repeat(78)),
            format!("\u{1161} {}字", "b".repeat(78)),
            format!("\u{301} {}漢\n\u{301} {}字", "a".repeat(30), "c".repeat(78)),
        ] {
            let a = agora_protocol::v1::ApprovalSnapshot {
                agent_id: "n1/agent-1".into(),
                action: "run_command".into(),
                detail: detail.clone(),
                ..Default::default()
            };
            let lines = request_text_lines(&say, &Snapshot::default(), &a);
            let mut ask = keys(b"                    q");
            let read = read_request_rows(&mut ask, &text, |_| Some(lines.clone()), || (80, 10));
            assert!(read, "{detail:?}");
            for wide in ['漢', '字'].into_iter().filter(|c| detail.contains(*c)) {
                assert!(
                    ask.frames.iter().any(|f| f.contains(wide)),
                    "{wide} of {detail:?} never drawn: {:?}",
                    ask.frames
                );
            }
            assert!(
                ask.frames.iter().all(|f| !f.contains('…')),
                "a row of {detail:?} was cut: {:?}",
                ask.frames
            );
        }
        // Too narrow to draw a wide character whole: never counted as read.
        let a = agora_protocol::v1::ApprovalSnapshot {
            agent_id: "n1/agent-1".into(),
            action: "run_command".into(),
            detail: "漢".into(),
            ..Default::default()
        };
        let lines = request_text_lines(&say, &Snapshot::default(), &a);
        let mut ask = keys(b"q");
        assert!(!read_request_rows(
            &mut ask,
            &text,
            |_| Some(lines.clone()),
            || (2, 10)
        ));
    }

    /// F2419 for a start request's reader (ADR-0057), which draws its card with the same rows. The prompt's rows are indented, but the
    /// card's first line wraps without an indent, and it names the folder the requester gave: a folder that puts a combining mark and
    /// a space at a wrap, then wide characters, made the same row too wide.
    #[test]
    fn a_start_requests_reader_draws_every_character_of_its_folder() {
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let card = |folder: &str| agora_protocol::v1::ApprovalSnapshot {
            approval_id: "n1/a9".into(),
            agent_id: "n1/agent-1".into(),
            action: "agent.start".into(),
            detail: format!(
                r#"{{"node":"n1","agent":"agent-1","agent_kind":"claude-code","kind":"codex","folder":"{folder}","inside":true,"worktree":false,"depth":1,"prompt":"Fix."}}"#
            ),
            ..Default::default()
        };
        // The width read_start draws at, and where the folder begins in the card's first line.
        let cols = usize::from(agora_platform::terminal_size().unwrap_or((100, 30)).0);
        let probe = agora_tui::split::start_card_lines(&card("/q"), cols - 3, &text).unwrap();
        let at = probe[0].chars().position(|c| c == '/').unwrap();
        let folder = format!(
            "/{} \u{301} {}",
            "p".repeat(cols - 5 - at),
            // More than fills a row of the reader, while the card's own wrap still breaks at the space after them.
            "漢".repeat(cols / 2 + 10)
        );
        let mut ask = keys(b"                    q");
        assert!(read_start(&card(&folder), &mut ask, &text, false));
        assert!(
            ask.frames.iter().all(|f| !f.contains('…')),
            "a row of the card was cut: {:?}",
            ask.frames
        );
    }

    /// ADR-0106 (#1140): the plain list's reader of a start request (Enter) shows a viewer the whole request without how to answer it.
    #[test]
    fn a_viewers_reader_of_a_start_request_does_not_say_how_to_answer() {
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let a = agora_protocol::v1::ApprovalSnapshot {
            approval_id: "n1/a9".into(),
            agent_id: "n1/agent-1".into(),
            action: "agent.start".into(),
            detail: r#"{"node":"n1","agent":"agent-1","agent_kind":"claude-code","kind":"codex","folder":"/w/proj","inside":true,"worktree":false,"depth":1,"prompt":"Fix the tests."}"#.into(),
            ..Default::default()
        };
        // The reader takes no y or n: it says how to get to where they count, never that they answer here (t-18738).
        let answer = say.text(key!("tui-split-answer-read"), &[]);
        let here = say.text(key!("tui-split-answer"), &[]);
        let mut member = keys(b"");
        read_start(&a, &mut member, &text, false);
        assert!(member.frames[0].contains(&answer), "{:?}", member.frames);
        assert!(!member.frames[0].contains(&here), "{:?}", member.frames);
        let mut viewer = keys(b"");
        read_start(&a, &mut viewer, &text, true);
        assert!(!viewer.frames[0].contains(&answer), "{:?}", viewer.frames);
        assert!(
            viewer.frames[0].contains("Fix the tests."),
            "{:?}",
            viewer.frames
        );
    }

    /// Machines `n1` and `n2`, online, with project folders at the paths given.
    fn snapshot(n1: &[&str], n2: &[&str]) -> Snapshot {
        let node = |id: &str| NodeSnapshot {
            node_id: id.into(),
            hostname: id.into(),
            online: true,
            ..NodeSnapshot::default()
        };
        let checkouts = n1
            .iter()
            .map(|p| ("n1", p))
            .chain(n2.iter().map(|p| ("n2", p)))
            .enumerate()
            .map(|(i, (n, p))| CheckoutSnapshot {
                checkout_id: format!("c{i}"),
                node_id: n.into(),
                project_id: format!("p{i}"),
                path: (*p).into(),
            })
            .collect();
        Snapshot {
            nodes: vec![node("n1"), node("n2")],
            checkouts,
            ..Snapshot::default()
        }
    }

    fn browse(
        machine: &mut Machine,
        snapshot: &Snapshot,
        typed: &[u8],
        role: &mut Role,
    ) -> (Browsed, Vec<String>) {
        let say = Say(Catalog::english());
        let mut k = keys(typed);
        let out = browse_folders(&say, machine, snapshot, "", &mut k, false, role);
        (out, k.frames)
    }

    #[test]
    fn with_the_role_not_known_a_project_folder_that_cannot_be_listed_opens_the_home_folder() {
        // The owner's plain list opened at the home folder before #1099; when the project folder is gone it still does, instead of
        // ending the picker with "could not list" before anything was drawn.
        let mut m = Machine::default().folder("n1", "", "/home");
        let mut role = Role::Unknown;
        let (out, frames) = browse(&mut m, &snapshot(&["/srv/gone"], &[]), b"", &mut role);
        assert_eq!(m.paths(), ["/srv/gone", ""]);
        assert_eq!(out, Browsed::Said(String::new()), "drawn, then cancelled");
        assert!(frames.last().unwrap().contains("/home/me"), "{frames:?}");
    }

    #[test]
    fn a_picker_whose_folders_all_fail_ends_once_instead_of_asking_without_end() {
        let say = Say(Catalog::english());
        let failed = |code: &str| {
            Browsed::Said(say.text(
                key!("tui-folder-failed"),
                &[("code", Arg::Str(code.into()))],
            ))
        };
        let s = snapshot(&["/srv/mine"], &[]);
        // The link is gone: no other folder is tried.
        let mut m = Machine {
            dead: Some("client.unreachable".into()),
            ..Machine::default()
        };
        let (out, _) = browse(&mut m, &s, b"", &mut Role::Unknown);
        assert_eq!(out, failed("client.unreachable"));
        assert_eq!(m.paths(), ["/srv/mine"]);
        // Neither the project folder nor the home folder can be listed: each asked once.
        let mut m = Machine::default();
        let (out, _) = browse(&mut m, &s, b"", &mut Role::Unknown);
        assert_eq!(out, failed("directory.not_found"));
        assert_eq!(m.paths(), ["/srv/mine", ""]);
        // A subfolder that cannot be listed: back to the project folder, drawn again, then cancelled.
        let mut m = Machine::default();
        m.answers.insert(
            ("n1".into(), "/srv/mine".into()),
            Ok(DirectoryEntries {
                path: "/srv/mine".into(),
                entries: vec![agora_protocol::v1::DirectoryEntry {
                    name: "api".into(),
                    is_git: false,
                }],
                ..DirectoryEntries::default()
            }),
        );
        let (out, _) = browse(&mut m, &s, b"\r", &mut Role::Unknown);
        assert_eq!(out, Browsed::Said(String::new()));
        assert_eq!(m.paths(), ["/srv/mine", "/srv/mine/api", "/srv/mine"]);
    }

    #[test]
    fn a_person_refused_every_folder_is_told_before_choosing_among_their_projects() {
        // A viewer with two projects on n1: the first is asked for before the choice is offered, and the reason shows with it. Going
        // round the machines with `m` does not ask again.
        let s = snapshot(&["/srv/a", "/srv/b"], &["/srv/c"]);
        let mut m = Machine::default()
            .refused("n1", "/srv/a")
            .refused("n1", "/srv/b")
            .folder("n2", "/srv/c", "");
        let mut role = Role::Unknown;
        let (out, frames) = browse(&mut m, &s, b"mm", &mut role);
        assert_eq!(out, Browsed::Said(String::new()));
        assert_eq!(m.paths(), ["/srv/a", "/srv/c"]);
        assert_eq!(role, Role::Limited);
        let said = Say(Catalog::english()).text(key!("tui-folder-role"), &[]);
        assert!(frames[0].contains(&said), "{frames:?}");
    }

    #[test]
    fn a_member_made_the_owner_goes_up_from_the_project_folder_when_the_hub_names_a_way_up() {
        // The console still holds "not the owner" (the role changed over a routine refresh); the hub's answer names a way up.
        let s = snapshot(&["/srv/mine"], &[]);
        let mut m = Machine::default()
            .folder("n1", "/srv/mine", "/srv")
            .folder("n1", "/srv", "/");
        let mut role = Role::Limited;
        let (out, _) = browse(&mut m, &s, &[0x7f], &mut role);
        assert_eq!(out, Browsed::Said(String::new()));
        assert_eq!(m.paths(), ["/srv/mine", "/srv"]);
        assert_eq!(role, Role::Unknown);
        // A member's answer names none: ⌫ goes nowhere and the role stands.
        let mut m = Machine::default().folder("n1", "/srv/mine", "");
        let mut role = Role::Limited;
        browse(&mut m, &s, &[0x7f], &mut role);
        assert_eq!(m.paths(), ["/srv/mine"]);
        assert_eq!(role, Role::Limited);
    }

    #[test]
    fn a_lost_link_asks_for_the_role_again_and_a_routine_refresh_does_not() {
        let say = Say(Catalog::english());
        let hub = [("hub", Arg::Str("hub:7443".into()))];
        let mut give = agora_tui::board::Lacking::default();
        let mut pair = agora_tui::pair::Book::default();
        pair.set_owner(agora_tui::pair::Owner::No);
        let mut role = Role::Limited;
        // A refresh: the notice is the console's own.
        let mut notice = "something else".to_string();
        connected_again(&say, &hub, &mut notice, &mut give, &mut pair, &mut role);
        assert_eq!(
            (pair.owner, role, notice.as_str()),
            (agora_tui::pair::Owner::No, Role::Limited, "something else")
        );
        // The link was lost (the hub ends it when the role changes): asked again.
        let mut notice = say.text(key!("tui-lost"), &hub);
        connected_again(&say, &hub, &mut notice, &mut give, &mut pair, &mut role);
        assert_eq!(
            (pair.owner, role, notice.as_str()),
            (agora_tui::pair::Owner::Unknown, Role::Unknown, "")
        );
    }

    #[test]
    fn a_small_request_reader_shows_every_detail_row_before_allowing_confirmation() {
        let say = Say(Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let markers: Vec<_> = (0..24).map(|row| format!("detail-{row:02}")).collect();
        let a = agora_protocol::v1::ApprovalSnapshot {
            agent_id: "n1/agent-1".into(),
            action: "run_command".into(),
            detail: markers
                .iter()
                .map(|marker| format!("{marker} 漢字: more detail"))
                .collect::<Vec<_>>()
                .join("\n"),
            ..Default::default()
        };
        let snapshot = Snapshot::default();
        let lines = request_text_lines(&say, &snapshot, &a);
        let size = || (24, 7);
        let review = |ask: &mut Keys| read_request_rows(ask, &text, |_| Some(lines.clone()), size);

        let mut early = keys(b"y q");
        assert!(!review(&mut early));
        assert!(!early.frames.iter().any(|frame| frame.contains("detail-23")));

        let mut complete = keys(b"          q");
        assert!(review(&mut complete));
        for marker in &markers {
            assert!(
                complete.frames.iter().any(|frame| frame.contains(marker)),
                "{marker}"
            );
        }
        let answer_lines = request_confirm_lines(&say, Answer::Allow);
        assert!(complete
            .frames
            .iter()
            .all(|frame| !frame.contains(&answer_lines[0])));
        let area = Area {
            x: 0,
            y: 0,
            width: 24,
            height: 7,
        };
        assert_eq!(
            box_reply(
                Some(Answer::Allow),
                &request_box_lines(&say, &snapshot, &a),
                Some(area)
            ),
            Err(Some("tui-request-review-needed"))
        );
        assert_eq!(
            box_reply(Some(Answer::Allow), &answer_lines, Some(area)),
            Ok(Answer::Allow)
        );
    }
}

#[cfg(test)]
mod registry_start_tests {
    use super::needs_signed_start;

    /// #1133: the terminal client sends the person to the signed folder start for exactly the kinds the node starts only when signed.
    #[test]
    fn only_a_registry_kind_run_by_a_package_runner_needs_the_signed_start() {
        assert!(needs_signed_start("registry-gemini", "npx"));
        assert!(needs_signed_start("registry-fast-agent", "uvx"));
        assert!(needs_signed_start("registry-x", "npx.cmd"));
        assert!(needs_signed_start("registry-x", "/usr/bin/npx"));
        assert!(needs_signed_start(
            "registry-x",
            r"C:\Program Files\nodejs\npx.cmd"
        ));
        assert!(needs_signed_start("registry-x", "uvx.bat"));
        assert!(!needs_signed_start("registry-goose", "goose"));
        assert!(!needs_signed_start("my-gemini", "npx"));
        assert!(!needs_signed_start("codex", "codex"));
    }
}

/// ADR-0106: the console's viewer gates against a real hub (in this process, over TLS) that names the person's role in its first frame:
/// a viewer's console sends nothing the hub would refuse, so the owner's Activity gets no row from it; a member's console still acts.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod viewer_console_tests {
    use super::*;
    use agora_hub::store::EventStore;
    use agora_hub::users::{Access, Role as PersonRoleOnHub};
    use std::collections::BTreeSet;
    use std::sync::Arc;

    struct OneRole {
        role: PersonRoleOnHub,
        projects: Option<BTreeSet<String>>,
    }
    impl agora_hub::server::ClientAuth for OneRole {
        fn check(&self, t: &str) -> bool {
            t == "token"
        }
        fn access(&self, t: &str) -> Option<Access> {
            self.check(t).then(|| Access {
                role: self.role,
                user: "eda".into(),
                projects: self.projects.clone(),
                session: String::new(),
                session_key: None,
            })
        }
    }

    struct Hubside {
        _rt: tokio::runtime::Runtime,
        state: Arc<agora_hub::server::ServerState>,
        hub: agora_tui::client::Hub,
    }

    fn hub(role: PersonRoleOnHub) -> Hubside {
        hub_with_scope(role, None)
    }

    fn hub_with_scope(role: PersonRoleOnHub, projects: Option<BTreeSet<String>>) -> Hubside {
        let ca = agora_hub::ca::Ca::generate("viewer test ca").unwrap();
        let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
        let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
        let ca_pem = ca.cert_pem().to_string();
        let state = Arc::new(agora_hub::server::ServerState {
            hub: Arc::new(
                agora_hub::hub::Hub::open(agora_hub::store::SqliteStore::open_in_memory().unwrap())
                    .unwrap(),
            ),
            support: agora_protocol::handshake::Support {
                generations: vec![1],
                capabilities: vec![],
                required: vec![],
            },
            ca: None,
            lockout: Arc::new(agora_hub::enroll::Lockout::new()),
            auth: Box::new(OneRole { role, projects }),
            assets: None,
            sessions: None,
        });
        let rt = tokio::runtime::Runtime::new().unwrap();
        let l = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = l.local_addr().unwrap();
        rt.spawn(agora_hub::server::run(
            l,
            Arc::clone(&state),
            Some(acceptor),
        ));
        Hubside {
            _rt: rt,
            state,
            hub: agora_tui::client::Hub {
                addr: addr.to_string(),
                ca_pem,
            },
        }
    }

    /// What the hub wrote down for the person, as (action, outcome).
    fn rows(h: &Hubside) -> Vec<(String, String)> {
        agora_hub::audit::Audit::new(h.state.hub.store())
            .list(0, Some("eda"), 100)
            .unwrap()
            .into_iter()
            .map(|e| (e.action, e.outcome))
            .collect()
    }

    /// A console on a test screen with one running agent on `n1`, selected, that asks for an answer.
    fn console() -> Console {
        let mut c = Console::new(
            agora_tui::backend::Window::offscreen(100, 30).unwrap(),
            ColorMode::Mono,
        );
        c.snapshot = Some(Snapshot {
            pos: 1,
            nodes: vec![agora_protocol::v1::NodeSnapshot {
                node_id: "n1".into(),
                online: true,
                ..Default::default()
            }],
            agents: vec![agora_protocol::v1::AgentSnapshot {
                agent_id: "n1/agent-1".into(),
                node_id: "n1".into(),
                running: true,
                ..Default::default()
            }],
            approvals: vec![agora_protocol::v1::ApprovalSnapshot {
                approval_id: "n1/r1".into(),
                agent_id: "n1/agent-1".into(),
                action: "Edit".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        c.selected = "n1/agent-1".into();
        c
    }

    /// A machine that reports to the hub under test: its link and the number of its next event.
    struct Machine<'a> {
        id: &'static str,
        link: agora_hub::session::NodeSession<&'a agora_hub::store::SqliteStore>,
        seq: u64,
    }

    impl<'a> Machine<'a> {
        fn joins(h: &'a Hubside, id: &'static str) -> Self {
            let support = agora_protocol::handshake::Support {
                generations: vec![1],
                capabilities: vec![],
                required: vec![],
            };
            let mut link = agora_hub::session::NodeSession::new(h.state.hub.store(), id, &support);
            link.hello(
                &agora_protocol::v1::Hello {
                    role: agora_protocol::v1::Role::Node as i32,
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
            link.resume(&agora_protocol::v1::Resume::default()).unwrap();
            Machine { id, link, seq: 0 }
        }

        fn says(&mut self, h: &Hubside, body: agora_protocol::v1::event::Body) {
            use prost::Message;
            self.seq += 1;
            let event = agora_protocol::v1::Event {
                producer_id: self.id.into(),
                seq: self.seq,
                at_ms: 1_000 + self.seq,
                body: Some(body),
            };
            h.state
                .hub
                .ingest(&mut self.link, &event.encode_to_vec())
                .unwrap();
        }
    }

    /// The machines n1 and n2, an agent, a folder, a worktree and a terminal.
    fn two_machines(h: &Hubside) -> (Machine<'_>, Machine<'_>) {
        use agora_protocol::v1::{self, event::Body};
        let (mut n1, mut n2) = (Machine::joins(h, "n1"), Machine::joins(h, "n2"));
        for m in [&mut n1, &mut n2] {
            let node_id = m.id.to_string();
            m.says(
                h,
                Body::NodeOnline(v1::NodeOnline {
                    node_id: node_id.clone(),
                    ..Default::default()
                }),
            );
            m.says(
                h,
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "agent-1".into(),
                    project_id: "p".into(),
                    node_id,
                    kind: "claude-code".into(),
                    run_id: vec![7; 16],
                    ..Default::default()
                }),
            );
        }
        n1.says(
            h,
            Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "w1".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/p".into(),
                ..Default::default()
            }),
        );
        n1.says(
            h,
            Body::WorktreeCreated(v1::WorktreeCreated {
                worktree_id: "t1".into(),
                checkout_id: "c1".into(),
                path: "/p".into(),
                branch: "main".into(),
            }),
        );
        n1.says(
            h,
            Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "term-1".into(),
                node_id: "n1".into(),
                agent_id: "agent-1".into(),
                ..Default::default()
            }),
        );
        (n1, n2)
    }

    /// The first snapshot of `session`.
    fn first_list(session: &mut Session) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Update::Snapshot(s) = session.next(Duration::from_millis(50)) {
                return *s;
            }
        }
        panic!("no snapshot");
    }

    /// Reads `session` until `s` stands at the hub's newest position `pos`; whether a fresh snapshot was asked for on the way.
    fn follow_to(session: &mut Session, s: &mut Snapshot, pos: u64) -> bool {
        let mut fresh = false;
        let end = Instant::now() + Duration::from_secs(20);
        while s.pos < pos && !fresh && Instant::now() < end {
            match session.next(Duration::from_millis(20)) {
                Update::Changed => fresh = true,
                Update::Snapshot(_) => panic!("a second snapshot on one connection"),
                Update::Closed => panic!("the hub closed the connection"),
                Update::Quiet => {}
            }
            session.apply_live(s);
        }
        fresh
    }

    /// The list without the one field an applied event leaves behind: no view here reads when a state began.
    fn as_shown(mut s: Snapshot) -> Snapshot {
        for a in &mut s.agents {
            a.state_since_ms = 0;
        }
        s
    }

    /// t-13411: for each kind that is applied, the list a console holds plus the event is the list a new connection gets.
    #[test]
    fn a_list_with_the_event_applied_is_the_list_of_a_new_connection() {
        use agora_protocol::v1::{self, event::Body};
        let agent_id = || "agent-1".to_string();
        let state = |state: v1::AgentState| {
            Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: agent_id(),
                state: state as i32,
                reported: true,
            })
        };
        let usage = |model: &str, tokens: u64, cost: Option<u64>, currency: &str, context: u64| {
            Body::AgentUsageReported(v1::AgentUsageReported {
                agent_id: agent_id(),
                model: model.into(),
                input_tokens: tokens,
                output_tokens: tokens * 2,
                cost_micros: cost,
                currency: currency.into(),
                context_tokens: context,
                context_window: context * 10,
            })
        };
        let post = |from: &str, to: &str| {
            Body::MessagePosted(v1::MessagePosted {
                from_agent_id: from.into(),
                to: to.into(),
                body: "hi".into(),
                ..Default::default()
            })
        };
        let resources = |cpu_count: u32| {
            Body::NodeResources(v1::NodeResources {
                node_id: "n1".into(),
                agents_running: 3,
                terminals_open: 2,
                memory_used_bytes: 5_000 + u64::from(cpu_count),
                cpu_count,
                cpu_busy_permille: cpu_count * 900,
                memory_total_bytes: u64::from(cpu_count) * 100,
                memory_available_bytes: u64::from(cpu_count) * 150,
                disks: vec![v1::DiskUsage::default(); cpu_count as usize * 3],
                ..Default::default()
            })
        };
        let events = vec![
            state(v1::AgentState::Working),
            state(v1::AgentState::Idle),
            state(v1::AgentState::Idle),
            Body::AgentSessionReported(v1::AgentSessionReported {
                agent_id: agent_id(),
                session_id: "s-1".into(),
            }),
            usage("model-a", 10, None, "", 100),
            usage("model-b", 0, Some(7), "USD", 0),
            usage("model-b", 5, Some(8), "USD", 200),
            usage("", 5, Some(9), "EUR", 0),
            resources(4),
            resources(0),
            Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
                workspace_id: "w1".into(),
                files_changed: 3,
                insertions: 4,
                ..Default::default()
            }),
            Body::GitStatusChanged(v1::GitStatusChanged {
                worktree_id: "t1".into(),
                files_changed: 3,
                insertions: 4,
                deletions: 5,
                head_commit: "abc".into(),
            }),
            Body::TerminalTitleChanged(v1::TerminalTitleChanged {
                terminal_id: "term-1".into(),
                title: "a title".into(),
            }),
            post("agent-1", "n2/agent-1"),
            // The copy the receiver's machine records names the sender with its machine.
            post("n2/agent-1", "agent-1"),
        ];
        let h = hub(PersonRoleOnHub::Owner);
        let (mut n1, _n2) = two_machines(&h);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        session.follow_live();
        let mut held = first_list(&mut session);
        for body in events {
            let said = format!("{body:?}");
            n1.says(&h, body);
            let new = first_list(&mut Session::connect(&h.hub, "token").unwrap());
            assert!(new.pos > held.pos, "{said}");
            assert!(
                !follow_to(&mut session, &mut held, new.pos),
                "asked for a fresh snapshot: {said}"
            );
            assert_eq!(as_shown(held.clone()), as_shown(new), "{said}");
        }
    }

    /// t-14323: the Changes, Files and File manager panels waited for an event no machine sends and stayed as first read. They ask again
    /// when the agent's folder counts others changes or its state moves, not for another agent, not before five seconds, and at once on
    /// the refresh key.
    #[test]
    fn the_panels_that_show_files_ask_again_when_the_agents_files_may_have_changed() {
        use agora_protocol::v1::{self, event::Body};
        let h = hub(PersonRoleOnHub::Owner);
        let (mut n1, mut n2) = two_machines(&h);
        n1.says(
            &h,
            Body::AgentWorkspaceBound(v1::AgentWorkspaceBound {
                agent_id: "agent-1".into(),
                workspace_id: "w1".into(),
            }),
        );
        let mut session = Session::connect(&h.hub, "token").unwrap();
        session.follow_live();
        let mut c = console();
        c.snapshot = Some(first_list(&mut session));
        let pane = |id: &str, panel: &str| serde_json::json!({"type": "pane", "id": id, "panel": panel, "bind": {"agent": "n1/agent-1"}});
        c.app.use_layout(
            agora_tui::layout::tree::parse_layout(&serde_json::json!({
                "version": 1,
                "root": {"type": "split", "direction": "row", "ratios": [0.5, 0.5],
                    "children": [pane("p1", "changes"), pane("p2", "files")]}
            }))
            .unwrap(),
        );
        // Whether the Changes panel and then the Files panel asked, with their last answers `age` old.
        let asks = |session: &mut Session, c: &mut Console, age: u64| {
            let back = |f: &mut FilesAsked| {
                if let Some((_, at)) = &mut f.0 {
                    *at = Instant::now()
                        .checked_sub(Duration::from_secs(age))
                        .unwrap();
                }
            };
            c.changes.iter_mut().for_each(|(.., f)| back(f));
            c.listings.iter_mut().for_each(|(.., f)| back(f));
            (refresh_changes(session, c).1, refresh_listings(session, c))
        };
        let follow = |session: &mut Session, c: &mut Console| {
            let pos = first_list(&mut Session::connect(&h.hub, "token").unwrap()).pos;
            assert!(!follow_to(session, c.snapshot.as_mut().unwrap(), pos));
        };
        let state = || {
            Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "agent-1".into(),
                state: v1::AgentState::Working as i32,
                reported: true,
            })
        };
        assert_eq!(asks(&mut session, &mut c, 0), (true, true), "new on screen");
        assert_eq!(
            asks(&mut session, &mut c, 9),
            (false, false),
            "nothing moved"
        );
        n2.says(&h, state());
        follow(&mut session, &mut c);
        assert_eq!(
            asks(&mut session, &mut c, 9),
            (false, false),
            "another agent"
        );
        // The same number of files, more lines: an edit to a file that counted as changed already.
        for insertions in [1, 2] {
            n1.says(
                &h,
                Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
                    workspace_id: "w1".into(),
                    files_changed: 1,
                    insertions,
                    ..Default::default()
                }),
            );
            follow(&mut session, &mut c);
            assert_eq!(asks(&mut session, &mut c, 0), (false, false), "too soon");
            assert_eq!(asks(&mut session, &mut c, 9), (true, true), "{insertions}");
        }
        n1.says(&h, state());
        follow(&mut session, &mut c);
        assert_eq!(asks(&mut session, &mut c, 9), (true, true), "its state");
        assert_eq!(asks(&mut session, &mut c, 9), (false, false), "asked");
        read_files_again(&mut c);
        assert_eq!((c.changes.len(), c.listings.len()), (1, 1), "still shown");
        assert_eq!(asks(&mut session, &mut c, 0), (true, true), "the key");
        // The link was lost and is back: a new session, whose marks may equal the old ones, asks at once.
        let mut session = Session::connect(&h.hub, "token").unwrap();
        session.follow_live();
        c.snapshot = Some(first_list(&mut session));
        forget_files(&mut c);
        assert_eq!(asks(&mut session, &mut c, 0), (true, true), "a new link");
        assert_eq!(asks(&mut session, &mut c, 9), (false, false), "asked once");
    }

    /// t-13411: what is not applied asks for a fresh snapshot as before, also for a caller that follows; one that does not follow is told
    /// of every change.
    #[test]
    fn a_change_that_is_not_applied_still_asks_for_a_fresh_list() {
        use agora_protocol::v1::{self, event::Body};
        let h = hub(PersonRoleOnHub::Owner);
        let (mut n1, _n2) = two_machines(&h);
        let mut follows = Session::connect(&h.hub, "token").unwrap();
        follows.follow_live();
        let mut held = first_list(&mut follows);
        let mut plain = Session::connect(&h.hub, "token").unwrap();
        first_list(&mut plain);
        n1.says(
            &h,
            Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "agent-1".into(),
                state: v1::AgentState::Working as i32,
                reported: true,
            }),
        );
        let told =
            (0..200).any(|_| matches!(plain.next(Duration::from_millis(50)), Update::Changed));
        assert!(told, "a caller that does not follow");
        // A folder the held list does not have, then a kind that is not known.
        n1.says(
            &h,
            Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
                workspace_id: "elsewhere".into(),
                files_changed: 1,
                ..Default::default()
            }),
        );
        assert!(follow_to(&mut follows, &mut held, u64::MAX));
        let mut next = Session::connect(&h.hub, "token").unwrap();
        next.follow_live();
        let mut held = first_list(&mut next);
        n1.says(
            &h,
            Body::TerminalClosed(v1::TerminalClosed {
                terminal_id: "term-1".into(),
            }),
        );
        assert!(follow_to(&mut next, &mut held, u64::MAX));
    }

    /// t-13411: an agent that finishes is said once: when the event is applied, not again with a later snapshot of the same state.
    #[test]
    fn an_applied_finish_is_said_once() {
        use agora_protocol::v1::{self, event::Body};
        let h = hub(PersonRoleOnHub::Owner);
        let (mut n1, _n2) = two_machines(&h);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        session.follow_live();
        let mut held = first_list(&mut session);
        let mut alerts = agora_tui::alerts::Alerts::new(agora_tui::alerts::Prefs {
            sound: true,
            ..Default::default()
        });
        let mut unseen = BTreeSet::new();
        let mut now = 0;
        let mut look = |s: &Snapshot| {
            now += 60_000;
            alerts.look(s, &mut unseen, &[], None, now).is_some()
        };
        assert!(!look(&held));
        for (state, said) in [
            (v1::AgentState::Working, false),
            (v1::AgentState::Idle, true),
        ] {
            n1.says(
                &h,
                Body::AgentStateChanged(v1::AgentStateChanged {
                    agent_id: "agent-1".into(),
                    state: state as i32,
                    reported: true,
                }),
            );
            let new = first_list(&mut Session::connect(&h.hub, "token").unwrap());
            assert!(!follow_to(&mut session, &mut held, new.pos));
            assert_eq!(look(&held), said, "{state:?}");
            assert!(!look(&new), "again with the snapshot: {state:?}");
        }
    }

    /// A connection that counts the bytes the terminal client sent.
    struct Heard(tokio::net::TcpStream, Arc<std::sync::atomic::AtomicUsize>);

    impl tokio::io::AsyncRead for Heard {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            let before = buf.filled().len();
            let got = std::pin::Pin::new(&mut self.0).poll_read(cx, buf);
            self.1.fetch_add(
                buf.filled().len() - before,
                std::sync::atomic::Ordering::SeqCst,
            );
            got
        }
    }

    impl tokio::io::AsyncWrite for Heard {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::pin::Pin::new(&mut self.0).poll_write(cx, buf)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.0).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::pin::Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }

    /// A hub that only speaks when the test says so: it takes one terminal client and hands its connection to `serve`.
    fn stub_hub<F>(
        serve: impl FnOnce(StubConn, Arc<std::sync::atomic::AtomicUsize>) -> F + Send + 'static,
    ) -> (tokio::runtime::Runtime, agora_tui::client::Hub)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let ca = agora_hub::ca::Ca::generate("stub hub ca").unwrap();
        let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
        let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let hub = agora_tui::client::Hub {
            // By name: an address is first tried against its own certificate, on a connection of its own.
            addr: format!("localhost:{}", listener.local_addr().unwrap().port()),
            ca_pem: ca.cert_pem().to_string(),
        };
        rt.spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let heard = Arc::default();
            let tls = acceptor
                .accept(Heard(tcp, Arc::clone(&heard)))
                .await
                .unwrap();
            let (mut conn, _) = agora_protocol::ws::accept_with_token(tls).await.unwrap();
            conn.recv().await.unwrap();
            serve(conn, heard).await;
        });
        (rt, hub)
    }

    type StubConn = agora_protocol::ws::Conn<tokio_rustls::server::TlsStream<Heard>>;

    /// A list at `pos`, as the hub sends it.
    fn list_frame(pos: u64) -> agora_protocol::Frame {
        use prost::Message;
        agora_protocol::Frame {
            stream_id: agora_protocol::frame::STREAM_EVENTS,
            kind: agora_protocol::frame::kinds::SNAPSHOT,
            seq: None,
            payload: Snapshot {
                pos,
                ..Default::default()
            }
            .encode_to_vec(),
        }
    }

    /// t-13411: more than a question keeps: the client reads no further, what the person answers still goes out on the same connection,
    /// and everything the hub said comes afterwards, whole and in order.
    #[test]
    fn a_full_question_loses_nothing_and_its_answer_goes_out() {
        // A few more than are kept: the rest fits the sockets on every system, so the stub is not stuck in its own sending.
        const LISTS: u64 = 17_000;
        let (answered_tx, answered_rx) = mpsc::channel();
        let (_rt, hub) = stub_hub(move |conn, _| async move {
            let mut conn = conn;
            for pos in 1..=LISTS {
                conn.send(&list_frame(pos)).await.unwrap();
            }
            let f = conn.recv().await.unwrap().unwrap();
            answered_tx.send(f.stream_id).unwrap();
            std::future::pending::<()>().await;
        });
        let mut session = Session::connect(&hub, "token").unwrap();
        let mut pulse = session.pulse();
        let end = Instant::now() + Duration::from_secs(60);
        while !pulse.full() {
            assert!(Instant::now() < end, "it never filled");
            std::thread::sleep(agora_tui::client::PULSE_EVERY);
            pulse.beat();
        }
        session.terminal_close(77);
        assert_eq!(
            answered_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            77
        );
        for pos in 1..=LISTS {
            assert_eq!(first_list(&mut session).pos, pos);
        }
    }

    /// t-13411: while a question is on the screen the client answers its hub's ping, the answer to the question is still the person's key,
    /// and what the hub said meanwhile reaches the session afterwards, in order.
    #[test]
    fn a_hubs_ping_is_answered_while_a_question_waits() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let answered = Arc::new(AtomicUsize::new(0));
        let (asked_tx, asked_rx) = mpsc::channel();
        let answer = Arc::clone(&answered);
        let (_rt, hub) = stub_hub(move |conn, count| async move {
            let mut conn = conn;
            conn.send(&list_frame(1)).await.unwrap();
            // The question is on the screen: only the ping's answer can come now.
            tokio::task::spawn_blocking(move || asked_rx.recv())
                .await
                .unwrap()
                .unwrap();
            let before = count.load(Ordering::SeqCst);
            conn.ping().await.unwrap();
            let _ = tokio::time::timeout(Duration::from_millis(1_500), conn.recv()).await;
            answer.store(count.load(Ordering::SeqCst) - before, Ordering::SeqCst);
            for pos in [2, 3] {
                conn.send(&list_frame(pos)).await.unwrap();
            }
            std::future::pending::<()>().await;
        });
        let mut session = Session::connect(&hub, "token").unwrap();
        assert_eq!(first_list(&mut session).pos, 1);
        read_between_keys(&session);
        let (tx, rx) = mpsc::channel();
        let person = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            asked_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(2_800));
            tx.send(b'y').unwrap();
            tx
        });
        assert!(confirmed(
            &mut Plain::new(&rx),
            "stop it?",
            Duration::from_secs(20)
        ));
        let _tx = person.join().unwrap();
        assert!(
            answered.load(Ordering::SeqCst) > 0,
            "the ping was not answered while the question waited"
        );
        assert_eq!(first_list(&mut session).pos, 2);
        assert_eq!(first_list(&mut session).pos, 3);
    }

    #[test]
    fn the_console_pages_project_notices_as_a_member() {
        for (role, expected) in [
            (PersonRoleOnHub::Member, Some(("p", "t-1"))),
            (PersonRoleOnHub::Viewer, None),
        ] {
            let h = hub_with_scope(role, Some(BTreeSet::from(["n1/p".into()])));
            let store = h.state.hub.store();
            agora_hub::project_notice::set_settings(
                store,
                &agora_protocol::v1::ProjectNoticesSettingsSet {
                    project_id: "p".into(),
                    channel: "#build".into(),
                    ..Default::default()
                },
                "p",
            )
            .unwrap()
            .unwrap();
            let (key, value) = agora_hub::project_notice::pending(
                store,
                "p",
                "t-1",
                1,
                agora_hub::server::now_ms(),
            )
            .unwrap()
            .unwrap();
            store.set_setting(&key, &value).unwrap();

            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = console();
            c.snapshot.as_mut().unwrap().review_enabled_project_ids = vec!["p".into()];
            connected_role(&mut session, &mut c);
            read_notices(&mut session, &mut c);
            assert_eq!(
                c.notices
                    .first()
                    .map(|notice| (notice.project_id.as_str(), notice.task_id.as_str())),
                expected
            );
            assert!(!c.notices_refused.1);
        }
    }

    /// A console whose inspector is wide enough to show the whole request, so that a key answers it without the request box.
    fn wide_console(area: Area) -> Console {
        let mut c = console();
        c.window = agora_tui::backend::Window::offscreen(area.width, area.height).unwrap();
        c.app.inspector = agora_tui::app::Panel::Shown;
        c.app.inspector_width = 60;
        c.app.focus = agora_tui::app::Focus::Tree;
        c.snapshot.as_mut().unwrap().approvals[0].detail = "request A".into();
        c
    }

    /// Longer than a request has to stand on the screen.
    fn stand() {
        std::thread::sleep(STAND_FOR + Duration::from_millis(50));
    }

    fn picture(say: &Say, c: &mut Console, area: Area, dialog: Option<&[String]>) {
        draw_console(say, c, &[], None, None, None, area, dialog, None);
    }

    /// The request drawn is answered from elsewhere and another takes its place before this client draws again.
    fn replace_request(c: &mut Console) {
        let a = &mut c.snapshot.as_mut().unwrap().approvals[0];
        a.approval_id = "n1/r2".into();
        a.detail = "request B".into();
    }

    /// Whether the inspector would show the request of the newest snapshot whole.
    fn whole_now(say: &Say, c: &Console, area: Area) -> bool {
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let s = c.snapshot.as_ref().unwrap();
        lines_fit(
            &inspector_details(c, s, area, &text).lines,
            c.app.areas(area).inspector,
        )
    }

    fn no_keys() -> mpsc::Receiver<u8> {
        mpsc::channel().1
    }

    const WIDE: Area = Area {
        x: 0,
        y: 0,
        width: 160,
        height: 40,
    };

    fn tree_key_does_not_follow_an_unseen_replacement(key: char, action: &str) {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = wide_console(WIDE);
        picture(&say, &mut c, WIDE, None);
        stand();
        replace_request(&mut c);
        c.snapshot.as_mut().unwrap().approvals[0].action = action.into();
        assert!(action == "agent.start" || whole_now(&say, &c, WIDE));
        let changed = command(&say, &mut session, &no_keys(), false, &mut c, WIDE, key);
        assert!(
            !changed,
            "{key} answered a request nobody saw: {}",
            c.notice
        );
        assert_eq!(c.notice, say.text(key!("tui-look-again"), &[]));
        assert!(
            rows(&h).is_empty(),
            "the replacement must receive no answer"
        );
        // Once it is drawn and stood there, the same key answers it.
        picture(&say, &mut c, WIDE, None);
        stand();
        if action != "agent.start" {
            assert!(command(
                &say,
                &mut session,
                &no_keys(),
                false,
                &mut c,
                WIDE,
                key
            ));
        }
    }

    #[test]
    fn a_tree_allow_does_not_follow_an_unseen_replacement() {
        tree_key_does_not_follow_an_unseen_replacement('y', "Edit");
    }

    #[test]
    fn a_tree_deny_does_not_follow_an_unseen_replacement() {
        tree_key_does_not_follow_an_unseen_replacement('n', "Edit");
    }

    /// A Deny of a request to start an agent goes without a box, whether its card fits or not.
    #[test]
    fn a_tree_deny_does_not_follow_an_unseen_start_request() {
        tree_key_does_not_follow_an_unseen_replacement('n', "agent.start");
    }

    /// Alt+Y and Alt+N name the tab's request from the newest list too.
    #[test]
    fn a_tab_answer_does_not_follow_an_unseen_replacement() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        for answer in [Answer::Allow, Answer::Deny] {
            let mut c = wide_console(WIDE);
            c.app.focus = agora_tui::app::Focus::Terminal;
            picture(&say, &mut c, WIDE, None);
            stand();
            replace_request(&mut c);
            assert!(whole_now(&say, &c, WIDE));
            let tab = Target::Tab {
                agent: "n1/agent-1".into(),
                approval: "n1/r2".into(),
            };
            let rx = no_keys();
            assert!(!answer_command(
                &say,
                &mut session,
                &rx,
                &mut c,
                WIDE,
                &tab,
                answer,
                None
            ));
            assert_eq!(c.notice, say.text(key!("tui-look-again"), &[]));
        }
        assert!(rows(&h).is_empty());
    }

    /// Alt+N from the key itself, in the agent's tab: the request on the screen is denied, one that took its place is not.
    #[test]
    fn alt_n_in_a_tab_denies_only_the_request_on_the_screen() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let rx = no_keys();
        for replaced in [true, false] {
            let mut c = wide_console(WIDE);
            c.app.tabs = vec!["n1/agent-1".into()];
            c.app.active = 0;
            c.app.focus = agora_tui::app::Focus::Terminal;
            picture(&say, &mut c, WIDE, None);
            stand();
            if replaced {
                replace_request(&mut c);
            }
            let s = c.snapshot.clone().unwrap();
            let rows = app_rows_with_signs(&s, now_ms(), &text, &c.signs, false);
            let mut answers = Vec::new();
            for e in c.parser.push(b"\x1bn") {
                let cx = agora_tui::app::Ctx {
                    rows: &rows,
                    area: WIDE,
                    modes: Default::default(),
                    prog: Default::default(),
                    covered: false,
                    t: &text,
                };
                // The app also says how large the pane is; only the answers count here.
                let acts = c.app.handle(e, &cx).into_iter();
                answers.extend(acts.filter(|a| matches!(a, Action::Answer { .. })));
            }
            let [Action::Answer {
                agent,
                approval,
                answer: Answer::Deny,
            }] = answers.as_slice()
            else {
                panic!("one Deny, not {answers:?}");
            };
            assert_eq!(approval, if replaced { "n1/r2" } else { "n1/r1" });
            let tab = Target::Tab {
                agent: agent.clone(),
                approval: approval.clone(),
            };
            let sent = answer_in_tab(
                &say,
                &mut session,
                &rx,
                &mut c,
                WIDE,
                None,
                &tab,
                Answer::Deny,
                None,
            );
            assert_eq!(sent, !replaced, "{}", c.notice);
            assert_eq!(c.notice == say.text(key!("tui-look-again"), &[]), replaced);
        }
    }

    /// A Deny of a request to start an agent goes at once only from its whole card. A cut card, or another agent's request named by a
    /// command from a tab, opens a box first, and only the key pressed there denies it.
    #[test]
    fn a_start_request_not_shown_whole_is_denied_only_in_its_box() {
        let say = Say(agora_i18n::Catalog::english());
        for (case, boxed) in [("whole", false), ("cut", true), ("another", true)] {
            let h = hub(PersonRoleOnHub::Owner);
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = wide_console(WIDE);
            let a = &mut c.snapshot.as_mut().unwrap().approvals[0];
            a.action = "agent.start".into();
            let prompt = "fix it. ".repeat(if case == "cut" { 2_000 } else { 1 });
            a.detail = format!(r#"{{"kind":"codex","prompt":"{prompt}"}}"#);
            if case == "another" {
                a.agent_id = "n1/agent-2".into();
                c.app.focus = agora_tui::app::Focus::Terminal;
            }
            picture(&say, &mut c, WIDE, None);
            stand();
            c.asked = false;
            let rx = no_keys();
            let sent = command(&say, &mut session, &rx, false, &mut c, WIDE, 'n');
            assert_eq!((sent, c.asked), (!boxed, boxed), "{case}: {}", c.notice);
            assert_eq!(rows(&h).is_empty(), boxed, "{case}");
            if !boxed {
                continue;
            }
            // The same again, with the key pressed while the box is open.
            picture(&say, &mut c, WIDE, None);
            let (tx, rx) = mpsc::channel();
            let typing = std::thread::spawn(move || {
                // Pressed anew each time, once the box stood.
                while tx.send(b'n').is_ok() {
                    stand();
                }
            });
            assert!(
                command(&say, &mut session, &rx, false, &mut c, WIDE, 'n'),
                "{case}"
            );
            drop(rx);
            typing.join().unwrap();
            assert!(c.notice.contains("node.unknown"), "{case}: {}", c.notice);
        }
    }

    /// The ordinary press: the request drawn, standing there, is answered at once, by one send.
    #[test]
    fn a_key_answers_the_request_that_stood_on_the_screen() {
        for key in ['y', 'n'] {
            let h = hub(PersonRoleOnHub::Owner);
            let say = Say(agora_i18n::Catalog::english());
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = wide_console(WIDE);
            picture(&say, &mut c, WIDE, None);
            stand();
            // A picture drawn again for something else does not start the time over.
            picture(&say, &mut c, WIDE, None);
            assert!(whole_now(&say, &c, WIDE));
            let rx = no_keys();
            assert!(
                command(&say, &mut session, &rx, false, &mut c, WIDE, key),
                "{key}: {}",
                c.notice
            );
            // Sent: this hub knows no such machine, and says so.
            assert!(c.notice.contains("node.unknown"), "{key}: {}", c.notice);
            assert_eq!(rows(&h).len(), 1, "{key} goes once");
        }
    }

    /// The request on the screen was answered from elsewhere and none took its place: nothing is sent, and the line says to look.
    #[test]
    fn a_key_for_a_request_that_is_gone_sends_nothing_and_says_so() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = wide_console(WIDE);
        picture(&say, &mut c, WIDE, None);
        stand();
        c.snapshot.as_mut().unwrap().approvals.clear();
        let rx = no_keys();
        assert!(!command(&say, &mut session, &rx, false, &mut c, WIDE, 'y'));
        assert_eq!(c.notice, say.text(key!("tui-look-again"), &[]));
        // Nothing waits in the picture either: the key does nothing, as before.
        c.notice.clear();
        picture(&say, &mut c, WIDE, None);
        assert!(!command(&say, &mut session, &rx, false, &mut c, WIDE, 'y'));
        assert_eq!(c.notice, "");
        assert!(rows(&h).is_empty());
    }

    /// A request that came on the screen a moment ago is not answered at once; nor is one a box over the console just uncovered.
    #[test]
    fn a_request_is_answered_only_once_it_stood_on_the_screen() {
        let say = Say(agora_i18n::Catalog::english());
        let again = say.text(key!("tui-look-again"), &[]);
        let rx = no_keys();
        for box_before in [false, true] {
            let h = hub(PersonRoleOnHub::Owner);
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = wide_console(WIDE);
            if box_before {
                picture(&say, &mut c, WIDE, None);
                stand();
                picture(&say, &mut c, WIDE, Some(&["a question".to_string()]));
            }
            picture(&say, &mut c, WIDE, None);
            for key in ['y', 'n'] {
                c.notice.clear();
                assert!(!command(&say, &mut session, &rx, false, &mut c, WIDE, key));
                assert_eq!(c.notice, again, "{key}, after a box: {box_before}");
            }
            assert!(rows(&h).is_empty());
            stand();
            assert!(command(&say, &mut session, &rx, false, &mut c, WIDE, 'y'));
            assert!(c.notice.contains("node.unknown"), "{}", c.notice);
        }
    }

    /// A request the inspector does not show whole still opens the request box at once, which shows all of it and takes the answer.
    #[test]
    fn a_request_out_of_view_still_opens_the_request_box() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = wide_console(WIDE);
        c.app.inspector_width = 20;
        picture(&say, &mut c, WIDE, None);
        assert!(!whole_now(&say, &c, WIDE));
        c.asked = false;
        let rx = no_keys();
        assert!(!command(&say, &mut session, &rx, false, &mut c, WIDE, 'y'));
        assert!(c.asked, "the box was on the screen");
        assert_eq!(c.notice, "");
        assert!(rows(&h).is_empty());
    }

    /// With the keyboard in a tab, the commands name the first request of all agents, which the inspector beside the tab does not show: its
    /// box opens, as before.
    #[test]
    fn a_command_from_a_tab_still_opens_the_box_of_another_agents_request() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = wide_console(WIDE);
        c.snapshot.as_mut().unwrap().approvals[0].agent_id = "n1/agent-2".into();
        c.app.focus = agora_tui::app::Focus::Terminal;
        picture(&say, &mut c, WIDE, None);
        stand();
        c.asked = false;
        let rx = no_keys();
        assert!(!command(&say, &mut session, &rx, false, &mut c, WIDE, 'y'));
        assert!(c.asked, "the box was on the screen: {}", c.notice);
        assert!(rows(&h).is_empty());
    }

    /// The list of commands lies over the console: a request that came under it was not read. The one that stood before is answered from
    /// the list at once.
    #[test]
    fn a_request_that_came_under_the_commands_is_not_answered_from_them() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let rx = no_keys();
        for replaced in [true, false] {
            let mut c = wide_console(WIDE);
            picture(&say, &mut c, WIDE, None);
            stand();
            c.app.palette = Some(Default::default());
            picture(&say, &mut c, WIDE, None);
            if replaced {
                replace_request(&mut c);
            }
            picture(&say, &mut c, WIDE, None);
            stand();
            picture(&say, &mut c, WIDE, None);
            c.app.palette = None;
            let sent = command(&say, &mut session, &rx, false, &mut c, WIDE, 'y');
            assert_eq!(sent, !replaced, "{}", c.notice);
            assert_eq!(c.notice == say.text(key!("tui-look-again"), &[]), replaced);
        }
    }

    /// Types `key` every `every` for `long` while `c` is drawn and asked as its loop does, B behind A in the same place once A is answered.
    /// Returns what was sent.
    fn typed_through(wide: bool, key: u8, every: Duration, long: Duration) -> (usize, String) {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = wide_console(WIDE);
        if !wide {
            c.app.inspector_width = 20;
        }
        picture(&say, &mut c, WIDE, None);
        assert_eq!(whole_now(&say, &c, WIDE), wide);
        stand();
        let (tx, rx) = mpsc::channel();
        let typing = std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < long && tx.send(key).is_ok() {
                std::thread::sleep(every);
            }
            // Let go; another key closes a box that still asks.
            stand();
            let _ = tx.send(0x1b);
        });
        while let Ok(k) = rx.recv() {
            if k == key && command(&say, &mut session, &rx, false, &mut c, WIDE, char::from(k)) {
                replace_request(&mut c);
            }
            picture(&say, &mut c, WIDE, None);
        }
        typing.join().unwrap();
        (rows(&h).len(), c.notice)
    }

    /// A key held down repeats: it answers the request it was pressed on, and never the one that takes its place, in the inspector or in
    /// the request box, however long it is held.
    #[test]
    fn a_held_key_never_answers_the_next_request() {
        for (wide, sent) in [(true, 1), (false, 0)] {
            for key in *b"yn" {
                let (n, notice) =
                    typed_through(wide, key, Duration::from_millis(35), Duration::from_secs(3));
                assert_eq!(n, sent, "wide: {wide}, {}: {notice}", char::from(key));
            }
        }
    }

    /// Four presses in haste answer the first request at most.
    #[test]
    fn hasty_presses_answer_one_request_at_most() {
        for (wide, sent) in [(true, 1), (false, 0)] {
            let every = Duration::from_millis(100);
            let (n, notice) = typed_through(wide, b'y', every, every * 4);
            assert_eq!(n, sent, "wide: {wide}: {notice}");
        }
    }

    /// The request box takes an answer only once it stood; a refused one is said in the box, in the line that was empty, and starts the
    /// time again. Any other key leaves at once.
    #[test]
    fn a_request_box_takes_an_answer_only_once_it_stood() {
        let say = Say(agora_i18n::Catalog::english());
        let again = say.text(key!("tui-look-again"), &[]);
        struct Box_ {
            rx: mpsc::Receiver<u8>,
            shown: Vec<Vec<String>>,
        }
        impl Asker for Box_ {
            fn rx(&self) -> &mpsc::Receiver<u8> {
                &self.rx
            }
            fn show(&mut self, lines: &[String]) {
                self.shown.push(lines.to_vec());
            }
            fn frame(&mut self, _: &[u8]) {}
        }
        let lines: Vec<String> = ["Needs you", "echo one", "", "y allows it"]
            .map(String::from)
            .to_vec();
        let ms = Duration::from_millis;
        // (the pauses before each key, and what the box returns, after how long at least)
        type Case<'a> = (&'a [(u64, u8)], u8, u64, bool);
        let cases: [Case; 4] = [
            (&[(700, b'y')], b'y', 700, false),
            (&[(100, b'y'), (700, b'y')], b'y', 800, true),
            (&[(300, b'n'), (400, b'n'), (700, b'n')], b'n', 1_400, true),
            (&[(50, 0x1b)], 0x1b, 50, false),
        ];
        for (typed, key, after, said) in cases {
            let (tx, rx) = mpsc::channel();
            let typed = typed.to_vec();
            let typing = std::thread::spawn(move || {
                for (pause, k) in typed {
                    std::thread::sleep(ms(pause));
                    let _ = tx.send(k);
                }
                // The box must not see the keyboard end before it read the last key.
                std::thread::sleep(ms(300));
            });
            let mut ask = Box_ {
                rx,
                shown: Vec::new(),
            };
            let start = Instant::now();
            let got = request_key(&say, &mut ask, &lines, Duration::from_secs(5));
            assert_eq!(got, Some(key));
            assert!(start.elapsed() >= ms(after), "{:?}", start.elapsed());
            let last = ask.shown.last().unwrap();
            assert_eq!(last.contains(&again), said, "{last:?}");
            assert_eq!(last.len(), lines.len(), "the box stays as high as it was");
            typing.join().unwrap();
        }
        // A box of its keys alone is not higher either.
        assert_eq!(with_look_again(&say, &["y allows it".to_string()]), [again]);
    }

    /// Only an answer key that was refused starts the time again, and only for its own request.
    #[test]
    fn a_refused_answer_starts_the_time_of_its_request_again() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut d = Drawn::default();
        d.show(vec![("a".into(), true), ("b".into(), true)], at(0));
        d.refused("a", at(400));
        d.refused("gone", at(450));
        assert_eq!(d.seen("a", at(999)), Seen::JustNow { whole: true });
        assert_eq!(d.seen("a", at(1_000)), Seen::Stood { whole: true });
        assert_eq!(d.seen("b", at(600)), Seen::Stood { whole: true });
        // Drawn again for another reason, it goes on from there.
        d.show(vec![("a".into(), true)], at(700));
        assert_eq!(d.seen("a", at(1_000)), Seen::Stood { whole: true });
    }

    #[test]
    fn a_request_stands_from_its_first_picture() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let one = |id: &str, whole: bool| vec![(id.to_string(), whole)];
        let mut d = Drawn::default();
        assert_eq!(d.seen("a", at(0)), Seen::Not);
        d.show(one("a", true), at(0));
        d.show(one("a", true), at(500));
        assert_eq!(d.seen("a", at(599)), Seen::JustNow { whole: true });
        assert_eq!(d.seen("a", at(600)), Seen::Stood { whole: true });
        // In view only now: what the person could read of it is new.
        d.show(one("b", false), at(700));
        d.show(one("b", true), at(2_000));
        assert_eq!(d.seen("a", at(2_000)), Seen::Not);
        assert_eq!(d.seen("b", at(2_599)), Seen::JustNow { whole: true });
        // The same request in the inspector and in its tab: in view when one of them shows all of it.
        let mut d = Drawn::default();
        d.show(vec![("a".into(), true), ("a".into(), false)], at(0));
        assert_eq!(d.seen("a", at(600)), Seen::Stood { whole: true });
    }

    #[test]
    fn t18923_a_clipped_start_loses_its_reading_when_replaced() {
        let say = Say(agora_i18n::Catalog::english());
        for back in [false, true] {
            let h = hub(PersonRoleOnHub::Owner);
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = wide_console(WIDE);
            let show = |c: &mut Console, id: &str| {
                let a = &mut c.snapshot.as_mut().unwrap().approvals[0];
                a.action = "agent.start".into();
                a.approval_id = id.into();
                let prompt = "read it all. ".repeat(1200);
                a.detail = format!(r#"{{"kind":"codex","prompt":"{prompt}"}}"#);
                picture(&say, c, WIDE, None);
            };
            // Both cards have been read before. Neither reading survives a change of card.
            for id in ["n1/r2", "n1/r1"] {
                show(&mut c, id);
                c.drawn_requests.mark_read(id);
            }
            show(&mut c, "n1/r2");
            if back {
                show(&mut c, "n1/r1");
            }
            stand();
            assert!(
                !command(&say, &mut session, &no_keys(), false, &mut c, WIDE, 'y'),
                "back={back}"
            );
            assert!(rows(&h).is_empty());
            assert_eq!(c.notice, say.text(key!("tui-app-start-read-first"), &[]));
        }
    }

    #[test]
    fn t18923_reading_follows_the_card_through_resize_and_palette() {
        let t = Instant::now();
        let mut d = Drawn::default();
        d.show(vec![("a".into(), false), ("b".into(), false)], t);
        d.mark_read("a");
        d.mark_read("b");
        d.show(vec![("a".into(), true), ("b".into(), false)], t + STAND_FOR);
        assert!(d.read("a") && d.read("b"));
        assert_eq!(d.seen("a", t + STAND_FOR), Seen::JustNow { whole: true });
        d.show_covered(
            vec![("a".into(), false), ("b".into(), false)],
            t + STAND_FOR,
        );
        assert!(d.read("a") && d.read("b"));
        d.cover();
        assert_eq!(d.seen("a", t + STAND_FOR * 2), Seen::Not);
        d.show(
            vec![("a".into(), false), ("b".into(), false)],
            t + STAND_FOR * 2,
        );
        assert!(d.read("a") && d.read("b"));
        assert_eq!(
            d.seen("a", t + STAND_FOR * 2),
            Seen::JustNow { whole: false }
        );
        d.show(vec![("b".into(), false)], t + STAND_FOR * 3);
        d.mark_read("a");
        assert!(!d.read("a") && d.read("b"));
    }

    #[test]
    fn t18923_split_loop_rejects_both_keys_on_replacement_then_denies_once() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        let t = Instant::now();
        let mut d = Drawn::default();
        d.show(split_requests(c.snapshot.as_ref().unwrap(), &c.selected), t);
        replace_request(&mut c);
        let s = c.snapshot.as_ref().unwrap();
        let mut notice = String::new();
        for (i, key) in b"ynn".iter().copied().enumerate() {
            assert_eq!(plain_key(false, true, key), PlainKey::Answer);
            let now = t + STAND_FOR * (i as u32 + 1);
            let sent = split_answer_turn(
                &say,
                &mut session,
                s,
                &c.selected,
                &mut d,
                &no_keys(),
                false,
                key,
                now,
                &mut notice,
            );
            assert_eq!(sent, i == 2);
            assert_eq!(rows(&h).len(), usize::from(sent));
            if i == 1 {
                d.show(split_requests(s, &c.selected), now);
            }
        }
        assert!(notice.contains("node.unknown"), "{notice}");
    }

    #[test]
    fn t18989_a_question_never_reuses_another_tabs_picture() {
        let mut c = wide_console(WIDE);
        c.app.tabs = vec!["mac/a".into(), "win/a".into()];
        c.app.active = 0;
        let tiles = Default::default();
        let back = AnswerBackdrop::new(&c, WIDE, None, &tiles);
        assert!(back.matches(&c, WIDE));
        assert!(!back.matches(&c, Area { width: 80, ..WIDE }));
        c.app.active = 1;
        assert!(!back.matches(&c, WIDE));
        c.app.active = 0;
        c.selected = "win/a".into();
        assert!(!back.matches(&c, WIDE));
    }

    #[test]
    fn t18951_start_reader_hints_fit_the_footer_without_covering_the_card() {
        let area = Area { width: 80, ..WIDE };
        for catalog in [
            agora_i18n::Catalog::english(),
            agora_i18n::Catalog::turkish(),
        ] {
            let say = Say(catalog);
            for in_tab in [false, true] {
                for read in [false, true] {
                    let mut c = wide_console(area);
                    c.notice = start_reader_notice(&say, in_tab, read);
                    assert!(!c.notice.contains("Enter"));
                    assert!(c.notice.contains(if in_tab { "Alt+Y" } else { "y" }));
                    assert!(agora_tui::app::text_width(&c.notice) <= 53, "{}", c.notice);
                    c.note.open = true;
                    picture(&say, &mut c, area, None);
                    assert!(!c.note.drawn, "{}", c.notice);
                }
            }
        }
    }

    #[test]
    fn t18923_a_long_notice_does_not_forget_a_read_start_at_eighty_columns() {
        let say = Say(agora_i18n::Catalog::english());
        let area = Area { width: 80, ..WIDE };
        for notice in [
            say.text(key!("tui-app-start-read"), &[]),
            "another long notice ".repeat(5),
        ] {
            let h = hub(PersonRoleOnHub::Owner);
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = wide_console(area);
            let a = &mut c.snapshot.as_mut().unwrap().approvals[0];
            a.action = "agent.start".into();
            let prompt = "read it all. ".repeat(1200);
            a.detail = format!(r#"{{"kind":"codex","prompt":"{prompt}"}}"#);
            let id = a.approval_id.clone();
            picture(&say, &mut c, area, None);
            c.drawn_requests.mark_read(&id);
            let long = notice != say.text(key!("tui-app-start-read"), &[]);
            c.notice = notice;
            c.note.open = true;
            picture(&say, &mut c, area, None);
            assert_eq!(c.note.drawn, long);
            c.note.open = false;
            c.notice.clear();
            picture(&say, &mut c, area, None);
            stand();
            assert!(
                command(&say, &mut session, &no_keys(), false, &mut c, area, 'y'),
                "{}",
                c.notice
            );
            assert_eq!(rows(&h).len(), 1);
        }
    }

    #[test]
    fn t18923_request_clock_does_not_change_the_card_or_box_geometry() {
        let say = Say(agora_i18n::Catalog::turkish());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let mut c = wide_console(WIDE);
        let s = c.snapshot.as_mut().unwrap();
        s.approvals[0].expires_at_ms = now_ms() + 55_000;
        let expiry = s.approvals[0].expires_at_ms;
        let lines = request_box_lines(&say, s, &s.approvals[0]);
        let layout = agora_tui::app::dialog_layout(WIDE, &lines);
        let rows = app_rows_with_signs(s, now_ms(), &text, &c.signs, false);
        let whole = whole_now(&say, &c, WIDE);
        draw_console(&say, &mut c, &rows, None, None, None, WIDE, None, None);
        assert!(c.request_tick <= expiry);
        stand();
        draw_console(&say, &mut c, &rows, None, None, None, WIDE, None, None);
        assert!(matches!(
            c.drawn_requests.seen("n1/r1", Instant::now()),
            Seen::Stood { .. }
        ));
        assert_eq!(whole_now(&say, &c, WIDE), whole);
        c.box_expiry = expiry;
        picture(&say, &mut c, WIDE, Some(&lines));
        assert!(c.request_tick <= expiry);
        assert_eq!(layout, agora_tui::app::dialog_layout(WIDE, &lines));
        c.box_expiry = 0;
        picture(&say, &mut c, WIDE, Some(&lines));
        assert_eq!(c.request_tick, u64::MAX);
    }

    /// The earlier split view: y and n answer only the request of the last picture, once it stood there.
    #[test]
    fn the_split_view_answers_only_the_request_it_drew() {
        let mut c = console();
        let t = Instant::now();
        let mut d = Drawn::default();
        let s = c.snapshot.clone().unwrap();
        d.show(split_requests(&s, &c.selected), t);
        assert!(!split_may_answer(&s, &c.selected, &mut d, t));
        // The key it refused started the time again.
        let at = t + Duration::from_millis(300);
        assert!(!split_may_answer(&s, &c.selected, &mut d, at));
        assert!(!split_may_answer(&s, &c.selected, &mut d, t + STAND_FOR));
        let quiet = t + STAND_FOR * 2;
        assert!(split_may_answer(&s, &c.selected, &mut d, quiet));
        replace_request(&mut c);
        let s = c.snapshot.clone().unwrap();
        assert!(!split_may_answer(&s, &c.selected, &mut d, quiet));
        // The one it drew is gone; then nothing waits and nothing was drawn: the key is as it was.
        assert!(!split_may_answer(&Snapshot::default(), "", &mut d, t));
        assert!(split_may_answer(
            &Snapshot::default(),
            "",
            &mut Drawn::default(),
            t
        ));
    }

    #[test]
    fn a_viewers_console_learns_it_on_connecting_and_sends_nothing_its_keys_or_answers_would_have_refused(
    ) {
        let h = hub(PersonRoleOnHub::Viewer);
        let say = Say(agora_i18n::Catalog::english());
        let watching = say.text(key!("tui-viewer-watching"), &[]);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        assert!(
            c.app.viewer,
            "the console knows a viewer from the hub's first frame"
        );
        assert_eq!(c.role, agora_tui::picker::Role::Limited);
        let (_tx, rx) = mpsc::channel::<u8>();
        let area = Area::new(0, 0, 100, 30);
        // A key that would stop, remove, resume, start or answer: the line says why, and nothing goes to the hub.
        for k in ['x', 'd', 'u', 's', 'f', START_HELPER, 'v', 'y', 'n'] {
            c.notice.clear();
            assert!(
                !command(&say, &mut session, &rx, false, &mut c, area, k),
                "{k}"
            );
            assert_eq!(c.notice, watching, "{k}");
        }
        // Alt+Y in an agent's tab answers through the same path, and is held back too.
        c.notice.clear();
        let tab = Target::Tab {
            agent: "n1/agent-1".into(),
            approval: "n1/r1".into(),
        };
        assert!(!answer_command(
            &say,
            &mut session,
            &rx,
            &mut c,
            area,
            &tab,
            Answer::Allow,
            None
        ));
        assert_eq!(c.notice, watching);
        // Anything the hub would answer has had time to arrive.
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            let _ = session.next(Duration::from_millis(50));
        }
        assert_eq!(rows(&h), Vec::<(String, String)>::new());
    }

    /// ADR-0096: a Helper's first message goes with `agent.prompt` once the agent is in the snapshot, running between turns and without
    /// a terminal. A machine that is away keeps it waiting for the next snapshot; a refusal for good (here a viewer's session) ends it;
    /// an agent that turned out to have a terminal gets none.
    #[test]
    fn a_helpers_first_message_waits_for_its_machine_and_a_refusal_for_good_ends_it() {
        let ready = |c: &mut Console, terminal: bool| {
            let s = c.snapshot.as_mut().unwrap();
            s.agents[0].state = agora_protocol::v1::AgentState::Idle as i32;
            s.terminals = if terminal {
                vec![agora_protocol::v1::TerminalSnapshot {
                    agent_id: "n1/agent-1".into(),
                    node_id: "n1".into(),
                    ..Default::default()
                }]
            } else {
                Vec::new()
            };
        };
        let now = Instant::now();
        // The owner's session: the hub knows the agent but its machine is not connected now, so the prompt does not reach it and
        // the message waits.
        let h = hub(PersonRoleOnHub::Owner);
        {
            use prost::Message;
            let support = agora_protocol::handshake::Support {
                generations: vec![1],
                capabilities: vec![],
                required: vec![],
            };
            let mut node =
                agora_hub::session::NodeSession::new(h.state.hub.store(), "n1", &support);
            node.hello(
                &agora_protocol::v1::Hello {
                    role: agora_protocol::v1::Role::Node as i32,
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
            node.resume(&agora_protocol::v1::Resume::default()).unwrap();
            use agora_protocol::v1::event::Body;
            let bodies = [
                Body::NodeOnline(agora_protocol::v1::NodeOnline {
                    node_id: "n1".into(),
                    ..Default::default()
                }),
                Body::AgentStarted(agora_protocol::v1::AgentStarted {
                    agent_id: "agent-1".into(),
                    node_id: "n1".into(),
                    kind: "chat".into(),
                    ..Default::default()
                }),
            ];
            for (seq, body) in (1..).zip(bodies) {
                let event = agora_protocol::v1::Event {
                    producer_id: "n1".into(),
                    seq,
                    at_ms: seq,
                    body: Some(body),
                };
                h.state
                    .hub
                    .ingest(&mut node, &event.encode_to_vec())
                    .unwrap();
            }
        }
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        c.first_messages
            .queue("n1/agent-1", "brief", now, agora_tui::helper::First::Chat);
        send_first_messages(
            &mut session,
            c.snapshot.as_ref().unwrap(),
            &mut c.first_messages,
            now,
        );
        assert!(!c.first_messages.is_empty(), "working: not sent yet");
        ready(&mut c, false);
        for _ in 0..2 {
            send_first_messages(
                &mut session,
                c.snapshot.as_ref().unwrap(),
                &mut c.first_messages,
                now,
            );
            assert!(
                !c.first_messages.is_empty(),
                "the machine is away: it waits"
            );
        }
        // With a terminal it is given up, unsent.
        ready(&mut c, true);
        send_first_messages(
            &mut session,
            c.snapshot.as_ref().unwrap(),
            &mut c.first_messages,
            now,
        );
        assert!(c.first_messages.is_empty());
        // A viewer's session is refused for good: nothing waits after it.
        let h = hub(PersonRoleOnHub::Viewer);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        ready(&mut c, false);
        c.first_messages
            .queue("n1/agent-1", "brief", now, agora_tui::helper::First::Chat);
        send_first_messages(
            &mut session,
            c.snapshot.as_ref().unwrap(),
            &mut c.first_messages,
            now,
        );
        assert!(c.first_messages.is_empty());
    }

    /// #1140: a viewer's chat tab has no line to type on: neither a request nor a mode or model switch is sent, nothing typed is kept,
    /// and the footer says why. The session sends neither either. The owner's Activity gets no row.
    #[test]
    fn a_viewers_chat_tab_takes_no_typing_and_sends_no_request_or_switch() {
        let h = hub(PersonRoleOnHub::Viewer);
        let say = Say(agora_i18n::Catalog::english());
        let watching = say.text(key!("tui-viewer-watching"), &[]);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        assert!(c.app.viewer);
        // Nothing waits: Enter would send at once (a waiting request holds the draft whatever the role).
        if let Some(s) = c.snapshot.as_mut() {
            s.approvals.clear();
        }
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut pane = chat_pane(&c);
        for typed in [
            &b"hello\r"[..],
            b"/mode plan\r",
            b"/model big\r",
            b"/stop\r",
            b"/effort high\r",
            b"h",
            b"i",
        ] {
            c.notice.clear();
            chat_input(&say, &mut session, &rx, &mut c, &mut pane, typed);
            assert_eq!(c.notice, watching, "{typed:?}");
            assert!(pane.typed.is_empty(), "{typed:?}");
        }
        let forbidden = Err(agora_protocol::ErrorCode::AuthForbidden
            .as_str()
            .to_string());
        assert_eq!(session.prompt("n1", "agent-1", "hello"), forbidden);
        assert_eq!(
            session.set_option("n1", "agent-1", false, "plan"),
            forbidden
        );
        assert_eq!(session.set_option("n1", "agent-1", true, "big"), forbidden);
        // ADR-0090: neither is Stop turn nor a setting, even when asked directly.
        assert_eq!(session.cancel_turn("n1", "agent-1", false), forbidden);
        assert_eq!(
            session
                .set_config("n1", "agent-1", "effort", "high")
                .map_err(|e| e.code),
            forbidden
        );
        let stop = turn_command(
            &say,
            &mut session,
            &mut Plain::new(&rx),
            ("n1", "agent-1"),
            &agora_tui::chat::Ask::Stop { drop_queue: true },
        );
        assert_eq!(stop.1, TurnDone::Nothing);
        assert!(stop.0.contains("auth.forbidden"), "{stop:?}");
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            let _ = session.next(Duration::from_millis(50));
        }
        assert_eq!(rows(&h), Vec::<(String, String)>::new());
    }

    /// The same chat tab in a member's console takes what is typed (the viewer's above is not one that never does).
    #[test]
    fn a_members_chat_tab_takes_typing() {
        let h = hub(PersonRoleOnHub::Member);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut pane = chat_pane(&c);
        c.notice.clear();
        chat_input(&say, &mut session, &rx, &mut c, &mut pane, b"hi");
        assert_eq!(pane.typed, b"hi");
        assert!(c.notice.is_empty());
    }

    /// ADR-0090 TUI slice 3: Tab in the chat tab puts the first command the agent offers that matches the `/word` in the line (`/name `)
    /// and sends nothing; with no match, on another line, in a paste or in a viewer's tab it is ignored as before.
    #[test]
    fn tab_in_the_chat_tab_completes_a_slash_command_and_sends_nothing() {
        use agora_protocol::v1::AgentCommand;
        let h = hub(PersonRoleOnHub::Member);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut pane = chat_pane(&c);
        pane.commands = ["compact", "review"]
            .map(|n| AgentCommand {
                name: n.into(),
                description: format!("{n} it"),
                input_hint: String::new(),
            })
            .into();
        let mut tab = |pane: &mut ChatPane, c: &mut Console, bytes: &[u8]| {
            chat_input(&say, &mut session, &rx, c, pane, bytes);
        };
        // `/re` has one match: the line becomes `/review ` and nothing was sent (no note, the line stays for the person to finish).
        pane.typed = b"/re".to_vec();
        tab(&mut pane, &mut c, b"\t");
        assert_eq!(pane.typed, b"/review ");
        assert!(c.notice.is_empty() && pane.note.is_empty());
        // A second Tab is past the word: the line stays.
        tab(&mut pane, &mut c, b"\t");
        assert_eq!(pane.typed, b"/review ");
        // No match, a plain line, and an empty line: ignored, as Tab was.
        for (typed, same) in [
            (&b"/zzz"[..], &b"/zzz"[..]),
            (b"hello", b"hello"),
            (b"", b""),
        ] {
            pane.typed = typed.to_vec();
            tab(&mut pane, &mut c, b"\t");
            assert_eq!(pane.typed, same, "{typed:?}");
        }
        // A paste that holds a tab is not Tab: its tab is dropped as before and the rest is typed.
        pane.typed = b"/re".to_vec();
        tab(&mut pane, &mut c, b"a\tb");
        assert_eq!(pane.typed, b"/reab");
    }

    /// ADR-0090 TUI slice 4: in the chat tab a tool call's output shows its first rows with how many more there are, `/output` shows
    /// them all and again folds them, and nothing is sent for it.
    #[test]
    fn the_chat_tab_folds_a_tool_calls_output_and_output_unfolds_it() {
        use agora_protocol::v1::{ChatEntry, ChatKind, ChatRole, ToolStatus};
        let say = Say(agora_i18n::Catalog::english());
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        if let Some(s) = c.snapshot.as_mut() {
            s.approvals.clear();
        }
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut pane = chat_pane(&c);
        pane.entries = vec![ChatEntry {
            entry_id: 1,
            role: ChatRole::Agent as i32,
            kind: ChatKind::ToolCall as i32,
            text: r#"{"tool":"Run","arguments":{"command":"cargo test"}}"#.into(),
            call_id: "c1".into(),
            status: ToolStatus::Completed as i32,
            output: (1..=12).map(|n| format!("line {n} of it\n")).collect(),
            ..Default::default()
        }];
        let area = Area::new(0, 0, 100, 40);
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(
            drawn.iter().any(|l| l.contains("line 6 of it")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().all(|l| !l.contains("line 7 of it")),
            "{drawn:?}"
        );
        assert!(drawn.iter().any(|l| l.contains("6 more rows")), "{drawn:?}");
        for b in b"/output\r" {
            chat_input(&say, &mut session, &rx, &mut c, &mut pane, &[*b]);
        }
        assert!(pane.output && pane.typed.is_empty() && pane.note.is_empty());
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(
            drawn.iter().any(|l| l.contains("line 12 of it")),
            "{drawn:?}"
        );
        assert!(drawn.iter().all(|l| !l.contains("more rows")), "{drawn:?}");
        for b in b"/output\r" {
            chat_input(&say, &mut session, &rx, &mut c, &mut pane, &[*b]);
        }
        assert!(!pane.output);
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(
            drawn.iter().all(|l| !l.contains("line 12 of it")),
            "{drawn:?}"
        );
    }

    /// ADR-0090 step 7 in the chat tab: `/thinking` shows and hides the thinking, `/effort` and `/set` are read against the agent's
    /// settings (one that acts without asking is typed twice), and the line above the conversation says the effort; nothing of this is
    /// sent as a request.
    #[test]
    fn the_chat_tab_reads_thinking_effort_and_settings() {
        use agora_protocol::v1::{
            ChatEntry, ChatKind, ChatRole, SessionConfigCategory, SessionConfigOption,
            SessionConfigType, SessionOption,
        };
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console();
        if let Some(s) = c.snapshot.as_mut() {
            s.approvals.clear();
        }
        let mut pane = chat_pane(&c);
        pane.entries = vec![ChatEntry {
            entry_id: 1,
            role: ChatRole::Agent as i32,
            kind: ChatKind::Thought as i32,
            text: "a private thought".into(),
            ..Default::default()
        }];
        let choice = |id: &str, skips: bool| SessionOption {
            id: id.into(),
            name: id.into(),
            skips_permissions: skips,
            ..Default::default()
        };
        pane.options = vec![SessionConfigOption {
            id: "effort".into(),
            name: "Effort".into(),
            category: SessionConfigCategory::ThoughtLevel as i32,
            r#type: SessionConfigType::Select as i32,
            current: "low".into(),
            choices: vec![
                choice("low", false),
                choice("high", false),
                choice("free", true),
            ],
            ..Default::default()
        }];
        let area = Area::new(0, 0, 100, 24);
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(drawn[0].contains("effort low"), "{drawn:?}");
        assert!(drawn.iter().all(|l| !l.contains("private")), "{drawn:?}");
        assert!(drawn.iter().any(|l| l.contains("/stop")), "{drawn:?}");
        // A session is never reached by these: no hub is needed.
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let (_tx, rx) = mpsc::channel::<u8>();
        // Typed key by key, then Enter (several bytes at once are a paste, whose line break is a space).
        let type_line = |say: &Say,
                         session: &mut Session,
                         rx: &mpsc::Receiver<u8>,
                         c: &mut Console,
                         pane: &mut ChatPane,
                         line: &str| {
            for b in line.bytes().chain(*b"\r") {
                chat_input(say, session, rx, c, pane, &[b]);
            }
        };
        type_line(&say, &mut session, &rx, &mut c, &mut pane, "/thinking");
        assert!(pane.thoughts);
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(
            drawn.iter().any(|l| l.contains("a private thought")),
            "{drawn:?}"
        );
        type_line(&say, &mut session, &rx, &mut c, &mut pane, "/effort huge");
        assert!(pane.note.contains("low, high, free"), "{}", pane.note);
        type_line(&say, &mut session, &rx, &mut c, &mut pane, "/effort low");
        assert!(pane.note.contains("already"), "{}", pane.note);
        type_line(
            &say,
            &mut session,
            &rx,
            &mut c,
            &mut pane,
            "/set nothing on",
        );
        assert!(pane.note.contains("effort"), "{}", pane.note);
        type_line(&say, &mut session, &rx, &mut c, &mut pane, "/effort free");
        assert_eq!(pane.confirming.as_deref(), Some("/effort free"));
        assert!(pane.note.contains("without asking"), "{}", pane.note);
        assert_eq!(rows(&h), Vec::<(String, String)>::new());
    }

    /// ADR-0066: the start's settings question, driven key by key through to the launch it sends: the chosen pairs in the manifest's
    /// order, signed over `directory-action-v4` exactly as sent (the node's own message builder checks it); an arrow types nothing into
    /// a typed setting, and Esc sends no start.
    #[test]
    fn the_start_asks_the_settings_and_signs_what_it_sends() {
        use agora_protocol::v1::LaunchSettingSpec;
        use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
        struct Keys {
            rx: mpsc::Receiver<u8>,
        }
        impl Asker for Keys {
            fn rx(&self) -> &mpsc::Receiver<u8> {
                &self.rx
            }
            fn show(&mut self, _: &[String]) {}
            fn frame(&mut self, _: &[u8]) {}
        }
        let keys = |bytes: &[u8]| {
            let (tx, rx) = mpsc::channel();
            for b in bytes {
                tx.send(*b).unwrap();
            }
            Keys { rx }
        };
        let say = Say(agora_i18n::Catalog::english());
        let specs = || {
            vec![
                LaunchSettingSpec {
                    id: "effort".into(),
                    label: "launch-setting-effort".into(),
                    values: vec!["low".into(), "high".into()],
                    default_value: String::new(),
                },
                LaunchSettingSpec {
                    id: "model".into(),
                    values: Vec::new(),
                    ..Default::default()
                },
            ]
        };
        // `3` picks "high"; then "o4", an Up arrow (ESC [ A, which is `k` in a list) and Enter.
        let mut ask = keys(b"3o4\x1b[A\r");
        let chosen = ask_settings(&say, &mut ask, specs(), &[]).unwrap();
        let want = vec![
            ("effort".to_string(), "high".to_string()),
            ("model".to_string(), "o4".to_string()),
        ];
        assert_eq!(chosen, want);
        assert_eq!(ask_settings(&say, &mut keys(b"\x1b"), specs(), &[]), None);
        // ADR-0066 decision 3: last time's choice is preselected, so Enter twice starts with it again; `1` still gives the default.
        assert_eq!(
            ask_settings(&say, &mut keys(b"\r\r"), specs(), &want).as_ref(),
            Some(&want)
        );
        assert_eq!(
            ask_settings(&say, &mut keys(b"1\r"), specs(), &want),
            Some(vec![("model".to_string(), "o4".to_string())])
        );
        assert_eq!(
            ask_settings(&say, &mut keys(b""), Vec::new(), &[]),
            Some(Vec::new())
        );
        let (device, _) = Device::generate().unwrap();
        let launch = signed_launch(
            &device,
            "laptop",
            ("/home/me/app", "proj-1", "codex"),
            false,
            (vec!["fast".into()], Vec::new()),
            chosen,
            ("", ""),
            1_000,
        )
        .unwrap();
        let sent: Vec<(String, String)> = launch
            .settings
            .iter()
            .map(|s| (s.id.clone(), s.value.clone()))
            .collect();
        assert_eq!(sent, want);
        let auth = launch.authorization.unwrap();
        let message = agora_node::directory::launch_signed_message_v4(
            "laptop",
            "/home/me/app",
            "codex",
            "proj-1",
            false,
            false,
            &launch.launch_options,
            &launch.confirmed_launch_options,
            &sent,
            &auth.nonce,
            auth.expires_at_ms,
        );
        let key: Vec<u8> = (0..device.public_key_hex().len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&device.public_key_hex()[i..i + 2], 16).unwrap())
            .collect();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &key)
            .verify(&message, &auth.signature)
            .expect("the node's v4 message verifies");
        // ADR-0154: a picked conversation is sent and signed over `directory-action-v6`, so no hub can add, swap or drop it.
        let launch = signed_launch(
            &device,
            "laptop",
            ("/home/me/app", "proj-1", "codex"),
            false,
            (Vec::new(), Vec::new()),
            sent.clone(),
            ("", "0f3c2a9e-1b2d"),
            1_000,
        )
        .unwrap();
        assert_eq!(launch.resume_session_id, "0f3c2a9e-1b2d");
        let auth = launch.authorization.unwrap();
        let message = agora_node::directory::launch_signed_message_v6(
            "laptop",
            "/home/me/app",
            "codex",
            "proj-1",
            false,
            false,
            &[],
            &[],
            &sent,
            "",
            "0f3c2a9e-1b2d",
            &auth.nonce,
            auth.expires_at_ms,
        );
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &key)
            .verify(&message, &auth.signature)
            .expect("the node's v6 message verifies");
        // ADR-0134 (t-6790): a chosen account is sent and signed over `directory-action-v5`, so no hub can add, swap or drop it.
        let account = "acct-0123456789abcdef";
        let launch = signed_launch(
            &device,
            "laptop",
            ("/home/me/app", "proj-1", "codex"),
            false,
            (Vec::new(), Vec::new()),
            sent.clone(),
            (account, ""),
            1_000,
        )
        .unwrap();
        assert_eq!(launch.account_id, account);
        let auth = launch.authorization.unwrap();
        let message = agora_node::directory::launch_signed_message_v5(
            "laptop",
            "/home/me/app",
            "codex",
            "proj-1",
            false,
            false,
            &[],
            &[],
            &sent,
            account,
            &auth.nonce,
            auth.expires_at_ms,
        );
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &key)
            .verify(&message, &auth.signature)
            .expect("the node's v5 message verifies");
    }

    /// ADR-0134 (t-6790): the account question of a start in a folder: nothing asked when the machine has no account for the kind;
    /// Enter keeps the machine's choice (sends nothing); a number picks an account or the tool's own sign-in; a list that failed is said
    /// and still starts with the machine's choice; Esc starts nothing.
    #[test]
    fn the_start_asks_which_account_as_the_window_does() {
        use agora_protocol::v1::{AccountStatus, AgentAccount};
        struct Keys {
            rx: mpsc::Receiver<u8>,
        }
        impl Asker for Keys {
            fn rx(&self) -> &mpsc::Receiver<u8> {
                &self.rx
            }
            fn show(&mut self, _: &[String]) {}
            fn frame(&mut self, _: &[u8]) {}
        }
        let keys = |bytes: &[u8]| {
            let (tx, rx) = mpsc::channel();
            for b in bytes {
                tx.send(*b).unwrap();
            }
            Keys { rx }
        };
        let say = Say(agora_i18n::Catalog::english());
        let a = |id: &str, chosen: bool| AgentAccount {
            id: id.into(),
            kind: "codex".into(),
            label: "Work".into(),
            status: AccountStatus::Ready as i32,
            chosen,
        };
        let (one, two) = ("acct-0123456789abcdef", "acct-fedcba9876543210");
        assert_eq!(
            ask_account(&say, &mut keys(b""), "codex", || Ok(Vec::new())),
            Some(String::new()),
            "nothing to ask"
        );
        assert_eq!(
            ask_account(&say, &mut keys(b"\r"), "codex", || Ok(vec![
                a(one, true),
                a(two, false)
            ])),
            Some(String::new())
        );
        assert_eq!(
            ask_account(&say, &mut keys(b"3"), "codex", || Ok(vec![
                a(one, true),
                a(two, false)
            ])),
            Some(two.to_string())
        );
        assert_eq!(
            ask_account(&say, &mut keys(b"4"), "codex", || Ok(vec![
                a(one, true),
                a(two, false)
            ])),
            Some(agora_tui::account::NONE.to_string())
        );
        assert_eq!(
            ask_account(&say, &mut keys(b"\r"), "codex", || Err(
                "auth.forbidden".into()
            )),
            Some(String::new())
        );
        assert_eq!(
            ask_account(&say, &mut keys(b"\x1b"), "codex", || Ok(vec![a(
                one, false
            )])),
            None
        );
    }

    /// ADR-0154: the conversation question of a start in a folder: nothing asked when the machine lists none; Enter starts a new one; a
    /// number picks an earlier one; one an agent holds starts nothing and names that agent; a list that failed still offers a new one.
    #[test]
    fn the_start_offers_the_earlier_conversations_and_never_one_an_agent_holds() {
        use agora_protocol::v1::{NativeSession, NativeSessionOpenState as S};
        struct Keys {
            rx: mpsc::Receiver<u8>,
            shown: Vec<String>,
        }
        impl Asker for Keys {
            fn rx(&self) -> &mpsc::Receiver<u8> {
                &self.rx
            }
            fn show(&mut self, lines: &[String]) {
                self.shown = lines.to_vec();
            }
            fn frame(&mut self, _: &[u8]) {}
        }
        let keys = |bytes: &[u8]| {
            let (tx, rx) = mpsc::channel();
            for b in bytes {
                tx.send(*b).unwrap();
            }
            Keys {
                rx,
                shown: Vec::new(),
            }
        };
        let say = Say(agora_i18n::Catalog::english());
        let one = |id: &str, title: &str, state: S, agent: &str| NativeSession {
            session_id: id.into(),
            title: title.into(),
            updated_at_ms: now_ms(),
            open_state: state as i32,
            open_agent_id: agent.into(),
            ..Default::default()
        };
        let listed = || {
            Ok(vec![
                one("a1", "fix the build", S::None, ""),
                one("b2", "", S::Running, "agent-3"),
                one("c3", "", S::Interrupted, "agent-4"),
            ])
        };
        assert_eq!(
            ask_session(&say, &mut keys(b""), "n1", || Ok(Vec::new())),
            Picked::New
        );
        assert_eq!(
            ask_session(&say, &mut keys(b"\r"), "n1", listed),
            Picked::New
        );
        let mut ask = keys(b"2");
        assert_eq!(
            ask_session(&say, &mut ask, "n1", listed),
            Picked::Earlier("a1".into())
        );
        assert!(
            ask.shown.iter().any(|l| l.contains("fix the build")),
            "{:?}",
            ask.shown
        );
        let Picked::Said(line) = ask_session(&say, &mut keys(b"3"), "n1", listed) else {
            panic!("a running one is not started");
        };
        assert!(line.contains("n1/agent-3"), "{line}");
        let Picked::Said(line) = ask_session(&say, &mut keys(b"4"), "n1", listed) else {
            panic!("an interrupted one is not started");
        };
        assert!(
            line.contains("n1/agent-4") && line.contains("Resume"),
            "{line}"
        );
        assert_eq!(
            ask_session(&say, &mut keys(b"\x1b"), "n1", listed),
            Picked::Said(String::new())
        );
        let mut ask = keys(b"\r");
        let failed = || Err("node.timeout".to_string());
        assert_eq!(ask_session(&say, &mut ask, "n1", failed), Picked::New);
        assert!(
            ask.shown.iter().any(|l| l.contains("node.timeout")),
            "{:?}",
            ask.shown
        );
    }

    /// Review of #1242, F2: Stop turn and showing the thinking go through while the agent's request waits (a turn that waits for an
    /// answer is the one most wanted stopped); any other line still waits for the answer.
    #[test]
    fn stop_is_sent_while_a_request_waits() {
        use agora_protocol::v1::{ChatEntry, ChatKind, ChatRole, PermissionOutcome};
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console();
        let mut pane = chat_pane(&c);
        assert!(c
            .snapshot
            .as_ref()
            .and_then(|s| waiting_for(s, &pane.agent))
            .is_some());
        // A node that speaks the rich form shows the waiting request in the conversation.
        pane.entries = vec![ChatEntry {
            entry_id: 1,
            role: ChatRole::Agent as i32,
            kind: ChatKind::Permission as i32,
            permission_outcome: PermissionOutcome::Pending as i32,
            ..Default::default()
        }];
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let (_tx, rx) = mpsc::channel::<u8>();
        let answer_first = say.text(key!("tui-chat-answer-first"), &[]);
        let typed = |line: &str, c: &mut Console, pane: &mut ChatPane, session: &mut Session| {
            for b in line.bytes().chain(*b"\r") {
                chat_input(&say, session, &rx, c, pane, &[b]);
            }
        };
        typed("hello", &mut c, &mut pane, &mut session);
        assert_eq!(pane.note, answer_first);
        pane.typed.clear();
        typed("/thinking", &mut c, &mut pane, &mut session);
        assert!(pane.thoughts);
        typed("/stop", &mut c, &mut pane, &mut session);
        assert_ne!(pane.note, answer_first, "/stop was held back");
        // The hub has no such machine here: the stop was sent and refused, and the note says so.
        assert!(
            pane.note.starts_with("Could not stop the turn"),
            "{}",
            pane.note
        );
    }

    /// Review of #1242, F5: a setting switched here shows until the agent's own report replaces it; the console's loop takes the
    /// options again only when a report came (`take_configs_changed`), so a pass of the loop does not undo the switch.
    #[test]
    fn a_switch_made_here_is_not_undone_by_the_next_pass() {
        use agora_protocol::v1::{SessionConfigCategory, SessionConfigOption, SessionOption};
        let c = console();
        let mut pane = chat_pane(&c);
        let effort = |current: &str| SessionConfigOption {
            id: "effort".into(),
            category: SessionConfigCategory::ThoughtLevel as i32,
            current: current.into(),
            choices: ["low", "high"]
                .iter()
                .map(|id| SessionOption {
                    id: (*id).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut configs = agora_tui::client::Configs::default();
        configs
            .options
            .insert(pane.agent.clone(), vec![effort("low")]);
        take_report(&mut pane, &configs);
        agora_tui::chat::switched(&mut pane.options, "effort", "high");
        // The console's loop takes a report only when one came: the switch stands until then.
        let src = source();
        let loop_at = src.find("take_report(pane, session.configs());").unwrap();
        assert!(src[..loop_at].ends_with(
            "if session.take_configs_changed() {\n            if let Some(pane) = chat.as_mut() {\n                "
        ));
        assert_eq!(pane.options, vec![effort("high")]);
        // The agent's own report replaces it.
        configs
            .options
            .insert(pane.agent.clone(), vec![effort("low")]);
        take_report(&mut pane, &configs);
        assert_eq!(pane.options, vec![effort("low")]);
    }

    /// Review of #1242: the plain full-screen chat knows a turn is over from the agent's latest state (blocked or not known is not).
    #[test]
    fn the_plain_chat_follows_the_turn() {
        use agora_protocol::v1::{AgentSnapshot, AgentState};
        let opened = AgentSnapshot {
            running: true,
            state: AgentState::Working as i32,
            ..Default::default()
        };
        assert!(!plain_turn_over(Some(&opened), None));
        assert!(plain_turn_over(
            Some(&opened),
            Some(AgentState::Idle as i32)
        ));
        assert!(!plain_turn_over(
            Some(&opened),
            Some(AgentState::Blocked as i32)
        ));
        assert!(!plain_turn_over(None, Some(AgentState::Idle as i32)));
    }

    /// ADR-0068 decision 6: the console takes the keybindings file from the Agora folder; a file with a problem leaves the defaults and
    /// says why, a key the client keeps is said, and no file is the defaults with nothing said.
    #[test]
    fn the_console_uses_the_keybindings_file() {
        let say = Say(agora_i18n::Catalog::english());
        let dir = std::env::temp_dir().join(format!("agora-tuicmd-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(agora_tui::keys::file::FILE);
        let mut app = App::default();
        assert_eq!(use_keys(&say, &mut app, &file), None);
        std::fs::write(
            &file,
            r#"{"version":1,"bindings":[{"command":"agent.stop","keys":["ctrl+s","y"]}]}"#,
        )
        .unwrap();
        let said = use_keys(&say, &mut app, &file).unwrap();
        assert!(said.contains("agent.stop"), "{said}");
        assert_eq!(app.keys.keys_of("agent.stop").len(), 1);
        std::fs::write(&file, "{").unwrap();
        let said = use_keys(&say, &mut app, &file).unwrap();
        assert!(said.contains("not valid JSON"), "{said}");
        assert_eq!(app.keys, agora_tui::keys::Keymap::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1140: a viewer's chat tab is drawn with no line to type on, its hint saying it watches, and the request that waits without the
    /// keys that answer it; a member's has both.
    #[test]
    fn a_viewers_chat_tab_is_drawn_with_no_line_to_type_on() {
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console();
        let p = chat_pane(&c);
        let pane = Area::new(0, 0, 100, 24);
        let input = say.text(key!("tui-chat-input"), &[]);
        let member = conversation_lines(&say, &c, &p, pane);
        assert!(
            member.last().is_some_and(|l| l.starts_with(&input)),
            "{member:?}"
        );
        assert!(member.iter().any(|l| l.contains("Alt+Y")), "{member:?}");
        assert!(member.iter().any(|l| l.contains("Edit")), "{member:?}");
        c.app.viewer = true;
        let viewer = conversation_lines(&say, &c, &p, pane);
        assert!(viewer.iter().all(|l| !l.starts_with(&input)), "{viewer:?}");
        assert!(viewer.iter().all(|l| !l.contains("Alt+")), "{viewer:?}");
        assert!(viewer.iter().any(|l| l.contains("Edit")), "{viewer:?}");
        assert!(
            viewer.iter().any(|l| l.starts_with("You can watch here.")),
            "{viewer:?}"
        );
    }

    /// #1140: a viewer's inspector (beside the list, or in the agent's tab) shows the request without the keys that answer it.
    #[test]
    fn a_viewers_inspector_does_not_say_how_to_answer() {
        let say = Say(agora_i18n::Catalog::english());
        let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
        let mut c = console();
        let area = Area::new(0, 0, 120, 30);
        let s = c.snapshot.clone().unwrap();
        let keys = [
            say.text(key!("tui-split-answer"), &[]),
            say.text(key!("tui-tab-answer"), &[]),
        ];
        let says_keys = |lines: &[String]| lines.iter().any(|l| keys.contains(l));
        for focus in [agora_tui::app::Focus::Tree, agora_tui::app::Focus::Terminal] {
            c.app.focus = focus;
            c.app.viewer = false;
            let member = inspector_details(&c, &s, area, &text).lines;
            assert!(says_keys(&member), "{focus:?} {member:#?}");
            c.app.viewer = true;
            let viewer = inspector_details(&c, &s, area, &text).lines;
            assert!(!says_keys(&viewer), "{focus:?} {viewer:#?}");
            assert!(
                viewer.iter().any(|l| l.contains("Edit")),
                "{focus:?} {viewer:#?}"
            );
        }
    }

    /// t-10876: a chat agent's tab while its machine is away asks the machine nothing: it keeps a pane that is not open, with the
    /// line typed before. Once the machine is back it is asked again (this hub has no such machine, so the ask fails), and the
    /// waiting pane and its line stay.
    #[test]
    fn a_chat_tab_asks_an_away_machine_nothing_and_asks_again_once_it_is_back() {
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        let mut s = c.snapshot.clone().unwrap();
        s.approvals.clear();
        s.nodes[0].online = false;
        let drafts =
            std::collections::HashMap::from([("n1/agent-1".to_string(), b"hello".to_vec())]);
        let (mut chat, mut failed) = (None, None);
        let opened = follow_chat(
            &mut session,
            &s,
            Some("n1/agent-1"),
            &mut chat,
            &mut failed,
            &drafts,
        );
        assert_eq!(opened, Ok(false));
        let p = chat.as_ref().unwrap();
        assert_eq!(
            (p.agent.as_str(), p.stream, p.typed.as_slice()),
            ("n1/agent-1", 0, b"hello".as_slice())
        );
        assert!(failed.is_none(), "nothing was asked of the machine");
        // Again while away: still nothing.
        let _ = follow_chat(
            &mut session,
            &s,
            Some("n1/agent-1"),
            &mut chat,
            &mut failed,
            &drafts,
        );
        assert!(failed.is_none());
        s.nodes[0].online = true;
        let _ = follow_chat(
            &mut session,
            &s,
            Some("n1/agent-1"),
            &mut chat,
            &mut failed,
            &drafts,
        );
        assert!(failed.is_some(), "asked once the machine is back");
        assert_eq!(
            chat.as_ref().map(|p| (p.stream, p.typed.as_slice())),
            Some((0, b"hello".as_slice()))
        );
    }

    /// t-10876: the chat of an agent whose machine is away says when its conversation will show and that the line waits for the
    /// machine; Enter sends nothing and keeps the line. Lines already read stay, without the "Shown when" line.
    #[test]
    fn an_away_machines_chat_says_it_waits_and_keeps_the_line() {
        use agora_protocol::v1::{ChatEntry, ChatRole};
        let say = Say(agora_i18n::Catalog::english());
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        if let Some(s) = c.snapshot.as_mut() {
            s.approvals.clear();
            s.nodes[0].online = false;
            s.nodes[0].hostname = "lap".into();
        }
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut pane = chat_pane(&c);
        let area = Area::new(0, 0, 100, 30);
        let shown = say.text(
            key!("tui-shown-when-back"),
            &[("machine", Arg::Str("lap".into()))],
        );
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(drawn.contains(&shown), "{drawn:?}");
        assert!(
            drawn
                .iter()
                .any(|l| l.starts_with("Waiting for its machine to connect again")),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().all(|l| !l.contains("Type a request")),
            "{drawn:?}"
        );
        for b in b"hi\r" {
            chat_input(&say, &mut session, &rx, &mut c, &mut pane, &[*b]);
        }
        assert_eq!(pane.typed, b"hi");
        assert_eq!(
            pane.note,
            say.text(
                key!("tui-chat-away-kept"),
                &[("machine", Arg::Str("lap".into()))]
            )
        );
        assert_eq!(rows(&h), Vec::<(String, String)>::new(), "nothing was sent");
        pane.entries = vec![ChatEntry {
            entry_id: 1,
            role: ChatRole::Agent as i32,
            text: "all done".into(),
            ..Default::default()
        }];
        let drawn = conversation_lines(&say, &c, &pane, area);
        assert!(!drawn.contains(&shown), "{drawn:?}");
        assert!(drawn.iter().any(|l| l.contains("all done")), "{drawn:?}");
        assert!(drawn.last().is_some_and(|l| l.ends_with("hi")), "{drawn:?}");
    }

    /// t-10876: a terminal agent's tab while its machine is away asks the machine nothing; once it is back it is asked again.
    #[test]
    fn a_terminal_tab_asks_an_away_machine_nothing() {
        let h = hub(PersonRoleOnHub::Member);
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut s = console().snapshot.unwrap();
        s.nodes[0].online = false;
        s.terminals.push(agora_protocol::v1::TerminalSnapshot {
            agent_id: "n1/agent-1".into(),
            node_id: "n1".into(),
            ..Default::default()
        });
        let (mut preview, mut tried) = (None, None);
        follow(&mut session, &s, "n1/agent-1", &mut preview, &mut tried);
        assert!(preview.is_none() && tried.is_none(), "nothing was asked");
        s.nodes[0].online = true;
        follow(&mut session, &s, "n1/agent-1", &mut preview, &mut tried);
        assert!(tried.is_some(), "asked once the machine is back");
    }

    /// The chat pane of the console's agent, as [`follow_chat`] opens it.
    fn chat_pane(c: &Console) -> ChatPane {
        ChatPane {
            agent: "n1/agent-1".into(),
            stream: 0,
            entries: Vec::new(),
            typed: Vec::new(),
            note: String::new(),
            confirming: None,
            snapshot: c.snapshot.as_ref().and_then(|s| s.agents.first().cloned()),
            options: Vec::new(),
            commands: Vec::new(),
            thoughts: false,
            output: false,
            older: agora_tui::chat::Older::default(),
        }
    }

    #[test]
    fn a_members_console_is_not_held_back_and_asks_nothing_on_connecting() {
        let h = hub(PersonRoleOnHub::Member);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        assert!(!c.app.viewer);
        assert_eq!(c.role, agora_tui::picker::Role::Limited);
        let (_tx, rx) = mpsc::channel::<u8>();
        // `d` on a running agent says to stop it first, without asking the hub: it is not the viewer's line.
        c.notice.clear();
        let _ = command(
            &say,
            &mut session,
            &rx,
            false,
            &mut c,
            Area::new(0, 0, 100, 30),
            'd',
        );
        assert_eq!(c.notice, say.text(key!("tui-forget-running"), &[]));
        assert!(rows(&h).iter().all(|(action, _)| action != "pair.status"));
    }

    /// ADR-0196 (t-11453): Shift+O opens the address the footer last said; with none said it says so and asks nothing, and a take the
    /// machine does not answer opens nothing and names the address, never its query.
    #[test]
    fn shift_o_opens_only_an_offer_the_footer_said() {
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        let (_tx, rx) = mpsc::channel::<u8>();
        let mut press = |c: &mut Console| {
            command(
                &say,
                &mut session,
                &rx,
                false,
                c,
                Area::new(0, 0, 100, 30),
                OPEN_OFFERED,
            )
        };
        assert!(!press(&mut c));
        assert_eq!(c.notice, say.text(key!("tui-open-url-none"), &[]));
        let e = agora_protocol::v1::OpenUrlOffered {
            agent_id: "agent-1".into(),
            offer_id: "o-1".into(),
            scheme: "https".into(),
            host: "auth.example.com".into(),
            port: 443,
            path: "/authorize".into(),
            ..Default::default()
        };
        c.offered = agora_tui::offered::Offered::from_event("n1", &e);
        // Over SSH (or with no graphical session) nothing is taken: the window opens it.
        c.opens_here = false;
        assert!(!press(&mut c));
        assert_eq!(
            c.notice,
            say.text(
                key!("tui-open-url-elsewhere"),
                &[("address", Arg::Str("auth.example.com/authorize".into()))]
            )
        );
        c.opens_here = true;
        assert!(!press(&mut c));
        // No machine n1 is linked to this hub: the take is refused, so nothing was opened.
        assert!(
            c.notice
                .starts_with("Could not open auth.example.com/authorize (")
                || c.notice
                    == say.text(
                        key!("tui-open-url-gone"),
                        &[("address", Arg::Str("auth.example.com/authorize".into()))]
                    ),
            "{}",
            c.notice
        );
    }

    /// "Clean up old machines" (ADR-0073) is the owner's: the hub refuses `node.forget` to anyone else and writes the refusal
    /// down (ADR-0106). A member's or viewer's console sends nothing, even with `y` typed in its box, and says why.
    #[test]
    fn clean_up_old_from_a_member_or_viewer_sends_nothing() {
        for role in [PersonRoleOnHub::Viewer, PersonRoleOnHub::Member] {
            let h = hub(role);
            let say = Say(agora_i18n::Catalog::english());
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = console();
            if let Some(s) = c.snapshot.as_mut() {
                s.nodes.push(agora_protocol::v1::NodeSnapshot {
                    node_id: "old".into(),
                    online: false,
                    last_event_ms: now_ms() - 2 * 86_400_000,
                    ..Default::default()
                });
            }
            connected_role(&mut session, &mut c);
            let (tx, rx) = mpsc::channel::<u8>();
            tx.send(b'y').unwrap();
            let line = clean_up_old(&say, &mut session, &mut c, &rx);
            assert_eq!(line, say.text(key!("tui-cleanup-role"), &[]), "{role:?}");
            assert!(line.contains("owner"), "{role:?}: {line}");
            assert_eq!(rows(&h), Vec::<(String, String)>::new(), "{role:?}");
        }
    }

    /// Keys as a person types them, one after another: the console's question takes the first key of a batch, so keys sent together
    /// would be one key.
    fn typed_slowly(tx: mpsc::Sender<u8>, keys: &'static [u8]) {
        std::thread::spawn(move || {
            for k in keys {
                std::thread::sleep(Duration::from_millis(120));
                let _ = tx.send(*k);
            }
        });
    }

    /// ADR-0073 Amendment A: a name is typed a byte at a time. Enter ends it trimmed, Esc drops it, Backspace takes off a letter whole
    /// (a letter outside ASCII is several bytes), and a control byte types nothing.
    #[test]
    fn a_machine_name_is_typed_and_edited_a_key_at_a_time() {
        let type_all = |keys: &[u8]| {
            let mut typed = Vec::new();
            let mut last = NameStep::Typing;
            for k in keys {
                last = name_key(&mut typed, *k);
                if last != NameStep::Typing {
                    break;
                }
            }
            last
        };
        assert_eq!(type_all(b"  Desk \r"), NameStep::Done("Desk".into()));
        assert_eq!(type_all(b"ab\x7fc\n"), NameStep::Done("ac".into()));
        assert_eq!(
            type_all("a\u{e7}\x7f\r".as_bytes()),
            NameStep::Done("a".into())
        );
        assert_eq!(type_all(b"a\x07\x01b\r"), NameStep::Done("ab".into()));
        assert_eq!(type_all(b"ab\x1b"), NameStep::Cancelled);
        // Nothing typed ends with an empty name, which clears it; Backspace on nothing stays quiet.
        assert_eq!(type_all(b"\x7f\r"), NameStep::Done(String::new()));
    }

    /// ADR-0073 Amendment A: naming a machine is the owner's, as forgetting one is. A member's or viewer's console sends nothing and
    /// says only the owner can; the owner's sends `NodeRename`, and the hub's refusal (this hub never saw `n1`) is said with its code.
    #[test]
    fn renaming_a_machine_is_the_owners_and_says_what_the_hub_answers() {
        for role in [PersonRoleOnHub::Viewer, PersonRoleOnHub::Member] {
            let h = hub(role);
            let say = Say(agora_i18n::Catalog::english());
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = console();
            connected_role(&mut session, &mut c);
            let (tx, rx) = mpsc::channel::<u8>();
            typed_slowly(tx, b"Desk\r");
            let line = rename_machine(&say, &mut session, &mut c, &rx);
            assert_eq!(line, say.text(key!("tui-rename-role"), &[]), "{role:?}");
            assert!(line.contains("owner"), "{role:?}: {line}");
            assert_eq!(rows(&h), Vec::<(String, String)>::new(), "{role:?}");
        }
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        c.selected = "n1/agent-1".into();
        connected_role(&mut session, &mut c);
        let (tx, rx) = mpsc::channel::<u8>();
        // Escape sends nothing.
        typed_slowly(tx.clone(), &[0x1b]);
        assert_eq!(rename_machine(&say, &mut session, &mut c, &rx), "");
        typed_slowly(tx, b"Desk\r");
        let line = rename_machine(&say, &mut session, &mut c, &rx);
        assert!(line.contains("Could not name the machine"), "{line}");
        // Nothing selected names no machine.
        c.selected = "nothing".into();
        assert_eq!(
            rename_machine(&say, &mut session, &mut c, &rx),
            say.text(key!("tui-rename-nowhere"), &[])
        );
    }

    /// t-617: the clean-up of a machine's workspaces is the owner's: a member or viewer is told so and nothing is sent; the owner is
    /// told when no machine answers it (before any signing key is made).
    #[test]
    fn clean_workspaces_is_the_owners_and_needs_a_machine_that_answers_it() {
        for role in [PersonRoleOnHub::Viewer, PersonRoleOnHub::Member] {
            let h = hub(role);
            let say = Say(agora_i18n::Catalog::english());
            let mut session = Session::connect(&h.hub, "token").unwrap();
            let mut c = console();
            connected_role(&mut session, &mut c);
            let (_tx, rx) = mpsc::channel::<u8>();
            let line = clean_workspaces(&say, &mut session, &mut c, &rx);
            assert_eq!(line, say.text(key!("tui-workspaces-role"), &[]), "{role:?}");
            assert_eq!(rows(&h), Vec::<(String, String)>::new(), "{role:?}");
        }
        let h = hub(PersonRoleOnHub::Owner);
        let say = Say(agora_i18n::Catalog::english());
        let mut session = Session::connect(&h.hub, "token").unwrap();
        let mut c = console();
        connected_role(&mut session, &mut c);
        let (_tx, rx) = mpsc::channel::<u8>();
        // The console's machine publishes no `workspaces.v1`.
        assert_eq!(
            clean_workspaces(&say, &mut session, &mut c, &rx),
            say.text(key!("tui-workspaces-nowhere"), &[])
        );
    }

    /// t-617: a closed agent's own workspace is the one its machine made on an `agent/` branch, found by the agent's worktree id (bare or
    /// qualified); a running agent, one in a folder of its own, or a branch Agora did not make, has none.
    #[test]
    fn a_closed_agents_own_workspace_is_found_by_its_worktree() {
        use agora_protocol::v1::{AgentSnapshot, Snapshot, WorktreeSnapshot};
        let snapshot = |running: bool, branch: &str, wt_id: &str| Snapshot {
            agents: vec![AgentSnapshot {
                agent_id: "n1/agent-1".into(),
                node_id: "n1".into(),
                worktree_id: "wt-1".into(),
                running,
                ..Default::default()
            }],
            worktrees: vec![WorktreeSnapshot {
                worktree_id: wt_id.into(),
                path: "/w/agent-1".into(),
                branch: branch.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let want = Some((
            "n1".to_string(),
            "/w/agent-1".to_string(),
            "agent/agent-1".to_string(),
        ));
        assert_eq!(
            own_workspace(&snapshot(false, "agent/agent-1", "n1/wt-1"), "n1/agent-1"),
            want
        );
        assert_eq!(
            own_workspace(&snapshot(false, "agent/agent-1", "wt-1"), "n1/agent-1"),
            want
        );
        assert_eq!(
            own_workspace(&snapshot(true, "agent/agent-1", "n1/wt-1"), "n1/agent-1"),
            None
        );
        assert_eq!(
            own_workspace(&snapshot(false, "main", "n1/wt-1"), "n1/agent-1"),
            None
        );
        assert_eq!(
            own_workspace(&snapshot(false, "agent/agent-1", "n1/wt-1"), "n1/agent-2"),
            None
        );
    }

    /// `tui`'s sign-in loop cannot be driven without a terminal. A `--code` is spent only once a hub has received it: an unreachable
    /// hub saw neither the code nor a refusal, so the next retry must offer the flag's code again rather than report it as refused.
    #[test]
    fn a_flag_code_is_kept_until_a_hub_receives_it() {
        let src = source();
        let t0 = src.find("\npub fn tui(").unwrap();
        let tui = &src[t0..t0 + src[t0..].find("\n}\n").unwrap()];
        assert!(tui.contains("(Some(c), _) if !code_used => c.clone(),"));
        assert!(tui.contains("Err(SignInError::Unreachable | SignInError::NoRoute)"));
        assert!(tui.contains("code_used = true;"));
        assert!(!tui.contains("if first => c.clone(),"));
        // Once a code was answered, a remote hub gets no new one from the flag.
        assert!(tui.contains("_ => return Err(ClientError::Refused),"));
    }

    /// The plain list (no console) reads its keys in `tui`'s own loop, which a test cannot drive without a terminal. The loop matches on
    /// [`plain_key`], which decides each key first (#1140): a viewer's key that would change something only says why not, for every byte;
    /// a member's (and an older hub's) does what it did; moving, quitting, asking and opening stay a viewer's.
    #[test]
    fn the_plain_lists_keys_change_nothing_for_a_viewer() {
        let src = source();
        let t0 = src.find("\npub fn tui(").unwrap();
        let tui = &src[t0..t0 + src[t0..].find("\n}\n").unwrap()];
        assert!(tui.contains("let viewer = person == agora_protocol::v1::PersonRole::Viewer;"));
        assert!(tui.contains("match plain_key(viewer, keys, k) {"));
        // Enter's reader of a start request is the viewer's too (the whole request, without how to answer it).
        assert!(tui.contains("read_start(&a, &mut Plain::new(&rx), &text, viewer)"));
        let changes = |p: PlainKey| {
            matches!(
                p,
                PlainKey::Answer
                    | PlainKey::Folder
                    | PlainKey::Devices
                    | PlainKey::Start
                    | PlainKey::Resume
                    | PlainKey::Forget
                    | PlainKey::Stop
            )
        };
        for k in 0..=u8::MAX {
            for keys in [true, false] {
                assert!(!changes(plain_key(true, keys, k)), "{k}");
            }
        }
        for (k, what) in [
            (b'y', PlainKey::Answer),
            (b'n', PlainKey::Answer),
            (b'f', PlainKey::Folder),
            (b'v', PlainKey::Devices),
            (b's', PlainKey::Start),
            (b'u', PlainKey::Resume),
            (b'U', PlainKey::Resume),
            (b'd', PlainKey::Forget),
            (b'x', PlainKey::Stop),
        ] {
            assert_eq!(plain_key(true, true, k), PlainKey::Watching, "{k}");
            assert_eq!(plain_key(false, true, k), what, "{k}");
        }
        for (k, what) in [
            (b'q', PlainKey::Quit),
            (3, PlainKey::Quit),
            (b'j', PlainKey::Move),
            (b'\t', PlainKey::Move),
            (b'a', PlainKey::Ask),
            (b'\r', PlainKey::Open),
            (b'\n', PlainKey::Open),
            (b'r', PlainKey::Nothing),
        ] {
            assert_eq!(plain_key(true, true, k), what, "{k}");
            assert_eq!(plain_key(false, true, k), what, "{k}");
        }
        // Piped (no keyboard): nothing moves.
        assert_eq!(plain_key(false, false, b'j'), PlainKey::Nothing);
    }

    /// The plain list's full-screen chat (the plain list's Enter on a chat agent) matches on [`chat_key`] (#1140): a viewer's has no
    /// line to type on, for every byte, and can only leave; a member's types, sends and leaves as before.
    #[test]
    fn the_plain_chat_takes_no_typing_from_a_viewer() {
        let src = source();
        let c0 = src.find("\nfn chat(").unwrap();
        let chat = &src[c0..c0 + src[c0..].find("\n}\n").unwrap()];
        assert!(chat.contains(
            "let watching = session.person_role() == agora_protocol::v1::PersonRole::Viewer;"
        ));
        assert!(chat.contains("match chat_key(watching, k) {"));
        assert!(chat.contains(
            "(size, color),\n                watching,\n                (&options, view),\n            );"
        ));
        assert_eq!(chat_key(true, DETACH), ChatKey::Leave);
        for k in 0..=u8::MAX {
            if k != DETACH {
                assert_eq!(chat_key(true, k), ChatKey::Watching, "{k}");
            }
        }
        assert_eq!(chat_key(false, DETACH), ChatKey::Leave);
        assert_eq!(chat_key(false, b'\r'), ChatKey::Send);
        assert_eq!(chat_key(false, b'h'), ChatKey::Type(b'h'));
        assert_eq!(chat_key(false, 0x7f), ChatKey::Back);
        assert_eq!(chat_key(false, 0x01), ChatKey::Nothing);
    }

    /// #1140: the plain list's full-screen chat is drawn for a viewer with no line to type on, the hint saying it watches and the note
    /// last; a member's keeps the line, the note above it.
    #[test]
    fn the_plain_chat_is_drawn_with_no_line_to_type_on_for_a_viewer() {
        let say = Say(agora_i18n::Catalog::english());
        let input = say.text(key!("tui-chat-input"), &[]);
        let note = say.text(key!("tui-viewer-watching"), &[]);
        let draw = |watching| {
            plain_chat_lines(
                &say,
                &[],
                "agent-1",
                b"hi",
                &note,
                None,
                ((100, 12), false),
                watching,
                (&[], agora_tui::chat::View::default()),
            )
        };
        let member = draw(false);
        assert_eq!(member.last(), Some(&format!("{input} hi")), "{member:#?}");
        assert_eq!(member[member.len() - 2], note, "{member:#?}");
        let viewer = draw(true);
        assert!(viewer.iter().all(|l| !l.starts_with(&input)), "{viewer:#?}");
        assert_eq!(viewer.last(), Some(&note), "{viewer:#?}");
        assert!(
            viewer.iter().any(|l| l.starts_with("You can watch here.")),
            "{viewer:#?}"
        );
    }

    #[test]
    fn the_watching_line_is_for_a_viewer_and_a_key_that_changes_something() {
        let say = Say(agora_i18n::Catalog::english());
        assert!(watching_notice(&say, true, 'x').is_some());
        assert!(watching_notice(&say, true, 'r').is_none());
        assert!(watching_notice(&say, false, 'x').is_none());
    }

    /// t-17665 (ADR-0125 Amendment E): an Over whose keys come in `steps`, each after a pause, so every step reaches the box it is meant
    /// for (a box sets aside the keys typed before it shows). The pauses are timed on purpose: nothing a test can see tells it that a box
    /// has shown (t-19097), so a machine that takes longer than 400 ms to draw one can still turn a test of these red.
    fn over_typed<T>(say: &Say, steps: Vec<Vec<u8>>, run: impl FnOnce(&mut Over<'_>) -> T) -> T {
        let mut c = console();
        let (tx, rx) = mpsc::channel();
        let mut ask = Over {
            say,
            c: &mut c,
            chat: None,
            backdrop: None,
            rx: &rx,
            stale: false,
            mouse: false,
            drawn: None,
        };
        let typist = std::thread::spawn(move || {
            for step in steps {
                std::thread::sleep(Duration::from_millis(400));
                for k in step {
                    let _ = tx.send(k);
                }
            }
            std::thread::sleep(Duration::from_millis(2_000));
        });
        let got = run(&mut ask);
        typist.join().unwrap();
        got
    }

    fn paste(text: &str) -> Vec<u8> {
        [b"\x1b[200~".as_slice(), text.as_bytes(), b"\x1b[201~"].concat()
    }

    /// t-17665 (ADR-0125 Amendment E): the field a Return's words are typed in. Enter with nothing typed is an empty answer, typed words
    /// come back as typed, Esc decides nothing, and every key is a word: `a`, `x` and `q`, the report's keys, do nothing else. A pasted
    /// text is judged as it came: a tab or another control character, or too many bytes, is refused and not put in, and what was typed
    /// before stays (512 two-byte letters fill the 1024 bytes; 513 do not go in).
    #[test]
    fn a_returns_field_takes_words_answers_an_empty_enter_and_goes_back_on_esc() {
        let say = Say(agora_i18n::Catalog::english());
        let answer = |keys: Vec<u8>| {
            over_typed(&say, vec![keys], |ask| {
                super::super::commands::return_note(&say, ask)
            })
        };
        assert_eq!(answer(b"\r".to_vec()), Some(String::new()));
        assert_eq!(
            answer(b"Add the test.\r".to_vec()),
            Some("Add the test.".into())
        );
        assert_eq!(
            answer(b"axq\r".to_vec()),
            Some("axq".into()),
            "the report's keys are words here"
        );
        assert_eq!(answer(b"half\x1b".to_vec()), None, "Esc decides nothing");
        // The Enter comes in a later read, once the box has drawn what the paste came to.
        let typed_then = |first: &str, pasted: &str| {
            over_typed(
                &say,
                vec![[first.as_bytes(), &paste(pasted)].concat(), b"\r".to_vec()],
                |ask| super::super::commands::return_note(&say, ask),
            )
        };
        assert_eq!(
            typed_then("ok ", "a\tb"),
            Some("ok".into()),
            "a pasted tab is refused, not made a space"
        );
        assert_eq!(
            typed_then("ok ", "a\u{7}b"),
            Some("ok".into()),
            "a pasted control character is refused, not dropped"
        );
        assert_eq!(
            typed_then("", "line one\r\nline two"),
            Some("line one\nline two".into()),
            "a pasted line break is kept"
        );
        let full = "ş".repeat(512);
        assert_eq!(
            full.len(),
            agora_protocol::local_review::RETURN_NOTE_MAX_BYTES
        );
        assert_eq!(typed_then("", &full), Some(full.clone()));
        assert_eq!(
            typed_then("", &"ş".repeat(513)),
            Some(String::new()),
            "too long: nothing goes in"
        );
        assert_eq!(
            typed_then("k", &full),
            Some("k".into()),
            "what was typed before stays"
        );
    }

    /// t-17665 (ADR-0125 Amendment E): a refused paste ends its read, whatever came behind it in the same read: the Enter there sends
    /// nothing, the reason stands, and an Enter read after it sends what was typed before.
    #[test]
    fn an_enter_read_with_a_refused_paste_sends_nothing() {
        use super::super::board_actions::{Field, TextEdit};
        let check = agora_tui::board::return_note_problem;
        let limit = agora_protocol::local_review::RETURN_NOTE_MAX_BYTES;
        for refused in ["a\tb", "a\u{7}b", &"ş".repeat(513)] {
            let mut field = Field::default();
            let typed = vec![TextEdit::Insert("ok".into())];
            assert_eq!(field.take(typed, limit, true, (&check, &check)), None);
            let one_read = vec![TextEdit::Insert(refused.to_string()), TextEdit::Done];
            assert_eq!(
                field.take(one_read, limit, true, (&check, &check)),
                None,
                "{refused:?}"
            );
            assert_eq!(field.value, "ok");
            assert!(field.problem.is_some(), "the reason is drawn");
            let later = vec![TextEdit::Done];
            assert_eq!(
                field.take(later, limit, true, (&check, &check)),
                Some(Some("ok".into()))
            );
        }
    }

    /// t-17665 (ADR-0125 Amendment E §1): in a report's box `x` returns at once, with the presses it always took; `X` opens the words'
    /// field only where the board keeps words, and Esc there comes back to the report, where `x` still returns without words.
    #[test]
    fn a_report_returns_on_x_at_once_and_asks_why_only_on_shift_x() {
        let say = Say(agora_i18n::Catalog::english());
        let lines = vec!["report".to_string()];
        let choose = |steps: Vec<&[u8]>, takes_note: bool| {
            over_typed(
                &say,
                steps.into_iter().map(<[u8]>::to_vec).collect(),
                |ask| super::super::commands::review_choice(&say, ask, &lines, true, takes_note),
            )
        };
        assert_eq!(
            choose(vec![b"x"], true),
            Some((false, String::new())),
            "one press, no field"
        );
        assert_eq!(choose(vec![b"a"], true), Some((true, String::new())));
        assert_eq!(
            choose(vec![b"X", b"Add the test.\r"], true),
            Some((false, "Add the test.".into()))
        );
        assert_eq!(
            choose(vec![b"X", b"half\x1b", b"x"], true),
            Some((false, String::new())),
            "Esc: back to the report, nothing sent"
        );
        assert_eq!(
            choose(vec![b"X", b"q"], false),
            None,
            "no X where the board keeps no words"
        );
        // The field's lines keep their keys in sight on small windows, in English and Turkish.
        for catalog in [
            agora_i18n::Catalog::english(),
            agora_i18n::Catalog::turkish(),
        ] {
            let say = Say(catalog);
            for (cols, rows) in [(32u16, 12u16), (40, 10)] {
                let area = Area::new(0, 0, cols, rows);
                let width = super::super::board_actions::editor_width(cols);
                for problem in [
                    None,
                    Some(key!("tui-report-return-note-long")),
                    Some(key!("tui-report-return-note-control")),
                ] {
                    let lines = super::super::board_actions::editor_lines(
                        &say,
                        super::super::commands::RETURN_NOTE_LABELS,
                        &"word ".repeat(80),
                        problem,
                        width,
                    );
                    assert!(
                        agora_tui::app::dialog_fits(area, &lines),
                        "{cols}x{rows}: {lines:#?}"
                    );
                }
            }
        }
    }
}

/// #1134 (ADR-0092): the start pickers (`s`, `f`) list a machine's installed ACP registry kinds after the hand-made ones, under an
/// "Untested" heading, leave out the registry kinds it cannot find, and never choose one for the person, as the window's Start does.
#[cfg(test)]
mod registry_picker_tests {
    use super::*;
    use agora_i18n::Catalog;

    fn kind(kind: &str, name: &str, installed: bool, program: &str) -> agora_tui::client::Kind {
        agora_tui::client::Kind {
            kind: kind.into(),
            name: name.into(),
            installed,
            program: program.into(),
            level: 0,
            sessions: false,
            accounts: false,
        }
    }

    struct Script {
        rx: mpsc::Receiver<u8>,
        shown: Vec<Vec<String>>,
    }
    impl Asker for Script {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            &self.rx
        }
        fn show(&mut self, lines: &[String]) {
            self.shown.push(lines.to_vec());
        }
        fn frame(&mut self, _: &[u8]) {}
        fn discard(&mut self) {}
    }

    fn pick(keys: &[u8], kinds: &[(String, String)]) -> (Option<usize>, Vec<Vec<String>>) {
        let say = Say(Catalog::english());
        let (tx, rx) = mpsc::channel();
        for k in keys {
            tx.send(*k).unwrap_or_else(|_| panic!("send"));
        }
        let mut ask = Script {
            rx,
            shown: Vec::new(),
        };
        let got = pick_kind(
            &say,
            &mut ask,
            "blackview",
            &[],
            kinds,
            None,
            Area::new(0, 0, 120, 40),
            Duration::from_millis(50),
        );
        (got, ask.shown)
    }

    const UNTESTED: &str = "Untested (from the public agent list, not yet tried in Agora)";

    #[test]
    fn installed_registry_kinds_come_after_the_hand_made_ones_and_missing_ones_are_left_out() {
        let say = Say(Catalog::english());
        let (ok, line) = split_kinds(
            &say,
            vec![
                kind("registry-gemini", "Gemini CLI", true, "npx"),
                kind("claude", "Claude Code", true, "claude"),
                kind("registry-goose", "goose", false, "goose"),
                kind("codex", "Codex", false, "codex"),
                kind("registry-qwen-code", "Qwen Code", true, "npx"),
                kind("shell", "Shell", true, "bash"),
            ],
        );
        let ids: Vec<_> = ok.iter().map(|(k, _)| k.as_str()).collect();
        // Each group keeps the machine's own order.
        assert_eq!(
            ids,
            ["claude", "shell", "registry-gemini", "registry-qwen-code"]
        );
        let line = line.unwrap_or_default();
        assert!(
            line.contains("Not found on this machine: Codex (`codex`)."),
            "{line}"
        );
        assert!(!line.contains("goose"), "{line}");
        // Only registry kinds missing: no line at all (Settings → Agents lists them under "Add an agent").
        let (ok, line) = split_kinds(
            &say,
            vec![
                kind("claude", "Claude Code", true, "claude"),
                kind("registry-goose", "goose", false, "goose"),
            ],
        );
        assert_eq!(ok.len(), 1);
        assert_eq!(line, None);
    }

    #[test]
    fn the_untested_heading_stands_before_the_first_registry_kind_on_every_page() {
        let mut kinds: Vec<(String, String)> = (1..=3)
            .map(|i| (format!("made{i}"), format!("Made {i}")))
            .collect();
        kinds.extend((1..=8).map(|i| (format!("registry-r{i}"), format!("Reg {i}"))));
        let (got, shown) = pick(b"n2", &kinds);
        assert_eq!(got, Some(10), "{shown:#?}");
        assert_eq!(kinds[10].1, "Reg 8");
        let title = |p: u8| {
            format!("Start which agent on blackview? Press its number, n for the next page ({p} of 2), any other key cancels.")
        };
        let mut first = vec![title(1), String::new()];
        first.extend(["1  Made 1", "2  Made 2", "3  Made 3", "", UNTESTED].map(String::from));
        first.extend((1..=6).map(|i| format!("{}  Reg {i}", i + 3)));
        assert_eq!(shown[0], first);
        // The second page holds only untested kinds: the heading opens it, so they are still marked.
        let second = vec![
            title(2),
            String::new(),
            UNTESTED.to_string(),
            "1  Reg 7".to_string(),
            "2  Reg 8".to_string(),
        ];
        assert_eq!(shown[1], second);
        // A list with no registry kind has no heading.
        let (_, shown) = pick(b"x", &kinds[..3]);
        assert!(!shown[0].iter().any(|l| l == UNTESTED), "{shown:#?}");
    }

    /// The page `f` draws: its folder under the question, the hand-made kinds, the heading and the untested ones, then the line
    /// naming the hand-made kinds the machine cannot find.
    #[test]
    fn the_folder_start_page_reads_top_to_bottom() {
        let say = Say(Catalog::english());
        let (ok, missing) = split_kinds(
            &say,
            vec![
                kind("registry-gemini", "Gemini CLI", true, "npx"),
                kind("claude", "Claude Code", true, "claude"),
                kind("registry-goose", "goose", false, "goose"),
                kind("codex", "Codex", false, "codex"),
            ],
        );
        let (menu, count) = kind_menu(
            &say,
            "blackview",
            &["/home/r/src".to_string()],
            &ok,
            missing.as_deref(),
            KIND_PAGE,
            0,
        );
        assert_eq!(count, 2);
        let want = [
            "Start which agent on blackview? Press its number, any other key cancels.",
            "/home/r/src",
            "",
            "1  Claude Code",
            "",
            UNTESTED,
            "2  Gemini CLI",
            "",
            "Not found on this machine: Codex (`codex`). The machine cannot find their programs in its PATH. Install them there, or start Agora on that machine from a terminal where they run.",
        ];
        assert_eq!(menu, want.map(String::from));
    }

    /// #1150: in a window too short for nine kinds a page, a page holds fewer, every page's box shows all its lines (the missing
    /// agents' line included), and every kind can still be reached; a tall window keeps nine.
    #[test]
    fn a_short_window_gets_shorter_pages_that_show_every_line() {
        let say = Say(Catalog::english());
        let mut kinds: Vec<(String, String)> = (1..=6)
            .map(|i| (format!("made{i}"), format!("Made {i}")))
            .collect();
        kinds.extend((1..=10).map(|i| (format!("registry-r{i}"), format!("Reg {i}"))));
        let missing = Some("Not found on this machine: Codex (`codex`).");
        let under = ["/home/r/src".to_string()];
        let tall = Area::new(0, 0, 120, 40);
        assert_eq!(
            kind_page(&say, "blackview", &under, &kinds, missing, tall),
            KIND_PAGE
        );
        let short = Area::new(0, 0, 120, 14);
        let per = kind_page(&say, "blackview", &under, &kinds, missing, short);
        assert!((1..KIND_PAGE).contains(&per), "{per}");
        let mut reached = Vec::new();
        for page in 0..kinds.len().div_ceil(per) {
            let (menu, shown) = kind_menu(&say, "blackview", &under, &kinds, missing, per, page);
            assert!(agora_tui::app::dialog_fits(short, &menu), "{menu:#?}");
            assert!(menu.iter().any(|l| l.starts_with("Not found")), "{menu:#?}");
            reached.extend((0..shown).map(|i| page * per + i));
        }
        assert_eq!(reached, (0..kinds.len()).collect::<Vec<_>>());
        // Through the question itself: the last kind on its own page, by its number there.
        let (tx, rx) = mpsc::channel();
        let pages = kinds.len().div_ceil(per);
        for _ in 1..pages {
            tx.send(b'n').unwrap_or_else(|_| panic!("send"));
        }
        let last = (kinds.len() - 1) % per;
        tx.send(b'1' + u8::try_from(last).unwrap_or(0))
            .unwrap_or_else(|_| panic!("send"));
        let mut ask = Script {
            rx,
            shown: Vec::new(),
        };
        let got = pick_kind(
            &say,
            &mut ask,
            "blackview",
            &under,
            &kinds,
            missing,
            short,
            Duration::from_millis(50),
        );
        assert_eq!(got, Some(kinds.len() - 1), "{:#?}", ask.shown);
    }

    #[test]
    fn no_kind_is_chosen_for_the_person_not_even_when_only_untested_ones_are_installed() {
        let kinds = vec![("registry-gemini".to_string(), "Gemini CLI".to_string())];
        let (got, shown) = pick(b"\r", &kinds);
        assert_eq!(got, None);
        assert_eq!(
            shown[0][2..],
            [UNTESTED.to_string(), "1  Gemini CLI".to_string()]
        );
        assert_eq!(pick(b"", &kinds).0, None);
        assert_eq!(pick(b" ", &kinds).0, None);
        assert_eq!(pick(b"1", &kinds).0, Some(0));
    }
}

/// ADR-0068: which panes of a layout a snapshot prunes.
#[cfg(test)]
mod layout_prune_tests {
    use super::*;
    use agora_protocol::v1::{AgentSnapshot, NodeSnapshot};
    use agora_tui::layout::engine::{reduce, Action, Preset, Workspace};
    use agora_tui::layout::tree::Layout;

    fn ws(agents: &[&str]) -> Workspace {
        reduce(
            &Workspace::of(Layout::default_layout()),
            &Action::Preset {
                preset: Preset::TwoByTwo,
                agents: agents.iter().map(|a| a.to_string()).collect(),
            },
        )
    }

    fn snapshot(nodes: &[(&str, bool)], agents: &[&str]) -> Snapshot {
        Snapshot {
            nodes: nodes
                .iter()
                .map(|(id, online)| NodeSnapshot {
                    node_id: id.to_string(),
                    online: *online,
                    ..Default::default()
                })
                .collect(),
            agents: agents
                .iter()
                .map(|a| AgentSnapshot {
                    agent_id: a.to_string(),
                    node_id: a.split_once('/').map_or("", |(n, _)| n).to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_an_agent_its_online_machine_no_longer_has_is_pruned() {
        let w = ws(&["mac/agent-1", "mac/agent-2", "vps/agent-1", "gone/agent-1"]);
        // mac is online and lists agent-1 only; vps is offline; "gone" is not listed at all.
        let s = snapshot(&[("mac", true), ("vps", false)], &["mac/agent-1"]);
        assert_eq!(
            layout_alive(&s, &w),
            ["mac/agent-1", "vps/agent-1", "gone/agent-1"]
        );
        // A snapshot with no agent at all (a hub that just started) prunes nothing.
        let empty = snapshot(&[("mac", true)], &[]);
        assert_eq!(layout_alive(&empty, &w).len(), 4);
    }
}

/// M6.7: the console's alerts reach the terminal only when its output is one, and say a fixed phrase with the agent's name made safe.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod alert_tests {
    use super::*;
    use agora_tui::alerts::{Desktop, Event, Kind, Prefs};

    fn console(kind: &str) -> Console {
        let mut c = Console::new(
            agora_tui::backend::Window::offscreen(100, 30).unwrap(),
            ColorMode::Mono,
        );
        c.snapshot = Some(Snapshot {
            agents: vec![agora_protocol::v1::AgentSnapshot {
                agent_id: "n1/agent-1".into(),
                node_id: "n1".into(),
                kind: kind.into(),
                running: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        c
    }

    fn finished() -> Event {
        Event {
            kind: Kind::Finished,
            agent: "n1/agent-1".into(),
        }
    }

    #[test]
    fn a_console_whose_output_is_not_a_terminal_writes_nothing() {
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console("claude");
        c.alerts.prefs = Prefs {
            sound: true,
            desktop: Desktop::Osc777,
        };
        // A console made here (as one whose output is not a terminal) never writes a bell or an OSC sequence.
        assert!(!c.alerts_tty);
        assert!(alert_output(&say, &c, &finished()).is_empty());
    }

    #[test]
    fn a_notification_names_the_agent_made_safe() {
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console("evil\x1b]0;x\x07\u{202e}kind");
        c.alerts_tty = true;
        c.alerts.prefs = Prefs {
            sound: false,
            desktop: Desktop::Osc9,
        };
        let out = alert_output(&say, &c, &finished());
        let name = agora_tui::split::agent_label(c.snapshot.as_ref().unwrap(), "n1/agent-1");
        let safe = agora_tui::alerts::sanitize(&name, agora_tui::alerts::NAME_MAX);
        assert_eq!(
            safe,
            format!("evil]0xkind · {}", name.rsplit(' ').next().unwrap())
        );
        assert_eq!(out, format!("\x1b]9;{safe} finished\x1b\\").into_bytes());
        // Only the frame's own ESC and no BEL.
        assert_eq!(out.iter().filter(|&&b| b == 0x1b).count(), 2);
        assert!(!out.contains(&0x07));
    }

    #[test]
    fn the_palette_turns_the_bell_off_and_on() {
        let say = Say(agora_i18n::Catalog::english());
        let mut c = console("claude");
        c.app.bell = c.alerts.prefs.sound;
        assert!(c.app.bell);
        let off = toggle_bell(&say, &mut c);
        assert!(!c.alerts.prefs.sound && !c.app.bell);
        assert_eq!(off, say.text(key!("tui-bell-off"), &[]));
        toggle_bell(&say, &mut c);
        assert!(c.alerts.prefs.sound && c.app.bell);
    }

    #[test]
    fn f343_escape_key_lone_esc_and_ss3_arrows() {
        // 1. Lone Esc followed by 'x' well after escape_key's 15 ms wait must return Esc and NOT swallow 'x'. The gap is 200 ms, not
        // 20: Windows' ~15.6 ms timer tick stretches the 15 ms wait to ~31 ms, which then took the 'x' (Windows CI on f8dea927).
        // The 200 ms count from the moment escape_key starts to wait, not from the thread's start: a loaded machine can keep this
        // thread from reaching escape_key for longer than that, and the 'x' would then be waiting for it already.
        let (tx, rx) = mpsc::channel();
        let (go, waiting) = mpsc::channel::<()>();
        let h = std::thread::spawn(move || {
            waiting.recv().unwrap();
            std::thread::sleep(Duration::from_millis(200));
            let _ = tx.send(b'x');
        });
        go.send(()).unwrap();
        assert_eq!(escape_key(&rx), Some(0x1b));
        h.join().unwrap();
        assert_eq!(
            rx.try_recv(),
            Ok(b'x'),
            "next keystroke after lone Esc was swallowed"
        );

        // 2. SS3 arrow Up (\x1bOA -> escape_key sees "OA") must return Some(b'k'), not Esc.
        let (tx2, rx2) = mpsc::channel();
        tx2.send(b'O').unwrap();
        tx2.send(b'A').unwrap();
        assert_eq!(escape_key(&rx2), Some(b'k'));

        // 3. escape_text_key on SS3 arrow (\x1bOA) must return None (ignored), not Esc, and not swallow 'y'.
        let (tx3, rx3) = mpsc::channel();
        tx3.send(b'O').unwrap();
        tx3.send(b'A').unwrap();
        tx3.send(b'y').unwrap();
        assert_eq!(escape_text_key(&rx3), None);
        assert_eq!(rx3.try_recv(), Ok(b'y'));
    }
}

/// t-9747: stopping or removing an agent from the terminal client asks first, as the window does.
#[cfg(test)]
mod confirm_tests {
    use super::*;

    /// The plain view's question, telling the test when it stands there: drawn, and the keys typed before it set aside. A key sent
    /// after that is pressed after the question, however slowly the screen was drawn (a fixed sleep raced the drawing on a loaded
    /// machine).
    struct Shown<'a> {
        plain: Plain<'a>,
        shown: mpsc::Sender<()>,
    }

    impl Asker for Shown<'_> {
        fn rx(&self) -> &mpsc::Receiver<u8> {
            self.plain.rx()
        }

        fn show(&mut self, lines: &[String]) {
            self.plain.show(lines);
        }

        fn frame(&mut self, bytes: &[u8]) {
            self.plain.frame(bytes);
        }

        fn answer(&mut self, lines: &[String], wait: Duration) -> Option<u8> {
            self.plain.show(lines);
            self.plain.discard();
            let _ = self.shown.send(());
            self.plain.answer_more(lines, wait)
        }
    }

    fn asked(key: Option<u8>, typed_before: Option<u8>) -> bool {
        let (tx, rx) = mpsc::channel();
        if let Some(k) = typed_before {
            let _ = tx.send(k);
        }
        if key.is_none() {
            // Nothing pressed after the question: the plain view's own answer() is asked, so a y typed before it is set aside by
            // the product's discard() and not by this test's.
            drop(tx);
            return confirmed(&mut Plain::new(&rx), "Stop it?", Duration::from_millis(600));
        }
        let (shown_tx, shown_rx) = mpsc::channel();
        let mut question = Shown {
            plain: Plain::new(&rx),
            shown: shown_tx,
        };
        let sender = std::thread::spawn(move || {
            if let Some(k) = key {
                if shown_rx.recv_timeout(Duration::from_secs(10)).is_ok() {
                    let _ = tx.send(k);
                }
            }
        });
        let answer = confirmed(&mut question, "Stop it?", Duration::from_millis(600));
        let _ = sender.join();
        answer
    }

    #[test]
    fn only_a_y_pressed_after_the_question_confirms() {
        assert!(asked(Some(b'y'), None));
        assert!(!asked(Some(b'n'), None));
        assert!(!asked(Some(0x1b), None));
        assert!(!asked(None, None), "no answer leaves things as they are");
        assert!(
            !asked(None, Some(b'y')),
            "a y typed before the question is not its answer"
        );
    }

    #[test]
    fn x_and_d_ask_before_they_act_in_both_views() {
        let src = source();
        for (what, call) in [("stop", "stop_agent_with("), ("remove", "forget_agent(")] {
            let first = src.find(call).unwrap_or_else(|| panic!("{what}: {call}"));
            let _ = first;
        }
        let stops = src.matches("tui-stop-confirm").count();
        let removes = src.matches("tui-forget-confirm").count();
        assert_eq!(
            (stops, removes),
            (2, 2),
            "the split console and the plain view each ask"
        );
    }

    #[test]
    fn tui_notices_retain_folds_project_id() {
        let notice = |id: &str, project_id: &str, personal: bool| agora_tui::traffic::Notice {
            notice_id: id.into(),
            project_id: project_id.into(),
            task_id: "t-1".into(),
            channel: "ch".into(),
            personal,
            accepted_ms: 0,
            created_ms: 1,
            flow: None,
        };
        let mut rows = vec![
            notice("n-match", "github.com/Acme/Repo#root", false),
            notice("n-other", "github.com/Acme/Other#root", false),
            notice("n-personal", "github.com/Acme/Other#root", true),
        ];
        retain_enabled_project_notices(&mut rows, &["github.com/acme/repo#root".into()]);
        let ids: Vec<_> = rows.iter().map(|n| n.notice_id.as_str()).collect();
        assert_eq!(ids, vec!["n-match", "n-personal"]);

        drop_project_notices(&mut rows, "github.com/acme/repo#root");
        let after: Vec<_> = rows.iter().map(|n| n.notice_id.as_str()).collect();
        assert_eq!(after, vec!["n-personal"]);
    }

    #[test]
    fn local_board_writer_folds_project_id() {
        use super::commands::local_board_writer;
        let mut snapshot = agora_protocol::v1::Snapshot::default();
        snapshot
            .local_review_boards
            .push(agora_protocol::v1::LocalReviewBoardSnapshot {
                node_id: "n1".into(),
                project_id: "github.com/acme/repo#root".into(),
                ..Default::default()
            });
        assert_eq!(
            local_board_writer(&snapshot, "n1/a1", "github.com/Acme/Repo#root"),
            Some("n1")
        );
        assert_eq!(
            local_board_writer(&snapshot, "n2/a1", "github.com/Acme/Repo#root"),
            None
        );
        assert_eq!(
            local_board_writer(&snapshot, "n1/a1", "github.com/Acme/Other#root"),
            None
        );
    }
}

#[test]
fn closing_a_finished_tab_does_not_claim_its_agent_is_running() {
    let mut snapshot = Snapshot {
        agents: vec![agora_protocol::v1::AgentSnapshot {
            agent_id: "a/1".into(),
            node_id: "a".into(),
            running: true,
            ..Default::default()
        }],
        nodes: vec![agora_protocol::v1::NodeSnapshot {
            node_id: "a".into(),
            online: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    for (say, running) in [
        (Say(agora_i18n::Catalog::english()), "keeps running"),
        (
            Say(agora_i18n::Catalog::turkish()),
            "çalışmaya devam ediyor",
        ),
    ] {
        snapshot.agents[0].running = true;
        snapshot.nodes[0].online = true;
        assert!(closed_tab(&say, Some(&snapshot), "a/1").contains(running));
        snapshot.agents[0].running = false;
        for text in [
            closed_tab(&say, Some(&snapshot), "a/1"),
            closed_tab(&say, Some(&snapshot), "a/2"),
            closed_tab(&say, None, "a/1"),
        ] {
            assert!(
                matches!(text.as_str(), "Closed the tab." | "Sekme kapandı."),
                "{text}"
            );
        }
        snapshot.agents[0].running = true;
        snapshot.nodes[0].online = false;
        assert!(!closed_tab(&say, Some(&snapshot), "a/1").contains(running));
    }
}

#[cfg(test)]
mod unreachable_pane_tests {
    /// t-19446: "cannot be reached" only after a try that failed; while the first try is under way, or connected before the first
    /// snapshot, the tab says "opening".
    #[test]
    fn the_tab_says_unreachable_only_after_a_failed_try() {
        use crate::tuicmd::draw::{pane_note, PaneNote};
        // No snapshot, no failed try: the start, connecting.
        assert_eq!(pane_note(false, true, false), None);
        // A try failed and nothing came.
        assert_eq!(pane_note(false, true, true), Some(PaneNote::Unreachable));
        // Connected again (the flag is cleared there), still no snapshot.
        assert_eq!(pane_note(false, true, false), None);
        // A snapshot came: the machine's own reasons, not this.
        assert_eq!(pane_note(false, false, true), None);
        assert_eq!(pane_note(true, true, true), Some(PaneNote::Ended));
    }
}

#[cfg(test)]
mod machine_name_tests {
    use super::*;

    /// The card for a new device names a machine by the owner's name for it, as every other place does.
    #[test]
    fn a_renamed_machine_vouches_under_its_new_name() {
        let s = Snapshot {
            nodes: vec![agora_protocol::v1::NodeSnapshot {
                node_id: "n1".into(),
                hostname: "ubuntu-01".into(),
                display_name: "Build box".into(),
                trusted_device_ids: vec!["dev-1".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(vouching_machines(Some(&s), "dev-1"), vec!["Build box"]);
        assert!(vouching_machines(Some(&s), "dev-2").is_empty());
    }
}

#[cfg(test)]
mod archive_error_tests {
    /// t-19522: an earlier conversation that could not be shown says why; only an empty archive says that no session was saved.
    #[test]
    fn an_earlier_conversation_says_why_it_cannot_be_shown() {
        use crate::tuicmd::console_loop::archive_error_key;
        assert_eq!(
            archive_error_key("chat.history_unavailable"),
            "tui-chat-archive-unavailable"
        );
        assert_eq!(
            archive_error_key("auth.forbidden"),
            "tui-chat-archive-refused"
        );
        assert_eq!(
            archive_error_key("protocol.capability_missing"),
            "tui-chat-archive-old"
        );
        assert_eq!(
            archive_error_key("agent.not_found"),
            "tui-chat-archive-gone"
        );
        assert_eq!(
            archive_error_key("chat.history_changed"),
            "tui-chat-archive-changed"
        );
        assert_eq!(archive_error_key("node.timeout"), "tui-chat-archive-failed");
    }
}
