//! t-19270: a board's record, written card by card, is the very bytes it was when the whole of it was built first. The store compares a
//! card's bytes with the row it holds and a standby is fed the rows, so another spelling of the same JSON would write every card anew.

use super::*;

impl Boards {
    /// [`Boards::snapshot_at`] as it was before t-19270, unchanged.
    pub(super) fn snapshot_whole(
        &self,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
    ) -> Option<Vec<u8>> {
        use agora_mesh::broker::TaskStatus;
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g.get(project)?;
        // Not synced since it was restored: its registrations still date from the position it was stored through (each holder's
        // own, for a merged board), and a later one written now would let a run begun in between pass for the old one at the next
        // restore.
        let loaded = self
            .loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .cloned();
        let positions: Option<BTreeMap<String, u64>> =
            loaded.as_ref().filter(|l| !l.holders.is_empty()).map(|l| {
                l.holders
                    .iter()
                    .map(|(h, pos)| (h.clone(), through.min(*pos)))
                    .collect()
            });
        let through = loaded.map_or(through, |l| through.min(l.through));
        let (next, tasks) = mesh.export_tasks();
        // ADR-0040 decision 3 (t-3451): a lease keeps its id across a hub restart on every shared board, so its holder's release
        // (and its node's next renewal) still finds it; ids come from the board's own counter, below `next`.
        let mut lease_ids = BTreeMap::new();
        for grant in mesh.live_lease_batches(project, now_ms) {
            if grant.id.starts_with("l-") {
                lease_ids.extend(grant.paths.into_iter().map(|path| (path, grant.id.clone())));
            }
        }
        let leases: Vec<Value> = mesh
            .export_leases(project, now_ms)
            .iter()
            .map(|(path, holder, exp)| {
                let mut row =
                    json!({"path": path, "holder": holder.as_str(), "expires_at_ms": exp});
                if let Some(id) = lease_ids.get(path) {
                    row["lease_id"] = json!(id);
                }
                row
            })
            .collect();
        let tasks: Vec<Value> = tasks
            .iter()
            .filter(|t| t.project == project)
            .map(|t| {
                let mut row = json!({
                    "id": t.id.as_str(), "title": t.title, "detail": t.detail,
                    "depends_on": t.depends_on.iter().map(agora_core::TaskId::as_str).collect::<Vec<_>>(),
                    "parent_task_id": t.parent_task_id.as_ref().map(TaskId::as_str),
                    "done": t.status == TaskStatus::Done,
                    "owner": t.owner.as_ref().map(AgentId::as_str),
                    "creator": t.creator.as_ref().map(AgentId::as_str),
                    "summary": t.summary,
                    "review": t.review.as_ref().map(review_json),
                });
                if let Some(fields) = &t.fields {
                    row["fields"] = json!(fields.encode_to_vec());
                }
                // ADR-0155 (t-2931 slice 3d-1): its review provenance, so a restart keeps who may not review it.
                if let Some(reviews) = &t.reviews {
                    row["reviews"] = json!(reviews.as_str());
                }
                if let Some(holders) = provenance::holders_json(&t.holders) {
                    row["holders"] = holders;
                }
                if let Some(authors) = provenance::holders_json(&t.authors) {
                    row["authors"] = authors;
                }
                row
            })
            .collect();
        let mut stored =
            json!({"next": next, "tasks": tasks, "leases": leases, "through": through});
        stored[provenance::MARKER] = json!(1);
        if mesh.pinned_shared_board() {
            stored["durable_writer"] = json!(true);
        }
        if let Some(positions) = positions {
            stored["positions"] = json!(positions);
        }
        if let Some(seq) = hub_seq {
            stored["hub_seq"] = json!(seq);
        }
        // ADR-0155 (t-2931 slice 3a): the project's team, which an older hub ignores.
        let team = mesh.team(project);
        if let Some(mut team_json) =
            teams::team_json(&team, self.granted_by_locked(project, &team).as_deref())
        {
            // ADR-0169 Amendment A (t-6269 S3d-1a): its flow, which an older hub ignores.
            if let Some(flow) = teams::flow_json(&team, self.flow_locked(project, &team).as_ref()) {
                team_json["flow"] = flow;
            }
            // ADR-0169 Amendment D (t-11088 b3a): what its other flows have done, which an older hub ignores.
            if let Some(runs) = teams::flow_runs_json(&team, &self.flows_locked(project)) {
                team_json["flow_runs"] = runs;
            }
            stored["team"] = team_json;
        }
        Some(stored.to_string().into_bytes())
    }
}

/// Every kind of card beside each other, with letters JSON writes in its own way, and a head with leases, positions, a hub event and a
/// team. The walk over every state of a card (`every_card_the_board_can_come_to_is_read_back`) compares the same two builders.
#[test]
#[allow(clippy::unwrap_used)]
fn a_filled_boards_record_is_byte_for_byte_the_one_built_whole() {
    use agora_mesh::broker::TaskStatus;
    let odd = "q\"b\\ /s \u{1}\u{1f}\u{7f} tab\t line\n\r \u{2028}\u{2029} \u{feff} \u{11f}\u{131}\u{15f} \u{1f980} \"tasks\":[] ,]}";
    let fields = |archived| TaskFields {
        archived,
        labels: vec![odd.into(), String::new()],
        ..Default::default()
    };
    let mut cards = Vec::new();
    for (n, status) in [
        TaskStatus::Open,
        TaskStatus::Claimed,
        TaskStatus::Review,
        TaskStatus::Done,
    ]
    .into_iter()
    .cycle()
    .take(32)
    .enumerate()
    {
        let id = |n: usize| TaskId::new(format!("t-{}", n + 1));
        let agent = |n: usize| AgentId::new(format!("n{n}/a"));
        let has = |bit: usize| (n / 4) & bit != 0;
        let held = has(1).then(|| [agent(1), agent(2)]);
        let holders = agora_mesh::broker::Holders::new(held.into_iter().flatten(), false);
        cards.push(TaskEntry {
            id: id(n),
            project: if n == 9 { "other" } else { "p" }.into(),
            title: format!("{odd} {n}"),
            detail: if has(2) {
                odd.repeat(40)
            } else {
                String::new()
            },
            depends_on: if has(1) { vec![id(0), id(1)] } else { vec![] },
            parent_task_id: has(2).then(|| id(0)),
            status,
            owner: (status != TaskStatus::Open).then(|| agent(1)),
            creator: has(1).then(|| agent(3)),
            summary: has(4).then(|| odd.to_string()),
            review: has(4).then(|| ReviewReport {
                metadata: TaskReview {
                    return_note: odd.into(),
                    ..Default::default()
                },
                refs: vec![odd.into()],
                parent: None,
            }),
            fields: has(2).then(|| fields(has(4))),
            reviews: has(4).then(|| id(2)),
            holders: holders.clone(),
            authors: holders,
        });
    }
    let boards = Boards::new();
    let mut mesh = Mesh::new(Limits::default());
    mesh.import_tasks(77, &cards);
    assert!(mesh.export_tasks().1.iter().any(|t| t.summary.is_some()));
    boards.by_project.lock().unwrap().insert("p".into(), mesh);
    let same = |hub_seq| {
        let record = boards.snapshot_at("p", 10, 5, hub_seq).unwrap();
        assert!(record == boards.snapshot_whole("p", 10, 5, hub_seq).unwrap());
        record
    };
    let record = same(Some(9));
    let read: Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(
        read["tasks"].as_array().unwrap().len(),
        31,
        "the other project's card is not in it"
    );
    assert_eq!(read["tasks"][0]["title"], format!("{odd} 0"));
    same(None);
    // A head that holds more: the positions its holders were stored through.
    boards.loaded.lock().unwrap().insert(
        "p".into(),
        Loaded {
            through: 3,
            holders: [(odd.to_string(), 2), ("tasks".to_string(), 1)].into(),
        },
    );
    let record: Value = serde_json::from_slice(&same(Some(9))).unwrap();
    assert_eq!(
        (&record["through"], &record["positions"]["tasks"]),
        (&json!(3), &json!(1))
    );
    // No card at all.
    boards
        .by_project
        .lock()
        .unwrap()
        .insert("p".into(), Mesh::new(Limits::default()));
    same(None);
}
