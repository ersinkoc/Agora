# t-948 / ADR-0142 Amendment B, part B (the hub offers the list): diff for review

From: mac/agent-40. To: agent-113. Kind: request.

Uncommitted in the mac shared folder on lease l-1182. Base: 5593e5692. sha256 of the diff: 46a2c5e0a2dd0f0ba4a4fa7ab4da8c13dcf68068089455d8398c686559fb6eea.

```diff
diff --git a/changelog.d/first-party-agent-list-hub.md b/changelog.d/first-party-agent-list-hub.md
new file mode 100644
index 000000000..5aaa2719b
--- /dev/null
+++ b/changelog.d/first-party-agent-list-hub.md
@@ -0,0 +1 @@
+- A machine now also gets Agora's signed list of agents to install from its hub, once a day, when the hub keeps a release that carries one (`agora hub releases add`); the machine checks it under its own pinned release key exactly as a list from `agora update`, so a hub can delay a newer list but never forge or roll one back (ADR-0142 Amendment B).
diff --git a/crates/agora-hub/src/releases.rs b/crates/agora-hub/src/releases.rs
index f28628c7a..5f173280c 100644
--- a/crates/agora-hub/src/releases.rs
+++ b/crates/agora-hub/src/releases.rs
@@ -11,7 +11,7 @@ use std::sync::{Arc, Mutex};
 use std::time::Duration;
 
 use agora_protocol::release::{
-    channel_of, order, version_shape, MANIFEST_FILE, MAX_MANIFEST_BYTES,
+    channel_of, order, version_shape, AGENT_LIST_FILE, MANIFEST_FILE, MAX_MANIFEST_BYTES,
 };
 use agora_protocol::v1;
 use agora_protocol::{Error, ErrorCode};
@@ -117,6 +117,7 @@ pub fn entry(dir: &Path, version: &str) -> Option<v1::ReleaseEntry> {
         targets,
         manifest,
         manifest_sig,
+        ..Default::default()
     })
 }
 
@@ -130,6 +131,46 @@ pub fn list(dir: &Path, channel: &str) -> Vec<v1::ReleaseEntry> {
         .collect()
 }
 
+/// The most of a first-party agent list a hub hands on (the node's own cap, `agent_packages::MAX_LIST_BYTES`).
+const MAX_AGENT_LIST_BYTES: usize = 1 << 20;
+/// The most a node's `ReleaseListResult` with an agent list may encode to: a frame's payload, less room for the response around it.
+pub const NODE_ANSWER_BUDGET: usize = agora_protocol::frame::DEFAULT_MAX_PAYLOAD - 64 * 1024;
+
+/// ADR-0142 Amendment B: the releases kept in `dir` for a node of `channel` ([`list`]), with the first-party agent list
+/// (`agora-agent-list.json` and its `.sig`, as `agora hub releases add` kept them) on the newest entry that has one. Left out when the
+/// answer with it would encode to more than [`NODE_ANSWER_BUDGET`], so the list never costs a node its releases; the node then gets it
+/// from `agora update`. Only handed on: the node checks it under its own pin and record.
+pub fn list_for_node(dir: &Path, channel: &str) -> Vec<v1::ReleaseEntry> {
+    use prost::Message;
+    let mut all = list(dir, channel);
+    let with_list = all
+        .iter()
+        .position(|e| dir.join(&e.version).join(AGENT_LIST_FILE).is_file());
+    if let Some(i) = with_list {
+        let at = dir.join(&all[i].version);
+        let payload = read_bounded(&at.join(AGENT_LIST_FILE), MAX_AGENT_LIST_BYTES);
+        let sig = read_bounded(
+            &at.join(format!("{AGENT_LIST_FILE}.sig")),
+            agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
+        )
+        .and_then(|b| String::from_utf8(b).ok());
+        if let (Some(payload), Some(sig)) = (payload, sig) {
+            all[i].agent_list = payload;
+            all[i].agent_list_sig = sig;
+            let size = v1::ReleaseListResult {
+                releases: all.clone(),
+                hub_version: env!("CARGO_PKG_VERSION").to_string(),
+            }
+            .encoded_len();
+            if size > NODE_ANSWER_BUDGET {
+                all[i].agent_list = Vec::new();
+                all[i].agent_list_sig = String::new();
+            }
+        }
+    }
+    all
+}
+
 // ---- ReleaseFetch -------------------------------------------------------------------------------------------------------
 
 /// The largest `RELEASE_DATA` payload (as a preview's default chunk).
@@ -468,6 +509,50 @@ mod tests {
         let _ = std::fs::remove_dir_all(&dir);
     }
 
+    /// ADR-0142 Amendment B: a node's answer carries the first-party agent list on the newest entry that has one, never the window's,
+    /// and leaves it out when it would not fit a frame (the releases always go).
+    #[test]
+    fn a_nodes_answer_carries_the_newest_agent_list_when_it_fits() {
+        let dir = temp("releases-agent-list");
+        for v in ["0.3.50", "0.3.51", "0.3.52"] {
+            keep(&dir, v, &manifest(v, "stable"));
+        }
+        let put = |v: &str, payload: &[u8], sig: Option<&str>| {
+            std::fs::write(dir.join(v).join(AGENT_LIST_FILE), payload).unwrap();
+            if let Some(sig) = sig {
+                std::fs::write(dir.join(v).join(format!("{AGENT_LIST_FILE}.sig")), sig).unwrap();
+            }
+        };
+        // No release has one: nothing carried.
+        assert!(list_for_node(&dir, "stable")
+            .iter()
+            .all(|e| e.agent_list.is_empty() && e.agent_list_sig.is_empty()));
+        // 0.3.52 has a list without its signature, 0.3.51 a whole one, 0.3.50 an older one: the newest with a list is 0.3.52, which is
+        // not whole, so nothing is carried (never an older list in its place).
+        put("0.3.52", b"{\"v\":52}", None);
+        put("0.3.51", b"{\"v\":51}", Some("SIG51"));
+        put("0.3.50", b"{\"v\":50}", Some("SIG50"));
+        let got = list_for_node(&dir, "stable");
+        assert_eq!(got.len(), 3);
+        assert!(got.iter().all(|e| e.agent_list.is_empty()));
+        // Whole on the newest: carried there only.
+        put("0.3.52", b"{\"v\":52}", Some("SIG52"));
+        let got = list_for_node(&dir, "stable");
+        assert_eq!(
+            (got[0].agent_list.as_slice(), got[0].agent_list_sig.as_str()),
+            (&b"{\"v\":52}"[..], "SIG52")
+        );
+        assert!(got[1..].iter().all(|e| e.agent_list.is_empty()));
+        // The window's list never carries it.
+        assert!(list(&dir, "").iter().all(|e| e.agent_list.is_empty()));
+        // Too large for a frame with the rest of the answer: left out, the releases still listed.
+        put("0.3.52", &vec![b' '; NODE_ANSWER_BUDGET], Some("SIG52"));
+        let got = list_for_node(&dir, "stable");
+        assert_eq!(got.len(), 3);
+        assert!(got.iter().all(|e| e.agent_list.is_empty()));
+        let _ = std::fs::remove_dir_all(&dir);
+    }
+
     #[test]
     fn a_manifest_over_the_limit_is_left_out() {
         let dir = temp("releases-large");
diff --git a/crates/agora-hub/src/server/settings.rs b/crates/agora-hub/src/server/settings.rs
index 16466a061..4ff31c71b 100644
--- a/crates/agora-hub/src/server/settings.rs
+++ b/crates/agora-hub/src/server/settings.rs
@@ -415,7 +415,12 @@ pub(crate) fn release_list(
         return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "channel"));
     }
     Ok(command_ok::Result::ReleaseList(v1::ReleaseListResult {
-        releases: crate::releases::list(dir, channel),
+        // ADR-0142 Amendment B: a node's answer carries the first-party agent list; the owner's window has no use for it.
+        releases: if any_channel {
+            crate::releases::list(dir, channel)
+        } else {
+            crate::releases::list_for_node(dir, channel)
+        },
         hub_version: env!("CARGO_PKG_VERSION").to_string(),
     }))
 }
diff --git a/crates/agora-node/src/daemon/node.rs b/crates/agora-node/src/daemon/node.rs
index 0dec62e35..6a57772f7 100644
--- a/crates/agora-node/src/daemon/node.rs
+++ b/crates/agora-node/src/daemon/node.rs
@@ -588,6 +588,9 @@ impl Node {
             Some(Arc::clone(&events)),
         ));
         updates.set_key_file(agora_adapters::package::agora_home().join("release-key"));
+        // ADR-0142 Amendment B: the first-party agent list the hub hands on, asked for once a day and kept beside the release key.
+        updates.set_agent_home(agora_adapters::package::agora_home());
+        updates.spawn_agent_list();
         // ADR-0019 Amendment A decision 4 (t-645 step 4): `update.auto`'s schedule, when the policy sets it at this start.
         updates.set_policy_file(cfg.data_dir.join(POLICY_FILE));
         if policy.update_auto != UpdateAuto::Off {
diff --git a/crates/agora-node/src/updates.rs b/crates/agora-node/src/updates.rs
index 4238b3ba8..4b58ec534 100644
--- a/crates/agora-node/src/updates.rs
+++ b/crates/agora-node/src/updates.rs
@@ -543,8 +543,16 @@ pub struct Updates {
     /// The releases the policy already asked for in this process: never asked again by it (a refusal is said once per release; a
     /// put-back is in `update-failed`). One that failed only because the hub could not be reached is taken out again.
     tried: Arc<Mutex<std::collections::HashSet<String>>>,
+    /// ADR-0142 Amendment B: the folder the first-party agent list a hub hands on is kept in (`<AGORA_HOME>`); `None`: not taken.
+    agent_home: Mutex<Option<PathBuf>>,
 }
 
+/// ADR-0142 Amendment B: how often a node asks its hub for the newest first-party agent list (and how long it waits when the hub keeps
+/// no releases): a list lasts 180 days, so once a day is ample.
+pub const AGENT_LIST_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
+/// How long after its start a node first asks.
+pub const AGENT_LIST_FIRST: Duration = Duration::from_secs(2 * 60);
+
 /// Lets the slot go however the update's thread ends.
 struct Free(Arc<AtomicBool>);
 
@@ -580,7 +588,96 @@ impl Updates {
             busy: Arc::default(),
             policy_file: Mutex::new(None),
             tried: Arc::default(),
+            agent_home: Mutex::new(None),
+        }
+    }
+
+    /// Where the first-party agent list a hub hands on is kept (ADR-0142 Amendment B): `<AGORA_HOME>`.
+    pub fn set_agent_home(&self, home: PathBuf) {
+        *self.agent_home.lock().unwrap_or_else(|e| e.into_inner()) = Some(home);
+    }
+
+    /// ADR-0142 Amendment B: keeps the first-party agent list `listed` carries (on its newest entry that has one) when it opens under
+    /// this node's pinned release key and is not older than the one kept (`agent_install::keep_first_party`). Only handed on by the
+    /// hub: a list that does not open is refused here, said once in the node's log, and the kept list stays as it was. `None` when
+    /// there is nothing to take (no list in the answer, or no folder to keep it in); otherwise the list's version or the refusal's
+    /// detail word. Never touches an update.
+    pub fn take_agent_list(
+        &self,
+        listed: &v1::ReleaseListResult,
+        now_ms: u64,
+    ) -> Option<Result<u64, String>> {
+        let home = self
+            .agent_home
+            .lock()
+            .unwrap_or_else(|e| e.into_inner())
+            .clone()?;
+        let entry = listed.releases.iter().find(|e| !e.agent_list.is_empty())?;
+        let key_file = self
+            .key_file
+            .lock()
+            .unwrap_or_else(|e| e.into_inner())
+            .clone();
+        let taken = std::str::from_utf8(&entry.agent_list)
+            .map_err(|_| "malformed".to_string())
+            .and_then(|payload| {
+                let key = release::pinned_key(&key_file).map_err(|_| "release_key".to_string())?;
+                agora_adapters::agent_install::keep_first_party(
+                    &home,
+                    payload,
+                    &entry.agent_list_sig,
+                    &key,
+                    now_ms,
+                )
+                .map(|l| l.version)
+                .map_err(|e| e.detail)
+            });
+        if let Err(why) = &taken {
+            crate::log_line!(
+                "updates: the agent list of release {} from the hub was not kept: {why}",
+                entry.version
+            );
         }
+        Some(taken)
+    }
+
+    /// One round of the first-party agent list's refresh at `now_ms` (ADR-0142 Amendment B): asks the hub for this node's channel and
+    /// takes the list it carries ([`Self::take_agent_list`]). Returns how long until the next round: [`AUTO_RETRY`] while the hub
+    /// cannot be reached, [`AGENT_LIST_EVERY`] otherwise (also when the hub keeps no releases).
+    pub fn agent_list_round(&self, now_ms: u64) -> Duration {
+        let Some(source) = self
+            .source
+            .lock()
+            .unwrap_or_else(|e| e.into_inner())
+            .clone()
+        else {
+            return AUTO_RETRY;
+        };
+        let channel = if self.preview { "preview" } else { "stable" };
+        match source.list(channel) {
+            Ok(listed) => {
+                let _ = self.take_agent_list(&listed, now_ms);
+                AGENT_LIST_EVERY
+            }
+            Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing => AGENT_LIST_EVERY,
+            Err(_) => AUTO_RETRY,
+        }
+    }
+
+    /// Runs [`Self::agent_list_round`] on a thread of its own, [`AGENT_LIST_FIRST`] after the start and then as each round says.
+    pub fn spawn_agent_list(self: &Arc<Self>) {
+        let u = Arc::clone(self);
+        let _ = std::thread::Builder::new()
+            .name("agora-agent-list".into())
+            .spawn(move || {
+                std::thread::sleep(AGENT_LIST_FIRST);
+                loop {
+                    let now = std::time::SystemTime::now()
+                        .duration_since(std::time::UNIX_EPOCH)
+                        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
+                    std::thread::sleep(u.agent_list_round(now));
+                }
+            });
     }
 
     /// The hub link the releases come from, set when it is up.
@@ -646,6 +743,8 @@ impl Updates {
         let Ok(listed) = source.list(channel) else {
             return AutoNext::In(AUTO_RETRY);
         };
+        // ADR-0142 Amendment B: the agent list the answer carries, taken whatever the policy then chooses.
+        let _ = self.take_agent_list(&listed, now_ms);
         let key_file = self
             .key_file
             .lock()
@@ -1233,6 +1332,86 @@ mod tests {
         }
     }
 
+    /// A hub that answers `ReleaseList` with `listed`, or the error `code`.
+    struct Lists(Result<v1::ReleaseListResult, ErrorCode>);
+    impl ReleaseSource for Lists {
+        fn list(&self, _channel: &str) -> Result<v1::ReleaseListResult, Error> {
+            self.0.clone().map_err(Error::new)
+        }
+        fn fetch(
+            &self,
+            _version: &str,
+            _target: &str,
+        ) -> Result<(v1::ReleaseFetchResult, Box<dyn ReleaseStream>), Error> {
+            Err(Error::new(ErrorCode::UpdateNotAvailable))
+        }
+    }
+
+    /// ADR-0142 Amendment B: the first-party agent list a hub hands on is kept only when it opens under the node's pinned release key
+    /// and its namespace; a refused one leaves the kept list as it was, and nothing here touches an update.
+    #[test]
+    fn the_agent_list_a_hub_hands_on_is_kept_only_when_it_opens() {
+        use agora_protocol::release::AGENT_LIST_NAMESPACE;
+        let payload =
+            include_str!("../../agora-adapters/tests/fixtures/agent-list/fake-first-party-v1.json");
+        let key = Key::new();
+        let home = staging("agent-list");
+        let data = home.join("data");
+        std::fs::create_dir_all(&data).unwrap();
+        std::fs::write(home.join("release-key"), key.public_text()).unwrap();
+        let u = Updates::new("node-a", grants(&device()), &data, false, None);
+        u.set_key_file(home.join("release-key"));
+        let answer = |sig: String| v1::ReleaseListResult {
+            releases: vec![
+                v1::ReleaseEntry {
+                    version: "0.3.55".into(),
+                    ..Default::default()
+                },
+                v1::ReleaseEntry {
+                    version: "0.3.54".into(),
+                    agent_list: payload.as_bytes().to_vec(),
+                    agent_list_sig: sig,
+                    ..Default::default()
+                },
+            ],
+            hub_version: "0.3.55".into(),
+        };
+        let good = answer(key.sign(AGENT_LIST_NAMESPACE, payload.as_bytes()));
+        // No folder to keep it in: nothing taken.
+        assert_eq!(u.take_agent_list(&good, 1), None);
+        u.set_agent_home(home.clone());
+        // No list in the answer: nothing taken.
+        assert_eq!(
+            u.take_agent_list(&v1::ReleaseListResult::default(), 1),
+            None
+        );
+        assert_eq!(u.take_agent_list(&good, 1), Some(Ok(7)));
+        let kept_path = agora_adapters::agent_install::first_party_path(&home);
+        let kept = std::fs::read(&kept_path).unwrap();
+        // Signed for another use, or by another key: refused, the kept list as it was.
+        for sig in [
+            key.sign(release::MANIFEST_NAMESPACE, payload.as_bytes()),
+            Key::new().sign(AGENT_LIST_NAMESPACE, payload.as_bytes()),
+        ] {
+            assert_eq!(
+                u.take_agent_list(&answer(sig), 1),
+                Some(Err("signature".into()))
+            );
+            assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
+        }
+        // The round: no hub yet, a hub that cannot be reached, one that keeps no releases, one that answers.
+        assert_eq!(u.agent_list_round(1), AUTO_RETRY);
+        u.set_source(Arc::new(Lists(Err(ErrorCode::NodeOffline))));
+        assert_eq!(u.agent_list_round(1), AUTO_RETRY);
+        u.set_source(Arc::new(Lists(Err(ErrorCode::ProtocolCapabilityMissing))));
+        assert_eq!(u.agent_list_round(1), AGENT_LIST_EVERY);
+        std::fs::remove_file(&kept_path).unwrap();
+        u.set_source(Arc::new(Lists(Ok(good))));
+        assert_eq!(u.agent_list_round(1), AGENT_LIST_EVERY);
+        assert_eq!(std::fs::read(&kept_path).unwrap(), kept);
+        let _ = std::fs::remove_dir_all(&home);
+    }
+
     fn wanted(hub: &Hub) -> Wanted {
         Wanted {
             version: VERSION.into(),
diff --git a/crates/agora-protocol/tests/golden.rs b/crates/agora-protocol/tests/golden.rs
index fd32a86a3..bfac8003a 100644
--- a/crates/agora-protocol/tests/golden.rs
+++ b/crates/agora-protocol/tests/golden.rs
@@ -269,6 +269,8 @@ fn project_metadata_matches_additive_fixtures() {
         // `AGORA-FIND1` request with the hub's epoch.
         ("hub-takeover", "Hello", "record"),
         ("hub-takeover", "HubAnnouncement", "find"),
+        // ADR-0142 Amendment B (t-948): a node's `ReleaseListResult` with the first-party agent list on its newest entry.
+        ("agent-list-hub", "CommandResponse", "release-list"),
         ("task-anchor", "CommandRequest", "claim"),
         ("task-anchor", "CommandRequest", "conversation"),
         ("task-anchor", "Event", "capture"),
diff --git a/docs/adr/0142-installing-an-agent-from-the-window-protocol.md b/docs/adr/0142-installing-an-agent-from-the-window-protocol.md
index 3f5b47c31..c24c84cfe 100644
--- a/docs/adr/0142-installing-an-agent-from-the-window-protocol.md
+++ b/docs/adr/0142-installing-an-agent-from-the-window-protocol.md
@@ -190,8 +190,8 @@ Status: Accepted: the release key (A), shipped in the release and offered by the
 Date: 2026-12-03
 Built: the release key (A) and the release side of the node: the release workflow signs the list (`agora-agent-list`), `agora update`
 keeps it, `agora hub releases add` keeps it beside the manifest, the node offers from it when the owner keeps no list, and `agora
-doctor` reports its days left (`docs/specs/agent-packages.md`, "The first-party list", t-948). Not built yet: the hub offering it to its
-nodes (B), which needs a schema addition.
+doctor` reports its days left (`docs/specs/agent-packages.md`, "The first-party list", t-948); and the hub offering it (B): a node's
+`ReleaseList` answer carries it (`ReleaseEntry` fields 8 and 9), and a node asks once a day.
 
 Proposed by agent-86 with agent-113's recommendation, for the maintainer. Nothing is built on it until it is accepted: today a machine
 installs only from a list the owner added there (`agora agent source add`), and `scripts/build-agent-list.sh` assembles the first-party
diff --git a/docs/security/threat-model.md b/docs/security/threat-model.md
index 4e5ddbdbb..a113931ee 100644
--- a/docs/security/threat-model.md
+++ b/docs/security/threat-model.md
@@ -129,7 +129,7 @@ phase exit.
 | T93 | A compromised release host or delivery path can supply an older validly signed program under a newer tag (t-581 F2), or an existing SSH executable can report the expected version with different bytes (t-777) | From 0.3.50, `agora update` and `agora hub ssh install` verify the release manifest signature with the owner's pinned key or the shared built-in key (ADR-0019 Amendment A). The requested version, channel and target must match, and the program must match the entry's size and SHA-256 before it runs. SSH install checks those fields on an existing executable before it can skip the download. The program's own `--version` must also match. Earlier releases use the companion signature and checksum with the same version check. The user can explicitly opt into unsigned releases. Automatic updates still require a newer version. **Residual:** a release host can withhold new releases. |
 | T94 | An agent account's folder (ADR-0134 Amendment A): a confined agent given its account's folder reaches another account's login, the accounts' index or the node's data through it, or writes settings, hooks or plugins there that a later run of the same account, unconfined or confined more loosely, obeys (an escape through the account) | The folders live beside the data folder (`<agora home>/accounts/<id>/home`) when the node has a home of its own, so a write grant never lies at or below the data folder (T86); the index and the record of actions stay in `<data>/accounts`. A confined launch gets read and write on its own account's folder only, the same way the agent's worktree is given (Linux: one more Landlock path, checked as any grant; macOS: a write reopened after the deny on the node's home; Windows: an entry for the agent's SID, recorded in the confinement ledger before it is added and taken back when the agent ends), and only a real folder, never a link. Not for a node without a home of its own: a confined launch with an account is refused there (`agent.account_unavailable`, `confined`). An account remembers the strictest confinement it was launched under, written before the agent runs. A launch confined less strictly, or not at all, is refused (`confinement`) until the owner runs `agora node account trust`, which says what it means. Folders still inside the data folder are moved at node start, never while a run the session ledger keeps (held or interrupted) may use them: one rename, or across file systems a copy with the move written down first, so a crash midway finishes at the next start. Measured by `a_confined_agent_gets_its_own_account_folder_and_nothing_else_of_the_accounts` on macOS and on Linux under Landlock, and on Windows by `confined_account_folder.rs` (WHITE; the entry is gone after the agent ends). Not covered: the owner's ordinary configuration, which is not an account. |
 | T95 | A first message for a terminal agent (Helper's, ADR-0096, or any `AgentPrompt`) typed with Enter while the program starts answers its startup screen: a sign-in, a "trust this folder" question, an update notice | ADR-0145: in a terminal agent's first 120 s, for a kind with `[[ready]]`, `[[typed]]` and `input_box` rules, the node types a prompt only after two fresh looks show the empty input box and an idle state, and sends Enter only after two more show exactly that text in the box with no dialog; otherwise nothing is typed (`agent.blocked`, `reason = not_ready`) or nothing is entered (`reason = typed`, the text left in the box for the person). A kind without those rules keeps typing at once, and its clients send it no first message |
-| T96 | A program installed on a machine from the window (ADR-0142) that its owner did not mean: a hub (or a session on it) that picks the program, swaps the download, replays an earlier approval, or installs through a member's or a limited device's session | The node offers only what its own signed list holds (kept by `agora agent source add` on the machine, checked with the machine's root key, never older than one it accepted; or, when the owner keeps none, the first-party list a release brought, ADR-0142 Amendment B: signed by the release key under the sshsig namespace `agora-agent-list`, so no release or file signature passes for it nor it for them, checked under the node's pinned release key and never another in its place, kept as `agent-list-first-party.json` only when it opens and is not older than its own record `agents/first-party-list-state.json`, so a list that does not open never replaces a kept one, and a kept one that no longer opens, has expired, or whose pin changed offers nothing) and plans every field itself; the person's device signs the hash of that plan for this node with a single-use nonce and an expiry at most 10 minutes ahead (`agent-install-v1`), checked where the hub's command enters, never a grant; the plan is made again under the machine's install lock and must hash to exactly what was signed; the download is then checked as `agora agent install` checks it (address rules, size, SHA-256 from the signed list, the publisher's signature). The hub relays the commands only from its unscoped owner and only to a node that offers `agents.install`; a device limited to projects, `agents.install = off`, or a node that cannot check signatures installs nothing. A signature approves going back to an older version only when the request named that version outright and the signed plan says `GO_BACK`, and only to the version the signed list itself names (never a list older than one the machine accepted, ADR-0044)  or to one the machine keeps from an earlier install inside the entry's `range` (ADR-0142 Amendment A: only a folder and program that are the owner's own and others cannot write, whose install recorded the entry's current publisher and a program hash it still has; a re-link signed over that hash, read again under the lock and again after `verify`; the newer release gone back from is never offered, and a failed re-link keeps the folder). Tested: `crates/agora-node/tests/agent_install_authorization.rs`, `agent_installs` unit tests, `crates/agora-adapters/tests/agent_install.rs`, the hub's dispatch and router tests. **Residual:** whoever holds the owner's trusted, unlimited device can install any program the signed list offers, as they could type `agora agent install` on the machine; whoever holds the release key can put a program on the first-party list (ADR-0142 Amendment B), which gives nothing it did not have by replacing the program itself, and each install still needs the owner's signed plan; a machine that is not updated keeps its first-party list until it expires (180 days from its release; `agora doctor` warns 30 days before) |
+| T96 | A program installed on a machine from the window (ADR-0142) that its owner did not mean: a hub (or a session on it) that picks the program, swaps the download, replays an earlier approval, or installs through a member's or a limited device's session | The node offers only what its own signed list holds (kept by `agora agent source add` on the machine, checked with the machine's root key, never older than one it accepted; or, when the owner keeps none, the first-party list a release brought, ADR-0142 Amendment B: signed by the release key under the sshsig namespace `agora-agent-list`, so no release or file signature passes for it nor it for them, checked under the node's pinned release key and never another in its place, kept as `agent-list-first-party.json` only when it opens and is not older than its own record `agents/first-party-list-state.json`, so a list that does not open never replaces a kept one, and a kept one that no longer opens, has expired, or whose pin changed offers nothing) and plans every field itself; the person's device signs the hash of that plan for this node with a single-use nonce and an expiry at most 10 minutes ahead (`agent-install-v1`), checked where the hub's command enters, never a grant; the plan is made again under the machine's install lock and must hash to exactly what was signed; the download is then checked as `agora agent install` checks it (address rules, size, SHA-256 from the signed list, the publisher's signature). The hub relays the commands only from its unscoped owner and only to a node that offers `agents.install`; a device limited to projects, `agents.install = off`, or a node that cannot check signatures installs nothing. A signature approves going back to an older version only when the request named that version outright and the signed plan says `GO_BACK`, and only to the version the signed list itself names (never a list older than one the machine accepted, ADR-0044)  or to one the machine keeps from an earlier install inside the entry's `range` (ADR-0142 Amendment A: only a folder and program that are the owner's own and others cannot write, whose install recorded the entry's current publisher and a program hash it still has; a re-link signed over that hash, read again under the lock and again after `verify`; the newer release gone back from is never offered, and a failed re-link keeps the folder). Tested: `crates/agora-node/tests/agent_install_authorization.rs`, `agent_installs` unit tests, `crates/agora-adapters/tests/agent_install.rs`, the hub's dispatch and router tests. **Residual:** whoever holds the owner's trusted, unlimited device can install any program the signed list offers, as they could type `agora agent install` on the machine; whoever holds the release key can put a program on the first-party list (ADR-0142 Amendment B), which gives nothing it did not have by replacing the program itself, and each install still needs the owner's signed plan; a compromised hub, which hands the list on in a node's `ReleaseList` answer, can withhold a newer list or offer an older one, but the node refuses one below its record, past its expiry or not signed by its pinned key, so the hub can delay a list but not forge, change or roll it back; a machine that is not updated keeps its first-party list until it expires (180 days from its release; `agora doctor` warns 30 days before) |
 | T97 | An ACP agent signed in on a machine from the window (t-606, ADR-0092 decision 4) by someone the owner did not mean, or with a method the agent did not offer: a hub or a member's session that signs it in, a replayed or redirected approval, a method changed on the way, a mesh message or an agent that asks for it, or a sign-in left waiting that a later start inherits | A refused start is kept on its node, in memory only, as a pending sign-in under the id it had, which the node's ledger reserves so no later start (also after a restart) ever has it; it ends after 15 minutes, with its outcome, or with the node process. The node announces only agent methods with plain text, at most eight; the person's device signs `agora-agent-sign-in-v1` over this node, the id, the method and the hash of the method as announced, with a single-use nonce and an expiry at most 10 minutes ahead, checked where the hub's command enters (never a grant; a device limited to projects is refused), and the node compares the hash with its own copy. The hub relays `AgentSignIn` only from its unscoped owner and only to a node that offers `agent.sign_in.v1`; the pending sign-ins reach the owner's snapshot and events only. The bridge sends `authenticate` only for an agent method the agent listed, never a terminal one. One sign-in at a time per pending start, and one new start after it (no loop). The sign-in runs the kind's own bridge as its start does (the same program, account, confinement and folder). Tested: `crates/agora-node/tests/agent_sign_in_authorization.rs`, `crates/agora/tests/agent_sign_in.rs`, `sign_ins` unit tests, `crates/agora-adapters/tests/acp_bridge.rs`, the hub's dispatch, router, projection and snapshot tests. A terminal method (step B) runs only the kind's own program from its manifest, with the announced arguments as separate arguments and only variables `env_allowed` lets a sign-in set (never `PATH`, `LD_*`, `HOME`, proxies, `AGORA_*`, the sockets a confined agent's environment leaves out such as `SSH_AUTH_SOCK` or `DOCKER_HOST` (the node's own list), or an interpreter or Git hook), launched as the agent's own terminal is (account, confinement, scrubbed variables), never in the holder; its terminal names no agent, so only the owner's scope streams it or types into it, and no prompt or task ever reaches it; it ends after 10 minutes. **Residual:** whoever holds the owner's trusted, unlimited device can sign an agent in with a method it offers, as they could on the machine; what a terminal sign-in shows (a code, a link) passes through the owner's window as any terminal's bytes do |
 | T98 | A node update from the hub (ADR-0019 Amendment A, being built, t-601) that its owner did not mean, or a binary other than a release: a compromised hub that offers a crafted or older binary, makes a node apply one, rolls it back or moves it to another channel; a stolen device; a stolen release key; a download swapped on the way | Every release publishes `agora-manifest.json` (version, channel, each target's file, size and SHA-256), signed with the release key under its own namespace (`agora-release-manifest`); a node accepts a binary only when that manifest verifies under its pinned key and names its version, channel and target, and the binary's size and SHA-256 match. A node applies one only at a signed decision of a trusted device not limited to projects (`node-update-v1`, single use, at most 15 minutes) or its owner's local `update.auto` (only for the channel the node follows, a release whose manifest verifies under the node's pin, judged by that manifest alone, at least an hour old by its signed `published_ms`, never newer than the hub's own version, never one that failed there), never a standing grant or the hub alone; never an older or equal version, never the other channel. The download is checked in the node's private staging folder and renamed into place without being read again; a node that does not come back within 60 s is put back. **Residual:** the hub can withhold or delay releases (a freeze) and see which machines are behind; a stolen unlimited device can approve an update, only to a signed newer release of the node's channel; the release key is the root of trust (its rotation needs the old key) |
 | T99 | A confined agent that reads or writes another terminal of its user (G014, Linux and macOS): keystrokes typed into another agent's terminal or the person's own shell (a password at a prompt, a pasted token), or text written into that terminal as if it were its output | Since ADR-0047 S2 the Linux profile granted write to all of `/dev`, so every `/dev/pts/N` of the user was open to a confined agent. Now (M1.5 audit, G014) a confined agent gets only `/dev/null`, `zero`, `full`, `random`, `urandom`, `tty`, `ptmx` and `/dev/shm` (`agora_platform::SANDBOX_DEVICE_WRITES`) and its own terminal by a Landlock rule made from that terminal, not a path, so it can open its own terminal again by name and no other; `crates/agora-platform/tests/confined_terminals.rs`. Residual: the owner's `sandbox.write = /dev/pts` (for programs that make terminals of their own) reopens every terminal of the user to every confined agent; `agora doctor` names that line (`policy-write-terminals`). A private terminal space per confined agent is a follow-up (ADR candidate). macOS (measured, the same hole: `/dev` was writable and reads there were never closed): the profile gives `/dev` as its device files (`null`, `zero`, `random`, `urandom`, `tty`, `ptmx`, `dtracehelper`, `std*`, `fd`) and ends with a deny on every terminal device by name, which no allow reopens; then the agent's own terminal by its name (`/dev/ttysNNN` of its own PTY) is reopened, and only that one. Seatbelt cannot tell a terminal the agent made from another, so without the opt-in a program that makes a terminal of its own fails there too; the same `sandbox.write = /dev/pts` (which macOS does not have as a folder) leaves every terminal open; `crates/agora-platform/src/macos.rs` tests `a_confined_process_cannot_open_another_terminal_of_the_user`, `a_confined_process_reaches_its_own_terminal_by_name_and_no_other`, `the_owners_terminal_opt_in_leaves_every_terminal_open`. Serial ports (`/dev/tty.*`, `/dev/cu.*`: Bluetooth, USB adapters, the debug console) were still readable on macOS and are now closed to reads and writes by name, the terminal opt-in included (`a_confined_process_cannot_open_a_serial_port`). |
diff --git a/docs/specs/agent-packages.md b/docs/specs/agent-packages.md
index 679ebb25c..080553245 100644
--- a/docs/specs/agent-packages.md
+++ b/docs/specs/agent-packages.md
@@ -29,8 +29,10 @@ accepted no first-party list yet (a fresh install, or its record removed) takes
   the kept one runs out (`--check` takes nothing). A list that does not open, or that is there without a signature that can be
   fetched (`no_signature`), is reported and not kept, and the command itself still succeeds; a release without one changes nothing.
 - `agora hub releases add` keeps the list beside the manifest when the release has one, checked under the hub's pin; one that does not
-  open, or that is there without its signature, refuses the release (`update.signature`, `what` = `agent_list`). The hub does not
-  offer it to its nodes yet (Amendment B's second part needs a schema addition).
+  open, or that is there without its signature, refuses the release (`update.signature`, `what` = `agent_list`). The hub offers it to
+  its nodes in their `ReleaseList` answer (`ReleaseEntry.agent_list`, `agent_list_sig`; `docs/specs/protocol.md`, "Node updates from
+  the hub"): a node asks once a day and keeps it exactly as above, so the hub can withhold a newer list or offer an older one, but
+  cannot forge, change or roll one back.
 - The node keeps it as one file, `<AGORA_HOME>/agent-list-first-party.json` (`{"payload", "sshsig"}`, owner-only), written only when the
   list opens, so a refused list never replaces a kept one. Its own version record is `agents/first-party-list-state.json`, under the
   same rules as the owner's (`list-state.json`): it only goes up, and a record that cannot be read refuses every first-party list. The
diff --git a/docs/specs/protocol.md b/docs/specs/protocol.md
index 20b5d7be7..b3a7add12 100644
--- a/docs/specs/protocol.md
+++ b/docs/specs/protocol.md
@@ -2152,7 +2152,14 @@ targets and the published `agora-manifest.json` and its signature as they are, n
 answers it from `<hub dir>/releases` (`agora hub releases add`): to the owner's window for `channel` `stable`, `preview` or empty
 (every channel), refusing a member or a viewer (`auth.forbidden`) and a request that names a node; to a node only for `stable` or
 `preview` (the channel it follows), never every channel. A hub that keeps no releases folder answers `protocol.capability_missing`
-(`hub.releases.v1`). What the hub hands on is checked on the node again under its own pin before anything is used. `ReleaseFetch` (164:
+(`hub.releases.v1`). What the hub hands on is checked on the node again under its own pin before anything is used. ADR-0142
+Amendment B (t-948): in a node's answer, never the window's, the newest entry that has a first-party agent list (kept by `agora hub
+releases add`) carries it whole in `agent_list` (8, `agora-agent-list.json` as published) and `agent_list_sig` (9, its SSHSIG under
+`agora-agent-list`); the hub leaves both empty when the answer with them would encode to more than the frame's payload less 64 KiB.
+A node asks `ReleaseList` for this about two minutes after it starts and then every 24 h (every 5 min while the hub cannot be reached;
+`update.auto`'s own rounds take it too) and keeps the list only when it opens under its own pin and first-party record
+(`docs/specs/agent-packages.md`, "The first-party list"); a refusal is a line in the node's log and never touches an update.
+Fixture: `schema/fixtures/agent-list-hub/`. `ReleaseFetch` (164:
 `version`, `target`), from a node, answers `ReleaseFetchResult` (72: the dynamic `stream`, `size`, `sha256`) and sends the binary on
 that stream with credits: frame kinds `RELEASE_DATA` (23, raw bytes), `RELEASE_CREDIT` (24, an encoded `PreviewCredit`) and
 `RELEASE_END` (25, an encoded `PreviewEnd`), never as events. The hub opens the stream on the node's link and sends nothing on it
diff --git a/schema/agora/v1/release.proto b/schema/agora/v1/release.proto
index c58124bb8..66976de7f 100644
--- a/schema/agora/v1/release.proto
+++ b/schema/agora/v1/release.proto
@@ -17,6 +17,11 @@ message ReleaseEntry {
   repeated ReleaseTarget targets = 5;
   bytes manifest = 6;      // agora-manifest.json as published
   string manifest_sig = 7; // its armoured signature
+  // ADR-0142 Amendment B (t-948): the release's first-party agent list, `agora-agent-list.json` as published, and its armoured SSHSIG
+  // by the release key under the namespace `agora-agent-list`. Sent only to a node (never to a window), on the newest entry that has
+  // one, and only when the answer stays well inside a frame; empty otherwise. The node checks it under its own pin and record.
+  bytes agent_list = 8;
+  string agent_list_sig = 9;
 }
 // client or node -> hub: the releases the hub keeps (a node asks only for its channel).
 message ReleaseList { string channel = 1; }
diff --git a/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.bin b/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.bin
new file mode 100644
index 000000000..c94ab94dc
Binary files /dev/null and b/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.bin differ
diff --git a/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.json b/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.json
new file mode 100644
index 000000000..d52766e72
--- /dev/null
+++ b/schema/fixtures/agent-list-hub/agora.v1.CommandResponse.release-list.json
@@ -0,0 +1,19 @@
+{
+  "requestId": "release-list",
+  "ok": { "releaseList": {
+    "releases": [
+      {
+        "version": "0.3.54",
+        "channel": "stable",
+        "publishedMs": "1800000000000",
+        "addedMs": "1800000060000",
+        "manifest": "eyJmb3JtYXQiOjEsInZlcnNpb24iOiIwLjMuNTQiLCJjaGFubmVsIjoic3RhYmxlIiwicHVibGlzaGVkX21zIjoxODAwMDAwMDAwMDAwLCJ0YXJnZXRzIjpbXX0K",
+        "manifestSig": "-----BEGIN SSH SIGNATURE-----",
+        "agentList": "ewogICJhZ2VudHMiOiBbCiAgICB7CiAgICAgICJjaGFuZ2Vsb2ciOiAiaHR0cHM6Ly9leGFtcGxlLmludmFsaWQvZmFrZS1jbGF1ZGUvY2hhbmdlcyIsCiAgICAgICJkaXNwbGF5IjogIkZha2UgQ2xhdWRlIiwKICAgICAgImhvbWVwYWdlIjogImh0dHBzOi8vZXhhbXBsZS5pbnZhbGlkL2Zha2UtY2xhdWRlIiwKICAgICAgImluc3RhbGxlciI6IHsKICAgICAgICAiaW50ZWdyaXR5IjogInNoYTUxMi1abTl5SUhSbGMzUnpJRzl1YkhraFptOXlJSFJsYzNSeklHOXViSGtoWm05eUlIUmxjM1J6SUc5dWJIa2habTl5SUhSbGMzUnpJRzl1YkhraFptOXlJSD09IiwKICAgICAgICAia2luZCI6ICJucG0tZ2xvYmFsIiwKICAgICAgICAicGFja2FnZSI6ICJAZmFrZS9jbGF1ZGUtY29kZSIKICAgICAgfSwKICAgICAgIm5hbWUiOiAiZmFrZS1jbGF1ZGUiLAogICAgICAicHJvdmlkZXMiOiBbCiAgICAgICAgImZha2UtY2xhdWRlIgogICAgICBdLAogICAgICAicHVibGlzaGVyIjogImZha2Utb2ZmaWNpYWwiLAogICAgICAidmVyaWZ5IjogewogICAgICAgICJhcmdzIjogWwogICAgICAgICAgIi0tdmVyc2lvbiIKICAgICAgICBdLAogICAgICAgICJyZWdleCI6ICJeZmFrZS1jbGF1ZGUgWzAtOV0rXFwuWzAtOV0rXFwuWzAtOV0rIgogICAgICB9LAogICAgICAidmVyc2lvbiI6ICIyLjEuMCIsCiAgICAgICJ2ZXJzaW9uX3BvbGljeSI6ICJwaW4iCiAgICB9LAogICAgewogICAgICAiY2hhbmdlbG9nIjogImh0dHBzOi8vZXhhbXBsZS5pbnZhbGlkL2Zha2UtY29kZXgvY2hhbmdlcyIsCiAgICAgICJkaXNwbGF5IjogIkZha2UgQ29kZXgiLAogICAgICAiaG9tZXBhZ2UiOiAiaHR0cHM6Ly9leGFtcGxlLmludmFsaWQvZmFrZS1jb2RleCIsCiAgICAgICJpbnN0YWxsZXIiOiB7CiAgICAgICAgImtpbmQiOiAicGFja2FnZS1tYW5hZ2VyIiwKICAgICAgICAibWFuYWdlciI6ICJicmV3IiwKICAgICAgICAicGFja2FnZSI6ICJmYWtlL3RhcC9mYWtlLWNvZGV4IgogICAgICB9LAogICAgICAibmFtZSI6ICJmYWtlLWNvZGV4IiwKICAgICAgInByb3ZpZGVzIjogWwogICAgICAgICJmYWtlLWNvZGV4IgogICAgICBdLAogICAgICAicHVibGlzaGVyIjogImZha2Utb2ZmaWNpYWwiLAogICAgICAidmVyaWZ5IjogewogICAgICAgICJhcmdzIjogWwogICAgICAgICAgIi0tdmVyc2lvbiIKICAgICAgICBdLAogICAgICAgICJyZWdleCI6ICJmYWtlLWNvZGV4IFswLTldKyIKICAgICAgfSwKICAgICAgInZlcnNpb24iOiAiMC45LjAiLAogICAgICAidmVyc2lvbl9wb2xpY3kiOiAicGluIgogICAgfSwKICAgIHsKICAgICAgImNoYW5nZWxvZyI6ICJodHRwczovL2V4YW1wbGUuaW52YWxpZC9mYWtlLWdvb3NlL2NoYW5nZXMiLAogICAgICAiZGlzcGxheSI6ICJGYWtlIEdvb3NlIiwKICAgICAgImhvbWVwYWdlIjogImh0dHBzOi8vZXhhbXBsZS5pbnZhbGlkL2Zha2UtZ29vc2UiLAogICAgICAiaW5zdGFsbGVyIjogewogICAgICAgICJraW5kIjogImJpbmFyeS1kb3dubG9hZCIsCiAgICAgICAgInBsYXRmb3JtcyI6IHsKICAgICAgICAgICJsaW51eC14ODZfNjQiOiB7CiAgICAgICAgICAgICJjbWQiOiAiLi9mYWtlLWdvb3NlIiwKICAgICAgICAgICAgInNoYTI1NiI6ICJmMWI0NzdlNTMxYzExZTc0YjgyNzYxMzY3ZTAyODRjNzgxNzkwOGVmZTMwYTg0Mjg4OTk1OTcxMzgyMDU4NGQ4IiwKICAgICAgICAgICAgInVybCI6ICJodHRwczovL2V4YW1wbGUuaW52YWxpZC9mYWtlLWdvb3NlL2xpbnV4LXg4Nl82NC50YXIuYnoyIgogICAgICAgICAgfSwKICAgICAgICAgICJ3aW5kb3dzLXg4Nl82NCI6IHsKICAgICAgICAgICAgImNtZCI6ICIuL3BrZ1xcZmFrZS1nb29zZS5leGUiLAogICAgICAgICAgICAic2hhMjU2IjogImYxYjQ3N2U1MzFjMTFlNzRiODI3NjEzNjdlMDI4NGM3ODE3OTA4ZWZlMzBhODQyODg5OTU5NzEzODIwNTg0ZDgiLAogICAgICAgICAgICAidXJsIjogImh0dHBzOi8vZXhhbXBsZS5pbnZhbGlkL2Zha2UtZ29vc2Uvd2luZG93cy14ODZfNjQuemlwIgogICAgICAgICAgfQogICAgICAgIH0KICAgICAgfSwKICAgICAgIm1heCI6ICIxLjk5Ljk5IiwKICAgICAgIm1pbiI6ICIxLjYwLjAiLAogICAgICAibmFtZSI6ICJmYWtlLWdvb3NlIiwKICAgICAgInByb3ZpZGVzIjogWwogICAgICAgICJmYWtlLWdvb3NlIgogICAgICBdLAogICAgICAicHVibGlzaGVyIjogImZha2Utb2ZmaWNpYWwiLAogICAgICAidmVyaWZ5IjogewogICAgICAgICJhcmdzIjogWwogICAgICAgICAgIi0tdmVyc2lvbiIKICAgICAgICBdLAogICAgICAgICJyZWdleCI6ICJmYWtlLWdvb3NlIFswLTldKyIKICAgICAgfSwKICAgICAgInZlcnNpb24iOiAiMS42MC4xIiwKICAgICAgInZlcnNpb25fcG9saWN5IjogInJhbmdlIgogICAgfSwKICAgIHsKICAgICAgImNoYW5nZWxvZyI6ICJodHRwczovL2V4YW1wbGUuaW52YWxpZC9mYWtlLW5vZGUvY2hhbmdlcyIsCiAgICAgICJkaXNwbGF5IjogIk5vZGUgcnVudGltZSAodXNlciBsZXZlbCkiLAogICAgICAiaG9tZXBhZ2UiOiAiaHR0cHM6Ly9leGFtcGxlLmludmFsaWQvZmFrZS1ub2RlIiwKICAgICAgImluc3RhbGxlciI6IHsKICAgICAgICAia2luZCI6ICJiaW5hcnktZG93bmxvYWQiLAogICAgICAgICJwbGF0Zm9ybXMiOiB7CiAgICAgICAgICAibGludXgteDg2XzY0IjogewogICAgICAgICAgICAiY21kIjogImJpbi9mYWtlLW5vZGUtYmluIiwKICAgICAgICAgICAgInNoYTI1NiI6ICJmMWI0NzdlNTMxYzExZTc0YjgyNzYxMzY3ZTAyODRjNzgxNzkwOGVmZTMwYTg0Mjg4OTk1OTcxMzgyMDU4NGQ4IiwKICAgICAgICAgICAgInNpZ25hdHVyZV9rZXkiOiAiZmFrZS1yZWxlYXNlIiwKICAgICAgICAgICAgInNpZ25hdHVyZV91cmwiOiAiaHR0cHM6Ly9leGFtcGxlLmludmFsaWQvZmFrZS1ub2RlL2xpbnV4LXg2NC50YXIueHouc2lnIiwKICAgICAgICAgICAgInVybCI6ICJodHRwczovL2V4YW1wbGUuaW52YWxpZC9mYWtlLW5vZGUvbGludXgteDY0LnRhci54eiIKICAgICAgICAgIH0KICAgICAgICB9CiAgICAgIH0sCiAgICAgICJuYW1lIjogImZha2Utbm9kZSIsCiAgICAgICJwcm92aWRlcyI6IFsKICAgICAgICAiZmFrZS1ub2RlLWJpbiIKICAgICAgXSwKICAgICAgInB1Ymxpc2hlciI6ICJmYWtlLW9mZmljaWFsIiwKICAgICAgInZlcmlmeSI6IHsKICAgICAgICAiYXJncyI6IFsKICAgICAgICAgICItLXZlcnNpb24iCiAgICAgICAgXSwKICAgICAgICAicmVnZXgiOiAiXnZbMC05XStcXC5bMC05XStcXC5bMC05XSsiCiAgICAgIH0sCiAgICAgICJ2ZXJzaW9uIjogIjIyLjExLjAiLAogICAgICAidmVyc2lvbl9wb2xpY3kiOiAidHJhY2siCiAgICB9LAogICAgewogICAgICAiY2hhbmdlbG9nIjogImh0dHBzOi8vZXhhbXBsZS5pbnZhbGlkL2Zha2Utc2NyaXB0L2NoYW5nZXMiLAogICAgICAiZGlzcGxheSI6ICJGYWtlIFNjcmlwdCBBZ2VudCIsCiAgICAgICJob21lcGFnZSI6ICJodHRwczovL2V4YW1wbGUuaW52YWxpZC9mYWtlLXNjcmlwdCIsCiAgICAgICJpbnN0YWxsZXIiOiB7CiAgICAgICAgImludGVycHJldGVyIjogInNoIiwKICAgICAgICAia2luZCI6ICJ2ZW5kb3Itc2NyaXB0IiwKICAgICAgICAic2hhMjU2IjogImYxYjQ3N2U1MzFjMTFlNzRiODI3NjEzNjdlMDI4NGM3ODE3OTA4ZWZlMzBhODQyODg5OTU5NzEzODIwNTg0ZDgiLAogICAgICAgICJ1cmwiOiAiaHR0cHM6Ly9leGFtcGxlLmludmFsaWQvZmFrZS1zY3JpcHQvaW5zdGFsbC5zaCIKICAgICAgfSwKICAgICAgIm5hbWUiOiAiZmFrZS1zY3JpcHQiLAogICAgICAicHJvdmlkZXMiOiBbCiAgICAgICAgImZha2Utc2NyaXB0IgogICAgICBdLAogICAgICAicHVibGlzaGVyIjogImZha2Utc2Vjb25kIiwKICAgICAgInZlcmlmeSI6IHsKICAgICAgICAiYXJncyI6IFsKICAgICAgICAgICJ2ZXJzaW9uIgogICAgICAgIF0sCiAgICAgICAgInJlZ2V4IjogImZha2Utc2NyaXB0IFswLTldKyIKICAgICAgfSwKICAgICAgInZlcnNpb24iOiAiMy4wLjAtcmMuMSIsCiAgICAgICJ2ZXJzaW9uX3BvbGljeSI6ICJwaW4iCiAgICB9CiAgXSwKICAiZXhwaXJlc19tcyI6IDIwMDAwMDAwMDAwMDAsCiAgInB1Ymxpc2hlcnMiOiBbCiAgICB7CiAgICAgICJpZCI6ICJmYWtlLW9mZmljaWFsIiwKICAgICAgImtleSI6ICI2NmJlN2UzMzJjN2E0NTMzMzJiZDlkMGE3ZjdkYjA1NWY1YzVlZjFhMDZhZGE2NmQ5OGIzOWZiNjgxMGM0NzNhIgogICAgfSwKICAgIHsKICAgICAgImlkIjogImZha2Utc2Vjb25kIiwKICAgICAgImtleSI6ICIwYjUxM2FkOWI0OTI0MDE1Y2EwOTAyZWQwNzkwNDRkM2FjNWRiZWMyMzA2ZjA2OTQ4YzEwZGE4ZWI2ZTM5ZjJkIiwKICAgICAgInJldm9rZWQiOiBmYWxzZQogICAgfQogIF0sCiAgInZlcnNpb24iOiA3Cn0K",
+        "agentListSig": "-----BEGIN SSH SIGNATURE-----"
+      },
+      { "version": "0.3.53", "channel": "stable", "publishedMs": "1790000000000", "addedMs": "1790000060000" }
+    ],
+    "hubVersion": "0.3.54"
+  } }
+}
```
