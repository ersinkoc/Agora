//! ADR-0169 (t-6005): the golden readings of the fixture flows in `schema/fixtures/flows/`. Each `NAME.toml` has a `NAME.json` beside it:
//! what `agora_core::flow::parse` reads from its bytes (the flow as plain data, or the refusal's code, step and key). The window's own
//! reading of a flow (`apps/web/src/flows/flowRead.ts`) is checked against the same files, so it cannot draw a flow the node reads
//! differently. A fixture is only ever added: a missing `.json` is written when `AGORA_WRITE_FIXTURES` is set, an existing one is never
//! rewritten, and a reading that no longer matches it fails here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_core::flow::{
    parse, AskFor, Bound, Code, Edge, Kind, MessageTo, MoveColumn, Step, TakeColumn, WaitFor,
};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flows")
}

/// A JSON value, written by hand so the crate needs no JSON dependency for its tests. Keys keep their order.
enum J {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(&'static str, J)>),
}

fn s(v: &str) -> J {
    J::Str(v.to_string())
}

fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> J) -> J {
    v.map_or(J::Null, f)
}

impl J {
    fn write(&self, out: &mut String, indent: usize) {
        let pad = |out: &mut String, n: usize| out.push_str(&"  ".repeat(n));
        match self {
            J::Null => out.push_str("null"),
            J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            J::Int(n) => write!(out, "{n}").unwrap(),
            // Finite (the reading refuses others); Rust writes a whole float without a point, which JSON reads as the same number.
            J::Float(f) => write!(out, "{f}").unwrap(),
            J::Str(v) => {
                out.push('"');
                for c in v.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) => {
                            write!(out, "\\u{:04x}", c as u32).unwrap()
                        }
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            J::Arr(items) if items.is_empty() => out.push_str("[]"),
            J::Arr(items) => {
                out.push_str("[\n");
                for (i, v) in items.iter().enumerate() {
                    pad(out, indent + 1);
                    v.write(out, indent + 1);
                    out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
                }
                pad(out, indent);
                out.push(']');
            }
            J::Obj(fields) => {
                out.push_str("{\n");
                for (i, (k, v)) in fields.iter().enumerate() {
                    pad(out, indent + 1);
                    write!(out, "\"{k}\": ").unwrap();
                    v.write(out, indent + 1);
                    out.push_str(if i + 1 < fields.len() { ",\n" } else { "\n" });
                }
                pad(out, indent);
                out.push('}');
            }
        }
    }
}

fn edge(e: &Edge) -> J {
    J::Obj(vec![
        ("to", J::Int(e.to as i64)),
        ("note", opt(e.note.as_deref(), s)),
        ("tail", J::Bool(e.tail)),
        ("max", opt(e.max, |m| J::Int(i64::from(m)))),
        ("exhausted", opt(e.exhausted.as_deref(), edge)),
    ])
}

fn opt_edge(e: &Option<Edge>) -> J {
    opt(e.as_ref(), edge)
}

fn step(st: &Step) -> J {
    let mut f: Vec<(&'static str, J)> = vec![("id", s(&st.id))];
    match &st.kind {
        Kind::Take {
            column,
            label,
            next,
        } => {
            f.push(("kind", s("take")));
            let c = match column {
                TakeColumn::Todo => "todo",
                TakeColumn::Blocked => "blocked",
            };
            f.push(("column", s(c)));
            f.push(("label", opt(label.as_deref(), s)));
            f.push(("next", edge(next)));
        }
        Kind::Give { slot, next } => {
            f.push(("kind", s("give")));
            f.push(("slot", s(slot)));
            f.push(("next", edge(next)));
        }
        Kind::Wait {
            on,
            seconds,
            next,
            given_back,
            timeout,
        } => {
            f.push(("kind", s("wait")));
            let w = match on {
                WaitFor::Reported => "reported",
                WaitFor::GivenBack => "given_back",
                WaitFor::ReviewDecided => "review_decided",
            };
            f.push(("for", s(w)));
            f.push(("seconds", opt(*seconds, |n| J::Int(i64::from(n)))));
            f.push(("next", edge(next)));
            f.push(("given_back", opt_edge(given_back)));
            f.push(("timeout", opt_edge(timeout)));
        }
        Kind::Check(c) => {
            f.push(("kind", s("check")));
            f.push(("argv", J::Arr(c.argv.iter().map(|w| s(w)).collect())));
            f.push(("dir", s(&c.dir)));
            f.push(("timeout_s", J::Int(i64::from(c.timeout_s))));
            f.push((
                "env",
                J::Arr(
                    c.env
                        .iter()
                        .map(|(k, v)| J::Arr(vec![s(k), s(v)]))
                        .collect(),
                ),
            ));
            f.push((
                "metric",
                opt(c.metric.as_ref(), |m| {
                    let bound = match m.bound {
                        Bound::AtLeast(n) => ("at_least", J::Float(n)),
                        Bound::AtMost(n) => ("at_most", J::Float(n)),
                    };
                    J::Obj(vec![("after", s(&m.after)), bound])
                }),
            ));
            f.push(("next", edge(&c.next)));
        }
        Kind::Branch { if_true, if_false } => {
            f.push(("kind", s("branch")));
            f.push(("if_true", edge(if_true)));
            f.push(("if_false", edge(if_false)));
        }
        Kind::Move { column, next } => {
            f.push(("kind", s("move")));
            let c = match column {
                MoveColumn::Todo => "todo",
                MoveColumn::Doing => "doing",
                MoveColumn::Blocked => "blocked",
            };
            f.push(("column", s(c)));
            f.push(("next", edge(next)));
        }
        Kind::Message { to, text, next } => {
            f.push(("kind", s("message")));
            let to = match to {
                MessageTo::Leader => s("leader"),
                MessageTo::Person => s("person"),
                MessageTo::Slot(slot) => J::Obj(vec![("slot", s(slot))]),
            };
            f.push(("to", to));
            f.push(("text", s(text)));
            f.push(("next", edge(next)));
        }
        Kind::Ask {
            on,
            text,
            next,
            returned,
        } => {
            f.push(("kind", s("ask")));
            let a = match on {
                AskFor::Review => "review",
                AskFor::GoOn => "go_on",
            };
            f.push(("for", s(a)));
            f.push(("text", opt(text.as_deref(), s)));
            f.push(("next", edge(next)));
            f.push(("returned", opt_edge(returned)));
        }
    }
    J::Obj(f)
}

/// The golden reading of a flow's bytes, as `NAME.json` holds it.
fn reading(bytes: &[u8]) -> (String, Result<(), Code>) {
    let (value, outcome) = match parse(bytes) {
        Ok(flow) => (
            J::Obj(vec![(
                "ok",
                J::Obj(vec![
                    ("name", s(&flow.name)),
                    ("slots", J::Arr(flow.slots.iter().map(|v| s(v)).collect())),
                    ("steps", J::Arr(flow.steps.iter().map(step).collect())),
                ]),
            )]),
            Ok(()),
        ),
        Err(e) => (
            J::Obj(vec![(
                "err",
                J::Obj(vec![
                    ("code", s(e.code.as_str())),
                    ("at", s(&e.at)),
                    ("key", s(&e.key)),
                ]),
            )]),
            Err(e.code),
        ),
    };
    let mut out = String::new();
    value.write(&mut out, 0);
    out.push('\n');
    (out, outcome)
}

#[test]
fn every_fixture_flow_reads_as_its_golden_file_says() {
    let mut names: Vec<_> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    names.sort();
    assert!(names.len() >= 40, "the fixture flows are missing");
    let mut codes = Vec::new();
    let mut accepted = 0;
    for toml in &names {
        let (want, outcome) = reading(&fs::read(toml).unwrap());
        let json = toml.with_extension("json");
        if !json.exists() && std::env::var_os("AGORA_WRITE_FIXTURES").is_some() {
            fs::write(&json, &want).unwrap();
        }
        let got = fs::read_to_string(&json)
            .unwrap_or_else(|_| panic!("{} has no golden reading", toml.display()))
            .replace("\r\n", "\n");
        assert_eq!(
            got,
            want,
            "{} no longer reads as its golden file says",
            toml.display()
        );
        let stem = toml.file_stem().unwrap().to_string_lossy().into_owned();
        match outcome {
            Ok(()) => {
                accepted += 1;
                assert!(
                    stem.starts_with("ok-"),
                    "{stem} is read but named as refused"
                );
            }
            Err(code) => {
                assert!(
                    stem.starts_with("err-"),
                    "{stem} is refused ({}) but named as read",
                    code.as_str()
                );
                codes.push(code);
            }
        }
    }
    assert!(accepted >= 3);
    // Every refusal but too_large (64 KiB of fixture for one length test; both readings test it on their own) has a fixture.
    for code in [
        Code::NotText,
        Code::NotToml,
        Code::Format,
        Code::UnknownKey,
        Code::Missing,
        Code::Invalid,
        Code::DuplicateId,
        Code::UnknownStep,
        Code::UnknownSlot,
        Code::Edge,
        Code::Branch,
        Code::Unreachable,
    ] {
        assert!(
            codes.contains(&code),
            "no fixture is refused with {}",
            code.as_str()
        );
    }
}

#[test]
fn no_golden_file_is_left_without_its_flow() {
    for e in fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            assert!(
                p.with_extension("toml").exists(),
                "{} has no flow",
                p.display()
            );
        }
    }
}
