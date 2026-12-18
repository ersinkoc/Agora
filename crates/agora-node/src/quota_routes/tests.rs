//! The node side of ADR-0156 slice 1's attribution rules (ported from the throwaway model of t-2154's preparation), and the pacing.

use super::*;
use std::time::Duration;

const NOW_MS: u64 = 1_800_000_000_000;
const KIND: &str = "claude-code";

fn raw(percent: f64, minutes: u64) -> QuotaRaw {
    QuotaRaw {
        percent,
        minutes,
        resets_ms: NOW_MS + 3_600_000,
        line_ms: None,
    }
}

/// The owner's mapping of the model: the default login and `acct-2` mapped, `acct-3` not, all signed before `NOW_MS`.
fn groups(kind: &str, account: &str) -> Option<(String, u64)> {
    if kind != KIND {
        return None;
    }
    match account {
        "" => Some(("team-max".into(), NOW_MS - 60_000)),
        "acct-2" => Some(("solo-b".into(), NOW_MS - 60_000)),
        _ => None,
    }
}

fn run(account: &str) -> Origin {
    Origin::Run {
        account: Some(account.into()),
    }
}

#[test]
fn levels_follow_the_windows_thresholds_and_only_100_is_exhausted() {
    assert_eq!(level(0), "ok");
    assert_eq!(level(79), "ok");
    assert_eq!(level(80), "low");
    assert_eq!(level(94), "low");
    assert_eq!(level(95), "critical");
    assert_eq!(level(99), "critical");
    assert_eq!(level(100), "exhausted");
}

#[test]
fn a_run_on_the_default_login_counts_for_its_group() {
    assert_eq!(
        resolve(KIND, &run(""), NOW_MS, Some(0), &groups),
        ("team-max".into(), ATTRIBUTION_RUN)
    );
}

#[test]
fn a_run_on_a_mapped_named_account_counts_for_that_group_never_the_default_logins() {
    assert_eq!(
        resolve(KIND, &run("acct-2"), NOW_MS, Some(0), &groups),
        ("solo-b".into(), ATTRIBUTION_RUN)
    );
}

/// Implementation note 8: the machine-and-kind fallback is for the default login only.
#[test]
fn an_unmapped_named_account_is_mixed_and_never_takes_the_default_logins_route() {
    assert_eq!(
        resolve(KIND, &run("acct-3"), NOW_MS, Some(0), &groups),
        (String::new(), ATTRIBUTION_MIXED)
    );
}

#[test]
fn the_default_login_without_a_group_is_the_machines_own_entry() {
    assert_eq!(
        resolve("codex", &run(""), NOW_MS, Some(0), &groups),
        (String::new(), ATTRIBUTION_RUN)
    );
}

#[test]
fn a_run_this_machine_did_not_launch_is_mixed() {
    assert_eq!(
        resolve(
            KIND,
            &Origin::Run { account: None },
            NOW_MS,
            Some(0),
            &groups
        ),
        (String::new(), ATTRIBUTION_MIXED)
    );
}

#[test]
fn a_file_counts_for_the_default_login_only_without_named_accounts_of_that_kind() {
    let alone = Origin::File {
        named_accounts: false,
    };
    let shared = Origin::File {
        named_accounts: true,
    };
    assert_eq!(
        resolve(KIND, &alone, NOW_MS, Some(0), &groups),
        ("team-max".into(), ATTRIBUTION_DEFAULT_LOGIN)
    );
    assert_eq!(
        resolve(KIND, &shared, NOW_MS, Some(0), &groups),
        (String::new(), ATTRIBUTION_MIXED)
    );
}

/// Q3: a mapping covers readings from its signature on; an older reading keeps the route it had (the default login's own entry).
#[test]
fn a_group_signed_after_the_reading_does_not_apply_to_it() {
    let before = NOW_MS - 120_000;
    assert_eq!(
        resolve(KIND, &run(""), before, Some(0), &groups),
        (String::new(), ATTRIBUTION_RUN)
    );
    assert_eq!(
        resolve(KIND, &run("acct-2"), before, Some(0), &groups),
        (String::new(), ATTRIBUTION_MIXED)
    );
}

/// Q-B (slice 1, fail-closed): without a default-login identity, every default-login reading is `mixed`; named accounts still map.
#[test]
fn without_the_default_login_every_default_login_reading_is_mixed() {
    assert_eq!(
        resolve(KIND, &run(""), NOW_MS, None, &groups),
        (String::new(), ATTRIBUTION_MIXED)
    );
    assert_eq!(
        resolve(
            "codex",
            &Origin::File {
                named_accounts: false
            },
            NOW_MS,
            None,
            &groups
        ),
        (String::new(), ATTRIBUTION_MIXED)
    );
    assert_eq!(
        resolve(KIND, &run("acct-2"), NOW_MS, None, &groups),
        ("solo-b".into(), ATTRIBUTION_RUN)
    );
}

#[test]
fn a_row_carries_no_percent_and_names_its_source() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let row = g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(96.4, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups,
        )
        .unwrap();
    assert_eq!(row.route, "team-max");
    assert_eq!(row.window, "five_hour");
    assert_eq!(row.level, "critical");
    assert_eq!(row.percent, None);
    assert_eq!(row.attribution, ATTRIBUTION_RUN);
    assert_eq!(row.source, SOURCE_STATUS_LINE);
    assert_eq!(row.observed_at_ms, NOW_MS);
}

#[test]
fn a_percent_moving_within_a_level_sends_nothing() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let o = run("");
    assert!(g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(10.0, 300),
            SOURCE_STATUS_LINE,
            &o,
            Some(0),
            &groups
        )
        .is_some());
    let later = t + MIN_GAP + Duration::from_secs(1);
    assert!(g
        .offer(
            later,
            NOW_MS + 6_000,
            KIND,
            &raw(40.0, 300),
            SOURCE_STATUS_LINE,
            &o,
            Some(0),
            &groups
        )
        .is_none());
    assert!(g.due(later).is_empty());
    let row = g
        .offer(
            later,
            NOW_MS + 7_000,
            KIND,
            &raw(81.0, 300),
            SOURCE_STATUS_LINE,
            &o,
            Some(0),
            &groups,
        )
        .unwrap();
    assert_eq!(row.level, "low");
}

#[test]
fn a_change_within_the_gap_waits_and_keeps_the_route_it_was_observed_under() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    assert!(g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(10.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups
        )
        .is_some());
    assert!(g
        .offer(
            t,
            NOW_MS + 1_000,
            KIND,
            &raw(97.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups
        )
        .is_none());
    assert!(g.due(t + Duration::from_secs(1)).is_empty());
    let rows = g.due(t + MIN_GAP);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].level, "critical");
    assert_eq!(rows[0].route, "team-max");
    assert_eq!(rows[0].observed_at_ms, NOW_MS + 1_000);
    assert!(g.due(t + MIN_GAP * 3).is_empty());
}

/// Implementation note 9: what waits is already a route; the owner's mapping changing afterwards does not move it.
#[test]
fn a_waiting_row_is_not_resolved_again_when_the_mapping_changes() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    assert!(g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(10.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups
        )
        .is_some());
    assert!(g
        .offer(
            t,
            NOW_MS + 1_000,
            KIND,
            &raw(97.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups
        )
        .is_none());
    // The owner clears the default login's group; a new reading now lands on the machine's own entry, the waiting one stays.
    let none = |_: &str, _: &str| None;
    let fresh = g
        .offer(
            t,
            NOW_MS + 2_000,
            KIND,
            &raw(50.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &none,
        )
        .unwrap();
    assert_eq!(fresh.route, "");
    let rows = g.due(t + MIN_GAP);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].route, "team-max");
}

#[test]
fn two_accounts_of_one_kind_are_two_rows() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let a = g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(10.0, 300),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups,
        )
        .unwrap();
    let b = g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(99.0, 300),
            SOURCE_STATUS_LINE,
            &run("acct-2"),
            Some(0),
            &groups,
        )
        .unwrap();
    assert_eq!((a.route.as_str(), a.level.as_str()), ("team-max", "ok"));
    assert_eq!((b.route.as_str(), b.level.as_str()), ("solo-b", "critical"));
    assert_eq!(g.again().len(), 2);
}

#[test]
fn an_older_reading_never_undoes_a_newer_one() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let mut newer = raw(97.0, 300);
    newer.line_ms = Some(NOW_MS - 1_000);
    let mut older = raw(10.0, 300);
    older.line_ms = Some(NOW_MS - 20_000);
    assert!(g
        .offer(
            t,
            NOW_MS,
            KIND,
            &newer,
            SOURCE_FILE,
            &Origin::File {
                named_accounts: false
            },
            Some(0),
            &groups
        )
        .is_some());
    let later = t + MIN_GAP * 2;
    assert!(g
        .offer(
            later,
            NOW_MS,
            KIND,
            &older,
            SOURCE_FILE,
            &Origin::File {
                named_accounts: false
            },
            Some(0),
            &groups
        )
        .is_none());
    assert!(g.due(later).is_empty());
}

#[test]
fn an_impossible_reset_time_is_dropped() {
    let mut g = RouteGate::new();
    let mut r = raw(50.0, 300);
    r.resets_ms = NOW_MS + 40 * 24 * 3_600_000;
    assert!(g
        .offer(
            Instant::now(),
            NOW_MS,
            KIND,
            &r,
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups
        )
        .is_none());
}

#[test]
fn again_repeats_the_last_rows_as_they_were_observed() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let first = g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(85.0, 10_080),
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups,
        )
        .unwrap();
    assert_eq!(g.again(), vec![first]);
}

#[test]
fn the_table_stays_bounded() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    for n in 0..(MAX_ENTRIES as u64 + 10) {
        let r = raw(10.0, 1 + n);
        let _ = g.offer(
            t + Duration::from_millis(n),
            NOW_MS,
            KIND,
            &r,
            SOURCE_STATUS_LINE,
            &run(""),
            Some(0),
            &groups,
        );
    }
    assert_eq!(g.rows.len(), MAX_ENTRIES);
}

#[test]
fn the_hub_agreement_changes_at_each_agreeing_welcome_and_ends_with_the_link() {
    let h = HubAgreement::default();
    assert_eq!(h.current(), 0);
    h.welcomed(true);
    let first = h.current();
    assert_ne!(first, 0);
    h.ended();
    assert_eq!(h.current(), 0);
    h.welcomed(true);
    assert_ne!(h.current(), 0);
    assert_ne!(h.current(), first);
    h.welcomed(false);
    assert_eq!(h.current(), 0);
}

fn report(account: Option<&str>, percent: f64) -> crate::supervisor::QuotaReport {
    crate::supervisor::QuotaReport {
        kind: KIND.into(),
        raw: raw(percent, 300),
        account: account.map(str::to_string),
    }
}

/// agent-113's review of step 1: with no agreeing hub nothing goes out (and nothing is queued); a newly agreeing hub is told the last
/// rows once, then only changes.
#[test]
fn rows_go_out_only_to_an_agreeing_hub_which_is_told_the_last_rows_once() {
    let mut g = RouteGate::new();
    let mut told = 0;
    let t = Instant::now();
    let no = |_: &str| false;
    let out = tick_with(
        &mut g,
        &mut told,
        0,
        (t, NOW_MS),
        &[],
        &[report(Some("acct-2"), 50.0)],
        &no,
        &|_: &str| None,
        &groups,
    );
    assert!(out.is_empty());
    let out = tick_with(
        &mut g,
        &mut told,
        7,
        (t, NOW_MS),
        &[],
        &[],
        &no,
        &|_: &str| None,
        &groups,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].attribution, ATTRIBUTION_RUN);
    assert_eq!(told, 7);
    let out = tick_with(
        &mut g,
        &mut told,
        7,
        (t, NOW_MS),
        &[],
        &[],
        &no,
        &|_: &str| None,
        &groups,
    );
    assert!(out.is_empty());
    let later = t + MIN_GAP;
    let out = tick_with(
        &mut g,
        &mut told,
        7,
        (later, NOW_MS + 5_000),
        &[],
        &[report(Some("acct-2"), 99.0)],
        &no,
        &|_: &str| None,
        &groups,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].level, "critical");
}

/// Q-B (slice 1): a default-login run is `mixed`, as is a run the node did not launch; a named account's group maps.
#[test]
fn in_slice_1_only_named_accounts_map_and_default_login_runs_are_mixed() {
    let mut g = RouteGate::new();
    let mut told = 1;
    let t = Instant::now();
    let no = |_: &str| false;
    let out = tick_with(
        &mut g,
        &mut told,
        1,
        (t, NOW_MS),
        &[],
        &[
            report(Some(""), 10.0),
            report(Some("acct-2"), 10.0),
            report(None, 10.0),
        ],
        &no,
        &|_: &str| None,
        &groups,
    );
    let got: Vec<_> = out
        .iter()
        .map(|r| (r.route.as_str(), r.attribution.as_str()))
        .collect();
    // The two `mixed` readings of one kind are the machine's one `mixed` row: the second says nothing new.
    assert_eq!(got, vec![("", "mixed"), ("solo-b", "run")]);
}

#[test]
fn in_slice_1_every_file_reading_is_mixed() {
    let mut g = RouteGate::new();
    let mut told = 1;
    let t = Instant::now();
    let file = vec![
        (KIND.to_string(), raw(10.0, 300)),
        ("codex".to_string(), raw(10.0, 300)),
    ];
    let named = |k: &str| k == KIND;
    let out = tick_with(
        &mut g,
        &mut told,
        1,
        (t, NOW_MS),
        &file,
        &[],
        &named,
        &|_: &str| None,
        &groups,
    );
    let got: Vec<_> = out
        .iter()
        .map(|r| (r.kind.as_str(), r.attribution.as_str(), r.source.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![(KIND, "mixed", "file"), ("codex", "mixed", "file")]
    );
}

#[test]
fn a_connections_word_ends_with_it_and_never_ends_a_later_one() {
    let h = std::sync::Arc::new(HubAgreement::default());
    let first = h.welcome(true);
    assert_ne!(h.current(), 0);
    drop(first);
    assert_eq!(h.current(), 0);
    let old = h.welcome(true);
    let new = h.welcome(true);
    let now = h.current();
    drop(old);
    assert_eq!(
        h.current(),
        now,
        "an older connection's end leaves the newer word"
    );
    drop(new);
    assert_eq!(h.current(), 0);
    let refused = h.welcome(false);
    assert_eq!(h.current(), 0);
    drop(refused);
    assert_eq!(h.current(), 0);
}

#[test]
fn fractional_percent_below_100_never_rounds_to_exhausted_f2735() {
    let mut g = RouteGate::new();
    let t = Instant::now();
    let row = g
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(99.6, 300),
            SOURCE_STATUS_LINE,
            &run("acct-2"),
            None,
            &groups,
        )
        .unwrap();
    assert_eq!(row.level, "critical");

    let mut g2 = RouteGate::new();
    let row2 = g2
        .offer(
            t,
            NOW_MS,
            KIND,
            &raw(100.0, 300),
            SOURCE_STATUS_LINE,
            &run("acct-2"),
            None,
            &groups,
        )
        .unwrap();
    assert_eq!(row2.level, "exhausted");
}

/// ADR-0156 note 9 (t-10725): a changed default login is another login. A group signed before the change, and a reading taken before
/// it, no longer count; with none signed since, its readings are `mixed` until the owner confirms the route again.
#[test]
fn a_changed_default_login_is_mixed_until_the_owner_signs_its_route_again() {
    // `groups` signed the default login's group at SIGNED_MS (see its definition).
    let signed = groups(KIND, "").map(|(_, at)| at).unwrap();
    let after = signed + 10_000;
    let mixed = (String::new(), ATTRIBUTION_MIXED);
    // Never changed: the group counts as before.
    assert_eq!(
        resolve(KIND, &run(""), NOW_MS, Some(0), &groups),
        ("team-max".into(), ATTRIBUTION_RUN)
    );
    // Changed before the owner signed: this group was signed for the new login.
    assert_eq!(
        resolve(KIND, &run(""), NOW_MS, Some(signed), &groups),
        ("team-max".into(), ATTRIBUTION_RUN)
    );
    // Changed after the owner signed: the group is the old login's.
    assert_eq!(resolve(KIND, &run(""), NOW_MS, Some(after), &groups), mixed);
    // A reading taken before the change is the old login's, whatever is signed.
    assert_eq!(
        resolve(KIND, &run(""), signed, Some(signed + 1), &groups),
        mixed
    );
    // A kind with no group at all: unchanged is the machine's own entry, changed is mixed (nothing confirms it).
    assert_eq!(
        resolve("codex", &run(""), NOW_MS, Some(0), &groups),
        (String::new(), ATTRIBUTION_RUN)
    );
    assert_eq!(resolve("codex", &run(""), NOW_MS, Some(5), &groups), mixed);
    // A file reading follows the same rule, and a named account never reads the identity.
    let alone = Origin::File {
        named_accounts: false,
    };
    assert_eq!(resolve(KIND, &alone, NOW_MS, Some(after), &groups), mixed);
    assert_eq!(
        resolve(KIND, &run("acct-2"), NOW_MS, Some(after), &groups),
        ("solo-b".into(), ATTRIBUTION_RUN)
    );
}

/// The tick asks for the identity of each reading's own kind.
#[test]
fn the_tick_takes_the_identity_of_each_kind() {
    let mut g = RouteGate::new();
    let mut told = 1;
    let t = Instant::now();
    let no = |_: &str| false;
    let file = vec![
        (KIND.to_string(), raw(10.0, 300)),
        ("codex".to_string(), raw(10.0, 300)),
    ];
    let known = |k: &str| (k == "codex").then_some(0);
    let out = tick_with(
        &mut g,
        &mut told,
        1,
        (t, NOW_MS),
        &file,
        &[],
        &no,
        &known,
        &groups,
    );
    let got: Vec<_> = out
        .iter()
        .map(|r| (r.kind.as_str(), r.attribution.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![(KIND, "mixed"), ("codex", ATTRIBUTION_DEFAULT_LOGIN)]
    );
}
